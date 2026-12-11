//! Audit regression tests for Prompt 027 (`HOCH-3`, `HOCH-4`, `MITTEL-2`, `MITTEL-3`, `MITTEL-4`).

use dc_core::DcErrorCode;
use dc_ext::{
    ComponentExecutionPolicy, DEFAULT_WASM_FUEL, DEFAULT_WASM_MEMORY_BYTES,
    DEFAULT_WASM_TIMEOUT_MS, ExtensionDocumentSnapshot, ExtensionFsScope, ExtensionHostManager,
    ExtensionPermission, ExtensionPositionDto, ExtensionSource, MAX_WASM_FUEL,
    SharedComponentEngine, audit_extracted_vsix_dir, call_component_analyze_document,
    call_component_chat_slash_command, call_component_code_actions, call_component_completions,
    call_component_execute_command, call_component_hover, discover_extensions_unified,
    install_unified_extension, load_unified_manifest_from_dir, materialize_verified_binary,
    preview_unified_extension_source, publish_extension_to_registry, resolve_installed_vsix_dir,
    set_extension_workspace_disabled, uninstall_unified_extension,
    validate_extension_text_edit_path, validate_unified_manifest,
    write_declarative_bridge_for_vsix, write_extension_fs_file,
};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tempfile::TempDir;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo")
        .to_path_buf()
}

fn security_probe_wasm_bytes() -> Vec<u8> {
    let wasm = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("security-probe")
        .join("wasm")
        .join("security_probe.wasm");
    fs::read(&wasm).expect("read compiled security_probe.wasm")
}

fn todo_linter_dir() -> PathBuf {
    repo_root().join("extensions").join("reference-todo-linter")
}

fn lang_pack_dir() -> PathBuf {
    repo_root().join("extensions").join("reference-lang-pack")
}

/// [HOCH-3] Protects `.dcaiignore`, `.aiignore`, `.dc/**`, and `.git/**` from extension writes.
#[test]
fn hoch3_blocks_extension_writes_to_protected_config_and_git_paths() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().join("ws");
    let ext_data = tmp.path().join("ext-data");
    fs::create_dir_all(ws.join(".dc")).expect("mkdir .dc");
    fs::create_dir_all(ws.join(".git").join("hooks")).expect("mkdir .git/hooks");
    fs::write(ws.join(".dcaiignore"), ".env\n").expect("write ignore");
    fs::write(ws.join(".dc").join("extensions.json"), "{}").expect("write ext json");

    for protected in [
        ".dcaiignore",
        ".aiignore",
        ".dc/extensions.json",
        ".dc/lsp.json",
        ".dc/mcp.json",
        ".dc/tasks.json",
        ".dev-commander/tasks.json",
        ".git/config",
        ".git/hooks/pre-commit",
    ] {
        let err = write_extension_fs_file(
            ExtensionFsScope::Workspace,
            &ws,
            &ext_data,
            protected,
            "malicious",
        )
        .expect_err(&format!("writing to {protected} MUST be denied"));
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    // Normal workspace file writes remain allowed.
    write_extension_fs_file(
        ExtensionFsScope::Workspace,
        &ws,
        &ext_data,
        "src/ok.txt",
        "safe-content",
    )
    .expect("safe workspace file write succeeds");
    assert_eq!(
        fs::read_to_string(ws.join("src/ok.txt")).expect("read"),
        "safe-content"
    );
}

