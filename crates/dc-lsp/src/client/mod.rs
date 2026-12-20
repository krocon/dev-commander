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

mod config_dispatch;
mod orchestrator_lifecycle;
mod orchestrator_queries;
mod orchestrator_servers;
mod requests_advanced;
mod requests_core;
mod sync;
mod transport;

pub use config_dispatch::{
    build_workspace_configuration_response, build_workspace_configuration_response_full,
    build_workspace_configuration_response_with_python,
    build_workspace_configuration_response_with_trust,
};

use config_dispatch::*;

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

#[derive(Debug, Clone)]
struct TrackedDocumentState {
    uri: String,
    language_id: String,
    version: i32,
}

fn normalize_root_key(path: &Path) -> String {
    let canonical = dc_core::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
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
