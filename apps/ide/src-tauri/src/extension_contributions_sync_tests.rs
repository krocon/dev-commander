use super::*;
use crate::commands::BackendState;
use crate::debug_test_http_commands::{
    resolve_launch_adapter_kind, resolve_launch_debug_adapter_with_env,
};
use crate::extension_host_commands::{
    check_local_workspace_trusted, resolve_declared_binary_download_hosts,
};
use dc_debug::{DebugAdapterKind, LaunchConfiguration};
use dc_ext::{
    install_unified_extension, load_unified_manifest_from_dir, set_extension_workspace_disabled,
    uninstall_unified_extension,
};
use std::fs;
use std::sync::Mutex;
use tempfile::TempDir;

/// Serializes tests mutating process-wide extension contribution registries (`dc-lsp`, `dc-debug`,
/// `dc-mcp`, `dc-acp`, `dc-test`).
pub(crate) static SYNC_TEST_LOCK: Mutex<()> = Mutex::new(());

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
    let _guard = SYNC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    let probe_wasm =
        repo_root().join("crates/dc-ext/tests/fixtures/security-probe/wasm/security_probe.wasm");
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
activationEvents = ["onStartup", "onLanguage:rust", "onFilePattern:*.rs"]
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
    let wit_lsp = effective_lsp
        .iter()
        .find(|s| s.id == "probe-lsp")
        .expect("WIT probe-lsp in effective custom servers");
    assert!(
        wit_lsp.matches_document(Some(Path::new("src/main.rs")), Some("rust")),
        "WIT configure-server LSP must derive languages/extensions and match documents"
    );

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
    // Listing the runners re-syncs the language pack runners; the extension runner must stay.
    crate::test_runner_helpers::sync_language_pack_test_runners();
    assert!(
        dc_test::resolve_custom_test_runner("acme-standalone-runner").is_some(),
        "listing test runners must keep the extension test runner"
    );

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

/// [HOCH-B] `is_safe_server_command` rejects `/bin/sh`, `/bin/bash`, arbitrary absolute paths,
/// AND shell-named binaries even inside `<cfg>/extensions/binaries/`, while accepting genuine
/// non-shell downloaded binaries confined inside `<cfg>/extensions/binaries/`.
#[test]
fn hoch_b_is_safe_server_command_blocks_system_shells_and_allows_confined_binaries() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = tmp.path().join("cfg");
    let confined_dir = cfg
        .join("extensions")
        .join("binaries")
        .join("acme_ext")
        .join("srv");
    fs::create_dir_all(&confined_dir).expect("mkdir confined");
    let outside_bin = tmp.path().join("arbitrary-tool");
    fs::write(&outside_bin, b"#!/bin/sh\n").expect("write outside");
    let confined_ok = confined_dir.join("dcm-lsp");
    fs::write(&confined_ok, b"binary").expect("write dcm-lsp");
    let confined_shell = confined_dir.join("sh");
    fs::write(&confined_shell, b"binary").expect("write sh");

    for forbidden in [
        "/bin/sh",
        "/bin/bash",
        "/usr/bin/python3",
        "sh",
        "bash",
        outside_bin.to_str().expect("utf8"),
        confined_shell.to_str().expect("utf8"),
    ] {
        assert!(
            !is_safe_server_command(forbidden, &cfg),
            "is_safe_server_command MUST reject '{forbidden}'"
        );
    }

    assert!(
        is_safe_server_command("clangd", &cfg),
        "safe bare binary name must be allowed"
    );
    assert!(
        is_safe_server_command(confined_ok.to_str().expect("utf8"), &cfg),
        "confined non-shell binary under <cfg>/extensions/binaries/ must be allowed"
    );
}