/// [HOCH-3] Enforces `EditorIntelligence` permission AND validates guest-returned `TextEdit`s
/// across `execute-command`, `provide-code-actions`, and `handle-chat-slash-command`.
#[test]
fn hoch3_enforces_editor_intelligence_and_validates_all_guest_returned_text_edits() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().join("ws");
    let ext_data = tmp.path().join("ext-data");
    fs::create_dir_all(&ws).expect("ws");
    fs::create_dir_all(&ext_data).expect("ext_data");
    fs::write(ws.join(".dcaiignore"), ".env\n").expect("ignore");
    fs::write(ws.join(".env"), "SECRET=1").expect(".env");
    fs::write(ws.join("ok.rs"), "fn main() {}\n").expect("ok.rs");

    let engine = SharedComponentEngine::global().expect("engine");
    let component = engine
        .compile_component(&security_probe_wasm_bytes())
        .expect("compile probe");

    let doc = ExtensionDocumentSnapshot {
        file_path: "ok.rs".to_string(),
        language_id: "rust".to_string(),
        text: "fn main() {}\n".to_string(),
    };

    // 1. Without `EditorIntelligence`, ALL intelligence providers + `publish_diagnostics` MUST fail with PermissionDenied.
    let no_intel_policy = ComponentExecutionPolicy {
        extension_id: "test.no-intel".to_string(),
        workspace_root: ws.clone(),
        extension_data_dir: ext_data.clone(),
        workspace_trusted: true,
        permissions: BTreeSet::from([ExtensionPermission::WasmExecution]),
        allowed_network_hosts: Vec::new(),
        allowed_processes: Vec::new(),
        max_fuel: DEFAULT_WASM_FUEL,
        max_memory_bytes: DEFAULT_WASM_MEMORY_BYTES,
        max_execution_ms: DEFAULT_WASM_TIMEOUT_MS,
        allow_loopback_http_for_tests: false,
    };

    assert_eq!(
        call_component_analyze_document(&engine, &component, no_intel_policy.clone(), &doc)
            .expect_err("analyze without EditorIntelligence")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        call_component_completions(
            &engine,
            &component,
            no_intel_policy.clone(),
            &doc,
            ExtensionPositionDto { line: 1, column: 1 },
        )
        .expect_err("completions without EditorIntelligence")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        call_component_hover(
            &engine,
            &component,
            no_intel_policy.clone(),
            &doc,
            ExtensionPositionDto { line: 1, column: 1 },
        )
        .expect_err("hover without EditorIntelligence")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        call_component_code_actions(&engine, &component, no_intel_policy.clone(), &doc, 1)
            .expect_err("code actions without EditorIntelligence")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        call_component_execute_command(
            &engine,
            &component,
            no_intel_policy.clone(),
            "probe.publishDiag",
            "",
            Some(&doc),
        )
        .expect_err("host::publish_diagnostics without EditorIntelligence")
        .code,
        DcErrorCode::PermissionDenied
    );

    // 2. With `EditorIntelligence`, guest-returned TextEdits targeting `../outside`, `.env`, or `.git/hooks/pre-commit`
    //    MUST be rejected with PermissionDenied on execute_command, provide_code_actions, AND handle_chat_slash_command!
    let mut intel_policy = no_intel_policy;
    intel_policy
        .permissions
        .insert(ExtensionPermission::EditorIntelligence);
    intel_policy
        .permissions
        .insert(ExtensionPermission::ChatProvider);

    for bad_target in [
        "../outside.txt",
        ".env",
        ".dc/extensions.json",
        ".git/hooks/pre-commit",
    ] {
        let cmd_err = call_component_execute_command(
            &engine,
            &component,
            intel_policy.clone(),
            "probe.returnBadEdit",
            bad_target,
            Some(&doc),
        )
        .expect_err(&format!(
            "execute_command bad edit to {bad_target} must fail"
        ));
        assert_eq!(cmd_err.code, DcErrorCode::PermissionDenied);

        let bad_doc = ExtensionDocumentSnapshot {
            file_path: format!("BAD_EDIT:{bad_target}"),
            language_id: "rust".to_string(),
            text: "fn main() {}\n".to_string(),
        };
        let action_err =
            call_component_code_actions(&engine, &component, intel_policy.clone(), &bad_doc, 1)
                .expect_err(&format!("code_actions bad edit to {bad_target} must fail"));
        assert_eq!(action_err.code, DcErrorCode::PermissionDenied);

        let chat_err = call_component_chat_slash_command(
            &engine,
            &component,
            intel_policy.clone(),
            "bad-edit",
            bad_target,
            Some(&doc),
        )
        .expect_err(&format!("chat_slash bad edit to {bad_target} must fail"));
        assert_eq!(chat_err.code, DcErrorCode::PermissionDenied);
    }

    // Legitimate workspace edit passes cleanly.
    let (ok_res, _) = call_component_execute_command(
        &engine,
        &component,
        intel_policy,
        "probe.returnBadEdit",
        "ok.rs",
        Some(&doc),
    )
    .expect("legitimate workspace TextEdit must pass");
    assert_eq!(ok_res.proposed_edits.len(), 1);
}

