//! Real local Streamable HTTP IDE MCP Server (`127.0.0.1:0`, Bearer token, Origin check,
//! `POST` + `GET` SSE + `DELETE`, `0600` discovery lockfile, live call log, approval gate).

use crate::models::{
    IdeMcpApprovalRequest, IdeMcpCallLogEntry, IdeMcpCallStatus, IdeMcpClientConfigSnippet,
    IdeMcpClientInfo, IdeMcpLockfile, IdeMcpServerConfig, IdeMcpServerEvent, IdeMcpServerStatus,
    MCP_LATEST_PROTOCOL_VERSION, MCP_SUPPORTED_PROTOCOL_VERSIONS, McpClientSnippetKind,
    McpIdeToolDescriptor,
};
use crate::security::{
    constant_time_eq, current_epoch_ms, generate_random_hex, ide_mcp_lockfile_path,
    redact_secrets_in_text, remove_ide_mcp_lockfile_if_owned, validate_ide_server_origin,
    write_ide_mcp_lockfile,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex as AsyncMutex, broadcast, oneshot, watch};

const MAX_REQUEST_LINE_BYTES: usize = 4096;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_HEADER_COUNT: usize = 64;
const MAX_CHUNK_LINE_BYTES: usize = 128;
const MAX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CALL_LOG_ENTRIES: usize = 200;
const APPROVAL_TIMEOUT_SECS: u64 = 120;

/// Boxed future type returned by [`IdeMcpHost`] methods.
pub type IdeMcpHostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Tauri-free host adapter trait bridging the IDE MCP Server to live IDE subsystems
/// (Super-Editor, LSP, Indexer, Test Runner, Git, Debugger, Workspace Trust).
pub trait IdeMcpHost: Send + Sync {
    /// Returns the currently active workspace root, if a project is open.
    fn active_workspace_root(&self) -> Option<PathBuf>;

    /// Returns `true` if `workspace_root` is trusted (false in Restricted Mode).
    fn is_workspace_trusted(&self, workspace_root: &Path) -> bool;

    /// Executes a live IDE MCP tool and returns its structured JSON or text result.
    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: Value,
        event_tx: &'a broadcast::Sender<IdeMcpServerEvent>,
    ) -> IdeMcpHostFuture<'a, DcResult<Value>>;
}

/// Full tool specification including JSON Schema for `tools/list`.
#[derive(Debug, Clone)]
pub struct IdeMcpToolSpec {
    pub descriptor: McpIdeToolDescriptor,
    pub input_schema: Value,
}

