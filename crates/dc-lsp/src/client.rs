//! Generic async LSP client and multi-server workspace orchestrator.

use crate::discovery::DetectedServer;
use crate::protocol::{
    LspCallHierarchyResult, LspCodeAction, LspCodeLens, LspCompletionContext, LspCompletionItem,
    LspCompletionList, LspDiagnostic, LspDocumentSymbol, LspFileEvent, LspHover, LspInlayHint,
    LspLinkedEditingRanges, LspLocation, LspPosition, LspPrepareRenameResult, LspProgressStatus,
    LspRange, LspServerCapabilitiesSummary, LspServerKind, LspServerState, LspServerStatus,
    LspSignatureHelp, LspSymbolInformation, LspTextEdit, LspTypeHierarchyResult, LspWorkspaceEdit,
    TextDocumentContentChange, completion_item_to_lsp_wire, diagnostic_to_lsp_wire,
    encode_rpc_message, parse_call_hierarchy_calls, parse_call_hierarchy_item, parse_code_actions,
    parse_code_lenses, parse_completion_item, parse_completion_list, parse_document_symbols,
    parse_hover_response, parse_inlay_hints, parse_linked_editing_ranges, parse_location_response,
    parse_prepare_rename, parse_progress_params, parse_publish_diagnostics,
    parse_server_capabilities_summary, parse_signature_help, parse_text_edits,
    parse_type_hierarchy_item, parse_workspace_edit, parse_workspace_symbols, read_rpc_message,
};
use crate::semantic_tokens::{
    LspSemanticTokenLegend, LspSemanticTokensDeltaResponse, parse_semantic_token_legend,
    parse_semantic_tokens_response,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_CHANNEL_CAPACITY: usize = 256;
const MAX_RECENT_LOGS: usize = 200;
const MAX_AUTO_CRASH_RESTARTS: u32 = 3;
const SHUTDOWN_EXIT_GRACE: Duration = Duration::from_millis(300);

/// Live events emitted by an [`LspClient`] for streaming to the editor and Problems panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LspEvent {
    Diagnostics {
        kind: LspServerKind,
        uri: String,
        diagnostics: Vec<LspDiagnostic>,
    },
    Progress {
        kind: LspServerKind,
        progress: LspProgressStatus,
    },
    StatusChanged {
        status: LspServerStatus,
    },
    LogMessage {
        kind: LspServerKind,
        message: String,
    },
    ApplyEdit {
        kind: LspServerKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        edit: LspWorkspaceEdit,
    },
}

fn percent_encode_uri_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len() + 16);
    for (idx, &b) in bytes.iter().enumerate() {
        let is_unreserved =
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/');
        // Keep Windows drive colon `C:` unencoded at index 1 or index 2 after leading `/`
        let is_drive_colon = b == b':'
            && ((idx == 1 && bytes[0].is_ascii_alphabetic())
                || (idx == 2 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic()));
        if is_unreserved || is_drive_colon {
            out.push(b as char);
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn percent_decode_uri_path(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Converts a filesystem path into a standard RFC-3986 percent-encoded `file://` URI
/// across Unix and Windows (normalizing drive letters and escaping `#`, `?`, `%`, spaces, Unicode).
pub fn path_to_file_uri(path: &Path) -> String {
    let mut raw = path.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = raw.strip_prefix("//?/") {
        raw = stripped.to_owned();
    }
    let encoded = percent_encode_uri_path(&raw);
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// Converts a `file://` URI back into a local filesystem [`PathBuf`].
#[must_use]
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let stripped = uri
        .strip_prefix("file://localhost")
        .or_else(|| uri.strip_prefix("file://"))?;
    let without_query = stripped.split(['?', '#']).next().unwrap_or(stripped);
    let decoded = percent_decode_uri_path(without_query);
    let b = decoded.as_bytes();
    // Handle Windows drive URI `/C:/path` -> `C:/path`
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return Some(PathBuf::from(&decoded[1..]));
    }
    Some(PathBuf::from(decoded))
}

/// Maps an editor language ID (e.g. `"typescript"`, `"rust"`, `"html"`, `"sql"`) to its server kind.
pub fn server_kind_for_language_id(language_id: &str) -> Option<LspServerKind> {
    match language_id.trim().to_ascii_lowercase().as_str() {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "ts" | "tsx"
        | "js" | "jsx" | "mjs" | "cjs" => Some(LspServerKind::TypeScript),
        "angular" | "angular-html" => Some(LspServerKind::Angular),
        "vue" => Some(LspServerKind::Vue),
        "rust" | "rs" => Some(LspServerKind::RustAnalyzer),
        "java" => Some(LspServerKind::Java),
        "html" | "htm" => Some(LspServerKind::Html),
        "css" | "scss" | "less" => Some(LspServerKind::Css),
        "json" | "jsonc" => Some(LspServerKind::Json),
        "svelte" => Some(LspServerKind::Svelte),
        "sql" | "ddl" | "dml" => Some(LspServerKind::Sql),
        "python" | "py" | "pyi" | "pyw" => Some(LspServerKind::Python),
        _ => None,
    }
}

/// Maps a file path extension to its language server kind.
pub fn server_kind_for_path(path: &Path) -> Option<LspServerKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => {
            Some(LspServerKind::TypeScript)
        }
        "vue" => Some(LspServerKind::Vue),
        "rs" => Some(LspServerKind::RustAnalyzer),
        "java" => Some(LspServerKind::Java),
        "html" | "htm" => Some(LspServerKind::Html),
        "css" | "scss" | "less" => Some(LspServerKind::Css),
        "json" | "jsonc" => Some(LspServerKind::Json),
        "svelte" => Some(LspServerKind::Svelte),
        "sql" | "ddl" | "dml" => Some(LspServerKind::Sql),
        "py" | "pyi" | "pyw" => Some(LspServerKind::Python),
        _ => None,
    }
}

type PendingMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<DcResult<Value>>>>>;

/// Asynchronous JSON-RPC 2.0 Language Server Protocol client over stdio or in-memory streams.
pub struct LspClient {
    kind: LspServerKind,
    workspace_trusted: bool,
    next_id: AtomicU64,
    write_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    diagnostics: Arc<RwLock<BTreeMap<String, Vec<LspDiagnostic>>>>,
    status: Arc<RwLock<LspServerStatus>>,
    semantic_legend: Arc<RwLock<Option<LspSemanticTokenLegend>>>,
    capabilities_summary: Arc<RwLock<LspServerCapabilitiesSummary>>,
    active_completion_requests: Arc<AsyncMutex<HashMap<String, u64>>>,
    logs: Arc<RwLock<VecDeque<String>>>,
    python_path: Arc<RwLock<Option<String>>>,
    shutting_down: Arc<AtomicBool>,
    events: broadcast::Sender<LspEvent>,
    request_timeout: Duration,
    child: AsyncMutex<Option<Child>>,
    tasks: AsyncMutex<Vec<JoinHandle<()>>>,
}