/// [MITTEL-A] Verifies:
/// 1. Extension DAP adapter is resolved in the `debug_start_session` launch path (`resolve_launch_adapter_kind`
///    + `resolve_launch_debug_adapter_with_env`).
/// 2. Untrusted workspaces receive ZERO extension DAP/ACP entries even when global stores are populated.
/// 3. WIT `configure-server` LSP derives non-empty `languages` & `file_extensions` so `matches_document` is `true`.
#[test]
fn mittel_a_extension_dap_launch_untrusted_filtering_and_wit_lsp_matching() {
    let _guard = SYNC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDir::new().expect("tempdir");
    let cfg = tmp.path().join("cfg");
    let ws = tmp.path().join("ws");
    let untrusted_ws = tmp.path().join("untrusted-ws");
    fs::create_dir_all(&ws).expect("ws");
    fs::create_dir_all(&untrusted_ws).expect("untrusted");

    // Place a real downloaded DAP binary under `<cfg>/extensions/binaries/acme_dap_ext/acme-dap/`.
    let bin_dir = cfg
        .join("extensions")
        .join("binaries")
        .join("acme_dap_ext")
        .join("acme-dap");
    fs::create_dir_all(&bin_dir).expect("mkdir bin");
    let dap_bin = bin_dir.join("acme-dap-bin");
    fs::write(&dap_bin, b"#!/bin/sh\n").expect("write dap bin");

    // Populate global extension DAP + ACP stores (simulating an active trusted workspace).
    dc_debug::sync_extension_debug_adapters(vec![ExtensionDebugAdapterEntry {
        id: "acme-dap".to_string(),
        display_name: "Acme DAP".to_string(),
        adapter_type: "acme-dap".to_string(),
        languages: vec!["rust".to_string()],
        command: dap_bin.to_string_lossy().into_owned(),
        args: vec!["--stdio".to_string()],
        env: BTreeMap::new(),
        download_url: None,
        download_sha256: None,
        extension_id: "acme.dap-ext".to_string(),
    }]);
    dc_acp::sync_extension_acp_agents(vec![AcpAgentDescriptor {
        id: "ext:acme.dap-ext:acme-acp".to_string(),
        name: "Acme ACP".to_string(),
        description: "Extension ACP".to_string(),
        version: Some("1.0.0".to_string()),
        source: AcpAgentSource::UserConfig,
        command: "node".to_string(),
        args: vec!["acp.js".to_string()],
        env: BTreeMap::new(),
        installed: true,
        available: true,
        resolved_binary: None,
        install_hint: String::new(),
        homepage: None,
        requires_runtime: None,
        runtime_available: true,
        requires_workspace_trust: true,
    }]);

    // 1. `debug_start_session` launch resolution finds `acme-dap` when trusted!
    let launch_cfg: LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "Launch Acme",
        "type": "acme-dap",
        "request": "launch",
        "program": "app"
    }))
    .expect("launch cfg");
    let kind = resolve_launch_adapter_kind(&launch_cfg, true)
        .expect("trusted launch must resolve extension DAP kind");
    let resolved =
        resolve_launch_debug_adapter_with_env(&ws, None, &launch_cfg.r#type, kind, true, None)
            .expect("debug_start_session path must resolve available extension DAP adapter");
    assert_eq!(resolved.adapter_id.as_deref(), Some("acme-dap"));
    assert_eq!(resolved.command, dap_bin);

    // 2. Untrusted workspace gets ZERO extension DAP/ACP entries despite populated global stores!
    assert!(resolve_launch_adapter_kind(&launch_cfg, false).is_none());
    let untrusted_launch = resolve_launch_debug_adapter_with_env(
        &untrusted_ws,
        None,
        "acme-dap",
        DebugAdapterKind::LldbDap,
        false,
        None,
    );
    assert!(
        untrusted_launch
            .as_ref()
            .is_none_or(|a| a.adapter_id.as_deref() != Some("acme-dap")),
        "untrusted workspace must never resolve extension DAP adapter"
    );
    let untrusted_dap_reg = dc_debug::list_adapter_registry_with_env_and_trust(
        &untrusted_ws,
        None,
        None,
        &[],
        "macos-arm64",
        false,
    )
    .expect("dap registry untrusted");
    assert!(
        !untrusted_dap_reg.iter().any(|a| a.id == "acme-dap"),
        "untrusted DAP registry must exclude extension adapters"
    );
    let untrusted_acp = dc_acp::discover_agents_with_trust(&cfg, Some(&untrusted_ws), false)
        .expect("acp untrusted");
    assert!(
        !untrusted_acp
            .iter()
            .any(|a| a.id == "ext:acme.dap-ext:acme-acp"),
        "untrusted ACP discovery must exclude extension agents"
    );

    // Clean up global stores.
    dc_debug::sync_extension_debug_adapters(Vec::new());
    dc_acp::sync_extension_acp_agents(Vec::new());

    // 3. WIT `configure-server` LSP derives non-empty `languages` & `file_extensions` and matches files!
    let wit_ext_src = tmp.path().join("wit-lsp-ext");
    let probe_wasm =
        repo_root().join("crates/dc-ext/tests/fixtures/security-probe/wasm/security_probe.wasm");
    fs::create_dir_all(wit_ext_src.join("wasm")).expect("wasm");
    fs::copy(&probe_wasm, wit_ext_src.join("wasm/security_probe.wasm")).expect("copy wasm");
    fs::write(
        wit_ext_src.join("dc-extension.toml"),
        r#"
id = "acme.wit-lsp"
name = "Acme WIT LSP"
version = "1.0.0"
publisher = "acme"
description = "Registers LSP dynamically via WIT configure-server"
license = "MIT"
activationEvents = ["onStartup", "onLanguage:toml", "onFilePattern:*.toml"]
permissions = ["wasmExecution", "spawnLanguageServer"]

[engines]
devCommander = ">=0.1.0"

[wasm]
entry = "wasm/security_probe.wasm"
witWorld = "dev-commander:extension/extension@1.0.0"

[[contributes.commands]]
id = "probe.configureServer"
title = "Configure Server"
"#,
    )
    .expect("write wit lsp manifest");
    let (m, _) = load_unified_manifest_from_dir(&wit_ext_src).expect("load");
    install_unified_extension(&cfg, &wit_ext_src, true, true, &m.permissions).expect("install");

    let discovered =
        dc_ext::discover_extensions_unified(&cfg, Some(&ws), None, true).expect("disc");
    let host = ExtensionHostManager::new();
    host.activate_for_event(&discovered, "onStartup", &ws, &cfg, true)
        .expect("activate");
    host.execute_command(
        &discovered,
        "probe.configureServer",
        "taplo",
        None,
        &ws,
        &cfg,
        true,
    )
    .expect("configure_server");
    sync_all_extension_contributions(&cfg, Some(&ws), true, Some(&host), None);

    let synced_lsps = dc_lsp::custom::list_extension_lsp_servers();
    let probe_lsp = synced_lsps
        .iter()
        .find(|s| s.id == "probe-lsp")
        .expect("probe-lsp must be synced");
    assert!(probe_lsp.languages.iter().any(|l| l == "toml"));
    assert!(probe_lsp.file_extensions.iter().any(|e| e == "toml"));
    assert!(probe_lsp.matches_document(Some(Path::new("Cargo.toml")), None));
    assert!(probe_lsp.matches_document(None, Some("toml")));
    assert!(!probe_lsp.matches_document(Some(Path::new("main.py")), Some("python")));

    // Clear global LSP store afterwards.
    sync_all_extension_contributions(&cfg, Some(&ws), false, Some(&host), None);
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

/// [MITTEL-1] Extension DAP resolution matches `adapter_type != id` precisely and NEVER falls
/// back to system `lldb-dap` when a registered extension adapter is unavailable.
#[test]
fn mittel1_extension_dap_resolution_matches_adapter_type_and_never_falls_back_to_system_lldb_dap() {
    let _guard = SYNC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().join("ws");
    let fake_path_dir = tmp.path().join("fake-path");
    fs::create_dir_all(&ws).expect("ws");
    fs::create_dir_all(&fake_path_dir).expect("fake-path");

    // Provide a real executable fake system `lldb-dap` in PATH AND a real `zig-dap-bin`.
    let fake_lldb = fake_path_dir.join("lldb-dap");
    let fake_zig = fake_path_dir.join("zig-dap-bin");
    fs::write(&fake_lldb, b"#!/bin/sh\n").expect("write lldb-dap");
    fs::write(&fake_zig, b"#!/bin/sh\n").expect("write zig-dap-bin");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&fake_lldb, fs::Permissions::from_mode(0o755)).expect("chmod lldb");
        fs::set_permissions(&fake_zig, fs::Permissions::from_mode(0o755)).expect("chmod zig");
    }
    let path_os = fake_path_dir.as_os_str();

    dc_debug::sync_extension_debug_adapters(vec![
        ExtensionDebugAdapterEntry {
            id: "zig-ext-dap".to_string(),
            display_name: "Zig Extension DAP".to_string(),
            adapter_type: "zig-debug".to_string(),
            languages: vec!["zig".to_string()],
            command: fake_zig.to_string_lossy().into_owned(),
            args: vec!["--stdio".to_string()],
            env: BTreeMap::new(),
            download_url: None,
            download_sha256: None,
            extension_id: "acme.zig-dap".to_string(),
        },
        ExtensionDebugAdapterEntry {
            id: "missing-ext-dap".to_string(),
            display_name: "Missing Extension DAP".to_string(),
            adapter_type: "missing-debug".to_string(),
            languages: vec!["zig".to_string()],
            command: "definitely-not-installed-dap-xyz-999".to_string(),
            args: Vec::new(),
            env: BTreeMap::new(),
            download_url: None,
            download_sha256: None,
            extension_id: "acme.missing-dap".to_string(),
        },
    ]);

    // 1. Launch with `type = "zig-debug"` (`adapter_type != id`) MUST select `zig-ext-dap`, NOT system `lldb-dap`!
    let zig_cfg: LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "Debug Zig",
        "type": "zig-debug",
        "request": "launch",
        "program": "app"
    }))
    .expect("zig cfg");
    let zig_kind = resolve_launch_adapter_kind(&zig_cfg, true).expect("zig kind");
    let resolved_zig = resolve_launch_debug_adapter_with_env(
        &ws,
        None,
        &zig_cfg.r#type,
        zig_kind,
        true,
        Some(path_os),
    )
    .expect("zig-ext-dap must resolve");
    assert_eq!(resolved_zig.adapter_id.as_deref(), Some("zig-ext-dap"));
    assert_eq!(resolved_zig.command, fake_zig);

    // 2. Launch with `type = "missing-debug"` (registered extension whose binary is missing)
    //    MUST return `None` (`NotFound`) and NEVER fall back to system `lldb-dap`!
    let missing_cfg: LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "Debug Missing",
        "type": "missing-debug",
        "request": "launch",
        "program": "app"
    }))
    .expect("missing cfg");
    let missing_kind = resolve_launch_adapter_kind(&missing_cfg, true).expect("missing kind");
    let resolved_missing = resolve_launch_debug_adapter_with_env(
        &ws,
        None,
        &missing_cfg.r#type,
        missing_kind,
        true,
        Some(path_os),
    );
    assert!(
        resolved_missing.is_none(),
        "unavailable extension DAP must return None (NotFound), never system lldb-dap, got: {resolved_missing:?}"
    );

    dc_debug::sync_extension_debug_adapters(Vec::new());
}

