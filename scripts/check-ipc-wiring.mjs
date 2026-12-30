#!/usr/bin/env node
/**
 * Dev Commander IPC Wiring & Dead-Command Audit (`pnpm ipc:check`)
 *
 * Verifies:
 * 1. Zero registered production Tauri commands carry `mock_`, `demo_`, or `sample_` names.
 * 2. Every Rust `tauri::generate_handler![...]` command in `apps/ide` and all 4 standalone
 *    `apps/*-app` binaries is called by the frontend (0 dead commands).
 * 3. Every frontend `invoke()` / `invokeCommand()` string command name exists in Rust
 *    (0 missing commands).
 * 4. Every dangerous Tauri command in `apps/ide/src-tauri/src` and `apps/tauri-bridge/src`
 *    enforces `require_trusted_workspace` / `require_trusted_workspace_or_active`, legacy
 *    `ensure_workspace_trusted` is absent, and `security_*trust*` commands never accept caller
 *    `config_dir` (with `security_trust_folder` enforcing native OS confirmation).
 * 5. `apps/ide/src-tauri/src/command_manifest.rs` (when present) stays 1:1 synchronized with
 *    `apps/ide/src-tauri/src/lib.rs` `tauri::generate_handler![...]`.
 *
 * Pure Node ESM, zero external dependencies.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const IGNORED_DIRS = new Set([
  'node_modules',
  'dist',
  '.angular',
  'target',
  'coverage',
  '.git',
  'src-tauri',
]);

const FORBIDDEN_COMMAND_PATTERNS = [/(^|_)mock(_|$)/i, /(^|_)demo(_|$)/i, /(^|_)sample(_|$)/i];

/**
 * Authoritative catalog of dangerous Tauri commands (process spawn, shell, debug, test,
 * LSP spawn/edit, Docker, Kubernetes, SSH/DevContainer, VSIX/extension install/WASM,
 * AI agent/MCP, SQL/HTTP/CDP/Profiler/Collab, filesystem & Git mutations).
 *
 * Every Rust implementation of a command in this list MUST call
 * `require_trusted_workspace(` or `require_trusted_workspace_or_active(`.
 */
