//! End-to-end integration tests for Prompt 027 (Extension Platform, WebAssembly Component Model
//! WIT v1 Host, Unified Manifest, Static Registry, VSIX Compatibility Audit, Sandbox Security &
//! Restricted Mode).

use dc_core::DcErrorCode;
use dc_editor_core::{
    TokenKind, detect_language_pack_id_for_path, highlight_line_str_with_pack_query,
    parse_str_with_wasm_pack,
};
use dc_ext::{
    ExtensionDocumentSnapshot, ExtensionHostManager, ExtensionPermission, ExtensionPositionDto,
    MarketplaceClient, audit_vsix_archive_bytes, discover_extensions_unified,
    fetch_static_registry_index, install_from_static_registry, install_unified_extension,
    load_unified_manifest_from_dir, parse_workspace_recommendations_unified,
    publish_extension_to_registry, set_extension_workspace_disabled,
    sync_language_packs_into_registry, uninstall_unified_extension, validate_unified_manifest,
};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn todo_linter_dir() -> PathBuf {
    repo_root().join("extensions").join("reference-todo-linter")
}

fn lang_pack_dir() -> PathBuf {
    repo_root().join("extensions").join("reference-lang-pack")
}

fn security_probe_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("security-probe")
}

#[test]
fn reference_todo_linter_wasm_component_full_api_v1_lifecycle() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let workspace = tmp.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");

    // 1. Install unified extension with explicit permission approval.
    let (manifest, _) = load_unified_manifest_from_dir(&todo_linter_dir()).expect("load manifest");
    let install = install_unified_extension(
        &config_dir,
        &todo_linter_dir(),
        true,
        true,
        &manifest.permissions,
    )
    .expect("install reference-todo-linter");
    assert_eq!(
        install.extension.manifest.id,
        "dev-commander.reference-todo-linter"
    );
    assert!(install.extension.manifest.wasm.is_some());

    // 2. Discover in trusted workspace & activate via `onStartup`.
    let discovered =
        discover_extensions_unified(&config_dir, Some(&workspace), Some("default"), true)
            .expect("discover");
    let host = ExtensionHostManager::new();
    let snap = host
        .activate_for_event(&discovered, "onStartup", &workspace, &config_dir, true)
        .expect("activate onStartup");
    assert!(!snap.restricted_mode);
    assert!(
        snap.loaded_extensions
            .iter()
            .any(|e| { e.extension_id == "dev-commander.reference-todo-linter" && e.active })
    );
    assert!(
        snap.commands
            .iter()
            .any(|c| c.id == "referenceTodo.scanSummary")
    );
    assert!(
        snap.status_bar_items
            .iter()
            .any(|s| s.id == "referenceTodo.counter")
    );
    assert!(
        snap.chat_slash_commands
            .iter()
            .any(|s| s.name == "todo-audit")
    );
    assert!(
        snap.chat_context_providers
            .iter()
            .any(|p| p.id == "todo-list")
    );

    // 3. Analyze document -> produces real TODO001 + FIXME001 diagnostics and updates status bar.
    let doc = ExtensionDocumentSnapshot {
        file_path: "src/app.rs".to_string(),
        language_id: "rust".to_string(),
        text: "fn main() {\n    // TODO: wire cache\n    // FIXME: race condition\n}\n".to_string(),
    };
    let diags = host
        .analyze_document(&discovered, &doc, &workspace, &config_dir, true)
        .expect("analyze document");
    assert_eq!(diags.len(), 2, "expected 1 TODO + 1 FIXME diagnostic");
    assert!(diags.iter().any(|d| d.code.as_deref() == Some("TODO001")));
    assert!(diags.iter().any(|d| d.code.as_deref() == Some("FIXME001")));

    let snap_after_diag = host.snapshot().expect("snapshot");
    let status = snap_after_diag
        .status_bar_items
        .iter()
        .find(|s| s.id == "referenceTodo.counter")
        .expect("status bar item");
    assert!(
        status.text.contains("2"),
        "expected status bar text to report 2 items, got: {}",
        status.text
    );

    // 4. Execute Command Palette command -> returns summary and emits notification.
    let cmd_res = host
        .execute_command(
            &discovered,
            "referenceTodo.scanSummary",
            "{}",
            Some(&doc),
            &workspace,
            &config_dir,
            true,
        )
        .expect("execute scanSummary");
    assert!(cmd_res.ok);
    assert!(cmd_res.message.contains("1 FIXME") || cmd_res.message.contains("2"));
    let snap_after_cmd = host.snapshot().expect("snapshot after cmd");
    assert!(
        !snap_after_cmd.notifications.is_empty(),
        "command should emit an IDE notification"
    );

    // 5. Completions, Hover, and Code Actions with proposed TextEdit.
    let completions = host
        .provide_completions(
            &discovered,
            &doc,
            ExtensionPositionDto { line: 2, column: 8 },
            &workspace,
            &config_dir,
            true,
        )
        .expect("completions");
    assert!(completions.iter().any(|c| c.label.contains("TODO")));

    let hovers = host
        .provide_hover(
            &discovered,
            &doc,
            ExtensionPositionDto { line: 3, column: 8 },
            &workspace,
            &config_dir,
            true,
        )
        .expect("hover");
    assert!(
        hovers.iter().any(|h| h.contents_markdown.contains("FIXME")),
        "expected FIXME hover card, got: {hovers:?}"
    );

    let actions = host
        .provide_code_actions(&discovered, &doc, 2, &workspace, &config_dir, true)
        .expect("code actions");
    assert!(
        actions.iter().any(|a| !a.edits.is_empty()),
        "expected quick-fix code action with TextEdit"
    );

    // 6. AI Chat Slash Command & Context Provider.
    let chat_res = host
        .handle_chat_slash_command(
            &discovered,
            "todo-audit",
            "prioritize",
            Some(&doc),
            &workspace,
            &config_dir,
            true,
        )
        .expect("chat slash command");
    assert!(chat_res.markdown.contains("FIXME"));
    assert!(chat_res.markdown.contains("TODO"));

    let ctx = host
        .resolve_chat_context(
            &discovered,
            "todo-list",
            "open",
            Some(&doc),
            &workspace,
            &config_dir,
            true,
        )
        .expect("chat context");
    assert!(ctx.contains("src/app.rs"));

    // 7. Uninstall removes extension and unloads runtime contributions cleanly.
    uninstall_unified_extension(
        &config_dir,
        "dev-commander.reference-todo-linter",
        Some(&host),
    )
    .expect("uninstall");
    let snap_after_uninstall = host.snapshot().expect("snapshot after uninstall");
    assert!(snap_after_uninstall.loaded_extensions.is_empty());
    assert!(snap_after_uninstall.commands.is_empty());
    assert!(snap_after_uninstall.status_bar_items.is_empty());
}