/// Canonical live tool catalog exposed by Dev Commander's IDE MCP Server.
///
/// Read-only tools (18) are active by default; write/execute tools (6) require explicit opt-in,
/// a trusted workspace, and interactive user approval per call.
pub fn ide_mcp_tool_catalog() -> Vec<IdeMcpToolSpec> {
    vec![
        // --- Editor (read-only) ---
        tool_spec(
            "ide_get_open_files",
            "List Open Editor Files",
            "Lists currently open editor tabs with paths, languages, dirty state, and line counts.",
            "editor",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_get_active_file",
            "Get Active Editor File",
            "Returns metadata, 1-based caret position, and selection range for the active editor buffer.",
            "editor",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_get_selection",
            "Read Active Selection",
            "Returns the currently selected text and 1-based line/column range in the active editor.",
            "editor",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_get_buffer_content",
            "Read Live Editor Buffer",
            "Reads the live (including unsaved) buffer content for an open or confined workspace file.",
            "editor",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative or absolute path inside the workspace. Defaults to active editor." },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                }
            }),
        ),
        tool_spec(
            "ide_open_file",
            "Open File in Editor",
            "Opens or focuses a confined workspace file in Dev Commander at an optional 1-based line and column.",
            "editor",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative or confined file path" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        ),
        tool_spec(
            "ide_show_diff",
            "Show Diff Preview",
            "Opens a non-destructive side-by-side diff preview in Dev Commander without modifying disk files.",
            "editor",
            true,
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "path": { "type": "string", "description": "Optional workspace file whose current content is used as left side" },
                    "leftContent": { "type": "string" },
                    "rightContent": { "type": "string" },
                    "leftLabel": { "type": "string" },
                    "rightLabel": { "type": "string" }
                },
                "required": ["rightContent"]
            }),
        ),
        // --- Language / LSP (read-only) ---
        tool_spec(
            "ide_get_diagnostics",
            "Get Live LSP Diagnostics",
            "Returns live LSP compiler/linter diagnostics for a specific file or the entire workspace.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional workspace-relative file path; omit for workspace diagnostics" }
                }
            }),
        ),
        tool_spec(
            "ide_go_to_definition",
            "Go to Definition (LSP)",
            "Resolves symbol definition locations via live LSP at 1-based line and column.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "line", "column"]
            }),
        ),
        tool_spec(
            "ide_find_references",
            "Find References (LSP)",
            "Finds all references to the symbol at 1-based line and column via live LSP.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 },
                    "includeDeclaration": { "type": "boolean", "default": true }
                },
                "required": ["path", "line", "column"]
            }),
        ),
        tool_spec(
            "ide_get_symbols",
            "Get Document or Workspace Symbols",
            "Returns outline symbols for a file (LSP / Tree-sitter) or searches workspace symbols by query.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path for document outline symbols" },
                    "query": { "type": "string", "description": "Optional query for workspace symbol search" }
                }
            }),
        ),
        tool_spec(
            "ide_get_hover",
            "Get Hover Type & Docs (LSP)",
            "Returns live LSP hover documentation and type signature at 1-based line and column.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "line", "column"]
            }),
        ),
        // --- Project (read-only) ---
        tool_spec(
            "ide_search_workspace",
            "Search Workspace (FTS5 & Symbols)",
            "Runs fast indexed full-text and symbol search via dc-index respecting .dcaiignore.",
            "project",
            true,
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 30 }
                },
                "required": ["query"]
            }),
        ),
        tool_spec(
            "codebase_search",
            "Hybrid Semantic Codebase Search",
            "Hybrid retrieval (FTS5 + local/consented vector embeddings + import/symbol graph) over Tree-sitter code chunks respecting .dcaiignore.",
            "project",
            true,
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Natural-language or code concept query" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 30, "default": 10 },
                    "pathPrefix": { "type": "string", "description": "Optional workspace-relative path prefix" },
                    "contextFiles": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional workspace-relative files for import-graph boost"
                    }
                },
                "required": ["query"]
            }),
        ),
        tool_spec(
            "ide_list_run_configs",
            "List Run Configurations & Scripts",
            "Lists configured IDE run configurations and discovered workspace package scripts.",
            "project",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        // --- Git (read-only) ---
        tool_spec(
            "ide_git_status",
            "Git Status",
            "Returns current branch, ahead/behind counts, and staged/unstaged/untracked paths.",
            "git",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_git_diff",
            "Git Diff",
            "Returns unified git diff for the working tree or a specific confined file.",
            "git",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "staged": { "type": "boolean", "default": false }
                }
            }),
        ),
        tool_spec(
            "ide_git_log",
            "Git Commit Log",
            "Returns recent git commits (hash, author, date, subject).",
            "git",
            true,
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }),
        ),
        tool_spec(
            "ide_git_blame",
            "Git Blame",
            "Returns line-by-line git blame metadata for a confined workspace file.",
            "git",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        ),
        // --- Debug (read-only) ---
        tool_spec(
            "ide_debug_get_state",
            "Inspect Active Debugger State",
            "Returns live DAP debug sessions, breakpoints, call stack frames, and local variables.",
            "debug",
            true,
            json!({
                "type": "object",
                "properties": {
                    "sessionId": { "type": "string", "description": "Optional specific debug session id" },
                    "frameId": { "type": "integer", "description": "Optional stack frame id to inspect variables" }
                }
            }),
        ),
        // --- Write / Execute Tools (disabled by default; require opt-in + Trust + User Approval) ---
        tool_spec(
            "ide_rename_symbol",
            "Rename Symbol (LSP)",
            "Performs cross-file LSP symbol rename across confined workspace files (requires approval).",
            "language",
            false,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 },
                    "newName": { "type": "string" }
                },
                "required": ["path", "line", "column", "newName"]
            }),
        ),
        tool_spec(
            "ide_format_document",
            "Format Document (LSP)",
            "Formats a confined workspace document via live LSP and updates the buffer/file (requires approval).",
            "language",
            false,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }),
        ),
        tool_spec(
            "ide_run_tests",
            "Run Workspace Tests",
            "Executes workspace tests via dc-test (Vitest, Jest, Playwright, Node, Cargo, Nextest, pytest, unittest, JUnit 5 Maven/Gradle, Go, .NET, PHPUnit) and returns structured failures (message, Expected/Actual diff, truncated stack trace) (requires approval).",
            "project",
            false,
            json!({
                "type": "object",
                "properties": {
                    "filter": { "type": "string" }, "filePath": { "type": "string" }, "framework": { "type": "string" },
                    "affected": { "type": "boolean" }, "changedFiles": { "type": "array", "items": { "type": "string" } }, "failedOnly": { "type": "boolean" }
                }
            }),
        ),
        tool_spec(
            "ide_git_stage",
            "Git Stage File",
            "Stages a confined workspace file for commit via dc-git (requires approval).",
            "git",
            false,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }),
        ),
        tool_spec(
            "ide_git_commit",
            "Git Commit Staged Changes",
            "Creates a git commit from currently staged changes (requires approval).",
            "git",
            false,
            json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" }
                },
                "required": ["message"]
            }),
        ),
        tool_spec(
            "ide_debug_evaluate",
            "Evaluate Debug Expression",
            "Evaluates an expression in the active DAP debug session frame (requires approval).",
            "debug",
            false,
            json!({
                "type": "object",
                "properties": {
                    "expression": { "type": "string" },
                    "sessionId": { "type": "string" },
                    "frameId": { "type": "integer" }
                },
                "required": ["expression"]
            }),
        ),
    ]
}

fn tool_spec(
    name: &str,
    title: &str,
    description: &str,
    category: &str,
    read_only: bool,
    input_schema: Value,
) -> IdeMcpToolSpec {
    IdeMcpToolSpec {
        descriptor: McpIdeToolDescriptor {
            name: name.to_string(),
            title: title.to_string(),
            description: description.to_string(),
            category: category.to_string(),
            read_only,
            requires_opt_in: !read_only,
        },
        input_schema,
    }
}

/// Returns descriptors of IDE MCP tools. When `opt_in` is false, returns empty (legacy opt-in API).
pub fn list_exposed_ide_tools(opt_in: bool) -> Vec<McpIdeToolDescriptor> {
    if !opt_in {
        return Vec::new();
    }
    ide_mcp_tool_catalog()
        .into_iter()
        .filter(|spec| spec.descriptor.read_only)
        .map(|spec| spec.descriptor)
        .collect()
}

/// Returns the active IDE MCP tools for the running server (`allow_write_tools == false` -> read-only only).
pub fn list_active_ide_tools(allow_write_tools: bool) -> Vec<McpIdeToolDescriptor> {
    ide_mcp_tool_catalog()
        .into_iter()
        .filter(|spec| allow_write_tools || spec.descriptor.read_only)
        .map(|spec| spec.descriptor)
        .collect()
}

struct RunningServerHandle {
    port: u16,
    url: String,
    token: String,
    lockfile_path: PathBuf,
    shutdown_tx: Option<oneshot::Sender<()>>,
    server_task: tokio::task::JoinHandle<()>,
}