const DANGEROUS_COMMANDS = new Set([
  // Shell, terminal & external execution
  'shell_spawn_session',
  'external_terminal_open',
  'open_in_associated_app',
  'open_external_url',
  'reveal_in_os_file_manager',
  // Debugger & test execution
  'debug_start_session',
  'debug_save_launch_configs',
  'debug_install_adapter',
  'debug_uninstall_adapter',
  'test_run_suite',
  'test_start_live_watch',
  // LSP process spawn & workspace edits
  'lsp_start_server',
  'lsp_restart_server',
  'lsp_preview_workspace_edit',
  'lsp_apply_workspace_edit',
  'lsp_respond_apply_edit',
  'lsp_clean_java_workspace_cache',
  'lsp_install_server',
  'lsp_uninstall_server',
  'lsp_save_user_custom_servers',
  'lsp_approve_project_server',
  'language_pack_set_enabled',
  'language_pack_install_extension',
  'language_pack_uninstall_extension',
  // AI CLI, network, agent & MCP servers/tools
  'ai_claude_auth_status',
  'ai_claude_auth_login',
  'ai_claude_auth_logout',
  'ai_discover_models',
  'ai_stream_chat',
  'ai_generate_inline_code',
  'ai_code_review_live',
  'ai_generate_docs_live',
  'ai_suggest_terminal_command_live',
  'ai_suggest_terminal_command',
  'ai_codebase_qa_live',
  'ai_inline_completion',
  'ai_detect_local_fim_models',
  'ai_inline_completion_status',
  'ai_next_edit_predict',
  'ai_stream_inline_edit',
  'ai_git_generate_commit_message',
  'ai_git_generate_pr_description',
  'ai_git_explain_changes',
  'ai_git_suggest_merge_resolution',
  'ai_git_review_branch_diff',
  'ai_terminal_explain_and_fix',
  'ai_agent_run',
  'ai_agent_respond_approval',
  'ai_agent_respond_plan',
  'ai_agent_respond_budget',
  'ai_agent_apply_changeset',
  'ai_agent_restore_checkpoint',
  'ai_agent_delete_session',
  'ai_agent_rollback_to_checkpoint',
  'mcp_start_server',
  'mcp_call_tool',
  'mcp_read_resource',
  'mcp_get_prompt',
  'mcp_oauth_start',
  'mcp_approve_project_server',
  'mcp_import_external_servers',
  'mcp_ide_server_set_write_tools',
  'mcp_ide_server_respond_approval',
  'acp_save_registry_settings',
  'acp_fetch_public_registry',
  'acp_start_session',
  'acp_send_prompt',
  'acp_respond_permission',
  'acp_set_mode',
  'acp_set_config_option',
  'acp_restart_session',
  // Parallel Agent Sessions, Worktrees, Review, Gates & Integration (Prompt 015)
  'agent_session_save_settings',
  'agent_session_list',
  'agent_session_get',
  'agent_session_create_and_start',
  'agent_session_start_multi',
  'agent_session_send_prompt',
  'agent_session_stop',
  'agent_session_resume',
  'agent_session_duplicate',
  'agent_session_archive',
  'agent_session_delete_worktree',
  'agent_session_get_review_diff',
  'agent_session_apply_review_decision',
  'agent_session_send_inline_comment',
  'agent_session_run_gates',
  'agent_session_integrate',
  'agent_session_create_pr',
  // Context Engine: Mentions (network/git/MCP), Memory writes & Semantic Rebuild (Prompt 016)
  'ai_resolve_mention',
  'index_rebuild_semantic',
  'ai_memory_save',
  'ai_memory_delete',
  // Docker CLI, Compose & OCI Registry network calls
  'docker_daemon_status',
  'docker_list_containers',
  'docker_container_logs',
  'docker_container_stats',
  'docker_list_images',
  'docker_list_volumes',
  'docker_list_networks',
  'docker_stream_logs',
  'docker_stream_stats',
  'docker_registry_list_repos',
  'docker_registry_list_tags',
  'docker_container_action',
  'docker_compose_action',
  'docker_pull_image',
  'docker_remove_image',
  'docker_prune_images',
  'docker_remove_volume',
  'docker_remove_network',
  'docker_build_image',
  'docker_build_exec_shell_args',
  'docker_run_container',
  // Kubernetes live CLI queries, mutations, exec, logs & port-forward
  'k8s_list_namespaces_live',
  'k8s_list_pods_live',
  'k8s_list_workloads_live',
  'k8s_list_services_live',
  'k8s_list_secrets_live',
  'k8s_list_helm_releases_live',
  'k8s_get_resource_yaml_live',
  'k8s_scale_workload_live',
  'k8s_restart_workload_live',
  'k8s_apply_yaml_live',
  'k8s_build_pod_exec_command',
  'k8s_start_pod_logs_stream',
  'k8s_start_port_forward',
  // Remote SSH / SFTP / DevContainer / Remote Workspaces (Prompt 026)
  'remote_list_sftp_dir_live',
  'remote_build_ssh_command',
  'remote_start_ssh_tunnel',
  'remote_start_devcontainer_live',
  'remote_bootstrap_server',
  'remote_connect_workspace',
  'remote_reconnect_workspace',
  'remote_browse_host_dirs',
  'remote_forward_port',
  // Marketplace Open VSX network, VSIX, extensions & WASM execution
  'marketplace_search_live',
  'marketplace_get_extension_details',
  'marketplace_install_vsix',
  'marketplace_uninstall_package',
  'marketplace_run_wasm_sandbox',
  'marketplace_run_wasm_security_probe',
  'ext_install_from_folder',
  'ext_uninstall_extension',
  'ext_run_migration',
  'ext_install_unified',
  'ext_set_workspace_disabled',
  'ext_host_activate_event',
  'ext_host_execute_command',
  'ext_host_analyze_document',
  'ext_host_provide_completions',
  'ext_host_provide_hover',
  'ext_host_provide_code_actions',
  'ext_host_chat_slash_command',
  'ext_host_chat_context',
  'ext_download_verified_binary',
  'ext_registry_save_sources',
  'ext_registry_fetch_index',
  'ext_registry_install_package',
  // SQL, HTTP, Preview servers, CDP, Profiler & Live Share
  'sql_test_connection',
  'sql_introspect_schema',
  'sql_execute_query',
  'sql_explain_query',
  'http_execute_request',
  'start_static_web_server',
  'devtools_start_preview_server',
  'devtools_discover_cdp_targets',
  'devtools_cdp_connect',
  'devtools_cdp_evaluate',
  'profile_capture_v8_cpu',
  'profile_capture_v8_heap',
  'collab_host_start',
  'collab_guest_join',
  'collab_share_file',
  'collab_approve_guest',
  'collab_reject_guest',
  'collab_set_participant_role',
  'collab_kick_participant',
  'collab_send_chat',
  'collab_spotlight_all',
  'collab_update_ignore_pattern',
  'collab_open_shared_file',
  'collab_list_shared_workspace_files',
  'collab_search_shared_workspace',
  'collab_rename_shared_file',
  'collab_share_terminal',
  'collab_set_terminal_write',
  'collab_terminal_write',
  'collab_share_agent_session',
  // Security audit, diagnostics export & workspace writes/deletes/moves
  'security_run_dependency_audit',
  'diagnostics_export_bundle',
  'create_fs_entry',
  'rename_fs_entry',
  'copy_fs_entry',
  'move_fs_entry',
  'delete_fs_entry',
  'write_text_file',
  'editor_save_file',
  'restore_local_history',
  'workspace_replace_in_files',
  'workspace_save_run_configs',
  'framework_write_generated_files',
  'ignore_add_entry',
  'ignore_remove_or_unignore',
  'core_apply_safe_move',
  'recovery_restore_backup',
  'diff_sync_entry',
  'diff_sync_entry_with_options',
  'diff_save_text_file',
  // All git-subprocess, mutating, network, PR CLI & changelist-write Git commands
  'git_status',
  'git_log_graph',
  'git_branches',
  'git_commit_detail',
  'git_worktrees',
  'git_stash_list',
  'git_create_patch',
  'git_blame_file',
  'git_file_history',
  'git_gutter_diff_hunks',
  'git_list_remotes',
  'git_file_diff_pair',
  'git_diff_file_unified',
  'git_conflict_versions',
  'git_checkout_branch',
  'git_create_branch',
  'git_delete_branch',
  'git_merge_branch',
  'git_stage_file',
  'git_unstage_file',
  'git_commit',
  'git_add_worktree',
  'git_remove_worktree',
  'git_stash_push',
  'git_stash_pop',
  'git_stage_hunk_patch',
  'git_push',
  'git_pull',
  'git_fetch',
  'git_clone_start',
  'git_hosting_list_accounts',
  'git_hosting_discover_cli_accounts',
  'git_hosting_add_token_account',
  'git_hosting_add_cli_account',
  'git_hosting_remove_account',
  'git_hosting_revalidate_account',
  'git_hosting_list_repositories',
  'git_hosting_prepare_pull_request',
  'git_hosting_create_pull_request',
  'git_reset',
  'git_rebase',
  'git_cherry_pick',
  'git_revert_commit',
  'git_create_tag',
  'git_delete_tag',
  'git_add_remote',
  'git_remove_remote',
  'git_rollback_file',
  'git_stage_paths',
  'git_unstage_paths',
  'git_rollback_paths',
  'git_read_file_at_revision',
  'git_diff_path_against_rev',
  'git_push_preview',
  'git_repo_context_summary',
  'git_build_remote_web_url',
  'git_stash_show_patch',
  'git_abort_operation',
  'git_reset_to_upstream',
  'git_apply_patch',
  'git_stash_apply',
  'git_stash_drop',
  'git_rename_branch',
  'git_unstage_hunk_patch',
  'git_revert_hunk_patch',
  'git_create_changelist',
  'git_delete_changelist',
  'git_assign_changelist_files',
  'git_shelve_changes',
  'git_unshelve_patch',
  'git_execute_interactive_rebase',
  'git_abort_rebase',
  'git_continue_rebase',
  'git_list_pull_requests',
  'git_pr_detail',
  'git_pr_diff',
  'git_pr_checkout',
  'git_pr_comment',
  'git_pr_approve',
  'git_pr_merge',
  'git_create_gist',
  // Settings Sync & Onboarding (Prompt 029)
  'settings_sync_save_config',
  'settings_sync_export_profile_file',
  'settings_sync_import_profile_json',
  'settings_sync_import_profile_file',
  'settings_sync_run',
  'settings_sync_resolve_conflict',
  'onboarding_apply_editor_import',
  'onboarding_save_provider_key',
  // Jupyter Notebooks (Follow-up 037 / Design 038)
  'notebook_save',
  'notebook_start_kernel',
  'notebook_execute_cell',
  'notebook_interrupt_kernel',
  'notebook_restart_kernel',
  'notebook_shutdown_kernel',
]);

const TRUST_MANAGEMENT_COMMANDS = new Set([
  'security_load_trust',
  'security_trust_folder',
  'security_revoke_trust',
  'security_check_path_trusted',
  'security_trust_prompt_state',
  'git_clone_authorize_parent',
  'git_clone_revoke_parent',
  'git_clone_list_parents',
]);

/**
 * Commands whose trust check is the clone destination grant (Prompt 034), not Workspace Trust:
 * the target does not exist yet, so its parent folder must be released for cloning. Each such
 * command MUST call `require_authorized_clone_destination(`; the standard guard alone is not
 * accepted (it would treat the new folder as a workspace).
 */
const CLONE_DESTINATION_COMMANDS = new Set(['git_clone_start']);

