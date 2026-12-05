//! Generic async LSP client and multi-server workspace orchestrator.

use crate::discovery::DetectedServer;
use crate::protocol::{
    LspCodeAction, LspCompletionItem, LspDiagnostic, LspHover, LspInlayHint, LspLocation,
    LspPosition, LspProgressStatus, LspRange, LspServerKind, LspServerState, LspServerStatus,
    LspTextEdit, LspWorkspaceEdit, TextDocumentContentChange, diagnostic_to_lsp_wire,
    encode_rpc_message, parse_code_actions, parse_completion_response, parse_hover_response,
    parse_inlay_hints, parse_location_response, parse_progress_params, parse_publish_diagnostics,
    parse_text_edits, parse_workspace_edit, read_rpc_message,
};
use crate::semantic_tokens::{LspSemanticTokensDeltaResponse, parse_semantic_tokens_response};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_CHANNEL_CAPACITY: usize = 256;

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
}

/// Converts a filesystem path into a standard `file://` URI across Unix and Windows.
pub fn path_to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let encoded = raw.replace(' ', "%20");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// Maps an editor language ID (e.g. `"typescript"`, `"rust"`, `"vue"`) to its Stage-1 server kind.
pub fn server_kind_for_language_id(language_id: &str) -> Option<LspServerKind> {
    match language_id.trim().to_ascii_lowercase().as_str() {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "ts" | "tsx"
        | "js" | "jsx" | "mjs" | "cjs" => Some(LspServerKind::TypeScript),
        "angular" | "angular-html" => Some(LspServerKind::Angular),
        "vue" => Some(LspServerKind::Vue),
        "rust" | "rs" => Some(LspServerKind::RustAnalyzer),
        _ => None,
    }
}

/// Maps a file path extension to its Stage-1 language server kind.
pub fn server_kind_for_path(path: &Path) -> Option<LspServerKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => {
            Some(LspServerKind::TypeScript)
        }
        "vue" => Some(LspServerKind::Vue),
        "rs" => Some(LspServerKind::RustAnalyzer),
        _ => None,
    }
}

type PendingMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<DcResult<Value>>>>>;

/// Asynchronous JSON-RPC 2.0 Language Server Protocol client over stdio or in-memory streams.
pub struct LspClient {
    kind: LspServerKind,
    next_id: AtomicU64,
    write_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    diagnostics: Arc<RwLock<BTreeMap<String, Vec<LspDiagnostic>>>>,
    status: Arc<RwLock<LspServerStatus>>,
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
        mut writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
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
        let reader_events = events.clone();
        let reader_write_tx = write_tx.clone();

        let reader_handle = tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            loop {
                match read_rpc_message(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(
                            kind,
                            msg,
                            &reader_pending,
                            &reader_diags,
                            &reader_status,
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
            next_id: AtomicU64::new(1),
            write_tx,
            pending,
            diagnostics,
            status,
            events,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            child: AsyncMutex::new(None),
            tasks: AsyncMutex::new(vec![writer_handle, reader_handle]),
        }
    }

    /// Spawns a discovered language server child process wired via stdio pipes.
    pub fn spawn(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
    ) -> DcResult<Self> {
        let mut cmd = Command::new(&server.command);
        cmd.args(&server.args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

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

        let client = Self::from_io(
            server.kind,
            server.name.clone(),
            stdout,
            stdin,
            Some(workspace_root.to_string_lossy().into_owned()),
            Some(server.command.to_string_lossy().into_owned()),
            restart_count,
        );
        if let Ok(mut guard) = client.child.try_lock() {
            *guard = Some(child);
        }
        Ok(client)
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

        let params = json!({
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
                    "workspaceEdit": { "documentChanges": true },
                    "workspaceFolders": true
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
                            "documentationFormat": ["markdown", "plaintext"]
                        }
                    },
                    "hover": {
                        "contentFormat": ["markdown", "plaintext"]
                    },
                    "definition": { "linkSupport": true },
                    "references": {},
                    "rename": { "prepareSupport": true },
                    "codeAction": {
                        "codeActionLiteralSupport": {
                            "codeActionKind": {
                                "valueSet": ["quickfix", "refactor", "source.organizeImports"]
                            }
                        }
                    },
                    "inlayHint": {},
                    "formatting": {},
                    "publishDiagnostics": {
                        "tagSupport": { "valueSet": [1, 2] }
                    }
                }
            }
        });

        let result = self.send_request("initialize", params).await?;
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

    /// Requests completion items at `position`.
    pub async fn request_completion(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspCompletionItem>> {
        let res = self
            .send_request(
                "textDocument/completion",
                json!({
                    "textDocument": { "uri": uri },
                    "position": position,
                }),
            )
            .await?;
        Ok(parse_completion_response(&res))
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

    /// Performs an orderly LSP `shutdown` request followed by an `exit` notification.
    pub async fn shutdown(&self) -> DcResult<()> {
        let shutdown_result = self.send_request("shutdown", Value::Null).await;
        let _ = self.send_notification("exit", Value::Null);

        self.update_status(|st| {
            st.state = LspServerState::Stopped;
            st.progress = None;
            st.message = Some("Stopped".to_owned());
        });

        {
            let mut child_guard = self.child.lock().await;
            if let Some(mut child) = child_guard.take() {
                let _ = child.kill().await;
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

async fn dispatch_incoming_message(
    kind: LspServerKind,
    msg: Value,
    pending: &PendingMap,
    diagnostics: &Arc<RwLock<BTreeMap<String, Vec<LspDiagnostic>>>>,
    status: &Arc<RwLock<LspServerStatus>>,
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

    // 2. Server-initiated request (has both `id` and `method`): reply with null/empty result so
    //    real servers like `rust-analyzer` and `vtsls` never stall waiting for capability acks.
    if has_id && let Some(req_method) = method {
        let response_result = match req_method {
            "workspace/configuration" => json!([]),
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
/// `Vue`, `RustAnalyzer`), handling discovery, restarts, and aggregated diagnostics.
#[derive(Default)]
pub struct LspOrchestrator {
    clients: RwLock<BTreeMap<LspServerKind, Arc<LspClient>>>,
    restart_counts: RwLock<BTreeMap<LspServerKind, u32>>,
}

impl LspOrchestrator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attaches an already-constructed [`LspClient`] (for custom transports or tests).
    pub fn register_client(&self, kind: LspServerKind, client: Arc<LspClient>) {
        let mut guard = match self.clients.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(kind, client);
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
                            "language server '{}' not found in trusted paths or PATH",
                            kind.display_name()
                        ),
                    )
                })?;

        if !workspace_trusted
            && detected.source == crate::discovery::ServerDiscoverySource::WorkspaceNodeModules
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

        let client = Arc::new(LspClient::spawn(&detected, workspace_root, restart_count)?);
        client.initialize(workspace_root).await?;
        let status = client.status();
        self.register_client(kind, client);
        Ok(status)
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