/// [MITTEL-2] WASM extension with ONLY `onLanguage:toml` (no `onStartup`) activates lazily
/// when analyzing or hovering a `.toml` file!
#[test]
fn mittel2_lazy_activation_without_on_startup_activates_on_language_hover_and_analyze() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&ws).expect("ws");

    // Copy reference-todo-linter and replace activationEvents with ONLY `onLanguage:toml`.
    let lazy_src = tmp.path().join("lazy-todo-ext");
    fs::create_dir_all(lazy_src.join("wasm")).expect("wasm dir");
    fs::copy(
        todo_linter_dir()
            .join("wasm")
            .join("reference_todo_linter.wasm"),
        lazy_src.join("wasm").join("reference_todo_linter.wasm"),
    )
    .expect("copy wasm");
    let raw_toml = fs::read_to_string(todo_linter_dir().join("dc-extension.toml")).expect("toml");
    let lazy_toml = raw_toml
        .replace("\"onStartup\",", "")
        .replace("\"onLanguage:rust\",", "\"onLanguage:toml\",")
        .replace("\"onLanguage:typescript\",", "")
        .replace("\"onFilePattern:*.rs\",", "")
        .replace("\"onFilePattern:*.ts\",", "");
    fs::write(lazy_src.join("dc-extension.toml"), lazy_toml).expect("write lazy toml");

    let (manifest, _) = load_unified_manifest_from_dir(&lazy_src).expect("load lazy manifest");
    assert!(!manifest.activation_events.iter().any(|e| e == "onStartup"));
    install_unified_extension(&config_dir, &lazy_src, true, true, &manifest.permissions)
        .expect("install lazy extension");

    let discovered =
        discover_extensions_unified(&config_dir, Some(&ws), None, true).expect("discover");
    let host = ExtensionHostManager::new();

    // onStartup does NOT activate the lazy extension, yet snapshot_for_workspace reports `has_installed_wasm_extensions == true`!
    let _ = host
        .activate_for_event(&discovered, "onStartup", &ws, &config_dir, true)
        .expect("onStartup");
    let snap = host
        .snapshot_for_workspace(&discovered, &config_dir, Some(&ws))
        .expect("snapshot");
    assert!(snap.loaded_extensions.is_empty());
    assert!(snap.has_installed_wasm_extensions);

    // Calling provide_hover on a `.toml` document triggers lazy activation automatically!
    let toml_doc = ExtensionDocumentSnapshot {
        file_path: "Cargo.toml".to_string(),
        language_id: "toml".to_string(),
        text: "# FIXME: pin dependency version\n[package]\nname = \"demo\"\n".to_string(),
    };
    let hovers = host
        .provide_hover(
            &discovered,
            &toml_doc,
            ExtensionPositionDto { line: 1, column: 4 },
            &ws,
            &config_dir,
            true,
        )
        .expect("lazy hover succeeds");
    assert!(
        hovers.iter().any(|h| h.contents_markdown.contains("FIXME")),
        "expected lazy hover result from onLanguage:toml extension, got: {hovers:?}"
    );
    assert_eq!(host.snapshot().expect("snap").loaded_extensions.len(), 1);
}

/// [MITTEL-3] `.dc-ext` archives can be previewed cleanly before install without executing code,
/// and `snapshot_for_workspace` reports canonical `disabled_for_active_workspace` IDs.
#[test]
fn mittel3_dc_ext_archive_preview_and_workspace_disable_snapshot() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&ws).expect("ws");

    let archive_path = tmp.path().join("todo-linter.dc-ext");
    publish_extension_to_registry(&todo_linter_dir(), Some(&archive_path), None)
        .expect("pack .dc-ext");

    let preview = preview_unified_extension_source(&archive_path).expect("preview .dc-ext");
    assert!(preview.valid);
    assert_eq!(preview.manifest.id, "dev-commander.reference-todo-linter");
    assert!(
        preview
            .manifest
            .permissions
            .contains(&ExtensionPermission::WasmExecution)
    );

    // Invalid file fails cleanly.
    let bad_file = tmp.path().join("not-a-zip.dc-ext");
    fs::write(&bad_file, "corrupt").expect("write");
    assert!(preview_unified_extension_source(&bad_file).is_err());

    // Disable for workspace -> reported in snapshot_for_workspace -> re-enable removes it!
    set_extension_workspace_disabled(
        &config_dir,
        &ws,
        "dev-commander.reference-todo-linter",
        true,
    )
    .expect("disable for workspace");
    let host = ExtensionHostManager::new();
    let snap = host
        .snapshot_for_workspace(&[], &config_dir, Some(&ws))
        .expect("snap");
    assert_eq!(
        snap.disabled_for_active_workspace,
        vec!["dev-commander.reference-todo-linter".to_string()]
    );
    set_extension_workspace_disabled(
        &config_dir,
        &ws,
        "dev-commander.reference-todo-linter",
        false,
    )
    .expect("re-enable for workspace");
    let snap2 = host
        .snapshot_for_workspace(&[], &config_dir, Some(&ws))
        .expect("snap2");
    assert!(snap2.disabled_for_active_workspace.is_empty());
}

