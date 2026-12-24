pub mod app_info;
pub mod bookmarks;
pub mod cli;
pub mod clone_authorization;
pub mod crash_reports;
pub mod diagnostics;
pub mod editor_tabs;
pub mod editorconfig;
pub mod error;
pub mod external_terminal;
pub mod fs;
pub mod fs_ops;
pub mod fs_watch;
pub mod ignore_files;
pub mod keymap;
pub mod layout;
pub mod local_history;
pub mod packages;
pub mod paths;
pub mod profiles;
pub mod recovery;
pub mod refactor;
pub mod remote_trust;
pub mod scratches;
pub mod search;
pub mod secret_store;
pub mod security;
pub mod settings;
pub mod settings_sync;
pub mod settings_sync_backends;
pub mod settings_sync_fs;
pub mod settings_sync_secrets;
pub mod tasks;
pub mod theme;
pub mod theme_studio;
pub mod todos;
pub mod updater;
pub mod user_themes;
pub mod workspace;
pub mod workspace_multi;

pub use app_info::{AppInfo, current_app_info};
pub use bookmarks::{BOOKMARKS_FILE_NAME, BookmarkEntry, BookmarkStore};
pub use cli::{
    CliExtSubcommand, CliFileTarget, CliLaunchAction, ParsedCliInvocation, parse_cli_args,
    parse_cli_args_strict, parse_file_location,
};
pub use clone_authorization::{
    CLONE_DESTINATIONS_FILE_NAME, CloneDestinationGrants, CloneSessionGrants,
    authorize_clone_parent, is_clone_parent_authorized, is_too_broad_for_clone_grant,
    list_clone_parents, load_clone_destination_grants, normalize_clone_grant_path,
    revoke_clone_parent,
};
pub use crash_reports::{
    CRASH_EXPORTS_DIR_NAME, CRASH_REPORTS_DIR_NAME, CrashReportExportResult, CrashReportPreview,
    CrashReportRecord, CrashReportSource, CrashReportStore, CrashReportSubmitResult,
    CrashReportSummary, MAX_CRASH_REPORTS, MAX_SINGLE_REPORT_BYTES, ScrubResult, WebViewCrashInput,
    is_public_routable_ip, scrub_crash_text, scrub_crash_text_with_context,
    submit_scrubbed_crash_report, validate_crash_submit_endpoint,
};
pub use diagnostics::{
    DiagnosticsBundleReport, LogEntry, LogLevel, ProcessResourceSnapshot, RotatingLogger,
    collect_process_snapshots, export_sanitized_diagnostics_bundle,
    parse_powershell_process_snapshots, parse_ps_process_snapshots,
    parse_ps_process_tree_snapshots, parse_tasklist_process_snapshots, read_log_entries,
};
pub use editor_tabs::{
    CopyReferenceFormat, CopyReferenceOption, EDITOR_TABS_SETTINGS_FILE_NAME, EditorTabsSettings,
    FILE_TYPE_OVERRIDES_FILE_NAME, FileTypeOverrides, TabActivationPolicy, TabCloseButtonPosition,
    TabClosingPolicy, TabPosition, build_copy_path_references, load_editor_tabs_settings,
    load_file_type_overrides, revert_file_type_override, save_editor_tabs_settings,
    set_file_type_override,
};
pub use editorconfig::{
    EDITORCONFIG_FILE_NAME, EditorConfigProps, matches_editorconfig_glob, resolve_editorconfig,
    resolve_editorconfig_confined,
};
pub use error::{DcError, DcErrorCode, DcResult};
pub use external_terminal::{
    EXTERNAL_TERMINAL_CONFIG_FILE_NAME, ExternalTerminalCommandSpec, ExternalTerminalConfig,
    ExternalTerminalProfile, build_external_terminal_command, detect_external_terminals,
    load_external_terminal_config, reset_default_terminal_dir, resolve_external_terminal_launch,
    save_external_terminal_config, set_default_terminal_dir, spawn_external_terminal,
};
pub use fs::{
    DirEntry, FilePreview, MAX_IMAGE_VIEWER_BYTES, MAX_PREVIEW_IMAGE_BYTES, PreviewImage,
    RASTER_IMAGE_EXTENSIONS, UNSUPPORTED_BINARY_EXTENSIONS, atomic_write_bytes, atomic_write_json,
    atomic_write_with, default_config_dir, format_byte_size, is_raster_image_path,
    is_unsupported_binary_path, read_directory, read_image_file, read_json_optional,
    read_preview_image, read_text_preview, resolve_confined_path, resolve_confined_relative_path,
    sniff_is_binary_bytes, sniff_is_binary_file,
};
pub use fs_ops::{
    DeleteResult, FileKind, FsChangeEvent, FsChangeKind, IGNORED_WATCH_DIRS, ProjectTreeNode,
    classify_file_kind, copy_entry, copy_path_reference, create_directory, create_file,
    delete_entry, is_ignored_watch_dir_name, is_ignored_watch_path, move_entry,
    read_directory_tree_node, rename_entry,
};
pub use fs_watch::WorkspaceWatcher;
pub use ignore_files::{
    IgnoreFileKind, IgnoreFileStatus, IgnoreMatchState, add_to_ignore_file, inspect_ignore_status,
    remove_or_unignore,
};
pub use keymap::{
    ConflictKind, KeyBindingEntry, KeymapConfig, KeymapConflict, KeymapProfileId,
    detect_keymap_conflicts, detect_keymap_conflicts_for_os, load_keymap_config, normalize_chord,
    save_keymap_config,
};
pub use layout::{
    BottomDockState, MarkdownViewMode, ProjectSession, SideDockState, SideToolPlacement,
    SplitDirection, SplitPaneNode, WORKSPACE_LAYOUT_FILE_NAME, WorkbenchSession, WorkspaceLayout,
    close_pane, load_workspace_layout, save_workspace_layout, split_pane,
};
pub use local_history::{HistoryAction, HistorySnapshot, LocalHistoryStore};
pub use packages::{
    FrameworkGeneratorKind, FrameworkKind, GeneratedFile, PackageManagerKind, PackageScript,
    RUN_CONFIGS_FILE_NAME, RunConfigKind, RunConfiguration, WorkspacePackageInfo,
    WorkspacePackagesReport, detect_package_manager, extract_script_line_numbers,
    find_linked_files, generate_framework_files, load_run_configurations, save_run_configurations,
    scan_workspace_packages, write_generated_files,
};
pub use paths::canonicalize;
pub use profiles::{
    IdeProfile, NamedLayoutPreset, PROFILES_FILE_NAME, ProfileStoreState, SETTINGS_ARCHIVE_VERSION,
    SettingsArchive, SettingsImportPreview, assign_project_profile, builtin_ide_profiles,
    builtin_layout_presets, delete_ide_profile, delete_layout_preset, export_settings_archive,
    export_settings_archive_json, import_settings_archive_json, load_profile_store,
    preview_import_settings_archive, restore_default_settings, save_named_layout_preset,
    save_profile_store, switch_ide_profile, switch_layout_preset, upsert_ide_profile,
};
pub use recovery::{
    BackupGenerationEntry, HotExitMode, RecoveryBufferEntry, RecoveryJournal, RecoverySessionState,
    is_process_alive,
};
pub use refactor::{
    ImportUpdateEdit, SafeDeleteReport, SafeDeleteUsage, SafeMovePreview, apply_safe_move_file,
    check_safe_delete, preview_safe_move_file,
};
pub use remote_trust::{
    REMOTE_TRUST_SCHEME_PREFIX, build_remote_trust_uri, is_remote_trust_uri,
    normalize_remote_trust_uri, remote_trust_uri_is_same_or_descendant,
};
pub use scratches::{
    SCRATCHES_DIR_NAME, ScratchFileEntry, create_scratch_file, delete_scratch_file, list_scratches,
    read_scratch_file, save_scratch_file, scratches_dir,
};
pub use search::{
    ReplacePreviewItem, ReplaceSummary, SearchScope, WorkspaceFileEntry, WorkspaceSearchHit,
    WorkspaceSearchOptions, WorkspaceSearchStats, list_workspace_files, preview_replace_in_files,
    replace_in_files, search_workspace,
};
pub use secret_store::{
    FileTestSecretStore, InMemoryKeyringStore, OsKeyringConfig, SecretStore, ServiceKeyringStore,
    build_macos_security_add_stdin, encode_hex_lower, validate_keyring_account,
    validate_secret_value,
};
pub use security::{
    DependencyAuditReport, DependencyVulnerability, SecretFinding, TrustCapability, TrustDecision,
    TrustPromptState, VulnerabilitySeverity, WORKSPACE_TRUST_FILE_NAME, WorkspaceTrustState,
    app_trust_config_dir, canonical_display_path, is_capability_allowed, is_path_trusted,
    is_workspace_capability_allowed, load_workspace_trust, normalize_trust_path_str,
    parse_cargo_audit_json, parse_npm_audit_json, parse_pnpm_audit_json, redact_secrets_in_text,
    require_trusted_workspace, require_trusted_workspace_in, revoke_trust, run_dependency_audit,
    save_workspace_trust, scan_text_for_secrets, trust_folder, workspace_trust_decision,
    workspace_trust_prompt_state,
};
pub use settings::{
    AppearanceSettings, CODE_COMPLETION_SETTINGS_FILE_NAME, CodeCompletionSettings,
    JavaLanguageSettings, PythonLanguageSettings, VALID_LOCALE_PREFERENCES, detect_system_locale,
    load_appearance_settings, load_code_completion_settings, normalize_locale_tag,
    resolve_effective_locale, save_appearance_settings, save_code_completion_settings,
};
pub use settings_sync::{
    SETTINGS_SYNC_BASE_FILE, SETTINGS_SYNC_CONFIG_FILE, SETTINGS_SYNC_GIT_DIR,
    SYNC_PROFILE_FILE_NAME, SYNC_PROFILE_SCHEMA_VERSION, SettingsSyncConfig, SyncBackendMode,
    SyncConflictPayload, SyncConflictResolution, SyncExportResult, SyncImportPreview,
    SyncImportResult, SyncOutcomeStatus, SyncProfileBundle, SyncRunOutcome, SyncedAiProviderEntry,
    SyncedExtensionsSnapshot, SyncedSnippetEntry, build_sync_profile_bundle,
    export_sync_profile_bundle, export_sync_profile_to_file, import_sync_profile_from_file,
    import_sync_profile_json, load_settings_sync_config, preview_sync_profile_import,
    save_settings_sync_config, validate_sync_git_branch, validate_sync_git_remote,
};
pub use settings_sync_backends::{resolve_sync_conflict, sync_settings_now};
pub use settings_sync_secrets::{
    SyncSecretStripReport, assert_no_secrets_in_serialized_json, atomic_write_no_symlink,
    is_safe_https_or_loopback_url, is_secret_key_name, looks_like_secret_value,
    read_regular_file_bounded, strip_secrets_from_json, validate_sync_target_path,
};
pub use tasks::{
    ListeningPortInfo, WorkspaceTask, detect_listening_ports, load_workspace_tasks,
    parse_lsof_listening_ports, parse_netstat_listening_ports, parse_powershell_listening_ports,
    parse_ss_listening_ports, parse_tasks_jsonc, strip_jsonc,
};
pub use theme::{
    ThemeDescriptor, ThemeMode, builtin_themes, contrast_ratio, find_theme, parse_hex_color,
    relative_luminance,
};
pub use todos::{DEFAULT_TODO_TAGS, TodoEntry, scan_workspace_todos};
pub use updater::{
    BETA_UPDATER_ENDPOINT, DEFAULT_UPDATER_PUBKEY, ENTERPRISE_POLICY_FILE_NAME,
    ENV_DISABLE_AUTO_UPDATER, MAX_MANIFEST_BYTES, MAX_UPDATE_ARTIFACT_BYTES,
    RELEASE_SETTINGS_FILE_NAME, ReleaseSettings, ReleaseStatusSnapshot, STABLE_UPDATER_ENDPOINT,
    UnsavedRestartMode, UpdateChannel, UpdateCheckOutcome, UpdateCheckStatus, UpdateInstallOutcome,
    UpdateInstallRequest, UpdateStageResult, UpdaterManifest, UpdaterPlatformEntry,
    UpdaterPolicySource, UpdaterPolicyStatus, VerifiedUpdateArtifact,
    check_for_update_with_options, current_updater_target, decode_minisign_public_key,
    download_and_verify_update_artifact, evaluate_updater_policy, evaluate_updater_policy_async,
    evaluate_updater_policy_with_env, is_newer_version, load_release_settings,
    save_release_settings, validate_updater_url, verify_minisign_signature,
};
pub use user_themes::{
    MAX_THEME_NAME_CHARS, MAX_THEME_TOKENS, MAX_USER_THEMES, UserTheme, UserThemeDraft,
    delete_user_theme, is_user_theme_id, load_user_themes, save_user_theme, theme_color_value_ok,
    theme_name_ok, theme_token_name_ok,
};
pub use workspace::{
    DirectoryMark, MAX_RECENT_PROJECTS, ProjectMetadata, WORKSPACE_FILE_NAME, WorkspaceState,
    attach_project, clear_recent_projects, close_all_projects, close_other_projects, close_project,
    derive_accent_color, derive_monogram, derive_project_id, load_workspace_state, mark_directory,
    open_project, prune_missing_recent_projects, remove_recent_project, rename_project,
    save_workspace_state,
};
pub use workspace_multi::{
    BuildSystemKind, DiscoveredBuildTarget, EnvDiffReport, EnvProfile, EnvVarEntry,
    MultiRootWorkspaceDoc, ResolvedSetting, SECURITY_SENSITIVE_SETTING_KEYS, SettingScope,
    WorkspaceFolderEntry, diff_env_against_example, discover_build_systems, discover_env_files,
    is_security_sensitive_setting_key, load_multi_root_workspace, parse_dotenv_file,
    resolve_layered_settings, save_multi_root_workspace,
};
