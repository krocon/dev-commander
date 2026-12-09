//! Shared server state, strict workspace confinement, Workspace Trust enforcement,
//! and Rope <-> LSP synchronization for headless `dc-server`.

use dc_acp::AcpSessionManager;
use dc_ai::BackgroundJobManager;
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use dc_editor_core::{DocumentMutationEvent, EditorSession, EditorSessionStore, LanguageId};
use dc_lsp::{LspIncrementalChange, LspOrchestrator, LspSyncMutation, path_to_file_uri};
use dc_remote::{REMOTE_SERVER_VERSION, RemoteWireEvent, WirePayload};
use dc_shell::PtyManager;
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
    pub tcp_tunnels: Arc<tokio::sync::Mutex<HashMap<String, tokio::net::tcp::OwnedWriteHalf>>>,
    out_tx: mpsc::UnboundedSender<WirePayload>,
}

impl RemoteServerState {
    pub fn new(config: RemoteServerConfig, out_tx: mpsc::UnboundedSender<WirePayload>) -> Self {
        let lsp = Arc::new(LspOrchestrator::new());
        lsp.set_config_dir(config.config_dir.clone());
        lsp.update_workspace_folders(vec![config.workspace_root.clone()]);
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
        let canonical = std::fs::canonicalize(&root).unwrap_or(root);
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