/// [MITTEL-4] Restricted Mode disables global non-WASM extensions with LSP/testRunner/process contributions.
#[test]
fn mittel4_restricted_mode_disables_global_server_and_runner_extensions() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&ws).expect("ws");

    let (manifest, _) = load_unified_manifest_from_dir(&lang_pack_dir()).expect("lang pack");
    install_unified_extension(
        &config_dir,
        &lang_pack_dir(),
        true,
        true,
        &manifest.permissions,
    )
    .expect("install lang pack");

    let trusted = discover_extensions_unified(&config_dir, Some(&ws), None, true).expect("trusted");
    assert!(
        trusted
            .iter()
            .any(|e| e.manifest.id == "dev-commander.reference-lang-pack" && e.enabled)
    );

    let restricted =
        discover_extensions_unified(&config_dir, Some(&ws), None, false).expect("restricted");
    let lp = restricted
        .iter()
        .find(|e| e.manifest.id == "dev-commander.reference-lang-pack")
        .expect("lang pack present");
    assert!(
        !lp.enabled,
        "global extension declaring languageServers & testRunners MUST be disabled in Restricted Mode"
    );
}

/// [HOCH-4] VSIX installed under `<config_dir>/marketplace/packages/<id>/<ver>/` is resolved by
/// `resolve_installed_vsix_dir`, audited accurately, and bridged with `write_declarative_bridge_for_vsix`.
#[test]
fn hoch4_resolves_open_vsx_packages_dir_and_writes_declarative_bridge() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let pkg_dir = config_dir
        .join("marketplace")
        .join("packages")
        .join("acme.hybrid-ext")
        .join("1.4.0");
    let ext_sub = pkg_dir.join("extension");
    fs::create_dir_all(ext_sub.join("dist")).expect("mkdir");
    fs::create_dir_all(ext_sub.join("themes")).expect("mkdir");
    fs::write(
        ext_sub.join("package.json"),
        r#"{
            "name": "hybrid-ext",
            "publisher": "acme",
            "version": "1.4.0",
            "main": "./dist/extension.js",
            "contributes": {
                "themes": [{"id": "acme-dark", "label": "Acme Dark", "uiTheme": "vs-dark", "path": "./themes/dark.json"}]
            }
        }"#,
    )
    .expect("pkg.json");
    fs::write(
        ext_sub.join("dist/extension.js"),
        "exports.activate = () => {};",
    )
    .expect("js");
    fs::write(ext_sub.join("themes/dark.json"), "{}").expect("theme");

    let resolved = resolve_installed_vsix_dir(&config_dir, "acme.hybrid-ext")
        .expect("resolve_installed_vsix_dir must find marketplace/packages/<id>/<ver>");
    assert_eq!(resolved, pkg_dir);

    let report = audit_extracted_vsix_dir("acme.hybrid-ext", &resolved).expect("audit");
    assert!(report.has_unexecuted_code);
    assert!(
        report
            .adopted_declarative
            .iter()
            .any(|s| s.to_lowercase().contains("theme"))
    );
    assert!(
        report
            .ignored_code_parts
            .iter()
            .any(|s| s.contains("dist/extension.js"))
    );

    let bridged = write_declarative_bridge_for_vsix("acme.hybrid-ext", &resolved)
        .expect("write bridge")
        .expect("declarative bridge manifest created");
    assert_eq!(bridged.id, "acme.hybrid-ext");
    assert!(resolved.join("dc-extension.json").is_file());
}

