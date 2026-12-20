use super::*;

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
