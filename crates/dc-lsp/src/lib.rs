//! Pure, Tauri-free Language Server Protocol orchestrator (`crates/dc-lsp`): JSON-RPC 2.0
//! framing (`protocol`), server discovery & pre-flight probing (`discovery`, `preflight`), and
//! async multi-server [`LspClient`] / [`LspOrchestrator`] (`client`).

pub mod angular_launch;
pub mod client;
pub mod custom;
pub mod discovery;
pub mod installer;
pub mod java_env;
pub mod position;
pub mod preflight;
pub mod protocol;
pub mod python_env;
pub mod registry;
pub mod semantic_tokens;
pub mod workspace_edit;

pub use client::{
    LocationQueryKind, LspClient, LspEvent, LspOrchestrator,
    build_workspace_configuration_response, build_workspace_configuration_response_full,
    build_workspace_configuration_response_with_python,
    build_workspace_configuration_response_with_trust, file_uri_to_path, path_to_file_uri,
    server_kind_for_language_id, server_kind_for_path,
};
pub use custom::{
    CustomLspConfigFile, CustomLspServerSpec, CustomLspServersSnapshot,
    PROJECT_CUSTOM_LSP_REL_PATH, PROJECT_LSP_APPROVALS_FILE, ProjectLspServerEntry,
    USER_CUSTOM_LSP_FILE, approve_project_lsp_server, compute_custom_server_spec_hash,
    effective_custom_servers_for_workspace, load_custom_servers_snapshot,
    load_project_custom_servers_confined, load_user_custom_servers, save_user_custom_servers,
    validate_custom_server_spec,
};
pub use discovery::{
    DetectedServer, DocumentServerPlan, RustRunnableKind, RustRunnableTarget,
    ServerDiscoverySource, detect_cargo_workspace_root, detect_language_servers,
    detect_language_servers_for_trust, detect_language_servers_for_trust_with_dir,
    detect_language_servers_with_env, detect_language_servers_with_env_and_trust,
    detect_project_root_for_file, extract_rust_runnable_targets, find_executable_in_path,
    server_kinds_for_language_id, server_kinds_for_path,
};
pub use installer::{
    LspServerInstaller, MAX_LSP_ARCHIVE_ENTRIES, MAX_LSP_DOWNLOAD_BYTES, MAX_LSP_EXTRACTED_BYTES,
};
pub use java_env::{
    JDTLS_INSTALL_HINT, JavaBuildTool, JavaEnvProbeConfig, JavaEnvironmentInfo, JdkInstallation,
    JdtlsInstallation, JdtlsLaunchMode, MIN_JDTLS_JAVA_MAJOR, build_jdtls_launch_command,
    clean_java_workspace_cache, compute_jdtls_data_dir, default_os_cache_dir,
    detect_java_build_tool, detect_java_environment, detect_java_environment_with_probe,
    java_lsp_settings_json, parse_java_major_version,
};
pub use position::{
    DocumentRopeStore, LspIncrementalChange, LspSyncMutation, PositionEncoding, WirePosition,
    WireRange, apply_editor_text_edits, apply_wire_change_to_rope, editor_pos_to_rope_char,
    editor_pos_to_wire, editor_range_to_wire, normalize_uri_key, rope_line_content_chars,
    wire_pos_to_editor, wire_pos_to_rope_char, wire_range_to_editor, wire_semantic_span_to_scalar,
};
pub use preflight::{
    DEFAULT_PREFLIGHT_TIMEOUT, PreFlightFailure, PreFlightFailureKind, PreFlightOutcome,
    RUST_ANALYZER_INSTALL_HINT, classify_probe_output, is_likely_rustup_shim_path,
    is_rustup_proxied_lsp_binary, probe_server_binary, probe_server_binary_with_timeout,
    requires_preflight_probe, verify_server_preflight,
};
pub use protocol::{
    CompletionItemKind, DiagnosticSeverity, FileChangeType, LspCallHierarchyCall,
    LspCallHierarchyItem, LspCallHierarchyResult, LspCodeAction, LspCodeLens, LspCompletionContext,
    LspCompletionItem, LspCompletionLabelDetails, LspCompletionList, LspCompletionTextEdit,
    LspDiagnostic, LspDocumentHighlight, LspDocumentHighlightKind, LspDocumentLink,
    LspDocumentSymbol, LspFileEvent, LspFoldingRange, LspFoldingRangeKind, LspHover, LspInlayHint,
    LspLinkedEditingRanges, LspLocation, LspParameterInfo, LspPosition, LspPrepareRenameResult,
    LspProgressStatus, LspPullDiagnosticsResult, LspRange, LspSelectionRange,
    LspServerCapabilitiesSummary, LspServerInstanceKey, LspServerKind, LspServerState,
    LspServerStatus, LspSignatureHelp, LspSignatureInfo, LspSymbolInformation, LspTextEdit,
    LspTypeHierarchyItem, LspTypeHierarchyResult, LspWorkspaceDiagnosticsResult, LspWorkspaceEdit,
    MAX_HEADER_LINE_BYTES, MAX_HEADERS_PER_MESSAGE, MAX_RPC_MESSAGE_BYTES,
    TextDocumentContentChange, completion_item_to_lsp_wire, completion_item_to_lsp_wire_with_ropes,
    diagnostic_to_lsp_wire, diagnostic_to_lsp_wire_with_ropes, encode_rpc_bytes,
    encode_rpc_message, parse_call_hierarchy_calls, parse_call_hierarchy_calls_with_ropes,
    parse_call_hierarchy_item, parse_call_hierarchy_item_with_ropes, parse_code_actions,
    parse_code_actions_with_ropes, parse_code_lenses, parse_code_lenses_with_ropes,
    parse_completion_item, parse_completion_item_with_ropes, parse_completion_list,
    parse_completion_list_with_ropes, parse_completion_response, parse_document_diagnostic_report,
    parse_document_highlights_with_ropes, parse_document_links_with_ropes, parse_document_symbols,
    parse_document_symbols_with_ropes, parse_folding_ranges, parse_hover_response,
    parse_hover_response_with_ropes, parse_inlay_hints, parse_inlay_hints_with_ropes,
    parse_linked_editing_ranges, parse_linked_editing_ranges_with_ropes, parse_location_response,
    parse_location_response_with_ropes, parse_prepare_rename, parse_prepare_rename_with_ropes,
    parse_progress_params, parse_publish_diagnostics, parse_publish_diagnostics_with_ropes,
    parse_selection_ranges_with_ropes, parse_server_capabilities_summary, parse_signature_help,
    parse_signature_help_with_encoding, parse_text_edits, parse_text_edits_with_ropes,
    parse_type_hierarchy_item, parse_type_hierarchy_item_with_ropes,
    parse_workspace_diagnostic_report, parse_workspace_edit, parse_workspace_edit_with_ropes,
    parse_workspace_symbols, parse_workspace_symbols_with_ropes, read_rpc_message,
    read_rpc_message_sync,
};
pub use python_env::{
    PythonDiscoveryEnv, PythonEnvDiscoveryResult, PythonEnvSource, PythonEnvironment,
    detect_python_environment, detect_python_environment_with_env, find_python_in_venv,
    read_pyvenv_cfg_version, venv_bin_dir, workspace_venv_bin_dirs,
};
pub use registry::{
    InstalledLspLockFile, InstalledLspServerLock, LspArchiveKind, LspInstallProgress,
    LspInstallResult, LspInstallStage, LspInstallStrategy, LspRegistryArtifact, LspRegistryEntry,
    LspRegistryFile, LspRegistryServerStatus, current_target_platform, find_registry_entry,
    list_lsp_registry_statuses, load_installed_servers_lock, lsp_registry_entries,
    save_installed_servers_lock,
};
pub use semantic_tokens::{
    DetectedWebLspServer, LspDecodedSemanticToken, LspSemanticTokenLegend,
    LspSemanticTokensDeltaResponse, LspSemanticTokensEdit, WebLspServerKind,
    apply_lsp_semantic_delta, decode_lsp_semantic_tokens, decode_lsp_semantic_tokens_with_rope,
    detect_web_language_servers, detect_web_language_servers_with_env, parse_semantic_token_legend,
    parse_semantic_tokens_response,
};
pub use workspace_edit::{
    LspAppliedWorkspaceEdit, LspDocumentChangeStep, LspResourceOperation, LspResourceOperationKind,
    LspResourceOperationPreview, LspWorkspaceEditFilePreview, LspWorkspaceEditPreview,
    ValidatedEditStep, apply_workspace_edit_confined, effective_ordered_steps,
    preview_workspace_edit, validate_workspace_edit_steps,
};

#[cfg(test)]
#[path = "lib_tests/mod.rs"]
mod tests;