struct SharedServerState {
    allow_write_tools: AtomicBool,
    total_calls: AtomicU64,
    next_call_id: AtomicU64,
    next_approval_id: AtomicU64,
    clients: AsyncMutex<HashMap<String, IdeMcpClientInfo>>,
    call_log: AsyncMutex<VecDeque<IdeMcpCallLogEntry>>,
    pending_approvals: AsyncMutex<HashMap<String, oneshot::Sender<bool>>>,
    sse_tx: broadcast::Sender<String>,
    ui_event_tx: broadcast::Sender<IdeMcpServerEvent>,
    shutdown_watch: watch::Sender<bool>,
}

impl SharedServerState {
    fn new() -> Self {
        let (sse_tx, _) = broadcast::channel(64);
        let (ui_event_tx, _) = broadcast::channel(128);
        let (shutdown_watch, _) = watch::channel(false);
        Self {
            allow_write_tools: AtomicBool::new(false),
            total_calls: AtomicU64::new(0),
            next_call_id: AtomicU64::new(1),
            next_approval_id: AtomicU64::new(1),
            clients: AsyncMutex::new(HashMap::new()),
            call_log: AsyncMutex::new(VecDeque::with_capacity(MAX_CALL_LOG_ENTRIES)),
            pending_approvals: AsyncMutex::new(HashMap::new()),
            sse_tx,
            ui_event_tx,
            shutdown_watch,
        }
    }
}

/// Manages the lifecycle of Dev Commander's local Streamable HTTP IDE MCP Server.
pub struct IdeMcpServerManager {
    shared: Arc<SharedServerState>,
    running: AsyncMutex<Option<RunningServerHandle>>,
    /// Sync snapshot of `(lockfile_path, token)` so `stop_sync` / `Drop` can clean up without async.
    cleanup_info: std::sync::Mutex<Option<(PathBuf, String)>>,
    /// Sync snapshot of `(url, token)` for non-blocking ACP hook lookups.
    endpoint_snapshot: std::sync::Mutex<Option<(String, String)>>,
}

