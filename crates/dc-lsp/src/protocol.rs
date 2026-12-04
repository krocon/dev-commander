//! JSON-RPC 2.0 `Content-Length` stdio framing codec and typed LSP models.

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::BufRead;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

/// Upper bound on a single framed JSON-RPC 2.0 payload (64 MiB).
pub const MAX_RPC_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

/// Encodes a pre-serialized JSON body with the LSP `Content-Length` framing header.
pub fn encode_rpc_bytes(body: &[u8]) -> Vec<u8> {
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut framed = Vec::with_capacity(header.len() + body.len());
    framed.extend_from_slice(header.as_bytes());
    framed.extend_from_slice(body);
    framed
}

/// Serializes a JSON-RPC 2.0 payload and wraps it with `Content-Length` framing headers.
pub fn encode_rpc_message(payload: &Value) -> DcResult<Vec<u8>> {
    let body = serde_json::to_vec(payload).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to serialize JSON-RPC message: {err}"),
        )
    })?;
    Ok(encode_rpc_bytes(&body))
}

fn parse_content_length_header(line: &str) -> DcResult<Option<usize>> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some((name, value)) = trimmed.split_once(':') else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("malformed LSP header line: {trimmed}"),
        ));
    };
    if name.trim().eq_ignore_ascii_case("content-length") {
        let len = value.trim().parse::<usize>().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid Content-Length value '{}': {err}", value.trim()),
            )
        })?;
        if len > MAX_RPC_MESSAGE_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("LSP frame size {len} exceeds limit of {MAX_RPC_MESSAGE_BYTES} bytes"),
            ));
        }
        return Ok(Some(len));
    }
    Ok(None)
}

/// Reads a single `Content-Length` framed JSON-RPC 2.0 message asynchronously.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub async fn read_rpc_message<R: AsyncBufRead + Unpin>(reader: &mut R) -> DcResult<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed reading LSP header: {err}"),
            )
        })?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading LSP headers",
            ));
        }

        if line == "\r\n" || line == "\n" {
            break;
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(&line)? {
            content_length = Some(len);
        }
    }

    let length = content_length.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "missing Content-Length header in LSP message",
        )
    })?;

    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP payload ({length} bytes): {err}"),
        )
    })?;

    let value: Value = serde_json::from_slice(&body).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid JSON in LSP payload: {err}"),
        )
    })?;
    Ok(Some(value))
}

/// Reads a single `Content-Length` framed JSON-RPC 2.0 message synchronously from a `BufRead`.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub fn read_rpc_message_sync<R: BufRead>(reader: &mut R) -> DcResult<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed reading LSP header: {err}"),
            )
        })?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading LSP headers",
            ));
        }

        if line == "\r\n" || line == "\n" {
            break;
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(&line)? {
            content_length = Some(len);
        }
    }

    let length = content_length.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "missing Content-Length header in LSP message",
        )
    })?;

    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP payload ({length} bytes): {err}"),
        )
    })?;

    let value: Value = serde_json::from_slice(&body).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid JSON in LSP payload: {err}"),
        )
    })?;
    Ok(Some(value))
}

/// Zero-based line and UTF-16 character offset in an LSP document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspPosition {
    pub line: u32,
    pub character: u32,
}

impl LspPosition {
    pub const fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

/// Half-open `[start, end)` range in an LSP document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspRange {
    pub start: LspPosition,
    pub end: LspPosition,
}

impl LspRange {
    pub const fn new(start: LspPosition, end: LspPosition) -> Self {
        Self { start, end }
    }
}

/// A document URI paired with a range inside that document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspLocation {
    pub uri: String,
    pub range: LspRange,
}

/// Diagnostic severity aligned with LSP 3.17 (1=Error, 2=Warning, 3=Information, 4=Hint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Information,
    Hint,
}

impl DiagnosticSeverity {
    pub const fn from_lsp_code(code: u64) -> Self {
        match code {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Information,
            _ => Self::Hint,
        }
    }

    pub const fn to_lsp_code(self) -> u64 {
        match self {
            Self::Error => 1,
            Self::Warning => 2,
            Self::Information => 3,
            Self::Hint => 4,
        }
    }
}