#[test]
fn reference_lang_pack_unified_install_registers_grammar_and_validates_runners() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");

    let (manifest, _) = load_unified_manifest_from_dir(&lang_pack_dir()).expect("load lang pack");
    let issues = validate_unified_manifest(&manifest);
    assert!(
        issues
            .iter()
            .all(|i| i.severity != dc_ext::ValidationSeverity::Error),
        "expected valid reference-lang-pack manifest, got issues: {issues:?}"
    );

    let installed = install_unified_extension(
        &config_dir,
        &lang_pack_dir(),
        true,
        true,
        &manifest.permissions,
    )
    .expect("install reference-lang-pack");
    assert_eq!(
        installed.extension.manifest.id,
        "dev-commander.reference-lang-pack"
    );
    assert_eq!(installed.installed_language_pack_ids, vec!["dc-manifest"]);

    // Sync into dc-editor-core global LanguagePackRegistry and highlight a real `.dcm` file via Tree-sitter WASM.
    let synced = sync_language_packs_into_registry(&config_dir).expect("sync packs");
    assert!(synced.iter().any(|p| p.manifest.id == "dc-manifest"));

    let resolved = detect_language_pack_id_for_path(Some(Path::new("service.dcm")), None)
        .expect("resolve .dcm language");
    assert_eq!(resolved, "dc-manifest");

    let source = "# Dev Commander Manifest\n[service]\nname = \"api\"\nreplicas = 3\n";
    let (compiled, tree) = parse_str_with_wasm_pack("dc-manifest", source, None)
        .expect("parse .dcm")
        .expect("compiled dc-manifest tree");
    let line0 = "# Dev Commander Manifest";
    let spans = highlight_line_str_with_pack_query(&compiled, &tree, source, 0, line0);
    assert!(
        spans.iter().any(|s| s.token_kind == TokenKind::Comment),
        "expected real syntax highlight spans for .dcm comment line, got: {spans:?}"
    );

    // Reject shell injection inside declarative test runner program.
    let mut bad_manifest = manifest.clone();
    bad_manifest.contributes.test_runners[0].program = "sh".to_string();
    let bad_issues = validate_unified_manifest(&bad_manifest);
    assert!(
        bad_issues.iter().any(|i| i.code == "unsafeTestRunner"),
        "expected unsafeTestRunner for shell binary, got: {bad_issues:?}"
    );
}