impl Default for IdeMcpServerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl IdeMcpServerManager {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SharedServerState::new()),
            running: AsyncMutex::new(None),
            cleanup_info: std::sync::Mutex::new(None),
            endpoint_snapshot: std::sync::Mutex::new(None),
        }
    }

    /// Subscribes to live [`IdeMcpServerEvent`] notifications for Tauri IPC Channel streaming.
    pub fn subscribe_events(&self) -> broadcast::Receiver<IdeMcpServerEvent> {
        self.shared.ui_event_tx.subscribe()
    }

    /// Returns `(url, token)` of the currently running server for internal consumers (e.g. ACP hook).
    pub fn running_endpoint_and_token(&self) -> Option<(String, String)> {
        self.endpoint_snapshot
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Starts the local Streamable HTTP IDE MCP Server on `127.0.0.1:0` and writes the `0600` lockfile.
    ///
    /// If already running, updates `allow_write_tools` if requested and returns the current status.
    pub async fn start(
        &self,
        config_dir: &Path,
        config: IdeMcpServerConfig,
        host: Arc<dyn IdeMcpHost>,
    ) -> DcResult<IdeMcpServerStatus> {
        self.shared
            .allow_write_tools
            .store(config.allow_write_tools, Ordering::SeqCst);

        {
            let guard = self.running.lock().await;
            if guard.is_some() {
                drop(guard);
                let status = self.status().await;
                let _ = self
                    .shared
                    .ui_event_tx
                    .send(IdeMcpServerEvent::StatusChanged {
                        status: status.clone(),
                    });
                return Ok(status);
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to bind IDE MCP server on 127.0.0.1:0: {err}"),
            )
        })?;
        let local_addr: SocketAddr = listener
            .local_addr()
            .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?;
        let port = local_addr.port();
        let url = format!("http://127.0.0.1:{port}/mcp");
        let token = generate_random_hex(32)?;
        let lockfile_path = ide_mcp_lockfile_path(config_dir);

        let lockfile = IdeMcpLockfile {
            pid: std::process::id(),
            port,
            url: url.clone(),
            token: token.clone(),
            protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
            workspace_root: host
                .active_workspace_root()
                .map(|p| p.to_string_lossy().into_owned()),
            started_at_ms: current_epoch_ms(),
        };
        let lock_path_for_write = lockfile_path.clone();
        let lockfile_for_write = lockfile.clone();
        tokio::task::spawn_blocking(move || {
            write_ide_mcp_lockfile(&lock_path_for_write, &lockfile_for_write)
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

        let _ = self.shared.shutdown_watch.send_replace(false);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let shared_for_task = Arc::clone(&self.shared);
        let token_for_task = Arc::new(token.clone());
        let host_for_task = Arc::clone(&host);

        let server_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else {
                            break;
                        };
                        let shared = Arc::clone(&shared_for_task);
                        let tok = Arc::clone(&token_for_task);
                        let host_ref = Arc::clone(&host_for_task);
                        tokio::spawn(async move {
                            handle_http_connection(stream, shared, tok, host_ref).await;
                        });
                    }
                }
            }
        });

        if let Ok(mut info) = self.cleanup_info.lock() {
            *info = Some((lockfile_path.clone(), token.clone()));
        }
        if let Ok(mut ep) = self.endpoint_snapshot.lock() {
            *ep = Some((url.clone(), token.clone()));
        }

        {
            let mut guard = self.running.lock().await;
            *guard = Some(RunningServerHandle {
                port,
                url,
                token,
                lockfile_path,
                shutdown_tx: Some(shutdown_tx),
                server_task,
            });
        }

        let status = self.status().await;
        let _ = self
            .shared
            .ui_event_tx
            .send(IdeMcpServerEvent::StatusChanged {
                status: status.clone(),
            });
        Ok(status)
    }

    /// Stops the running IDE MCP Server cleanly and removes its discovery lockfile.
    pub async fn stop(&self) -> IdeMcpServerStatus {
        let _ = self.shared.shutdown_watch.send_replace(true);
        let handle = self.running.lock().await.take();
        if let Some(mut h) = handle {
            if let Some(tx) = h.shutdown_tx.take() {
                let _ = tx.send(());
            }
            h.server_task.abort();
            let lock_path = h.lockfile_path;
            let lock_token = h.token;
            let _ = tokio::task::spawn_blocking(move || {
                remove_ide_mcp_lockfile_if_owned(&lock_path, &lock_token);
            })
            .await;
        }
        if let Ok(mut info) = self.cleanup_info.lock() {
            *info = None;
        }
        if let Ok(mut ep) = self.endpoint_snapshot.lock() {
            *ep = None;
        }
        self.shared.clients.lock().await.clear();
        // Cancel any pending approvals so callers don't hang.
        let mut pending = self.shared.pending_approvals.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(false);
        }
        drop(pending);

        let status = self.status().await;
        let _ = self
            .shared
            .ui_event_tx
            .send(IdeMcpServerEvent::StatusChanged {
                status: status.clone(),
            });
        status
    }

    /// Synchronous cleanup invoked on Tauri `RunEvent::Exit` and `Drop`.
    pub fn stop_sync(&self) {
        let _ = self.shared.shutdown_watch.send_replace(true);
        if let Ok(mut info) = self.cleanup_info.lock()
            && let Some((path, token)) = info.take()
        {
            remove_ide_mcp_lockfile_if_owned(&path, &token);
        }
        if let Ok(mut ep) = self.endpoint_snapshot.lock() {
            *ep = None;
        }
    }

    /// Toggles whether write/execute IDE tools are advertised (always still gated by Trust + Approval)
    /// and notifies connected SSE clients via `notifications/tools/list_changed`.
    pub async fn set_allow_write_tools(&self, enabled: bool) -> IdeMcpServerStatus {
        let prev = self
            .shared
            .allow_write_tools
            .swap(enabled, Ordering::SeqCst);
        if prev != enabled {
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "notifications/tools/list_changed",
                "params": {}
            });
            let _ = self.shared.sse_tx.send(notif.to_string());
        }
        let status = self.status().await;
        let _ = self
            .shared
            .ui_event_tx
            .send(IdeMcpServerEvent::StatusChanged {
                status: status.clone(),
            });
        status
    }

    /// Resolves a pending interactive user approval prompt for a write/execute IDE MCP tool call.
    pub async fn respond_approval(&self, request_id: &str, approved: bool) -> bool {
        let sender = self
            .shared
            .pending_approvals
            .lock()
            .await
            .remove(request_id);
        if let Some(tx) = sender {
            tx.send(approved).is_ok()
        } else {
            false
        }
    }

    /// Returns the live status snapshot of the IDE MCP Server.
    pub async fn status(&self) -> IdeMcpServerStatus {
        let allow_write = self.shared.allow_write_tools.load(Ordering::SeqCst);
        let exposed_tool_count = list_active_ide_tools(allow_write).len();
        let total_calls = self.shared.total_calls.load(Ordering::SeqCst);

        let mut connected_clients: Vec<IdeMcpClientInfo> =
            self.shared.clients.lock().await.values().cloned().collect();
        connected_clients.sort_by_key(|a| a.connected_at_ms);

        let guard = self.running.lock().await;
        match guard.as_ref() {
            Some(h) => IdeMcpServerStatus {
                running: true,
                port: Some(h.port),
                url: Some(h.url.clone()),
                protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
                allow_write_tools: allow_write,
                lockfile_path: Some(h.lockfile_path.to_string_lossy().into_owned()),
                exposed_tool_count,
                connected_clients,
                total_calls,
            },
            None => IdeMcpServerStatus {
                running: false,
                port: None,
                url: None,
                protocol_version: MCP_LATEST_PROTOCOL_VERSION.to_string(),
                allow_write_tools: allow_write,
                lockfile_path: None,
                exposed_tool_count,
                connected_clients: Vec::new(),
                total_calls,
            },
        }
    }

    /// Returns a snapshot of the bounded call log (newest first).
    pub async fn call_log(&self) -> Vec<IdeMcpCallLogEntry> {
        self.shared
            .call_log
            .lock()
            .await
            .iter()
            .rev()
            .cloned()
            .collect()
    }

    /// Generates a ready-to-copy client configuration snippet for connecting to Dev Commander's
    /// IDE MCP Server (preferring the `dc mcp` stdio bridge so ephemeral ports and rotating session
    /// tokens are discovered automatically via the `0600` lockfile!).
    pub async fn build_client_config_snippet(
        &self,
        kind: McpClientSnippetKind,
    ) -> IdeMcpClientConfigSnippet {
        let status = self.status().await;
        let url_hint = status
            .url
            .as_deref()
            .unwrap_or("http://127.0.0.1:<port>/mcp");
        let dc_bin = resolve_dc_cli_display_command();

        match kind {
            McpClientSnippetKind::ClaudeCode => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "Claude Code CLI".to_string(),
                target_path_hint: "Run in terminal (or add to .mcp.json)".to_string(),
                format: "shell".to_string(),
                content: format!("claude mcp add --transport stdio dev-commander -- {dc_bin} mcp"),
                notes: format!(
                    "Uses `dc mcp` stdio bridge to discover the active IDE MCP endpoint ({url_hint}) and Bearer token automatically."
                ),
            },
            McpClientSnippetKind::Codex => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "OpenAI Codex CLI".to_string(),
                target_path_hint: "~/.codex/config.toml".to_string(),
                format: "toml".to_string(),
                content: format!(
                    "[mcp_servers.dev_commander]\ncommand = \"{dc_bin}\"\nargs = [\"mcp\"]\n"
                ),
                notes: format!(
                    "Connects Codex via `dc mcp` stdio bridge to {url_hint} with automatic lockfile token discovery."
                ),
            },
            McpClientSnippetKind::Cursor => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "Cursor".to_string(),
                target_path_hint: "~/.cursor/mcp.json".to_string(),
                format: "json".to_string(),
                content: serde_json::to_string_pretty(&json!({
                    "mcpServers": {
                        "dev-commander": {
                            "command": dc_bin,
                            "args": ["mcp"]
                        }
                    }
                }))
                .unwrap_or_default(),
                notes: "Add to ~/.cursor/mcp.json or project .cursor/mcp.json.".to_string(),
            },
            McpClientSnippetKind::VsCode => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "VS Code".to_string(),
                target_path_hint: ".vscode/mcp.json".to_string(),
                format: "json".to_string(),
                content: serde_json::to_string_pretty(&json!({
                    "servers": {
                        "dev-commander": {
                            "type": "stdio",
                            "command": dc_bin,
                            "args": ["mcp"]
                        }
                    }
                }))
                .unwrap_or_default(),
                notes: "Uses VS Code's `servers` schema with the `dc mcp` stdio bridge."
                    .to_string(),
            },
            McpClientSnippetKind::GenericMcpJson => IdeMcpClientConfigSnippet {
                client_kind: kind,
                title: "Generic .mcp.json".to_string(),
                target_path_hint: ".mcp.json".to_string(),
                format: "json".to_string(),
                content: serde_json::to_string_pretty(&json!({
                    "mcpServers": {
                        "dev-commander": {
                            "command": dc_bin,
                            "args": ["mcp"]
                        }
                    }
                }))
                .unwrap_or_default(),
                notes: format!(
                    "Works with any MCP client supporting stdio; live Streamable HTTP endpoint is {url_hint}."
                ),
            },
        }
    }
}