/**
 * System clipboard commands (`apps/ide/src-tauri/src/clipboard_commands.rs`). Deliberately NOT
 * dangerous / not Workspace-Trust gated: the clipboard is not workspace content, nothing is
 * executed and no file is touched, and copying a link must also work in Restricted Mode.
 * Writing overwrites the user's clipboard and reading may expose secrets, so instead each
 * command MUST call its size guard in Rust (value below) before the clipboard or the WebView
 * sees the text, every `clipboard_*` command must be listed here, and no capability or
 * permission set may grant the `clipboard-manager:*` plugin commands to a WebView (the plugin
 * is only used from Rust). `clipboard_read_text` (Prompt 036) checks the compare limits in Rust
 * before the text reaches the WebView.
 */
const SYSTEM_CLIPBOARD_COMMANDS = new Map([
  ['clipboard_write_text', /\bcheck_clipboard_write_text\s*\(/],
  // Prompt 036: read_clipboard_text_with -> classify_clipboard_text -> check_compare_text_limits.
  ['clipboard_read_text', /\bread_clipboard_text_with\s*\(/],
]);

function stripRustComments(src) {
  return src.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\/\/[^\n]*/g, '');
}

function collectRustFiles(dirPath, out = []) {
  if (!fs.existsSync(dirPath)) return out;
  for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
    const full = path.join(dirPath, entry.name);
    if (entry.isDirectory()) {
      collectRustFiles(full, out);
    } else if (entry.isFile() && entry.name.endsWith('.rs')) {
      out.push(full);
    }
  }
  return out;
}

/**
 * Extracts every `#[tauri::command]` function name, parameter list, and body from a Rust source file.
 */
function extractTauriCommandDefs(filePath) {
  const rel = path.relative(REPO_ROOT, filePath).replace(/\\/g, '/');
  const raw = stripRustComments(fs.readFileSync(filePath, 'utf8'));
  const defs = [];
  const attrRegex =
    /#\[tauri::command\](?:\s*#\[[^\]]*\])*\s*pub\s+(?:async\s+)?fn\s+([a-zA-Z0-9_]+)\s*\(/g;
  let m;
  while ((m = attrRegex.exec(raw)) !== null) {
    const name = m[1];
    // Balance parentheses to extract parameters
    let idx = attrRegex.lastIndex;
    let parenDepth = 1;
    const paramsStart = idx;
    while (idx < raw.length && parenDepth > 0) {
      const ch = raw[idx];
      if (ch === '(') parenDepth++;
      else if (ch === ')') parenDepth--;
      idx++;
    }
    const params = raw.slice(paramsStart, idx - 1);
    // Find opening brace of function body
    const bodyOpen = raw.indexOf('{', idx);
    if (bodyOpen === -1) continue;
    let braceDepth = 1;
    let pos = bodyOpen + 1;
    while (pos < raw.length && braceDepth > 0) {
      const ch = raw[pos];
      if (ch === '"') {
        pos++;
        while (pos < raw.length) {
          if (raw[pos] === '\\') {
            pos += 2;
            continue;
          }
          if (raw[pos] === '"') {
            pos++;
            break;
          }
          pos++;
        }
        continue;
      }
      if (ch === '{') braceDepth++;
      else if (ch === '}') braceDepth--;
      pos++;
    }
    const body = raw.slice(bodyOpen, pos);
    defs.push({ name, params, body, file: rel });
  }
  return defs;
}

/**
 * Extracts all string literals inside `APP_COMMANDS: &[&str] = &[...];` from `command_manifest.rs`.
 */
function extractManifestCommands(manifestFilePath) {
  const abs = path.join(REPO_ROOT, manifestFilePath);
  if (!fs.existsSync(abs)) return null;
  const raw = stripRustComments(fs.readFileSync(abs, 'utf8'));
  const m = /APP_COMMANDS\s*:\s*&\s*\[\s*&\s*str\s*\]\s*=\s*&\[([\s\S]*?)\]\s*;/.exec(raw);
  if (!m) return [];
  const out = [];
  const strRegex = /"([a-zA-Z0-9_]+)"/g;
  let sm;
  while ((sm = strRegex.exec(m[1])) !== null) {
    out.push(sm[1]);
  }
  return out;
}

/**
 * Extracts all command names registered inside `tauri::generate_handler![...]`.
 */
function extractRegisteredCommands(rustFilePath) {
  const abs = path.join(REPO_ROOT, rustFilePath);
  const raw = stripRustComments(fs.readFileSync(abs, 'utf8'));
  const commands = [];
  const handlerRegex = /tauri::generate_handler!\s*\[([\s\S]*?)\]/g;
  let match;
  while ((match = handlerRegex.exec(raw)) !== null) {
    const body = match[1];
    for (const part of body.split(',')) {
      const cleaned = part.trim().replace(/^#\[[^\]]*\]\s*/g, '');
      if (!cleaned) continue;
      const segments = cleaned.split('::');
      const name = segments[segments.length - 1].trim();
      if (/^[a-zA-Z_][a-zA-Z0-9_]*$/.test(name)) {
        commands.push(name);
      }
    }
  }
  return commands;
}

function collectTsFiles(dirPath, out = []) {
  if (!fs.existsSync(dirPath)) return out;
  for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
    if (IGNORED_DIRS.has(entry.name)) continue;
    const full = path.join(dirPath, entry.name);
    if (entry.isDirectory()) {
      collectTsFiles(full, out);
    } else if (
      entry.isFile() &&
      entry.name.endsWith('.ts') &&
      !entry.name.endsWith('.spec.ts') &&
      !entry.name.endsWith('.d.ts')
    ) {
      out.push(full);
    }
  }
  return out;
}

/**
 * Extracts all Tauri command names invoked via `invoke(...)` or `invokeCommand(...)`
 * including simple local string variable / ternary assignments passed to `invokeCommand(cmd, ...)`.
 */