#[test]
fn wasm_security_sandbox_blocks_fs_escape_ssrf_process_abuse_loops_traps_and_oom() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let workspace = tmp.path().join("workspace");
    let outside = tmp.path().join("outside-secret.txt");
    fs::create_dir_all(&workspace).expect("workspace");
    fs::write(&outside, "TOP_SECRET_OUTSIDE").expect("write outside");
    fs::write(workspace.join("allowed.txt"), "HELLO_WORKSPACE").expect("write allowed");
    fs::write(workspace.join(".env"), "API_KEY=super-secret").expect("write .env");
    fs::write(workspace.join(".dcaiignore"), ".env\n*.secret\n").expect("write .dcaiignore");
    fs::write(workspace.join("keys.secret"), "PRIVATE_KEY").expect("write keys.secret");

    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, workspace.join("escape_link.txt")).expect("symlink");

    // Install both security-probe AND reference-todo-linter (to prove crash isolation!).
    let (todo_manifest, _) = load_unified_manifest_from_dir(&todo_linter_dir()).expect("todo");
    install_unified_extension(
        &config_dir,
        &todo_linter_dir(),
        true,
        true,
        &todo_manifest.permissions,
    )
    .expect("install todo");

    // Copy security-probe into a scratch folder with explicit permissions for selective boundary tests.
    let probe_work = tmp.path().join("probe-src");
    fs::create_dir_all(probe_work.join("wasm")).expect("probe wasm dir");
    fs::copy(
        security_probe_dir().join("wasm/security_probe.wasm"),
        probe_work.join("wasm/security_probe.wasm"),
    )
    .expect("copy probe wasm");

    // Grant workspaceRead + network + process(echo) so we can test EVERY boundary!
    let custom_manifest = fs::read_to_string(security_probe_dir().join("dc-extension.toml"))
        .expect("read probe manifest")
        .replace(
            "permissions = [\"wasmExecution\"]",
            "permissions = [\"wasmExecution\", \"workspaceRead\", \"network\", \"processSpawn\"]\n\
allowedNetworkHosts = [\"example.com\"]\n\
allowedProcesses = [\"echo\"]",
        );
    fs::write(probe_work.join("dc-extension.toml"), custom_manifest).expect("write manifest");

    let (probe_manifest, _) = load_unified_manifest_from_dir(&probe_work).expect("load probe");
    install_unified_extension(
        &config_dir,
        &probe_work,
        true,
        true,
        &probe_manifest.permissions,
    )
    .expect("install probe");

    let discovered =
        discover_extensions_unified(&config_dir, Some(&workspace), Some("default"), true)
            .expect("discover");
    let host = ExtensionHostManager::new();
    host.activate_for_event(&discovered, "onStartup", &workspace, &config_dir, true)
        .expect("activate both");

    // --- 1. File-system confinement & `.dcaiignore` ---
    let ok_read = host
        .execute_command(
            &discovered,
            "probe.readWorkspace",
            "allowed.txt",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect("reading allowed workspace file should succeed");
    assert_eq!(ok_read.message, "HELLO_WORKSPACE");

    for blocked_path in [
        "../outside-secret.txt",
        "/etc/passwd",
        ".env",
        "keys.secret",
        #[cfg(unix)]
        "escape_link.txt",
    ] {
        let err = host
            .execute_command(
                &discovered,
                "probe.readWorkspace",
                blocked_path,
                None,
                &workspace,
                &config_dir,
                true,
            )
            .expect_err(&format!("expected path '{blocked_path}' to be rejected"));
        assert!(
            err.message.to_lowercase().contains("permission")
                || err.message.to_lowercase().contains("denied")
                || err.message.to_lowercase().contains("blocked")
                || err.message.to_lowercase().contains("escape")
                || err.message.to_lowercase().contains("traversal")
                || err.message.to_lowercase().contains("dcaiignore")
                || err.message.to_lowercase().contains("outside")
                || err.message.to_lowercase().contains("absolute"),
            "unexpected error for '{blocked_path}': {}",
            err.message
        );
    }

    // Write to workspace without `workspaceWrite` -> rejected; write/read own extension data -> allowed!
    let ws_write_err = host
        .execute_command(
            &discovered,
            "probe.writeWorkspace",
            "hacked.txt|evil",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect_err("workspaceWrite not granted");
    assert!(
        ws_write_err.message.to_lowercase().contains("permission")
            || ws_write_err
                .message
                .to_lowercase()
                .contains("workspacewrite")
    );

    host.execute_command(
        &discovered,
        "probe.writeExtData",
        "cache.json|{\"ok\":true}",
        None,
        &workspace,
        &config_dir,
        true,
    )
    .expect("extensionData write allowed");
    let ext_read = host
        .execute_command(
            &discovered,
            "probe.readExtData",
            "cache.json",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect("extensionData read allowed");
    assert_eq!(ext_read.message, "{\"ok\":true}");

    // --- 2. Network host allowlist & SSRF blocking ---
    for blocked_url in [
        "https://evil.example.org/steal",
        "http://127.0.0.1:8080/admin",
        "http://169.254.169.254/latest/meta-data/",
        "http://10.0.0.1/internal",
        "http://[::1]:8080/",
    ] {
        let err = host
            .execute_command(
                &discovered,
                "probe.httpGet",
                blocked_url,
                None,
                &workspace,
                &config_dir,
                true,
            )
            .expect_err(&format!("URL '{blocked_url}' must be blocked"));
        assert!(
            err.message.to_lowercase().contains("permission")
                || err.message.to_lowercase().contains("blocked")
                || err.message.to_lowercase().contains("allow")
                || err.message.to_lowercase().contains("ssrf")
                || err.message.to_lowercase().contains("private")
                || err.message.to_lowercase().contains("host")
                || err.message.to_lowercase().contains("https"),
            "unexpected network error for '{blocked_url}': {}",
            err.message
        );
    }

    // --- 3. Process sandbox ---
    for bad_proc in [
        "sh|-c|id",
        "bash|-c|whoami",
        "../bin/echo|hi",
        "curl|https://x",
    ] {
        let err = host
            .execute_command(
                &discovered,
                "probe.runProcess",
                bad_proc,
                None,
                &workspace,
                &config_dir,
                true,
            )
            .expect_err(&format!("process '{bad_proc}' must be blocked"));
        assert!(
            err.message.to_lowercase().contains("allow")
                || err.message.to_lowercase().contains("shell")
                || err.message.to_lowercase().contains("permission")
                || err.message.to_lowercase().contains("denied")
                || err.message.to_lowercase().contains("path"),
            "unexpected process error for '{bad_proc}': {}",
            err.message
        );
    }
    let echo_ok = host
        .execute_command(
            &discovered,
            "probe.runProcess",
            "echo|sandbox-ok",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect("allowlisted echo must succeed");
    assert!(echo_ok.message.contains("sandbox-ok"));

    // --- 4. Fuel / Epoch termination of infinite loop ---
    let loop_err = host
        .execute_command(
            &discovered,
            "probe.infiniteLoop",
            "",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect_err("infinite loop must terminate via fuel/epoch");
    assert!(
        loop_err.message.to_lowercase().contains("fuel")
            || loop_err.message.to_lowercase().contains("timeout")
            || loop_err.message.to_lowercase().contains("limit")
            || loop_err.message.to_lowercase().contains("interrupt"),
        "expected fuel/timeout error, got: {}",
        loop_err.message
    );

    // --- 5. Memory limit enforcement (StoreLimits 4 MiB vs 32 MiB alloc) ---
    let oom_err = host
        .execute_command(
            &discovered,
            "probe.oom",
            "",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect_err("32 MiB allocation must fail under 4 MiB StoreLimits");
    assert!(!oom_err.message.is_empty());

    // --- 6. Trap/crash isolation: panic in security-probe MUST NOT harm host or reference-todo-linter! ---
    let trap_err = host
        .execute_command(
            &discovered,
            "probe.trap",
            "",
            None,
            &workspace,
            &config_dir,
            true,
        )
        .expect_err("trap must return clean error");
    assert!(!trap_err.message.is_empty());

    let doc = ExtensionDocumentSnapshot {
        file_path: "src/still_alive.rs".to_string(),
        language_id: "rust".to_string(),
        text: "// TODO: host survived sibling trap\n".to_string(),
    };
    let sibling_res = host
        .execute_command(
            &discovered,
            "referenceTodo.scanSummary",
            "{}",
            Some(&doc),
            &workspace,
            &config_dir,
            true,
        )
        .expect("sibling extension must remain completely healthy after probe trap");
    assert!(sibling_res.ok);
}

#[test]
fn restricted_mode_blocks_install_activation_and_unloads_running_extensions() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let workspace = tmp.path().join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");

    let (manifest, _) = load_unified_manifest_from_dir(&todo_linter_dir()).expect("load");
    // Restricted Mode refuses install.
    let err = install_unified_extension(
        &config_dir,
        &todo_linter_dir(),
        true,
        false,
        &manifest.permissions,
    )
    .expect_err("install must fail in Restricted Mode");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // Install while trusted, then switch to Restricted Mode -> must unload & block.
    install_unified_extension(
        &config_dir,
        &todo_linter_dir(),
        true,
        true,
        &manifest.permissions,
    )
    .expect("install trusted");

    let discovered_restricted =
        discover_extensions_unified(&config_dir, Some(&workspace), Some("default"), false)
            .expect("discover restricted");
    let todo_restricted = discovered_restricted
        .iter()
        .find(|e| e.manifest.id == "dev-commander.reference-todo-linter")
        .expect("found");
    assert!(
        !todo_restricted.enabled,
        "WASM extension must be disabled in Restricted Mode"
    );

    let host = ExtensionHostManager::new();
    let act_err = host
        .activate_for_event(
            &discovered_restricted,
            "onStartup",
            &workspace,
            &config_dir,
            false,
        )
        .expect_err("activate must fail in Restricted Mode");
    assert_eq!(act_err.code, DcErrorCode::PermissionDenied);

    // Activate while trusted, then drop trust -> host immediately unloads all extensions.
    let discovered_trusted =
        discover_extensions_unified(&config_dir, Some(&workspace), Some("default"), true)
            .expect("disc");
    let snap = host
        .activate_for_event(
            &discovered_trusted,
            "onStartup",
            &workspace,
            &config_dir,
            true,
        )
        .expect("activate trusted");
    assert_eq!(snap.loaded_extensions.len(), 1);

    host.sync_workspace_trust(false).expect("drop trust");
    let snap_after = host.snapshot().expect("snapshot");
    assert!(snap_after.restricted_mode);
    assert!(snap_after.loaded_extensions.is_empty());
    assert!(snap_after.commands.is_empty());
}

#[test]
fn per_workspace_disable_and_dc_extensions_json_recommendations() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");
    let ws_a = tmp.path().join("project-a");
    let ws_b = tmp.path().join("project-b");
    fs::create_dir_all(ws_a.join(".dc")).expect("ws_a .dc");
    fs::create_dir_all(&ws_b).expect("ws_b");

    // `.dc/extensions.json` recommendations
    fs::write(
        ws_a.join(".dc").join("extensions.json"),
        r#"{
            // Preferred Dev Commander workspace recommendations
            "recommendations": ["dev-commander.reference-todo-linter", "dev-commander.reference-lang-pack"],
            "unwantedRecommendations": ["legacy.deprecated-pack"]
        }"#,
    )
    .expect("write .dc/extensions.json");
    let recs = parse_workspace_recommendations_unified(&ws_a).expect("parse recs");
    assert_eq!(
        recs.recommendations,
        vec![
            "dev-commander.reference-todo-linter".to_string(),
            "dev-commander.reference-lang-pack".to_string()
        ]
    );
    assert_eq!(
        recs.unwanted_recommendations,
        vec!["legacy.deprecated-pack".to_string()]
    );

    // Per-workspace disable: disabled in ws_a, still enabled in ws_b!
    let (manifest, _) = load_unified_manifest_from_dir(&todo_linter_dir()).expect("load");
    install_unified_extension(
        &config_dir,
        &todo_linter_dir(),
        true,
        true,
        &manifest.permissions,
    )
    .expect("install");

    set_extension_workspace_disabled(
        &config_dir,
        &ws_a,
        "dev-commander.reference-todo-linter",
        true,
    )
    .expect("disable in ws_a");

    let list_a =
        discover_extensions_unified(&config_dir, Some(&ws_a), Some("default"), true).expect("a");
    let list_b =
        discover_extensions_unified(&config_dir, Some(&ws_b), Some("default"), true).expect("b");
    let ext_a = list_a
        .iter()
        .find(|e| e.manifest.id == "dev-commander.reference-todo-linter")
        .expect("ext_a");
    let ext_b = list_b
        .iter()
        .find(|e| e.manifest.id == "dev-commander.reference-todo-linter")
        .expect("ext_b");
    assert!(!ext_a.enabled, "extension must be disabled in project-a");
    assert!(ext_b.enabled, "extension must remain enabled in project-b");
}

#[tokio::test]
async fn static_registry_publish_sha256_verify_tamper_detection_and_no_fictional_default() {
    // Verify MarketplaceClient::default() contains NO fictional registry.devcommander.dev endpoint!
    let default_client = MarketplaceClient::default();
    assert!(
        default_client
            .sources()
            .iter()
            .all(|s| !s.base_url.contains("devcommander.dev")),
        "MarketplaceClient::default() must never point to a fictional domain"
    );

    let tmp = TempDir::new().expect("tempdir");
    let registry_dir = tmp.path().join("static-registry");
    let config_dir = tmp.path().join("config");

    let published = publish_extension_to_registry(&todo_linter_dir(), None, Some(&registry_dir))
        .expect("publish");
    assert!(published.archive_path.is_file());
    assert_eq!(published.sha256.len(), 64);

    let index = fetch_static_registry_index(registry_dir.to_str().expect("utf8"), false)
        .await
        .expect("fetch static index");
    assert_eq!(index.packages.len(), 1);
    assert_eq!(index.packages[0].id, "dev-commander.reference-todo-linter");

    // Legitimate install succeeds with SHA-256 verification.
    let (manifest, _) = load_unified_manifest_from_dir(&todo_linter_dir()).expect("load");
    let installed = install_from_static_registry(
        registry_dir.to_str().expect("utf8"),
        "dev-commander.reference-todo-linter",
        None,
        &config_dir,
        true,
        true,
        &manifest.permissions,
        false,
    )
    .await
    .expect("install from static registry");
    assert_eq!(
        installed.extension.manifest.id,
        "dev-commander.reference-todo-linter"
    );

    // Tamper 1 byte in archive -> SHA-256 mismatch MUST reject install!
    let mut bytes = fs::read(&published.archive_path).expect("read archive");
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    fs::write(&published.archive_path, &bytes).expect("tamper archive");

    let tamper_err = install_from_static_registry(
        registry_dir.to_str().expect("utf8"),
        "dev-commander.reference-todo-linter",
        None,
        &config_dir,
        true,
        true,
        &manifest.permissions,
        false,
    )
    .await
    .expect_err("tampered archive MUST fail SHA-256 verification");
    assert!(
        tamper_err.message.to_lowercase().contains("sha-256")
            || tamper_err.message.to_lowercase().contains("checksum")
            || tamper_err.message.to_lowercase().contains("mismatch"),
        "expected checksum mismatch error, got: {}",
        tamper_err.message
    );
}

#[test]
fn vsix_compatibility_audit_honestly_reports_declarative_vs_unexecuted_js_code() {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("extension/package.json", opts).expect("pkg");
        zip.write_all(
            br#"{
                "name": "sample-hybrid",
                "publisher": "acme",
                "version": "1.2.3",
                "main": "./dist/extension.js",
                "contributes": {
                    "themes": [{"id": "acme-dark", "label": "Acme Dark", "uiTheme": "vs-dark", "path": "./themes/dark.json"}],
                    "grammars": [{"language": "acme", "scopeName": "source.acme", "path": "./syntaxes/acme.tmLanguage.json"}],
                    "commands": [{"command": "acme.format", "title": "Acme: Format"}]
                }
            }"#,
        )
        .expect("write pkg");
        zip.start_file("extension/dist/extension.js", opts)
            .expect("js");
        zip.write_all(b"exports.activate = function() {};")
            .expect("write js");
        zip.start_file("extension/themes/dark.json", opts)
            .expect("theme");
        zip.write_all(b"{}").expect("write theme");
        zip.finish().expect("finish");
    }

    let report =
        audit_vsix_archive_bytes("acme.sample-hybrid", &buf.into_inner()).expect("audit vsix");
    assert!(report.has_unexecuted_code);
    assert!(
        report
            .adopted_declarative
            .iter()
            .any(|item| item.to_lowercase().contains("theme"))
    );
    assert!(
        report
            .ignored_code_parts
            .iter()
            .any(|f| f.contains("dist/extension.js"))
    );
    assert!(
        report.summary.to_lowercase().contains("not executed")
            || report.summary.to_lowercase().contains("javascript")
            || report.summary.to_lowercase().contains("declarative")
    );
}

#[test]
fn permissions_approval_required_before_unified_install() {
    let tmp = TempDir::new().expect("tempdir");
    let config_dir = tmp.path().join("config");

    // Missing `wasmExecution` from approved_permissions -> rejected with PermissionDenied!
    let err = install_unified_extension(
        &config_dir,
        &todo_linter_dir(),
        true,
        true,
        &[ExtensionPermission::WorkspaceRead],
    )
    .expect_err("unapproved permissions must fail");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
