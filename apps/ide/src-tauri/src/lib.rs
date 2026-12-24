use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager};

#[cfg(all(not(debug_assertions), feature = "desktop-e2e"))]
compile_error!("The `desktop-e2e` feature must never be enabled in release builds.");

mod acp_commands;
mod ai_agent_tool_host;
mod ai_commands;
mod backend_connection;
mod clipboard_commands;
mod collab_bridge;
mod collab_commands;
mod collab_hooks;
#[cfg(test)]
mod collab_trust_tests;
#[cfg(test)]
mod command_manifest;
mod commands;
mod context_commands;
mod debug_test_http_commands;
mod devtools_profiler_commands;
#[cfg(all(debug_assertions, feature = "desktop-e2e"))]
mod e2e_harness;
mod editor_bookmarks;
mod editor_commands;
mod editor_compare_commands;
mod editor_structure_commands;
mod extension_contributions_sync;
mod extension_host_commands;
#[cfg(test)]
mod extension_trust_tests;
mod git_clone_commands;
#[cfg(test)]
mod git_clone_trust_tests;
mod git_commands;
mod git_hosting_commands;
#[cfg(test)]
mod git_hosting_trust_tests;
#[cfg(test)]
mod git_revision_trust_tests;
mod git_sync_commands;
#[cfg(test)]
mod git_sync_trust_tests;
mod indexer_arch_commands;
mod language_pack_commands;
mod lsp_commands;
pub mod macos_activity;
mod mcp_commands;
mod menu;
mod menu_i18n;
mod notebook_commands;
#[cfg(test)]
mod notebook_trust_tests;
mod platform_wave4_commands;
mod release_commands;
mod remote_commands;
mod remote_dev_routing;
mod remote_editor_mirror;
mod remote_routing;
#[cfg(test)]
mod remote_trust_tests;
mod session_commands;
mod sql_docker_commands;
mod sync_onboarding_commands;
#[cfg(test)]
mod sync_onboarding_trust_tests;
pub mod test_runner_helpers;
mod trust;
mod wave2_commands;
mod wave3_commands;
mod webview_windows;

/// Public re-exports of command-layer IPC DTO structs for `export_ipc_types` (`ts-rs`).
pub mod ipc_dtos {
    pub use crate::collab_hooks::{collab_ipc_golden_fixtures, collab_ipc_ts_declarations};
    pub use crate::commands::StaticServerInfo;
    pub use crate::editor_commands::BufferSummaryDto;
    pub use crate::extension_host_commands::{
        extension_ipc_golden_fixtures, extension_ipc_ts_declarations,
    };
    pub use crate::indexer_arch_commands::{ArchRulesCheckResult, WorkspaceSsrMatch};
    pub use crate::notebook_commands::notebook_ipc_ts_declarations;
    pub use crate::platform_wave4_commands::WasmSecurityProbeResult;
    pub use crate::release_commands::build_release_ipc_fixture;
    pub use crate::remote_commands::{remote_ipc_golden_fixtures, remote_ipc_ts_declarations};
    pub use crate::sync_onboarding_commands::{
        sync_onboarding_ipc_golden_fixtures, sync_onboarding_ipc_ts_declarations,
    };
}