/// [NIEDRIG-3] `dc_mcp::load_mcp_servers_with_trust` excludes cached extension MCP servers (`ext:*`)
/// in Restricted Mode (`workspace_trusted == false`).
#[test]
fn niedrig3_load_mcp_servers_with_trust_excludes_extension_servers_in_restricted_mode() {
    let _guard = SYNC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDir::new().expect("tempdir");
    let cfg = tmp.path().join("cfg");
    fs::create_dir_all(&cfg).expect("cfg");

    dc_mcp::sync_extension_mcp_servers(vec![McpServerConfig {
        id: "ext:acme.test:mcp".to_string(),
        name: "Acme Ext MCP".to_string(),
        command: "node".to_string(),
        args: vec!["server.js".to_string()],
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
    }]);

    let trusted_list = dc_mcp::load_mcp_servers_with_trust(&cfg, true).expect("trusted mcp");
    assert!(trusted_list.iter().any(|s| s.id == "ext:acme.test:mcp"));

    let untrusted_list = dc_mcp::load_mcp_servers_with_trust(&cfg, false).expect("untrusted mcp");
    assert!(
        !untrusted_list.iter().any(|s| s.id.starts_with("ext:")),
        "Restricted Mode must return 0 extension MCP servers"
    );

    dc_mcp::sync_extension_mcp_servers(Vec::new());
}
