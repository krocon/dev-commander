//! JSON-RPC 2.0 `Content-Length` stdio framing codec and typed LSP models.

use crate::position::{
    DocumentRopeStore, PositionEncoding, WirePosition, WireRange, normalize_uri_key,
};
use crate::workspace_edit::{LspDocumentChangeStep, LspResourceOperation};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

/// Upper bound on a single framed JSON-RPC 2.0 payload (64 MiB).
pub const MAX_RPC_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
/// Upper bound on any single LSP header line (16 KiB) to prevent unbounded memory allocation.
pub const MAX_HEADER_LINE_BYTES: usize = 16 * 1024;
/// Upper bound on total header lines per JSON-RPC frame.
pub const MAX_HEADERS_PER_MESSAGE: usize = 64;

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

async fn read_header_line_bounded_async<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> DcResult<usize> {
    buf.clear();
    let mut limited = reader.take((MAX_HEADER_LINE_BYTES + 1) as u64);
    let bytes_read = limited.read_until(b'\n', buf).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP header: {err}"),
        )
    })?;
    if buf.len() > MAX_HEADER_LINE_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("LSP header line exceeds limit of {MAX_HEADER_LINE_BYTES} bytes"),
        ));
    }
    Ok(bytes_read)
}

fn read_header_line_bounded_sync<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> DcResult<usize> {
    use std::io::Read;

    buf.clear();
    let mut limited = reader.take((MAX_HEADER_LINE_BYTES + 1) as u64);
    let bytes_read = limited.read_until(b'\n', buf).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP header: {err}"),
        )
    })?;
    if buf.len() > MAX_HEADER_LINE_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("LSP header line exceeds limit of {MAX_HEADER_LINE_BYTES} bytes"),
        ));
    }
    Ok(bytes_read)
}

/// Reads a single `Content-Length` framed JSON-RPC 2.0 message asynchronously.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub async fn read_rpc_message<R: AsyncBufRead + Unpin>(reader: &mut R) -> DcResult<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut header_count = 0_usize;
    let mut raw_line = Vec::with_capacity(128);

    loop {
        let bytes_read = read_header_line_bounded_async(reader, &mut raw_line).await?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading LSP headers",
            ));
        }

        let line = std::str::from_utf8(&raw_line).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("non-UTF-8 LSP header line: {err}"),
            )
        })?;

        if line == "\r\n" || line == "\n" {
            break;
        }

        header_count += 1;
        if header_count > MAX_HEADERS_PER_MESSAGE {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("too many LSP headers (>{MAX_HEADERS_PER_MESSAGE})"),
            ));
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(line)? {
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
    let mut header_count = 0_usize;
    let mut raw_line = Vec::with_capacity(128);

    loop {
        let bytes_read = read_header_line_bounded_sync(reader, &mut raw_line)?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading LSP headers",
            ));
        }

        let line = std::str::from_utf8(&raw_line).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("non-UTF-8 LSP header line: {err}"),
            )
        })?;

        if line == "\r\n" || line == "\n" {
            break;
        }

        header_count += 1;
        if header_count > MAX_HEADERS_PER_MESSAGE {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("too many LSP headers (>{MAX_HEADERS_PER_MESSAGE})"),
            ));
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(line)? {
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

/// 1-based Editor coordinates (1-based line, 1-based Unicode scalar column).
///
/// All LSP wire encoding conversions (`utf-8` bytes / `utf-16` code units <-> Unicode scalars)
/// happen strictly inside `crates/dc-lsp` against the live `ropey::Rope`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspPosition {
    pub line: u32,
    pub column: u32,
}

impl Default for LspPosition {
    fn default() -> Self {
        Self { line: 1, column: 1 }
    }
}

impl LspPosition {
    pub const fn new(line: u32, column: u32) -> Self {
        Self { line, column }
    }
}

/// Half-open `[start, end)` range in an LSP document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspLocation {
    pub uri: String,
    pub range: LspRange,
}

/// Diagnostic severity aligned with LSP 3.17 (1=Error, 2=Warning, 3=Information, 4=Hint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspDiagnostic {
    pub uri: String,
    pub range: LspRange,
    pub severity: DiagnosticSeverity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_kind: Option<LspServerKind>,
    pub message: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Completion item kind aligned with LSP 3.17 specification codes 1..=25.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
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

/// A single text replacement edit in a document (1-based Unicode scalar Editor coordinates).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspTextEdit {
    pub range: LspRange,
    pub new_text: String,
}

/// A workspace-wide set of edits grouped by document URI plus optional file resource operations.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspWorkspaceEdit {
    #[serde(default)]
    pub changes: BTreeMap<String, Vec<LspTextEdit>>,
    #[serde(default)]
    pub resource_operations: Vec<LspResourceOperation>,
    /// Exact ordered execution sequence when parsed from `WorkspaceEdit.documentChanges`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ordered_operations: Vec<LspDocumentChangeStep>,
}

/// Additional label details returned on LSP 3.17 completion items (`CompletionItemLabelDetails`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCompletionLabelDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Primary text edit associated with an LSP 3.17 completion item (`TextEdit | InsertReplaceEdit`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LspCompletionTextEdit {
    #[serde(rename_all = "camelCase")]
    TextEdit { range: LspRange, new_text: String },
    #[serde(rename_all = "camelCase")]
    InsertReplace {
        new_text: String,
        insert: LspRange,
        replace: LspRange,
    },
}

/// Trigger context passed to `textDocument/completion` (`CompletionContext`).
///
/// `trigger_kind`: `1` = Invoked, `2` = TriggerCharacter, `3` = TriggerForIncompleteCompletions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCompletionContext {
    pub trigger_kind: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub trigger_character: Option<String>,
}

/// Completion list response returned by `textDocument/completion` (`CompletionList`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCompletionList {
    #[serde(default)]
    pub is_incomplete: bool,
    #[serde(default)]
    pub items: Vec<LspCompletionItem>,
}

/// Summary of server capabilities advertised during `initialize`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspServerCapabilitiesSummary {
    #[serde(default)]
    pub position_encoding: PositionEncoding,
    #[serde(default)]
    pub completion_trigger_characters: Vec<String>,
    #[serde(default)]
    pub completion_commit_characters: Vec<String>,
    #[serde(default)]
    pub completion_resolve_provider: bool,
    #[serde(default)]
    pub signature_help_trigger_characters: Vec<String>,
    #[serde(default)]
    pub signature_help_retrigger_characters: Vec<String>,
    #[serde(default)]
    pub incremental_sync: bool,
    #[serde(default)]
    pub save_include_text: bool,
    #[serde(default)]
    pub supports_pull_diagnostics: bool,
    #[serde(default)]
    pub supports_workspace_pull_diagnostics: bool,
    #[serde(default)]
    pub supports_formatting: bool,
    #[serde(default)]
    pub supports_semantic_tokens_delta: bool,
    #[serde(default)]
    pub supports_implementation: bool,
    #[serde(default)]
    pub supports_type_definition: bool,
    #[serde(default)]
    pub supports_document_highlight: bool,
    #[serde(default)]
    pub supports_folding_range: bool,
    #[serde(default)]
    pub supports_selection_range: bool,
    #[serde(default)]
    pub supports_document_link: bool,
    #[serde(default)]
    pub supports_linked_editing: bool,
    #[serde(default)]
    pub supports_call_hierarchy: bool,
    #[serde(default)]
    pub supports_type_hierarchy: bool,
    #[serde(default)]
    pub supports_prepare_rename: bool,
    #[serde(default)]
    pub supports_workspace_folders_change: bool,
}

/// A code completion item returned by `textDocument/completion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCompletionItem {
    pub label: String,
    pub kind: CompletionItemKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label_details: Option<LspCompletionLabelDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub documentation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sort_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub filter_text: Option<String>,
    #[serde(default)]
    pub preselect: bool,
    #[serde(default)]
    pub deprecated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub insert_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub insert_text_format: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub text_edit: Option<LspCompletionTextEdit>,
    #[serde(default)]
    pub additional_text_edits: Vec<LspTextEdit>,
    #[serde(default)]
    pub commit_characters: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_kind: Option<LspServerKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub data: Option<Value>,
}