pub fn run() {
    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    e2e_harness::seed_isolated_trust_from_env();
    release_commands::install_crash_panic_hook();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(commands::BackendState::default())
        .manage(wave2_commands::IdeCliLaunchState::from_env())
        .manage(macos_activity::AppActivityManager::new())
        .setup(|app| {
            let boot_start = std::time::Instant::now();
            let activity_reason = if cfg!(all(debug_assertions, feature = "desktop-e2e")) {
                "Dev Commander desktop E2E automation session"
            } else {
                macos_activity::DEFAULT_ACTIVITY_REASON
            };
            app.state::<macos_activity::AppActivityManager>()
                .begin_app_session(activity_reason);
            let app_cfg_dir = commands::app_config_dir();
            let startup_locale = dc_core::load_appearance_settings(&app_cfg_dir)
                .map(|s| dc_core::resolve_effective_locale(&s.locale))
                .unwrap_or_else(|_| dc_core::detect_system_locale());
            let native_menu = menu::build_native_menu_for_locale(
                app.handle(),
                menu::MenuLocale::from_tag(&startup_locale),
            )?;
            app.set_menu(native_menu)?;
            webview_windows::create_main_window(app.handle())?;
            #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
            e2e_harness::start_loopback_server(app.handle().clone())?;
            let menu_ms = boot_start.elapsed().as_secs_f64() * 1000.0;
            let state = app.state::<commands::BackendState>();
            state.lsp.set_config_dir(app_cfg_dir.clone());
            let _ = dc_ext::sync_language_packs_into_registry(&app_cfg_dir);
            test_runner_helpers::sync_language_pack_test_runners();
            // Start the local Streamable HTTP IDE MCP Server in read-only mode on 127.0.0.1:0.
            let ide_mcp_mgr = std::sync::Arc::clone(&state.ide_mcp_server);
            let ide_mcp_host =
                std::sync::Arc::new(mcp_commands::IdeMcpHostImpl::from_state(&state));
            let ide_mcp_cfg_dir = commands::app_config_dir();
            tauri::async_runtime::spawn(async move {
                let _ = ide_mcp_mgr
                    .start(
                        &ide_mcp_cfg_dir,
                        dc_mcp::IdeMcpServerConfig::default(),
                        ide_mcp_host,
                    )
                    .await;
            });
            if let Ok(mut prof) = state.self_profiler.lock() {
                prof.record_startup_phase("Tauri Boot & Native Menu", 0.0, menu_ms, 150.0);
            }
            Ok(())
        });

    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    let builder = e2e_harness::attach_to_builder(builder);

    builder
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                git_clone_commands::on_window_destroyed(window.label());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<commands::BackendState>();
                if !state.allow_close.load(Ordering::SeqCst) && state.has_any_unsaved_changes() {
                    api.prevent_close();
                    let _ = window.emit("dc://close-requested", ());
                }
            }
        })
        .on_menu_event(|app, event| {
            menu::emit_menu_action(app, event.id().as_ref());
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_themes,
            commands::load_appearance_settings,
            commands::save_appearance_settings,
            commands::load_user_themes,
            commands::save_user_theme,
            commands::delete_user_theme,
            commands::load_workspace_layout,
            commands::save_workspace_layout,
            commands::load_keymap_config,
            commands::save_keymap_config,
            commands::detect_keymap_conflicts,
            commands::load_workspace_state,
            commands::open_project,
            commands::close_project,
            commands::close_other_projects,
            commands::close_all_projects,
            commands::rename_project,
            commands::remove_recent_project,
            commands::clear_recent_projects,
            commands::prune_missing_recent_projects,
            commands::mark_directory,
            commands::read_directory_tree,
            commands::create_fs_entry,
            commands::rename_fs_entry,
            commands::copy_fs_entry,
            commands::move_fs_entry,
            commands::delete_fs_entry,
            commands::list_local_history,
            commands::list_project_local_history,
            commands::search_local_history,
            commands::record_local_history_snapshot,
            commands::read_history_snapshot,
            commands::restore_local_history,
            commands::reveal_in_os_file_manager,
            commands::open_in_associated_app,
            commands::open_external_url,
            commands::watch_workspace_files,
            commands::start_static_web_server,
            commands::pick_folder_dialog,
            commands::pick_file_dialog,
            commands::read_text_file,
            commands::read_preview_image,
            commands::read_image_file,
            commands::read_text_file_safe,
            commands::write_text_file,
            commands::set_unsaved_changes_state,
            commands::confirm_close_window,
            commands::load_ide_settings_doc,
            commands::save_ide_settings_doc,
            editor_commands::editor_list_buffers,
            editor_commands::editor_open_file,
            editor_commands::editor_create_buffer,
            editor_commands::editor_close_buffer,
            editor_commands::editor_reload_buffer,
            editor_commands::editor_save_file,
            editor_commands::editor_get_frame,
            editor_commands::editor_get_text,
            editor_commands::editor_apply_edit,
            editor_commands::editor_apply_multi_edit,
            editor_commands::editor_undo,
            editor_commands::editor_redo,
            editor_commands::editor_set_caret,
            editor_commands::editor_set_selections,
            editor_commands::editor_get_selected_text,
            editor_commands::editor_cut_selection,
            editor_commands::editor_search,
            editor_commands::editor_replace_matches,
            editor_commands::editor_set_read_only,
            editor_commands::editor_reopen_with_encoding,
            editor_commands::editor_set_save_encoding,
            editor_commands::editor_set_eol,
            editor_commands::editor_set_indent_style,
            editor_commands::editor_set_language,
            editor_commands::editor_set_decorations,
            editor_commands::editor_toggle_fold,
            editor_commands::editor_get_minimap_slice,
            editor_commands::editor_get_viewport_brackets,
            editor_commands::editor_complete_words,
            editor_commands::editor_rank_completions,
            editor_commands::editor_record_completion_selection,
            editor_commands::editor_reset_completion_frecency,
            editor_commands::editor_parse_snippet,
            editor_commands::editor_load_live_templates,
            editor_commands::editor_save_live_templates,
            editor_commands::editor_expected_type,
            editor_commands::editor_complete_statement,
            editor_commands::editor_hippie_candidates,
            editor_commands::editor_path_completions,
            editor_commands::editor_get_enclosing_block,
            editor_commands::editor_get_recent_edits,
            editor_commands::editor_get_text_context,
            editor_compare_commands::editor_compare_source,
            editor_compare_commands::editor_apply_compare_result,
            editor_commands::editor_subscribe_derived,
            editor_commands::editor_unsubscribe_derived,
            editor_commands::editor_vim_set_enabled,
            editor_commands::editor_vim_key,
            editor_commands::editor_check_spelling,
            editor_commands::editor_spell_add_word,
            editor_commands::editor_spell_ignore_word,
            editor_commands::editor_get_buffer_outline,
            editor_commands::editor_get_buffer_folds,
            editor_structure_commands::editor_get_buffer_sticky_lines,
            editor_structure_commands::editor_get_tag_depths,
            commands::workspace_search,
            commands::workspace_replace_in_files,
            commands::list_workspace_files,
            commands::list_bookmarks,
            commands::toggle_bookmark,
            commands::set_bookmark_mnemonic,
            commands::set_line_bookmark_mnemonic,
            commands::update_bookmark_description,
            commands::remove_bookmark,
            commands::diff_compute,
            commands::diff_merge_three_way,
            commands::docker_daemon_status,
            commands::docker_discover_compose,
            commands::docker_load_registries,
            commands::docker_save_registries,
            commands::docker_list_containers,
            commands::docker_container_action,
            commands::docker_container_logs,
            commands::docker_container_stats,
            commands::docker_list_images,
            commands::docker_list_volumes,
            commands::docker_list_networks,
            commands::docker_compose_action,
            commands::git_status,
            commands::git_log_graph,
            commands::git_branches,
            commands::git_commit_detail,
            commands::git_worktrees,
            commands::git_checkout_branch,
            commands::git_create_branch,
            commands::git_delete_branch,
            commands::git_merge_branch,
            commands::git_stage_file,
            commands::git_unstage_file,
            commands::git_commit,
            commands::git_add_worktree,
            commands::git_remove_worktree,
            commands::git_stash_push,
            commands::git_stash_list,
            commands::git_stash_pop,
            commands::git_create_patch,
            commands::git_blame_file,
            commands::git_file_history,
            commands::git_gutter_diff_hunks,
            commands::git_list_remotes,
            commands::git_file_diff_pair,
            commands::workspace_scan_packages,
            commands::workspace_load_run_configs,
            commands::workspace_save_run_configs,
            commands::framework_generate_preview,
            commands::framework_write_generated_files,
            commands::workspace_find_linked_files,
            commands::lsp_detect_servers,
            lsp_commands::lsp_list_statuses,
            lsp_commands::lsp_start_server,
            lsp_commands::lsp_stop_server,
            lsp_commands::lsp_restart_server,
            lsp_commands::lsp_subscribe_events,
            lsp_commands::lsp_get_diagnostics,
            lsp_commands::lsp_pull_diagnostics,
            lsp_commands::lsp_pull_workspace_diagnostics,
            lsp_commands::lsp_get_logs,
            lsp_commands::lsp_update_workspace_folders,
            lsp_commands::lsp_set_formatting_priority,
            lsp_commands::lsp_completion,
            lsp_commands::lsp_completion_resolve,
            lsp_commands::lsp_server_capabilities,
            lsp_commands::lsp_hover,
            lsp_commands::lsp_signature_help,
            lsp_commands::lsp_definition,
            lsp_commands::lsp_declaration,
            lsp_commands::lsp_type_definition,
            lsp_commands::lsp_implementation,
            lsp_commands::lsp_references,
            lsp_commands::lsp_prepare_rename,
            lsp_commands::lsp_rename,
            lsp_commands::lsp_code_action,
            lsp_commands::lsp_inlay_hints,
            lsp_commands::lsp_formatting,
            lsp_commands::lsp_semantic_tokens,
            lsp_commands::lsp_code_lens,
            lsp_commands::lsp_document_symbol,
            lsp_commands::lsp_workspace_symbol,
            lsp_commands::lsp_call_hierarchy,
            lsp_commands::lsp_type_hierarchy,
            lsp_commands::lsp_linked_editing_range,
            lsp_commands::lsp_document_highlight,
            lsp_commands::lsp_folding_ranges,
            lsp_commands::lsp_selection_ranges,
            lsp_commands::lsp_document_links,
            lsp_commands::lsp_preview_workspace_edit,
            lsp_commands::lsp_apply_workspace_edit,
            lsp_commands::lsp_respond_apply_edit,
            lsp_commands::lsp_detect_python_env,
            lsp_commands::lsp_detect_java_env,
            lsp_commands::lsp_clean_java_workspace_cache,
            lsp_commands::lsp_java_classfile_contents,
            commands::lsp_extract_rust_runnables,
            commands::sql_test_connection,
            commands::sql_introspect_schema,
            commands::sql_execute_query,
            commands::sql_export_result,
            commands::sql_load_connections,
            commands::sql_save_connections,
            commands::sql_format,
            commands::ai_detect_cli_agents,
            commands::ai_collect_project_rules,
            commands::ai_load_mcp_servers,
            commands::ai_save_mcp_servers,
            commands::ai_list_exposed_mcp_tools,
            ai_commands::ai_list_providers,
            ai_commands::ai_discover_models,
            ai_commands::ai_save_providers,
            ai_commands::ai_set_provider_api_key,
            ai_commands::ai_delete_provider_api_key,
            ai_commands::ai_claude_auth_status,
            ai_commands::ai_claude_auth_login,
            ai_commands::ai_claude_auth_cancel,
            ai_commands::ai_claude_auth_logout,
            ai_commands::ai_stream_chat,
            ai_commands::ai_cancel_stream,
            ai_commands::ai_generate_inline_code,
            ai_commands::ai_inline_completion,
            ai_commands::ai_cancel_inline_completion,
            ai_commands::ai_detect_local_fim_models,
            ai_commands::ai_inline_completion_status,
            ai_commands::ai_next_edit_predict,
            ai_commands::ai_stream_inline_edit,
            ai_commands::ai_git_generate_commit_message,
            ai_commands::ai_git_generate_pr_description,
            ai_commands::ai_git_explain_changes,
            ai_commands::ai_git_suggest_merge_resolution,
            ai_commands::ai_git_review_branch_diff,
            ai_commands::ai_terminal_explain_and_fix,
            ai_commands::ai_sandbox_status,
            ai_commands::ai_agent_run,
            ai_commands::ai_agent_respond_approval,
            ai_commands::ai_agent_respond_plan,
            ai_commands::ai_agent_respond_budget,
            ai_commands::ai_agent_cancel,
            ai_commands::ai_agent_apply_changeset,
            ai_commands::ai_agent_restore_checkpoint,
            ai_commands::ai_agent_list_sessions,
            ai_commands::ai_agent_load_session,
            ai_commands::ai_agent_delete_session,
            ai_commands::ai_agent_rollback_to_checkpoint,
            ai_commands::ai_code_review_live,
            ai_commands::ai_generate_docs_live,
            ai_commands::ai_codebase_qa_live,
            ai_commands::mcp_start_server,
            ai_commands::mcp_stop_server,
            ai_commands::mcp_server_statuses,
            ai_commands::mcp_list_tools,
            ai_commands::mcp_call_tool,
            ai_commands::mcp_list_resources,
            ai_commands::mcp_read_resource,
            mcp_commands::mcp_ide_server_status,
            mcp_commands::mcp_ide_server_start,
            mcp_commands::mcp_ide_server_stop,
            mcp_commands::mcp_ide_server_set_write_tools,
            mcp_commands::mcp_ide_server_subscribe,
            mcp_commands::mcp_ide_server_call_log,
            mcp_commands::mcp_ide_server_respond_approval,
            mcp_commands::mcp_ide_server_client_config,
            mcp_commands::mcp_subscribe_client_events,
            mcp_commands::mcp_list_prompts,
            mcp_commands::mcp_get_prompt,
            mcp_commands::mcp_respond_elicitation,
            mcp_commands::mcp_oauth_start,
            mcp_commands::mcp_oauth_logout,
            mcp_commands::mcp_discover_project_servers,
            mcp_commands::mcp_approve_project_server,
            mcp_commands::mcp_scan_external_imports,
            mcp_commands::mcp_import_external_servers,
            acp_commands::acp_list_agents,
            acp_commands::acp_load_registry_settings,
            acp_commands::acp_save_registry_settings,
            acp_commands::acp_fetch_public_registry,
            acp_commands::acp_start_session,
            acp_commands::acp_send_prompt,
            acp_commands::acp_cancel_prompt,
            acp_commands::acp_respond_permission,
            acp_commands::acp_set_mode,
            acp_commands::acp_set_config_option,
            acp_commands::acp_stop_session,
            acp_commands::acp_restart_session,
            commands::detect_shell_profiles,
            commands::shell_spawn_session,
            commands::shell_write_input,
            commands::shell_resize,
            commands::shell_signal,
            commands::shell_close_session,
            wave2_commands::debug_detect_adapters,
            wave2_commands::debug_load_launch_configs,
            wave2_commands::debug_save_launch_configs,
            wave2_commands::test_discover_workspace,
            wave2_commands::test_plan_live_affected,
            wave2_commands::test_list_runners,
            wave2_commands::http_parse_document,
            wave2_commands::http_execute_request,
            wave2_commands::http_import_curl,
            wave2_commands::http_generate_snippet,
            wave2_commands::http_load_history,
            wave2_commands::core_resolve_editorconfig,
            wave2_commands::core_preview_safe_move,
            wave2_commands::core_check_safe_delete,
            wave2_commands::core_list_scratches,
            wave2_commands::core_create_scratch,
            wave2_commands::core_scan_todos,
            wave2_commands::core_load_profiles,
            wave2_commands::core_save_profiles,
            wave2_commands::core_load_tasks,
            wave2_commands::core_detect_listening_ports,
            wave2_commands::get_ide_cli_launch_context,
            wave2_commands::git_stage_hunk_patch,
            wave2_commands::git_suggest_conventional_scopes,
            wave2_commands::git_list_pull_requests,
            git_commands::git_push,
            git_commands::git_pull,
            git_commands::git_fetch,
            git_clone_commands::git_clone_start,
            git_clone_commands::git_clone_cancel,
            git_clone_commands::git_clone_validate_target,
            git_clone_commands::git_clone_default_directory,
            git_clone_commands::git_clone_pick_directory,
            git_clone_commands::git_clone_authorize_parent,
            git_clone_commands::git_clone_list_parents,
            git_clone_commands::git_clone_revoke_parent,
            git_clone_commands::git_clone_url_history,
            git_clone_commands::git_clone_clear_url_history,
            git_hosting_commands::git_hosting_list_accounts,
            git_hosting_commands::git_hosting_discover_cli_accounts,
            git_hosting_commands::git_hosting_add_token_account,
            git_hosting_commands::git_hosting_add_cli_account,
            git_hosting_commands::git_hosting_remove_account,
            git_hosting_commands::git_hosting_revalidate_account,
            git_hosting_commands::git_hosting_list_repositories,
            git_hosting_commands::git_hosting_prepare_pull_request,
            git_hosting_commands::git_hosting_create_pull_request,
            git_commands::git_reset,
            git_commands::git_rebase,
            git_commands::git_cherry_pick,
            git_commands::git_revert_commit,
            git_commands::git_create_tag,
            git_commands::git_delete_tag,
            git_commands::git_add_remote,
            git_commands::git_remove_remote,
            git_commands::git_rollback_file,
            git_commands::git_stage_paths,
            git_commands::git_unstage_paths,
            git_commands::git_rollback_paths,
            git_commands::git_read_file_at_revision,
            git_commands::git_diff_path_against_rev,
            git_sync_commands::git_push_preview,
            git_sync_commands::git_repo_context_summary,
            git_sync_commands::git_build_remote_web_url,
            clipboard_commands::clipboard_write_text,
            clipboard_commands::clipboard_read_text,
            git_sync_commands::git_stash_show_patch,
            git_sync_commands::git_abort_operation,
            git_commands::git_apply_patch,
            git_commands::git_stash_apply,
            git_commands::git_stash_drop,
            git_commands::git_rename_branch,
            git_commands::git_diff_file_unified,
            git_commands::git_conflict_versions,
            git_commands::git_parse_diff_hunks,
            git_commands::git_build_hunk_patch,
            git_commands::git_unstage_hunk_patch,
            git_commands::git_revert_hunk_patch,
            git_commands::git_load_changelists,
            git_commands::git_create_changelist,
            git_commands::git_delete_changelist,
            git_commands::git_assign_changelist_files,
            git_commands::git_shelve_changes,
            git_commands::git_unshelve_patch,
            git_commands::git_read_shelved_patch,
            git_commands::git_execute_interactive_rebase,
            git_commands::git_abort_rebase,
            git_commands::git_continue_rebase,
            git_commands::git_pr_detail,
            git_commands::git_pr_diff,
            git_commands::git_pr_checkout,
            git_commands::git_pr_comment,
            git_commands::git_pr_approve,
            git_commands::git_pr_merge,
            git_commands::git_create_gist,
            git_commands::diff_apply_hunk_to_left,
            git_commands::diff_apply_hunk_to_right,
            git_commands::diff_resolve_conflict,
            git_commands::diff_apply_non_conflicting,
            git_commands::diff_compare_directories_with_options,
            git_commands::diff_sync_entry_with_options,
            git_commands::diff_save_text_file,
            wave2_commands::ext_discover_extensions,
            wave2_commands::ext_set_enabled,
            wave2_commands::ext_import_vscode_theme,
            wave2_commands::ext_import_vscode_snippets,
            wave2_commands::ext_import_webstorm_templates,
            wave2_commands::ext_preview_migration,
            wave3_commands::ignore_inspect_status,
            wave3_commands::ignore_add_entry,
            wave3_commands::ignore_remove_or_unignore,
            wave3_commands::editor_tabs_load_settings,
            wave3_commands::editor_tabs_save_settings,
            wave3_commands::editor_file_type_overrides_load,
            wave3_commands::editor_file_type_override_set,
            wave3_commands::copy_path_build_references,
            wave3_commands::external_terminal_detect,
            wave3_commands::external_terminal_open,
            wave3_commands::open_file_in_new_window,
            wave3_commands::local_history_put_label,
            wave3_commands::recovery_list_buffers,
            wave3_commands::security_load_trust,
            wave3_commands::security_trust_folder,
            wave3_commands::security_revoke_trust,
            wave3_commands::security_check_path_trusted,
            wave3_commands::security_trust_prompt_state,
            wave3_commands::security_scan_secrets,
            wave3_commands::diagnostics_list_processes,
            wave3_commands::diagnostics_export_bundle,
            wave3_commands::workspace_discover_build_systems,
            wave3_commands::index_workspace_summary,
            wave3_commands::index_search_symbols,
            wave3_commands::analysis_workspace_metrics,
            indexer_arch_commands::index_start_background,
            indexer_arch_commands::index_cancel_background,
            indexer_arch_commands::index_invalidate_caches,
            indexer_arch_commands::index_stats,
            indexer_arch_commands::index_search_fulltext,
            indexer_arch_commands::analysis_code_clones,
            indexer_arch_commands::analysis_dead_code,
            indexer_arch_commands::security_run_dependency_audit,
            indexer_arch_commands::security_scan_workspace_secrets,
            indexer_arch_commands::security_list_logs,
            indexer_arch_commands::recovery_discard,
            indexer_arch_commands::recovery_list_backups,
            indexer_arch_commands::recovery_create_backup,
            indexer_arch_commands::recovery_restore_backup,
            indexer_arch_commands::workspace_discover_env_files,
            indexer_arch_commands::arch_file_import_graph,
            indexer_arch_commands::arch_type_di_graph,
            indexer_arch_commands::arch_lockfile_graph,
            indexer_arch_commands::arch_impact_analysis,
            indexer_arch_commands::arch_check_rules,
            indexer_arch_commands::core_read_scratch,
            indexer_arch_commands::core_save_scratch,
            indexer_arch_commands::core_delete_scratch,
            indexer_arch_commands::core_apply_safe_move,
            indexer_arch_commands::core_workspace_structural_search,
            wave3_commands::ai_suggest_terminal_command,
            devtools_profiler_commands::devtools_start_preview_server,
            devtools_profiler_commands::devtools_stop_preview_server,
            devtools_profiler_commands::devtools_list_preview_servers,
            devtools_profiler_commands::devtools_discover_cdp_targets,
            devtools_profiler_commands::devtools_cdp_connect,
            devtools_profiler_commands::devtools_cdp_disconnect,
            devtools_profiler_commands::devtools_cdp_evaluate,
            devtools_profiler_commands::devtools_cdp_get_dom,
            devtools_profiler_commands::devtools_cdp_inspect_node,
            devtools_profiler_commands::devtools_cdp_reload,
            devtools_profiler_commands::devtools_cdp_snapshot,
            wave3_commands::http_parse_api_spec,
            wave3_commands::debug_list_attachable_processes,
            debug_test_http_commands::debug_list_adapter_registry,
            debug_test_http_commands::debug_install_adapter,
            debug_test_http_commands::debug_uninstall_adapter,
            debug_test_http_commands::debug_build_zero_config_launch,
            debug_test_http_commands::debug_list_sessions,
            debug_test_http_commands::debug_get_session_snapshot,
            debug_test_http_commands::debug_set_exception_breakpoints,
            debug_test_http_commands::debug_start_session,
            debug_test_http_commands::debug_control_session,
            debug_test_http_commands::debug_sync_breakpoints,
            debug_test_http_commands::debug_get_scopes,
            debug_test_http_commands::debug_get_variables,
            debug_test_http_commands::debug_set_variable,
            debug_test_http_commands::debug_evaluate,
            debug_test_http_commands::debug_get_inline_values,
            debug_test_http_commands::debug_drain_console,
            debug_test_http_commands::debug_disassemble,
            debug_test_http_commands::debug_read_memory,
            debug_test_http_commands::debug_write_memory,
            debug_test_http_commands::debug_set_function_breakpoints,
            debug_test_http_commands::debug_data_breakpoint_info,
            debug_test_http_commands::debug_set_data_breakpoints,
            debug_test_http_commands::debug_step_in_targets,
            debug_test_http_commands::debug_goto_targets,
            debug_test_http_commands::debug_goto,
            debug_test_http_commands::debug_loaded_sources,
            debug_test_http_commands::test_run_suite,
            debug_test_http_commands::test_cancel_run,
            debug_test_http_commands::test_load_workspace_coverage,
            debug_test_http_commands::test_start_live_watch,
            debug_test_http_commands::test_stop_live_watch,
            debug_test_http_commands::http_list_environments,
            debug_test_http_commands::http_clear_history,
            sql_docker_commands::sql_cancel_query,
            sql_docker_commands::sql_explain_query,
            sql_docker_commands::sql_preview_cell_update,
            sql_docker_commands::sql_split_statements,
            sql_docker_commands::sql_export_result_dialect,
            sql_docker_commands::docker_pull_image,
            sql_docker_commands::docker_remove_image,
            sql_docker_commands::docker_prune_images,
            sql_docker_commands::docker_remove_volume,
            sql_docker_commands::docker_remove_network,
            sql_docker_commands::docker_build_image,
            sql_docker_commands::docker_stream_logs,
            sql_docker_commands::docker_stream_stats,
            sql_docker_commands::docker_cancel_stream,
            sql_docker_commands::docker_build_exec_shell_args,
            sql_docker_commands::docker_run_container,
            sql_docker_commands::docker_registry_list_repos,
            sql_docker_commands::docker_registry_list_tags,
            devtools_profiler_commands::profile_load_cpu_file,
            devtools_profiler_commands::profile_compare_cpu_files,
            devtools_profiler_commands::profile_load_heap_file,
            devtools_profiler_commands::profile_compare_heap_files,
            devtools_profiler_commands::profile_capture_v8_cpu,
            devtools_profiler_commands::profile_capture_v8_heap,
            devtools_profiler_commands::profile_detect_native_profilers,
            devtools_profiler_commands::profile_record_editor_frame,
            devtools_profiler_commands::profile_record_ipc_metric,
            devtools_profiler_commands::profile_reset_ide_self,
            wave3_commands::profile_ide_self,
            platform_wave4_commands::marketplace_search_live,
            platform_wave4_commands::marketplace_get_extension_details,
            platform_wave4_commands::marketplace_install_vsix,
            platform_wave4_commands::marketplace_list_installed_locks,
            platform_wave4_commands::marketplace_pin_package,
            platform_wave4_commands::marketplace_uninstall_package,
            platform_wave4_commands::marketplace_run_wasm_sandbox,
            platform_wave4_commands::marketplace_run_wasm_security_probe,
            extension_host_commands::ext_preview_local_folder,
            platform_wave4_commands::ext_install_from_folder,
            extension_host_commands::ext_uninstall_extension,
            platform_wave4_commands::ext_run_migration,
            platform_wave4_commands::remote_list_ssh_hosts_live,
            platform_wave4_commands::remote_list_sftp_dir_live,
            platform_wave4_commands::remote_build_ssh_command,
            platform_wave4_commands::remote_start_ssh_tunnel,
            platform_wave4_commands::remote_stop_ssh_tunnel,
            platform_wave4_commands::remote_list_ssh_tunnels,
            platform_wave4_commands::remote_start_devcontainer_live,
            platform_wave4_commands::remote_generate_devcontainer_template,
            wave3_commands::remote_discover_devcontainers,
            remote_commands::remote_connection_status,
            remote_commands::remote_subscribe_events,
            remote_commands::remote_list_recent_projects,
            remote_commands::remote_remove_recent_project,
            remote_commands::remote_list_wsl_distros,
            remote_commands::remote_bootstrap_server,
            remote_commands::remote_connect_workspace,
            remote_commands::remote_disconnect_workspace,
            remote_commands::remote_reconnect_workspace,
            remote_commands::remote_browse_host_dirs,
            remote_commands::remote_list_forwarded_ports,
            remote_commands::remote_forward_port,
            remote_commands::remote_stop_forwarded_port,
            platform_wave4_commands::k8s_load_kubeconfig,
            platform_wave4_commands::k8s_list_namespaces_live,
            platform_wave4_commands::k8s_list_pods_live,
            platform_wave4_commands::k8s_list_workloads_live,
            platform_wave4_commands::k8s_list_services_live,
            platform_wave4_commands::k8s_list_secrets_live,
            platform_wave4_commands::k8s_list_helm_releases_live,
            platform_wave4_commands::k8s_get_resource_yaml_live,
            platform_wave4_commands::k8s_scale_workload_live,
            platform_wave4_commands::k8s_restart_workload_live,
            platform_wave4_commands::k8s_apply_yaml_live,
            platform_wave4_commands::k8s_build_pod_exec_command,
            platform_wave4_commands::k8s_start_pod_logs_stream,
            platform_wave4_commands::k8s_stop_pod_logs_stream,
            platform_wave4_commands::k8s_start_port_forward,
            platform_wave4_commands::k8s_stop_port_forward,
            platform_wave4_commands::k8s_list_port_forwards,
            wave3_commands::k8s_dry_run_yaml_diff,
            wave3_commands::arch_extract_workspace_graph,
            wave3_commands::arch_export_graph,
            wave3_commands::collab_check_file_allowed,
            collab_commands::collab_list_network_interfaces,
            collab_commands::collab_host_start,
            collab_commands::collab_host_stop,
            collab_commands::collab_get_snapshot,
            collab_commands::collab_share_file,
            collab_commands::collab_approve_guest,
            collab_commands::collab_reject_guest,
            collab_commands::collab_set_participant_role,
            collab_commands::collab_kick_participant,
            collab_commands::collab_send_chat,
            collab_commands::collab_update_presence,
            collab_commands::collab_spotlight_all,
            collab_commands::collab_update_ignore_pattern,
            collab_commands::collab_guest_join,
            collab_commands::collab_guest_leave,
            collab_commands::collab_open_shared_file,
            collab_commands::collab_list_shared_workspace_files,
            collab_commands::collab_search_shared_workspace,
            collab_commands::collab_rename_shared_file,
            collab_commands::collab_share_terminal,
            collab_commands::collab_set_terminal_write,
            collab_commands::collab_terminal_write,
            collab_commands::collab_share_agent_session,
            collab_commands::collab_list_shared_agent_sessions,
            session_commands::agent_session_get_settings,
            session_commands::agent_session_save_settings,
            session_commands::agent_session_list,
            session_commands::agent_session_get,
            session_commands::agent_session_subscribe_events,
            session_commands::agent_session_create_and_start,
            session_commands::agent_session_start_multi,
            session_commands::agent_session_send_prompt,
            session_commands::agent_session_stop,
            session_commands::agent_session_resume,
            session_commands::agent_session_duplicate,
            session_commands::agent_session_archive,
            session_commands::agent_session_delete_worktree,
            session_commands::agent_session_get_review_diff,
            session_commands::agent_session_apply_review_decision,
            session_commands::agent_session_send_inline_comment,
            session_commands::agent_session_run_gates,
            session_commands::agent_session_integrate,
            session_commands::agent_session_create_pr,
            context_commands::ai_resolve_mention,
            context_commands::ai_list_mention_candidates,
            context_commands::ai_resolve_effective_rules,
            context_commands::ai_load_user_rules,
            context_commands::ai_save_user_rules,
            context_commands::index_semantic_status,
            context_commands::index_load_embedding_config,
            context_commands::index_save_embedding_config,
            context_commands::index_rebuild_semantic,
            context_commands::index_hybrid_search,
            context_commands::ai_chat_list_sessions,
            context_commands::ai_chat_load_session,
            context_commands::ai_chat_save_session,
            context_commands::ai_chat_delete_session,
            context_commands::ai_chat_search_sessions,
            context_commands::ai_memory_list,
            context_commands::ai_memory_save,
            context_commands::ai_memory_delete,
            language_pack_commands::language_pack_list,
            language_pack_commands::language_pack_suggest_for_path,
            language_pack_commands::language_pack_set_enabled,
            language_pack_commands::language_pack_install_extension,
            language_pack_commands::language_pack_uninstall_extension,
            language_pack_commands::lsp_registry_list,
            language_pack_commands::lsp_install_server,
            language_pack_commands::lsp_uninstall_server,
            language_pack_commands::lsp_load_custom_servers,
            language_pack_commands::lsp_save_user_custom_servers,
            language_pack_commands::lsp_approve_project_server,
            release_commands::release_get_settings,
            release_commands::release_save_settings,
            release_commands::updater_check,
            release_commands::updater_verify_and_stage,
            release_commands::updater_install_and_restart,
            release_commands::crash_report_record_webview_error,
            release_commands::crash_report_list,
            release_commands::crash_report_preview,
            release_commands::crash_report_export,
            release_commands::crash_report_submit,
            release_commands::crash_report_delete,
            extension_host_commands::ext_install_unified,
            extension_host_commands::ext_set_workspace_disabled,
            extension_host_commands::ext_host_snapshot,
            extension_host_commands::ext_host_activate_event,
            extension_host_commands::ext_host_execute_command,
            extension_host_commands::ext_host_analyze_document,
            extension_host_commands::ext_host_provide_completions,
            extension_host_commands::ext_host_provide_hover,
            extension_host_commands::ext_host_provide_code_actions,
            extension_host_commands::ext_host_chat_slash_command,
            extension_host_commands::ext_host_chat_context,
            extension_host_commands::ext_download_verified_binary,
            extension_host_commands::ext_registry_list_sources,
            extension_host_commands::ext_registry_save_sources,
            extension_host_commands::ext_registry_fetch_index,
            extension_host_commands::ext_registry_install_package,
            extension_host_commands::ext_workspace_recommendations,
            extension_host_commands::ext_audit_vsix_path,
            sync_onboarding_commands::i18n_detect_os_locale,
            sync_onboarding_commands::i18n_set_native_menu_locale,
            sync_onboarding_commands::settings_sync_get_config,
            sync_onboarding_commands::settings_sync_save_config,
            sync_onboarding_commands::settings_sync_export_profile_json,
            sync_onboarding_commands::settings_sync_export_profile_file,
            sync_onboarding_commands::settings_sync_preview_import_json,
            sync_onboarding_commands::settings_sync_import_profile_json,
            sync_onboarding_commands::settings_sync_import_profile_file,
            sync_onboarding_commands::settings_sync_run,
            sync_onboarding_commands::settings_sync_resolve_conflict,
            sync_onboarding_commands::onboarding_get_state,
            sync_onboarding_commands::onboarding_complete,
            sync_onboarding_commands::onboarding_preview_editor_import,
            sync_onboarding_commands::onboarding_apply_editor_import,
            sync_onboarding_commands::onboarding_save_provider_key,
            notebook_commands::notebook_load,
            notebook_commands::notebook_save,
            notebook_commands::notebook_discover_kernels,
            notebook_commands::notebook_start_kernel,
            notebook_commands::notebook_execute_cell,
            notebook_commands::notebook_interrupt_kernel,
            notebook_commands::notebook_restart_kernel,
            notebook_commands::notebook_shutdown_kernel,
            notebook_commands::notebook_session_status,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|err| {
            eprintln!("error while building Dev Commander: {err}");
            std::process::exit(1);
        })
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let state = app_handle.state::<commands::BackendState>();
                state.session_hub.cancel_all_sync();
                state.acp_manager.stop_all_sync();
                state.ai_registry.mcp_manager.stop_all_sync();
                state.ide_mcp_server.stop_sync();
                state.notebooks.shutdown_all_sync();
                git_clone_commands::cancel_all_clones_on_exit();
                app_handle
                    .state::<macos_activity::AppActivityManager>()
                    .shutdown();
            }
        });
}