impl Drop for IdeMcpServerManager {
    fn drop(&mut self) {
        self.stop_sync();
    }
}

fn resolve_dc_cli_display_command() -> String {
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        #[cfg(windows)]
        let bin = dir.join("dc.exe");
        #[cfg(not(windows))]
        let bin = dir.join("dc");
        if bin.is_file() {
            return bin.to_string_lossy().into_owned();
        }
    }
    "dc".to_string()
}

// ---------------------------------------------------------------------------
// Minimal Hardened HTTP/1.1 + Streamable HTTP / SSE Server Implementation
// ---------------------------------------------------------------------------

struct ParsedHttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

enum BoundedLine {
    Eof,
    Line(String),
    TooLong,
    Timeout,
    IoError,
}

/// Reads a single `\n`-terminated UTF-8 line from `reader` with a hard pre-allocation byte cap
/// (`take(max_bytes + 1)`) and an async read timeout to defend against slowloris / unbounded-line DoS.
async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
    timeout_dur: Duration,
) -> BoundedLine {
    let mut buf = String::new();
    let limit = max_bytes.saturating_add(1) as u64;
    let res = tokio::time::timeout(timeout_dur, reader.take(limit).read_line(&mut buf)).await;
    match res {
        Err(_) => BoundedLine::Timeout,
        Ok(Err(_)) => BoundedLine::IoError,
        Ok(Ok(0)) => BoundedLine::Eof,
        Ok(Ok(n)) => {
            if n > max_bytes || (n == max_bytes && !buf.ends_with('\n')) {
                BoundedLine::TooLong
            } else {
                BoundedLine::Line(buf)
            }
        }
    }
}

