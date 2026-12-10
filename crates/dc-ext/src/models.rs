use crate::manifest_ext::{
    AcpAgentContribution, BinaryDownloadSpec, ChatContextProviderContribution,
    ChatSlashCommandContribution, DebugAdapterContribution, ExtensionLanguagePackContribution,
    WasmExtensionSpec,
};
use dc_core::{KeymapConflict, ThemeMode};
use dc_editor_core::LanguagePackTestRunnerSpec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default IDE profile ID used when no specific profile is requested.
pub const DEFAULT_PROFILE_ID: &str = "default";

/// File name of the declarative extension manifest inside each extension directory.
pub const EXTENSION_MANIFEST_FILE_NAME: &str = "dc-extension.json";

/// File name for persisted profile-aware extension enable/disable state.
pub const EXTENSIONS_STATE_FILE_NAME: &str = "extensions-state.json";

/// Current Dev Commander extension host engine version.
pub const CURRENT_ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Explicit capability permissions an extension can request in `dc-extension.json`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum ExtensionPermission {
    WorkspaceRead,
    WorkspaceWrite,
    SpawnLanguageServer,
    McpServer,
    WebviewPanel,
    Network,
    Clipboard,
    SettingsWrite,
    ProcessSpawn,
    DebugAdapter,
    TestRunner,
    AcpAgent,
    WasmExecution,
    ChatProvider,
    EditorIntelligence,
}

/// Origin category of a discovered extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ExtensionSource {
    BuiltIn,
    Global,
    Workspace,
    LocalDev,
}

/// Severity of a manifest or contribution validation issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ValidationSeverity {
    Error,
    Warning,
}

/// Diagnostic emitted when validating an extension manifest, permissions, or contributions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionValidationIssue {
    pub extension_id: String,
    pub severity: ValidationSeverity,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub field: Option<String>,
}

/// Host engine compatibility declaration in `dc-extension.toml` / `dc-extension.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionEngines {
    pub dev_commander: String,
}

impl Default for ExtensionEngines {
    fn default() -> Self {
        Self {
            dev_commander: ">=0.1.0".to_string(),
        }
    }
}

/// IDE UI theme or editor color scheme contribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ThemeContribution {
    pub id: String,
    pub label: String,
    pub mode: ThemeMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Custom SVG icon theme pack contribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IconThemeContribution {
    pub id: String,
    pub label: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Individual shortcut binding declared inside a keymap contribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KeymapBindingContribution {
    pub action_id: String,
    pub shortcut: String,
    #[serde(default = "default_when_global")]
    pub when: String,
}

fn default_when_global() -> String {
    "global".to_string()
}

/// Additional keymap profile or shortcut override pack contribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KeymapContribution {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub extends: Option<String>,
    #[serde(default)]
    pub bindings: Vec<KeymapBindingContribution>,
}

/// Language-specific code snippet, live template, or postfix rule contribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SnippetContribution {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_wildcard_language")]
    pub language: String,
    pub prefix: String,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub is_postfix: bool,
    #[serde(default)]
    pub reformat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
}

fn default_wildcard_language() -> String {
    "*".to_string()
}

/// Auto-closing bracket/quote delimiter pair for a language definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AutoClosingPair {
    pub open: String,
    pub close: String,
}

/// Custom programming language definition (extensions, comments, pairs, grammar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageContribution {
    pub id: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line_comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub block_comment: Option<[String; 2]>,
    #[serde(default)]
    pub auto_closing_pairs: Vec<AutoClosingPair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub grammar_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub grammar_format: Option<String>,
}

/// Declarative LSP server launch definition for additional languages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageServerContribution {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub languages: Vec<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub initialization_options: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub download: Option<BinaryDownloadSpec>,
}

/// Preconfigured MCP tool server contribution for `dc-ai`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerContribution {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default)]
    pub expose_ide_context_opt_in: bool,
}

/// Declarative IDE command action registered in the central action catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CommandContribution {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub default_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub when: Option<String>,
}

