//! Audit regression tests for Prompt 027 (`HOCH-3`, `HOCH-4`, `MITTEL-2`, `MITTEL-3`, `MITTEL-4`).

use dc_core::DcErrorCode;
use dc_ext::{
    ComponentExecutionPolicy, DEFAULT_WASM_FUEL, DEFAULT_WASM_MEMORY_BYTES,
    DEFAULT_WASM_TIMEOUT_MS, ExtensionDocumentSnapshot, ExtensionFsScope, ExtensionHostManager,
    ExtensionPermission, ExtensionPositionDto, SharedComponentEngine, audit_extracted_vsix_dir,
    call_component_analyze_document, call_component_chat_slash_command,
    call_component_code_actions, call_component_completions, call_component_execute_command,
    call_component_hover, discover_extensions_unified, install_unified_extension,
    load_unified_manifest_from_dir, preview_unified_extension_source,
    publish_extension_to_registry, resolve_installed_vsix_dir, set_extension_workspace_disabled,
    write_declarative_bridge_for_vsix, write_extension_fs_file,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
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
