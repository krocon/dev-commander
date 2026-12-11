//! Productive multi-engine contribution synchronizer for Prompt 027 (`dc-extension.toml`/`.json`
//! and WIT `host::configure-server`).
//!
//! Bridges enabled unified extensions into ALL target IDE subsystems and removes them cleanly
//! on uninstall, disable, workspace-disable, or Restricted Mode:
//! - Prompt `019` Language Packs (`dc-editor-core`) + open editor buffer reload
//! - Prompt `019` LSP Servers (`dc-lsp` registry, detection, and `LspOrchestrator` custom servers)
//! - Prompt `020` DAP Debug Adapters (`dc-debug` registry & discovery)
//! - Prompt `025` Declarative Test Runners (`dc-test` registry — both bundled & standalone!)
//! - Prompt `014` MCP Servers (`dc-mcp`, strictly in Trusted Mode with command validation)
//! - Prompt `013` ACP External Agents (`dc-acp`, strictly in Trusted Mode with command validation)

use dc_acp::{AcpAgentDescriptor, AcpAgentSource};
use dc_debug::ExtensionDebugAdapterEntry;
use dc_editor_core::{EditorSessionStore, list_language_packs, validate_language_pack_test_runner};
use dc_ext::{
    ExtensionHostManager, ExtensionPermission, ExtensionServerConfigDto, InstalledExtension,
    discover_extensions_unified, sync_language_packs_into_registry,
    validate_extension_process_program,
};
use dc_lsp::CustomLspServerSpec;
use dc_mcp::{McpAuthKind, McpServerConfig, McpServerSource, McpTransportKind};
use dc_test::global_test_runner_registry;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Resolves a verified downloaded binary inside `<cfg>/extensions/binaries/<ext>/<srv>/` if present.
pub(crate) fn find_downloaded_extension_binary(
    cfg: &Path,
    extension_id: &str,
    server_id: &str,
    binary_name: &str,
) -> Option<PathBuf> {
    let safe_ext = extension_id.replace(['/', '\\', '.'], "_");
    let safe_srv = server_id.replace(['/', '\\', '.'], "_");
    let dir = cfg
        .join("extensions")
        .join("binaries")
        .join(safe_ext)
        .join(safe_srv);
    if !dir.is_dir() {
        return None;
    }
    let direct = dir.join(binary_name);
    if direct.is_file() {
        return Some(direct);
    }
    find_file_named_recursive(&dir, binary_name, 0)
}

fn find_file_named_recursive(dir: &Path, target_name: &str, depth: usize) -> Option<PathBuf> {
    if depth > 6 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        if p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == target_name)
        {
            return Some(p);
        }
        if p.is_dir()
            && let Some(found) = find_file_named_recursive(&p, target_name, depth + 1)
        {
            return Some(found);
        }
    }
    None
}

/// Validates a resolved server/adapter command:
/// - Bare binary names must pass `validate_extension_process_program` (blocks shells, path separators, metacharacters).
/// - Absolute paths are ONLY allowed when canonically confined inside `<config_dir>/extensions/binaries/`
///   AND the executable's own filename passes `validate_extension_process_program`!
pub(crate) fn is_safe_server_command(cmd: &str, config_dir: &Path) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    if validate_extension_process_program(trimmed).is_ok() {
        return true;
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() || trimmed.contains("..") {
        return false;
    }
    let binaries_root = config_dir.join("extensions").join("binaries");
    let Ok(canonical_root) = dc_core::canonicalize(&binaries_root) else {
        return false;
    };
    let Ok(canonical_bin) = dc_core::canonicalize(path) else {
        return false;
    };
    if !canonical_bin.starts_with(&canonical_root) || !canonical_bin.is_file() {
        return false;
    }
    let Some(file_name) = canonical_bin.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    validate_extension_process_program(file_name).is_ok()
}

fn resolve_command_with_download(
    cfg: &Path,
    ext_id: &str,
    server_id: &str,
    raw_command: &str,
    binary_name_hint: Option<&str>,
) -> String {
    let trimmed = raw_command.trim();
    // Never substitute a downloaded binary when the declared raw command itself fails bare-binary checks.
    if validate_extension_process_program(trimmed).is_err() {
        return trimmed.to_string();
    }
    let bin_name = binary_name_hint
        .map(str::trim)
        .filter(|s| !s.is_empty() && validate_extension_process_program(s).is_ok())
        .unwrap_or(trimmed);
    if let Some(downloaded) = find_downloaded_extension_binary(cfg, ext_id, server_id, bin_name) {
        return downloaded.to_string_lossy().into_owned();
    }
    trimmed.to_string()
}