async fn read_http_request(
    stream: &mut TcpStream,
) -> Result<ParsedHttpRequest, (u16, &'static str)> {
    let mut reader = BufReader::new(stream);
    let request_line =
        match read_bounded_line(&mut reader, MAX_REQUEST_LINE_BYTES, HTTP_READ_TIMEOUT).await {
            BoundedLine::Eof => return Err((400, "Empty connection")),
            BoundedLine::TooLong => return Err((414, "Request line too long")),
            BoundedLine::Timeout => return Err((408, "Request Timeout")),
            BoundedLine::IoError => return Err((400, "Failed to read request line")),
            BoundedLine::Line(line) => line,
        };

    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or((400, "Missing HTTP method"))?
        .to_string();
    let raw_target = parts.next().ok_or((400, "Missing HTTP target"))?;
    let path = raw_target
        .split('?')
        .next()
        .unwrap_or(raw_target)
        .to_string();

    let mut headers = HashMap::new();
    let mut total_header_bytes = request_line.len();
    let mut header_count = 0usize;
    loop {
        let remaining = MAX_HTTP_HEADER_BYTES.saturating_sub(total_header_bytes);
        if remaining == 0 {
            return Err((431, "HTTP headers too large"));
        }
        let line = match read_bounded_line(&mut reader, remaining, HTTP_READ_TIMEOUT).await {
            BoundedLine::Eof => break,
            BoundedLine::TooLong => return Err((431, "HTTP headers too large")),
            BoundedLine::Timeout => return Err((408, "Request Timeout")),
            BoundedLine::IoError => return Err((400, "Failed reading HTTP headers")),
            BoundedLine::Line(l) => l,
        };
        total_header_bytes += line.len();
        if total_header_bytes > MAX_HTTP_HEADER_BYTES {
            return Err((431, "HTTP headers too large"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_HTTP_HEADER_COUNT {
            return Err((431, "Too many HTTP headers"));
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let mut body = Vec::new();
    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    if is_chunked {
        loop {
            let size_line =
                match read_bounded_line(&mut reader, MAX_CHUNK_LINE_BYTES, HTTP_READ_TIMEOUT).await
                {
                    BoundedLine::Eof => break,
                    BoundedLine::TooLong => return Err((400, "Chunk size line too long")),
                    BoundedLine::Timeout => return Err((408, "Request Timeout")),
                    BoundedLine::IoError => return Err((400, "Invalid chunked body")),
                    BoundedLine::Line(l) => l,
                };
            let hex_part = size_line.trim().split(';').next().unwrap_or("").trim();
            let chunk_size =
                usize::from_str_radix(hex_part, 16).map_err(|_| (400, "Invalid chunk size"))?;
            if chunk_size == 0 {
                let _ =
                    read_bounded_line(&mut reader, MAX_CHUNK_LINE_BYTES, HTTP_READ_TIMEOUT).await;
                break;
            }
            if body.len().saturating_add(chunk_size) > MAX_HTTP_BODY_BYTES {
                return Err((413, "Request payload too large"));
            }
            let start = body.len();
            body.resize(start + chunk_size, 0);
            tokio::time::timeout(HTTP_READ_TIMEOUT, reader.read_exact(&mut body[start..]))
                .await
                .map_err(|_| (408, "Request Timeout"))?
                .map_err(|_| (400, "Truncated chunked payload"))?;
            let mut crlf = [0u8; 2];
            let _ = tokio::time::timeout(HTTP_READ_TIMEOUT, reader.read_exact(&mut crlf)).await;
        }
    } else if let Some(cl_str) = headers.get("content-length") {
        let content_len = cl_str
            .trim()
            .parse::<usize>()
            .map_err(|_| (400, "Invalid Content-Length"))?;
        if content_len > MAX_HTTP_BODY_BYTES {
            return Err((413, "Request payload too large"));
        }
        if content_len > 0 {
            body.resize(content_len, 0);
            tokio::time::timeout(HTTP_READ_TIMEOUT, reader.read_exact(&mut body))
                .await
                .map_err(|_| (408, "Request Timeout"))?
                .map_err(|_| (400, "Truncated request body"))?;
        }
    }

    Ok(ParsedHttpRequest {
        method,
        path,
        headers,
        body,
    })
}

async fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) {
    let mut header_buf = format!(
        "HTTP/1.1 {status_code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        header_buf.push_str(k);
        header_buf.push_str(": ");
        header_buf.push_str(v);
        header_buf.push_str("\r\n");
    }
    header_buf.push_str("\r\n");
    let _ = stream.write_all(header_buf.as_bytes()).await;
    if !body.is_empty() {
        let _ = stream.write_all(body).await;
    }
    let _ = stream.flush().await;
}

async fn handle_http_connection(
    mut stream: TcpStream,
    shared: Arc<SharedServerState>,
    expected_token: Arc<String>,
    host: Arc<dyn IdeMcpHost>,
) {
    let req = match read_http_request(&mut stream).await {
        Ok(r) => r,
        Err((code, msg)) => {
            let body = json!({ "error": msg }).to_string();
            write_http_response(
                &mut stream,
                code,
                http_reason(code),
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            )
            .await;
            return;
        }
    };

    // 1. Strict Origin check (DNS rebinding defense)
    let origin = req.headers.get("origin").map(String::as_str);
    if !validate_ide_server_origin(origin) {
        let body = json!({ "error": "Forbidden Origin header" }).to_string();
        write_http_response(
            &mut stream,
            403,
            "Forbidden",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
        .await;
        return;
    }

    // 2. Constant-time Bearer token authentication
    let provided_token = req
        .headers
        .get("authorization")
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(str::trim)
        .unwrap_or("");
    if !constant_time_eq(provided_token.as_bytes(), expected_token.as_bytes()) {
        let body = json!({ "error": "Unauthorized: invalid or missing Bearer token" }).to_string();
        write_http_response(
            &mut stream,
            401,
            "Unauthorized",
            &[
                ("Content-Type", "application/json"),
                ("WWW-Authenticate", "Bearer realm=\"dev-commander-ide\""),
            ],
            body.as_bytes(),
        )
        .await;
        return;
    }

    // 3. Only serve `/mcp` (and `/` alias)
    if req.path != "/mcp" && req.path != "/" {
        let body = json!({ "error": "Not Found" }).to_string();
        write_http_response(
            &mut stream,
            404,
            "Not Found",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
        .await;
        return;
    }

    // 4. Optional `MCP-Protocol-Version` header validation
    if let Some(proto_hdr) = req
        .headers
        .get("mcp-protocol-version")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !MCP_SUPPORTED_PROTOCOL_VERSIONS.contains(&proto_hdr)
    {
        let body = json!({
            "error": format!("Unsupported MCP-Protocol-Version '{proto_hdr}'")
        })
        .to_string();
        write_http_response(
            &mut stream,
            400,
            "Bad Request",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
        .await;
        return;
    }

    match req.method.as_str() {
        "POST" => handle_post_mcp(&mut stream, req, shared, host).await,
        "GET" => handle_get_mcp_sse(&mut stream, req, shared).await,
        "DELETE" => handle_delete_mcp(&mut stream, req, shared).await,
        _ => {
            let body = json!({ "error": "Method Not Allowed" }).to_string();
            write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                &[
                    ("Content-Type", "application/json"),
                    ("Allow", "POST, GET, DELETE"),
                ],
                body.as_bytes(),
            )
            .await;
        }
    }
}

async fn handle_get_mcp_sse(
    stream: &mut TcpStream,
    req: ParsedHttpRequest,
    shared: Arc<SharedServerState>,
) {
    let accepts_sse = req
        .headers
        .get("accept")
        .is_none_or(|a| a.contains("text/event-stream") || a.contains("*/*"));
    if !accepts_sse {
        write_http_response(
            stream,
            406,
            "Not Acceptable",
            &[("Content-Type", "application/json")],
            b"{\"error\":\"GET /mcp requires Accept: text/event-stream\"}",
        )
        .await;
        return;
    }

    let hdrs = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nMCP-Protocol-Version: {MCP_LATEST_PROTOCOL_VERSION}\r\n\r\n: connected\n\n"
    );
    if stream.write_all(hdrs.as_bytes()).await.is_err() {
        return;
    }
    let _ = stream.flush().await;

    let mut rx = shared.sse_tx.subscribe();
    let mut shutdown_rx = shared.shutdown_watch.subscribe();
    if *shutdown_rx.borrow() {
        return;
    }
    let mut keepalive = tokio::time::interval(Duration::from_secs(20));
    keepalive.tick().await;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            msg = rx.recv() => {
                match msg {
                    Ok(payload) => {
                        let frame = format!("event: message\ndata: {payload}\n\n");
                        if stream.write_all(frame.as_bytes()).await.is_err() {
                            break;
                        }
                        let _ = stream.flush().await;
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = keepalive.tick() => {
                if stream.write_all(b": keepalive\n\n").await.is_err() {
                    break;
                }
                let _ = stream.flush().await;
            }
        }
    }
}

async fn handle_delete_mcp(
    stream: &mut TcpStream,
    req: ParsedHttpRequest,
    shared: Arc<SharedServerState>,
) {
    if let Some(sid) = req.headers.get("mcp-session-id") {
        shared.clients.lock().await.remove(sid);
    }
    write_http_response(stream, 204, "No Content", &[], b"").await;
}

async fn handle_post_mcp(
    stream: &mut TcpStream,
    req: ParsedHttpRequest,
    shared: Arc<SharedServerState>,
    host: Arc<dyn IdeMcpHost>,
) {
    let parsed: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(err) => {
            let err_json = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {err}") }
            })
            .to_string();
            write_http_response(
                stream,
                400,
                "Bad Request",
                &[("Content-Type", "application/json")],
                err_json.as_bytes(),
            )
            .await;
            return;
        }
    };

    let method = parsed
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let id_opt = parsed.get("id").cloned();

    // JSON-RPC notifications (no `id`) -> 202 Accepted
    if id_opt.is_none()
        || id_opt.as_ref().is_some_and(Value::is_null) && method.starts_with("notifications/")
    {
        write_http_response(stream, 202, "Accepted", &[], b"").await;
        return;
    }

    let id = id_opt.unwrap_or(Value::Null);
    let session_id_hdr = req.headers.get("mcp-session-id").cloned();

    match method.as_str() {
        "initialize" => {
            let requested_version = parsed
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or(MCP_LATEST_PROTOCOL_VERSION);
            let negotiated = negotiate_server_protocol_version(requested_version);
            let client_name = parsed
                .get("params")
                .and_then(|p| p.get("clientInfo"))
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("mcp-client")
                .to_string();
            let client_version = parsed
                .get("params")
                .and_then(|p| p.get("clientInfo"))
                .and_then(|c| c.get("version"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            let new_sid = generate_random_hex(16).unwrap_or_else(|_| "session-default".to_string());
            let now = current_epoch_ms();
            shared.clients.lock().await.insert(
                new_sid.clone(),
                IdeMcpClientInfo {
                    session_id: new_sid.clone(),
                    client_name,
                    client_version,
                    protocol_version: negotiated.to_string(),
                    connected_at_ms: now,
                    last_seen_ms: now,
                    call_count: 0,
                },
            );

            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": true },
                        "resources": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "dev-commander-ide",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", &new_sid),
                    ("MCP-Protocol-Version", negotiated),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "ping" => {
            let resp_body = json!({ "jsonrpc": "2.0", "id": id, "result": {} }).to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "tools/list" => {
            let allow_write = shared.allow_write_tools.load(Ordering::SeqCst);
            let tools: Vec<Value> = ide_mcp_tool_catalog()
                .into_iter()
                .filter(|spec| allow_write || spec.descriptor.read_only)
                .map(|spec| {
                    json!({
                        "name": spec.descriptor.name,
                        "title": spec.descriptor.title,
                        "description": spec.descriptor.description,
                        "inputSchema": spec.input_schema,
                        "annotations": {
                            "readOnlyHint": spec.descriptor.read_only,
                            "destructiveHint": !spec.descriptor.read_only,
                            "openWorldHint": false
                        }
                    })
                })
                .collect();
            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "tools/call" => {
            let resp_val = handle_tools_call(
                &id,
                parsed.get("params"),
                session_id_hdr.as_deref(),
                &shared,
                &host,
            )
            .await;
            let resp_body = resp_val.to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "resources/list" => {
            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "resources": [
                        {
                            "uri": "ide://open-files",
                            "name": "Open Editor Files",
                            "description": "Live list of open buffers in Dev Commander",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "ide://diagnostics",
                            "name": "Workspace LSP Diagnostics",
                            "description": "Live LSP diagnostics across open/indexed workspace files",
                            "mimeType": "application/json"
                        }
                    ]
                }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        "resources/read" => {
            let uri = parsed
                .get("params")
                .and_then(|p| p.get("uri"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let mapped_tool = match uri {
                "ide://open-files" => Some("ide_get_open_files"),
                "ide://diagnostics" => Some("ide_get_diagnostics"),
                _ => None,
            };
            let resp_val = if let Some(tool) = mapped_tool {
                match host.call_tool(tool, json!({}), &shared.ui_event_tx).await {
                    Ok(val) => {
                        let text = redact_secrets_in_text(&value_to_display_text(&val));
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "contents": [{
                                    "uri": uri,
                                    "mimeType": "application/json",
                                    "text": text
                                }]
                            }
                        })
                    }
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32000, "message": redact_secrets_in_text(&err.message) }
                    }),
                }
            } else {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32602, "message": format!("Unknown IDE MCP resource: {uri}") }
                })
            };
            let resp_body = resp_val.to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
        other => {
            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("Unsupported MCP method: {other}")
                }
            })
            .to_string();
            write_http_response(
                stream,
                200,
                "OK",
                &[
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", MCP_LATEST_PROTOCOL_VERSION),
                ],
                resp_body.as_bytes(),
            )
            .await;
        }
    }
}

