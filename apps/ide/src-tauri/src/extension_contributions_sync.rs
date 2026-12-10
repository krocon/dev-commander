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

fn is_safe_server_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    if validate_extension_process_program(trimmed).is_ok() {
        return true;
    }
    // Allow an existing absolute executable path (e.g. IDE-downloaded verified binary).
    let path = Path::new(trimmed);
    path.is_absolute() && path.is_file() && !trimmed.contains("..")
}

fn resolve_command_with_download(
    cfg: &Path,
    ext_id: &str,
    server_id: &str,
    raw_command: &str,
    binary_name_hint: Option<&str>,
) -> String {
    let bin_name = binary_name_hint
        .filter(|s| !s.trim().is_empty())
        .or_else(|| Path::new(raw_command).file_name().and_then(|n| n.to_str()))
        .unwrap_or(raw_command);
    if let Some(downloaded) = find_downloaded_extension_binary(cfg, ext_id, server_id, bin_name) {
        return downloaded.to_string_lossy().into_owned();
    }
    raw_command.trim().to_string()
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
            if ls.id.trim().is_empty() || !is_safe_server_command(&cmd) {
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
        let cmd =
            resolve_command_with_download(cfg, &srv.extension_id, &srv.id, &srv.command, None);
        if srv.id.trim().is_empty() || !is_safe_server_command(&cmd) {
            continue;
        }
        if seen_lsp_ids.insert(srv.id.clone()) {
            lsp_specs.push(CustomLspServerSpec {
                id: srv.id.clone(),
                name: format!("{} ({})", srv.id, srv.extension_id),
                command: cmd,
                args: srv.args.clone(),
                languages: Vec::new(),
                file_extensions: Vec::new(),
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
            if dap.id.trim().is_empty() || !is_safe_server_command(&cmd) {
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
        let cmd =
            resolve_command_with_download(cfg, &srv.extension_id, &srv.id, &srv.command, None);
        if srv.id.trim().is_empty() || !is_safe_server_command(&cmd) {
            continue;
        }
        if seen_dap_ids.insert(srv.id.clone()) {
            dap_entries.push(ExtensionDebugAdapterEntry {
                id: srv.id.clone(),
                display_name: format!("{} ({})", srv.id, srv.extension_id),
                adapter_type: srv.id.clone(),
                languages: Vec::new(),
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
    let mut runner_descriptors = Vec::new();
    let mut seen_runner_ids: BTreeSet<String> = BTreeSet::new();
    for status in list_language_packs() {
        if !status.manifest.enabled {
            continue;
        }
        for spec in &status.manifest.test_runners {
            if validate_language_pack_test_runner(spec).is_ok()
                && seen_runner_ids.insert(spec.id.clone())
            {
                runner_descriptors.push(crate::test_runner_helpers::descriptor_from_pack_runner(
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
                runner_descriptors.push(crate::test_runner_helpers::descriptor_from_pack_runner(
                    owner_lang, spec,
                ));
            }
        }
    }
    if let Ok(mut reg) = global_test_runner_registry().write() {
        reg.sync_language_pack_runners(runner_descriptors);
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
mod tests {
    use super::*;
    use crate::commands::BackendState;
    use crate::extension_host_commands::{
        check_local_workspace_trusted, resolve_declared_binary_download_hosts,
    };
    use dc_ext::{
        install_unified_extension, load_unified_manifest_from_dir,
        set_extension_workspace_disabled, uninstall_unified_extension,
    };
    use tempfile::TempDir;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .expect("repo root")
            .to_path_buf()
    }

    /// [HOCH-1] Verifies ALL extension points (`languageServers`, `debugAdapters`, standalone
    /// `testRunners`, `mcpServers`, `acpAgents`, AND WIT `configure-server`) sync cleanly into
    /// their real target engine registries and vanish on uninstall, workspace-disable, and Restricted Mode.
    #[test]
    fn hoch1_syncs_all_extension_points_to_target_engines_and_cleans_up_on_disable_or_restricted() {
        let tmp = TempDir::new().expect("tempdir");
        let cfg = tmp.path().join("cfg");
        let ws = tmp.path().join("ws");
        fs::create_dir_all(&ws).expect("ws");

        // 1. Install `extensions/reference-lang-pack` (`dcm-lsp` + bundled `dcm-schema-check`).
        let ref_lp = repo_root().join("extensions").join("reference-lang-pack");
        let (lp_manifest, _) = load_unified_manifest_from_dir(&ref_lp).expect("load lang pack");
        install_unified_extension(&cfg, &ref_lp, true, true, &lp_manifest.permissions)
            .expect("install ref lang pack");

        // 2. Install a multi-contribution extension with NO `languagePacks`:
        //    standalone `testRunners`, `debugAdapters`, `mcpServers`, `acpAgents`, plus WASM security-probe.
        let multi_src = tmp.path().join("multi-ext");
        let probe_wasm = repo_root()
            .join("crates/dc-ext/tests/fixtures/security-probe/wasm/security_probe.wasm");
        fs::create_dir_all(multi_src.join("wasm")).expect("wasm");
        fs::copy(&probe_wasm, multi_src.join("wasm/security_probe.wasm")).expect("copy wasm");
        fs::write(
            multi_src.join("dc-extension.toml"),
            r#"
id = "acme.multi-points"
name = "Acme Multi Extension Points"
version = "1.0.0"
publisher = "acme"
description = "Exercises DAP, standalone test runner, MCP, ACP, and WIT configure-server"
license = "MIT"
activationEvents = ["onStartup"]
permissions = ["wasmExecution", "spawnLanguageServer", "debugAdapter", "testRunner", "mcpServer", "acpAgent"]

[engines]
devCommander = ">=0.1.0"

[wasm]
entry = "wasm/security_probe.wasm"
witWorld = "dev-commander:extension/extension@1.0.0"

[[contributes.commands]]
id = "probe.configureServer"
title = "Probe Configure Server"

[[contributes.debugAdapters]]
id = "acme-dap"
label = "Acme Custom DAP"
adapterType = "lldb-dap"
languages = ["rust"]
command = "lldb-dap"
args = ["--stdio"]

[[contributes.testRunners]]
id = "acme-standalone-runner"
displayName = "Acme Standalone Runner"
configMarkers = ["acme.toml"]
filePatterns = ["**/*.acme"]
program = "cargo"
runArgs = ["test"]
outputFormat = "genericLine"

[[contributes.mcpServers]]
id = "acme-mcp"
name = "Acme MCP Tool Server"
command = "node"
args = ["mcp.js"]

[[contributes.acpAgents]]
id = "acme-acp"
name = "Acme External Agent"
command = "node"
args = ["acp.js"]
"#,
        )
        .expect("write multi manifest");
        let (multi_manifest, _) = load_unified_manifest_from_dir(&multi_src).expect("load multi");
        install_unified_extension(&cfg, &multi_src, true, true, &multi_manifest.permissions)
            .expect("install multi");

        // Trigger WIT `host::configure-server` from `acme.multi-points` (registers `probe-lsp`).
        let discovered =
            dc_ext::discover_extensions_unified(&cfg, Some(&ws), None, true).expect("discover");
        let host = ExtensionHostManager::new();
        host.activate_for_event(&discovered, "onStartup", &ws, &cfg, true)
            .expect("activate");
        host.execute_command(
            &discovered,
            "probe.configureServer",
            "clangd",
            None,
            &ws,
            &cfg,
            true,
        )
        .expect("wit configure_server");

        // Sync ALL extension points in Trusted Mode.
        sync_all_extension_contributions(&cfg, Some(&ws), true, Some(&host), None);

        // Verify LSP (019): `dcm-lsp` AND WIT `probe-lsp` appear in registry AND effective custom servers!
        let lsp_statuses =
            dc_lsp::registry::list_lsp_registry_statuses(&cfg.join("lsp-servers"), &ws, true, None)
                .expect("lsp registry");
        assert!(
            lsp_statuses.iter().any(|s| s.id == "dcm-lsp"),
            "dcm-lsp missing"
        );
        assert!(
            lsp_statuses.iter().any(|s| s.id == "probe-lsp"),
            "WIT probe-lsp missing"
        );
        let effective_lsp = dc_lsp::effective_custom_servers_for_workspace(&cfg, &ws, true)
            .expect("effective custom lsp");
        assert!(effective_lsp.iter().any(|s| s.id == "dcm-lsp"));
        assert!(effective_lsp.iter().any(|s| s.id == "probe-lsp"));

        // Verify DAP (020): `acme-dap` appears in registry & detected adapters!
        let dap_statuses =
            dc_debug::list_adapter_registry_with_env(&ws, None, None, &[], "macos-arm64")
                .expect("dap registry");
        assert!(dap_statuses.iter().any(|a| a.id == "acme-dap"));
        assert!(
            dc_debug::list_extension_detected_debug_adapters(None)
                .iter()
                .any(|a| a.adapter_id.as_deref() == Some("acme-dap"))
        );

        // Verify Test Runners (025): standalone `acme-standalone-runner` appears in global registry!
        {
            let reg = global_test_runner_registry().read().expect("test reg");
            assert!(
                reg.get_custom_adapter("acme-standalone-runner").is_some(),
                "standalone extension test runner must be registered"
            );
        }

        // Verify MCP (014): `ext:acme.multi-points:acme-mcp` appears in `load_mcp_servers` AND is NOT persisted on `save_mcp_servers`!
        let mcp_list = dc_mcp::load_mcp_servers(&cfg).expect("load mcp");
        assert!(
            mcp_list
                .iter()
                .any(|s| s.id == "ext:acme.multi-points:acme-mcp")
        );
        dc_mcp::save_mcp_servers(&cfg, &mcp_list).expect("save excludes ext:*");
        let saved_raw =
            fs::read_to_string(cfg.join(dc_mcp::MCP_SERVERS_FILE_NAME)).expect("read saved mcp");
        assert!(!saved_raw.contains("ext:acme.multi-points:acme-mcp"));

        // Verify ACP (013): `ext:acme.multi-points:acme-acp` appears in `discover_agents`!
        let acp_list = dc_acp::discover_agents(&cfg, Some(&ws)).expect("acp discover");
        assert!(
            acp_list
                .iter()
                .any(|a| a.id == "ext:acme.multi-points:acme-acp")
        );

        // Workspace-disable `acme.multi-points` -> its DAP/TestRunner/MCP/ACP disappear while `dcm-lsp` stays!
        set_extension_workspace_disabled(&cfg, &ws, "acme.multi-points", true)
            .expect("disable for workspace");
        let _ = host.unload_extension("acme.multi-points");
        sync_all_extension_contributions(&cfg, Some(&ws), true, Some(&host), None);
        assert!(dc_debug::list_extension_debug_adapters().is_empty());
        assert!(dc_mcp::list_extension_mcp_servers().is_empty());
        assert!(dc_acp::list_extension_acp_agents().is_empty());
        assert!(
            dc_lsp::custom::list_extension_lsp_servers()
                .iter()
                .any(|s| s.id == "dcm-lsp")
        );
        assert!(
            global_test_runner_registry()
                .read()
                .expect("reg")
                .get_custom_adapter("acme-standalone-runner")
                .is_none()
        );

        // Restricted Mode (`workspace_trusted = false`) clears EVERYTHING fail-closed!
        sync_all_extension_contributions(&cfg, Some(&ws), false, Some(&host), None);
        assert!(dc_lsp::custom::list_extension_lsp_servers().is_empty());
        assert!(dc_debug::list_extension_debug_adapters().is_empty());
        assert!(dc_mcp::list_extension_mcp_servers().is_empty());
        assert!(dc_acp::list_extension_acp_agents().is_empty());

        // Re-sync trusted then uninstall `dev-commander.reference-lang-pack` -> `dcm-lsp` vanishes cleanly!
        sync_all_extension_contributions(&cfg, Some(&ws), true, Some(&host), None);
        assert!(
            dc_lsp::custom::list_extension_lsp_servers()
                .iter()
                .any(|s| s.id == "dcm-lsp")
        );
        uninstall_unified_extension(&cfg, "dev-commander.reference-lang-pack", Some(&host))
            .expect("uninstall");
        sync_all_extension_contributions(&cfg, Some(&ws), true, Some(&host), None);
        assert!(
            !dc_lsp::custom::list_extension_lsp_servers()
                .iter()
                .any(|s| s.id == "dcm-lsp")
        );
    }

    /// [HOCH-2 + MITTEL-4] Verifies `resolve_declared_binary_download_hosts` includes declared
    /// redirect hosts for `reference-lang-pack` AND strictly rejects undeclared URLs even on allowed hosts!
    #[test]
    fn hoch2_and_mittel4_binary_download_allowlist_and_strict_artifact_matching() {
        let tmp = TempDir::new().expect("tempdir");
        let cfg = tmp.path().join("cfg");
        let ws = tmp.path().join("ws");
        fs::create_dir_all(&ws).expect("ws");

        let ref_lp = repo_root().join("extensions").join("reference-lang-pack");
        let (lp_manifest, _) = load_unified_manifest_from_dir(&ref_lp).expect("load");
        install_unified_extension(&cfg, &ref_lp, true, true, &lp_manifest.permissions)
            .expect("install");

        let host = ExtensionHostManager::new();
        let hosts = resolve_declared_binary_download_hosts(
            &cfg,
            Some(&ws),
            &host,
            "dev-commander.reference-lang-pack",
            "https://github.com/clangd/clangd/releases/download/19.1.2/clangd-mac-19.1.2.zip",
            "d3b329b3f58602c57ca6501d255147af1bccad3691b1cb0c12c258fcd2da1be3",
        )
        .expect("declared reference-lang-pack artifact must resolve");
        assert!(hosts.iter().any(|h| h == "github.com"));
        assert!(hosts.iter().any(|h| h == "objects.githubusercontent.com"));
        assert!(
            hosts
                .iter()
                .any(|h| h == "release-assets.githubusercontent.com")
        );

        // Undeclared URL on github.com MUST be rejected with PermissionDenied!
        let undeclared_err = resolve_declared_binary_download_hosts(
            &cfg,
            Some(&ws),
            &host,
            "dev-commander.reference-lang-pack",
            "https://github.com/evil/repo/releases/download/v1/malware.bin",
            &"a".repeat(64),
        )
        .expect_err("undeclared URL must be rejected");
        assert_eq!(undeclared_err.code, dc_core::DcErrorCode::PermissionDenied);
    }

    /// [MITTEL-4] `check_local_workspace_trusted` checks BOTH active workspace AND explicit path.
    #[test]
    fn mittel4_check_local_workspace_trusted_requires_both_active_and_explicit_paths() {
        let tmp = TempDir::new().expect("tempdir");
        let untrusted_a = tmp.path().join("untrusted-a");
        let untrusted_b = tmp.path().join("untrusted-b");
        fs::create_dir_all(&untrusted_a).expect("a");
        fs::create_dir_all(&untrusted_b).expect("b");

        let state = BackendState::default();
        state.set_active_workspace_root(Some(untrusted_a.clone()));
        assert!(!check_local_workspace_trusted(
            Some(untrusted_b.to_str().expect("utf8")),
            &state
        ));
        assert!(!check_local_workspace_trusted(None, &state));
    }

    use std::fs;
}
