//! Generic async LSP client and multi-server / multi-root workspace orchestrator.
//!
//! All coordinate conversions between Editor coordinates (1-based line, 1-based Unicode scalar
//! column) and LSP wire coordinates (0-based line, negotiated `utf-8` / `utf-16` / `utf-32`)
//! happen exclusively here against [`DocumentRopeStore`].

use crate::custom::{CustomLspServerSpec, effective_custom_servers_for_workspace};
use crate::discovery::{
    DetectedServer, detect_project_root_for_custom_markers, detect_project_root_for_file,
    server_kinds_for_language_id, server_kinds_for_path,
};
use crate::position::{
    DocumentRopeStore, LspSyncMutation, PositionEncoding, apply_wire_change_to_rope,
    normalize_uri_key,
};
use crate::protocol::{
    LspCallHierarchyResult, LspCodeAction, LspCodeLens, LspCompletionContext, LspCompletionItem,
    LspCompletionList, LspDiagnostic, LspDocumentHighlight, LspDocumentLink, LspDocumentSymbol,
    LspFileEvent, LspFoldingRange, LspHover, LspInlayHint, LspLinkedEditingRanges, LspLocation,
    LspPosition, LspPrepareRenameResult, LspProgressStatus, LspPullDiagnosticsResult, LspRange,
    LspSelectionRange, LspServerCapabilitiesSummary, LspServerInstanceKey, LspServerKind,
    LspServerState, LspServerStatus, LspSignatureHelp, LspSymbolInformation, LspTextEdit,
    LspTypeHierarchyResult, LspWorkspaceDiagnosticsResult, LspWorkspaceEdit,
    TextDocumentContentChange, completion_item_to_lsp_wire_with_ropes,
    diagnostic_to_lsp_wire_with_ropes, encode_rpc_message, parse_call_hierarchy_calls_with_ropes,
    parse_call_hierarchy_item_with_ropes, parse_code_actions_with_ropes,
    parse_code_lenses_with_ropes, parse_completion_item_with_ropes,
    parse_completion_list_with_ropes, parse_document_diagnostic_report,
    parse_document_highlights_with_ropes, parse_document_links_with_ropes,
    parse_document_symbols_with_ropes, parse_folding_ranges, parse_hover_response_with_ropes,
    parse_inlay_hints_with_ropes, parse_linked_editing_ranges_with_ropes,
    parse_location_response_with_ropes, parse_prepare_rename_with_ropes, parse_progress_params,
    parse_publish_diagnostics_with_ropes, parse_selection_ranges_with_ropes,
    parse_server_capabilities_summary, parse_signature_help_with_encoding,
    parse_text_edits_with_ropes, parse_type_hierarchy_item_with_ropes,
    parse_workspace_diagnostic_report, parse_workspace_edit_with_ropes,
    parse_workspace_symbols_with_ropes, read_rpc_message,
};
use crate::semantic_tokens::{
    LspDecodedSemanticToken, LspSemanticTokenLegend, LspSemanticTokensDeltaResponse,
    apply_lsp_semantic_delta, decode_lsp_semantic_tokens_with_rope, parse_semantic_token_legend,
    parse_semantic_tokens_response,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use ropey::Rope;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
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
const APPLY_EDIT_CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);
const EVENT_CHANNEL_CAPACITY: usize = 256;
const MAX_RECENT_LOGS: usize = 200;
const MAX_AUTO_CRASH_RESTARTS: u32 = 3;
const SHUTDOWN_EXIT_GRACE: Duration = Duration::from_millis(300);

