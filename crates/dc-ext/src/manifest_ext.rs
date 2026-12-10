//! Unified extension manifest v2 contribution structs, WASM Component Model specs,
//! runtime host DTOs, static registry models, and VSIX compatibility audit DTOs (`crates/dc-ext`).

use crate::models::{
    ExtensionManifest, ExtensionPermission, ExtensionValidationIssue, InstalledExtension,
    ValidationSeverity,
};
use crate::net_security::is_valid_declared_network_host;
use crate::process_sandbox::validate_extension_process_program;
use dc_editor_core::{
    LanguageEditorConfig, LanguageFileAssociations, LanguageGrammarSpec, LanguageQueryPaths,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Preferred TOML manifest file name inside each extension directory.
pub const EXTENSION_TOML_MANIFEST_FILE_NAME: &str = "dc-extension.toml";

/// Default WIT world targeted by Dev Commander API v1 WASM Component extensions.
pub const DEFAULT_WIT_WORLD_V1: &str = "dev-commander:extension/extension@1.0.0";

/// Platform-specific binary artifact download entry with mandatory SHA-256 checksum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PlatformBinaryArtifact {
    /// Target triple or platform key (e.g. `macos-aarch64`, `macos-x86_64`, `linux-x86_64`, `windows-x86_64`).
    pub platform: String,
    pub url: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub binary_name: Option<String>,
}

/// Declarative SHA-256-verified binary download specification for an LSP server or DAP adapter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BinaryDownloadSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub binary_name: Option<String>,
    #[serde(default)]
    pub allowed_redirect_hosts: Vec<String>,
    #[serde(default)]
    pub platforms: Vec<PlatformBinaryArtifact>,
}

/// WebAssembly Component Model extension runtime specification inside `dc-extension.toml`/`.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WasmExtensionSpec {
    /// Relative path to the compiled `.wasm` Component Model binary.
    pub entry: String,
    /// WIT world name (defaults to `dev-commander:extension/extension@1.0.0`).
    #[serde(default = "default_wit_world")]
    pub wit_world: String,
    /// Optional pinned 64-char hex SHA-256 checksum of the `.wasm` binary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sha256: Option<String>,
    /// Optional requested fuel budget per invocation (clamped to host safety ceiling).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number | null")]
    pub max_fuel: Option<u64>,
    /// Optional requested linear memory limit in MiB (clamped to host ceiling).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub max_memory_mb: Option<u32>,
    /// Optional wall-clock execution limit in milliseconds (clamped to host ceiling).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number | null")]
    pub max_execution_ms: Option<u64>,
}

fn default_wit_world() -> String {
    DEFAULT_WIT_WORLD_V1.to_string()
}

/// Declarative Tree-sitter WASM language pack bundled inside a unified `dc-extension.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionLanguagePackContribution {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub file_associations: LanguageFileAssociations,
    pub grammar: LanguageGrammarSpec,
    #[serde(default)]
    pub queries: LanguageQueryPaths,
    #[serde(default)]
    pub editor_config: LanguageEditorConfig,
    #[serde(default)]
    pub lsp_server_ids: Vec<String>,
}

/// Declarative DAP debug adapter contribution (Prompt 020 extension point).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugAdapterContribution {
    pub id: String,
    pub label: String,
    pub adapter_type: String,
    #[serde(default)]
    pub languages: Vec<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub download: Option<BinaryDownloadSpec>,
}

/// Declarative ACP external agent contribution (Prompt 013 extension point).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgentContribution {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub auth_hint: Option<String>,
}

/// Declarative AI Chat slash command registered by an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatSlashCommandContribution {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub argument_hint: Option<String>,
}

/// Declarative AI Chat context provider registered by an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatContextProviderContribution {
    pub id: String,
    pub label: String,
    pub description: String,
}

// ---------------------------------------------------------------------------
// Live WASM Extension Host DTOs (ts-rs IPC contract)
// ---------------------------------------------------------------------------

/// 1-based line and column coordinate used by extension diagnostics, edits, and hover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPositionDto {
    pub line: u32,
    pub column: u32,
}

/// Text range in an editor document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionTextRangeDto {
    pub start: ExtensionPositionDto,
    pub end: ExtensionPositionDto,
}