impl LspClient {
    /// Creates an [`LspClient`] attached to any async `reader`/`writer` transport.
    ///
    /// Used both for spawned child process stdio pipes and deterministic in-memory
    /// `tokio::io::duplex` integration tests.
    pub fn from_io<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_trust(
            kind,
            name,
            reader,
            writer,
            workspace_root,
            binary_path,
            restart_count,
            true,
        )
    }

    /// Creates an [`LspClient`] with explicit Workspace Trust enforcement for `workspace/configuration`
    /// and `initialize` options (notably Eclipse `jdtls` Maven/Gradle import gating).
    #[allow(clippy::too_many_arguments)]
    pub fn from_io_with_trust<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        mut writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
        workspace_trusted: bool,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let pending: PendingMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let diagnostics = Arc::new(RwLock::new(BTreeMap::new()));
        let initial_status = LspServerStatus {
            kind,
            name: name.into(),
            state: LspServerState::Starting,
            binary_path,
            workspace_root,
            progress: None,
            message: Some("Starting language server...".to_owned()),
            restart_count,
        };
        let status = Arc::new(RwLock::new(initial_status));
        let semantic_legend = Arc::new(RwLock::new(None));
        let capabilities_summary = Arc::new(RwLock::new(LspServerCapabilitiesSummary::default()));
        let active_completion_requests = Arc::new(AsyncMutex::new(HashMap::new()));
        let logs = Arc::new(RwLock::new(VecDeque::with_capacity(MAX_RECENT_LOGS)));
        let python_path = Arc::new(RwLock::new(None::<String>));
        let shutting_down = Arc::new(AtomicBool::new(false));

        // Writer pump: serializes framed messages sequentially without holding locks across .await.
        let writer_handle = tokio::spawn(async move {
            while let Some(frame) = write_rx.recv().await {
                if writer.write_all(&frame).await.is_err() {
                    break;
                }
                if writer.flush().await.is_err() {
                    break;
                }
            }
            let _ = writer.shutdown().await;
        });

        // Reader pump: dispatches responses, diagnostics, $/progress, and server-initiated requests.
        let reader_pending = Arc::clone(&pending);
        let reader_diags = Arc::clone(&diagnostics);
        let reader_status = Arc::clone(&status);
        let reader_logs = Arc::clone(&logs);
        let reader_python_path = Arc::clone(&python_path);
        let reader_events = events.clone();
        let reader_write_tx = write_tx.clone();

        let reader_handle = tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            loop {
                match read_rpc_message(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(
                            kind,
                            workspace_trusted,
                            msg,
                            &reader_pending,
                            &reader_diags,
                            &reader_status,
                            &reader_logs,
                            &reader_python_path,
                            &reader_events,
                            &reader_write_tx,
                        )
                        .await;
                    }
                    Ok(None) => {
                        mark_transport_closed(
                            kind,
                            &reader_pending,
                            &reader_status,
                            &reader_events,
                        )
                        .await;
                        break;
                    }
                    Err(err) => {
                        mark_transport_error(
                            kind,
                            &err.message,
                            &reader_pending,
                            &reader_status,
                            &reader_events,
                        )
                        .await;
                        break;
                    }
                }
            }
        });

        Self {
            kind,
            workspace_trusted,
            next_id: AtomicU64::new(1),
            write_tx,
            pending,
            diagnostics,
            status,
            semantic_legend,
            capabilities_summary,
            active_completion_requests,
            logs,
            python_path,
            shutting_down,
            events,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            child: AsyncMutex::new(None),
            tasks: AsyncMutex::new(vec![writer_handle, reader_handle]),
        }
    }

    /// Spawns a discovered language server child process wired via stdio pipes (capturing stderr).
    pub fn spawn(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
    ) -> DcResult<Self> {
        Self::spawn_with_trust(server, workspace_root, restart_count, true)
    }

    /// Spawns a discovered language server child process with explicit Workspace Trust status.
    pub fn spawn_with_trust(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
        workspace_trusted: bool,
    ) -> DcResult<Self> {
        if server.kind == LspServerKind::Java
            && let Some(idx) = server.args.iter().position(|a| a == "-data")
            && let Some(data_dir) = server.args.get(idx + 1)
        {
            let _ = std::fs::create_dir_all(data_dir);
        }

        let mut cmd = Command::new(&server.command);
        cmd.args(&server.args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if server.kind == LspServerKind::Java
            && std::env::var_os("JAVA_HOME").is_none_or(|v| v.is_empty())
        {
            let env = crate::java_env::detect_java_environment(workspace_root, workspace_trusted);
            if let Some(jdk) = env.jdk
                && jdk.supported
            {
                cmd.env("JAVA_HOME", &jdk.java_home);
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|err| DcError::from_io(err, &server.command))?;
        let stdin = child.stdin.take().ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "failed to capture stdin for language server '{}'",
                    server.name
                ),
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "failed to capture stdout for language server '{}'",
                    server.name
                ),
            )
        })?;
        let stderr = child.stderr.take();

        let client = Self::from_io_with_trust(
            server.kind,
            server.name.clone(),
            stdout,
            stdin,
            Some(workspace_root.to_string_lossy().into_owned()),
            Some(server.command.to_string_lossy().into_owned()),
            restart_count,
            workspace_trusted,
        );

        if let Some(err_stream) = stderr {
            let log_buf = Arc::clone(&client.logs);
            let log_events = client.events.clone();
            let srv_kind = server.kind;
            let stderr_handle = tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream);
                let mut line = String::new();
                while let Ok(n) = reader.read_line(&mut line).await {
                    if n == 0 {
                        break;
                    }
                    let trimmed = line.trim_end().to_owned();
                    if !trimmed.is_empty() {
                        push_bounded_log(&log_buf, trimmed.clone());
                        let _ = log_events.send(LspEvent::LogMessage {
                            kind: srv_kind,
                            message: trimmed,
                        });
                    }
                    line.clear();
                }
            });
            if let Ok(mut guard) = client.tasks.try_lock() {
                guard.push(stderr_handle);
            }
        }

        if let Ok(mut guard) = client.child.try_lock() {
            *guard = Some(child);
        }
        Ok(client)
    }

    /// Configures the resolved Python interpreter path returned in `workspace/configuration`
    /// responses for `basedpyright`, `pyright`, and `pylsp`.
    pub fn set_python_path(&self, path: Option<String>) {
        let mut guard = match self.python_path.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = path;
    }

    /// Returns recent stderr / window/logMessage lines captured from this server.
    pub fn recent_logs(&self) -> Vec<String> {
        match self.logs.read() {
            Ok(guard) => guard.iter().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().iter().cloned().collect(),
        }
    }

    /// Returns the semantic token legend advertised by the server during `initialize`.
    pub fn semantic_token_legend(&self) -> Option<LspSemanticTokenLegend> {
        match self.semantic_legend.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Returns the completion, signature-help, and sync capabilities advertised by the server.
    pub fn capabilities_summary(&self) -> LspServerCapabilitiesSummary {
        match self.capabilities_summary.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Returns a new receiver for live LSP diagnostics, progress, and status events.
    pub fn subscribe(&self) -> broadcast::Receiver<LspEvent> {
        self.events.subscribe()
    }

    /// Returns the server kind managed by this client.
    pub const fn kind(&self) -> LspServerKind {
        self.kind
    }

    /// Returns a snapshot of the server's current lifecycle and indexing status.
    pub fn status(&self) -> LspServerStatus {
        match self.status.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Returns the latest diagnostics published for a single document URI.
    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        match self.diagnostics.read() {
            Ok(guard) => guard.get(uri).cloned().unwrap_or_default(),
            Err(poisoned) => poisoned.into_inner().get(uri).cloned().unwrap_or_default(),
        }
    }

    /// Returns all diagnostics currently tracked by this server across all documents.
    pub fn all_diagnostics(&self) -> Vec<LspDiagnostic> {
        let map = match self.diagnostics.read() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        map.values().flatten().cloned().collect()
    }

    /// Sends a raw JSON-RPC 2.0 request and awaits the correlated response.
    pub async fn send_request(&self, method: &str, params: Value) -> DcResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send_request_with_id(id, method, params).await
    }

    async fn send_request_with_id(&self, id: u64, method: &str, params: Value) -> DcResult<Value> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let framed = encode_rpc_message(&payload)?;
        let (tx, rx) = oneshot::channel();

        {
            let mut pending = self.pending.lock().await;
            pending.insert(id, tx);
        }

        if self.write_tx.send(framed).is_err() {
            let mut pending = self.pending.lock().await;
            pending.remove(&id);
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("LSP transport closed while sending '{method}'"),
            ));
        }

        match tokio::time::timeout(self.request_timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(DcError::new(
                DcErrorCode::Cancelled,
                format!("LSP server closed before replying to '{method}'"),
            )),
            Err(_) => {
                let mut pending = self.pending.lock().await;
                pending.remove(&id);
                Err(DcError::new(
                    DcErrorCode::Cancelled,
                    format!("LSP request '{method}' timed out"),
                ))
            }
        }
    }

    /// Cancels an in-flight JSON-RPC request via LSP `$/cancelRequest`.
    pub fn cancel_request(&self, id: u64) -> DcResult<()> {
        if let Ok(mut pending) = self.pending.try_lock()
            && let Some(tx) = pending.remove(&id)
        {
            let _ = tx.send(Err(DcError::new(
                DcErrorCode::Cancelled,
                format!("LSP request {id} cancelled"),
            )));
        }
        self.send_notification("$/cancelRequest", json!({ "id": id }))
    }

    /// Sends a JSON-RPC 2.0 notification (no response expected).
    pub fn send_notification(&self, method: &str, params: Value) -> DcResult<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let framed = encode_rpc_message(&payload)?;
        self.write_tx.send(framed).map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                format!("LSP transport closed while sending notification '{method}'"),
            )
        })
    }

    /// Performs the LSP `initialize` handshake followed by the `initialized` notification.
    pub async fn initialize(&self, workspace_root: &Path) -> DcResult<Value> {
        let root_uri = path_to_file_uri(workspace_root);
        let root_name = workspace_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace");

        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "Dev Commander",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root_uri,
            "workspaceFolders": [
                {
                    "uri": root_uri,
                    "name": root_name,
                }
            ],
            "capabilities": {
                "workspace": {
                    "applyEdit": true,
                    "configuration": true,
                    "workspaceEdit": { "documentChanges": true },
                    "workspaceFolders": true,
                    "didChangeWatchedFiles": { "dynamicRegistration": false },
                    "symbol": { "dynamicRegistration": false }
                },
                "window": {
                    "workDoneProgress": true
                },
                "textDocument": {
                    "synchronization": {
                        "didSave": true,
                        "willSave": false,
                        "dynamicRegistration": false
                    },
                    "completion": {
                        "completionItem": {
                            "snippetSupport": true,
                            "commitCharactersSupport": true,
                            "documentationFormat": ["markdown", "plaintext"],
                            "deprecatedSupport": true,
                            "preselectSupport": true,
                            "tagSupport": { "valueSet": [1] },
                            "insertReplaceSupport": true,
                            "labelDetailsSupport": true,
                            "resolveSupport": { "properties": ["documentation", "detail", "additionalTextEdits"] }
                        }
                    },
                    "hover": {
                        "contentFormat": ["markdown", "plaintext"]
                    },
                    "signatureHelp": {
                        "signatureInformation": {
                            "documentationFormat": ["markdown", "plaintext"],
                            "parameterInformation": { "labelOffsetSupport": true },
                            "activeParameterSupport": true
                        }
                    },
                    "declaration": { "linkSupport": true },
                    "definition": { "linkSupport": true },
                    "typeDefinition": { "linkSupport": true },
                    "references": {},
                    "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                    "codeLens": {},
                    "linkedEditingRange": {},
                    "callHierarchy": {},
                    "typeHierarchy": {},
                    "rename": { "prepareSupport": true },
                    "codeAction": {
                        "codeActionLiteralSupport": {
                            "codeActionKind": {
                                "valueSet": ["quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"]
                            }
                        }
                    },
                    "inlayHint": {},
                    "formatting": {},
                    "semanticTokens": {
                        "requests": {
                            "range": true,
                            "full": { "delta": true }
                        },
                        "tokenTypes": [
                            "namespace", "type", "class", "enum", "interface", "struct",
                            "typeParameter", "parameter", "variable", "property", "enumMember",
                            "event", "function", "method", "macro", "keyword", "modifier",
                            "comment", "string", "number", "regexp", "operator", "decorator"
                        ],
                        "tokenModifiers": [
                            "declaration", "definition", "readonly", "static", "deprecated",
                            "abstract", "async", "modification", "documentation", "defaultLibrary"
                        ],
                        "formats": ["relative"],
                        "multilineTokenSupport": false,
                        "overlappingTokenSupport": false
                    },
                    "publishDiagnostics": {
                        "tagSupport": { "valueSet": [1, 2] },
                        "relatedInformation": true
                    }
                }
            }
        });

        if self.kind == LspServerKind::Java
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert(
                "initializationOptions".to_owned(),
                json!({
                    "settings": {
                        "java": crate::java_env::java_lsp_settings_json(self.workspace_trusted)
                    },
                    "extendedClientCapabilities": {
                        "classFileContentsSupport": true
                    }
                }),
            );
        }

        let result = self.send_request("initialize", params).await?;
        if let Some(caps) = result.get("capabilities") {
            let summary = parse_server_capabilities_summary(caps);
            {
                let mut guard = match self.capabilities_summary.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard = summary;
            }
            if let Some(legend) = parse_semantic_token_legend(caps) {
                let mut guard = match self.semantic_legend.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard = Some(legend);
            }
        }
        self.send_notification("initialized", json!({}))?;
        self.update_status(|st| {
            st.state = LspServerState::Ready;
            st.workspace_root = Some(workspace_root.to_string_lossy().into_owned());
            st.message = Some("Ready".to_owned());
        });
        Ok(result)
    }

    /// Notifies the language server that a document has been opened in the editor.
    pub fn did_open(&self, uri: &str, language_id: &str, version: i32, text: &str) -> DcResult<()> {
        self.send_notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": version,
                    "text": text,
                }
            }),
        )
    }

    /// Sends incremental or full-document edits via `textDocument/didChange`.
    pub fn did_change(
        &self,
        uri: &str,
        version: i32,
        changes: Vec<TextDocumentContentChange>,
    ) -> DcResult<()> {
        let wire_changes: Vec<Value> = changes
            .into_iter()
            .map(|change| match change.range {
                Some(range) => json!({ "range": range, "text": change.text }),
                None => json!({ "text": change.text }),
            })
            .collect();

        self.send_notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": wire_changes,
            }),
        )
    }

    /// Notifies the language server that a document was saved.
    pub fn did_save(&self, uri: &str, text: Option<&str>) -> DcResult<()> {
        let params = match text {
            Some(content) => json!({ "textDocument": { "uri": uri }, "text": content }),
            None => json!({ "textDocument": { "uri": uri } }),
        };
        self.send_notification("textDocument/didSave", params)
    }

    /// Notifies the language server that a document was closed and clears cached diagnostics.
    pub fn did_close(&self, uri: &str) -> DcResult<()> {
        {
            let mut guard = match self.diagnostics.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(uri);
        }
        self.send_notification(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        )
    }

    /// Requests completion items at `position` with optional LSP 3.17 [`LspCompletionContext`].
    ///
    /// Automatically sends `$/cancelRequest` for any earlier in-flight completion request on the
    /// same `uri`.
    pub async fn request_completion_with_context(
        &self,
        uri: &str,
        position: LspPosition,
        context: Option<LspCompletionContext>,
    ) -> DcResult<LspCompletionList> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let previous_id = {
            let mut active = self.active_completion_requests.lock().await;
            active.insert(uri.to_owned(), id)
        };
        if let Some(prev_id) = previous_id {
            {
                let mut pending = self.pending.lock().await;
                if let Some(tx) = pending.remove(&prev_id) {
                    let _ = tx.send(Err(DcError::new(
                        DcErrorCode::Cancelled,
                        format!("superseded completion request {prev_id}"),
                    )));
                }
            }
            let _ = self.send_notification("$/cancelRequest", json!({ "id": prev_id }));
        }

        let mut params = json!({
            "textDocument": { "uri": uri },
            "position": position,
        });
        if let Some(ctx) = context
            && let Some(map) = params.as_object_mut()
        {
            let mut ctx_obj = serde_json::Map::new();
            ctx_obj.insert("triggerKind".to_owned(), json!(ctx.trigger_kind));
            if let Some(ch) = ctx.trigger_character {
                ctx_obj.insert("triggerCharacter".to_owned(), Value::String(ch));
            }
            map.insert("context".to_owned(), Value::Object(ctx_obj));
        }

        let res = self
            .send_request_with_id(id, "textDocument/completion", params)
            .await;

        {
            let mut active = self.active_completion_requests.lock().await;
            if active.get(uri).copied() == Some(id) {
                active.remove(uri);
            }
        }

        Ok(parse_completion_list(&res?))
    }

    /// Requests completion items at `position`.
    pub async fn request_completion(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspCompletionItem>> {
        self.request_completion_with_context(uri, position, None)
            .await
            .map(|list| list.items)
    }

    /// Resolves additional metadata (`documentation`, `detail`, `additionalTextEdits`, `textEdit`)
    /// for a completion item via `completionItem/resolve`.
    pub async fn resolve_completion_item(
        &self,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        let wire = completion_item_to_lsp_wire(item);
        let res = self.send_request("completionItem/resolve", wire).await?;
        let Some(mut resolved) = parse_completion_item(&res) else {
            return Ok(item.clone());
        };
        if resolved.label_details.is_none() {
            resolved.label_details.clone_from(&item.label_details);
        }
        if resolved.detail.is_none() {
            resolved.detail.clone_from(&item.detail);
        }
        if resolved.documentation.is_none() {
            resolved.documentation.clone_from(&item.documentation);
        }
        if resolved.sort_text.is_none() {
            resolved.sort_text.clone_from(&item.sort_text);
        }
        if resolved.filter_text.is_none() {
            resolved.filter_text.clone_from(&item.filter_text);
        }
        if resolved.insert_text.is_none() {
            resolved.insert_text.clone_from(&item.insert_text);
        }
        if resolved.insert_text_format.is_none() {
            resolved.insert_text_format = item.insert_text_format;
        }
        if resolved.text_edit.is_none() {
            resolved.text_edit.clone_from(&item.text_edit);
        }
        if resolved.additional_text_edits.is_empty() && !item.additional_text_edits.is_empty() {
            resolved
                .additional_text_edits
                .clone_from(&item.additional_text_edits);
        }
        if resolved.commit_characters.is_empty() && !item.commit_characters.is_empty() {
            resolved
                .commit_characters
                .clone_from(&item.commit_characters);
        }
        if resolved.data.is_none() {
            resolved.data.clone_from(&item.data);
        }
        resolved.preselect |= item.preselect;
        resolved.deprecated |= item.deprecated;
        Ok(resolved)
    }

    /// Requests hover documentation at `position`.
    pub async fn request_hover(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspHover>> {
        let res = self
            .send_request(
                "textDocument/hover",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_hover_response(&res))
    }

    /// Requests symbol definition location(s) at `position`.
    pub async fn request_definition(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let res = self
            .send_request(
                "textDocument/definition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_location_response(&res))
    }

    /// Requests symbol declaration location(s) via `textDocument/declaration`.
    pub async fn request_declaration(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let res = self
            .send_request(
                "textDocument/declaration",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_location_response(&res))
    }

    /// Requests symbol type definition location(s) via `textDocument/typeDefinition`.
    pub async fn request_type_definition(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let res = self
            .send_request(
                "textDocument/typeDefinition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_location_response(&res))
    }

    /// Requests full semantic tokens for `uri` via `textDocument/semanticTokens/full`.
    pub async fn request_semantic_tokens_full(
        &self,
        uri: &str,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let res = self
            .send_request(
                "textDocument/semanticTokens/full",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Requests incremental semantic token deltas via `textDocument/semanticTokens/full/delta`.
    pub async fn request_semantic_tokens_delta(
        &self,
        uri: &str,
        previous_result_id: &str,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let res = self
            .send_request(
                "textDocument/semanticTokens/full/delta",
                json!({
                    "textDocument": { "uri": uri },
                    "previousResultId": previous_result_id,
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Requests semantic tokens for a specific viewport `range` via `textDocument/semanticTokens/range`.
    pub async fn request_semantic_tokens_range(
        &self,
        uri: &str,
        range: LspRange,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let res = self
            .send_request(
                "textDocument/semanticTokens/range",
                json!({
                    "textDocument": { "uri": uri },
                    "range": range,
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Requests all references to the symbol at `position`.
    pub async fn request_references(
        &self,
        uri: &str,
        position: LspPosition,
        include_declaration: bool,
    ) -> DcResult<Vec<LspLocation>> {
        let res = self
            .send_request(
                "textDocument/references",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                    "context": { "includeDeclaration": include_declaration },
                }),
            )
            .await?;
        Ok(parse_location_response(&res))
    }

    /// Requests workspace-wide symbol rename edits at `position`.
    pub async fn request_rename(
        &self,
        uri: &str,
        position: LspPosition,
        new_name: &str,
    ) -> DcResult<Option<LspWorkspaceEdit>> {
        let res = self
            .send_request(
                "textDocument/rename",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                    "newName": new_name,
                }),
            )
            .await?;
        Ok(parse_workspace_edit(&res))
    }

    /// Requests quick fixes and refactorings for `range` and matching diagnostics.
    pub async fn request_code_actions(
        &self,
        uri: &str,
        range: LspRange,
        diagnostics: &[LspDiagnostic],
    ) -> DcResult<Vec<LspCodeAction>> {
        let wire_diags: Vec<Value> = diagnostics.iter().map(diagnostic_to_lsp_wire).collect();
        let res = self
            .send_request(
                "textDocument/codeAction",
                json!({
                    "textDocument": { "uri": uri },
                    "range": range,
                    "context": { "diagnostics": wire_diags },
                }),
            )
            .await?;
        Ok(parse_code_actions(&res))
    }

    /// Requests type and parameter inlay hints for `range`.
    pub async fn request_inlay_hints(
        &self,
        uri: &str,
        range: LspRange,
    ) -> DcResult<Vec<LspInlayHint>> {
        let res = self
            .send_request(
                "textDocument/inlayHint",
                json!({
                    "textDocument": { "uri": uri },
                    "range": range,
                }),
            )
            .await?;
        Ok(parse_inlay_hints(&res))
    }

    /// Requests document formatting edits via `textDocument/formatting`.
    pub async fn request_formatting(
        &self,
        uri: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> DcResult<Vec<LspTextEdit>> {
        let res = self
            .send_request(
                "textDocument/formatting",
                json!({
                    "textDocument": { "uri": uri },
                    "options": {
                        "tabSize": tab_size,
                        "insertSpaces": insert_spaces,
                    },
                }),
            )
            .await?;
        Ok(parse_text_edits(&res))
    }

    /// Requests signature help at `position` via `textDocument/signatureHelp`.
    pub async fn request_signature_help(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspSignatureHelp>> {
        let res = self
            .send_request(
                "textDocument/signatureHelp",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_signature_help(&res))
    }

    /// Validates whether the symbol at `position` can be renamed via `textDocument/prepareRename`.
    pub async fn request_prepare_rename(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspPrepareRenameResult>> {
        let res = self
            .send_request(
                "textDocument/prepareRename",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_prepare_rename(&res))
    }

    /// Requests actionable CodeLenses via `textDocument/codeLens`.
    pub async fn request_code_lens(&self, uri: &str) -> DcResult<Vec<LspCodeLens>> {
        let res = self
            .send_request(
                "textDocument/codeLens",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_code_lenses(&res))
    }

    /// Requests hierarchical document symbols via `textDocument/documentSymbol`.
    pub async fn request_document_symbol(&self, uri: &str) -> DcResult<Vec<LspDocumentSymbol>> {
        let res = self
            .send_request(
                "textDocument/documentSymbol",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_document_symbols(&res))
    }

    /// Queries workspace symbols via `workspace/symbol`.
    pub async fn request_workspace_symbol(
        &self,
        query: &str,
    ) -> DcResult<Vec<LspSymbolInformation>> {
        let res = self
            .send_request(
                "workspace/symbol",
                json!({
                    "query": query,
                }),
            )
            .await?;
        Ok(parse_workspace_symbols(&res))
    }

    /// Prepares call hierarchy at `position` and fetches incoming + outgoing calls.
    pub async fn request_call_hierarchy(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<LspCallHierarchyResult> {
        let prepared = self
            .send_request(
                "textDocument/prepareCallHierarchy",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        let Some(first_raw) = prepared.as_array().and_then(|arr| arr.first()).cloned() else {
            return Ok(LspCallHierarchyResult::default());
        };
        let Some(root) = parse_call_hierarchy_item(&first_raw) else {
            return Ok(LspCallHierarchyResult::default());
        };
        let incoming_raw = self
            .send_request("callHierarchy/incomingCalls", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let outgoing_raw = self
            .send_request("callHierarchy/outgoingCalls", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        Ok(LspCallHierarchyResult {
            root: Some(root),
            incoming: parse_call_hierarchy_calls(&incoming_raw, "from"),
            outgoing: parse_call_hierarchy_calls(&outgoing_raw, "to"),
        })
    }

    /// Prepares type hierarchy at `position` and fetches supertypes + subtypes.
    pub async fn request_type_hierarchy(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<LspTypeHierarchyResult> {
        let prepared = self
            .send_request(
                "textDocument/prepareTypeHierarchy",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        let Some(first_raw) = prepared.as_array().and_then(|arr| arr.first()).cloned() else {
            return Ok(LspTypeHierarchyResult::default());
        };
        let Some(root) = parse_type_hierarchy_item(&first_raw) else {
            return Ok(LspTypeHierarchyResult::default());
        };
        let super_raw = self
            .send_request("typeHierarchy/supertypes", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let sub_raw = self
            .send_request("typeHierarchy/subtypes", json!({ "item": first_raw }))
            .await
            .unwrap_or(Value::Null);
        let supertypes = super_raw
            .as_array()
            .map(|a| a.iter().filter_map(parse_type_hierarchy_item).collect())
            .unwrap_or_default();
        let subtypes = sub_raw
            .as_array()
            .map(|a| a.iter().filter_map(parse_type_hierarchy_item).collect())
            .unwrap_or_default();
        Ok(LspTypeHierarchyResult {
            root: Some(root),
            supertypes,
            subtypes,
        })
    }

    /// Requests linked editing ranges via `textDocument/linkedEditingRange`.
    pub async fn request_linked_editing_range(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspLinkedEditingRanges>> {
        let res = self
            .send_request(
                "textDocument/linkedEditingRange",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_linked_editing_ranges(&res))
    }

    /// Sends a `workspace/didChangeWatchedFiles` notification.
    pub fn did_change_watched_files(&self, changes: &[LspFileEvent]) -> DcResult<()> {
        let wire: Vec<Value> = changes
            .iter()
            .map(|ev| {
                json!({
                    "uri": ev.uri,
                    "type": ev.change_type as u32,
                })
            })
            .collect();
        self.send_notification(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": wire }),
        )
    }

    /// Sends Eclipse `jdtls` custom `java/classFileContents` request for a read-only `jdt://` URI.
    ///
    /// Never writes decompiled class contents to disk; returns `Ok(None)` if the server returns null.
    pub async fn request_java_classfile_contents(&self, uri: &str) -> DcResult<Option<String>> {
        let trimmed = uri.trim();
        if !trimmed.starts_with("jdt://") {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("java/classFileContents requires a jdt:// URI, got '{trimmed}'"),
            ));
        }
        let result = self
            .send_request("java/classFileContents", json!({ "uri": trimmed }))
            .await?;
        Ok(result.as_str().map(ToOwned::to_owned))
    }

    /// Performs an orderly LSP `shutdown` request followed by a flushed `exit` notification,
    /// giving the child process a short grace window before forcing termination.
    pub async fn shutdown(&self) -> DcResult<()> {
        self.shutting_down.store(true, Ordering::SeqCst);
        let shutdown_result = self.send_request("shutdown", Value::Null).await;
        let _ = self.send_notification("exit", Value::Null);

        self.update_status(|st| {
            st.state = LspServerState::Stopped;
            st.progress = None;
            st.message = Some("Stopped".to_owned());
        });

        // Allow writer pump to flush the `exit` notification before stopping child/tasks.
        tokio::time::sleep(Duration::from_millis(25)).await;

        {
            let mut child_guard = self.child.lock().await;
            if let Some(mut child) = child_guard.take()
                && tokio::time::timeout(SHUTDOWN_EXIT_GRACE, child.wait())
                    .await
                    .is_err()
            {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }

        {
            let mut tasks = self.tasks.lock().await;
            for handle in tasks.drain(..) {
                handle.abort();
            }
        }

        shutdown_result.map(|_| ())
    }

    fn update_status(&self, f: impl FnOnce(&mut LspServerStatus)) {
        let snapshot = {
            let mut guard = match self.status.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            f(&mut guard);
            guard.clone()
        };
        let _ = self
            .events
            .send(LspEvent::StatusChanged { status: snapshot });
    }
}

/// Builds a 1:1 `workspace/configuration` JSON array tailored to each [`LspServerKind`].
pub fn build_workspace_configuration_response(kind: LspServerKind, params: &Value) -> Value {
    build_workspace_configuration_response_full(kind, params, None, true)
}

/// Builds a 1:1 `workspace/configuration` JSON array tailored to each [`LspServerKind`],
/// optionally injecting a discovered `python_path` for Python language servers.
pub fn build_workspace_configuration_response_with_python(
    kind: LspServerKind,
    params: &Value,
    python_path: Option<&str>,
) -> Value {
    build_workspace_configuration_response_full(kind, params, python_path, true)
}

/// Builds a 1:1 `workspace/configuration` JSON array with explicit Workspace Trust enforcement.
pub fn build_workspace_configuration_response_with_trust(
    kind: LspServerKind,
    params: &Value,
    workspace_trusted: bool,
) -> Value {
    build_workspace_configuration_response_full(kind, params, None, workspace_trusted)
}

/// Builds a 1:1 `workspace/configuration` JSON array with both Python path and Workspace Trust.
pub fn build_workspace_configuration_response_full(
    kind: LspServerKind,
    params: &Value,
    python_path: Option<&str>,
    workspace_trusted: bool,
) -> Value {
    let Some(items) = params.get("items").and_then(Value::as_array) else {
        return Value::Array(Vec::new());
    };
    let values: Vec<Value> = items
        .iter()
        .map(|item| {
            let section = item.get("section").and_then(Value::as_str).unwrap_or("");
            workspace_configuration_value(kind, section, python_path, workspace_trusted)
        })
        .collect();
    Value::Array(values)
}

fn typescript_suggest_config() -> Value {
    json!({
        "autoImports": true,
        "completeFunctionCalls": false
    })
}

fn typescript_preferences_config() -> Value {
    json!({
        "includeCompletionsForModuleExports": true,
        "includeCompletionsWithInsertText": true
    })
}

fn typescript_language_config() -> Value {
    json!({
        "suggest": typescript_suggest_config(),
        "preferences": typescript_preferences_config()
    })
}

fn rust_analyzer_completion_config() -> Value {
    json!({
        "autoimport": { "enable": true },
        "postfix": { "enable": true },
        "callable": { "snippets": "fill_arguments" }
    })
}

fn python_analysis_config() -> Value {
    json!({
        "autoImportCompletions": true,
        "typeCheckingMode": "standard",
        "useLibraryCodeForTypes": true,
        "inlayHints": {
            "variableTypes": true,
            "functionReturnTypes": true,
            "callArgumentNames": true,
            "pytestParameters": true
        }
    })
}

fn python_language_config(python_path: Option<&str>) -> Value {
    let mut obj = serde_json::Map::new();
    if let Some(path) = python_path
        && !path.trim().is_empty()
    {
        obj.insert("pythonPath".to_owned(), Value::String(path.to_owned()));
    }
    obj.insert("analysis".to_owned(), python_analysis_config());
    Value::Object(obj)
}

fn workspace_configuration_value(
    kind: LspServerKind,
    section: &str,
    python_path: Option<&str>,
    workspace_trusted: bool,
) -> Value {
    match kind {
        LspServerKind::TypeScript => match section {
            "" => json!({
                "typescript": typescript_language_config(),
                "javascript": typescript_language_config(),
                "vtsls": {
                    "autoUseWorkspaceTsdk": true,
                    "experimental": {
                        "completion": { "enableServerSideFuzzyMatch": true }
                    }
                }
            }),
            "typescript" | "javascript" => typescript_language_config(),
            "typescript.suggest" | "javascript.suggest" => typescript_suggest_config(),
            "typescript.preferences" | "javascript.preferences" => typescript_preferences_config(),
            "vtsls" => json!({
                "autoUseWorkspaceTsdk": true,
                "experimental": {
                    "completion": { "enableServerSideFuzzyMatch": true }
                }
            }),
            _ => Value::Null,
        },
        LspServerKind::RustAnalyzer => match section {
            "" | "rust-analyzer" => json!({
                "completion": rust_analyzer_completion_config()
            }),
            "rust-analyzer.completion" => rust_analyzer_completion_config(),
            "rust-analyzer.completion.autoimport" => json!({ "enable": true }),
            "rust-analyzer.completion.postfix" => json!({ "enable": true }),
            "rust-analyzer.completion.callable" => json!({ "snippets": "fill_arguments" }),
            _ => Value::Null,
        },
        LspServerKind::Python => match section {
            "" => json!({
                "python": python_language_config(python_path),
                "basedpyright": {
                    "analysis": python_analysis_config()
                },
                "pyright": {
                    "analysis": python_analysis_config()
                }
            }),
            "python" => python_language_config(python_path),
            "python.analysis" | "basedpyright.analysis" | "pyright.analysis" => {
                python_analysis_config()
            }
            "basedpyright" | "pyright" => json!({
                "analysis": python_analysis_config()
            }),
            _ => Value::Null,
        },
        LspServerKind::PythonRuff => match section {
            "" | "ruff" => json!({
                "organizeImports": true,
                "fixAll": true
            }),
            _ => Value::Null,
        },
        LspServerKind::Java => {
            let java_cfg = crate::java_env::java_lsp_settings_json(workspace_trusted);
            match section {
                "" => json!({ "java": java_cfg }),
                "java" => java_cfg,
                "java.autobuild" => java_cfg["autobuild"].clone(),
                "java.completion" => java_cfg["completion"].clone(),
                "java.import" => java_cfg["import"].clone(),
                "java.import.maven" => java_cfg["import"]["maven"].clone(),
                "java.import.gradle" => java_cfg["import"]["gradle"].clone(),
                "java.signatureHelp" => java_cfg["signatureHelp"].clone(),
                "java.inlayHints" => java_cfg["inlayHints"].clone(),
                "java.inlayHints.parameterNames" => {
                    java_cfg["inlayHints"]["parameterNames"].clone()
                }
                "java.sources" => java_cfg["sources"].clone(),
                _ => Value::Null,
            }
        }
        _ => Value::Null,
    }
}

fn push_bounded_log(logs: &Arc<RwLock<VecDeque<String>>>, line: String) {
    let mut guard = match logs.write() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if guard.len() >= MAX_RECENT_LOGS {
        guard.pop_front();
    }
    guard.push_back(line);
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_incoming_message(
    kind: LspServerKind,
    workspace_trusted: bool,
    msg: Value,
    pending: &PendingMap,
    diagnostics: &Arc<RwLock<BTreeMap<String, Vec<LspDiagnostic>>>>,
    status: &Arc<RwLock<LspServerStatus>>,
    logs: &Arc<RwLock<VecDeque<String>>>,
    python_path: &Arc<RwLock<Option<String>>>,
    events: &broadcast::Sender<LspEvent>,
    write_tx: &mpsc::UnboundedSender<Vec<u8>>,
) {
    let has_id = msg.get("id").is_some();
    let method = msg.get("method").and_then(Value::as_str);

    // 1. Response to a client-initiated request (has `id`, no `method`).
    if has_id && method.is_none() {
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            let sender = {
                let mut guard = pending.lock().await;
                guard.remove(&id)
            };
            if let Some(tx) = sender {
                let outcome = if let Some(err) = msg.get("error") {
                    let message = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("LSP server returned an error");
                    Err(DcError::new(DcErrorCode::Internal, message))
                } else {
                    Ok(msg.get("result").cloned().unwrap_or(Value::Null))
                };
                let _ = tx.send(outcome);
            }
        }
        return;
    }

    // 2. Server-initiated request (has both `id` and `method`).
    if has_id && let Some(req_method) = method {
        let params = msg.get("params").unwrap_or(&Value::Null);
        let response_result = match req_method {
            // LSP 3.17 requires the returned array to match `params.items.len()` 1:1.
            "workspace/configuration" => {
                let resolved_py = match python_path.read() {
                    Ok(g) => g.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                };
                build_workspace_configuration_response_full(
                    kind,
                    params,
                    resolved_py.as_deref(),
                    workspace_trusted,
                )
            }
            "workspace/applyEdit" => {
                let label = params
                    .get("label")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                if let Some(edit) = params.get("edit").and_then(parse_workspace_edit) {
                    let _ = events.send(LspEvent::ApplyEdit { kind, label, edit });
                    json!({ "applied": true })
                } else {
                    json!({ "applied": false, "failureReason": "empty workspace edit" })
                }
            }
            _ => Value::Null,
        };
        let reply = json!({
            "jsonrpc": "2.0",
            "id": msg.get("id").cloned().unwrap_or(Value::Null),
            "result": response_result,
        });
        if let Ok(framed) = encode_rpc_message(&reply) {
            let _ = write_tx.send(framed);
        }
        return;
    }

    // 3. Server notification (has `method`, no `id`).
    let Some(notif_method) = method else {
        return;
    };
    let params = msg.get("params").unwrap_or(&Value::Null);

    match notif_method {
        "textDocument/publishDiagnostics" => {
            if let Some((uri, items)) = parse_publish_diagnostics(params) {
                {
                    let mut guard = match diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if items.is_empty() {
                        guard.remove(&uri);
                    } else {
                        guard.insert(uri.clone(), items.clone());
                    }
                }
                let _ = events.send(LspEvent::Diagnostics {
                    kind,
                    uri,
                    diagnostics: items,
                });
            }
        }
        "$/progress" => {
            if let Some(progress) = parse_progress_params(params) {
                let snapshot = {
                    let mut guard = match status.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if progress.done {
                        guard.state = LspServerState::Ready;
                        guard.progress = None;
                        guard.message = Some("Ready".to_owned());
                    } else {
                        guard.state = LspServerState::Indexing;
                        guard.message = progress
                            .message
                            .clone()
                            .or_else(|| Some(progress.title.clone()));
                        guard.progress = Some(progress.clone());
                    }
                    guard.clone()
                };
                let _ = events.send(LspEvent::Progress { kind, progress });
                let _ = events.send(LspEvent::StatusChanged { status: snapshot });
            }
        }
        "window/logMessage" | "window/showMessage" => {
            if let Some(message) = params.get("message").and_then(Value::as_str) {
                push_bounded_log(logs, message.to_owned());
                let _ = events.send(LspEvent::LogMessage {
                    kind,
                    message: message.to_owned(),
                });
            }
        }
        _ => {}
    }
}

async fn mark_transport_closed(
    _kind: LspServerKind,
    pending: &PendingMap,
    status: &Arc<RwLock<LspServerStatus>>,
    events: &broadcast::Sender<LspEvent>,
) {
    let mut guard = pending.lock().await;
    for (_, tx) in guard.drain() {
        let _ = tx.send(Err(DcError::new(
            DcErrorCode::IoError,
            "LSP server exited unexpectedly",
        )));
    }
    drop(guard);

    let snapshot = {
        let mut st = match status.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if st.state != LspServerState::Stopped {
            st.state = LspServerState::Stopped;
            st.progress = None;
            st.message = Some("Disconnected".to_owned());
        }
        st.clone()
    };
    let _ = events.send(LspEvent::StatusChanged { status: snapshot });
}

async fn mark_transport_error(
    _kind: LspServerKind,
    error_message: &str,
    pending: &PendingMap,
    status: &Arc<RwLock<LspServerStatus>>,
    events: &broadcast::Sender<LspEvent>,
) {
    let mut guard = pending.lock().await;
    for (_, tx) in guard.drain() {
        let _ = tx.send(Err(DcError::new(DcErrorCode::IoError, error_message)));
    }
    drop(guard);

    let snapshot = {
        let mut st = match status.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        st.state = LspServerState::Error;
        st.progress = None;
        st.message = Some(error_message.to_owned());
        st.clone()
    };
    let _ = events.send(LspEvent::StatusChanged { status: snapshot });
}

/// Manages multiple active language servers across a workspace (`TypeScript`, `Angular`,
/// `Vue`, `RustAnalyzer`, `Html`, `Css`, `Json`, `Tailwind`, `Svelte`, `Sql`),
/// handling discovery, backoff crash restarts, event aggregation, and logs.
pub struct LspOrchestrator {
    clients: RwLock<BTreeMap<LspServerKind, Arc<LspClient>>>,
    restart_counts: RwLock<BTreeMap<LspServerKind, u32>>,
    launch_configs: RwLock<BTreeMap<LspServerKind, (PathBuf, bool)>>,
    events: broadcast::Sender<LspEvent>,
}

impl Default for LspOrchestrator {
    fn default() -> Self {
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY * 2);
        Self {
            clients: RwLock::new(BTreeMap::new()),
            restart_counts: RwLock::new(BTreeMap::new()),
            launch_configs: RwLock::new(BTreeMap::new()),
            events,
        }
    }
}

impl LspOrchestrator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribes to aggregated live LSP events across all managed servers.
    pub fn subscribe(&self) -> broadcast::Receiver<LspEvent> {
        self.events.subscribe()
    }

    /// Attaches an already-constructed [`LspClient`] and relays its events into the orchestrator bus.
    pub fn register_client(&self, kind: LspServerKind, client: Arc<LspClient>) {
        let mut rx = client.subscribe();
        let bus = self.events.clone();
        tokio::spawn(async move {
            while let Ok(ev) = rx.recv().await {
                let _ = bus.send(ev);
            }
        });
        let mut guard = match self.clients.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(kind, client);
    }

    /// Returns recent stderr / log lines captured for `kind`.
    pub fn recent_logs(&self, kind: LspServerKind) -> Vec<String> {
        self.client(kind)
            .map(|c| c.recent_logs())
            .unwrap_or_default()
    }

    /// Returns the active client for `kind`, if started.
    pub fn client(&self, kind: LspServerKind) -> Option<Arc<LspClient>> {
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&kind).cloned()
    }

    /// Discovers, spawns, and initializes the requested language server for `workspace_root`
    /// in Restricted Mode (`workspace_trusted = false`) by default.
    pub async fn start_server(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
    ) -> DcResult<LspServerStatus> {
        self.start_server_with_trust(workspace_root, kind, false)
            .await
    }

    /// Discovers, spawns, and initializes the requested language server while enforcing
    /// Workspace Trust for workspace-local binaries (`node_modules/.bin`).
    pub async fn start_server_with_trust(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        let detected =
            crate::discovery::detect_language_servers_for_trust(workspace_root, workspace_trusted)
                .into_iter()
                .find(|s| s.kind == kind)
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::NotFound,
                        format!(
                            "language server '{}' not found (install: {})",
                            kind.display_name(),
                            kind.install_hint()
                        ),
                    )
                })?;

        if !workspace_trusted
            && matches!(
                detected.source,
                crate::discovery::ServerDiscoverySource::WorkspaceNodeModules
                    | crate::discovery::ServerDiscoverySource::WorkspaceVenv
            )
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to spawn workspace-local language server in Restricted Mode",
                &detected.command,
            ));
        }

        let restart_count = {
            let guard = match self.restart_counts.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            *guard.get(&kind).unwrap_or(&0)
        };

        {
            let mut cfgs = match self.launch_configs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            cfgs.insert(kind, (workspace_root.to_path_buf(), workspace_trusted));
        }

        let client = Arc::new(LspClient::spawn_with_trust(
            &detected,
            workspace_root,
            restart_count,
            workspace_trusted,
        )?);
        if kind == LspServerKind::Python {
            let py_env = crate::python_env::detect_python_environment(
                workspace_root,
                None,
                workspace_trusted,
            );
            client.set_python_path(py_env.selected.map(|env| env.python_path));
        }
        client.initialize(workspace_root).await?;
        let status = client.status();
        self.register_client(kind, client);
        let _ = self.events.send(LspEvent::StatusChanged {
            status: status.clone(),
        });
        Ok(status)
    }

    /// Checks whether the client for `kind` crashed unexpectedly and performs an exponential
    /// backoff restart (`1s -> 2s -> 4s`, up to 3 attempts).
    pub async fn ensure_client_alive(&self, kind: LspServerKind) -> DcResult<Arc<LspClient>> {
        if let Some(existing) = self.client(kind) {
            let st = existing.status();
            if !matches!(st.state, LspServerState::Error | LspServerState::Stopped)
                || existing.is_shutting_down()
            {
                return Ok(existing);
            }
            // Crashed unexpectedly -> backoff restart if within cap
            let attempts = {
                let guard = match self.restart_counts.read() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard.get(&kind).unwrap_or(&0)
            };
            if attempts < MAX_AUTO_CRASH_RESTARTS
                && let Some((root, trusted)) = {
                    let guard = match self.launch_configs.read() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.get(&kind).cloned()
                }
            {
                let backoff_secs = 1_u64 << attempts.min(2);
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                let _ = self.restart_server_with_trust(&root, kind, trusted).await?;
                if let Some(revived) = self.client(kind) {
                    return Ok(revived);
                }
            }
        }
        Err(DcError::new(
            DcErrorCode::NotFound,
            format!("language server '{}' is not running", kind.display_name()),
        ))
    }

    /// Shuts down an existing server for `kind` (if any), increments its restart count,
    /// and starts a fresh server instance.
    pub async fn restart_server(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
    ) -> DcResult<LspServerStatus> {
        self.restart_server_with_trust(workspace_root, kind, false)
            .await
    }

    /// Restarts the language server for `kind` with explicit Workspace Trust status.
    pub async fn restart_server_with_trust(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        let _ = self.stop_server(kind).await;
        {
            let mut guard = match self.restart_counts.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = guard.entry(kind).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        self.start_server_with_trust(workspace_root, kind, workspace_trusted)
            .await
    }

    /// Stops and removes the active language server for `kind`.
    pub async fn stop_server(&self, kind: LspServerKind) -> DcResult<()> {
        let client = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&kind)
        };
        if let Some(client) = client {
            client.shutdown().await?;
        }
        Ok(())
    }

    /// Shuts down all managed language servers cleanly.
    pub async fn shutdown_all(&self) -> DcResult<()> {
        let active: Vec<Arc<LspClient>> = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            std::mem::take(&mut *guard).into_values().collect()
        };
        for client in active {
            let _ = client.shutdown().await;
        }
        Ok(())
    }

    /// Returns status snapshots for all active language servers.
    pub fn statuses(&self) -> Vec<LspServerStatus> {
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.values().map(|c| c.status()).collect()
    }

    /// Returns aggregated diagnostics for a single document URI across all servers.
    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .values()
            .flat_map(|c| c.diagnostics_for_uri(uri))
            .collect()
    }

    /// Returns all diagnostics across every active language server.
    pub fn all_diagnostics(&self) -> Vec<LspDiagnostic> {
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.values().flat_map(|c| c.all_diagnostics()).collect()
    }
}