/// Tool-window stripe location for a contributed declarative panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum PanelLocation {
    Left,
    #[default]
    Right,
    Bottom,
}

/// Sandboxed declarative tool-window / webview panel contribution with explicit CSP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PanelContribution {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub icon: Option<String>,
    #[serde(default)]
    pub location: PanelLocation,
    pub entry_html: String,
    pub csp: String,
}

/// All declarative contribution points supported by `dc-extension.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtensionContributes {
    pub themes: Vec<ThemeContribution>,
    pub icon_themes: Vec<IconThemeContribution>,
    pub keymaps: Vec<KeymapContribution>,
    pub snippets: Vec<SnippetContribution>,
    pub live_templates: Vec<SnippetContribution>,
    pub languages: Vec<LanguageContribution>,
    pub language_packs: Vec<ExtensionLanguagePackContribution>,
    pub language_servers: Vec<LanguageServerContribution>,
    pub debug_adapters: Vec<DebugAdapterContribution>,
    pub test_runners: Vec<LanguagePackTestRunnerSpec>,
    pub mcp_servers: Vec<McpServerContribution>,
    pub acp_agents: Vec<AcpAgentContribution>,
    pub commands: Vec<CommandContribution>,
    pub panels: Vec<PanelContribution>,
    pub chat_slash_commands: Vec<ChatSlashCommandContribution>,
    pub chat_context_providers: Vec<ChatContextProviderContribution>,
}

/// Versioned declarative & programmatic extension manifest (`dc-extension.toml` / `dc-extension.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub readme_path: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    pub engines: ExtensionEngines,
    #[serde(default)]
    pub activation_events: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<ExtensionPermission>,
    #[serde(default)]
    pub allowed_network_hosts: Vec<String>,
    #[serde(default)]
    pub allowed_processes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub wasm: Option<WasmExtensionSpec>,
    #[serde(default)]
    pub contributes: ExtensionContributes,
}

/// Loaded extension record combining its manifest, source, enable state, README, and diagnostics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledExtension {
    pub manifest: ExtensionManifest,
    pub source: ExtensionSource,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub install_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub readme_markdown: Option<String>,
    #[serde(default)]
    pub issues: Vec<ExtensionValidationIssue>,
    pub valid: bool,
}

/// Profile-aware persisted extension registry state (`extensions-state.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtensionRegistryState {
    pub schema_version: u32,
    pub active_profile_id: String,
    /// Map of `profileId` -> sorted list of disabled extension IDs.
    pub disabled_by_profile: BTreeMap<String, Vec<String>>,
    /// Map of `profileId` -> sorted list of explicitly enabled extension IDs.
    pub enabled_by_profile: BTreeMap<String, Vec<String>>,
    /// Map of canonical workspace root path -> sorted list of extension IDs disabled for that project.
    #[serde(default)]
    pub disabled_by_workspace: BTreeMap<String, Vec<String>>,
    /// Optional local developer extension directories registered for hot-reload.
    pub local_dev_paths: Vec<String>,
}

impl Default for ExtensionRegistryState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            active_profile_id: DEFAULT_PROFILE_ID.to_string(),
            disabled_by_profile: BTreeMap::new(),
            enabled_by_profile: BTreeMap::new(),
            disabled_by_workspace: BTreeMap::new(),
            local_dev_paths: Vec::new(),
        }
    }
}

/// Aggregated contributions from all valid and enabled extensions for a given IDE profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveContributions {
    pub profile_id: String,
    pub active_extension_ids: Vec<String>,
    pub themes: Vec<ThemeContribution>,
    pub icon_themes: Vec<IconThemeContribution>,
    pub keymaps: Vec<KeymapContribution>,
    pub snippets: Vec<SnippetContribution>,
    pub live_templates: Vec<SnippetContribution>,
    pub languages: Vec<LanguageContribution>,
    pub language_servers: Vec<LanguageServerContribution>,
    pub mcp_servers: Vec<McpServerContribution>,
    pub commands: Vec<CommandContribution>,
    pub panels: Vec<PanelContribution>,
}