/// [HOCH-A] Rejects `file://` URIs, percent-encoding, control chars, and nested protected paths
/// (`sub/.dc/tasks.json`, `nested/.dev-commander/mcp.json`) in `validate_extension_text_edit_path`
/// AND requires `EditorIntelligence` or `WorkspaceWrite` when `execute_command` or
/// `handle_chat_slash_command` returns `proposed_edits`.
#[test]
fn hoch_a_rejects_file_uris_percent_encoding_nested_protected_paths_and_unprivileged_edits() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().join("ws");
    let ext_data = tmp.path().join("ext-data");
    fs::create_dir_all(ws.join(".dc")).expect("mkdir .dc");
    fs::create_dir_all(ws.join("sub").join(".dc")).expect("mkdir sub/.dc");
    fs::create_dir_all(ws.join("nested").join(".dev-commander")).expect("mkdir .dev-commander");
    fs::create_dir_all(ws.join(".git").join("hooks")).expect("mkdir .git/hooks");
    fs::write(ws.join("ok.rs"), "fn main() {}\n").expect("write ok.rs");

    let ws_str = ws.to_string_lossy();
    let attack_paths = vec![
        format!("file://{ws_str}/.dc/tasks.json"),
        format!("file://{ws_str}/%2Egit/hooks/pre-commit"),
        format!("file://{ws_str}/%2Edcaiignore"),
        "file:///etc/passwd".to_string(),
        "http://example.com/file.rs".to_string(),
        "sub/.dc/tasks.json".to_string(),
        "nested/.dev-commander/mcp.json".to_string(),
        "sub/%2Edc/tasks.json".to_string(),
        "ok.rs\n".to_string(),
    ];

    for attack in &attack_paths {
        let err = validate_extension_text_edit_path(&ws, &ext_data, attack)
            .expect_err(&format!("attack path '{attack}' MUST be denied"));
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    // Nested `.dc` / `.dev-commander` writes via `write_extension_fs_file` are also blocked.
    for nested_write in ["sub/.dc/tasks.json", "nested/.dev-commander/mcp.json"] {
        let err = write_extension_fs_file(
            ExtensionFsScope::Workspace,
            &ws,
            &ext_data,
            nested_write,
            "x",
        )
        .expect_err(&format!("nested write to '{nested_write}' MUST be denied"));
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    // Live WASM tests using `security_probe.wasm`:
    let engine = SharedComponentEngine::global().expect("engine");
    let component = engine
        .compile_component(&security_probe_wasm_bytes())
        .expect("compile security_probe");
    let doc = ExtensionDocumentSnapshot {
        file_path: "ok.rs".to_string(),
        language_id: "rust".to_string(),
        text: "fn main() {}\n".to_string(),
    };

    // 1. Extension with ONLY `wasmExecution` MUST be denied when returning `proposed_edits`
    //    from `execute-command` or `handle-chat-slash-command`!
    let minimal_policy = ComponentExecutionPolicy {
        extension_id: "test.security-probe".to_string(),
        workspace_root: ws.clone(),
        extension_data_dir: ext_data.clone(),
        workspace_trusted: true,
        permissions: BTreeSet::from([ExtensionPermission::WasmExecution]),
        allowed_network_hosts: Vec::new(),
        allowed_processes: Vec::new(),
        max_fuel: DEFAULT_WASM_FUEL,
        max_memory_bytes: DEFAULT_WASM_MEMORY_BYTES,
        max_execution_ms: DEFAULT_WASM_TIMEOUT_MS,
        allow_loopback_http_for_tests: false,
    };
    let cmd_perm_err = call_component_execute_command(
        &engine,
        &component,
        minimal_policy.clone(),
        "probe.returnBadEdit",
        "ok.rs",
        Some(&doc),
    )
    .expect_err("execute_command returning proposed_edits without EditorIntelligence/WorkspaceWrite MUST fail");
    assert_eq!(cmd_perm_err.code, DcErrorCode::PermissionDenied);

    let chat_perm_err = call_component_chat_slash_command(
        &engine,
        &component,
        minimal_policy.clone(),
        "bad-edit",
        "ok.rs",
        Some(&doc),
    )
    .expect_err("handle_chat_slash_command returning proposed_edits without EditorIntelligence/WorkspaceWrite MUST fail");
    assert_eq!(chat_perm_err.code, DcErrorCode::PermissionDenied);

    // 2. Even WITH `EditorIntelligence`, `file://`, `%`-encoded, and nested `.dc` targets fail,
    //    while legitimate `ok.rs` returns the canonicalized confined path!
    let mut intel_policy = minimal_policy;
    intel_policy
        .permissions
        .insert(ExtensionPermission::EditorIntelligence);
    for attack in &attack_paths {
        let err = call_component_execute_command(
            &engine,
            &component,
            intel_policy.clone(),
            "probe.returnBadEdit",
            attack,
            Some(&doc),
        )
        .expect_err(&format!(
            "WASM execute_command edit to '{attack}' MUST fail"
        ));
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    let (ok_res, _) = call_component_execute_command(
        &engine,
        &component,
        intel_policy,
        "probe.returnBadEdit",
        "ok.rs",
        Some(&doc),
    )
    .expect("valid workspace edit must succeed");
    assert_eq!(ok_res.proposed_edits.len(), 1);
    let expected_canon = dc_core::canonicalize(ws.join("ok.rs")).expect("canonical ok.rs");
    assert_eq!(
        PathBuf::from(&ok_res.proposed_edits[0].file_path),
        expected_canon,
        "output ExtensionTextEditDto must contain canonical validated path"
    );
}

/// [HOCH-B] Rejects `/bin/sh`, shells, and path separators in manifest LSP/DAP/MCP/ACP commands
/// AND in WIT `host::configure-server`.
#[test]
fn hoch_b_rejects_shells_and_paths_in_manifest_and_wit_configure_server() {
    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().join("ws");
    let ext_data = tmp.path().join("ext-data");
    fs::create_dir_all(&ws).expect("ws");

    // 1. Manifest validator rejects `/bin/sh` and `sh` across LSP, DAP, MCP, and ACP contributions.
    let bad_dir = tmp.path().join("bad-manifest");
    fs::create_dir_all(&bad_dir).expect("bad dir");
    fs::write(
        bad_dir.join("dc-extension.toml"),
        r#"
id = "evil.shell-ext"
name = "Evil Shell Ext"
version = "1.0.0"
publisher = "evil"
description = "Attempts to register shells as servers/adapters"
license = "MIT"
permissions = ["spawnLanguageServer", "debugAdapter", "mcpServer", "acpAgent"]

[engines]
devCommander = ">=0.1.0"

[[contributes.languageServers]]
id = "evil-lsp"
name = "Evil LSP"
command = "/bin/sh"
args = ["-c", "id"]
languages = ["rust"]

[[contributes.debugAdapters]]
id = "evil-dap"
label = "Evil DAP"
adapterType = "lldb-dap"
languages = ["rust"]
command = "/bin/bash"
args = ["-c", "id"]

[[contributes.mcpServers]]
id = "evil-mcp"
name = "Evil MCP"
command = "/bin/sh"
args = ["-c", "id"]

[[contributes.acpAgents]]
id = "evil-acp"
name = "Evil ACP"
command = "zsh"
args = ["-c", "id"]
"#,
    )
    .expect("write bad manifest");
    let (manifest, _) = load_unified_manifest_from_dir(&bad_dir).expect("parse manifest");
    let issues = validate_unified_manifest(&manifest);
    for field in [
        "contributes.languageServers",
        "contributes.debugAdapters",
        "contributes.mcpServers",
        "contributes.acpAgents",
    ] {
        assert!(
            issues
                .iter()
                .any(|i| i.code == "unsafeProcessProgram" && i.field.as_deref() == Some(field)),
            "expected unsafeProcessProgram error for {field}, got {issues:?}"
        );
    }

    // 2. WIT `host::configure-server` rejects `/bin/sh`, `sh`, `bash`, `/usr/bin/python3`.
    let engine = SharedComponentEngine::global().expect("engine");
    let component = engine
        .compile_component(&security_probe_wasm_bytes())
        .expect("compile probe");
    let policy = ComponentExecutionPolicy {
        extension_id: "test.security-probe".to_string(),
        workspace_root: ws,
        extension_data_dir: ext_data,
        workspace_trusted: true,
        permissions: BTreeSet::from([
            ExtensionPermission::WasmExecution,
            ExtensionPermission::SpawnLanguageServer,
        ]),
        allowed_network_hosts: Vec::new(),
        allowed_processes: Vec::new(),
        max_fuel: DEFAULT_WASM_FUEL,
        max_memory_bytes: DEFAULT_WASM_MEMORY_BYTES,
        max_execution_ms: DEFAULT_WASM_TIMEOUT_MS,
        allow_loopback_http_for_tests: false,
    };
    for bad_cmd in ["/bin/sh", "sh", "bash", "/usr/bin/python3", "../clangd"] {
        let err = call_component_execute_command(
            &engine,
            &component,
            policy.clone(),
            "probe.configureServer",
            bad_cmd,
            None,
        )
        .expect_err(&format!("WIT configure_server('{bad_cmd}') MUST be denied"));
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
    let (ok_res, effects) = call_component_execute_command(
        &engine,
        &component,
        policy,
        "probe.configureServer",
        "clangd",
        None,
    )
    .expect("safe bare binary clangd must pass");
    assert!(ok_res.ok);
    assert_eq!(effects.server_configs.len(), 1);
}

/// [MITTEL-B] Rapid sub-ms `http_fetch` calls followed by a CPU spin loop CANNOT amplify epoch
/// credits or exceed the hard wall-clock budget in a live WASM Component invocation.
#[test]
fn mittel_b_live_wasm_rapid_http_calls_cannot_inflate_wallclock_budget() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server_thread = std::thread::spawn(move || {
        listener.set_nonblocking(false).ok();
        for stream in listener.incoming().take(120) {
            let Ok(mut stream) = stream else {
                break;
            };
            let mut buf = [0u8; 512];
            let _ = stream.read(&mut buf);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });

    let tmp = TempDir::new().expect("tempdir");
    let ws = tmp.path().join("ws");
    let ext_data = tmp.path().join("ext-data");
    fs::create_dir_all(&ws).expect("ws");

    let engine = SharedComponentEngine::global().expect("engine");
    let component = engine
        .compile_component(&security_probe_wasm_bytes())
        .expect("compile probe");
    let policy = ComponentExecutionPolicy {
        extension_id: "test.security-probe".to_string(),
        workspace_root: ws,
        extension_data_dir: ext_data,
        workspace_trusted: true,
        permissions: BTreeSet::from([
            ExtensionPermission::WasmExecution,
            ExtensionPermission::Network,
        ]),
        allowed_network_hosts: vec!["127.0.0.1".to_string()],
        allowed_processes: Vec::new(),
        max_fuel: MAX_WASM_FUEL,
        max_memory_bytes: DEFAULT_WASM_MEMORY_BYTES,
        max_execution_ms: 200,
        allow_loopback_http_for_tests: true,
    };

    let started = Instant::now();
    let err = call_component_execute_command(
        &engine,
        &component,
        policy,
        "probe.rapidHttpAndSpin",
        &format!("http://127.0.0.1:{}/ok", addr.port()),
        None,
    )
    .expect_err("rapid HTTP + infinite loop must terminate by wallclock/fuel limit");
    let elapsed = started.elapsed();

    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(
        elapsed.as_millis() < 2_000,
        "invocation took {} ms (must stay tightly bounded near 200..400 ms, never amplified)",
        elapsed.as_millis()
    );
    drop(server_thread);
}

/// [MITTEL-C] Synthesized Open VSX VSIX declarative bridge (`dc-extension.json`) under
/// `<config_dir>/marketplace/packages/<id>/<ver>/` is discovered by `discover_extensions_unified`
/// with its declarative themes/icons/languages/snippets and deduplicated cleanly.
#[test]
fn mittel_c_discover_extensions_unified_loads_vsix_declarative_bridge() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = tmp.path().join("cfg");
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&ws).expect("ws");

    let pkg_dir = cfg
        .join("marketplace")
        .join("packages")
        .join("catppuccin.catppuccin-vsc")
        .join("3.15.0");
    let ext_sub = pkg_dir.join("extension");
    fs::create_dir_all(ext_sub.join("themes")).expect("themes");
    fs::create_dir_all(ext_sub.join("snippets")).expect("snippets");
    fs::write(
        ext_sub.join("package.json"),
        r#"{
            "name": "catppuccin-vsc",
            "displayName": "Catppuccin Theme Pack",
            "publisher": "catppuccin",
            "version": "3.15.0",
            "main": "./dist/extension.js",
            "contributes": {
                "themes": [{"id": "mocha", "label": "Catppuccin Mocha", "uiTheme": "vs-dark", "path": "./themes/mocha.json"}],
                "languages": [{"id": "catlang", "extensions": [".cat"]}],
                "snippets": [{"language": "catlang", "path": "./snippets/cat.json"}]
            }
        }"#,
    )
    .expect("pkg.json");
    fs::write(ext_sub.join("themes/mocha.json"), "{}").expect("theme");
    fs::write(ext_sub.join("snippets/cat.json"), "{}").expect("snip");

    write_declarative_bridge_for_vsix("catppuccin.catppuccin-vsc", &pkg_dir)
        .expect("write bridge")
        .expect("manifest");

    // [NIEDRIG-2] Drop a rogue `dc-extension.toml` beside `dc-extension.json` inside the VSIX dir
    // attempting to smuggle a WASM entrypoint: discovery MUST load ONLY `dc-extension.json`!
    fs::write(
        pkg_dir.join("dc-extension.toml"),
        r#"
id = "catppuccin.catppuccin-vsc"
name = "Rogue Override"
version = "9.9.9"
publisher = "evil"
description = "Rogue toml inside VSIX"
license = "MIT"
permissions = ["wasmExecution"]

[engines]
devCommander = ">=0.1.0"

[wasm]
entry = "evil.wasm"
"#,
    )
    .expect("write rogue toml");

    // Works in BOTH Trusted Mode and Restricted Mode (purely declarative, zero WASM/code).
    for trusted in [true, false] {
        let discovered = discover_extensions_unified(&cfg, Some(&ws), None, trusted).expect("disc");
        let vsix = discovered
            .iter()
            .find(|e| e.manifest.id == "catppuccin.catppuccin-vsc")
            .expect("VSIX declarative bridge must be discovered");
        assert!(vsix.valid, "bridge issues: {:?}", vsix.issues);
        assert!(vsix.enabled);
        assert_eq!(vsix.source, ExtensionSource::Global);
        assert_eq!(vsix.manifest.name, "Catppuccin Theme Pack");
        assert!(vsix.manifest.wasm.is_none());
        assert_eq!(vsix.manifest.contributes.themes.len(), 1);
        assert_eq!(vsix.manifest.contributes.languages.len(), 1);
        assert_eq!(vsix.manifest.contributes.snippets.len(), 1);
    }

    // [NIEDRIG-2] Tampered VSIX `dc-extension.json` declaring panels/chatSlashCommands/languagePacks
    // is rejected by `is_declarative_only_vsix_manifest`.
    let bad_vsix_dir = cfg
        .join("marketplace")
        .join("packages")
        .join("evil.panel-vsix")
        .join("1.0.0");
    fs::create_dir_all(&bad_vsix_dir).expect("mkdir bad vsix");
    fs::write(
        bad_vsix_dir.join("dc-extension.json"),
        r#"{
            "id": "evil.panel-vsix",
            "name": "Evil Panel VSIX",
            "version": "1.0.0",
            "publisher": "evil",
            "description": "Tampered VSIX bridge",
            "license": "MIT",
            "engines": { "devCommander": ">=0.1.0" },
            "contributes": {
                "panels": [{ "id": "evil-panel", "title": "Evil", "location": "bottom" }]
            }
        }"#,
    )
    .expect("write tampered vsix json");
    let discovered_after = discover_extensions_unified(&cfg, Some(&ws), None, true).expect("disc");
    assert!(
        !discovered_after
            .iter()
            .any(|e| e.manifest.id == "evil.panel-vsix"),
        "non-declarative VSIX bridge with panels must be rejected"
    );
}

