//! Extension platform, unified manifest registry (`dc-extension.toml` / `.json`),
//! Open VSX & static registries, VSIX compatibility auditor, and productive WebAssembly
//! Component Model (WIT v1) sandboxed extension host (`crates/dc-ext`).

pub mod archive_extract;
pub mod authoring;
pub mod fs_sandbox;
pub mod host;
pub mod host_manager;
pub mod importer;
pub mod language_packs;
pub mod manifest_ext;
pub mod manifest_io;
pub mod marketplace;
pub mod models;
pub mod net_security;
pub mod onboarding_importer;
mod onboarding_parsers;
mod onboarding_security;
pub mod open_vsx;
pub mod process_sandbox;
pub mod registry;
pub mod static_registry;
pub mod vsix_audit;
pub mod wasm_runtime;
pub mod wit_policy;
pub mod wit_runtime;

#[cfg(test)]
mod legacy_unit_tests;

pub use archive_extract::{
    BinaryArchiveKind, detect_binary_archive_kind, materialize_verified_binary,
};

pub use authoring::{
    ExtensionBuildReport, ExtensionPublishReport, ExtensionTestReport, WASM_COMPONENT_HEADER,
    WIT_V1_CONTRACT_SOURCE, build_extension_project, encode_wasm_component,
    publish_extension_to_registry, scaffold_wit_extension, test_extension_project,
};
pub use fs_sandbox::{
    ExtensionFsScope, ExtensionIgnoreRules, MAX_EXT_FS_READ_BYTES, MAX_EXT_FS_WRITE_BYTES,
    glob_match, is_protected_workspace_write_path, read_extension_fs_file,
    resolve_extension_fs_path, validate_extension_text_edit_path, write_extension_fs_file,
};
pub use host::{
    EXTENSION_ARCHIVE_FORMAT, EXTENSION_HOST_API_VERSION, EditorDecorationState, ExtensionOp,
    HostCapability, PackedExtensionArchive, RegisteredHostCommand, SandboxExecutionError,
    SandboxHostState, SandboxLimits, SandboxedExtensionHost, SandboxedExtensionPackage,
    StatusBarItemState, WASM_MAGIC_HEADER, WASM_MINIMAL_MODULE, pack_extension_manifest_archive,
    sample_wasm_extension_package, scaffold_extension_template,
};
pub use host_manager::{ExtensionHostManager, manifest_matches_activation};
pub use importer::{
    check_theme_tokens_contrast, import_vscode_keybindings_json, import_vscode_launch_json,
    import_vscode_snippets_json, import_vscode_tasks_json, import_vscode_theme_json,
    import_webstorm_live_templates_xml, normalize_hex_color, preview_vscode_migration,
    run_migration_import, strip_jsonc,
};
pub use language_packs::{
    InstalledLanguagePackResult, LANGUAGE_PACK_FALLBACK_MANIFEST_FILE, LANGUAGE_PACK_MANIFEST_FILE,
    LANGUAGE_PACKS_STATE_FILE, LanguagePacksStateFile, install_language_pack_extension,
    is_valid_language_pack_id, language_packs_root, language_packs_state_path,
    set_language_pack_enabled, sync_language_packs_into_registry,
    uninstall_language_pack_extension,
};
pub use manifest_ext::{
    AcpAgentContribution, BinaryDownloadSpec, ChatContextProviderContribution,
    ChatSlashCommandContribution, DEFAULT_WIT_WORLD_V1, DebugAdapterContribution,
    EXTENSION_TOML_MANIFEST_FILE_NAME, ExtensionBinaryDownloadResult,
    ExtensionChatContextProviderDto, ExtensionChatResponseDto, ExtensionChatSlashCommandDto,
    ExtensionCodeActionDto, ExtensionCommandExecutionResult, ExtensionCompletionDto,
    ExtensionDiagnosticDto, ExtensionDocumentSnapshot, ExtensionHostSnapshot, ExtensionHoverDto,
    ExtensionLanguagePackContribution, ExtensionNotificationDto, ExtensionPositionDto,
    ExtensionRuntimeCommandDto, ExtensionRuntimeStatusDto, ExtensionServerConfigDto,
    ExtensionStatusBarItemDto, ExtensionTextEditDto, ExtensionTextRangeDto, PlatformBinaryArtifact,
    UnifiedExtensionInstallResult, VsixCompatibilityReport, WasmExtensionSpec,
};
pub use manifest_io::{
    discover_extensions_unified, install_unified_extension, is_extension_enabled_for_workspace,
    load_unified_extension_from_dir, load_unified_manifest_from_dir,
    manifest_requires_workspace_trust, preview_unified_extension_source,
    set_extension_workspace_disabled, uninstall_unified_extension, validate_unified_manifest,
    workspace_disabled_extension_ids,
};
pub use marketplace::{
    InstallPackageRequest, InstalledPackageLock, MARKETPLACE_LOCK_FILE_NAME, MarketplaceCategory,
    MarketplaceClient, MarketplaceListing, MarketplaceSearchQuery, MarketplaceSearchResult,
    MarketplaceSortOrder, MarketplaceUpdateInfo, MarketplaceVersionRecord, RegistryKind,
    RegistrySourceConfig, WorkspaceRecommendations, compute_sha256_hex, is_elevated_permission,
    parse_workspace_recommendations, verify_package_sha256,
};
pub use models::{
    ActiveContributions, AutoClosingPair, CURRENT_ENGINE_VERSION, CommandContribution,
    DEFAULT_PROFILE_ID, EXTENSION_MANIFEST_FILE_NAME, EXTENSIONS_STATE_FILE_NAME,
    ExtensionContributes, ExtensionEngines, ExtensionManifest, ExtensionPermission,
    ExtensionRegistryState, ExtensionSource, ExtensionValidationIssue, IconThemeContribution,
    ImportItemKind, ImportPreviewItem, ImportSourceIde, ImportedKeybinding, ImportedLaunchConfig,
    ImportedSnippet, ImportedTaskConfig, ImportedThemeTokens, InstalledExtension,
    KeybindingImportResult, KeymapBindingContribution, KeymapContribution, LanguageContribution,
    LanguageServerContribution, McpServerContribution, MigrationImportReport, PanelContribution,
    PanelLocation, SnippetContribution, ThemeContrastCheck, ThemeContribution, ValidationSeverity,
};
pub use net_security::{
    ExtensionNetworkPolicy, GuardedHttpRequest, GuardedHttpResponse, MAX_EXT_BINARY_DOWNLOAD_BYTES,
    MAX_EXT_HTTP_BODY_BYTES, MAX_HTTP_REDIRECT_HOPS, download_verified_extension_binary,
    http_fetch_guarded, is_blocked_ssrf_ip, is_valid_declared_network_host, validate_and_pin_url,
};
pub use onboarding_importer::{
    DetectedExternalEditor, OnboardingImportApplyRequest, OnboardingImportApplyResult,
    OnboardingImportPreview, OnboardingMappedSettings, OnboardingMcpServerPreview,
    OnboardingPreviewItem, OnboardingRulePreview, OnboardingSkippedItem, OnboardingSourceEditor,
    apply_onboarding_editor_import, default_editor_config_dir, detect_installed_editors,
    is_known_editor_config_dir, map_external_theme_to_dc_theme, preview_onboarding_editor_import,
};
pub use open_vsx::{
    DEFAULT_OPEN_VSX_BASE_URL, InstalledVsixResult, MAX_VSIX_DOWNLOAD_BYTES,
    MAX_VSIX_EXTRACT_BYTES, MAX_VSIX_EXTRACT_FILES, OpenVsxClient, OpenVsxExtensionDetails,
    VsixInstallRequest, extract_vsix_safely, list_installed_marketplace_locks,
    pin_installed_marketplace_package, uninstall_marketplace_package,
};
pub use process_sandbox::{
    ExtensionProcessPolicy, GuardedProcessOutput, MAX_EXT_PROCESS_OUTPUT_BYTES,
    MAX_EXT_PROCESS_TIMEOUT_MS, run_extension_process_guarded, validate_extension_process_program,
};
pub use registry::{
    SAMPLE_LANGUAGE_PACK_ID, SemVer, builtin_extensions, collect_active_contributions,
    collect_active_contributions_for_profile, discover_extensions, install_extension_from_dir,
    is_extension_enabled, is_valid_extension_id, is_validation_passing, load_extension_from_dir,
    load_manifest_from_dir, load_registry_state, parse_semver, save_registry_state,
    set_extension_enabled, uninstall_extension, validate_manifest, validate_manifest_with_engine,
    version_satisfies_requirement,
};
pub use static_registry::{
    ExtensionRegistrySourceDto, REGISTRIES_CONFIG_FILE_NAME, STATIC_REGISTRY_INDEX_FILE_NAME,
    StaticRegistryIndex, StaticRegistryPackage, StaticRegistryRelease, default_registry_sources,
    fetch_static_registry_index, install_from_static_registry, load_registry_sources,
    parse_workspace_recommendations_unified, save_registry_sources,
};
pub use vsix_audit::{
    audit_extracted_vsix_dir, audit_package_json_str, audit_vsix_archive_bytes,
    resolve_installed_vsix_dir, write_declarative_bridge_for_vsix,
};
pub use wasm_runtime::{
    INFINITE_LOOP_WASM_BINARY, SAMPLE_TODO_LENS_WAT, execute_wasm_in_wasmi, run_wasm_security_probe,
};
pub use wit_runtime::{
    ComponentExecutionPolicy, ComponentInvocationEffects, DEFAULT_WASM_FUEL,
    DEFAULT_WASM_MEMORY_BYTES, DEFAULT_WASM_TIMEOUT_MS, MAX_WASM_FUEL, MAX_WASM_MEMORY_BYTES,
    MAX_WASM_TIMEOUT_MS, SharedComponentEngine, call_component_activate,
    call_component_analyze_document, call_component_chat_context,
    call_component_chat_slash_command, call_component_code_actions, call_component_completions,
    call_component_execute_command, call_component_hover,
};