/// Hover documentation returned by `textDocument/hover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspHover {
    pub contents: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub range: Option<LspRange>,
}

/// A code action or quick fix returned by `textDocument/codeAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCodeAction {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kind: Option<String>,
    #[serde(default)]
    pub is_preferred: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub edit: Option<LspWorkspaceEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_kind: Option<LspServerKind>,
}

/// Type or parameter inlay hint returned by `textDocument/inlayHint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspInlayHint {
    pub position: LspPosition,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kind: Option<String>,
    #[serde(default)]
    pub padding_left: bool,
    #[serde(default)]
    pub padding_right: bool,
}

/// Server indexing / work-done progress status reported via `$/progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspProgressStatus {
    pub token: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub percentage: Option<u32>,
    pub done: bool,
}

/// Language servers managed by `dc-lsp` (30+ registry servers + custom user/project servers).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum LspServerKind {
    TypeScript,
    Eslint,
    Angular,
    Vue,
    RustAnalyzer,
    Java,
    Html,
    Css,
    Json,
    Tailwind,
    Svelte,
    Sql,
    Python,
    PythonRuff,
    Go,
    Clangd,
    CSharp,
    Php,
    Ruby,
    Kotlin,
    Swift,
    Bash,
    Yaml,
    Toml,
    Dockerfile,
    Lua,
    Zig,
    Terraform,
    GraphQl,
    Protobuf,
    Custom,
}

impl LspServerKind {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::TypeScript => "TypeScript / JS (vtsls)",
            Self::Eslint => "ESLint Language Server",
            Self::Angular => "Angular Language Server",
            Self::Vue => "Vue Language Server (Volar)",
            Self::RustAnalyzer => "rust-analyzer",
            Self::Java => "Eclipse JDT Language Server (jdtls)",
            Self::Html => "HTML Language Server",
            Self::Css => "CSS Language Server",
            Self::Json => "JSON Language Server",
            Self::Tailwind => "Tailwind CSS Language Server",
            Self::Svelte => "Svelte Language Server",
            Self::Sql => "SQL Language Server",
            Self::Python => "Python (basedpyright / pyright)",
            Self::PythonRuff => "Ruff (Python Linter)",
            Self::Go => "gopls (Go Language Server)",
            Self::Clangd => "clangd (C / C++)",
            Self::CSharp => "csharp-ls (C# / .NET)",
            Self::Php => "Intelephense (PHP)",
            Self::Ruby => "ruby-lsp (Ruby)",
            Self::Kotlin => "kotlin-language-server (Kotlin)",
            Self::Swift => "sourcekit-lsp (Swift)",
            Self::Bash => "bash-language-server (Bash)",
            Self::Yaml => "yaml-language-server (YAML)",
            Self::Toml => "Taplo (TOML)",
            Self::Dockerfile => "dockerfile-language-server",
            Self::Lua => "lua-language-server (Lua)",
            Self::Zig => "zls (Zig Language Server)",
            Self::Terraform => "terraform-ls (Terraform / HCL)",
            Self::GraphQl => "GraphQL Language Server",
            Self::Protobuf => "protols (Protobuf)",
            Self::Custom => "Custom Language Server",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::TypeScript => "TS",
            Self::Eslint => "ESLint",
            Self::Angular => "Angular",
            Self::Vue => "Vue",
            Self::RustAnalyzer => "Rust",
            Self::Java => "Java",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Json => "JSON",
            Self::Tailwind => "Tailwind",
            Self::Svelte => "Svelte",
            Self::Sql => "SQL",
            Self::Python => "Python",
            Self::PythonRuff => "Ruff",
            Self::Go => "Go",
            Self::Clangd => "C/C++",
            Self::CSharp => "C#",
            Self::Php => "PHP",
            Self::Ruby => "Ruby",
            Self::Kotlin => "Kotlin",
            Self::Swift => "Swift",
            Self::Bash => "Bash",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Dockerfile => "Docker",
            Self::Lua => "Lua",
            Self::Zig => "Zig",
            Self::Terraform => "HCL",
            Self::GraphQl => "GraphQL",
            Self::Protobuf => "Proto",
            Self::Custom => "Custom",
        }
    }

    pub const fn install_hint(self) -> &'static str {
        match self {
            Self::TypeScript => "npm i -g @vtsls/language-server typescript",
            Self::Eslint => "npm i -g vscode-langservers-extracted",
            Self::Angular => "npm i -g @angular/language-server",
            Self::Vue => "npm i -g @vue/language-server",
            Self::RustAnalyzer => "rustup component add rust-analyzer",
            Self::Java => crate::java_env::JDTLS_INSTALL_HINT,
            Self::Html | Self::Css | Self::Json => "npm i -g vscode-langservers-extracted",
            Self::Tailwind => "npm i -g @tailwindcss/language-server",
            Self::Svelte => "npm i -g svelte-language-server",
            Self::Sql => "go install github.com/sqls-server/sqls@latest",
            Self::Python => "pipx install basedpyright  # or: npm i -g pyright",
            Self::PythonRuff => "pipx install ruff  # or: brew install ruff",
            Self::Go => "go install golang.org/x/tools/gopls@latest",
            Self::Clangd => "brew install llvm  # or install clangd",
            Self::CSharp => "dotnet tool install csharp-ls",
            Self::Php => "Download phpactor.phar (MIT) from github.com/phpactor/phpactor/releases",
            Self::Ruby => "gem install ruby-lsp",
            Self::Kotlin => "brew install kotlin-language-server",
            Self::Swift => "Install Xcode Command Line Tools or Swift toolchain",
            Self::Bash => "npm install bash-language-server",
            Self::Yaml => "npm install yaml-language-server",
            Self::Toml => "cargo install taplo-cli --features lsp",
            Self::Dockerfile => "npm install dockerfile-language-server-nodejs",
            Self::Lua => "brew install lua-language-server",
            Self::Zig => "brew install zls",
            Self::Terraform => "brew install hashicorp/tap/terraform-ls",
            Self::GraphQl => "npm install graphql-language-service-cli",
            Self::Protobuf => "cargo install protols",
            Self::Custom => "Configure custom server in Settings > Languages & LSP or .dc/lsp.json",
        }
    }
}

/// Unique multi-root server instance key (`kind` + canonicalized project root).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspServerInstanceKey {
    pub kind: LspServerKind,
    pub root: String,
}

impl LspServerInstanceKey {
    pub fn new(kind: LspServerKind, root: impl Into<String>) -> Self {
        Self {
            kind,
            root: root.into(),
        }
    }
}

/// Document highlight occurrence kind (`textDocument/documentHighlight`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspDocumentHighlightKind {
    Text,
    Read,
    Write,
}

impl LspDocumentHighlightKind {
    pub const fn from_lsp_code(code: u64) -> Self {
        match code {
            2 => Self::Read,
            3 => Self::Write,
            _ => Self::Text,
        }
    }
}

/// Highlighted symbol occurrence returned by `textDocument/documentHighlight`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspDocumentHighlight {
    pub range: LspRange,
    pub kind: LspDocumentHighlightKind,
}

/// Folding range category (`textDocument/foldingRange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspFoldingRangeKind {
    Comment,
    Imports,
    Region,
}

/// Server-computed folding range (`textDocument/foldingRange`, 1-based line numbers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspFoldingRange {
    pub start_line: u32,
    pub end_line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kind: Option<LspFoldingRangeKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub collapsed_text: Option<String>,
}

/// Hierarchical smart selection range (`textDocument/selectionRange`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspSelectionRange {
    pub range: LspRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub parent: Option<Box<LspSelectionRange>>,
}

/// Clickable link inside a document (`textDocument/documentLink`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspDocumentLink {
    pub range: LspRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tooltip: Option<String>,
}

/// Result of pulling diagnostics for a single document (`textDocument/diagnostic`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspPullDiagnosticsResult {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub result_id: Option<String>,
    pub unchanged: bool,
    pub used_pull_protocol: bool,
    #[serde(default)]
    pub diagnostics: Vec<LspDiagnostic>,
}

