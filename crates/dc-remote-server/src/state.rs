//! Shared server state, strict workspace confinement, Workspace Trust enforcement,
//! and Rope <-> LSP synchronization for headless `dc-server`.

use dc_acp::AcpSessionManager;
use dc_ai::{AgentSessionEngine, BackgroundJobManager};
use dc_core::{DcError, DcErrorCode, DcResult, WorkspaceState, resolve_confined_path};
use dc_debug::DebugSessionManager;
use dc_editor_core::{
    Document, DocumentMutationEvent, EditorSession, EditorSessionStore, LanguageId,
};
use dc_lsp::{LspIncrementalChange, LspOrchestrator, LspSyncMutation, path_to_file_uri};
use dc_remote::{REMOTE_SERVER_VERSION, RemoteWireEvent, WirePayload};
use dc_shell::PtyManager;
use dc_test::LiveTestWatcher;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::mpsc;

/// Configuration passed when starting a headless `dc-server` instance.
#[derive(Debug, Clone)]
pub struct RemoteServerConfig {
    pub workspace_root: PathBuf,
    pub trusted: bool,
    pub reported_version: String,
    pub config_dir: PathBuf,
}

impl RemoteServerConfig {
    pub fn new(workspace_root: impl Into<PathBuf>) -> Self {
        Self {
            workspace_root: workspace_root.into(),
            trusted: false,
            reported_version: REMOTE_SERVER_VERSION.to_string(),
            config_dir: dc_core::default_config_dir(),
        }
    }
}

/// Active multiplexed loopback TCP tunnel entry on `dc-server`.
pub struct TcpTunnelEntry {
    pub writer: Arc<tokio::sync::Mutex<tokio::net::tcp::OwnedWriteHalf>>,
    pub reader_task: tokio::task::JoinHandle<()>,
}

/// Core runtime state owned by a single headless `dc-server` session.
pub struct RemoteServerState {
    workspace_root: RwLock<PathBuf>,
    trusted: AtomicBool,
    pub shutdown_requested: AtomicBool,
    pub reported_version: String,
    pub config_dir: PathBuf,
    pub editors: Arc<EditorSessionStore>,
    pub editor_order: Mutex<Vec<String>>,
    pub editor_titles: Mutex<HashMap<String, String>>,
    next_editor_id: AtomicU64,
    pub pty: Arc<PtyManager>,
    pub lsp: Arc<LspOrchestrator>,
    pub lsp_relay_started: AtomicBool,
    pub acp_manager: Arc<AcpSessionManager>,
    pub bg_jobs: Arc<BackgroundJobManager>,
    pub debug_manager: Arc<DebugSessionManager>,
    pub debug_relay_started: AtomicBool,
    pub active_test_runs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    pub live_test_watcher: Arc<Mutex<Option<LiveTestWatcher>>>,
    pub agent_engine: Arc<Mutex<Option<AgentSessionEngine>>>,
    pub workspace_state: Arc<Mutex<WorkspaceState>>,
    pub tcp_tunnels: Arc<tokio::sync::Mutex<HashMap<String, TcpTunnelEntry>>>,
    out_tx: mpsc::UnboundedSender<WirePayload>,
}

impl RemoteServerState {
    pub fn new(config: RemoteServerConfig, out_tx: mpsc::UnboundedSender<WirePayload>) -> Self {
        let lsp = Arc::new(LspOrchestrator::new());
        lsp.set_config_dir(config.config_dir.clone());
        lsp.update_workspace_folders(vec![config.workspace_root.clone()]);
        let mut initial_ws = WorkspaceState::default();
        let _ = dc_core::open_project(&mut initial_ws, &config.workspace_root);
        Self {
            workspace_root: RwLock::new(config.workspace_root),
            trusted: AtomicBool::new(config.trusted),
            shutdown_requested: AtomicBool::new(false),
            reported_version: config.reported_version,
            config_dir: config.config_dir,
            editors: Arc::new(EditorSessionStore::new()),
            editor_order: Mutex::new(Vec::new()),
            editor_titles: Mutex::new(HashMap::new()),
            next_editor_id: AtomicU64::new(1),
            pty: Arc::new(PtyManager::new()),
            lsp,
            lsp_relay_started: AtomicBool::new(false),
            acp_manager: Arc::new(AcpSessionManager::new()),
            bg_jobs: Arc::new(BackgroundJobManager::new()),
            debug_manager: Arc::new(DebugSessionManager::new()),
            debug_relay_started: AtomicBool::new(false),
            active_test_runs: Arc::new(Mutex::new(HashMap::new())),
            live_test_watcher: Arc::new(Mutex::new(None)),
            agent_engine: Arc::new(Mutex::new(None)),
            workspace_state: Arc::new(Mutex::new(initial_ws)),
            tcp_tunnels: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            out_tx,
        }
    }

