use super::*;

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