/// Result of pulling diagnostics across the workspace (`workspace/diagnostic`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspWorkspaceDiagnosticsResult {
    pub used_pull_protocol: bool,
    #[serde(default)]
    pub documents: Vec<LspPullDiagnosticsResult>,
    #[serde(default)]
    pub diagnostics: Vec<LspDiagnostic>,
}

/// Parameter descriptor inside an [`LspSignatureInfo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspParameterInfo {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub documentation: Option<String>,
}

/// Single callable overload signature returned by `textDocument/signatureHelp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspSignatureInfo {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub documentation: Option<String>,
    #[serde(default)]
    pub parameters: Vec<LspParameterInfo>,
}

/// Signature help payload returned by `textDocument/signatureHelp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspSignatureHelp {
    pub signatures: Vec<LspSignatureInfo>,
    pub active_signature: u32,
    pub active_parameter: u32,
}

/// Prepare-rename validation result returned by `textDocument/prepareRename`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspPrepareRenameResult {
    pub range: LspRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub placeholder: Option<String>,
    /// Set when the server responded with `{ "defaultBehavior": true }` (LSP 3.17).
    #[serde(default)]
    pub default_behavior: bool,
}

/// Actionable CodeLens returned by `textDocument/codeLens`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCodeLens {
    pub range: LspRange,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command: Option<String>,
    #[serde(default)]
    pub arguments: Vec<Value>,
}

/// Hierarchical document symbol returned by `textDocument/documentSymbol`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspDocumentSymbol {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    pub kind: u32,
    pub range: LspRange,
    pub selection_range: LspRange,
    #[serde(default)]
    pub children: Vec<LspDocumentSymbol>,
}

/// Flat workspace symbol returned by `workspace/symbol`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspSymbolInformation {
    pub name: String,
    pub kind: u32,
    pub location: LspLocation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub container_name: Option<String>,
}

/// Call hierarchy item (`textDocument/prepareCallHierarchy`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCallHierarchyItem {
    pub name: String,
    pub kind: u32,
    pub uri: String,
    pub range: LspRange,
    pub selection_range: LspRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub raw: Option<Value>,
}

/// Incoming or outgoing call hierarchy edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCallHierarchyCall {
    pub item: LspCallHierarchyItem,
    pub from_ranges: Vec<LspRange>,
}

/// Combined call hierarchy snapshot for a symbol at cursor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspCallHierarchyResult {
    #[ts(optional = nullable)]
    pub root: Option<LspCallHierarchyItem>,
    pub incoming: Vec<LspCallHierarchyCall>,
    pub outgoing: Vec<LspCallHierarchyCall>,
}

/// Type hierarchy item (`textDocument/prepareTypeHierarchy`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspTypeHierarchyItem {
    pub name: String,
    pub kind: u32,
    pub uri: String,
    pub range: LspRange,
    pub selection_range: LspRange,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub raw: Option<Value>,
}

/// Combined type hierarchy snapshot for a type at cursor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspTypeHierarchyResult {
    #[ts(optional = nullable)]
    pub root: Option<LspTypeHierarchyItem>,
    pub supertypes: Vec<LspTypeHierarchyItem>,
    pub subtypes: Vec<LspTypeHierarchyItem>,
}

/// Linked editing ranges (`textDocument/linkedEditingRange`, e.g. HTML/JSX tags).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspLinkedEditingRanges {
    pub ranges: Vec<LspRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub word_pattern: Option<String>,
}

/// File change type for `workspace/didChangeWatchedFiles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileChangeType {
    Created = 1,
    Changed = 2,
    Deleted = 3,
}

/// Single file watcher event for `workspace/didChangeWatchedFiles`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspFileEvent {
    pub uri: String,
    pub change_type: FileChangeType,
}

/// Runtime lifecycle state of an LSP server process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspServerState {
    Stopped,
    Starting,
    Indexing,
    Ready,
    Error,
}

/// Current status snapshot for a language server exposed to the IDE status bar and Problems panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspServerStatus {
    pub kind: LspServerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub version: Option<String>,
    pub state: LspServerState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub workspace_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub progress: Option<LspProgressStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message: Option<String>,
    pub restart_count: u32,
    #[serde(default)]
    pub position_encoding: PositionEncoding,
}