function extractInvokedCommands(files) {
  const invoked = new Map(); // cmd -> Set<relPath>
  const record = (cmd, rel) => {
    if (!invoked.has(cmd)) invoked.set(cmd, new Set());
    invoked.get(cmd).add(rel);
  };

  for (const file of files) {
    const rel = path.relative(REPO_ROOT, file).replace(/\\/g, '/');
    const src = fs.readFileSync(file, 'utf8');

    // Direct literal: invokeCommand<T>('cmd_name' ...) or invoke<T>('cmd_name' ...)
    const directRegex =
      /\b(?:invokeCommand|invoke)\s*(?:<[\s\S]*?>)?\s*\(\s*['"]([a-zA-Z0-9_]+)['"]/g;
    let m;
    while ((m = directRegex.exec(src)) !== null) {
      record(m[1], rel);
    }

    // Variable command passed to invokeCommand(varName, ...): resolve string literals assigned to varName
    const varCallRegex =
      /\b(?:invokeCommand|invoke)\s*(?:<[\s\S]*?>)?\s*\(\s*([a-zA-Z_][a-zA-Z0-9_]*)\s*[,)]/g;
    while ((m = varCallRegex.exec(src)) !== null) {
      const varName = m[1];
      const assignRegex = new RegExp(`(?:const|let|var)\\s+${varName}\\b[^;\\n]*=([^;]+);`, 'g');
      let am;
      while ((am = assignRegex.exec(src)) !== null) {
        const rhs = am[1];
        // For ternary expressions `cond ? 'cmd_a' : 'cmd_b'`, only inspect branches after `?`
        const branchExpr = rhs.includes('?') ? rhs.slice(rhs.indexOf('?') + 1) : rhs;
        const strRegex = /['"]([a-z][a-z0-9_]+)['"]/g;
        let sm;
        while ((sm = strRegex.exec(branchExpr)) !== null) {
          record(sm[1], rel);
        }
      }
    }
  }

  return invoked;
}

function main() {
  const ideRustFile = 'apps/ide/src-tauri/src/lib.rs';
  const standaloneApps = [
    {
      name: 'super-editor-app',
      rustFile: 'apps/super-editor-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/super-editor-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/editor.ts',
      ],
    },
    {
      name: 'file-compare-app',
      rustFile: 'apps/file-compare-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/file-compare-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/diff.ts',
      ],
    },
    {
      name: 'git-browser-app',
      rustFile: 'apps/git-browser-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/git-browser-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/diff.ts',
        'packages/tauri-adapters/src/git.ts',
        'packages/tauri-adapters/src/git-clone.ts',
        'packages/tauri-adapters/src/git-hosting.ts',
      ],
    },
    {
      name: 'shell-app',
      rustFile: 'apps/shell-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/shell-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/shell.ts',
      ],
    },
  ];

  const ideRegistered = new Set(extractRegisteredCommands(ideRustFile));
  const allStandaloneRegistered = new Set();
  const forbiddenCommands = [];

  const checkForbidden = (cmd, source) => {
    for (const pattern of FORBIDDEN_COMMAND_PATTERNS) {
      if (pattern.test(cmd)) {
        forbiddenCommands.push(`${source}: forbidden mock/demo/sample command "${cmd}"`);
      }
    }
  };

  for (const cmd of ideRegistered) {
    checkForbidden(cmd, ideRustFile);
  }
  for (const app of standaloneApps) {
    const cmds = extractRegisteredCommands(app.rustFile);
    for (const cmd of cmds) {
      allStandaloneRegistered.add(cmd);
      checkForbidden(cmd, app.rustFile);
    }
  }

  // Collect all IDE + packages frontend TS files (excluding standalone-only apps)
  const ideTsFiles = [
    ...collectTsFiles(path.join(REPO_ROOT, 'apps/ide/src')),
    ...collectTsFiles(path.join(REPO_ROOT, 'packages')),
  ];
  const ideInvoked = extractInvokedCommands(ideTsFiles);

  // Commands exclusively used by standalone apps via packages/tauri-adapters/src/standalone.ts
  const STANDALONE_ONLY_COMMANDS = new Set([
    'get_cli_launch_context',
    'authorize_save_merge_dialog',
    'save_merge_output',
    'save_file_dialog',
    'set_window_title',
  ]);

  const deadIdeCommands = [];
  for (const cmd of ideRegistered) {
    if (!ideInvoked.has(cmd)) {
      deadIdeCommands.push(cmd);
    }
  }

  const missingIdeCommands = [];
  for (const [cmd, files] of ideInvoked.entries()) {
    if (!ideRegistered.has(cmd) && !STANDALONE_ONLY_COMMANDS.has(cmd)) {
      missingIdeCommands.push(`${cmd} (called in ${[...files].join(', ')})`);
    }
  }

  // Verify every standalone app has every command it directly invokes registered in its main.rs
  const missingStandaloneCommands = [];
  for (const app of standaloneApps) {
    const registered = new Set(extractRegisteredCommands(app.rustFile));
    const appFiles = [];
    for (const root of app.tsRoots) {
      const abs = path.join(REPO_ROOT, root);
      if (fs.existsSync(abs) && fs.statSync(abs).isFile()) {
        appFiles.push(abs);
      } else {
        collectTsFiles(abs, appFiles);
      }
    }
    const invoked = extractInvokedCommands(appFiles);
    for (const [cmd, files] of invoked.entries()) {
      // standalone.ts contains shared helpers (e.g. authorize_save_merge_dialog only used by file-compare-app)
      if (
        (cmd === 'authorize_save_merge_dialog' || cmd === 'save_merge_output') &&
        app.name !== 'file-compare-app'
      ) {
        continue;
      }
      if (!registered.has(cmd)) {
        missingStandaloneCommands.push(
          `${app.name}: unregistered command "${cmd}" called in ${[...files].join(', ')}`,
        );
      }
    }
  }

  // Audit Workspace Trust guards across all IDE and standalone bridge command modules
  const trustAuditDirs = [
    path.join(REPO_ROOT, 'apps/ide/src-tauri/src'),
    path.join(REPO_ROOT, 'apps/tauri-bridge/src'),
  ];
  const trustRustFiles = trustAuditDirs.flatMap((dir) => collectRustFiles(dir));
  const allCommandDefs = trustRustFiles.flatMap((file) => extractTauriCommandDefs(file));
  const defsByCommand = new Map();
  for (const def of allCommandDefs) {
    if (!defsByCommand.has(def.name)) defsByCommand.set(def.name, []);
    defsByCommand.get(def.name).push(def);
  }

  const trustViolations = [];
  for (const file of trustRustFiles) {
    const rel = path.relative(REPO_ROOT, file).replace(/\\/g, '/');
    const cleaned = stripRustComments(fs.readFileSync(file, 'utf8'));
    if (/\bensure_workspace_trusted\b/.test(cleaned)) {
      trustViolations.push(
        `${rel}: legacy ensure_workspace_trusted found; use crate::trust::require_trusted_workspace`,
      );
    }
  }

  const WELCOME_SAFE_ONBOARDING_COMMANDS = new Set([
    'onboarding_apply_editor_import',
    'onboarding_save_provider_key',
    'open_external_url',
    'git_hosting_list_accounts',
    'git_hosting_discover_cli_accounts',
    'git_hosting_add_token_account',
    'git_hosting_add_cli_account',
    'git_hosting_remove_account',
    'git_hosting_revalidate_account',
    'git_hosting_list_repositories',
  ]);

  for (const dangerousCmd of DANGEROUS_COMMANDS) {
    const defs = defsByCommand.get(dangerousCmd) ?? [];
    if (defs.length === 0) {
      trustViolations.push(
        `DANGEROUS_COMMANDS entry "${dangerousCmd}" has no matching #[tauri::command] definition`,
      );
      continue;
    }
    for (const def of defs) {
      if (CLONE_DESTINATION_COMMANDS.has(dangerousCmd)) {
        if (!/\brequire_authorized_clone_destination\s*\(/.test(def.body)) {
          trustViolations.push(
            `${def.file}: clone command "${def.name}" is missing the require_authorized_clone_destination guard`,
          );
        }
        continue;
      }
      const hasStandardGuard = /\brequire_trusted_(?:local_)?workspace(?:_or_active)?\s*\(/.test(
        def.body,
      );
      const hasWelcomeGuard =
        WELCOME_SAFE_ONBOARDING_COMMANDS.has(dangerousCmd) &&
        /\brequire_welcome_or_trusted_local_workspace\s*\(/.test(def.body);
      if (!hasStandardGuard && !hasWelcomeGuard) {
        trustViolations.push(
          `${def.file}: dangerous command "${def.name}" is missing require_trusted_workspace(_or_active) guard`,
        );
      }
    }
  }

  // No Tauri command may accept a caller-controlled `config_dir` parameter (prevents
  // WebView filesystem writes / trust-store redirects into arbitrary directories).
  for (const def of allCommandDefs) {
    if (/\b_?config_dir\b/.test(def.params)) {
      trustViolations.push(
        `${def.file}: command "${def.name}" must not accept caller config_dir argument (determine app config dir strictly in Rust)`,
      );
    }
  }

  for (const trustCmd of TRUST_MANAGEMENT_COMMANDS) {
    const defs = defsByCommand.get(trustCmd) ?? [];
    for (const def of defs) {
      if (
        trustCmd === 'security_trust_folder' &&
        !/\bconfirm_trust_folder_natively\s*\(/.test(def.body)
      ) {
        trustViolations.push(
          `${def.file}: security_trust_folder must enforce native OS confirmation via confirm_trust_folder_natively`,
        );
      }
      if (
        trustCmd === 'git_clone_authorize_parent' &&
        !/\bconfirm_clone_parent_natively\s*\(/.test(def.body)
      ) {
        trustViolations.push(
          `${def.file}: git_clone_authorize_parent must enforce native OS confirmation via confirm_clone_parent_natively`,
        );
      }
    }
  }

  for (const [clipboardCmd, guard] of SYSTEM_CLIPBOARD_COMMANDS) {
    const defs = defsByCommand.get(clipboardCmd) ?? [];
    if (defs.length === 0) {
      trustViolations.push(
        `SYSTEM_CLIPBOARD_COMMANDS entry "${clipboardCmd}" has no matching #[tauri::command] definition`,
      );
    }
    if (DANGEROUS_COMMANDS.has(clipboardCmd)) {
      trustViolations.push(`${clipboardCmd}: listed both as dangerous and as clipboard command`);
    }
    for (const def of defs) {
      if (!guard.test(def.body)) {
        trustViolations.push(
          `${def.file}: clipboard command "${def.name}" is missing its size guard (${guard.source})`,
        );
      }
    }
  }
  for (const def of allCommandDefs) {
    if (def.name.startsWith('clipboard_') && !SYSTEM_CLIPBOARD_COMMANDS.has(def.name)) {
      trustViolations.push(
        `${def.file}: clipboard command "${def.name}" is not classified in SYSTEM_CLIPBOARD_COMMANDS`,
      );
    }
  }
  const aclFiles = fs
    .readdirSync(path.join(REPO_ROOT, 'apps'), { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .flatMap((entry) =>
      ['capabilities', 'permissions'].flatMap((sub) => {
        const dir = path.join(REPO_ROOT, 'apps', entry.name, 'src-tauri', sub);
        if (!fs.existsSync(dir)) return [];
        return fs
          .readdirSync(dir)
          .filter((name) => name.endsWith('.json') || name.endsWith('.toml'))
          .map((name) => path.join(dir, name));
      }),
    );
  for (const file of aclFiles) {
    if (fs.readFileSync(file, 'utf8').includes('clipboard-manager:')) {
      trustViolations.push(
        `${path.relative(REPO_ROOT, file).replace(/\\/g, '/')}: grants clipboard-manager plugin commands to a WebView; use the size-checked clipboard_* commands`,
      );
    }
  }

  // Verify Tauri 2 AppManifest command list matches lib.rs generate_handler! and permissions/capabilities
  const manifestViolations = [];
  const manifestPath = 'apps/ide/src-tauri/src/command_manifest.rs';
  const manifestCmds = extractManifestCommands(manifestPath);
  if (manifestCmds === null) {
    manifestViolations.push(`${manifestPath}: missing AppManifest command list`);
  } else {
    const manifestSet = new Set(manifestCmds);
    for (const cmd of ideRegistered) {
      if (!manifestSet.has(cmd)) {
        manifestViolations.push(`${manifestPath}: missing IDE command "${cmd}" in APP_COMMANDS`);
      }
    }
    for (const cmd of manifestSet) {
      if (!ideRegistered.has(cmd)) {
        manifestViolations.push(`${manifestPath}: stale command "${cmd}" not in lib.rs handler`);
      }
    }

    // Verify permissions/main-ide.toml covers every command in APP_COMMANDS
    const mainPermPath = path.join(REPO_ROOT, 'apps/ide/src-tauri/permissions/main-ide.toml');
    if (!fs.existsSync(mainPermPath)) {
      manifestViolations.push('apps/ide/src-tauri/permissions/main-ide.toml: file missing');
    } else {
      const mainPermRaw = fs.readFileSync(mainPermPath, 'utf8');
      // Commands of the live color editor window only: the main window must not have them.
      const studioOnly = new Set([
        'theme_studio_send',
        'theme_studio_focus_main',
        'theme_studio_set_height',
        'theme_studio_pick_screen_color',
        'theme_studio_close',
      ]);
      for (const cmd of ideRegistered) {
        const allowId = `allow-${cmd.replace(/_/g, '-')}`;
        const granted = mainPermRaw.includes(`"${allowId}"`);
        if (studioOnly.has(cmd)) {
          if (granted) {
            manifestViolations.push(
              `apps/ide/src-tauri/permissions/main-ide.toml: "${allowId}" belongs to the color editor window only`,
            );
          }
        } else if (!granted) {
          manifestViolations.push(
            `apps/ide/src-tauri/permissions/main-ide.toml: missing "${allowId}"`,
          );
        }
      }
    }

    // Verify detached-editor.toml never grants dangerous non-editor commands
    const detachedPermPath = path.join(
      REPO_ROOT,
      'apps/ide/src-tauri/permissions/detached-editor.toml',
    );
    if (!fs.existsSync(detachedPermPath)) {
      manifestViolations.push('apps/ide/src-tauri/permissions/detached-editor.toml: file missing');
    } else {
      const detachedRaw = fs.readFileSync(detachedPermPath, 'utf8');
      const forbiddenInDetached = [
        'allow-shell-spawn-session',
        'allow-external-terminal-open',
        'allow-security-trust-folder',
        'allow-security-revoke-trust',
        'allow-ai-agent-run',
        'allow-mcp-start-server',
        'allow-mcp-call-tool',
        'allow-mcp-get-prompt',
        'allow-mcp-oauth-start',
        'allow-mcp-approve-project-server',
        'allow-mcp-import-external-servers',
        'allow-mcp-ide-server-set-write-tools',
        'allow-mcp-ide-server-respond-approval',
        'allow-acp-start-session',
        'allow-acp-send-prompt',
        'allow-acp-respond-permission',
        'allow-acp-save-registry-settings',
        'allow-acp-fetch-public-registry',
        'allow-acp-restart-session',
        'allow-agent-session-save-settings',
        'allow-agent-session-create-and-start',
        'allow-agent-session-start-multi',
        'allow-agent-session-send-prompt',
        'allow-agent-session-resume',
        'allow-agent-session-duplicate',
        'allow-agent-session-archive',
        'allow-agent-session-delete-worktree',
        'allow-agent-session-apply-review-decision',
        'allow-agent-session-send-inline-comment',
        'allow-agent-session-run-gates',
        'allow-agent-session-integrate',
        'allow-agent-session-create-pr',
        'allow-debug-start-session',
        'allow-debug-install-adapter',
        'allow-debug-uninstall-adapter',
        'allow-test-run-suite',
        'allow-test-start-live-watch',
        'allow-remote-bootstrap-server',
        'allow-remote-connect-workspace',
        'allow-remote-disconnect-workspace',
        'allow-remote-reconnect-workspace',
        'allow-remote-browse-host-dirs',
        'allow-remote-forward-port',
        'allow-remote-stop-forwarded-port',
        'allow-test-list-runners',
        'allow-docker-run-container',
        'allow-k8s-apply-yaml-live',
        'allow-k8s-scale-workload-live',
        'allow-remote-start-ssh-tunnel',
        'allow-marketplace-install-vsix',
        'allow-marketplace-run-wasm-sandbox',
        'allow-delete-fs-entry',
        'allow-git-push',
        'allow-git-clone-start',
        'allow-git-clone-authorize-parent',
        'allow-git-clone-pick-directory',
        'allow-git-clone-revoke-parent',
        'allow-git-hosting-list-accounts',
        'allow-git-hosting-discover-cli-accounts',
        'allow-git-hosting-add-token-account',
        'allow-git-hosting-add-cli-account',
        'allow-git-hosting-remove-account',
        'allow-git-hosting-revalidate-account',
        'allow-git-hosting-list-repositories',
        'allow-git-hosting-prepare-pull-request',
        'allow-git-hosting-create-pull-request',
        'allow-start-static-web-server',
        'allow-devtools-start-preview-server',
        'allow-save-appearance-settings',
        'allow-save-workspace-layout',
        'allow-save-keymap-config',
        'allow-save-ide-settings-doc',
        'allow-editor-tabs-save-settings',
        'allow-editor-file-type-override-set',
        'allow-editor-save-live-templates',
        'allow-editor-reset-completion-frecency',
        'allow-lsp-start-server',
        'allow-lsp-restart-server',
        'allow-lsp-apply-workspace-edit',
        'allow-lsp-respond-apply-edit',
        'allow-lsp-preview-workspace-edit',
        'allow-lsp-install-server',
        'allow-lsp-uninstall-server',
        'allow-lsp-save-user-custom-servers',
        'allow-lsp-approve-project-server',
        'allow-language-pack-set-enabled',
        'allow-language-pack-install-extension',
        'allow-language-pack-uninstall-extension',
        'allow-agent-session-get-settings',
        'allow-agent-session-save-settings',
        'allow-agent-session-list',
        'allow-agent-session-get',
        'allow-agent-session-subscribe-events',
        'allow-agent-session-create-and-start',
        'allow-agent-session-start-multi',
        'allow-agent-session-send-prompt',
        'allow-agent-session-stop',
        'allow-agent-session-resume',
        'allow-agent-session-duplicate',
        'allow-agent-session-archive',
        'allow-agent-session-delete-worktree',
        'allow-agent-session-get-review-diff',
        'allow-agent-session-apply-review-decision',
        'allow-agent-session-send-inline-comment',
        'allow-agent-session-run-gates',
        'allow-agent-session-integrate',
        'allow-agent-session-create-pr',
        'allow-ai-resolve-mention',
        'allow-ai-list-mention-candidates',
        'allow-ai-resolve-effective-rules',
        'allow-ai-load-user-rules',
        'allow-ai-save-user-rules',
        'allow-index-semantic-status',
        'allow-index-load-embedding-config',
        'allow-index-save-embedding-config',
        'allow-index-rebuild-semantic',
        'allow-index-hybrid-search',
        'allow-ai-chat-list-sessions',
        'allow-ai-chat-load-session',
        'allow-ai-chat-save-session',
        'allow-ai-chat-delete-session',
        'allow-ai-chat-search-sessions',
        'allow-ai-memory-list',
        'allow-ai-memory-save',
        'allow-ai-memory-delete',
        'allow-ai-inline-completion-status',
        'allow-ai-next-edit-predict',
        'allow-ai-stream-inline-edit',
        'allow-ai-git-generate-commit-message',
        'allow-ai-git-generate-pr-description',
        'allow-ai-git-explain-changes',
        'allow-ai-git-suggest-merge-resolution',
        'allow-ai-git-review-branch-diff',
        'allow-ai-terminal-explain-and-fix',
        'allow-editor-spell-add-word',
        'allow-release-save-settings',
        'allow-updater-check',
        'allow-updater-verify-and-stage',
        'allow-updater-install-and-restart',
        'allow-crash-report-export',
        'allow-crash-report-submit',
        'allow-crash-report-delete',
        'allow-ext-install-unified',
        'allow-ext-set-workspace-disabled',
        'allow-ext-host-snapshot',
        'allow-ext-host-activate-event',
        'allow-ext-host-execute-command',
        'allow-ext-host-analyze-document',
        'allow-ext-host-provide-completions',
        'allow-ext-host-provide-hover',
        'allow-ext-host-provide-code-actions',
        'allow-ext-host-chat-slash-command',
        'allow-ext-host-chat-context',
        'allow-ext-download-verified-binary',
        'allow-ext-registry-list-sources',
        'allow-ext-registry-save-sources',
        'allow-ext-registry-fetch-index',
        'allow-ext-registry-install-package',
        'allow-ext-workspace-recommendations',
        'allow-ext-audit-vsix-path',
        'allow-collab-list-network-interfaces',
        'allow-collab-host-start',
        'allow-collab-host-stop',
        'allow-collab-share-file',
        'allow-collab-approve-guest',
        'allow-collab-reject-guest',
        'allow-collab-set-participant-role',
        'allow-collab-kick-participant',
        'allow-collab-send-chat',
        'allow-collab-spotlight-all',
        'allow-collab-update-ignore-pattern',
        'allow-collab-guest-join',
        'allow-collab-guest-leave',
        'allow-collab-open-shared-file',
        'allow-collab-list-shared-workspace-files',
        'allow-collab-search-shared-workspace',
        'allow-collab-rename-shared-file',
        'allow-collab-share-terminal',
        'allow-collab-set-terminal-write',
        'allow-collab-terminal-write',
        'allow-collab-share-agent-session',
        'allow-collab-list-shared-agent-sessions',
        'allow-i18n-detect-os-locale',
        'allow-i18n-set-native-menu-locale',
        'allow-settings-sync-get-config',
        'allow-settings-sync-save-config',
        'allow-settings-sync-export-profile-json',
        'allow-settings-sync-export-profile-file',
        'allow-settings-sync-preview-import-json',
        'allow-settings-sync-import-profile-json',
        'allow-settings-sync-import-profile-file',
        'allow-settings-sync-run',
        'allow-settings-sync-resolve-conflict',
        'allow-onboarding-get-state',
        'allow-onboarding-complete',
        'allow-onboarding-preview-editor-import',
        'allow-onboarding-apply-editor-import',
        'allow-onboarding-save-provider-key',
      ];
      for (const forbidden of forbiddenInDetached) {
        if (detachedRaw.includes(`"${forbidden}"`)) {
          manifestViolations.push(
            `apps/ide/src-tauri/permissions/detached-editor.toml: forbidden permission "${forbidden}"`,
          );
        }
      }
    }

    // Verify IDE capabilities never grant IPC access to remote/preview origins
    const capsDir = path.join(REPO_ROOT, 'apps/ide/src-tauri/capabilities');
    if (fs.existsSync(capsDir)) {
      if (fs.existsSync(path.join(capsDir, 'default.json'))) {
        manifestViolations.push(
          'apps/ide/src-tauri/capabilities/default.json: legacy wildcard capability must not exist',
        );
      }
      for (const entry of fs.readdirSync(capsDir)) {
        if (!entry.endsWith('.json')) continue;
        const capJson = JSON.parse(fs.readFileSync(path.join(capsDir, entry), 'utf8'));
        if (capJson.remote !== undefined) {
          manifestViolations.push(
            `apps/ide/src-tauri/capabilities/${entry}: capabilities must not grant remote/preview origin IPC access`,
          );
        }
      }
    }
  }

  // Verify Tauri 2 AppManifest, explicit permissions, and local-only capabilities for all 4 standalone apps
  const standaloneManifestChecks = [
    {
      app: 'super-editor-app',
      rustFile: 'apps/super-editor-app/src-tauri/src/main.rs',
      slug: 'super-editor',
    },
    {
      app: 'file-compare-app',
      rustFile: 'apps/file-compare-app/src-tauri/src/main.rs',
      slug: 'file-compare',
    },
    {
      app: 'git-browser-app',
      rustFile: 'apps/git-browser-app/src-tauri/src/main.rs',
      slug: 'git-browser',
    },
    { app: 'shell-app', rustFile: 'apps/shell-app/src-tauri/src/main.rs', slug: 'shell' },
  ];
  for (const sa of standaloneManifestChecks) {
    const baseDir = `apps/${sa.app}/src-tauri`;
    const registered = new Set(extractRegisteredCommands(sa.rustFile));
    const saManifestPath = `${baseDir}/src/command_manifest.rs`;
    const saManifestCmds = extractManifestCommands(saManifestPath);
    if (saManifestCmds === null) {
      manifestViolations.push(`${saManifestPath}: missing standalone AppManifest command list`);
      continue;
    }
    const saManifestSet = new Set(saManifestCmds);
    for (const cmd of registered) {
      if (!saManifestSet.has(cmd)) {
        manifestViolations.push(`${saManifestPath}: missing standalone command "${cmd}"`);
      }
    }
    for (const cmd of saManifestSet) {
      if (!registered.has(cmd)) {
        manifestViolations.push(`${saManifestPath}: stale standalone command "${cmd}"`);
      }
    }
    const buildRsPath = path.join(REPO_ROOT, `${baseDir}/build.rs`);
    const buildRsRaw = fs.existsSync(buildRsPath) ? fs.readFileSync(buildRsPath, 'utf8') : '';
    if (!buildRsRaw.includes('AppManifest::new().commands(APP_COMMANDS)')) {
      manifestViolations.push(
        `${baseDir}/build.rs: missing AppManifest::new().commands(APP_COMMANDS)`,
      );
    }
    const permPath = path.join(REPO_ROOT, `${baseDir}/permissions/main-window.toml`);
    if (!fs.existsSync(permPath)) {
      manifestViolations.push(`${baseDir}/permissions/main-window.toml: file missing`);
    } else {
      const permRaw = fs.readFileSync(permPath, 'utf8');
      for (const cmd of registered) {
        const allowId = `allow-${cmd.replace(/_/g, '-')}`;
        if (!permRaw.includes(`"${allowId}"`)) {
          manifestViolations.push(`${baseDir}/permissions/main-window.toml: missing "${allowId}"`);
        }
      }
    }
    const saCapsDir = path.join(REPO_ROOT, `${baseDir}/capabilities`);
    if (fs.existsSync(path.join(saCapsDir, 'default.json'))) {
      manifestViolations.push(
        `${baseDir}/capabilities/default.json: replace with explicit main-window.json`,
      );
    }
    const mainCapPath = path.join(saCapsDir, 'main-window.json');
    if (!fs.existsSync(mainCapPath)) {
      manifestViolations.push(`${baseDir}/capabilities/main-window.json: file missing`);
    } else {
      const capJson = JSON.parse(fs.readFileSync(mainCapPath, 'utf8'));
      if (capJson.local !== true || capJson.remote !== undefined) {
        manifestViolations.push(
          `${baseDir}/capabilities/main-window.json: must set local: true without remote origins`,
        );
      }
      if (
        !Array.isArray(capJson.permissions) ||
        !capJson.permissions.includes(`${sa.slug}-main-all`)
      ) {
        manifestViolations.push(
          `${baseDir}/capabilities/main-window.json: missing "${sa.slug}-main-all" permission`,
        );
      }
    }
  }

  // Verify debug-only `desktop-e2e` harness can NEVER leak into default or release builds
  const ideCargoToml = fs.readFileSync(
    path.join(REPO_ROOT, 'apps/ide/src-tauri/Cargo.toml'),
    'utf8',
  );
  if (/^\s*default\s*=\s*\[[^\]]*desktop-e2e/m.test(ideCargoToml)) {
    manifestViolations.push(
      'apps/ide/src-tauri/Cargo.toml: `desktop-e2e` feature must NEVER be in `default` features',
    );
  }
  const ideLibRs = fs.readFileSync(path.join(REPO_ROOT, ideRustFile), 'utf8');
  if (
    !ideLibRs.includes('#[cfg(all(not(debug_assertions), feature = "desktop-e2e"))]') ||
    !ideLibRs.includes('compile_error!')
  ) {
    manifestViolations.push(
      `${ideRustFile}: missing compile_error! guard preventing \`desktop-e2e\` in release builds`,
    );
  }
  const e2eHarnessPath = path.join(REPO_ROOT, 'apps/ide/src-tauri/src/e2e_harness.rs');
  if (fs.existsSync(e2eHarnessPath)) {
    const harnessRaw = stripRustComments(fs.readFileSync(e2eHarnessPath, 'utf8'));
    if (/#\[tauri::command\]/.test(harnessRaw)) {
      manifestViolations.push(
        'apps/ide/src-tauri/src/e2e_harness.rs: debug harness must not register production #[tauri::command] items',
      );
    }
  }

  // Prompt 018 regression guard: no frontend code may send full-text `lsp_did_change`
  // over IPC or convert LSP positions client-side via `toLspPos`.
  const lspArchitectureViolations = [];
  for (const file of ideTsFiles) {
    const rel = path.relative(REPO_ROOT, file).replace(/\\/g, '/');
    if (rel.startsWith('packages/tauri-adapters/src/generated/')) continue;
    const src = fs.readFileSync(file, 'utf8');
    if (/\blsp_did_(?:open|change|save|close)\b/.test(src)) {
      lspArchitectureViolations.push(
        `${rel}: legacy frontend LSP document-sync IPC call found (sync runs strictly in Rust)`,
      );
    }
    if (/\btoLspPos\b/.test(src)) {
      lspArchitectureViolations.push(
        `${rel}: forbidden frontend LSP position helper \`toLspPos\` found (conversions live strictly in crates/dc-lsp)`,
      );
    }
  }

  // Prompt 033: every native menu entry (`apps/ide/src-tauri/src/menu.rs`) is an action of the
  // catalog with a registered handler and EN/DE titles. The native menu only emits the action
  // id (`dc://menu-action`), so an id without handler would be a dead menu entry.
  const menuParityViolations = [];
  const menuRsPath = path.join(REPO_ROOT, 'apps/ide/src-tauri/src/menu.rs');
  if (fs.existsSync(menuRsPath)) {
    const menuRs = fs.readFileSync(menuRsPath, 'utf8');
    const testIdx = menuRs.indexOf('#[cfg(test)]');
    const menuProd = stripRustComments(testIdx === -1 ? menuRs : menuRs.slice(0, testIdx));
    const menuIds = [...menuProd.matchAll(/\bitem\(\s*"([A-Za-z0-9_.]+)"/g)].map((m) => m[1]);
    const readUiKit = (rel) =>
      fs.readFileSync(path.join(REPO_ROOT, 'packages/ui-kit/src', rel), 'utf8');
    const definitions =
      readUiKit('actions/action-catalog.service.ts') +
      readUiKit('actions/bookmark-actions.ts') +
      readUiKit('actions/code-actions.ts') +
      readUiKit('actions/edit-actions.ts') +
      readUiKit('actions/file-actions.ts') +
      readUiKit('actions/git-actions.ts') +
      readUiKit('actions/navigate-actions.ts') +
      readUiKit('actions/notebook-actions.ts') +
      readUiKit('actions/tools-actions.ts') +
      readUiKit('actions/view-actions.ts') +
      readUiKit('actions/window-help-actions.ts');
    const actionCatalogsByLocale = [
      ['EN', readUiKit('i18n/catalogs/en-actions.ts')],
      ['DE', readUiKit('i18n/catalogs/de-actions.ts')],
      ['FR', readUiKit('i18n/catalogs/fr-actions.ts')],
      ['ES', readUiKit('i18n/catalogs/es-actions.ts')],
      ['PL', readUiKit('i18n/catalogs/pl-actions.ts')],
      ['RU', readUiKit('i18n/catalogs/ru-actions.ts')],
    ];
    const handlerIds = new Set();
    for (const file of ideTsFiles) {
      if (file.endsWith('.spec.ts')) continue;
      const src = fs.readFileSync(file, 'utf8');
      for (const m of src.matchAll(/registerHandler\(\s*['"]([A-Za-z0-9_.]+)['"]/g)) {
        handlerIds.add(m[1]);
      }
    }
    if (menuIds.length === 0) {
      menuParityViolations.push('apps/ide/src-tauri/src/menu.rs: no native menu items found');
    }
    for (const id of menuIds) {
      if (!definitions.includes(`id: '${id}'`)) {
        menuParityViolations.push(`${id}: native menu entry without ActionDefinition`);
      }
      if (!handlerIds.has(id)) {
        menuParityViolations.push(`${id}: native menu entry without registered handler`);
      }
      const missingLocales = actionCatalogsByLocale
        .filter(([, src]) => !src.includes(`'action.${id}'`))
        .map(([loc]) => loc);
      if (missingLocales.length > 0) {
        menuParityViolations.push(
          `${id}: native menu entry missing action title in ${missingLocales.join('/')}`,
        );
      }
    }
  }

  const failures = [];
  if (menuParityViolations.length > 0) {
    failures.push(`Native menu / action catalog parity (${menuParityViolations.length}):`);
    for (const msg of menuParityViolations) failures.push(`  - ${msg}`);
  }
  if (forbiddenCommands.length > 0) {
    failures.push(`Forbidden mock/demo/sample commands (${forbiddenCommands.length}):`);
    for (const msg of forbiddenCommands) failures.push(`  - ${msg}`);
  }
  if (deadIdeCommands.length > 0) {
    failures.push(
      `Dead unregistered-caller Rust commands in ${ideRustFile} (${deadIdeCommands.length}):`,
    );
    for (const cmd of deadIdeCommands.sort()) failures.push(`  - ${cmd}`);
  }
  if (missingIdeCommands.length > 0) {
    failures.push(`Frontend invokes missing Rust commands in IDE (${missingIdeCommands.length}):`);
    for (const msg of missingIdeCommands.sort()) failures.push(`  - ${msg}`);
  }
  if (missingStandaloneCommands.length > 0) {
    failures.push(
      `Standalone app invokes missing Rust commands (${missingStandaloneCommands.length}):`,
    );
    for (const msg of missingStandaloneCommands) failures.push(`  - ${msg}`);
  }
  if (trustViolations.length > 0) {
    failures.push(`Workspace Trust guard violations (${trustViolations.length}):`);
    for (const msg of trustViolations) failures.push(`  - ${msg}`);
  }
  if (manifestViolations.length > 0) {
    failures.push(`Tauri AppManifest synchronization errors (${manifestViolations.length}):`);
    for (const msg of manifestViolations) failures.push(`  - ${msg}`);
  }
  if (lspArchitectureViolations.length > 0) {
    failures.push(
      `LSP Rust-sync / position boundary violations (${lspArchitectureViolations.length}):`,
    );
    for (const msg of lspArchitectureViolations) failures.push(`  - ${msg}`);
  }

  if (failures.length > 0) {
    console.error('IPC wiring check FAILED:\n' + failures.join('\n'));
    process.exit(1);
  }

  console.log(
    `IPC wiring check PASSED: ${ideRegistered.size} IDE Rust commands + ${allStandaloneRegistered.size} standalone commands verified across ${ideTsFiles.length} frontend files (0 dead, 0 missing, 0 mock/demo, ${DANGEROUS_COMMANDS.size} dangerous commands trust-guarded).`,
  );
}

main();