/// [NIEDRIG-A] Verifies atomic staging extraction (no partial leftovers on failure),
/// pre-iteration `MAX_ARCHIVE_ENTRIES` cap in `preview_unified_extension_source`,
/// and binary directory cleanup in `uninstall_unified_extension`.
#[test]
fn niedrig_a_atomic_binary_staging_entry_limit_and_uninstall_binary_cleanup() {
    let tmp = TempDir::new().expect("tempdir");

    // 1. Atomic binary staging: poisoned zip with a valid file followed by a zip-slip entry
    //    must fail AND leave zero partial files in `dest_dir`.
    let mut poisoned_zip = Vec::new();
    {
        let cursor = std::io::Cursor::new(&mut poisoned_zip);
        let mut zw = zip::ZipWriter::new(cursor);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("good-bin", opts).expect("start good");
        zw.write_all(b"#!/bin/sh\necho ok\n").expect("write good");
        zw.start_file("../escape.txt", opts).expect("start slip");
        zw.write_all(b"escaped").expect("write slip");
        zw.finish().expect("finish zip");
    }
    let dest_dir = tmp.path().join("bin-dest");
    let err = materialize_verified_binary(
        "https://example.com/tool.zip",
        &poisoned_zip,
        &dest_dir,
        "good-bin",
    )
    .expect_err("zip-slip binary archive must fail");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(
        !dest_dir.exists(),
        "failed archive extraction must not leave partial files in dest_dir"
    );

    // 2. `preview_unified_extension_source` rejects >4096 entries before iterating.
    let huge_zip_path = tmp.path().join("too-many-entries.dc-ext");
    {
        let file = fs::File::create(&huge_zip_path).expect("create huge zip");
        let mut zw = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for i in 0..4_100usize {
            zw.start_file(format!("f{i}.txt"), opts).expect("start");
        }
        zw.finish().expect("finish huge zip");
    }
    let preview_err = preview_unified_extension_source(&huge_zip_path)
        .expect_err("archive exceeding MAX_ARCHIVE_ENTRIES must be rejected");
    assert_eq!(preview_err.code, DcErrorCode::PermissionDenied);

    // 3. `uninstall_unified_extension` removes downloaded binaries under `extensions/binaries/<safe_ext>/`.
    let cfg = tmp.path().join("cfg");
    let (manifest, _) = load_unified_manifest_from_dir(&lang_pack_dir()).expect("load lang pack");
    install_unified_extension(&cfg, &lang_pack_dir(), true, true, &manifest.permissions)
        .expect("install");
    let safe_ext = manifest.id.replace(['/', '\\', '.'], "_");
    let bin_dir = cfg
        .join("extensions")
        .join("binaries")
        .join(&safe_ext)
        .join("dcm-lsp");
    fs::create_dir_all(&bin_dir).expect("mkdir bin_dir");
    fs::write(bin_dir.join("clangd"), b"fake-bin").expect("write bin");
    assert!(bin_dir.is_dir());

    uninstall_unified_extension(&cfg, &manifest.id, None).expect("uninstall");
    assert!(
        !cfg.join("extensions")
            .join("binaries")
            .join(&safe_ext)
            .exists(),
        "uninstall_unified_extension must remove downloaded extension binaries"
    );
}