/// Document text edit proposed by a WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionTextEditDto {
    pub file_path: String,
    pub range: ExtensionTextRangeDto,
    pub new_text: String,
}

/// Document snapshot passed from the IDE into WASM extension providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDocumentSnapshot {
    pub file_path: String,
    pub language_id: String,
    pub text: String,
}

/// Command registered live by a WASM extension (appears in Command Palette).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRuntimeCommandDto {
    pub extension_id: String,
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub category: Option<String>,
}

/// Live status bar item contributed by a WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionStatusBarItemDto {
    pub extension_id: String,
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command_id: Option<String>,
}

/// Notification emitted by a WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionNotificationDto {
    pub extension_id: String,
    pub level: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
}

/// Diagnostic produced by a WASM extension (routed into Problems panel & editor gutter).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDiagnosticDto {
    pub extension_id: String,
    pub file_path: String,
    pub range: ExtensionTextRangeDto,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub code: Option<String>,
    pub source: String,
    pub message: String,
}

/// Completion item returned by a WASM extension completion provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCompletionDto {
    pub extension_id: String,
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub documentation: Option<String>,
    pub insert_text: String,
}

/// Hover card returned by a WASM extension hover provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionHoverDto {
    pub extension_id: String,
    pub contents_markdown: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub range: Option<ExtensionTextRangeDto>,
}

/// Code action returned by a WASM extension code-action provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCodeActionDto {
    pub extension_id: String,
    pub title: String,
    pub kind: String,
    pub is_preferred: bool,
    pub edits: Vec<ExtensionTextEditDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command_id: Option<String>,
}

/// Server launch configuration registered dynamically by a WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionServerConfigDto {
    pub extension_id: String,
    pub id: String,
    pub kind: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sha256: Option<String>,
}

/// Live chat slash command contributed by a WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionChatSlashCommandDto {
    pub extension_id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub argument_hint: Option<String>,
}

/// Live chat context provider contributed by a WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionChatContextProviderDto {
    pub extension_id: String,
    pub id: String,
    pub label: String,
    pub description: String,
}

/// Response returned when executing an extension chat slash command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionChatResponseDto {
    pub extension_id: String,
    pub markdown: String,
    pub proposed_edits: Vec<ExtensionTextEditDto>,
}

/// Runtime lifecycle status of an individual loaded WASM extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRuntimeStatusDto {
    pub extension_id: String,
    pub version: String,
    pub active: bool,
    pub activation_events: Vec<String>,
    #[ts(type = "number")]
    pub fuel_consumed_total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_error: Option<String>,
}

/// Complete observable state snapshot of the productive WASM Component Model host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionHostSnapshot {
    pub restricted_mode: bool,
    #[serde(default)]
    pub has_installed_wasm_extensions: bool,
    #[serde(default)]
    pub disabled_for_active_workspace: Vec<String>,
    pub loaded_extensions: Vec<ExtensionRuntimeStatusDto>,
    pub commands: Vec<ExtensionRuntimeCommandDto>,
    pub status_bar_items: Vec<ExtensionStatusBarItemDto>,
    pub notifications: Vec<ExtensionNotificationDto>,
    pub diagnostics: Vec<ExtensionDiagnosticDto>,
    pub server_configs: Vec<ExtensionServerConfigDto>,
    pub chat_slash_commands: Vec<ExtensionChatSlashCommandDto>,
    pub chat_context_providers: Vec<ExtensionChatContextProviderDto>,
    pub logs: Vec<String>,
}

/// Result returned when executing a registered WASM extension command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommandExecutionResult {
    pub extension_id: String,
    pub command_id: String,
    pub ok: bool,
    pub message: String,
    pub proposed_edits: Vec<ExtensionTextEditDto>,
    pub notifications: Vec<ExtensionNotificationDto>,
    pub status_bar_items: Vec<ExtensionStatusBarItemDto>,
    pub diagnostics: Vec<ExtensionDiagnosticDto>,
}

/// Result of downloading and SHA-256 verifying a server/adapter binary for an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionBinaryDownloadResult {
    pub extension_id: String,
    pub server_id: String,
    pub binary_path: String,
    pub sha256: String,
    pub bytes_downloaded: usize,
}