/// Source IDE recognized by the migration assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportSourceIde {
    VsCode,
    WebStorm,
}

/// Category of an importable configuration asset found during migration preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportItemKind {
    VscodeTheme,
    VscodeSnippets,
    VscodeKeybindings,
    VscodeLaunch,
    VscodeTasks,
    WebstormLiveTemplates,
}

/// Preview entry shown in the migration wizard before the user confirms import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewItem {
    pub id: String,
    pub source_ide: ImportSourceIde,
    pub kind: ImportItemKind,
    pub label: String,
    pub source_path: String,
    pub item_count: usize,
    pub selected: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Result of a single WCAG 2.1 contrast ratio check between two theme tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeContrastCheck {
    pub pair_label: String,
    pub foreground_token: String,
    pub background_token: String,
    pub foreground: String,
    pub background: String,
    pub ratio: f64,
    pub min_required: f64,
    pub passes_wcag_aa: bool,
}

/// Dev Commander CSS custom property tokens converted from a VS Code color theme JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedThemeTokens {
    pub id: String,
    pub name: String,
    pub mode: ThemeMode,
    pub ui_tokens: BTreeMap<String, String>,
    pub editor_tokens: BTreeMap<String, String>,
    pub syntax_tokens: BTreeMap<String, String>,
    pub all_tokens: BTreeMap<String, String>,
    pub contrast_checks: Vec<ThemeContrastCheck>,
    pub wcag_aa_warnings: Vec<String>,
    pub unmapped_keys: Vec<String>,
}

impl ImportedThemeTokens {
    /// Converts the imported theme tokens into a declarative `ThemeContribution`.
    pub fn to_contribution(&self) -> ThemeContribution {
        ThemeContribution {
            id: self.id.clone(),
            label: self.name.clone(),
            mode: self.mode,
            path: None,
            tokens: self.all_tokens.clone(),
            description: Some(format!("Imported from VS Code theme '{}'", self.name)),
        }
    }
}

/// Normalized code snippet or live template imported from VS Code or WebStorm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedSnippet {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub language: String,
    pub body: Vec<String>,
    pub description: String,
    pub source_ide: ImportSourceIde,
    pub reformat: bool,
    pub placeholders: Vec<String>,
}

impl ImportedSnippet {
    /// Converts the imported snippet into a declarative `SnippetContribution`.
    pub fn to_contribution(&self) -> SnippetContribution {
        SnippetContribution {
            id: self.id.clone(),
            language: self.language.clone(),
            prefix: self.prefix.clone(),
            body: self.body.clone(),
            description: self.description.clone(),
            is_postfix: false,
            reformat: self.reformat,
            path: None,
        }
    }
}

/// Normalized keybinding imported from VS Code `keybindings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedKeybinding {
    pub source_command: String,
    pub action_id: String,
    pub raw_key: String,
    pub shortcut: String,
    pub when: String,
    pub is_removal: bool,
    pub mapped: bool,
}

/// Result of importing a VS Code `keybindings.json` file including conflict detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeybindingImportResult {
    pub bindings: Vec<ImportedKeybinding>,
    pub conflicts: Vec<KeymapConflict>,
    pub warnings: Vec<String>,
}

/// Launch configuration imported from `.vscode/launch.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedLaunchConfig {
    pub name: String,
    pub request: String,
    pub adapter_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_launch_task: Option<String>,
}

/// Workspace task definition imported from `.vscode/tasks.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedTaskConfig {
    pub label: String,
    pub task_type: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub is_background: bool,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub problem_matcher: Vec<String>,
}

/// Aggregated summary returned after executing a migration import from a user-selected directory.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationImportReport {
    pub source_dir: String,
    pub preview_items: Vec<ImportPreviewItem>,
    pub themes: Vec<ImportedThemeTokens>,
    pub snippets: Vec<ImportedSnippet>,
    pub keybindings: Vec<ImportedKeybinding>,
    pub keybinding_conflicts: Vec<KeymapConflict>,
    pub launch_configs: Vec<ImportedLaunchConfig>,
    pub task_configs: Vec<ImportedTaskConfig>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}