async fn handle_tools_call(
    id: &Value,
    params: Option<&Value>,
    session_id_hdr: Option<&str>,
    shared: &Arc<SharedServerState>,
    host: &Arc<dyn IdeMcpHost>,
) -> Value {
    let started = Instant::now();
    let tool_name = params
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let arguments = params
        .and_then(|p| p.get("arguments"))
        .cloned()
        .unwrap_or_else(|| json!({}));

    let sid = session_id_hdr.unwrap_or("stateless").to_string();
    let client_name = {
        let mut guard = shared.clients.lock().await;
        if let Some(client) = guard.get_mut(&sid) {
            client.last_seen_ms = current_epoch_ms();
            client.call_count = client.call_count.saturating_add(1);
            client.client_name.clone()
        } else {
            "external-client".to_string()
        }
    };

    let catalog = ide_mcp_tool_catalog();
    let Some(spec) = catalog.into_iter().find(|s| s.descriptor.name == tool_name) else {
        let msg = format!("Unknown IDE MCP tool: {tool_name}");
        record_call_log(
            shared,
            &sid,
            &client_name,
            tool_name,
            true,
            started,
            IdeMcpCallStatus::Error,
            Some(msg.clone()),
        )
        .await;
        return json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": msg }
        });
    };

    let read_only = spec.descriptor.read_only;
    // Git subprocess tools spawn `git` and must remain blocked in Restricted Mode (consistent
    // with all `git_*` IPC commands against `.git/config` filter/hook attacks).
    if matches!(
        tool_name,
        "ide_git_status" | "ide_git_diff" | "ide_git_log" | "ide_git_blame"
    ) {
        let trusted = host
            .active_workspace_root()
            .is_some_and(|ws| host.is_workspace_trusted(&ws));
        if !trusted {
            let msg = format!(
                "Tool '{tool_name}' blocked: git subprocess execution is disabled in Restricted Mode."
            );
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                true,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }
    }
    if !read_only {
        // 1. Write-tools opt-in check
        if !shared.allow_write_tools.load(Ordering::SeqCst) {
            let msg = format!(
                "Tool '{tool_name}' is write/execute and disabled by default. Enable write tools in Dev Commander MCP settings first."
            );
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                false,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }

        // 2. Authoritative Workspace Trust check (always blocked in Restricted Mode!)
        let trusted = host
            .active_workspace_root()
            .is_some_and(|ws| host.is_workspace_trusted(&ws));
        if !trusted {
            let msg =
                format!("Tool '{tool_name}' blocked: workspace is untrusted (Restricted Mode).");
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                false,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }

        // 3. Interactive User Approval Gate
        let req_num = shared.next_approval_id.fetch_add(1, Ordering::SeqCst);
        let request_id = format!("mcp-approve-{req_num}");
        let (tx, rx) = oneshot::channel::<bool>();
        shared
            .pending_approvals
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let args_preview = redact_secrets_in_text(
            &serde_json::to_string_pretty(&arguments).unwrap_or_else(|_| "{}".to_string()),
        );
        let approval_req = IdeMcpApprovalRequest {
            request_id: request_id.clone(),
            session_id: sid.clone(),
            client_name: client_name.clone(),
            tool_name: spec.descriptor.name.clone(),
            tool_title: spec.descriptor.title.clone(),
            summary: format!(
                "External MCP client '{}' wants to run '{}'",
                client_name, spec.descriptor.title
            ),
            arguments_preview: args_preview.chars().take(1200).collect(),
        };
        let _ = shared
            .ui_event_tx
            .send(IdeMcpServerEvent::ApprovalRequested {
                request: approval_req,
            });

        let approved = tokio::time::timeout(Duration::from_secs(APPROVAL_TIMEOUT_SECS), rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        shared.pending_approvals.lock().await.remove(&request_id);

        if !approved {
            let msg = format!("User denied execution of IDE MCP tool '{tool_name}'.");
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                false,
                started,
                IdeMcpCallStatus::Denied,
                Some(msg.clone()),
            )
            .await;
            return json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32001, "message": msg }
            });
        }
    }

    match host
        .call_tool(tool_name, arguments, &shared.ui_event_tx)
        .await
    {
        Ok(val) => {
            let clean_text = redact_secrets_in_text(&value_to_display_text(&val));
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                read_only,
                started,
                IdeMcpCallStatus::Ok,
                None,
            )
            .await;
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": clean_text }],
                    "structuredContent": redact_json_strings(val),
                    "isError": false
                }
            })
        }
        Err(err) => {
            let clean_err = redact_secrets_in_text(&err.message);
            record_call_log(
                shared,
                &sid,
                &client_name,
                tool_name,
                read_only,
                started,
                IdeMcpCallStatus::Error,
                Some(clean_err.clone()),
            )
            .await;
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": clean_err }],
                    "isError": true
                }
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn record_call_log(
    shared: &Arc<SharedServerState>,
    session_id: &str,
    client_name: &str,
    tool_name: &str,
    read_only: bool,
    started: Instant,
    status: IdeMcpCallStatus,
    error_message: Option<String>,
) {
    let call_num = shared.next_call_id.fetch_add(1, Ordering::SeqCst);
    shared.total_calls.fetch_add(1, Ordering::SeqCst);
    let entry = IdeMcpCallLogEntry {
        id: format!("call-{call_num}"),
        timestamp_ms: current_epoch_ms(),
        session_id: session_id.to_string(),
        client_name: client_name.to_string(),
        tool_name: tool_name.to_string(),
        read_only,
        duration_ms: started.elapsed().as_millis() as u64,
        status,
        error_message,
    };
    {
        let mut log = shared.call_log.lock().await;
        if log.len() >= MAX_CALL_LOG_ENTRIES {
            log.pop_front();
        }
        log.push_back(entry.clone());
    }
    let _ = shared
        .ui_event_tx
        .send(IdeMcpServerEvent::CallLogged { entry });
}

fn negotiate_server_protocol_version(requested: &str) -> &'static str {
    for &supported in MCP_SUPPORTED_PROTOCOL_VERSIONS {
        if supported == requested {
            return supported;
        }
    }
    MCP_LATEST_PROTOCOL_VERSION
}

fn value_to_display_text(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}

fn redact_json_strings(val: Value) -> Value {
    match val {
        Value::String(s) => Value::String(redact_secrets_in_text(&s)),
        Value::Array(arr) => Value::Array(arr.into_iter().map(redact_json_strings).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, redact_json_strings(v)))
                .collect(),
        ),
        other => other,
    }
}

fn http_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    }
}