/// Incremental or full-document change event for `textDocument/didChange` (wire coordinates).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextDocumentContentChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<WireRange>,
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

    /// Creates an incremental wire range replacement change.
    pub fn incremental(range: WireRange, text: impl Into<String>) -> Self {
        Self {
            range: Some(range),
            text: text.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Raw LSP JSON-RPC Wire Parsers & Converters (Wire <-> Rope Editor Coords)
// ---------------------------------------------------------------------------

pub(crate) fn parse_wire_position(value: &Value) -> Option<WirePosition> {
    let line = u32::try_from(value.get("line")?.as_u64()?).ok()?;
    let character = u32::try_from(value.get("character")?.as_u64()?).ok()?;
    Some(WirePosition { line, character })
}

pub(crate) fn parse_wire_range(value: &Value) -> Option<WireRange> {
    let start = parse_wire_position(value.get("start")?)?;
    let end = parse_wire_position(value.get("end")?)?;
    Some(WireRange { start, end })
}

fn parse_editor_position_for_uri(
    value: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspPosition> {
    let wire = parse_wire_position(value)?;
    Some(ropes.wire_to_editor(uri, wire, encoding))
}

fn parse_editor_range_for_uri(
    value: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspRange> {
    let wire = parse_wire_range(value)?;
    Some(ropes.wire_range_to_editor(uri, wire, encoding))
}

fn parse_text_edit_for_uri(
    value: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspTextEdit> {
    let range = parse_editor_range_for_uri(value.get("range")?, uri, ropes, encoding)?;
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

fn parse_diagnostic_list(
    uri: &str,
    raw_items: &[Value],
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDiagnostic> {
    let mut diagnostics = Vec::with_capacity(raw_items.len());
    for item in raw_items {
        let Some(range) = item
            .get("range")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
        else {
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
            .map(ToOwned::to_owned)
            .or_else(|| server_kind.map(|k| k.short_label().to_owned()));
        let tags = parse_diagnostic_tags(item.get("tags"));

        diagnostics.push(LspDiagnostic {
            uri: uri.to_owned(),
            range,
            severity,
            code,
            source,
            server_kind,
            message: message.to_owned(),
            tags,
        });
    }
    diagnostics
}

/// Parses a `textDocument/publishDiagnostics` payload converting ranges against `ropes`.
pub fn parse_publish_diagnostics_with_ropes(
    params: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<(String, Vec<LspDiagnostic>)> {
    let uri = params.get("uri")?.as_str()?.to_owned();
    let raw_items = params.get("diagnostics")?.as_array()?;
    let diagnostics = parse_diagnostic_list(&uri, raw_items, server_kind, ropes, encoding);
    Some((uri, diagnostics))
}

/// Parses a `textDocument/publishDiagnostics` notification payload into `(uri, diagnostics)`.
pub fn parse_publish_diagnostics(params: &Value) -> Option<(String, Vec<LspDiagnostic>)> {
    parse_publish_diagnostics_with_ropes(
        params,
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/diagnostic` pull response (`FullDocumentDiagnosticReport | UnchangedDocumentDiagnosticReport`),
/// returning the primary document report plus any `relatedDocuments` reports.
pub fn parse_document_diagnostic_report(
    uri: &str,
    result: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspPullDiagnosticsResult> {
    if result.is_null() {
        return Vec::new();
    }
    let mut reports = Vec::new();
    let kind = result.get("kind").and_then(Value::as_str).unwrap_or("full");
    let result_id = result
        .get("resultId")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if kind == "unchanged" {
        reports.push(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id,
            unchanged: true,
            used_pull_protocol: true,
            diagnostics: Vec::new(),
        });
    } else {
        let items = result
            .get("items")
            .and_then(Value::as_array)
            .map(|arr| parse_diagnostic_list(uri, arr, server_kind, ropes, encoding))
            .unwrap_or_default();
        reports.push(LspPullDiagnosticsResult {
            uri: uri.to_owned(),
            result_id,
            unchanged: false,
            used_pull_protocol: true,
            diagnostics: items,
        });
    }

    if let Some(related) = result.get("relatedDocuments").and_then(Value::as_object) {
        for (rel_uri, rel_val) in related {
            let rel_kind = rel_val
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("full");
            let rel_id = rel_val
                .get("resultId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            if rel_kind == "unchanged" {
                reports.push(LspPullDiagnosticsResult {
                    uri: rel_uri.clone(),
                    result_id: rel_id,
                    unchanged: true,
                    used_pull_protocol: true,
                    diagnostics: Vec::new(),
                });
            } else {
                let items = rel_val
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|arr| parse_diagnostic_list(rel_uri, arr, server_kind, ropes, encoding))
                    .unwrap_or_default();
                reports.push(LspPullDiagnosticsResult {
                    uri: rel_uri.clone(),
                    result_id: rel_id,
                    unchanged: false,
                    used_pull_protocol: true,
                    diagnostics: items,
                });
            }
        }
    }

    reports
}

/// Parses a `workspace/diagnostic` pull response (`WorkspaceDiagnosticReport`).
pub fn parse_workspace_diagnostic_report(
    result: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspPullDiagnosticsResult> {
    let Some(items) = result.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut reports = Vec::with_capacity(items.len());
    for entry in items {
        let Some(uri) = entry.get("uri").and_then(Value::as_str) else {
            continue;
        };
        let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("full");
        let result_id = entry
            .get("resultId")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if kind == "unchanged" {
            reports.push(LspPullDiagnosticsResult {
                uri: uri.to_owned(),
                result_id,
                unchanged: true,
                used_pull_protocol: true,
                diagnostics: Vec::new(),
            });
        } else {
            let diagnostics = entry
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| parse_diagnostic_list(uri, arr, server_kind, ropes, encoding))
                .unwrap_or_default();
            reports.push(LspPullDiagnosticsResult {
                uri: uri.to_owned(),
                result_id,
                unchanged: false,
                used_pull_protocol: true,
                diagnostics,
            });
        }
    }
    reports
}

/// Converts a typed `LspDiagnostic` (Editor coordinates) back into standard LSP 3.17 wire JSON
/// using `ropes` and `encoding` (e.g. for `textDocument/codeAction`).
pub fn diagnostic_to_lsp_wire_with_ropes(
    diag: &LspDiagnostic,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Value {
    let wire_range = ropes.editor_range_to_wire(&diag.uri, diag.range, encoding);
    let mut obj = json!({
        "range": wire_range,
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

/// Converts a typed `LspDiagnostic` back into wire JSON using default UTF-16 fallback.
pub fn diagnostic_to_lsp_wire(diag: &LspDiagnostic) -> Value {
    diagnostic_to_lsp_wire_with_ropes(diag, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

fn parse_completion_label_details(val: Option<&Value>) -> Option<LspCompletionLabelDetails> {
    let obj = val?.as_object()?;
    let detail = obj
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if detail.is_none() && description.is_none() {
        return None;
    }
    Some(LspCompletionLabelDetails {
        detail,
        description,
    })
}

fn parse_completion_text_edit_for_uri(
    val: Option<&Value>,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspCompletionTextEdit> {
    let obj = val?.as_object()?;
    let new_text = obj.get("newText")?.as_str()?.to_owned();
    if let (Some(insert), Some(replace)) = (
        obj.get("insert")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding)),
        obj.get("replace")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding)),
    ) {
        return Some(LspCompletionTextEdit::InsertReplace {
            new_text,
            insert,
            replace,
        });
    }
    let range = obj
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))?;
    Some(LspCompletionTextEdit::TextEdit { range, new_text })
}

fn parse_string_array(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Parses a single LSP 3.17 `CompletionItem`, converting ranges against `ropes` + `encoding`.
pub fn parse_completion_item_with_ropes(
    item: &Value,
    uri: &str,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspCompletionItem> {
    let label = item.get("label")?.as_str()?.to_owned();
    let kind = item
        .get("kind")
        .and_then(Value::as_u64)
        .map(CompletionItemKind::from_lsp_code)
        .unwrap_or(CompletionItemKind::Text);
    let label_details = parse_completion_label_details(item.get("labelDetails"));
    let detail = item
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let documentation = parse_documentation(item.get("documentation"));
    let sort_text = item
        .get("sortText")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let filter_text = item
        .get("filterText")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let preselect = item
        .get("preselect")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let deprecated_flag = item
        .get("deprecated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let deprecated_tag = item
        .get("tags")
        .and_then(Value::as_array)
        .is_some_and(|tags| tags.iter().any(|t| t.as_u64() == Some(1)));
    let deprecated = deprecated_flag || deprecated_tag;
    let insert_text = item
        .get("insertText")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let insert_text_format = item
        .get("insertTextFormat")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let text_edit = parse_completion_text_edit_for_uri(item.get("textEdit"), uri, ropes, encoding);
    let additional_text_edits = item
        .get("additionalTextEdits")
        .and_then(Value::as_array)
        .map(|edits| {
            edits
                .iter()
                .filter_map(|e| parse_text_edit_for_uri(e, uri, ropes, encoding))
                .collect()
        })
        .unwrap_or_default();
    let commit_characters = parse_string_array(item.get("commitCharacters"));
    let data = item.get("data").filter(|v| !v.is_null()).cloned();
    let source_label = server_kind.map(|k| k.short_label().to_owned());

    Some(LspCompletionItem {
        label,
        kind,
        label_details,
        detail,
        documentation,
        sort_text,
        filter_text,
        preselect,
        deprecated,
        insert_text,
        insert_text_format,
        text_edit,
        additional_text_edits,
        commit_characters,
        server_kind,
        source_label,
        data,
    })
}

/// Parses a single LSP 3.17 `CompletionItem`.
pub fn parse_completion_item(item: &Value) -> Option<LspCompletionItem> {
    parse_completion_item_with_ropes(
        item,
        "",
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Converts an [`LspCompletionItem`] (Editor coords) back into LSP 3.17 wire format for
/// `completionItem/resolve`, projecting ranges into `encoding` against `ropes`.
pub fn completion_item_to_lsp_wire_with_ropes(
    item: &LspCompletionItem,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("label".to_owned(), Value::String(item.label.clone()));
    obj.insert("kind".to_owned(), json!(item.kind.to_lsp_code()));
    if let Some(ld) = &item.label_details {
        let mut ld_obj = serde_json::Map::new();
        if let Some(d) = &ld.detail {
            ld_obj.insert("detail".to_owned(), Value::String(d.clone()));
        }
        if let Some(desc) = &ld.description {
            ld_obj.insert("description".to_owned(), Value::String(desc.clone()));
        }
        if !ld_obj.is_empty() {
            obj.insert("labelDetails".to_owned(), Value::Object(ld_obj));
        }
    }
    if let Some(detail) = &item.detail {
        obj.insert("detail".to_owned(), Value::String(detail.clone()));
    }
    if let Some(doc) = &item.documentation {
        obj.insert(
            "documentation".to_owned(),
            json!({ "kind": "markdown", "value": doc }),
        );
    }
    if let Some(sort_text) = &item.sort_text {
        obj.insert("sortText".to_owned(), Value::String(sort_text.clone()));
    }
    if let Some(filter_text) = &item.filter_text {
        obj.insert("filterText".to_owned(), Value::String(filter_text.clone()));
    }
    if item.preselect {
        obj.insert("preselect".to_owned(), Value::Bool(true));
    }
    if item.deprecated {
        obj.insert("deprecated".to_owned(), Value::Bool(true));
        obj.insert("tags".to_owned(), json!([1]));
    }
    if let Some(insert_text) = &item.insert_text {
        obj.insert("insertText".to_owned(), Value::String(insert_text.clone()));
    }
    if let Some(fmt) = item.insert_text_format {
        obj.insert("insertTextFormat".to_owned(), json!(fmt));
    }
    if let Some(edit) = &item.text_edit {
        let wire_edit = match edit {
            LspCompletionTextEdit::TextEdit { range, new_text } => {
                let wr = ropes.editor_range_to_wire(uri, *range, encoding);
                json!({ "range": wr, "newText": new_text })
            }
            LspCompletionTextEdit::InsertReplace {
                new_text,
                insert,
                replace,
            } => {
                let wi = ropes.editor_range_to_wire(uri, *insert, encoding);
                let wr = ropes.editor_range_to_wire(uri, *replace, encoding);
                json!({ "newText": new_text, "insert": wi, "replace": wr })
            }
        };
        obj.insert("textEdit".to_owned(), wire_edit);
    }
    if !item.additional_text_edits.is_empty() {
        let wire_edits: Vec<Value> = item
            .additional_text_edits
            .iter()
            .map(|e| {
                let wr = ropes.editor_range_to_wire(uri, e.range, encoding);
                json!({ "range": wr, "newText": e.new_text })
            })
            .collect();
        obj.insert("additionalTextEdits".to_owned(), Value::Array(wire_edits));
    }
    if !item.commit_characters.is_empty() {
        obj.insert("commitCharacters".to_owned(), json!(item.commit_characters));
    }
    if let Some(data) = &item.data {
        obj.insert("data".to_owned(), data.clone());
    }
    Value::Object(obj)
}

/// Converts an [`LspCompletionItem`] back into LSP 3.17 JSON wire format.
pub fn completion_item_to_lsp_wire(item: &LspCompletionItem) -> Value {
    completion_item_to_lsp_wire_with_ropes(
        item,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`)
/// with Rope-backed coordinate conversion and server attribution.
pub fn parse_completion_list_with_ropes(
    result: &Value,
    uri: &str,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> LspCompletionList {
    if let Some(arr) = result.as_array() {
        return LspCompletionList {
            is_incomplete: false,
            items: arr
                .iter()
                .filter_map(|it| {
                    parse_completion_item_with_ropes(it, uri, server_kind, ropes, encoding)
                })
                .collect(),
        };
    }
    if let Some(arr) = result.get("items").and_then(Value::as_array) {
        let is_incomplete = result
            .get("isIncomplete")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return LspCompletionList {
            is_incomplete,
            items: arr
                .iter()
                .filter_map(|it| {
                    parse_completion_item_with_ropes(it, uri, server_kind, ropes, encoding)
                })
                .collect(),
        };
    }
    LspCompletionList::default()
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`)
/// preserving the `isIncomplete` flag.
pub fn parse_completion_list(result: &Value) -> LspCompletionList {
    parse_completion_list_with_ropes(
        result,
        "",
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/completion` response (`CompletionList | CompletionItem[] | null`).
pub fn parse_completion_response(result: &Value) -> Vec<LspCompletionItem> {
    parse_completion_list(result).items
}

fn capability_enabled(val: Option<&Value>) -> bool {
    match val {
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(_)) => true,
        _ => false,
    }
}

/// Extracts negotiated encoding and server capabilities from `initialize.result.capabilities`.
pub fn parse_server_capabilities_summary(caps: &Value) -> LspServerCapabilitiesSummary {
    let position_encoding =
        PositionEncoding::from_lsp_str(caps.get("positionEncoding").and_then(Value::as_str));

    let comp = caps.get("completionProvider");
    let completion_trigger_characters =
        parse_string_array(comp.and_then(|c| c.get("triggerCharacters")));
    let completion_commit_characters =
        parse_string_array(comp.and_then(|c| c.get("allCommitCharacters")));
    let completion_resolve_provider = comp
        .and_then(|c| c.get("resolveProvider"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let sig = caps.get("signatureHelpProvider");
    let signature_help_trigger_characters =
        parse_string_array(sig.and_then(|s| s.get("triggerCharacters")));
    let signature_help_retrigger_characters =
        parse_string_array(sig.and_then(|s| s.get("retriggerCharacters")));

    let incremental_sync = match caps.get("textDocumentSync") {
        Some(Value::Number(n)) => n.as_u64() == Some(2),
        Some(Value::Object(map)) => map.get("change").and_then(Value::as_u64) == Some(2),
        _ => false,
    };

    let save_include_text = match caps.get("textDocumentSync").and_then(|s| s.get("save")) {
        Some(Value::Object(map)) => map
            .get("includeText")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        _ => false,
    };

    let diag_provider = caps.get("diagnosticProvider");
    let supports_pull_diagnostics = capability_enabled(diag_provider);
    let supports_workspace_pull_diagnostics = diag_provider
        .and_then(|d| d.get("workspaceDiagnostics"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let supports_formatting = capability_enabled(caps.get("documentFormattingProvider"));
    let supports_semantic_tokens_delta = caps
        .get("semanticTokensProvider")
        .and_then(|st| st.get("full"))
        .and_then(|f| f.get("delta"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let supports_implementation = capability_enabled(caps.get("implementationProvider"));
    let supports_type_definition = capability_enabled(caps.get("typeDefinitionProvider"));
    let supports_document_highlight = capability_enabled(caps.get("documentHighlightProvider"));
    let supports_folding_range = capability_enabled(caps.get("foldingRangeProvider"));
    let supports_selection_range = capability_enabled(caps.get("selectionRangeProvider"));
    let supports_document_link = capability_enabled(caps.get("documentLinkProvider"));
    let supports_linked_editing = capability_enabled(caps.get("linkedEditingRangeProvider"));
    let supports_call_hierarchy = capability_enabled(caps.get("callHierarchyProvider"));
    let supports_type_hierarchy = capability_enabled(caps.get("typeHierarchyProvider"));
    let supports_prepare_rename = caps
        .get("renameProvider")
        .and_then(|r| r.get("prepareProvider"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let supports_workspace_folders_change = caps
        .get("workspace")
        .and_then(|w| w.get("workspaceFolders"))
        .and_then(|wf| wf.get("changeNotifications"))
        .map(|v| match v {
            Value::Bool(b) => *b,
            Value::String(s) => !s.is_empty(),
            _ => false,
        })
        .unwrap_or(false);

    LspServerCapabilitiesSummary {
        position_encoding,
        completion_trigger_characters,
        completion_commit_characters,
        completion_resolve_provider,
        signature_help_trigger_characters,
        signature_help_retrigger_characters,
        incremental_sync,
        save_include_text,
        supports_pull_diagnostics,
        supports_workspace_pull_diagnostics,
        supports_formatting,
        supports_semantic_tokens_delta,
        supports_implementation,
        supports_type_definition,
        supports_document_highlight,
        supports_folding_range,
        supports_selection_range,
        supports_document_link,
        supports_linked_editing,
        supports_call_hierarchy,
        supports_type_hierarchy,
        supports_prepare_rename,
        supports_workspace_folders_change,
    }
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

/// Parses a `textDocument/hover` response (`Hover | null`) with Rope coordinate conversion.
pub fn parse_hover_response_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspHover> {
    if result.is_null() {
        return None;
    }
    let contents = extract_hover_contents(result.get("contents")?);
    if contents.is_empty() {
        return None;
    }
    let range = result
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding));
    Some(LspHover { contents, range })
}

/// Parses a `textDocument/hover` response (`Hover | null`).
pub fn parse_hover_response(result: &Value) -> Option<LspHover> {
    parse_hover_response_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

fn parse_single_location_with_ropes(
    item: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspLocation> {
    if let (Some(uri), Some(raw_range)) =
        (item.get("uri").and_then(Value::as_str), item.get("range"))
    {
        let range = parse_editor_range_for_uri(raw_range, uri, ropes, encoding)?;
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
        .and_then(|v| parse_editor_range_for_uri(v, target_uri, ropes, encoding))?;
    Some(LspLocation {
        uri: target_uri.to_owned(),
        range: target_range,
    })
}

/// Parses `definition`/`declaration`/`typeDefinition`/`implementation`/`references` responses
/// converting each location's range against its target URI Rope.
pub fn parse_location_response_with_ropes(
    result: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspLocation> {
    if result.is_null() {
        return Vec::new();
    }
    if let Some(arr) = result.as_array() {
        return arr
            .iter()
            .filter_map(|item| parse_single_location_with_ropes(item, ropes, encoding))
            .collect();
    }
    parse_single_location_with_ropes(result, ropes, encoding)
        .into_iter()
        .collect()
}

/// Parses `textDocument/definition` or `textDocument/references` responses.
pub fn parse_location_response(result: &Value) -> Vec<LspLocation> {
    parse_location_response_with_ropes(result, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

fn parse_resource_operation(entry: &Value) -> Option<LspResourceOperation> {
    let kind = entry.get("kind")?.as_str()?;
    let opts = entry.get("options");
    match kind {
        "create" => {
            let uri = entry.get("uri")?.as_str()?.to_owned();
            let overwrite = opts
                .and_then(|o| o.get("overwrite"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_if_exists = opts
                .and_then(|o| o.get("ignoreIfExists"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspResourceOperation::CreateFile {
                uri,
                overwrite,
                ignore_if_exists,
            })
        }
        "rename" => {
            let old_uri = entry.get("oldUri")?.as_str()?.to_owned();
            let new_uri = entry.get("newUri")?.as_str()?.to_owned();
            let overwrite = opts
                .and_then(|o| o.get("overwrite"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_if_exists = opts
                .and_then(|o| o.get("ignoreIfExists"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspResourceOperation::RenameFile {
                old_uri,
                new_uri,
                overwrite,
                ignore_if_exists,
            })
        }
        "delete" => {
            let uri = entry.get("uri")?.as_str()?.to_owned();
            let recursive = opts
                .and_then(|o| o.get("recursive"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_if_not_exists = opts
                .and_then(|o| o.get("ignoreIfNotExists"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(LspResourceOperation::DeleteFile {
                uri,
                recursive,
                ignore_if_not_exists,
            })
        }
        _ => None,
    }
}

/// Parses a `WorkspaceEdit` supporting `changes`, `documentChanges` (`TextDocumentEdit`),
/// and `CreateFile` / `RenameFile` / `DeleteFile` resource operations, preserving the exact
/// LSP `documentChanges` execution order and converting every edit range against its document Rope.
pub fn parse_workspace_edit_with_ropes(
    result: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspWorkspaceEdit> {
    if result.is_null() {
        return None;
    }
    let mut changes: BTreeMap<String, Vec<LspTextEdit>> = BTreeMap::new();
    let mut resource_operations: Vec<LspResourceOperation> = Vec::new();
    let mut ordered_operations: Vec<LspDocumentChangeStep> = Vec::new();

    if let Some(map) = result.get("changes").and_then(Value::as_object) {
        for (uri, raw_edits) in map {
            if let Some(arr) = raw_edits.as_array() {
                let edits: Vec<LspTextEdit> = arr
                    .iter()
                    .filter_map(|e| parse_text_edit_for_uri(e, uri, ropes, encoding))
                    .collect();
                if !edits.is_empty() {
                    changes.entry(uri.clone()).or_default().extend(edits);
                }
            }
        }
    }

    if let Some(doc_changes) = result.get("documentChanges").and_then(Value::as_array) {
        // Track renamed URIs so a `TextDocumentEdit` following `RenameFile(a -> b)` decodes
        // UTF-8/UTF-16 wire positions against `a`'s live Rope/disk content if `b` is not yet open.
        let mut renamed_source_uri: HashMap<String, String> = HashMap::new();
        for entry in doc_changes {
            if let Some(op) = parse_resource_operation(entry) {
                if let LspResourceOperation::RenameFile {
                    old_uri, new_uri, ..
                } = &op
                {
                    let origin = renamed_source_uri
                        .get(&normalize_uri_key(old_uri))
                        .cloned()
                        .unwrap_or_else(|| old_uri.clone());
                    renamed_source_uri.insert(normalize_uri_key(new_uri), origin);
                }
                resource_operations.push(op.clone());
                ordered_operations.push(LspDocumentChangeStep::ResourceOp { operation: op });
                continue;
            }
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
            let lookup_uri = if ropes.get_open(uri).is_some() {
                uri
            } else {
                renamed_source_uri
                    .get(&normalize_uri_key(uri))
                    .map(String::as_str)
                    .unwrap_or(uri)
            };
            let edits: Vec<LspTextEdit> = arr
                .iter()
                .filter_map(|e| parse_text_edit_for_uri(e, lookup_uri, ropes, encoding))
                .collect();
            if !edits.is_empty() {
                changes
                    .entry(uri.to_owned())
                    .or_default()
                    .extend(edits.clone());
                ordered_operations.push(LspDocumentChangeStep::TextEdits {
                    uri: uri.to_owned(),
                    edits,
                });
            }
        }
    }

    if changes.is_empty() && resource_operations.is_empty() && ordered_operations.is_empty() {
        None
    } else {
        Some(LspWorkspaceEdit {
            changes,
            resource_operations,
            ordered_operations,
        })
    }
}

/// Parses a `WorkspaceEdit` supporting both `changes` and `documentChanges`.
pub fn parse_workspace_edit(result: &Value) -> Option<LspWorkspaceEdit> {
    parse_workspace_edit_with_ropes(result, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

/// Parses a `textDocument/codeAction` response with Rope coordinate conversion and server tag.
pub fn parse_code_actions_with_ropes(
    result: &Value,
    server_kind: Option<LspServerKind>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspCodeAction> {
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
            let edit = item
                .get("edit")
                .and_then(|e| parse_workspace_edit_with_ropes(e, ropes, encoding));
            Some(LspCodeAction {
                title,
                kind,
                is_preferred,
                edit,
                server_kind,
            })
        })
        .collect()
}

/// Parses a `textDocument/codeAction` response.
pub fn parse_code_actions(result: &Value) -> Vec<LspCodeAction> {
    parse_code_actions_with_ropes(
        result,
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/inlayHint` response with Rope coordinate conversion.
pub fn parse_inlay_hints_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspInlayHint> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let position =
                parse_editor_position_for_uri(item.get("position")?, uri, ropes, encoding)?;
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

/// Parses a `textDocument/inlayHint` response.
pub fn parse_inlay_hints(result: &Value) -> Vec<LspInlayHint> {
    parse_inlay_hints_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/formatting` response (`TextEdit[] | null`) with Rope conversion.
pub fn parse_text_edits_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspTextEdit> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|e| parse_text_edit_for_uri(e, uri, ropes, encoding))
        .collect()
}

/// Parses a `textDocument/formatting` response (`TextEdit[] | null`).
pub fn parse_text_edits(result: &Value) -> Vec<LspTextEdit> {
    parse_text_edits_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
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

fn slice_str_by_encoding(
    text: &str,
    start: usize,
    end: usize,
    encoding: PositionEncoding,
) -> String {
    if start >= end {
        return String::new();
    }
    match encoding {
        PositionEncoding::Utf8 => {
            let s = start.min(text.len());
            let e = end.clamp(s, text.len());
            let mut s_char = s;
            while s_char > 0 && !text.is_char_boundary(s_char) {
                s_char -= 1;
            }
            let mut e_char = e;
            while e_char < text.len() && !text.is_char_boundary(e_char) {
                e_char += 1;
            }
            text.get(s_char..e_char).unwrap_or_default().to_owned()
        }
        PositionEncoding::Utf16 => {
            let mut u16_pos = 0_usize;
            let mut out = String::new();
            for ch in text.chars() {
                let next = u16_pos + ch.len_utf16();
                if next > start && u16_pos < end {
                    out.push(ch);
                }
                u16_pos = next;
                if u16_pos >= end {
                    break;
                }
            }
            out
        }
        PositionEncoding::Utf32 => text
            .chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect(),
    }
}

/// Parses a `textDocument/signatureHelp` response respecting negotiated `PositionEncoding`
/// for `[start, end]` parameter label offsets.
pub fn parse_signature_help_with_encoding(
    result: &Value,
    encoding: PositionEncoding,
) -> Option<LspSignatureHelp> {
    if result.is_null() {
        return None;
    }
    let raw_sigs = result.get("signatures")?.as_array()?;
    let mut signatures = Vec::with_capacity(raw_sigs.len());
    for sig in raw_sigs {
        let Some(label) = sig.get("label").and_then(Value::as_str) else {
            continue;
        };
        let documentation = parse_documentation(sig.get("documentation"));
        let parameters = sig
            .get("parameters")
            .and_then(Value::as_array)
            .map(|params| {
                params
                    .iter()
                    .filter_map(|p| {
                        let p_label = match p.get("label")? {
                            Value::String(s) => s.clone(),
                            Value::Array(pair) if pair.len() == 2 => {
                                let start = pair[0].as_u64()? as usize;
                                let end = pair[1].as_u64()? as usize;
                                slice_str_by_encoding(label, start, end, encoding)
                            }
                            _ => return None,
                        };
                        Some(LspParameterInfo {
                            label: p_label,
                            documentation: parse_documentation(p.get("documentation")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        signatures.push(LspSignatureInfo {
            label: label.to_owned(),
            documentation,
            parameters,
        });
    }
    if signatures.is_empty() {
        return None;
    }
    let active_signature = result
        .get("activeSignature")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let active_parameter = result
        .get("activeParameter")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    Some(LspSignatureHelp {
        signatures,
        active_signature,
        active_parameter,
    })
}

/// Parses a `textDocument/signatureHelp` response.
pub fn parse_signature_help(result: &Value) -> Option<LspSignatureHelp> {
    parse_signature_help_with_encoding(result, PositionEncoding::Utf16)
}

/// Parses a `textDocument/prepareRename` response
/// (`Range | { range, placeholder } | { defaultBehavior: boolean } | null`)
/// with Rope coordinate conversion.
pub fn parse_prepare_rename_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspPrepareRenameResult> {
    if result.is_null() {
        return None;
    }
    if let Some(default_behavior) = result.get("defaultBehavior").and_then(Value::as_bool) {
        if !default_behavior {
            return None;
        }
        return Some(LspPrepareRenameResult {
            range: LspRange::default(),
            placeholder: None,
            default_behavior: true,
        });
    }
    if let Some(range) = result
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
    {
        let placeholder = result
            .get("placeholder")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        return Some(LspPrepareRenameResult {
            range,
            placeholder,
            default_behavior: false,
        });
    }
    let range = parse_editor_range_for_uri(result, uri, ropes, encoding)?;
    Some(LspPrepareRenameResult {
        range,
        placeholder: None,
        default_behavior: false,
    })
}

/// Parses a `textDocument/prepareRename` response (`Range | { range, placeholder } | null`).
pub fn parse_prepare_rename(result: &Value) -> Option<LspPrepareRenameResult> {
    parse_prepare_rename_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/codeLens` response with Rope coordinate conversion.
pub fn parse_code_lenses_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspCodeLens> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
            let cmd = item.get("command");
            let title = cmd
                .and_then(|c| c.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Lens")
                .to_owned();
            let command = cmd
                .and_then(|c| c.get("command"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let arguments = cmd
                .and_then(|c| c.get("arguments"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            Some(LspCodeLens {
                range,
                title,
                command,
                arguments,
            })
        })
        .collect()
}

/// Parses a `textDocument/codeLens` response.
pub fn parse_code_lenses(result: &Value) -> Vec<LspCodeLens> {
    parse_code_lenses_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

fn parse_single_document_symbol_with_ropes(
    item: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspDocumentSymbol> {
    let name = item.get("name")?.as_str()?.to_owned();
    let kind = item
        .get("kind")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(13);
    let detail = item
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if let Some(range) = item
        .get("range")
        .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
    {
        let selection_range = item
            .get("selectionRange")
            .and_then(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
            .unwrap_or(range);
        let children = item
            .get("children")
            .and_then(Value::as_array)
            .map(|c| {
                c.iter()
                    .filter_map(|child| {
                        parse_single_document_symbol_with_ropes(child, uri, ropes, encoding)
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Some(LspDocumentSymbol {
            name,
            detail,
            kind,
            range,
            selection_range,
            children,
        });
    }
    // SymbolInformation fallback
    let sym_uri = item
        .get("location")
        .and_then(|l| l.get("uri"))
        .and_then(Value::as_str)
        .unwrap_or(uri);
    let range = item
        .get("location")
        .and_then(|l| l.get("range"))
        .and_then(|v| parse_editor_range_for_uri(v, sym_uri, ropes, encoding))?;
    Some(LspDocumentSymbol {
        name,
        detail,
        kind,
        range,
        selection_range: range,
        children: Vec::new(),
    })
}

/// Parses a `textDocument/documentSymbol` response with Rope coordinate conversion.
pub fn parse_document_symbols_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDocumentSymbol> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|it| parse_single_document_symbol_with_ropes(it, uri, ropes, encoding))
        .collect()
}

/// Parses a `textDocument/documentSymbol` response (`DocumentSymbol[] | SymbolInformation[]`).
pub fn parse_document_symbols(result: &Value) -> Vec<LspDocumentSymbol> {
    parse_document_symbols_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `workspace/symbol` response converting each symbol's location against its URI Rope.
pub fn parse_workspace_symbols_with_ropes(
    result: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspSymbolInformation> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_owned();
            let kind = item
                .get("kind")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(13);
            let loc = item.get("location")?;
            let uri = loc.get("uri")?.as_str()?.to_owned();
            let range = loc
                .get("range")
                .and_then(|v| parse_editor_range_for_uri(v, &uri, ropes, encoding))
                .unwrap_or_default();
            let container_name = item
                .get("containerName")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(LspSymbolInformation {
                name,
                kind,
                location: LspLocation { uri, range },
                container_name,
            })
        })
        .collect()
}

/// Parses a `workspace/symbol` response (`SymbolInformation[] | WorkspaceSymbol[]`).
pub fn parse_workspace_symbols(result: &Value) -> Vec<LspSymbolInformation> {
    parse_workspace_symbols_with_ropes(result, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

pub fn parse_call_hierarchy_item_with_ropes(
    item: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspCallHierarchyItem> {
    let uri = item.get("uri")?.as_str()?.to_owned();
    let range = parse_editor_range_for_uri(item.get("range")?, &uri, ropes, encoding)?;
    let selection_range = item
        .get("selectionRange")
        .and_then(|v| parse_editor_range_for_uri(v, &uri, ropes, encoding))
        .unwrap_or(range);
    Some(LspCallHierarchyItem {
        name: item.get("name")?.as_str()?.to_owned(),
        kind: item
            .get("kind")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(12),
        uri,
        range,
        selection_range,
        detail: item
            .get("detail")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        raw: Some(item.clone()),
    })
}

pub fn parse_call_hierarchy_item(item: &Value) -> Option<LspCallHierarchyItem> {
    parse_call_hierarchy_item_with_ropes(item, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

pub fn parse_call_hierarchy_calls_with_ropes(
    result: &Value,
    item_field: &str,
    from_ranges_uri: Option<&str>,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspCallHierarchyCall> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|entry| {
            let item =
                parse_call_hierarchy_item_with_ropes(entry.get(item_field)?, ropes, encoding)?;
            let range_uri = from_ranges_uri.unwrap_or(item.uri.as_str());
            let from_ranges = entry
                .get("fromRanges")
                .and_then(Value::as_array)
                .map(|rs| {
                    rs.iter()
                        .filter_map(|v| parse_editor_range_for_uri(v, range_uri, ropes, encoding))
                        .collect()
                })
                .unwrap_or_default();
            Some(LspCallHierarchyCall { item, from_ranges })
        })
        .collect()
}

pub fn parse_call_hierarchy_calls(result: &Value, item_field: &str) -> Vec<LspCallHierarchyCall> {
    parse_call_hierarchy_calls_with_ropes(
        result,
        item_field,
        None,
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

pub fn parse_type_hierarchy_item_with_ropes(
    item: &Value,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspTypeHierarchyItem> {
    let uri = item.get("uri")?.as_str()?.to_owned();
    let range = parse_editor_range_for_uri(item.get("range")?, &uri, ropes, encoding)?;
    let selection_range = item
        .get("selectionRange")
        .and_then(|v| parse_editor_range_for_uri(v, &uri, ropes, encoding))
        .unwrap_or(range);
    Some(LspTypeHierarchyItem {
        name: item.get("name")?.as_str()?.to_owned(),
        kind: item
            .get("kind")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(5),
        uri,
        range,
        selection_range,
        detail: item
            .get("detail")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        raw: Some(item.clone()),
    })
}

pub fn parse_type_hierarchy_item(item: &Value) -> Option<LspTypeHierarchyItem> {
    parse_type_hierarchy_item_with_ropes(item, &DocumentRopeStore::new(), PositionEncoding::Utf16)
}

/// Parses a `textDocument/linkedEditingRange` response with Rope coordinate conversion.
pub fn parse_linked_editing_ranges_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Option<LspLinkedEditingRanges> {
    if result.is_null() {
        return None;
    }
    let ranges: Vec<LspRange> = result
        .get("ranges")?
        .as_array()?
        .iter()
        .filter_map(|v| parse_editor_range_for_uri(v, uri, ropes, encoding))
        .collect();
    if ranges.is_empty() {
        return None;
    }
    let word_pattern = result
        .get("wordPattern")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    Some(LspLinkedEditingRanges {
        ranges,
        word_pattern,
    })
}

/// Parses a `textDocument/linkedEditingRange` response.
pub fn parse_linked_editing_ranges(result: &Value) -> Option<LspLinkedEditingRanges> {
    parse_linked_editing_ranges_with_ropes(
        result,
        "",
        &DocumentRopeStore::new(),
        PositionEncoding::Utf16,
    )
}

/// Parses a `textDocument/documentHighlight` response with Rope coordinate conversion.
pub fn parse_document_highlights_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDocumentHighlight> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
            let kind = item
                .get("kind")
                .and_then(Value::as_u64)
                .map(LspDocumentHighlightKind::from_lsp_code)
                .unwrap_or(LspDocumentHighlightKind::Text);
            Some(LspDocumentHighlight { range, kind })
        })
        .collect()
}

/// Parses a `textDocument/foldingRange` response, converting 0-based LSP lines to 1-based Editor lines.
pub fn parse_folding_ranges(result: &Value) -> Vec<LspFoldingRange> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let start_line_0 = u32::try_from(item.get("startLine")?.as_u64()?).ok()?;
            let end_line_0 = u32::try_from(item.get("endLine")?.as_u64()?).ok()?;
            if end_line_0 <= start_line_0 {
                return None;
            }
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .and_then(|k| match k {
                    "comment" => Some(LspFoldingRangeKind::Comment),
                    "imports" => Some(LspFoldingRangeKind::Imports),
                    "region" => Some(LspFoldingRangeKind::Region),
                    _ => None,
                });
            let collapsed_text = item
                .get("collapsedText")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(LspFoldingRange {
                start_line: start_line_0.saturating_add(1),
                end_line: end_line_0.saturating_add(1),
                kind,
                collapsed_text,
            })
        })
        .collect()
}

fn parse_single_selection_range_with_ropes(
    item: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
    depth: usize,
) -> Option<LspSelectionRange> {
    if depth > 64 {
        return None;
    }
    let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
    let parent = item
        .get("parent")
        .filter(|p| !p.is_null())
        .and_then(|p| parse_single_selection_range_with_ropes(p, uri, ropes, encoding, depth + 1))
        .map(Box::new);
    Some(LspSelectionRange { range, parent })
}

/// Parses a `textDocument/selectionRange` response with Rope coordinate conversion.
pub fn parse_selection_ranges_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspSelectionRange> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| parse_single_selection_range_with_ropes(item, uri, ropes, encoding, 0))
        .collect()
}

/// Parses a `textDocument/documentLink` response with Rope coordinate conversion.
pub fn parse_document_links_with_ropes(
    result: &Value,
    uri: &str,
    ropes: &DocumentRopeStore,
    encoding: PositionEncoding,
) -> Vec<LspDocumentLink> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let range = parse_editor_range_for_uri(item.get("range")?, uri, ropes, encoding)?;
            let target = item
                .get("target")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let tooltip = item
                .get("tooltip")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(LspDocumentLink {
                range,
                target,
                tooltip,
            })
        })
        .collect()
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

    #[tokio::test]
    async fn rejects_unbounded_header_lines_over_16kib() {
        let giant_header = format!(
            "X-Evil: {}\r\nContent-Length: 2\r\n\r\n{{}}",
            "A".repeat(20_000)
        );
        let mut async_reader = tokio::io::BufReader::new(giant_header.as_bytes());
        let async_err = read_rpc_message(&mut async_reader)
            .await
            .expect_err("must reject header > 16 KiB");
        assert_eq!(async_err.code, DcErrorCode::InvalidInput);

        let mut sync_cursor = Cursor::new(giant_header.as_bytes());
        let sync_err = read_rpc_message_sync(&mut sync_cursor)
            .expect_err("sync codec must reject header > 16 KiB");
        assert_eq!(sync_err.code, DcErrorCode::InvalidInput);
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

    #[test]
    fn parses_full_lsp_317_completion_list_and_capabilities() {
        let list_payload = json!({
            "isIncomplete": true,
            "items": [
                {
                    "label": "useEffect",
                    "kind": 3,
                    "labelDetails": {
                        "detail": "(effect: EffectCallback)",
                        "description": "react"
                    },
                    "detail": "Auto import from 'react'",
                    "sortText": "0001",
                    "filterText": "useEffect",
                    "preselect": true,
                    "tags": [1],
                    "insertText": "useEffect(() => {\n  $0\n})",
                    "insertTextFormat": 2,
                    "textEdit": {
                        "newText": "useEffect",
                        "insert": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 3 } },
                        "replace": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 9 } }
                    },
                    "commitCharacters": ["(", "."],
                    "data": { "entryName": "useEffect", "source": "react" }
                },
                {
                    "label": "legacyFn",
                    "kind": 3,
                    "deprecated": true,
                    "textEdit": {
                        "range": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 6 } },
                        "newText": "legacyFn()"
                    }
                }
            ]
        });

        let parsed = parse_completion_list(&list_payload);
        assert!(parsed.is_incomplete);
        assert_eq!(parsed.items.len(), 2);

        let first = &parsed.items[0];
        assert_eq!(first.label, "useEffect");
        assert_eq!(
            first.label_details,
            Some(LspCompletionLabelDetails {
                detail: Some("(effect: EffectCallback)".to_owned()),
                description: Some("react".to_owned()),
            })
        );
        assert_eq!(first.sort_text.as_deref(), Some("0001"));
        assert_eq!(first.filter_text.as_deref(), Some("useEffect"));
        assert!(first.preselect);
        assert!(first.deprecated);
        assert_eq!(
            first.commit_characters,
            vec!["(".to_owned(), ".".to_owned()]
        );
        assert_eq!(
            first.data,
            Some(json!({ "entryName": "useEffect", "source": "react" }))
        );
        assert_eq!(
            first.text_edit,
            Some(LspCompletionTextEdit::InsertReplace {
                new_text: "useEffect".to_owned(),
                insert: LspRange::new(LspPosition::new(5, 1), LspPosition::new(5, 4)),
                replace: LspRange::new(LspPosition::new(5, 1), LspPosition::new(5, 10)),
            })
        );

        let wire = completion_item_to_lsp_wire(first);
        let roundtripped = parse_completion_item(&wire).expect("wire roundtrip");
        assert_eq!(roundtripped, *first);

        let second = &parsed.items[1];
        assert!(second.deprecated);
        assert_eq!(
            second.text_edit,
            Some(LspCompletionTextEdit::TextEdit {
                range: LspRange::new(LspPosition::new(5, 1), LspPosition::new(5, 7)),
                new_text: "legacyFn()".to_owned(),
            })
        );

        let array_list = parse_completion_list(&json!([{ "label": "plain", "kind": 6 }]));
        assert!(!array_list.is_incomplete);
        assert_eq!(array_list.items.len(), 1);
        assert!(!array_list.items[0].deprecated);

        let caps = parse_server_capabilities_summary(&json!({
            "textDocumentSync": { "openClose": true, "change": 2 },
            "completionProvider": {
                "triggerCharacters": [".", ":", "@"],
                "allCommitCharacters": [";", "("],
                "resolveProvider": true
            },
            "signatureHelpProvider": {
                "triggerCharacters": ["(", ","],
                "retriggerCharacters": [","]
            }
        }));
        assert_eq!(caps.completion_trigger_characters, vec![".", ":", "@"]);
        assert_eq!(caps.completion_commit_characters, vec![";", "("]);
        assert!(caps.completion_resolve_provider);
        assert_eq!(caps.signature_help_trigger_characters, vec!["(", ","]);
        assert_eq!(caps.signature_help_retrigger_characters, vec![","]);
        assert!(caps.incremental_sync);
    }
}