/// A single diagnostic emitted by a language server for a document URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspDiagnostic {
    pub uri: String,
    pub range: LspRange,
    pub severity: DiagnosticSeverity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub message: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Completion item kind aligned with LSP 3.17 specification codes 1..=25.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompletionItemKind {
    Text,
    Method,
    Function,
    Constructor,
    Field,
    Variable,
    Class,
    Interface,
    Module,
    Property,
    Unit,
    Value,
    Enum,
    Keyword,
    Snippet,
    Color,
    File,
    Reference,
    Folder,
    EnumMember,
    Constant,
    Struct,
    Event,
    Operator,
    TypeParameter,
}

impl CompletionItemKind {
    pub const fn from_lsp_code(code: u64) -> Self {
        match code {
            1 => Self::Text,
            2 => Self::Method,
            3 => Self::Function,
            4 => Self::Constructor,
            5 => Self::Field,
            6 => Self::Variable,
            7 => Self::Class,
            8 => Self::Interface,
            9 => Self::Module,
            10 => Self::Property,
            11 => Self::Unit,
            12 => Self::Value,
            13 => Self::Enum,
            14 => Self::Keyword,
            15 => Self::Snippet,
            16 => Self::Color,
            17 => Self::File,
            18 => Self::Reference,
            19 => Self::Folder,
            20 => Self::EnumMember,
            21 => Self::Constant,
            22 => Self::Struct,
            23 => Self::Event,
            24 => Self::Operator,
            25 => Self::TypeParameter,
            _ => Self::Text,
        }
    }

    pub const fn to_lsp_code(self) -> u64 {
        match self {
            Self::Text => 1,
            Self::Method => 2,
            Self::Function => 3,
            Self::Constructor => 4,
            Self::Field => 5,
            Self::Variable => 6,
            Self::Class => 7,
            Self::Interface => 8,
            Self::Module => 9,
            Self::Property => 10,
            Self::Unit => 11,
            Self::Value => 12,
            Self::Enum => 13,
            Self::Keyword => 14,
            Self::Snippet => 15,
            Self::Color => 16,
            Self::File => 17,
            Self::Reference => 18,
            Self::Folder => 19,
            Self::EnumMember => 20,
            Self::Constant => 21,
            Self::Struct => 22,
            Self::Event => 23,
            Self::Operator => 24,
            Self::TypeParameter => 25,
        }
    }
}

/// A single text replacement edit in a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspTextEdit {
    pub range: LspRange,
    pub new_text: String,
}

/// A workspace-wide set of edits grouped by document URI.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspWorkspaceEdit {
    pub changes: BTreeMap<String, Vec<LspTextEdit>>,
}

/// A code completion item returned by `textDocument/completion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspCompletionItem {
    pub label: String,
    pub kind: CompletionItemKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_text_format: Option<u32>,
    #[serde(default)]
    pub additional_text_edits: Vec<LspTextEdit>,
}

/// Hover documentation returned by `textDocument/hover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspHover {
    pub contents: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<LspRange>,
}

/// A code action or quick fix returned by `textDocument/codeAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspCodeAction {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub is_preferred: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<LspWorkspaceEdit>,
}

/// Type or parameter inlay hint returned by `textDocument/inlayHint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspInlayHint {
    pub position: LspPosition,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub padding_left: bool,
    #[serde(default)]
    pub padding_right: bool,
}

/// Server indexing / work-done progress status reported via `$/progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspProgressStatus {
    pub token: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percentage: Option<u32>,
    pub done: bool,
}

/// Stage-1 language servers managed by `dc-lsp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LspServerKind {
    TypeScript,
    Angular,
    Vue,
    RustAnalyzer,
}

impl LspServerKind {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::TypeScript => "TypeScript / JS (vtsls)",
            Self::Angular => "Angular Language Server",
            Self::Vue => "Vue Language Server (Volar)",
            Self::RustAnalyzer => "rust-analyzer",
        }
    }
}

/// Runtime lifecycle state of an LSP server process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LspServerState {
    Stopped,
    Starting,
    Indexing,
    Ready,
    Error,
}

/// Current status snapshot for a language server exposed to the IDE status bar and Problems panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspServerStatus {
    pub kind: LspServerKind,
    pub name: String,
    pub state: LspServerState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<LspProgressStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub restart_count: u32,
}

/// Incremental or full-document change event for `textDocument/didChange`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextDocumentContentChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<LspRange>,
    pub text: String,
}