fn derive_wit_server_languages_and_extensions(
    owner: Option<&InstalledExtension>,
    server_id: &str,
) -> (Vec<String>, Vec<String>) {
    let Some(ext) = owner else {
        return (Vec::new(), Vec::new());
    };
    let mut langs = BTreeSet::new();
    let mut exts = BTreeSet::new();

    let matching_ls: Vec<_> = ext
        .manifest
        .contributes
        .language_servers
        .iter()
        .filter(|ls| ls.id.eq_ignore_ascii_case(server_id))
        .collect();
    let ls_iter: Box<dyn Iterator<Item = _>> = if matching_ls.is_empty() {
        Box::new(ext.manifest.contributes.language_servers.iter())
    } else {
        Box::new(matching_ls.into_iter())
    };
    for ls in ls_iter {
        for l in &ls.languages {
            if !l.trim().is_empty() {
                langs.insert(l.trim().to_string());
            }
        }
    }

    for pack in &ext.manifest.contributes.language_packs {
        if !pack.id.trim().is_empty() {
            langs.insert(pack.id.trim().to_string());
        }
        for e in &pack.file_associations.extensions {
            let clean = e.trim().trim_start_matches('.');
            if !clean.is_empty() {
                exts.insert(clean.to_string());
            }
        }
        for f in &pack.file_associations.filenames {
            if !f.trim().is_empty() {
                exts.insert(f.trim().to_string());
            }
        }
    }

    for lc in &ext.manifest.contributes.languages {
        if !lc.id.trim().is_empty() {
            langs.insert(lc.id.trim().to_string());
        }
        for e in &lc.extensions {
            let clean = e.trim().trim_start_matches('.');
            if !clean.is_empty() {
                exts.insert(clean.to_string());
            }
        }
        for f in &lc.filenames {
            if !f.trim().is_empty() {
                exts.insert(f.trim().to_string());
            }
        }
    }

    for ev in &ext.manifest.activation_events {
        let trimmed = ev.trim();
        if let Some(lang) = trimmed.strip_prefix("onLanguage:") {
            let clean = lang.trim();
            if !clean.is_empty() && clean != "*" {
                langs.insert(clean.to_string());
            }
        } else if let Some(pat) = trimmed.strip_prefix("onFilePattern:") {
            let base = pat.trim().rsplit('/').next().unwrap_or("").trim();
            if let Some(suffix) = base.strip_prefix("*.") {
                if !suffix.is_empty() && !suffix.contains(['*', '?', '[', ']']) {
                    exts.insert(suffix.to_string());
                }
            } else if !base.is_empty() && !base.contains(['*', '?', '[', ']']) {
                exts.insert(base.to_string());
            }
        }
    }

    let lang_vec: Vec<String> = langs.into_iter().collect();
    for derived in file_extensions_for_languages(ext, &lang_vec) {
        exts.insert(derived);
    }
    (lang_vec, exts.into_iter().collect())
}

fn file_extensions_for_languages(ext: &InstalledExtension, languages: &[String]) -> Vec<String> {
    let mut exts = BTreeSet::new();
    for lang in languages {
        for pack in &ext.manifest.contributes.language_packs {
            if pack.id.eq_ignore_ascii_case(lang) {
                for e in &pack.file_associations.extensions {
                    exts.insert(e.trim_start_matches('.').to_string());
                }
                for f in &pack.file_associations.filenames {
                    exts.insert(f.clone());
                }
            }
        }
        for lc in &ext.manifest.contributes.languages {
            if lc.id.eq_ignore_ascii_case(lang) {
                for e in &lc.extensions {
                    exts.insert(e.trim_start_matches('.').to_string());
                }
            }
        }
    }
    exts.into_iter().collect()
}