/// Live events emitted by an [`LspClient`] for streaming to the editor, Problems panel,
/// status bar progress indicator, and `workspace/applyEdit` confirmation dialog.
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
    #[serde(rename_all = "camelCase")]
    ApplyEdit {
        edit_id: String,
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

/// Maps an editor language ID (e.g. `"typescript"`, `"rust"`, `"html"`, `"sql"`) to its primary server kind.
pub fn server_kind_for_language_id(language_id: &str) -> Option<LspServerKind> {
    server_kinds_for_language_id(language_id).map(|plan| plan.primary)
}

/// Maps a file path extension to its primary language server kind.
pub fn server_kind_for_path(path: &Path) -> Option<LspServerKind> {
    server_kinds_for_path(path).map(|plan| plan.primary)
}

type PendingMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<DcResult<Value>>>>>;
type PendingApplyEditMap =
    Arc<AsyncMutex<HashMap<String, oneshot::Sender<(bool, Option<String>)>>>>;
type SemanticCacheMap = Arc<RwLock<HashMap<String, (Option<String>, Vec<u32>)>>>;

/// Asynchronous JSON-RPC 2.0 Language Server Protocol client over stdio or in-memory streams.
pub struct LspClient {
    kind: LspServerKind,
    workspace_trusted: bool,
    ropes: Arc<DocumentRopeStore>,
    position_encoding: Arc<RwLock<PositionEncoding>>,
    next_id: AtomicU64,
    write_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    pending_apply_edits: PendingApplyEditMap,
    diagnostics: Arc<RwLock<BTreeMap<String, Vec<LspDiagnostic>>>>,
    diagnostic_result_ids: Arc<RwLock<HashMap<String, String>>>,
    semantic_cache: SemanticCacheMap,
    opened_docs: Arc<RwLock<HashMap<String, i32>>>,
    active_progress: Arc<RwLock<BTreeMap<String, LspProgressStatus>>>,
    status: Arc<RwLock<LspServerStatus>>,
    semantic_legend: Arc<RwLock<Option<LspSemanticTokenLegend>>>,
    capabilities_summary: Arc<RwLock<LspServerCapabilitiesSummary>>,
    active_completion_requests: Arc<AsyncMutex<HashMap<String, u64>>>,
    logs: Arc<RwLock<VecDeque<String>>>,
    python_path: Arc<RwLock<Option<String>>>,
    java_bundles: Arc<RwLock<Vec<String>>>,
    initialization_options: Arc<RwLock<Option<Value>>>,
    shutting_down: Arc<AtomicBool>,
    events: broadcast::Sender<LspEvent>,
    request_timeout: Duration,
    child: AsyncMutex<Option<Child>>,
    tasks: AsyncMutex<Vec<JoinHandle<()>>>,
}

impl LspClient {
    /// Creates an [`LspClient`] attached to any async `reader`/`writer` transport.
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
        Self::from_io_with_ropes(
            kind,
            name,
            reader,
            writer,
            workspace_root,
            binary_path,
            restart_count,
            true,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Creates an [`LspClient`] with explicit Workspace Trust enforcement.
    #[allow(clippy::too_many_arguments)]
    pub fn from_io_with_trust<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
        workspace_trusted: bool,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_ropes(
            kind,
            name,
            reader,
            writer,
            workspace_root,
            binary_path,
            restart_count,
            workspace_trusted,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Creates an [`LspClient`] wired to a shared [`DocumentRopeStore`] for Rope-backed coordinate conversion.
    #[allow(clippy::too_many_arguments)]
    pub fn from_io_with_ropes<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        mut writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
        workspace_trusted: bool,
        ropes: Arc<DocumentRopeStore>,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let pending: PendingMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let pending_apply_edits: PendingApplyEditMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let next_apply_edit_id = Arc::new(AtomicU64::new(1));
        let diagnostics = Arc::new(RwLock::new(BTreeMap::new()));
        let diagnostic_result_ids = Arc::new(RwLock::new(HashMap::new()));
        let semantic_cache = Arc::new(RwLock::new(HashMap::new()));
        let opened_docs = Arc::new(RwLock::new(HashMap::new()));
        let active_progress = Arc::new(RwLock::new(BTreeMap::new()));
        let position_encoding = Arc::new(RwLock::new(PositionEncoding::Utf16));
        let initial_status = LspServerStatus {
            kind,
            server_id: None,
            name: name.into(),
            version: None,
            state: LspServerState::Starting,
            binary_path,
            workspace_root,
            position_encoding: PositionEncoding::Utf16,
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
        let reader_ctx = ReaderContext {
            kind,
            workspace_trusted,
            ropes: Arc::clone(&ropes),
            position_encoding: Arc::clone(&position_encoding),
            pending: Arc::clone(&pending),
            pending_apply_edits: Arc::clone(&pending_apply_edits),
            next_apply_edit_id,
            diagnostics: Arc::clone(&diagnostics),
            active_progress: Arc::clone(&active_progress),
            status: Arc::clone(&status),
            logs: Arc::clone(&logs),
            python_path: Arc::clone(&python_path),
            events: events.clone(),
            write_tx: write_tx.clone(),
        };

        let reader_handle = tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            loop {
                match read_rpc_message(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(&reader_ctx, msg).await;
                    }
                    Ok(None) => {
                        mark_transport_closed(
                            &reader_ctx.pending,
                            &reader_ctx.status,
                            &reader_ctx.events,
                        )
                        .await;
                        break;
                    }
                    Err(err) => {
                        mark_transport_error(
                            &err.message,
                            &reader_ctx.pending,
                            &reader_ctx.status,
                            &reader_ctx.events,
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
            ropes,
            position_encoding,
            next_id: AtomicU64::new(1),
            write_tx,
            pending,
            pending_apply_edits,
            diagnostics,
            diagnostic_result_ids,
            semantic_cache,
            opened_docs,
            active_progress,
            status,
            semantic_legend,
            capabilities_summary,
            active_completion_requests,
            logs,
            python_path,
            java_bundles: Arc::new(RwLock::new(Vec::new())),
            initialization_options: Arc::new(RwLock::new(None)),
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
        Self::spawn_with_ropes(
            server,
            workspace_root,
            restart_count,
            true,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Spawns a discovered language server child process with explicit Workspace Trust status.
    pub fn spawn_with_trust(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
        workspace_trusted: bool,
    ) -> DcResult<Self> {
        Self::spawn_with_ropes(
            server,
            workspace_root,
            restart_count,
            workspace_trusted,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Spawns a discovered language server child process connected to a shared [`DocumentRopeStore`].
    pub fn spawn_with_ropes(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
        workspace_trusted: bool,
        ropes: Arc<DocumentRopeStore>,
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

        if !server.env.is_empty() {
            cmd.envs(&server.env);
        }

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

        let client = Self::from_io_with_ropes(
            server.kind,
            server.name.clone(),
            stdout,
            stdin,
            Some(workspace_root.to_string_lossy().into_owned()),
            Some(server.command.to_string_lossy().into_owned()),
            restart_count,
            workspace_trusted,
            ropes,
        );
        client.set_server_id(server.server_id.clone());
        client.set_initialization_options(server.initialization_options.clone());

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

    /// Configures the resolved Python interpreter path returned in `workspace/configuration`.
    pub fn set_python_path(&self, path: Option<String>) {
        let mut guard = match self.python_path.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = path;
    }

    /// Configures OSGi bundle JAR paths (e.g. `com.microsoft.java.debug.plugin-*.jar`) passed to
    /// Eclipse `jdtls` in `initializationOptions.bundles` when the workspace is trusted.
    pub fn set_java_bundles(&self, bundles: Vec<String>) {
        let mut guard = match self.java_bundles.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = bundles;
    }

    /// Configures the logical server identifier (from `lsp-registry.json` or custom `lsp.json`)
    /// surfaced in [`LspServerStatus::server_id`].
    pub fn set_server_id(&self, server_id: Option<String>) {
        let mut guard = match self.status.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.server_id = server_id;
    }

    /// Configures JSON `initializationOptions` from `lsp-registry.json` or `CustomLspServerSpec`
    /// to merge into the LSP `initialize` request.
    pub fn set_initialization_options(&self, options: Option<Value>) {
        let mut guard = match self.initialization_options.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = options;
    }

    /// Invokes LSP `workspace/executeCommand` on this language server.
    pub async fn execute_command(&self, command: &str, arguments: Vec<Value>) -> DcResult<Value> {
        self.send_request(
            "workspace/executeCommand",
            json!({
                "command": command,
                "arguments": arguments,
            }),
        )
        .await
    }

    /// Returns the negotiated LSP 3.17 [`PositionEncoding`] (`utf-8`, `utf-16`, or `utf-32`).
    #[must_use]
    pub fn position_encoding(&self) -> PositionEncoding {
        match self.position_encoding.read() {
            Ok(g) => *g,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    /// Returns a reference to the shared [`DocumentRopeStore`].
    #[must_use]
    pub fn ropes(&self) -> &Arc<DocumentRopeStore> {
        &self.ropes
    }

    /// Returns whether `uri` currently has an active `textDocument/didOpen` session on this server.
    #[must_use]
    pub fn is_document_open(&self, uri: &str) -> bool {
        let key = normalize_uri_key(uri);
        match self.opened_docs.read() {
            Ok(g) => g.contains_key(&key),
            Err(poisoned) => poisoned.into_inner().contains_key(&key),
        }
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

    /// Returns the negotiated capabilities summary advertised by the server.
    pub fn capabilities_summary(&self) -> LspServerCapabilitiesSummary {
        match self.capabilities_summary.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Returns a new receiver for live LSP diagnostics, progress, status, and applyEdit events.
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

    /// Returns all currently active (in-flight) `$/progress` tokens on this server.
    pub fn active_progress(&self) -> Vec<LspProgressStatus> {
        match self.active_progress.read() {
            Ok(guard) => guard.values().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().values().cloned().collect(),
        }
    }

    /// Returns the latest diagnostics stored for a single document URI.
    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        let key = normalize_uri_key(uri);
        match self.diagnostics.read() {
            Ok(guard) => guard
                .get(&key)
                .or_else(|| guard.get(uri))
                .cloned()
                .unwrap_or_default(),
            Err(poisoned) => {
                let g = poisoned.into_inner();
                g.get(&key)
                    .or_else(|| g.get(uri))
                    .cloned()
                    .unwrap_or_default()
            }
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

    /// Delivers the user's confirmation or rejection for a pending server-initiated
    /// `workspace/applyEdit` request identified by `edit_id`.
    pub async fn respond_apply_edit(
        &self,
        edit_id: &str,
        applied: bool,
        failure_reason: Option<String>,
    ) -> bool {
        let sender = {
            let mut guard = self.pending_apply_edits.lock().await;
            guard.remove(edit_id)
        };
        if let Some(tx) = sender {
            let _ = tx.send((applied, failure_reason));
            true
        } else {
            false
        }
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

    /// Performs the LSP `initialize` handshake with a single workspace root.
    pub async fn initialize(&self, workspace_root: &Path) -> DcResult<Value> {
        self.initialize_with_folders(workspace_root, &[workspace_root.to_path_buf()])
            .await
    }

    /// Performs the LSP `initialize` handshake negotiating `positionEncodings: ["utf-8", "utf-16"]`
    /// and advertising multi-root `workspaceFolders` and full LSP 3.17 client capabilities.
    pub async fn initialize_with_folders(
        &self,
        workspace_root: &Path,
        workspace_folders: &[PathBuf],
    ) -> DcResult<Value> {
        let root_uri = path_to_file_uri(workspace_root);
        let folders_wire: Vec<Value> = if workspace_folders.is_empty() {
            let root_name = workspace_root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace");
            vec![json!({ "uri": root_uri, "name": root_name })]
        } else {
            workspace_folders
                .iter()
                .map(|folder| {
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace");
                    json!({
                        "uri": path_to_file_uri(folder),
                        "name": name,
                    })
                })
                .collect()
        };

        let text_doc_caps = build_text_document_capabilities();
        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "Dev Commander",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root_uri,
            "workspaceFolders": folders_wire,
            "capabilities": {
                "general": {
                    "positionEncodings": ["utf-8", "utf-16"]
                },
                "workspace": {
                    "applyEdit": true,
                    "configuration": true,
                    "workspaceEdit": {
                        "documentChanges": true,
                        "resourceOperations": ["create", "rename", "delete"]
                    },
                    "workspaceFolders": true,
                    "didChangeWatchedFiles": { "dynamicRegistration": false },
                    "symbol": { "dynamicRegistration": false },
                    "diagnostics": { "refreshSupport": false }
                },
                "window": {
                    "workDoneProgress": true
                },
                "textDocument": text_doc_caps
            }
        });

        if self.kind == LspServerKind::TypeScript
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert(
                "initializationOptions".to_owned(),
                json!({
                    "preferences": {
                        "includeCompletionsForModuleExports": true,
                        "includeCompletionsWithInsertText": true,
                        "providePrefixAndSuffixTextForRename": false
                    }
                }),
            );
        }

        if self.kind == LspServerKind::Java
            && let Some(obj) = params.as_object_mut()
        {
            let bundles: Vec<String> = if self.workspace_trusted {
                match self.java_bundles.read() {
                    Ok(g) => g.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                }
            } else {
                Vec::new()
            };
            obj.insert(
                "initializationOptions".to_owned(),
                json!({
                    "bundles": bundles,
                    "settings": {
                        "java": crate::java_env::java_lsp_settings_json(self.workspace_trusted)
                    },
                    "extendedClientCapabilities": {
                        "classFileContentsSupport": true
                    }
                }),
            );
        }

        let extra_init_options = match self.initialization_options.read() {
            Ok(g) => g.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        if let Some(extra) = extra_init_options
            && !extra.is_null()
            && !matches!(&extra, Value::Object(map) if map.is_empty())
            && let Some(obj) = params.as_object_mut()
        {
            match obj.get_mut("initializationOptions") {
                Some(existing) => merge_json_value(existing, extra),
                None => {
                    obj.insert("initializationOptions".to_owned(), extra);
                }
            }
        }

        let result = self.send_request("initialize", params).await?;
        let mut negotiated_encoding = PositionEncoding::Utf16;
        if let Some(caps) = result.get("capabilities") {
            let summary = parse_server_capabilities_summary(caps);
            negotiated_encoding = summary.position_encoding;
            {
                let mut enc_guard = match self.position_encoding.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *enc_guard = negotiated_encoding;
            }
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
            st.position_encoding = negotiated_encoding;
            if let Some(ver) = result
                .get("serverInfo")
                .and_then(|s| s.get("version"))
                .and_then(Value::as_str)
            {
                st.version = Some(ver.to_owned());
            }
            st.message = Some("Ready".to_owned());
        });
        Ok(result)
    }

    /// Notifies the server of added/removed workspace folders via `workspace/didChangeWorkspaceFolders`.
    pub fn did_change_workspace_folders(
        &self,
        added: &[PathBuf],
        removed: &[PathBuf],
    ) -> DcResult<()> {
        if added.is_empty() && removed.is_empty() {
            return Ok(());
        }
        let to_wire = |paths: &[PathBuf]| -> Vec<Value> {
            paths
                .iter()
                .map(|p| {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace");
                    json!({ "uri": path_to_file_uri(p), "name": name })
                })
                .collect()
        };
        self.send_notification(
            "workspace/didChangeWorkspaceFolders",
            json!({
                "event": {
                    "added": to_wire(added),
                    "removed": to_wire(removed),
                }
            }),
        )
    }

    /// Notifies the language server that a document has been opened in the editor.
    pub fn did_open(&self, uri: &str, language_id: &str, version: i32, text: &str) -> DcResult<()> {
        if self.ropes.get_open(uri).is_none() {
            self.ropes.upsert(uri, Rope::from_str(text));
        }
        {
            let mut opened = match self.opened_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            opened.insert(normalize_uri_key(uri), version);
        }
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

    /// Low-level wire `textDocument/didChange` sender (updates standalone Rope store when invoked directly).
    pub fn did_change(
        &self,
        uri: &str,
        version: i32,
        changes: Vec<TextDocumentContentChange>,
    ) -> DcResult<()> {
        let enc = self.position_encoding();
        if let Some(mut rope) = self.ropes.get_open(uri) {
            for change in &changes {
                apply_wire_change_to_rope(&mut rope, change.range, &change.text, enc);
            }
            self.ropes.upsert(uri, rope);
        }
        self.send_did_change_wire(uri, version, changes)
    }

    fn send_did_change_wire(
        &self,
        uri: &str,
        version: i32,
        changes: Vec<TextDocumentContentChange>,
    ) -> DcResult<()> {
        {
            let mut opened = match self.opened_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            opened.insert(normalize_uri_key(uri), version);
        }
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

    /// Sends Rust-internal Rope mutation events to this server using its negotiated
    /// `PositionEncoding` and `textDocumentSync` capability (incremental when supported, full fallback).
    pub fn send_sync_mutations(
        &self,
        uri: &str,
        version: i32,
        post_edit_rope: &Rope,
        mutations: &[LspSyncMutation],
    ) -> DcResult<()> {
        if mutations.is_empty() {
            return Ok(());
        }
        let incremental_supported = self.capabilities_summary().incremental_sync;
        let has_full_reset = mutations
            .iter()
            .any(|m| matches!(m, LspSyncMutation::FullReset));

        if !incremental_supported || has_full_reset {
            return self.send_did_change_wire(
                uri,
                version,
                vec![TextDocumentContentChange::full(post_edit_rope.to_string())],
            );
        }

        let encoding = self.position_encoding();
        let mut wire_changes = Vec::new();
        for mutation in mutations {
            if let LspSyncMutation::Incremental(records) = mutation {
                for rec in records {
                    wire_changes.push(TextDocumentContentChange::incremental(
                        rec.to_wire_range(encoding),
                        rec.new_text.clone(),
                    ));
                }
            }
        }
        if wire_changes.is_empty() {
            return Ok(());
        }
        self.send_did_change_wire(uri, version, wire_changes)
    }

    /// Notifies the language server that a document was saved.
    pub fn did_save(&self, uri: &str, text: Option<&str>) -> DcResult<()> {
        let params = match text {
            Some(content) => json!({ "textDocument": { "uri": uri }, "text": content }),
            None => json!({ "textDocument": { "uri": uri } }),
        };
        self.send_notification("textDocument/didSave", params)
    }

    /// Notifies the language server that a document was closed and clears per-document caches.
    pub fn did_close(&self, uri: &str) -> DcResult<()> {
        let key = normalize_uri_key(uri);
        {
            let mut guard = match self.opened_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
        }
        {
            let mut guard = match self.diagnostics.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
            guard.remove(uri);
        }
        {
            let mut guard = match self.diagnostic_result_ids.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
        }
        {
            let mut guard = match self.semantic_cache.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key);
        }
        self.send_notification(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        )
    }

    /// Requests completion items at Editor `position` (1-based scalar) with optional LSP 3.17 context.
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

        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let mut params = json!({
            "textDocument": { "uri": uri },
            "position": wire_pos,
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

        Ok(parse_completion_list_with_ropes(
            &res?,
            uri,
            Some(self.kind),
            &self.ropes,
            enc,
        ))
    }

    /// Requests completion items at Editor `position`.
    pub async fn request_completion(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspCompletionItem>> {
        self.request_completion_with_context(uri, position, None)
            .await
            .map(|list| list.items)
    }

    /// Resolves additional metadata for a completion item via `completionItem/resolve`
    /// converting edit ranges against `uri`'s Rope.
    pub async fn resolve_completion_item_for_uri(
        &self,
        uri: &str,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        let enc = self.position_encoding();
        let wire = completion_item_to_lsp_wire_with_ropes(item, uri, &self.ropes, enc);
        let res = self.send_request("completionItem/resolve", wire).await?;
        let Some(mut resolved) =
            parse_completion_item_with_ropes(&res, uri, Some(self.kind), &self.ropes, enc)
        else {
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
        if resolved.server_kind.is_none() {
            resolved.server_kind = item.server_kind.or(Some(self.kind));
        }
        if resolved.source_label.is_none() {
            resolved.source_label.clone_from(&item.source_label);
        }
        resolved.preselect |= item.preselect;
        resolved.deprecated |= item.deprecated;
        Ok(resolved)
    }

    /// Resolves additional metadata for a completion item via `completionItem/resolve`.
    pub async fn resolve_completion_item(
        &self,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        self.resolve_completion_item_for_uri("", item).await
    }

    /// Requests hover documentation at Editor `position`.
    pub async fn request_hover(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspHover>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/hover",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_hover_response_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests symbol definition location(s) at Editor `position`.
    pub async fn request_definition(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/definition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests symbol declaration location(s) via `textDocument/declaration`.
    pub async fn request_declaration(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/declaration",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests symbol type definition location(s) via `textDocument/typeDefinition`.
    pub async fn request_type_definition(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/typeDefinition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests symbol implementation location(s) via `textDocument/implementation`.
    pub async fn request_implementation(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/implementation",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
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

    /// Requests semantic tokens for a specific Editor `range` via `textDocument/semanticTokens/range`.
    pub async fn request_semantic_tokens_range(
        &self,
        uri: &str,
        range: LspRange,
    ) -> DcResult<Option<LspSemanticTokensDeltaResponse>> {
        let enc = self.position_encoding();
        let wire_range = self.ropes.editor_range_to_wire(uri, range, enc);
        let res = self
            .send_request(
                "textDocument/semanticTokens/range",
                json!({
                    "textDocument": { "uri": uri },
                    "range": wire_range,
                }),
            )
            .await?;
        Ok(parse_semantic_tokens_response(&res))
    }

    /// Fetches semantic tokens for `uri` using `full/delta` when cached and supported (falling
    /// back to `full`), updates the per-URI delta cache, and decodes directly into 0-based
    /// Unicode scalar coordinates against `self.ropes`.
    pub async fn request_semantic_tokens_decoded(
        &self,
        uri: &str,
    ) -> DcResult<Vec<LspDecodedSemanticToken>> {
        let Some(legend) = self.semantic_token_legend() else {
            return Ok(Vec::new());
        };
        let caps = self.capabilities_summary();
        let key = normalize_uri_key(uri);
        let cached = {
            let guard = match self.semantic_cache.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.get(&key).cloned()
        };

        let (prev_data, response) = if caps.supports_semantic_tokens_delta
            && let Some((Some(prev_id), prev_vec)) = cached
        {
            match self.request_semantic_tokens_delta(uri, &prev_id).await {
                Ok(Some(resp)) => (prev_vec, Some(resp)),
                _ => (Vec::new(), self.request_semantic_tokens_full(uri).await?),
            }
        } else {
            (Vec::new(), self.request_semantic_tokens_full(uri).await?)
        };

        let Some(resp) = response else {
            return Ok(Vec::new());
        };
        let next_data = apply_lsp_semantic_delta(&prev_data, &resp);
        {
            let mut guard = match self.semantic_cache.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.insert(key, (resp.result_id.clone(), next_data.clone()));
        }

        let rope = self.ropes.resolve_rope(uri);
        let enc = self.position_encoding();
        Ok(decode_lsp_semantic_tokens_with_rope(
            &next_data,
            &legend,
            rope.as_ref(),
            enc,
        ))
    }

    /// Requests all references to the symbol at Editor `position`.
    pub async fn request_references(
        &self,
        uri: &str,
        position: LspPosition,
        include_declaration: bool,
    ) -> DcResult<Vec<LspLocation>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/references",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                    "context": { "includeDeclaration": include_declaration },
                }),
            )
            .await?;
        Ok(parse_location_response_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests workspace-wide symbol rename edits at Editor `position`.
    pub async fn request_rename(
        &self,
        uri: &str,
        position: LspPosition,
        new_name: &str,
    ) -> DcResult<Option<LspWorkspaceEdit>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/rename",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                    "newName": new_name,
                }),
            )
            .await?;
        Ok(parse_workspace_edit_with_ropes(&res, &self.ropes, enc))
    }

    /// Requests quick fixes and refactorings for Editor `range` and matching diagnostics.
    pub async fn request_code_actions(
        &self,
        uri: &str,
        range: LspRange,
        diagnostics: &[LspDiagnostic],
    ) -> DcResult<Vec<LspCodeAction>> {
        let enc = self.position_encoding();
        let wire_range = self.ropes.editor_range_to_wire(uri, range, enc);
        let wire_diags: Vec<Value> = diagnostics
            .iter()
            .map(|d| diagnostic_to_lsp_wire_with_ropes(d, &self.ropes, enc))
            .collect();
        let res = self
            .send_request(
                "textDocument/codeAction",
                json!({
                    "textDocument": { "uri": uri },
                    "range": wire_range,
                    "context": { "diagnostics": wire_diags },
                }),
            )
            .await?;
        Ok(parse_code_actions_with_ropes(
            &res,
            Some(self.kind),
            &self.ropes,
            enc,
        ))
    }

    /// Requests type and parameter inlay hints for Editor `range`.
    pub async fn request_inlay_hints(
        &self,
        uri: &str,
        range: LspRange,
    ) -> DcResult<Vec<LspInlayHint>> {
        let enc = self.position_encoding();
        let wire_range = self.ropes.editor_range_to_wire(uri, range, enc);
        let res = self
            .send_request(
                "textDocument/inlayHint",
                json!({
                    "textDocument": { "uri": uri },
                    "range": wire_range,
                }),
            )
            .await?;
        Ok(parse_inlay_hints_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests document formatting edits via `textDocument/formatting`.
    pub async fn request_formatting(
        &self,
        uri: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> DcResult<Vec<LspTextEdit>> {
        let enc = self.position_encoding();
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
        Ok(parse_text_edits_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests signature help at Editor `position` via `textDocument/signatureHelp`.
    pub async fn request_signature_help(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspSignatureHelp>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/signatureHelp",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_signature_help_with_encoding(&res, enc))
    }

    /// Validates whether the symbol at Editor `position` can be renamed via `textDocument/prepareRename`.
    pub async fn request_prepare_rename(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspPrepareRenameResult>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/prepareRename",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        let mut parsed = parse_prepare_rename_with_ropes(&res, uri, &self.ropes, enc);
        if let Some(ref mut prep) = parsed
            && prep.default_behavior
            && let Some(rope) = self.ropes.get_open(uri)
        {
            let line_idx = position.line.saturating_sub(1) as usize;
            if line_idx < rope.len_lines() {
                let mut line_str = rope.line(line_idx).to_string();
                while line_str.ends_with('\n') || line_str.ends_with('\r') {
                    line_str.pop();
                }
                let chars: Vec<char> = line_str.chars().collect();
                let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
                let col_idx = (position.column.saturating_sub(1) as usize).min(chars.len());
                let anchor = if col_idx < chars.len() && is_ident(chars[col_idx]) {
                    Some(col_idx)
                } else if col_idx > 0 && is_ident(chars[col_idx - 1]) {
                    Some(col_idx - 1)
                } else {
                    None
                };
                if let Some(mid) = anchor {
                    let mut start = mid;
                    while start > 0 && is_ident(chars[start - 1]) {
                        start -= 1;
                    }
                    let mut end = mid + 1;
                    while end < chars.len() && is_ident(chars[end]) {
                        end += 1;
                    }
                    let word: String = chars[start..end].iter().collect();
                    prep.range = LspRange {
                        start: LspPosition::new(position.line, (start as u32) + 1),
                        end: LspPosition::new(position.line, (end as u32) + 1),
                    };
                    prep.placeholder = Some(word);
                }
            }
        }
        Ok(parsed)
    }

    /// Requests actionable CodeLenses via `textDocument/codeLens`.
    pub async fn request_code_lens(&self, uri: &str) -> DcResult<Vec<LspCodeLens>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/codeLens",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_code_lenses_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Requests hierarchical document symbols via `textDocument/documentSymbol`.
    pub async fn request_document_symbol(&self, uri: &str) -> DcResult<Vec<LspDocumentSymbol>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/documentSymbol",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_document_symbols_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Queries workspace symbols via `workspace/symbol`.
    pub async fn request_workspace_symbol(
        &self,
        query: &str,
    ) -> DcResult<Vec<LspSymbolInformation>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "workspace/symbol",
                json!({
                    "query": query,
                }),
            )
            .await?;
        Ok(parse_workspace_symbols_with_ropes(&res, &self.ropes, enc))
    }

    /// Prepares call hierarchy at Editor `position` and fetches incoming + outgoing calls.
    pub async fn request_call_hierarchy(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<LspCallHierarchyResult> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let prepared = self
            .send_request(
                "textDocument/prepareCallHierarchy",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        let Some(first_raw) = prepared.as_array().and_then(|arr| arr.first()).cloned() else {
            return Ok(LspCallHierarchyResult::default());
        };
        let Some(root) = parse_call_hierarchy_item_with_ropes(&first_raw, &self.ropes, enc) else {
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
        let incoming =
            parse_call_hierarchy_calls_with_ropes(&incoming_raw, "from", None, &self.ropes, enc);
        let outgoing = parse_call_hierarchy_calls_with_ropes(
            &outgoing_raw,
            "to",
            Some(&root.uri),
            &self.ropes,
            enc,
        );
        Ok(LspCallHierarchyResult {
            root: Some(root),
            incoming,
            outgoing,
        })
    }

    /// Prepares type hierarchy at Editor `position` and fetches supertypes + subtypes.
    pub async fn request_type_hierarchy(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<LspTypeHierarchyResult> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let prepared = self
            .send_request(
                "textDocument/prepareTypeHierarchy",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        let Some(first_raw) = prepared.as_array().and_then(|arr| arr.first()).cloned() else {
            return Ok(LspTypeHierarchyResult::default());
        };
        let Some(root) = parse_type_hierarchy_item_with_ropes(&first_raw, &self.ropes, enc) else {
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
            .map(|a| {
                a.iter()
                    .filter_map(|it| parse_type_hierarchy_item_with_ropes(it, &self.ropes, enc))
                    .collect()
            })
            .unwrap_or_default();
        let subtypes = sub_raw
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|it| parse_type_hierarchy_item_with_ropes(it, &self.ropes, enc))
                    .collect()
            })
            .unwrap_or_default();
        Ok(LspTypeHierarchyResult {
            root: Some(root),
            supertypes,
            subtypes,
        })
    }

    /// Requests linked editing ranges at Editor `position` via `textDocument/linkedEditingRange`.
    pub async fn request_linked_editing_range(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Option<LspLinkedEditingRanges>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/linkedEditingRange",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_linked_editing_ranges_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Requests symbol occurrences in the current document via `textDocument/documentHighlight`.
    pub async fn request_document_highlight(
        &self,
        uri: &str,
        position: LspPosition,
    ) -> DcResult<Vec<LspDocumentHighlight>> {
        let enc = self.position_encoding();
        let wire_pos = self.ropes.editor_to_wire(uri, position, enc);
        let res = self
            .send_request(
                "textDocument/documentHighlight",
                json!({
                    "textDocument": { "uri": uri },
                    "position": wire_pos,
                }),
            )
            .await?;
        Ok(parse_document_highlights_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Requests server-computed code folding ranges via `textDocument/foldingRange`.
    pub async fn request_folding_ranges(&self, uri: &str) -> DcResult<Vec<LspFoldingRange>> {
        let res = self
            .send_request(
                "textDocument/foldingRange",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_folding_ranges(&res))
    }

    /// Requests semantic selection hierarchy via `textDocument/selectionRange` (Expand/Shrink Selection).
    pub async fn request_selection_ranges(
        &self,
        uri: &str,
        positions: &[LspPosition],
    ) -> DcResult<Vec<LspSelectionRange>> {
        let enc = self.position_encoding();
        let wire_positions: Vec<_> = positions
            .iter()
            .map(|&p| self.ropes.editor_to_wire(uri, p, enc))
            .collect();
        let res = self
            .send_request(
                "textDocument/selectionRange",
                json!({
                    "textDocument": { "uri": uri },
                    "positions": wire_positions,
                }),
            )
            .await?;
        Ok(parse_selection_ranges_with_ropes(
            &res,
            uri,
            &self.ropes,
            enc,
        ))
    }

    /// Requests clickable document links via `textDocument/documentLink`.
    pub async fn request_document_links(&self, uri: &str) -> DcResult<Vec<LspDocumentLink>> {
        let enc = self.position_encoding();
        let res = self
            .send_request(
                "textDocument/documentLink",
                json!({
                    "textDocument": { "uri": uri },
                }),
            )
            .await?;
        Ok(parse_document_links_with_ropes(&res, uri, &self.ropes, enc))
    }

    /// Pulls document diagnostics via LSP 3.17 `textDocument/diagnostic` (using `previousResultId`
    /// and respecting `unchanged` responses), falling back to cached push diagnostics when the
    /// server does not advertise `diagnosticProvider`.
    pub async fn request_document_diagnostics(
        &self,
        uri: &str,
    ) -> DcResult<LspPullDiagnosticsResult> {
        let caps = self.capabilities_summary();
        if !caps.supports_pull_diagnostics {
            return Ok(LspPullDiagnosticsResult {
                uri: uri.to_owned(),
                result_id: None,
                unchanged: false,
                used_pull_protocol: false,
                diagnostics: self.diagnostics_for_uri(uri),
            });
        }

        let key = normalize_uri_key(uri);
        let prev_id = {
            let guard = match self.diagnostic_result_ids.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.get(&key).cloned()
        };

        let mut params = json!({ "textDocument": { "uri": uri } });
        if let Some(id) = prev_id
            && let Some(map) = params.as_object_mut()
        {
            map.insert("previousResultId".to_owned(), Value::String(id));
        }

        let enc = self.position_encoding();
        let res = self.send_request("textDocument/diagnostic", params).await?;
        let reports =
            parse_document_diagnostic_report(uri, &res, Some(self.kind), &self.ropes, enc);

        let mut primary_report: Option<LspPullDiagnosticsResult> = None;
        for mut report in reports {
            let r_key = normalize_uri_key(&report.uri);
            if let Some(ref next_id) = report.result_id {
                let mut ids = match self.diagnostic_result_ids.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                ids.insert(r_key.clone(), next_id.clone());
            }
            if report.unchanged {
                report.diagnostics = self.diagnostics_for_uri(&report.uri);
            } else {
                {
                    let mut diags = match self.diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if report.diagnostics.is_empty() {
                        diags.remove(&r_key);
                    } else {
                        diags.insert(r_key, report.diagnostics.clone());
                    }
                }
                let _ = self.events.send(LspEvent::Diagnostics {
                    kind: self.kind,
                    uri: report.uri.clone(),
                    diagnostics: report.diagnostics.clone(),
                });
            }
            if primary_report.is_none() {
                primary_report = Some(report);
            }
        }

        Ok(primary_report.unwrap_or(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id: None,
            unchanged: false,
            used_pull_protocol: true,
            diagnostics: Vec::new(),
        }))
    }

    /// Pulls workspace diagnostics via LSP 3.17 `workspace/diagnostic`, falling back to cached
    /// push diagnostics when the server does not advertise `workspaceDiagnostics`.
    pub async fn request_workspace_diagnostics(&self) -> DcResult<LspWorkspaceDiagnosticsResult> {
        let caps = self.capabilities_summary();
        if !caps.supports_workspace_pull_diagnostics {
            return Ok(LspWorkspaceDiagnosticsResult {
                used_pull_protocol: false,
                documents: Vec::new(),
                diagnostics: self.all_diagnostics(),
            });
        }

        let prev_entries: Vec<Value> = {
            let guard = match self.diagnostic_result_ids.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard
                .iter()
                .map(|(uri, id)| json!({ "uri": uri, "value": id }))
                .collect()
        };

        let enc = self.position_encoding();
        let res = self
            .send_request(
                "workspace/diagnostic",
                json!({ "previousResultIds": prev_entries }),
            )
            .await?;
        let mut reports =
            parse_workspace_diagnostic_report(&res, Some(self.kind), &self.ropes, enc);

        for report in &mut reports {
            let r_key = normalize_uri_key(&report.uri);
            if let Some(ref next_id) = report.result_id {
                let mut ids = match self.diagnostic_result_ids.write() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                ids.insert(r_key.clone(), next_id.clone());
            }
            if report.unchanged {
                report.diagnostics = self.diagnostics_for_uri(&report.uri);
            } else {
                {
                    let mut diags = match self.diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if report.diagnostics.is_empty() {
                        diags.remove(&r_key);
                    } else {
                        diags.insert(r_key, report.diagnostics.clone());
                    }
                }
                let _ = self.events.send(LspEvent::Diagnostics {
                    kind: self.kind,
                    uri: report.uri.clone(),
                    diagnostics: report.diagnostics.clone(),
                });
            }
        }

        Ok(LspWorkspaceDiagnosticsResult {
            used_pull_protocol: true,
            documents: reports,
            diagnostics: self.all_diagnostics(),
        })
    }

    /// Sends a `workspace/didChangeWatchedFiles` notification.
    pub fn did_change_watched_files(&self, changes: &[LspFileEvent]) -> DcResult<()> {
        if changes.is_empty() {
            return Ok(());
        }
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

    /// Performs an orderly LSP `shutdown` request followed by a flushed `exit` notification.
    pub async fn shutdown(&self) -> DcResult<()> {
        self.shutting_down.store(true, Ordering::SeqCst);
        let shutdown_result = self.send_request("shutdown", Value::Null).await;
        let _ = self.send_notification("exit", Value::Null);

        self.update_status(|st| {
            st.state = LspServerState::Stopped;
            st.progress = None;
            st.message = Some("Stopped".to_owned());
        });

        // Cancel any pending applyEdit waiters so spawned tasks exit immediately.
        {
            let mut apply_guard = self.pending_apply_edits.lock().await;
            for (_, tx) in apply_guard.drain() {
                let _ = tx.send((false, Some("LSP client shut down".to_owned())));
            }
        }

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

fn build_semantic_tokens_capabilities() -> Value {
    json!({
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
    })
}

fn build_text_document_capabilities() -> Value {
    let completion = json!({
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
    });
    let signature_help = json!({
        "signatureInformation": {
            "documentationFormat": ["markdown", "plaintext"],
            "parameterInformation": { "labelOffsetSupport": true },
            "activeParameterSupport": true
        }
    });
    let code_action = json!({
        "codeActionLiteralSupport": {
            "codeActionKind": {
                "valueSet": [
                    "quickfix", "refactor", "refactor.extract", "refactor.inline",
                    "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"
                ]
            }
        }
    });
    let semantic_tokens = build_semantic_tokens_capabilities();

    json!({
        "synchronization": {
            "didSave": true,
            "willSave": false,
            "dynamicRegistration": false
        },
        "completion": completion,
        "hover": { "contentFormat": ["markdown", "plaintext"] },
        "signatureHelp": signature_help,
        "declaration": { "linkSupport": true },
        "definition": { "linkSupport": true },
        "typeDefinition": { "linkSupport": true },
        "implementation": { "linkSupport": true },
        "references": {},
        "documentHighlight": {},
        "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
        "foldingRange": { "lineFoldingOnly": true },
        "selectionRange": {},
        "documentLink": { "tooltipSupport": true },
        "codeLens": {},
        "linkedEditingRange": {},
        "callHierarchy": {},
        "typeHierarchy": {},
        "rename": { "prepareSupport": true },
        "codeAction": code_action,
        "inlayHint": {},
        "formatting": {},
        "diagnostic": {
            "dynamicRegistration": false,
            "relatedDocumentSupport": true
        },
        "semanticTokens": semantic_tokens,
        "publishDiagnostics": {
            "tagSupport": { "valueSet": [1, 2] },
            "relatedInformation": true
        }
    })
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

/// Builds a 1:1 `workspace/configuration` JSON array for all 14 [`LspServerKind`] variants
/// with both Python path and Workspace Trust enforcement.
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
        "includeCompletionsWithInsertText": true,
        "providePrefixAndSuffixTextForRename": false,
        "useAliasesForRenames": false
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
        LspServerKind::Eslint => match section {
            "" | "eslint" => json!({
                "validate": ["javascript", "javascriptreact", "typescript", "typescriptreact", "vue", "svelte"],
                "format": { "enable": false },
                "codeAction": {
                    "disableRuleComment": { "enable": true, "location": "separateLine" },
                    "showDocumentation": { "enable": true }
                },
                "workingDirectory": { "mode": "auto" },
                "run": "onType"
            }),
            _ => Value::Null,
        },
        LspServerKind::Angular => match section {
            "" | "angular" => json!({
                "strictTemplates": true,
                "suggestFromAngular": true
            }),
            "typescript" => typescript_language_config(),
            _ => Value::Null,
        },
        LspServerKind::Vue => match section {
            "" | "vue" | "volar" => json!({
                "autoInsert": { "dotValue": true },
                "inlayHints": { "missingProps": true }
            }),
            "typescript" => typescript_language_config(),
            _ => Value::Null,
        },
        LspServerKind::Svelte => match section {
            "" | "svelte" => json!({
                "plugin": {
                    "typescript": { "enable": true, "diagnostics": { "enable": true } },
                    "css": { "enable": true },
                    "html": { "enable": true }
                }
            }),
            _ => Value::Null,
        },
        LspServerKind::Html => match section {
            "" | "html" => json!({
                "format": { "enable": true },
                "suggest": { "html5": true },
                "autoClosingTags": true
            }),
            _ => Value::Null,
        },
        LspServerKind::Css => match section {
            "" | "css" | "scss" | "less" => json!({
                "validate": true,
                "lint": { "unknownAtRules": "warning" },
                "completion": { "triggerPropertyValueCompletion": true }
            }),
            _ => Value::Null,
        },
        LspServerKind::Json => match section {
            "" | "json" => json!({
                "format": { "enable": true },
                "validate": { "enable": true }
            }),
            _ => Value::Null,
        },
        LspServerKind::Tailwind => match section {
            "" | "tailwindCSS" => json!({
                "validate": true,
                "lint": { "cssConflict": "warning" },
                "emmetCompletions": false
            }),
            _ => Value::Null,
        },
        LspServerKind::Sql => match section {
            "" | "sqls" | "sql" => json!({
                "lowercaseKeywords": false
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
        LspServerKind::Go => match section {
            "" | "gopls" => json!({ "staticcheck": true, "usePlaceholders": true }),
            _ => Value::Null,
        },
        LspServerKind::Clangd
        | LspServerKind::CSharp
        | LspServerKind::Php
        | LspServerKind::Ruby
        | LspServerKind::Kotlin
        | LspServerKind::Swift
        | LspServerKind::Bash
        | LspServerKind::Yaml
        | LspServerKind::Toml
        | LspServerKind::Dockerfile
        | LspServerKind::Lua
        | LspServerKind::Zig
        | LspServerKind::Terraform
        | LspServerKind::GraphQl
        | LspServerKind::Protobuf
        | LspServerKind::Custom => Value::Null,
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

struct ReaderContext {
    kind: LspServerKind,
    workspace_trusted: bool,
    ropes: Arc<DocumentRopeStore>,
    position_encoding: Arc<RwLock<PositionEncoding>>,
    pending: PendingMap,
    pending_apply_edits: PendingApplyEditMap,
    next_apply_edit_id: Arc<AtomicU64>,
    diagnostics: Arc<RwLock<BTreeMap<String, Vec<LspDiagnostic>>>>,
    active_progress: Arc<RwLock<BTreeMap<String, LspProgressStatus>>>,
    status: Arc<RwLock<LspServerStatus>>,
    logs: Arc<RwLock<VecDeque<String>>>,
    python_path: Arc<RwLock<Option<String>>>,
    events: broadcast::Sender<LspEvent>,
    write_tx: mpsc::UnboundedSender<Vec<u8>>,
}

async fn dispatch_incoming_message(ctx: &ReaderContext, msg: Value) {
    let has_id = msg.get("id").is_some();
    let method = msg.get("method").and_then(Value::as_str);

    // 1. Response to a client-initiated request (has `id`, no `method`).
    if has_id && method.is_none() {
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            let sender = {
                let mut guard = ctx.pending.lock().await;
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

    let encoding = match ctx.position_encoding.read() {
        Ok(g) => *g,
        Err(poisoned) => *poisoned.into_inner(),
    };

    // 2. Server-initiated request (has both `id` and `method`).
    if has_id && let Some(req_method) = method {
        let req_id = msg.get("id").cloned().unwrap_or(Value::Null);
        let params = msg.get("params").unwrap_or(&Value::Null);

        if req_method == "workspace/applyEdit" {
            let label = params
                .get("label")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let parsed_edit = params
                .get("edit")
                .and_then(|e| parse_workspace_edit_with_ropes(e, &ctx.ropes, encoding));
            let Some(edit) = parsed_edit else {
                let reply = json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": { "applied": false, "failureReason": "empty workspace edit" }
                });
                if let Ok(framed) = encode_rpc_message(&reply) {
                    let _ = ctx.write_tx.send(framed);
                }
                return;
            };

            let seq = ctx.next_apply_edit_id.fetch_add(1, Ordering::Relaxed);
            let edit_id = format!("{:?}-{seq}", ctx.kind);
            let (tx, rx) = oneshot::channel::<(bool, Option<String>)>();
            {
                let mut guard = ctx.pending_apply_edits.lock().await;
                guard.insert(edit_id.clone(), tx);
            }
            let _ = ctx.events.send(LspEvent::ApplyEdit {
                edit_id: edit_id.clone(),
                kind: ctx.kind,
                label,
                edit,
            });

            // Wait asynchronously for user preview decision without blocking the reader pump!
            let write_tx = ctx.write_tx.clone();
            let pending_map = Arc::clone(&ctx.pending_apply_edits);
            tokio::spawn(async move {
                let (applied, failure_reason) =
                    match tokio::time::timeout(APPLY_EDIT_CONFIRM_TIMEOUT, rx).await {
                        Ok(Ok(decision)) => decision,
                        Ok(Err(_)) => (false, Some("workspace edit cancelled".to_owned())),
                        Err(_) => {
                            let mut guard = pending_map.lock().await;
                            guard.remove(&edit_id);
                            (
                                false,
                                Some("workspace edit preview confirmation timed out".to_owned()),
                            )
                        }
                    };
                let mut result_obj = json!({ "applied": applied });
                if let (Some(reason), Some(map)) = (failure_reason, result_obj.as_object_mut()) {
                    map.insert("failureReason".to_owned(), Value::String(reason));
                }
                let reply = json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": result_obj,
                });
                if let Ok(framed) = encode_rpc_message(&reply) {
                    let _ = write_tx.send(framed);
                }
            });
            return;
        }

        let response_result = match req_method {
            // LSP 3.17 requires the returned array to match `params.items.len()` 1:1.
            "workspace/configuration" => {
                let resolved_py = match ctx.python_path.read() {
                    Ok(g) => g.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                };
                build_workspace_configuration_response_full(
                    ctx.kind,
                    params,
                    resolved_py.as_deref(),
                    ctx.workspace_trusted,
                )
            }
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability" => Value::Null,
            _ => Value::Null,
        };
        let reply = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": response_result,
        });
        if let Ok(framed) = encode_rpc_message(&reply) {
            let _ = ctx.write_tx.send(framed);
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
            if let Some((uri, items)) =
                parse_publish_diagnostics_with_ropes(params, Some(ctx.kind), &ctx.ropes, encoding)
            {
                let key = normalize_uri_key(&uri);
                {
                    let mut guard = match ctx.diagnostics.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if items.is_empty() {
                        guard.remove(&key);
                        guard.remove(&uri);
                    } else {
                        guard.insert(key, items.clone());
                    }
                }
                let _ = ctx.events.send(LspEvent::Diagnostics {
                    kind: ctx.kind,
                    uri,
                    diagnostics: items,
                });
            }
        }
        "$/progress" => {
            if let Some(progress) = parse_progress_params(params) {
                let active_snapshot = {
                    let mut active = match ctx.active_progress.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if progress.done {
                        active.remove(&progress.token);
                    } else {
                        active.insert(progress.token.clone(), progress.clone());
                    }
                    active.values().next_back().cloned()
                };

                let snapshot = {
                    let mut guard = match ctx.status.write() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if let Some(current) = active_snapshot {
                        guard.state = LspServerState::Indexing;
                        guard.message = current
                            .message
                            .clone()
                            .or_else(|| Some(current.title.clone()));
                        guard.progress = Some(current);
                    } else {
                        guard.state = LspServerState::Ready;
                        guard.progress = None;
                        guard.message = Some("Ready".to_owned());
                    }
                    guard.clone()
                };
                let _ = ctx.events.send(LspEvent::Progress {
                    kind: ctx.kind,
                    progress,
                });
                let _ = ctx
                    .events
                    .send(LspEvent::StatusChanged { status: snapshot });
            }
        }
        "window/logMessage" | "window/showMessage" => {
            if let Some(message) = params.get("message").and_then(Value::as_str) {
                push_bounded_log(&ctx.logs, message.to_owned());
                let _ = ctx.events.send(LspEvent::LogMessage {
                    kind: ctx.kind,
                    message: message.to_owned(),
                });
            }
        }
        _ => {}
    }
}

async fn mark_transport_closed(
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

#[derive(Debug, Clone)]
struct TrackedDocumentState {
    uri: String,
    language_id: String,
    version: i32,
}

fn normalize_root_key(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned()
}

fn merge_json_value(target: &mut Value, overlay: Value) {
    match (target, overlay) {
        (Value::Object(t_map), Value::Object(o_map)) => {
            for (k, v) in o_map {
                match t_map.get_mut(&k) {
                    Some(existing) => merge_json_value(existing, v),
                    None => {
                        t_map.insert(k, v);
                    }
                }
            }
        }
        (slot, replacement) => {
            *slot = replacement;
        }
    }
}

type CustomClientMap = BTreeMap<(String, String), (CustomLspServerSpec, Arc<LspClient>)>;

/// Manages multiple active language servers across single- and multi-root workspaces
/// (multiple servers per document + per-project-root monorepo instances), owning the
/// shared [`DocumentRopeStore`] and monotonic document sync versions.
pub struct LspOrchestrator {
    clients: RwLock<BTreeMap<LspServerInstanceKey, Arc<LspClient>>>,
    custom_clients: RwLock<CustomClientMap>,
    restart_counts: RwLock<BTreeMap<LspServerInstanceKey, u32>>,
    launch_configs: RwLock<BTreeMap<LspServerInstanceKey, (PathBuf, bool)>>,
    ropes: Arc<DocumentRopeStore>,
    tracked_docs: RwLock<HashMap<String, TrackedDocumentState>>,
    workspace_folders: RwLock<Vec<PathBuf>>,
    formatting_priority: RwLock<HashMap<String, Vec<LspServerKind>>>,
    java_bundles: RwLock<Vec<String>>,
    config_dir: RwLock<Option<PathBuf>>,
    events: broadcast::Sender<LspEvent>,
}

impl Default for LspOrchestrator {
    fn default() -> Self {
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY * 2);
        Self {
            clients: RwLock::new(BTreeMap::new()),
            custom_clients: RwLock::new(BTreeMap::new()),
            restart_counts: RwLock::new(BTreeMap::new()),
            launch_configs: RwLock::new(BTreeMap::new()),
            ropes: Arc::new(DocumentRopeStore::new()),
            tracked_docs: RwLock::new(HashMap::new()),
            workspace_folders: RwLock::new(Vec::new()),
            formatting_priority: RwLock::new(HashMap::new()),
            java_bundles: RwLock::new(Vec::new()),
            config_dir: RwLock::new(None),
            events,
        }
    }
}

impl LspOrchestrator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures the IDE application config directory used for isolated LSP server discovery
    /// (`<config_dir>/lsp-servers/`) and custom server configs (`lsp.json`, `.dc/lsp.json`).
    pub fn set_config_dir(&self, dir: PathBuf) {
        let mut guard = match self.config_dir.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = Some(dir);
    }

    /// Returns the configured IDE application config directory, if set.
    #[must_use]
    pub fn config_dir(&self) -> Option<PathBuf> {
        let guard = match self.config_dir.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.clone()
    }

    /// Returns `<config_dir>/lsp-servers` if configured.
    #[must_use]
    pub fn lsp_servers_dir(&self) -> Option<PathBuf> {
        self.config_dir().map(|d| d.join("lsp-servers"))
    }

    /// Returns the shared [`DocumentRopeStore`] used by all managed clients.
    #[must_use]
    pub fn ropes(&self) -> Arc<DocumentRopeStore> {
        Arc::clone(&self.ropes)
    }

    /// Subscribes to aggregated live LSP events across all managed servers.
    pub fn subscribe(&self) -> broadcast::Receiver<LspEvent> {
        self.events.subscribe()
    }

    /// Configures OSGi bundle JARs (such as `com.microsoft.java.debug.plugin-*.jar`) passed to
    /// `jdtls` when starting Java language servers in trusted workspaces.
    pub fn set_java_bundles(&self, bundles: Vec<String>) {
        let mut guard = match self.java_bundles.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = bundles;
    }

    /// Invokes LSP `workspace/executeCommand` on an active server of `kind`.
    pub async fn execute_command(
        &self,
        kind: LspServerKind,
        command: &str,
        arguments: Vec<Value>,
    ) -> DcResult<Value> {
        let client = self.client(kind).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "No active '{}' language server running",
                    kind.display_name()
                ),
            )
        })?;
        client.execute_command(command, arguments).await
    }

    /// Registers a client keyed by `(kind, workspace_root)`.
    pub fn register_client(&self, kind: LspServerKind, client: Arc<LspClient>) {
        let root_str = client
            .status()
            .workspace_root
            .map(|r| normalize_root_key(Path::new(&r)))
            .unwrap_or_default();
        self.register_client_for_root(LspServerInstanceKey::new(kind, root_str), client);
    }

    /// Registers a client under an explicit `(kind, root_path)` instance key and relays its events.
    pub fn register_client_for_root(&self, key: LspServerInstanceKey, client: Arc<LspClient>) {
        let mut rx = client.subscribe();
        let bus = self.events.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let _ = bus.send(ev);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let mut guard = match self.clients.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(key, client);
    }

    /// Replaces the active workspace folder list and notifies all running language servers via
    /// `workspace/didChangeWorkspaceFolders`.
    pub fn update_workspace_folders(&self, folders: Vec<PathBuf>) {
        let (added, removed) = {
            let mut guard = match self.workspace_folders.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let prev_set: HashSet<String> = guard.iter().map(|p| normalize_root_key(p)).collect();
            let next_set: HashSet<String> = folders.iter().map(|p| normalize_root_key(p)).collect();
            let added: Vec<PathBuf> = folders
                .iter()
                .filter(|p| !prev_set.contains(&normalize_root_key(p)))
                .cloned()
                .collect();
            let removed: Vec<PathBuf> = guard
                .iter()
                .filter(|p| !next_set.contains(&normalize_root_key(p)))
                .cloned()
                .collect();
            *guard = folders;
            (added, removed)
        };

        if added.is_empty() && removed.is_empty() {
            return;
        }
        let active = self.all_clients();
        for client in active {
            let _ = client.did_change_workspace_folders(&added, &removed);
        }
    }

    /// Returns the currently registered workspace folders.
    #[must_use]
    pub fn workspace_folders(&self) -> Vec<PathBuf> {
        match self.workspace_folders.read() {
            Ok(g) => g.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Configures formatting server priority order for a language ID (e.g. `"python": [PythonRuff, Python]`).
    pub fn set_formatting_priority(
        &self,
        language_id: impl Into<String>,
        order: Vec<LspServerKind>,
    ) {
        let mut guard = match self.formatting_priority.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(language_id.into().trim().to_ascii_lowercase(), order);
    }

    /// Returns configured formatting server priority order for `language_id`, if any.
    #[must_use]
    pub fn formatting_priority_for(&self, language_id: &str) -> Vec<LspServerKind> {
        let guard = match self.formatting_priority.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .get(&language_id.trim().to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    /// Returns all currently registered active clients (built-in + custom).
    #[must_use]
    pub fn all_clients(&self) -> Vec<Arc<LspClient>> {
        let mut all: Vec<Arc<LspClient>> = {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.values().cloned().collect()
        };
        let custom_guard = match self.custom_clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        all.extend(custom_guard.values().map(|(_, c)| Arc::clone(c)));
        all
    }

    /// Returns recent stderr / log lines captured for `kind` (merged across roots).
    pub fn recent_logs(&self, kind: LspServerKind) -> Vec<String> {
        let mut logs: Vec<String> = {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard
                .iter()
                .filter(|(k, _)| k.kind == kind)
                .flat_map(|(_, c)| c.recent_logs())
                .collect()
        };
        if kind == LspServerKind::Custom {
            let custom_guard = match self.custom_clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            logs.extend(custom_guard.values().flat_map(|(_, c)| c.recent_logs()));
        }
        logs
    }

    /// Returns the first active client matching `kind`, if started.
    pub fn client(&self, kind: LspServerKind) -> Option<Arc<LspClient>> {
        if kind == LspServerKind::Custom {
            let custom_guard = match self.custom_clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some((_, client)) = custom_guard.values().next() {
                return Some(Arc::clone(client));
            }
        }
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .iter()
            .find(|(k, _)| k.kind == kind)
            .map(|(_, c)| Arc::clone(c))
    }

    /// Returns the active custom client matching exact `(server_id, root)`.
    pub fn custom_client_for_root(&self, server_id: &str, root: &Path) -> Option<Arc<LspClient>> {
        let key = (server_id.to_owned(), normalize_root_key(root));
        let guard = match self.custom_clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&key).map(|(_, c)| Arc::clone(c))
    }

    /// Returns the active client matching exact `(kind, root)`.
    pub fn client_for_root(&self, kind: LspServerKind, root: &Path) -> Option<Arc<LspClient>> {
        let key = LspServerInstanceKey::new(kind, normalize_root_key(root));
        let guard = match self.clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&key).cloned()
    }

    /// Resolves all active clients applicable to `uri` (primary first, then supplementary,
    /// followed by matching custom servers), routing each server to its nearest project root!
    #[must_use]
    pub fn clients_for_uri(&self, uri: &str, language_id: Option<&str>) -> Vec<Arc<LspClient>> {
        let file_path = file_uri_to_path(uri);
        let plan = language_id
            .and_then(server_kinds_for_language_id)
            .or_else(|| file_path.as_deref().and_then(server_kinds_for_path));

        let folders = self.workspace_folders();
        let mut matched = Vec::new();
        if let Some(plan) = plan {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            for kind in plan.all_kinds() {
                if let Some(client) =
                    select_best_client_for_kind(&guard, kind, file_path.as_deref(), &folders)
                {
                    matched.push(client);
                }
            }
        }

        // Route matching active custom servers (selecting the most specific root per custom server ID)
        let custom_guard = match self.custom_clients.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let norm_file = file_path.as_deref().map(normalize_root_key);
        let mut best_custom: BTreeMap<&str, (usize, Arc<LspClient>)> = BTreeMap::new();
        for ((server_id, root_key), (spec, client)) in custom_guard.iter() {
            if !spec.matches_document(file_path.as_deref(), language_id) {
                continue;
            }
            let score = match norm_file.as_deref() {
                Some(fp) if fp == root_key || fp.starts_with(&format!("{root_key}/")) => {
                    root_key.len() + 1
                }
                Some(_) if !root_key.is_empty() => continue,
                _ => 0,
            };
            match best_custom.get(server_id.as_str()) {
                Some((prev_score, _)) if *prev_score >= score => {}
                _ => {
                    best_custom.insert(server_id.as_str(), (score, Arc::clone(client)));
                }
            }
        }
        for (_, (_, client)) in best_custom {
            matched.push(client);
        }
        matched
    }

    /// Synchronizes a newly opened document directly from Rust (`dc-editor-core` Rope) to all
    /// matching running language servers without traversing IPC.
    pub fn sync_open_document(&self, uri: &str, language_id: &str, rope: Rope) -> i32 {
        let key = normalize_uri_key(uri);
        self.ropes.upsert(uri, rope.clone());

        let version = {
            let mut docs = match self.tracked_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = docs.entry(key).or_insert_with(|| TrackedDocumentState {
                uri: uri.to_owned(),
                language_id: language_id.to_owned(),
                version: 0,
            });
            entry.uri = uri.to_owned();
            entry.language_id = language_id.to_owned();
            entry.version = entry.version.saturating_add(1);
            entry.version
        };

        let text = rope.to_string();
        for client in self.clients_for_uri(uri, Some(language_id)) {
            if client.is_document_open(uri) {
                let _ = client.send_did_change_wire(
                    uri,
                    version,
                    vec![TextDocumentContentChange::full(text.clone())],
                );
            } else {
                let _ = client.did_open(uri, language_id, version, &text);
            }
        }
        version
    }

    /// Synchronizes incremental `dc-editor-core` Rope mutations directly in Rust to all matching
    /// language servers with monotonic versioning.
    pub fn sync_document_mutations(
        &self,
        uri: &str,
        language_id: &str,
        post_edit_rope: Rope,
        mutations: &[LspSyncMutation],
    ) -> i32 {
        let key = normalize_uri_key(uri);
        self.ropes.upsert(uri, post_edit_rope.clone());

        let version = {
            let mut docs = match self.tracked_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = docs.entry(key).or_insert_with(|| TrackedDocumentState {
                uri: uri.to_owned(),
                language_id: language_id.to_owned(),
                version: 0,
            });
            entry.uri = uri.to_owned();
            if !language_id.is_empty() {
                entry.language_id = language_id.to_owned();
            }
            entry.version = entry.version.saturating_add(1);
            entry.version
        };

        let effective_lang = if language_id.is_empty() {
            None
        } else {
            Some(language_id)
        };
        let clients = self.clients_for_uri(uri, effective_lang);
        let mut full_text_cache: Option<String> = None;

        for client in clients {
            if !client.is_document_open(uri) {
                let text = full_text_cache.get_or_insert_with(|| post_edit_rope.to_string());
                let _ = client.did_open(uri, language_id, version, text);
            } else if !mutations.is_empty() {
                let _ = client.send_sync_mutations(uri, version, &post_edit_rope, mutations);
            }
        }
        version
    }

    /// Ensures every applicable running server has received `didOpen` for a tracked document
    /// before executing any LSP query.
    pub fn ensure_document_synced(&self, uri: &str, language_id: Option<&str>) {
        let key = normalize_uri_key(uri);
        let tracked = {
            let docs = match self.tracked_docs.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            docs.get(&key).cloned()
        };
        let Some(state) = tracked else {
            return;
        };
        let Some(rope) = self.ropes.get_open(uri) else {
            return;
        };
        let lang = language_id.unwrap_or(state.language_id.as_str());
        let clients = self.clients_for_uri(uri, Some(lang));
        let mut text_cache: Option<String> = None;
        for client in clients {
            if !client.is_document_open(uri) {
                let text = text_cache.get_or_insert_with(|| rope.to_string());
                let _ = client.did_open(&state.uri, lang, state.version, text);
            }
        }
    }

    /// Notifies all matching servers that a document was saved.
    ///
    /// Only includes document `text` for servers that advertised `textDocumentSync.save.includeText`.
    pub fn sync_save_document(&self, uri: &str, language_id: Option<&str>, text: Option<&str>) {
        for client in self.clients_for_uri(uri, language_id) {
            if client.is_document_open(uri) {
                let payload_text = if client.capabilities_summary().save_include_text {
                    text
                } else {
                    None
                };
                let _ = client.did_save(uri, payload_text);
            }
        }
    }

    /// Closes a document across every language server that had it open and evicts its live Rope.
    pub fn sync_close_document(&self, uri: &str) {
        let key = normalize_uri_key(uri);
        {
            let mut docs = match self.tracked_docs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            docs.remove(&key);
        }
        self.ropes.remove(uri);
        for client in self.all_clients() {
            if client.is_document_open(uri) {
                let _ = client.did_close(uri);
            }
        }
    }

    /// Broadcasts `workspace/didChangeWatchedFiles` to every running language server.
    pub fn did_change_watched_files_all(&self, changes: &[LspFileEvent]) {
        if changes.is_empty() {
            return;
        }
        for client in self.all_clients() {
            let _ = client.did_change_watched_files(changes);
        }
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

    /// Discovers, spawns, and initializes the requested language server for `project_root`
    /// while enforcing Workspace Trust for workspace-local binaries (`node_modules/.bin`, `.venv`).
    pub async fn start_server_with_trust(
        &self,
        project_root: &Path,
        kind: LspServerKind,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        if kind == LspServerKind::Custom {
            let Some(cfg_dir) = self.config_dir() else {
                return Err(DcError::new(
                    DcErrorCode::NotFound,
                    "No config directory configured for custom LSP servers",
                ));
            };
            let specs =
                effective_custom_servers_for_workspace(&cfg_dir, project_root, workspace_trusted)?;
            let mut first_status: Option<LspServerStatus> = None;
            for spec in specs {
                if let Ok(st) = self
                    .start_custom_server_with_trust(&spec, project_root, workspace_trusted)
                    .await
                    && first_status.is_none()
                {
                    first_status = Some(st);
                }
            }
            return first_status.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    "No enabled/approved custom LSP server configured for this workspace",
                )
            });
        }

        let root_key = normalize_root_key(project_root);
        let instance_key = LspServerInstanceKey::new(kind, root_key);

        if let Some(existing) = self.client_for_root(kind, project_root) {
            let st = existing.status();
            if matches!(
                st.state,
                LspServerState::Ready | LspServerState::Indexing | LspServerState::Starting
            ) {
                return Ok(st);
            }
        }

        // Check IDE-managed installs + project_root + workspace folders
        let lsp_servers_dir = self.lsp_servers_dir();
        let mut detected = crate::discovery::detect_language_servers_for_trust_with_dir(
            project_root,
            workspace_trusted,
            lsp_servers_dir.as_deref(),
        )
        .into_iter()
        .find(|s| s.kind == kind);
        if detected.is_none() {
            for folder in self.workspace_folders() {
                if folder != project_root {
                    detected = crate::discovery::detect_language_servers_for_trust_with_dir(
                        &folder,
                        workspace_trusted,
                        lsp_servers_dir.as_deref(),
                    )
                    .into_iter()
                    .find(|s| s.kind == kind);
                    if detected.is_some() {
                        break;
                    }
                }
            }
        }

        let detected = detected.ok_or_else(|| {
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
            *guard.get(&instance_key).unwrap_or(&0)
        };

        {
            let mut cfgs = match self.launch_configs.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            cfgs.insert(
                instance_key.clone(),
                (project_root.to_path_buf(), workspace_trusted),
            );
        }

        let client = Arc::new(LspClient::spawn_with_ropes(
            &detected,
            project_root,
            restart_count,
            workspace_trusted,
            Arc::clone(&self.ropes),
        )?);
        if kind == LspServerKind::Python {
            let py_env =
                crate::python_env::detect_python_environment(project_root, None, workspace_trusted);
            client.set_python_path(py_env.selected.map(|env| env.python_path));
        }
        if kind == LspServerKind::Java && workspace_trusted {
            let bundles = match self.java_bundles.read() {
                Ok(g) => g.clone(),
                Err(poisoned) => poisoned.into_inner().clone(),
            };
            client.set_java_bundles(bundles);
        }
        let mut init_folders = self.workspace_folders();
        if !init_folders
            .iter()
            .any(|f| normalize_root_key(f) == instance_key.root)
        {
            init_folders.insert(0, project_root.to_path_buf());
        }
        client
            .initialize_with_folders(project_root, &init_folders)
            .await?;
        let status = client.status();
        self.register_client_for_root(instance_key, Arc::clone(&client));
        let _ = self.events.send(LspEvent::StatusChanged {
            status: status.clone(),
        });

        // Sync any already-open tracked documents belonging to this server/root immediately!
        self.sync_tracked_docs_to_client(&client, project_root);

        Ok(status)
    }

    /// Spawns, initializes, and registers a specific custom LSP server (`lsp.json` or approved
    /// `.dc/lsp.json`) keyed by `(spec.id, normalized_project_root)`.
    pub async fn start_custom_server_with_trust(
        &self,
        spec: &CustomLspServerSpec,
        project_root: &Path,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        let root_key = normalize_root_key(project_root);
        let key = (spec.id.clone(), root_key.clone());

        if let Some(existing) = self.custom_client_for_root(&spec.id, project_root) {
            let st = existing.status();
            if matches!(
                st.state,
                LspServerState::Ready | LspServerState::Indexing | LspServerState::Starting
            ) {
                return Ok(st);
            }
        }

        let detected = spec.to_detected_server();
        let client = Arc::new(LspClient::spawn_with_ropes(
            &detected,
            project_root,
            0,
            workspace_trusted,
            Arc::clone(&self.ropes),
        )?);
        let mut init_folders = self.workspace_folders();
        if !init_folders
            .iter()
            .any(|f| normalize_root_key(f) == root_key)
        {
            init_folders.insert(0, project_root.to_path_buf());
        }
        client
            .initialize_with_folders(project_root, &init_folders)
            .await?;
        let status = client.status();

        // Relay custom client events into orchestrator bus
        let mut rx = client.subscribe();
        let bus = self.events.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let _ = bus.send(ev);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        {
            let mut guard = match self.custom_clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.insert(key, (spec.clone(), Arc::clone(&client)));
        }

        let _ = self.events.send(LspEvent::StatusChanged {
            status: status.clone(),
        });
        self.sync_tracked_docs_to_custom_client(&client, spec, project_root);
        Ok(status)
    }

    /// Starts all detected primary + supplementary servers AND matching user/approved-project
    /// custom servers for `file_path` at their nearest project roots.
    pub async fn ensure_servers_for_document(
        &self,
        file_path: &Path,
        language_id: &str,
        workspace_trusted: bool,
    ) -> Vec<LspServerStatus> {
        let folders = self.workspace_folders();
        let mut started = Vec::new();
        if let Some(plan) =
            server_kinds_for_language_id(language_id).or_else(|| server_kinds_for_path(file_path))
        {
            for kind in plan.all_kinds() {
                let project_root = detect_project_root_for_file(file_path, kind, &folders);
                if let Some(existing) = self.client_for_root(kind, &project_root) {
                    let st = existing.status();
                    if matches!(
                        st.state,
                        LspServerState::Ready | LspServerState::Indexing | LspServerState::Starting
                    ) {
                        started.push(st);
                        continue;
                    }
                }
                if let Ok(st) = self
                    .start_server_with_trust(&project_root, kind, workspace_trusted)
                    .await
                {
                    started.push(st);
                }
            }
        }

        // Load user (`lsp.json`) + approved project (`.dc/lsp.json`, strictly gated by workspace_trusted)
        if let Some(cfg_dir) = self.config_dir() {
            let ws_root = folders
                .iter()
                .filter(|f| file_path.starts_with(f.as_path()))
                .max_by_key(|f| f.components().count())
                .cloned()
                .or_else(|| folders.first().cloned())
                .or_else(|| file_path.parent().map(Path::to_path_buf));
            if let Some(ws_root) = ws_root
                && let Ok(custom_specs) =
                    effective_custom_servers_for_workspace(&cfg_dir, &ws_root, workspace_trusted)
            {
                for spec in custom_specs {
                    if !spec.matches_document(Some(file_path), Some(language_id)) {
                        continue;
                    }
                    let custom_root = detect_project_root_for_custom_markers(
                        file_path,
                        &spec.root_markers,
                        &folders,
                    );
                    if let Ok(st) = self
                        .start_custom_server_with_trust(&spec, &custom_root, workspace_trusted)
                        .await
                    {
                        started.push(st);
                    }
                }
            }
        }
        started
    }

    fn sync_tracked_docs_to_custom_client(
        &self,
        client: &LspClient,
        spec: &CustomLspServerSpec,
        project_root: &Path,
    ) {
        let tracked: Vec<TrackedDocumentState> = {
            let guard = match self.tracked_docs.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.values().cloned().collect()
        };
        let root_norm = normalize_root_key(project_root);
        for doc in tracked {
            let doc_path = file_uri_to_path(&doc.uri);
            if !spec.matches_document(doc_path.as_deref(), Some(&doc.language_id)) {
                continue;
            }
            if let Some(ref path) = doc_path {
                let norm_path = normalize_root_key(path);
                if norm_path != root_norm && !norm_path.starts_with(&format!("{root_norm}/")) {
                    continue;
                }
            }
            if !client.is_document_open(&doc.uri)
                && let Some(rope) = self.ropes.get_open(&doc.uri)
            {
                let _ = client.did_open(&doc.uri, &doc.language_id, doc.version, &rope.to_string());
            }
        }
    }

    fn sync_tracked_docs_to_client(&self, client: &LspClient, project_root: &Path) {
        let tracked: Vec<TrackedDocumentState> = {
            let guard = match self.tracked_docs.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.values().cloned().collect()
        };
        let root_norm = normalize_root_key(project_root);
        let folders = self.workspace_folders();
        for doc in tracked {
            let plan = server_kinds_for_language_id(&doc.language_id).or_else(|| {
                file_uri_to_path(&doc.uri)
                    .as_deref()
                    .and_then(server_kinds_for_path)
            });
            let Some(plan) = plan else {
                continue;
            };
            if !plan.all_kinds().contains(&client.kind()) {
                continue;
            }
            if let Some(path) = file_uri_to_path(&doc.uri) {
                let doc_root = detect_project_root_for_file(&path, client.kind(), &folders);
                if normalize_root_key(&doc_root) != root_norm {
                    continue;
                }
            }
            if !client.is_document_open(&doc.uri)
                && let Some(rope) = self.ropes.get_open(&doc.uri)
            {
                let _ = client.did_open(&doc.uri, &doc.language_id, doc.version, &rope.to_string());
            }
        }
    }

    /// Checks whether the client for `kind` crashed unexpectedly and performs an exponential
    /// backoff restart (`1s -> 2s -> 4s`, up to 3 attempts).
    pub async fn ensure_client_alive(&self, kind: LspServerKind) -> DcResult<Arc<LspClient>> {
        let matched = {
            let guard = match self.clients.read() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard
                .iter()
                .find(|(k, _)| k.kind == kind)
                .map(|(k, c)| (k.clone(), Arc::clone(c)))
        };

        if let Some((instance_key, existing)) = matched {
            let st = existing.status();
            if !matches!(st.state, LspServerState::Error | LspServerState::Stopped)
                || existing.is_shutting_down()
            {
                return Ok(existing);
            }
            let attempts = {
                let guard = match self.restart_counts.read() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *guard.get(&instance_key).unwrap_or(&0)
            };
            if attempts < MAX_AUTO_CRASH_RESTARTS
                && let Some((root, trusted)) = {
                    let guard = match self.launch_configs.read() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.get(&instance_key).cloned()
                }
            {
                let backoff_secs = 1_u64 << attempts.min(2);
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                let _ = self.restart_server_with_trust(&root, kind, trusted).await?;
                if let Some(revived) = self.client_for_root(kind, &root) {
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

    /// Restarts the language server for `(kind, workspace_root)` with explicit Workspace Trust.
    pub async fn restart_server_with_trust(
        &self,
        workspace_root: &Path,
        kind: LspServerKind,
        workspace_trusted: bool,
    ) -> DcResult<LspServerStatus> {
        let instance_key = LspServerInstanceKey::new(kind, normalize_root_key(workspace_root));
        let _ = self.stop_server_for_root(kind, workspace_root).await;
        {
            let mut guard = match self.restart_counts.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let entry = guard.entry(instance_key).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        self.start_server_with_trust(workspace_root, kind, workspace_trusted)
            .await
    }

    /// Stops and removes the active language server for `(kind, workspace_root)`.
    pub async fn stop_server_for_root(
        &self,
        kind: LspServerKind,
        workspace_root: &Path,
    ) -> DcResult<()> {
        let key = LspServerInstanceKey::new(kind, normalize_root_key(workspace_root));
        let client = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.remove(&key)
        };
        if let Some(client) = client {
            client.shutdown().await?;
        }
        Ok(())
    }

    /// Stops and removes all active language servers of `kind`.
    pub async fn stop_server(&self, kind: LspServerKind) -> DcResult<()> {
        let mut matched: Vec<Arc<LspClient>> = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let keys: Vec<LspServerInstanceKey> =
                guard.keys().filter(|k| k.kind == kind).cloned().collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        };
        if kind == LspServerKind::Custom {
            let mut custom_guard = match self.custom_clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            matched.extend(
                std::mem::take(&mut *custom_guard)
                    .into_values()
                    .map(|(_, c)| c),
            );
        }
        for client in matched {
            let _ = client.shutdown().await;
        }
        Ok(())
    }

    /// Shuts down all managed language servers cleanly (built-in + custom).
    pub async fn shutdown_all(&self) -> DcResult<()> {
        let mut active: Vec<Arc<LspClient>> = {
            let mut guard = match self.clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            std::mem::take(&mut *guard).into_values().collect()
        };
        {
            let mut custom_guard = match self.custom_clients.write() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            active.extend(
                std::mem::take(&mut *custom_guard)
                    .into_values()
                    .map(|(_, c)| c),
            );
        }
        for client in active {
            let _ = client.shutdown().await;
        }
        Ok(())
    }

    /// Returns status snapshots for all active language servers (built-in + custom).
    pub fn statuses(&self) -> Vec<LspServerStatus> {
        self.all_clients().into_iter().map(|c| c.status()).collect()
    }

    /// Returns merged, deduplicated diagnostics for a single document URI across all active servers.
    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        deduplicate_diagnostics(
            self.all_clients()
                .into_iter()
                .flat_map(|c| c.diagnostics_for_uri(uri))
                .collect(),
        )
    }

    /// Returns all merged, deduplicated diagnostics across every active language server.
    pub fn all_diagnostics(&self) -> Vec<LspDiagnostic> {
        deduplicate_diagnostics(
            self.all_clients()
                .into_iter()
                .flat_map(|c| c.all_diagnostics())
                .collect(),
        )
    }

    /// Delivers a `workspace/applyEdit` confirmation or rejection to the server owning `edit_id`.
    pub async fn respond_apply_edit(
        &self,
        edit_id: &str,
        applied: bool,
        failure_reason: Option<String>,
    ) -> bool {
        for client in self.all_clients() {
            if client
                .respond_apply_edit(edit_id, applied, failure_reason.clone())
                .await
            {
                return true;
            }
        }
        false
    }

    // -----------------------------------------------------------------------
    // Multi-server merged intelligence operations
    // -----------------------------------------------------------------------

    /// Pulls and merges document diagnostics across all matching servers for `uri`
    /// (falling back to cached push diagnostics per server when pull is unsupported).
    pub async fn pull_document_diagnostics(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<LspPullDiagnosticsResult> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut merged_diags = Vec::new();
        let mut any_pull = false;
        let mut all_unchanged = !clients.is_empty();
        let mut last_result_id = None;

        for client in clients {
            if let Ok(report) = client.request_document_diagnostics(uri).await {
                any_pull |= report.used_pull_protocol;
                all_unchanged &= report.unchanged;
                if report.result_id.is_some() {
                    last_result_id = report.result_id;
                }
                merged_diags.extend(report.diagnostics);
            }
        }

        Ok(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id: last_result_id,
            unchanged: all_unchanged && any_pull,
            used_pull_protocol: any_pull,
            diagnostics: deduplicate_diagnostics(merged_diags),
        })
    }

    /// Pulls and merges workspace diagnostics across all running language servers.
    pub async fn pull_workspace_diagnostics(&self) -> DcResult<LspWorkspaceDiagnosticsResult> {
        let clients = self.all_clients();
        let mut merged_items = Vec::new();
        let mut merged_diags = Vec::new();
        let mut any_pull = false;

        for client in clients {
            if let Ok(res) = client.request_workspace_diagnostics().await {
                any_pull |= res.used_pull_protocol;
                merged_items.extend(res.documents);
                merged_diags.extend(res.diagnostics);
            }
        }

        Ok(LspWorkspaceDiagnosticsResult {
            used_pull_protocol: any_pull,
            documents: merged_items,
            diagnostics: deduplicate_diagnostics(merged_diags),
        })
    }

    /// Queries all matching servers for `uri` and merges completions with server source attribution.
    pub async fn merged_completion(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
        context: Option<LspCompletionContext>,
    ) -> DcResult<LspCompletionList> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        if clients.is_empty() {
            return Ok(LspCompletionList::default());
        }

        let mut is_incomplete = false;
        let mut merged: Vec<(usize, LspCompletionItem)> = Vec::new();
        let mut seen: HashSet<(String, Option<LspServerKind>)> = HashSet::new();

        for (priority_idx, client) in clients.into_iter().enumerate() {
            if let Ok(list) = client
                .request_completion_with_context(uri, position, context.clone())
                .await
            {
                is_incomplete |= list.is_incomplete;
                for item in list.items {
                    let key = (item.label.clone(), item.server_kind);
                    if seen.insert(key) {
                        merged.push((priority_idx, item));
                    }
                }
            }
        }

        merged.sort_by(|(p_a, a), (p_b, b)| {
            b.preselect
                .cmp(&a.preselect)
                .then_with(|| p_a.cmp(p_b))
                .then_with(|| {
                    a.sort_text
                        .as_deref()
                        .unwrap_or(&a.label)
                        .cmp(b.sort_text.as_deref().unwrap_or(&b.label))
                })
        });

        Ok(LspCompletionList {
            is_incomplete,
            items: merged.into_iter().map(|(_, it)| it).collect(),
        })
    }

    /// Resolves a completion item against the originating server (`item.server_kind`), falling back
    /// to the primary matching server.
    pub async fn resolve_completion_item(
        &self,
        uri: &str,
        language_id: Option<&str>,
        item: &LspCompletionItem,
    ) -> DcResult<LspCompletionItem> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let target = item
            .server_kind
            .and_then(|k| clients.iter().find(|c| c.kind() == k).cloned())
            .or_else(|| clients.into_iter().next());
        let Some(client) = target else {
            return Ok(item.clone());
        };
        client.resolve_completion_item_for_uri(uri, item).await
    }

    /// Queries all matching servers for hover at `position` and merges non-empty documentation blocks.
    pub async fn merged_hover(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspHover>> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut blocks = Vec::new();
        let mut range = None;
        for client in clients {
            if let Ok(Some(hover)) = client.request_hover(uri, position).await {
                if range.is_none() {
                    range = hover.range;
                }
                if !hover.contents.trim().is_empty() {
                    blocks.push(hover.contents);
                }
            }
        }
        if blocks.is_empty() {
            Ok(None)
        } else {
            Ok(Some(LspHover {
                contents: blocks.join("\n\n---\n\n"),
                range,
            }))
        }
    }

    /// Queries all matching servers for `textDocument/codeAction` (routing diagnostics by `server_kind`)
    /// and merges preferred/quickfix actions.
    pub async fn merged_code_actions(
        &self,
        uri: &str,
        language_id: Option<&str>,
        range: LspRange,
        diagnostics: &[LspDiagnostic],
    ) -> DcResult<Vec<LspCodeAction>> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut actions = Vec::new();
        for client in clients {
            let matching_diags: Vec<LspDiagnostic> = diagnostics
                .iter()
                .filter(|d| d.server_kind.is_none() || d.server_kind == Some(client.kind()))
                .cloned()
                .collect();
            if let Ok(items) = client
                .request_code_actions(uri, range, &matching_diags)
                .await
            {
                actions.extend(items);
            }
        }
        actions.sort_by_key(|a| std::cmp::Reverse(a.is_preferred));
        Ok(actions)
    }

    /// Requests document formatting honoring configured per-language server priority
    /// (`set_formatting_priority`), falling back to document server plan order.
    pub async fn formatted_edits(
        &self,
        uri: &str,
        language_id: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> DcResult<Vec<LspTextEdit>> {
        self.ensure_document_synced(uri, Some(language_id));
        let mut clients = self.clients_for_uri(uri, Some(language_id));
        if clients.is_empty() {
            return Ok(Vec::new());
        }

        let priority = self.formatting_priority_for(language_id);
        if !priority.is_empty() {
            clients.sort_by_key(|c| {
                priority
                    .iter()
                    .position(|&k| k == c.kind())
                    .unwrap_or(usize::MAX)
            });
        }

        for client in clients {
            if !client.capabilities_summary().supports_formatting {
                continue;
            }
            if let Ok(edits) = client
                .request_formatting(uri, tab_size, insert_spaces)
                .await
            {
                return Ok(edits);
            }
        }
        Ok(Vec::new())
    }

    /// Merges navigation locations across matching servers (`definition`, `declaration`,
    /// `typeDefinition`, `implementation`, `references`).
    pub async fn merged_locations(
        &self,
        uri: &str,
        language_id: Option<&str>,
        query: LocationQueryKind,
        position: LspPosition,
    ) -> DcResult<Vec<LspLocation>> {
        self.ensure_document_synced(uri, language_id);
        let clients = self.clients_for_uri(uri, language_id);
        let mut out = Vec::new();
        for client in clients {
            let res = match query {
                LocationQueryKind::Definition => client.request_definition(uri, position).await,
                LocationQueryKind::Declaration => client.request_declaration(uri, position).await,
                LocationQueryKind::TypeDefinition => {
                    client.request_type_definition(uri, position).await
                }
                LocationQueryKind::Implementation => {
                    client.request_implementation(uri, position).await
                }
                LocationQueryKind::References {
                    include_declaration,
                } => {
                    client
                        .request_references(uri, position, include_declaration)
                        .await
                }
            };
            if let Ok(locs) = res {
                for loc in locs {
                    if !out.contains(&loc) {
                        out.push(loc);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Refreshes and decodes semantic tokens (in 0-based Unicode scalar coordinates) from the
    /// highest-priority matching server supporting semantic tokens.
    pub async fn refresh_semantic_tokens(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspDecodedSemanticToken>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if client.semantic_token_legend().is_some()
                && let Ok(tokens) = client.request_semantic_tokens_decoded(uri).await
                && !tokens.is_empty()
            {
                return Ok(tokens);
            }
        }
        Ok(Vec::new())
    }

    /// Queries all active servers for `workspace/symbol` and merges results.
    pub async fn merged_workspace_symbols(
        &self,
        query: &str,
    ) -> DcResult<Vec<LspSymbolInformation>> {
        let mut symbols = Vec::new();
        for client in self.all_clients() {
            if let Ok(items) = client.request_workspace_symbol(query).await {
                symbols.extend(items);
            }
        }
        Ok(symbols)
    }

    /// Queries matching servers for `textDocument/documentSymbol`, returning the first non-empty hierarchy.
    pub async fn document_symbols(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspDocumentSymbol>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(syms) = client.request_document_symbol(uri).await
                && !syms.is_empty()
            {
                return Ok(syms);
            }
        }
        Ok(Vec::new())
    }

    /// Queries matching servers for `textDocument/signatureHelp`.
    pub async fn signature_help(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspSignatureHelp>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(help)) = client.request_signature_help(uri, position).await {
                return Ok(Some(help));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/prepareRename`.
    pub async fn prepare_rename(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspPrepareRenameResult>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(prep)) = client.request_prepare_rename(uri, position).await {
                return Ok(Some(prep));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/rename`.
    pub async fn rename(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
        new_name: &str,
    ) -> DcResult<Option<LspWorkspaceEdit>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(edit)) = client.request_rename(uri, position, new_name).await {
                return Ok(Some(edit));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/inlayHint` and merges hints.
    pub async fn merged_inlay_hints(
        &self,
        uri: &str,
        language_id: Option<&str>,
        range: LspRange,
    ) -> DcResult<Vec<LspInlayHint>> {
        self.ensure_document_synced(uri, language_id);
        let mut hints = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_inlay_hints(uri, range).await {
                hints.extend(items);
            }
        }
        Ok(hints)
    }

    /// Queries matching servers for `textDocument/codeLens` and merges lenses.
    pub async fn merged_code_lenses(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspCodeLens>> {
        self.ensure_document_synced(uri, language_id);
        let mut lenses = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_code_lens(uri).await {
                lenses.extend(items);
            }
        }
        Ok(lenses)
    }

    /// Queries matching servers for `textDocument/callHierarchy`.
    pub async fn call_hierarchy(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<LspCallHierarchyResult> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(res) = client.request_call_hierarchy(uri, position).await
                && res.root.is_some()
            {
                return Ok(res);
            }
        }
        Ok(LspCallHierarchyResult::default())
    }

    /// Queries matching servers for `textDocument/typeHierarchy`.
    pub async fn type_hierarchy(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<LspTypeHierarchyResult> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(res) = client.request_type_hierarchy(uri, position).await
                && res.root.is_some()
            {
                return Ok(res);
            }
        }
        Ok(LspTypeHierarchyResult::default())
    }

    /// Queries matching servers for `textDocument/linkedEditingRange`.
    pub async fn linked_editing_range(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Option<LspLinkedEditingRanges>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(Some(res)) = client.request_linked_editing_range(uri, position).await {
                return Ok(Some(res));
            }
        }
        Ok(None)
    }

    /// Queries matching servers for `textDocument/documentHighlight` and merges occurrences.
    pub async fn merged_document_highlights(
        &self,
        uri: &str,
        language_id: Option<&str>,
        position: LspPosition,
    ) -> DcResult<Vec<LspDocumentHighlight>> {
        self.ensure_document_synced(uri, language_id);
        let mut out = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_document_highlight(uri, position).await {
                for item in items {
                    if !out.contains(&item) {
                        out.push(item);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Queries matching servers for `textDocument/foldingRange` and merges unique fold ranges.
    pub async fn merged_folding_ranges(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspFoldingRange>> {
        self.ensure_document_synced(uri, language_id);
        let mut out = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_folding_ranges(uri).await {
                for item in items {
                    if !out.iter().any(|e: &LspFoldingRange| {
                        e.start_line == item.start_line && e.end_line == item.end_line
                    }) {
                        out.push(item);
                    }
                }
            }
        }
        out.sort_by_key(|r| (r.start_line, r.end_line));
        Ok(out)
    }

    /// Queries matching servers for `textDocument/selectionRange`.
    pub async fn selection_ranges(
        &self,
        uri: &str,
        language_id: Option<&str>,
        positions: &[LspPosition],
    ) -> DcResult<Vec<LspSelectionRange>> {
        self.ensure_document_synced(uri, language_id);
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(ranges) = client.request_selection_ranges(uri, positions).await
                && !ranges.is_empty()
            {
                return Ok(ranges);
            }
        }
        Ok(Vec::new())
    }

    /// Queries matching servers for `textDocument/documentLink` and merges unique links.
    pub async fn merged_document_links(
        &self,
        uri: &str,
        language_id: Option<&str>,
    ) -> DcResult<Vec<LspDocumentLink>> {
        self.ensure_document_synced(uri, language_id);
        let mut out = Vec::new();
        for client in self.clients_for_uri(uri, language_id) {
            if let Ok(items) = client.request_document_links(uri).await {
                for item in items {
                    if !out.contains(&item) {
                        out.push(item);
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Selector for location-based LSP queries handled by [`LspOrchestrator::merged_locations`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocationQueryKind {
    Definition,
    Declaration,
    TypeDefinition,
    Implementation,
    References { include_declaration: bool },
}

fn select_best_client_for_kind(
    clients: &BTreeMap<LspServerInstanceKey, Arc<LspClient>>,
    kind: LspServerKind,
    file_path: Option<&Path>,
    workspace_folders: &[PathBuf],
) -> Option<Arc<LspClient>> {
    let candidates: Vec<(&LspServerInstanceKey, &Arc<LspClient>)> =
        clients.iter().filter(|(k, _)| k.kind == kind).collect();
    if candidates.is_empty() {
        return None;
    }
    if candidates.len() == 1 {
        return Some(Arc::clone(candidates[0].1));
    }

    if let Some(path) = file_path {
        let expected_root =
            normalize_root_key(&detect_project_root_for_file(path, kind, workspace_folders));
        if let Some((_, exact)) = candidates.iter().find(|(k, _)| k.root == expected_root) {
            return Some(Arc::clone(exact));
        }
        let path_norm = normalize_root_key(path);
        if let Some((_, best_prefix)) = candidates
            .iter()
            .filter(|(k, _)| {
                !k.root.is_empty()
                    && (path_norm == k.root
                        || path_norm
                            .strip_prefix(&k.root)
                            .is_some_and(|rest| rest.starts_with('/')))
            })
            .max_by_key(|(k, _)| k.root.len())
        {
            return Some(Arc::clone(best_prefix));
        }
    }

    Some(Arc::clone(candidates[0].1))
}

/// Deduplicates merged multi-server diagnostics by `(uri, range, severity, code, message)` while
/// preserving insertion order.
fn deduplicate_diagnostics(items: Vec<LspDiagnostic>) -> Vec<LspDiagnostic> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for diag in items {
        let key = (
            normalize_uri_key(&diag.uri),
            diag.range.start.line,
            diag.range.start.column,
            diag.range.end.line,
            diag.range.end.column,
            diag.severity,
            diag.code.clone(),
            diag.message.clone(),
        );
        if seen.insert(key) {
            out.push(diag);
        }
    }
    out
}