impl TextDocumentContentChange {
    /// Creates a full-document synchronization change.
    pub fn full(text: impl Into<String>) -> Self {
        Self {
            range: None,
            text: text.into(),
        }
    }

    /// Creates an incremental range replacement change.
    pub fn incremental(range: LspRange, text: impl Into<String>) -> Self {
        Self {
            range: Some(range),
            text: text.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Raw LSP JSON-RPC Wire Parsers & Converters
// ---------------------------------------------------------------------------

pub(crate) fn parse_position(value: &Value) -> Option<LspPosition> {
    let line = u32::try_from(value.get("line")?.as_u64()?).ok()?;
    let character = u32::try_from(value.get("character")?.as_u64()?).ok()?;
    Some(LspPosition { line, character })
}

pub(crate) fn parse_range(value: &Value) -> Option<LspRange> {
    let start = parse_position(value.get("start")?)?;
    let end = parse_position(value.get("end")?)?;
    Some(LspRange { start, end })
}

fn parse_text_edit(value: &Value) -> Option<LspTextEdit> {
    let range = parse_range(value.get("range")?)?;
    let new_text = value.get("newText")?.as_str()?.to_owned();
    Some(LspTextEdit { range, new_text })
}

fn parse_documentation(value: Option<&Value>) -> Option<String> {
    let doc = value?;
    if let Some(s) = doc.as_str() {
        return Some(s.to_owned());
    }
    doc.get("value")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn parse_diagnostic_code(value: Option<&Value>) -> Option<String> {
    let code = value?;
    if let Some(s) = code.as_str() {
        return Some(s.to_owned());
    }
    if let Some(n) = code.as_i64() {
        return Some(n.to_string());
    }
    code.as_u64().map(|n| n.to_string())
}

fn parse_diagnostic_tags(value: Option<&Value>) -> Vec<String> {
    let Some(arr) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|tag| match tag.as_u64() {
            Some(1) => Some("unnecessary".to_owned()),
            Some(2) => Some("deprecated".to_owned()),
            _ => tag.as_str().map(ToOwned::to_owned),
        })
        .collect()
}

/// Parses a `textDocument/publishDiagnostics` notification payload into `(uri, diagnostics)`.
pub fn parse_publish_diagnostics(params: &Value) -> Option<(String, Vec<LspDiagnostic>)> {
    let uri = params.get("uri")?.as_str()?.to_owned();
    let raw_items = params.get("diagnostics")?.as_array()?;
    let mut diagnostics = Vec::with_capacity(raw_items.len());

    for item in raw_items {
        let Some(range) = item.get("range").and_then(parse_range) else {
            continue;
        };
        let Some(message) = item.get("message").and_then(Value::as_str) else {
            continue;
        };
        let severity = item
            .get("severity")
            .and_then(Value::as_u64)
            .map(DiagnosticSeverity::from_lsp_code)
            .unwrap_or(DiagnosticSeverity::Error);
        let code = parse_diagnostic_code(item.get("code"));
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let tags = parse_diagnostic_tags(item.get("tags"));

        diagnostics.push(LspDiagnostic {
            uri: uri.clone(),
            range,
            severity,
            code,
            source,
            message: message.to_owned(),
            tags,
        });
    }

    Some((uri, diagnostics))
}

/// Converts a typed `LspDiagnostic` back into standard LSP 3.17 wire JSON (e.g. for `codeAction`).
pub fn diagnostic_to_lsp_wire(diag: &LspDiagnostic) -> Value {
    let mut obj = json!({
        "range": diag.range,
        "severity": diag.severity.to_lsp_code(),
        "message": diag.message,
    });
    if let Some(map) = obj.as_object_mut() {
        if let Some(code) = &diag.code {
            map.insert("code".to_owned(), Value::String(code.clone()));
        }
        if let Some(source) = &diag.source {
            map.insert("source".to_owned(), Value::String(source.clone()));
        }
    }
    obj
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`).
pub fn parse_completion_response(result: &Value) -> Vec<LspCompletionItem> {
    let items = if let Some(arr) = result.as_array() {
        arr
    } else if let Some(arr) = result.get("items").and_then(Value::as_array) {
        arr
    } else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| {
            let label = item.get("label")?.as_str()?.to_owned();
            let kind = item
                .get("kind")
                .and_then(Value::as_u64)
                .map(CompletionItemKind::from_lsp_code)
                .unwrap_or(CompletionItemKind::Text);
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let documentation = parse_documentation(item.get("documentation"));
            let insert_text = item
                .get("insertText")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let insert_text_format = item
                .get("insertTextFormat")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let additional_text_edits = item
                .get("additionalTextEdits")
                .and_then(Value::as_array)
                .map(|edits| edits.iter().filter_map(parse_text_edit).collect())
                .unwrap_or_default();

            Some(LspCompletionItem {
                label,
                kind,
                detail,
                documentation,
                insert_text,
                insert_text_format,
                additional_text_edits,
            })
        })
        .collect()
}

fn extract_hover_contents(contents: &Value) -> String {
    if let Some(s) = contents.as_str() {
        return s.to_owned();
    }
    if let Some(obj) = contents.as_object()
        && let Some(val) = obj.get("value").and_then(Value::as_str)
    {
        return val.to_owned();
    }
    if let Some(arr) = contents.as_array() {
        let parts: Vec<String> = arr
            .iter()
            .map(extract_hover_contents)
            .filter(|s| !s.is_empty())
            .collect();
        return parts.join("\n\n");
    }
    String::new()
}

/// Parses a `textDocument/hover` response (`Hover | null`).
pub fn parse_hover_response(result: &Value) -> Option<LspHover> {
    if result.is_null() {
        return None;
    }
    let contents = extract_hover_contents(result.get("contents")?);
    if contents.is_empty() {
        return None;
    }
    let range = result.get("range").and_then(parse_range);
    Some(LspHover { contents, range })
}

fn parse_single_location(item: &Value) -> Option<LspLocation> {
    if let (Some(uri), Some(range)) = (
        item.get("uri").and_then(Value::as_str),
        item.get("range").and_then(parse_range),
    ) {
        return Some(LspLocation {
            uri: uri.to_owned(),
            range,
        });
    }
    // LSP LocationLink fallback
    let target_uri = item.get("targetUri")?.as_str()?;
    let target_range = item
        .get("targetSelectionRange")
        .or_else(|| item.get("targetRange"))
        .and_then(parse_range)?;
    Some(LspLocation {
        uri: target_uri.to_owned(),
        range: target_range,
    })
}

/// Parses `textDocument/definition` or `textDocument/references` responses.
pub fn parse_location_response(result: &Value) -> Vec<LspLocation> {
    if result.is_null() {
        return Vec::new();
    }
    if let Some(arr) = result.as_array() {
        return arr.iter().filter_map(parse_single_location).collect();
    }
    parse_single_location(result).into_iter().collect()
}

/// Parses a `WorkspaceEdit` supporting both `changes` and `documentChanges`.
pub fn parse_workspace_edit(result: &Value) -> Option<LspWorkspaceEdit> {
    if result.is_null() {
        return None;
    }
    let mut changes: BTreeMap<String, Vec<LspTextEdit>> = BTreeMap::new();

    if let Some(map) = result.get("changes").and_then(Value::as_object) {
        for (uri, raw_edits) in map {
            if let Some(arr) = raw_edits.as_array() {
                let edits: Vec<LspTextEdit> = arr.iter().filter_map(parse_text_edit).collect();
                if !edits.is_empty() {
                    changes.entry(uri.clone()).or_default().extend(edits);
                }
            }
        }
    }

    if let Some(doc_changes) = result.get("documentChanges").and_then(Value::as_array) {
        for entry in doc_changes {
            let Some(uri) = entry
                .get("textDocument")
                .and_then(|td| td.get("uri"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let Some(arr) = entry.get("edits").and_then(Value::as_array) else {
                continue;
            };
            let edits: Vec<LspTextEdit> = arr.iter().filter_map(parse_text_edit).collect();
            if !edits.is_empty() {
                changes.entry(uri.to_owned()).or_default().extend(edits);
            }
        }
    }

    if changes.is_empty() {
        None
    } else {
        Some(LspWorkspaceEdit { changes })
    }
}

/// Parses a `textDocument/codeAction` response.
pub fn parse_code_actions(result: &Value) -> Vec<LspCodeAction> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let title = item.get("title")?.as_str()?.to_owned();
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let is_preferred = item
                .get("isPreferred")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let edit = item.get("edit").and_then(parse_workspace_edit);
            Some(LspCodeAction {
                title,
                kind,
                is_preferred,
                edit,
            })
        })
        .collect()
}

/// Parses a `textDocument/inlayHint` response.
pub fn parse_inlay_hints(result: &Value) -> Vec<LspInlayHint> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let position = parse_position(item.get("position")?)?;
            let label = match item.get("label")? {
                Value::String(s) => s.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|p| p.get("value").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(""),
                _ => return None,
            };
            let kind = item.get("kind").and_then(Value::as_u64).map(|k| match k {
                1 => "type".to_owned(),
                2 => "parameter".to_owned(),
                _ => "other".to_owned(),
            });
            let padding_left = item
                .get("paddingLeft")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let padding_right = item
                .get("paddingRight")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspInlayHint {
                position,
                label,
                kind,
                padding_left,
                padding_right,
            })
        })
        .collect()
}

/// Parses a `textDocument/formatting` response (`TextEdit[] | null`).
pub fn parse_text_edits(result: &Value) -> Vec<LspTextEdit> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter().filter_map(parse_text_edit).collect()
}

/// Parses a `$/progress` notification payload into `LspProgressStatus`.
pub fn parse_progress_params(params: &Value) -> Option<LspProgressStatus> {
    let token = match params.get("token")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let val = params.get("value")?;
    let kind = val.get("kind")?.as_str()?;
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Indexing")
        .to_owned();
    let message = val
        .get("message")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let percentage = val
        .get("percentage")
        .and_then(Value::as_u64)
        .and_then(|p| u32::try_from(p).ok());
    let done = kind == "end";

    Some(LspProgressStatus {
        token,
        title,
        message,
        percentage,
        done,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrips_utf8_framed_messages_sync() {
        let msg1 = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "note": "Gruezi Welt" } });
        let msg2 = json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} });

        let mut stream = encode_rpc_message(&msg1).expect("encode msg1");
        stream.extend_from_slice(&encode_rpc_message(&msg2).expect("encode msg2"));

        let mut cursor = Cursor::new(stream);
        let decoded1 = read_rpc_message_sync(&mut cursor)
            .expect("read msg1")
            .expect("msg1 present");
        let decoded2 = read_rpc_message_sync(&mut cursor)
            .expect("read msg2")
            .expect("msg2 present");
        let eof = read_rpc_message_sync(&mut cursor).expect("clean eof");

        assert_eq!(decoded1, msg1);
        assert_eq!(decoded2, msg2);
        assert!(eof.is_none());
    }

    #[tokio::test]
    async fn roundtrips_framed_message_async_with_content_type() {
        let payload = json!({ "jsonrpc": "2.0", "id": 7, "result": { "ok": true } });
        let body = serde_json::to_vec(&payload).expect("serialize");
        let raw = format!(
            "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            String::from_utf8(body).expect("utf8")
        );

        let mut reader = tokio::io::BufReader::new(raw.as_bytes());
        let decoded = read_rpc_message(&mut reader)
            .await
            .expect("async read")
            .expect("message present");
        assert_eq!(decoded, payload);
    }

    #[test]
    fn rejects_missing_content_length() {
        let raw = b"Content-Type: application/json\r\n\r\n{}";
        let mut cursor = Cursor::new(&raw[..]);
        let err = read_rpc_message_sync(&mut cursor).expect_err("should fail without length");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
    }

    #[test]
    fn parses_lsp_wire_responses_cleanly() {
        let diag_params = json!({
            "uri": "file:///workspace/src/main.rs",
            "diagnostics": [
                {
                    "range": { "start": { "line": 3, "character": 4 }, "end": { "line": 3, "character": 10 } },
                    "severity": 1,
                    "code": "E0425",
                    "source": "rustc",
                    "message": "cannot find value `foo` in this scope",
                    "tags": [1]
                }
            ]
        });
        let (uri, diags) = parse_publish_diagnostics(&diag_params).expect("parse diagnostics");
        assert_eq!(uri, "file:///workspace/src/main.rs");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
        assert_eq!(diags[0].code.as_deref(), Some("E0425"));
        assert_eq!(diags[0].tags, vec!["unnecessary".to_owned()]);

        let hover = parse_hover_response(&json!({
            "contents": { "kind": "markdown", "value": "```rust\nfn main()\n```" },
            "range": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 7 } }
        }))
        .expect("parse hover");
        assert!(hover.contents.contains("fn main()"));
    }
}