    pub fn workspace_root(&self) -> PathBuf {
        self.workspace_root
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| PathBuf::from("/"))
    }

    pub fn set_workspace_root(&self, root: PathBuf) -> DcResult<()> {
        if root.as_os_str().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Remote workspace root must not be empty",
            ));
        }
        let canonical = dc_core::canonicalize(&root).unwrap_or(root);
        if let Ok(mut guard) = self.workspace_root.write() {
            *guard = canonical.clone();
        }
        self.lsp.update_workspace_folders(vec![canonical]);
        Ok(())
    }

    pub fn is_trusted(&self) -> bool {
        self.trusted.load(Ordering::Acquire)
    }

    pub fn set_trusted(&self, trusted: bool) {
        self.trusted.store(trusted, Ordering::Release);
    }

    /// Fail-closed Workspace Trust guard for every mutating or process-executing remote RPC.
    pub fn require_trusted(&self, operation: &str) -> DcResult<()> {
        if self.is_trusted() {
            return Ok(());
        }
        Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Remote workspace is in Restricted Mode: '{operation}' is blocked until trusted."
            ),
        ))
    }

    /// Resolves `raw` (relative or absolute) strictly inside the active workspace root,
    /// blocking `..` escapes and symlinks pointing outside the workspace.
    pub fn resolve_confined(&self, raw: &str) -> DcResult<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Remote path must not be empty",
            ));
        }
        let root = self.workspace_root();
        let candidate = PathBuf::from(trimmed);
        let joined = if candidate.is_absolute() {
            candidate
        } else {
            root.join(candidate)
        };
        resolve_confined_path(&root, &joined)
    }

    pub fn next_buffer_id(&self) -> String {
        let id = self.next_editor_id.fetch_add(1, Ordering::Relaxed);
        format!("rbuf-{id}")
    }

    pub fn emit_event(&self, stream: &str, session_id: &str, payload: Value) {
        let _ = self.out_tx.send(WirePayload::Event(RemoteWireEvent {
            stream: stream.to_string(),
            session_id: session_id.to_string(),
            payload,
        }));
    }

    /// Aborts all active TCP tunnel reader tasks and shuts down their writers (called on exit).
    pub async fn close_all_tcp_tunnels(&self) {
        use tokio::io::AsyncWriteExt;
        let drained: Vec<TcpTunnelEntry> = {
            let mut guard = self.tcp_tunnels.lock().await;
            guard.drain().map(|(_, entry)| entry).collect()
        };
        for entry in drained {
            entry.reader_task.abort();
            let _ = entry.writer.lock().await.shutdown().await;
        }
    }

    pub fn sync_session_open_to_lsp(&self, session: &mut EditorSession) {
        if session.large_file_profile().disable_lsp_sync {
            let _ = session.drain_pending_changes();
            return;
        }
        let Some(path) = session.document().path().map(Path::to_path_buf) else {
            return;
        };
        let uri = path_to_file_uri(&path);
        let lang = lsp_language_id_for(session.language(), Some(&path));
        let _ = session.drain_pending_changes();
        let _ = self
            .lsp
            .sync_open_document(&uri, lang, session.document().rope().clone());
    }

    pub fn sync_session_mutations_to_lsp(&self, session: &mut EditorSession) {
        if session.large_file_profile().disable_lsp_sync {
            let _ = session.drain_pending_changes();
            return;
        }
        let Some(path) = session.document().path().map(Path::to_path_buf) else {
            return;
        };
        let mutations = convert_editor_mutations(session.drain_pending_changes());
        if mutations.is_empty() {
            return;
        }
        let uri = path_to_file_uri(&path);
        let lang = lsp_language_id_for(session.language(), Some(&path));
        let _ = self.lsp.sync_document_mutations(
            &uri,
            lang,
            session.document().rope().clone(),
            &mutations,
        );
    }

    pub fn sync_session_save_to_lsp(&self, session: &mut EditorSession) {
        if session.large_file_profile().disable_lsp_sync {
            let _ = session.drain_pending_changes();
            return;
        }
        self.sync_session_mutations_to_lsp(session);
        let Some(path) = session.document().path().map(Path::to_path_buf) else {
            return;
        };
        let uri = path_to_file_uri(&path);
        let lang = lsp_language_id_for(session.language(), Some(&path));
        let text = session.text();
        self.lsp.sync_save_document(&uri, Some(lang), Some(&text));
    }

    pub fn sync_session_close_to_lsp(&self, path: Option<&Path>) {
        if let Some(p) = path {
            let uri = path_to_file_uri(p);
            self.lsp.sync_close_document(&uri);
        }
    }

    /// Reloads any open remote editor buffers matching `canonical_path` from disk and resyncs LSP.
    pub fn reload_open_buffers_for_path(&self, canonical_path: &Path) {
        let Ok(content) = std::fs::read_to_string(canonical_path) else {
            return;
        };
        let target_canon =
            dc_core::canonicalize(canonical_path).unwrap_or_else(|_| canonical_path.to_path_buf());
        self.editors.for_each_session(|_, session| {
            let matches = session.document().path().is_some_and(|p| {
                p == canonical_path
                    || dc_core::canonicalize(p)
                        .map(|c| c == target_canon)
                        .unwrap_or(false)
            });
            if matches {
                let lang = session.language();
                let existing_path = session.document().path().map(PathBuf::from);
                let mut doc = Document::from_text(&content);
                if let Some(p) = existing_path {
                    doc = doc.with_path(p);
                }
                let mut fresh = EditorSession::from_document(doc);
                fresh.set_language(lang);
                *session = fresh;
                self.sync_session_open_to_lsp(session);
            }
        });
    }
}