/// Authoritative synchronization point keeping ALL target engines (`dc-editor-core`, `dc-lsp`,
/// `dc-debug`, `dc-test`, `dc-mcp`, `dc-acp`) in sync with active extensions and Workspace Trust.
pub fn sync_all_extension_contributions(
    cfg: &Path,
    workspace_root: Option<&Path>,
    workspace_trusted: bool,
    host: Option<&ExtensionHostManager>,
    editors: Option<&Arc<EditorSessionStore>>,
) {
    let _ = sync_language_packs_into_registry(cfg);
    if let Some(ed) = editors {
        crate::editor_commands::reload_all_open_buffer_language_packs(ed);
    }

    if !workspace_trusted {
        dc_lsp::custom::sync_extension_lsp_servers(Vec::new());
        dc_debug::sync_extension_debug_adapters(Vec::new());
        dc_mcp::sync_extension_mcp_servers(Vec::new());
        dc_acp::sync_extension_acp_agents(Vec::new());
        if let Ok(mut reg) = global_test_runner_registry().write() {
            reg.sync_language_pack_runners(Vec::new());
            reg.sync_extension_runners(Vec::new());
        }
        return;
    }

    let extensions =
        discover_extensions_unified(cfg, workspace_root, None, true).unwrap_or_default();
    let active_exts: Vec<&InstalledExtension> =
        extensions.iter().filter(|e| e.valid && e.enabled).collect();
    let wit_servers: Vec<ExtensionServerConfigDto> = host
        .and_then(|h| h.active_server_configs().ok())
        .unwrap_or_default();

    // 1. Prompt 019: Extension LSP Servers (manifest + WIT `configure-server` kind=="lsp")
    let mut lsp_specs: Vec<CustomLspServerSpec> = Vec::new();
    let mut seen_lsp_ids: BTreeSet<String> = BTreeSet::new();
    for ext in &active_exts {
        if !ext
            .manifest
            .permissions
            .contains(&ExtensionPermission::SpawnLanguageServer)
        {
            continue;
        }
        for ls in &ext.manifest.contributes.language_servers {
            let cmd = resolve_command_with_download(
                cfg,
                &ext.manifest.id,
                &ls.id,
                &ls.command,
                ls.download.as_ref().and_then(|d| d.binary_name.as_deref()),
            );
            if ls.id.trim().is_empty() || !is_safe_server_command(&cmd, cfg) {
                continue;
            }
            if seen_lsp_ids.insert(ls.id.clone()) {
                lsp_specs.push(CustomLspServerSpec {
                    id: ls.id.clone(),
                    name: if ls.name.trim().is_empty() {
                        ls.id.clone()
                    } else {
                        ls.name.clone()
                    },
                    command: cmd,
                    args: ls.args.clone(),
                    languages: ls.languages.clone(),
                    file_extensions: file_extensions_for_languages(ext, &ls.languages),
                    root_markers: Vec::new(),
                    initialization_options: Value::Null,
                    env: BTreeMap::new(),
                    enabled: true,
                });
            }
        }
    }
    for srv in &wit_servers {
        if !srv.kind.eq_ignore_ascii_case("lsp") {
            continue;
        }
        let owner_ext = active_exts
            .iter()
            .copied()
            .find(|e| e.manifest.id == srv.extension_id);
        if !owner_ext.is_some_and(|e| {
            e.manifest
                .permissions
                .contains(&ExtensionPermission::SpawnLanguageServer)
        }) {
            continue;
        }
        let cmd =
            resolve_command_with_download(cfg, &srv.extension_id, &srv.id, &srv.command, None);
        if srv.id.trim().is_empty() || !is_safe_server_command(&cmd, cfg) {
            continue;
        }
        let (languages, file_extensions) =
            derive_wit_server_languages_and_extensions(owner_ext, &srv.id);
        if seen_lsp_ids.insert(srv.id.clone()) {
            lsp_specs.push(CustomLspServerSpec {
                id: srv.id.clone(),
                name: format!("{} ({})", srv.id, srv.extension_id),
                command: cmd,
                args: srv.args.clone(),
                languages,
                file_extensions,
                root_markers: Vec::new(),
                initialization_options: Value::Null,
                env: srv.env.clone(),
                enabled: true,
            });
        }
    }
    dc_lsp::custom::sync_extension_lsp_servers(lsp_specs);

    // 2. Prompt 020: Extension DAP Debug Adapters (manifest + WIT `configure-server` kind=="dap")
    let mut dap_entries: Vec<ExtensionDebugAdapterEntry> = Vec::new();
    let mut seen_dap_ids: BTreeSet<String> = BTreeSet::new();
    for ext in &active_exts {
        if !ext
            .manifest
            .permissions
            .contains(&ExtensionPermission::DebugAdapter)
        {
            continue;
        }
        for dap in &ext.manifest.contributes.debug_adapters {
            let cmd = resolve_command_with_download(
                cfg,
                &ext.manifest.id,
                &dap.id,
                &dap.command,
                dap.download.as_ref().and_then(|d| d.binary_name.as_deref()),
            );
            if dap.id.trim().is_empty() || !is_safe_server_command(&cmd, cfg) {
                continue;
            }
            if seen_dap_ids.insert(dap.id.clone()) {
                let (dl_url, dl_sha) = dap
                    .download
                    .as_ref()
                    .map(|d| {
                        let first_plat = d.platforms.first();
                        (
                            d.url.clone().or_else(|| first_plat.map(|p| p.url.clone())),
                            d.sha256
                                .clone()
                                .or_else(|| first_plat.map(|p| p.sha256.clone())),
                        )
                    })
                    .unwrap_or((None, None));
                dap_entries.push(ExtensionDebugAdapterEntry {
                    id: dap.id.clone(),
                    display_name: if dap.label.trim().is_empty() {
                        dap.id.clone()
                    } else {
                        dap.label.clone()
                    },
                    adapter_type: dap.adapter_type.clone(),
                    languages: dap.languages.clone(),
                    command: cmd,
                    args: dap.args.clone(),
                    env: BTreeMap::new(),
                    download_url: dl_url,
                    download_sha256: dl_sha,
                    extension_id: ext.manifest.id.clone(),
                });
            }
        }
    }
    for srv in &wit_servers {
        if !srv.kind.eq_ignore_ascii_case("dap") {
            continue;
        }
        let owner_ext = active_exts
            .iter()
            .copied()
            .find(|e| e.manifest.id == srv.extension_id);
        if !owner_ext.is_some_and(|e| {
            e.manifest
                .permissions
                .contains(&ExtensionPermission::DebugAdapter)
        }) {
            continue;
        }
        let cmd =
            resolve_command_with_download(cfg, &srv.extension_id, &srv.id, &srv.command, None);
        if srv.id.trim().is_empty() || !is_safe_server_command(&cmd, cfg) {
            continue;
        }
        let (languages, _) = derive_wit_server_languages_and_extensions(owner_ext, &srv.id);
        if seen_dap_ids.insert(srv.id.clone()) {
            dap_entries.push(ExtensionDebugAdapterEntry {
                id: srv.id.clone(),
                display_name: format!("{} ({})", srv.id, srv.extension_id),
                adapter_type: srv.id.clone(),
                languages,
                command: cmd,
                args: srv.args.clone(),
                env: srv.env.clone(),
                download_url: srv.download_url.clone(),
                download_sha256: srv.sha256.clone(),
                extension_id: srv.extension_id.clone(),
            });
        }
    }
    dc_debug::sync_extension_debug_adapters(dap_entries);

    // 3. Prompt 025: Declarative Test Runners (Language Packs + standalone `contributes.testRunners`)
    let mut pack_runners = Vec::new();
    let mut extension_runners = Vec::new();
    let mut seen_runner_ids: BTreeSet<String> = BTreeSet::new();
    for status in list_language_packs() {
        if !status.manifest.enabled {
            continue;
        }
        for spec in &status.manifest.test_runners {
            if validate_language_pack_test_runner(spec).is_ok()
                && seen_runner_ids.insert(spec.id.clone())
            {
                pack_runners.push(crate::test_runner_helpers::descriptor_from_pack_runner(
                    &status.manifest.id,
                    spec,
                ));
            }
        }
    }
    for ext in &active_exts {
        if !ext
            .manifest
            .permissions
            .contains(&ExtensionPermission::TestRunner)
        {
            continue;
        }
        let owner_lang = ext
            .manifest
            .contributes
            .language_packs
            .first()
            .map(|p| p.id.as_str())
            .or_else(|| {
                ext.manifest
                    .contributes
                    .languages
                    .first()
                    .map(|l| l.id.as_str())
            })
            .unwrap_or(ext.manifest.id.as_str());
        for spec in &ext.manifest.contributes.test_runners {
            if validate_language_pack_test_runner(spec).is_ok()
                && seen_runner_ids.insert(spec.id.clone())
            {
                extension_runners.push(crate::test_runner_helpers::descriptor_from_pack_runner(
                    owner_lang, spec,
                ));
            }
        }
    }
    if let Ok(mut reg) = global_test_runner_registry().write() {
        // Separate syncs: re-syncing the language packs alone keeps the extension runners.
        reg.sync_language_pack_runners(pack_runners);
        reg.sync_extension_runners(extension_runners);
    }

    // 4. Prompt 014: Extension MCP Servers (Trusted Mode only + strict command validation)
    let mut mcp_servers: Vec<McpServerConfig> = Vec::new();
    let mut seen_mcp_ids: BTreeSet<String> = BTreeSet::new();
    for ext in &active_exts {
        if !ext
            .manifest
            .permissions
            .contains(&ExtensionPermission::McpServer)
        {
            continue;
        }
        for mcp in &ext.manifest.contributes.mcp_servers {
            if mcp.id.trim().is_empty() || validate_extension_process_program(&mcp.command).is_err()
            {
                continue;
            }
            let scoped_id = format!("ext:{}:{}", ext.manifest.id, mcp.id);
            if seen_mcp_ids.insert(scoped_id.clone()) {
                mcp_servers.push(McpServerConfig {
                    id: scoped_id,
                    name: if mcp.name.trim().is_empty() {
                        mcp.id.clone()
                    } else {
                        mcp.name.clone()
                    },
                    command: mcp.command.trim().to_string(),
                    args: mcp.args.clone(),
                    enabled: true,
                    expose_ide_context_opt_in: false,
                    transport: McpTransportKind::Stdio,
                    url: None,
                    env: BTreeMap::new(),
                    headers: BTreeMap::new(),
                    auth_kind: McpAuthKind::None,
                    bearer_token_env_var: None,
                    oauth: None,
                    source: McpServerSource::User,
                });
            }
        }
    }
    dc_mcp::sync_extension_mcp_servers(mcp_servers);

    // 5. Prompt 013: Extension ACP Agents (Trusted Mode only + strict command validation)
    let mut acp_agents: Vec<AcpAgentDescriptor> = Vec::new();
    let mut seen_acp_ids: BTreeSet<String> = BTreeSet::new();
    for ext in &active_exts {
        if !ext
            .manifest
            .permissions
            .contains(&ExtensionPermission::AcpAgent)
        {
            continue;
        }
        for agent in &ext.manifest.contributes.acp_agents {
            if agent.id.trim().is_empty()
                || validate_extension_process_program(&agent.command).is_err()
            {
                continue;
            }
            let scoped_id = format!("ext:{}:{}", ext.manifest.id, agent.id);
            if seen_acp_ids.insert(scoped_id.clone()) {
                let resolved = dc_acp::find_executable_in_path(&agent.command);
                let installed = resolved.is_some();
                acp_agents.push(AcpAgentDescriptor {
                    id: scoped_id,
                    name: if agent.name.trim().is_empty() {
                        agent.id.clone()
                    } else {
                        agent.name.clone()
                    },
                    description: agent.description.clone().unwrap_or_else(|| {
                        format!("Contributed by extension '{}'", ext.manifest.id)
                    }),
                    version: Some(ext.manifest.version.clone()),
                    source: AcpAgentSource::UserConfig,
                    command: agent.command.trim().to_string(),
                    args: agent.args.clone(),
                    env: BTreeMap::new(),
                    installed,
                    available: installed,
                    resolved_binary: resolved.map(|p| p.to_string_lossy().into_owned()),
                    install_hint: agent
                        .auth_hint
                        .clone()
                        .unwrap_or_else(|| format!("Provided by extension '{}'", ext.manifest.id)),
                    homepage: None,
                    requires_runtime: None,
                    runtime_available: true,
                    requires_workspace_trust: true,
                });
            }
        }
    }
    dc_acp::sync_extension_acp_agents(acp_agents);
}

#[cfg(test)]
#[path = "extension_contributions_sync_tests.rs"]
pub(crate) mod tests;