/// Honest compatibility breakdown for an Open VSX `.vsix` package showing which declarative
/// contributions are adopted and which JS/TS code portions are NOT executed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct VsixCompatibilityReport {
    pub package_id: String,
    pub has_unexecuted_code: bool,
    pub adopted_declarative: Vec<String>,
    pub ignored_code_parts: Vec<String>,
    pub summary: String,
}

/// Result returned by the unified installation pipeline (`dc-extension.toml`/`.json` or `.dc-ext`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedExtensionInstallResult {
    pub extension: InstalledExtension,
    pub sha256: String,
    pub approved_permissions: Vec<ExtensionPermission>,
    pub installed_language_pack_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub vsix_report: Option<VsixCompatibilityReport>,
}

pub(crate) fn is_valid_sha256_hex(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn validate_server_command_issue(
    ext_id: &str,
    field: &str,
    item_id: &str,
    command: &str,
    issues: &mut Vec<ExtensionValidationIssue>,
) {
    if command.trim().is_empty() {
        return;
    }
    if let Err(err) = validate_extension_process_program(command) {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.to_string(),
            severity: ValidationSeverity::Error,
            code: "unsafeProcessProgram".to_string(),
            message: format!(
                "Contribution '{item_id}' uses unsafe command '{command}': {}",
                err.message
            ),
            field: Some(field.to_string()),
        });
    }
}

pub(crate) fn validate_binary_download_spec(
    ext_id: &str,
    field: &str,
    item_id: &str,
    dl: &BinaryDownloadSpec,
    issues: &mut Vec<ExtensionValidationIssue>,
) {
    let check_entry = |url: &str, sha: &str, issues: &mut Vec<ExtensionValidationIssue>| {
        if !url.trim().starts_with("https://") {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafeDownloadUrl".to_string(),
                message: format!(
                    "Binary download URL for '{item_id}' must use https:// (got '{url}')"
                ),
                field: Some(field.to_string()),
            });
        }
        if !is_valid_sha256_hex(sha) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidSha256".to_string(),
                message: format!(
                    "Binary download for '{item_id}' requires a 64-character hex SHA-256 checksum"
                ),
                field: Some(field.to_string()),
            });
        }
    };

    if let Some(ref url) = dl.url {
        let sha = dl.sha256.as_deref().unwrap_or("");
        check_entry(url, sha, issues);
    }
    for plat in &dl.platforms {
        check_entry(&plat.url, &plat.sha256, issues);
    }
    if let Some(ref bin) = dl.binary_name
        && !bin.trim().is_empty()
        && let Err(err) = validate_extension_process_program(bin)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.to_string(),
            severity: ValidationSeverity::Error,
            code: "unsafeProcessProgram".to_string(),
            message: format!(
                "Binary download binaryName '{bin}' for '{item_id}' is unsafe: {}",
                err.message
            ),
            field: Some(field.to_string()),
        });
    }
    for host in &dl.allowed_redirect_hosts {
        if !is_valid_declared_network_host(host) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidNetworkHost".to_string(),
                message: format!(
                    "Binary download allowedRedirectHosts entry '{host}' for '{item_id}' must be a valid bare hostname"
                ),
                field: Some(field.to_string()),
            });
        }
    }
}

/// Returns true if an extension manifest declares executable code, external servers/adapters,
/// or process-spawning capabilities that MUST stay disabled in Restricted Mode.
pub fn manifest_requires_workspace_trust(manifest: &ExtensionManifest) -> bool {
    if manifest.wasm.is_some()
        || !manifest.contributes.language_servers.is_empty()
        || !manifest.contributes.debug_adapters.is_empty()
        || !manifest.contributes.mcp_servers.is_empty()
        || !manifest.contributes.acp_agents.is_empty()
        || !manifest.contributes.test_runners.is_empty()
    {
        return true;
    }
    manifest.permissions.iter().any(|p| {
        matches!(
            p,
            ExtensionPermission::WasmExecution
                | ExtensionPermission::SpawnLanguageServer
                | ExtensionPermission::DebugAdapter
                | ExtensionPermission::McpServer
                | ExtensionPermission::AcpAgent
                | ExtensionPermission::TestRunner
                | ExtensionPermission::ProcessSpawn
        )
    })
}