pub fn convert_editor_mutations(events: Vec<DocumentMutationEvent>) -> Vec<LspSyncMutation> {
    events
        .into_iter()
        .map(|ev| match ev {
            DocumentMutationEvent::Incremental { changes } => LspSyncMutation::Incremental(
                changes
                    .into_iter()
                    .map(|r| LspIncrementalChange {
                        start_line: r.start_line,
                        start_col: r.start_col,
                        end_line: r.end_line,
                        end_col: r.end_col,
                        start_utf8_col: r.start_utf8_col,
                        end_utf8_col: r.end_utf8_col,
                        start_utf16_col: r.start_utf16_col,
                        end_utf16_col: r.end_utf16_col,
                        new_text: r.new_text,
                    })
                    .collect(),
            ),
            DocumentMutationEvent::FullReset => LspSyncMutation::FullReset,
        })
        .collect()
}

pub fn lsp_language_id_for(lang: LanguageId, path: Option<&Path>) -> &'static str {
    if let Some(p) = path
        && let Some(ext) = p.extension().and_then(|e| e.to_str())
    {
        match ext.to_ascii_lowercase().as_str() {
            "tsx" => return "typescriptreact",
            "jsx" => return "javascriptreact",
            "vue" => return "vue",
            "scss" => return "scss",
            "less" => return "less",
            "jsonc" => return "jsonc",
            _ => {}
        }
    }
    match lang {
        LanguageId::TypeScript => "typescript",
        LanguageId::JavaScript => "javascript",
        LanguageId::Rust => "rust",
        LanguageId::Python => "python",
        LanguageId::Java => "java",
        LanguageId::Html => "html",
        LanguageId::Css => "css",
        LanguageId::Json => "json",
        LanguageId::Svelte => "svelte",
        LanguageId::Sql => "sql",
        LanguageId::Xml => "xml",
        LanguageId::Markdown => "markdown",
        LanguageId::Dockerfile => "dockerfile",
        LanguageId::Toml => "toml",
        LanguageId::Yaml => "yaml",
        LanguageId::Http => "http",
        LanguageId::Go => "go",
        LanguageId::C => "c",
        LanguageId::Cpp => "cpp",
        LanguageId::CSharp => "csharp",
        LanguageId::Php => "php",
        LanguageId::Ruby => "ruby",
        LanguageId::Kotlin => "kotlin",
        LanguageId::Swift => "swift",
        LanguageId::Bash => "bash",
        LanguageId::Vue => "vue",
        LanguageId::GraphQl => "graphql",
        LanguageId::Lua => "lua",
        LanguageId::Zig => "zig",
        LanguageId::Hcl => "hcl",
        LanguageId::Protobuf => "protobuf",
        LanguageId::PlainText => "plaintext",
    }
}

pub fn parse_language_id(raw: &str) -> LanguageId {
    match raw.trim().to_ascii_lowercase().as_str() {
        "typescript" | "typescriptreact" | "ts" | "tsx" => LanguageId::TypeScript,
        "javascript" | "javascriptreact" | "js" | "jsx" => LanguageId::JavaScript,
        "rust" | "rs" => LanguageId::Rust,
        "python" | "py" => LanguageId::Python,
        "java" => LanguageId::Java,
        "html" => LanguageId::Html,
        "css" | "scss" | "less" => LanguageId::Css,
        "json" | "jsonc" => LanguageId::Json,
        "svelte" => LanguageId::Svelte,
        "sql" => LanguageId::Sql,
        "xml" => LanguageId::Xml,
        "markdown" | "md" => LanguageId::Markdown,
        "dockerfile" => LanguageId::Dockerfile,
        "toml" => LanguageId::Toml,
        "yaml" | "yml" => LanguageId::Yaml,
        "http" => LanguageId::Http,
        "go" => LanguageId::Go,
        "c" => LanguageId::C,
        "cpp" => LanguageId::Cpp,
        "csharp" | "cs" => LanguageId::CSharp,
        "php" => LanguageId::Php,
        "ruby" | "rb" => LanguageId::Ruby,
        "kotlin" | "kt" => LanguageId::Kotlin,
        "swift" => LanguageId::Swift,
        "bash" | "sh" | "shell" => LanguageId::Bash,
        "vue" => LanguageId::Vue,
        "graphql" | "gql" => LanguageId::GraphQl,
        "lua" => LanguageId::Lua,
        "zig" => LanguageId::Zig,
        "hcl" | "terraform" => LanguageId::Hcl,
        "protobuf" | "proto" => LanguageId::Protobuf,
        _ => LanguageId::PlainText,
    }
}

pub fn title_for_path(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
