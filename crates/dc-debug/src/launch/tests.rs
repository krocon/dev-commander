use super::{
    LaunchPresetKind, VariableExpansionContext, build_zero_config_file_launch,
    build_zero_config_launch, build_zero_config_npm_script_launch, build_zero_config_test_launch,
    default_launch_presets, detect_debug_adapters_with_env, expand_launch_configuration,
    generate_launch_preset, load_workspace_launch_configs, parse_cargo_artifact_executable,
    parse_launch_json, save_dev_commander_launch_config,
};
use crate::models::{
    AdapterTransportKind, DebugAdapterKind, LaunchConfigFile, LaunchConfigSource,
    LaunchConfiguration, LaunchRequestKind,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

#[test]
fn strips_jsonc_comments_and_trailing_commas_while_preserving_urls() {
    let raw = r#"{
        // Top-level comment
        "version": "0.2.0",
        /* Multi-line
           block comment */
        "configurations": [
            {
                "name": "Dev Server", // inline comment
                "type": "chrome",
                "request": "launch",
                "url": "http://localhost:1460/*keep*/",
                "args": ["--headless",],
            },
        ],
    }"#;

    let parsed = parse_launch_json(raw).expect("parse JSONC launch.json");
    assert_eq!(parsed.version, "0.2.0");
    assert_eq!(parsed.configurations.len(), 1);
    assert_eq!(parsed.configurations[0].name, "Dev Server");
    assert_eq!(
        parsed.configurations[0].extra.get("url"),
        Some(&json!("http://localhost:1460/*keep*/"))
    );
    assert_eq!(parsed.configurations[0].args, vec!["--headless"]);

    // Escaped quotes inside string literal containing comment tokens
    let escaped = r#"{"version":"0.2.0","configurations":[{"name":"Escaped \"// not a comment\"","type":"node","request":"launch"}]}"#;
    let parsed_escaped = parse_launch_json(escaped).expect("parse escaped string");
    assert_eq!(
        parsed_escaped.configurations[0].name,
        "Escaped \"// not a comment\""
    );
}

#[test]
fn expands_workspace_file_and_env_variables() {
    let root = PathBuf::from("/workspace/dev-commander");
    let file = root.join("src").join("checkout.ts");
    let ctx = VariableExpansionContext {
        workspace_folder: root.clone(),
        file: Some(file.clone()),
        env: BTreeMap::from([("API_TOKEN".to_owned(), "secret-42".to_owned())]),
        fallback_process_env: false,
    };

    let mut cfg = generate_launch_preset(LaunchPresetKind::Node, None);
    cfg.args = vec![
        "--file=${fileBasename}".to_owned(),
        "--stem=${fileBasenameNoExtension}".to_owned(),
        "--token=${env:API_TOKEN}".to_owned(),
        "--missing=${env:NOT_SET}".to_owned(),
        "--keep=${unknownPlaceholder}".to_owned(),
    ];

    let expanded = expand_launch_configuration(&cfg, &ctx);
    assert_eq!(
        expanded.program.as_deref(),
        Some(file.to_string_lossy().as_ref())
    );
    assert_eq!(
        expanded.cwd.as_deref(),
        Some(root.to_string_lossy().as_ref())
    );
    assert_eq!(expanded.args[0], "--file=checkout.ts");
    assert_eq!(expanded.args[1], "--stem=checkout");
    assert_eq!(expanded.args[2], "--token=secret-42");
    assert_eq!(expanded.args[3], "--missing=");
    assert_eq!(expanded.args[4], "--keep=${unknownPlaceholder}");
}

#[test]
fn loads_and_merges_dev_commander_and_vscode_launch_files() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path();

    let vscode_dir = root.join(".vscode");
    std::fs::create_dir_all(&vscode_dir).expect("create .vscode");
    std::fs::write(
        vscode_dir.join("launch.json"),
        r#"{
            // Existing VS Code launch file
            "version": "0.2.0",
            "configurations": [
                { "name": "Shared Name", "type": "node", "request": "launch", "program": "old.js" },
                { "name": "VS Code Only", "type": "lldb", "request": "launch", "program": "target/debug/app" },
            ]
        }"#,
    )
    .expect("write .vscode/launch.json");

    let dc_file = LaunchConfigFile {
        version: "0.2.0".to_owned(),
        configurations: vec![LaunchConfiguration {
            name: "Shared Name".to_owned(),
            r#type: "pwa-node".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some("new.ts".to_owned()),
            ..LaunchConfiguration::default()
        }],
        compounds: Vec::new(),
    };
    save_dev_commander_launch_config(root, &dc_file).expect("save .dev-commander/launch.json");

    let loaded = load_workspace_launch_configs(root).expect("load workspace launch configs");
    assert_eq!(loaded.entries.len(), 2);
    assert_eq!(loaded.entries[0].config.name, "Shared Name");
    assert_eq!(loaded.entries[0].config.program.as_deref(), Some("new.ts"));
    assert_eq!(loaded.entries[0].source, LaunchConfigSource::DevCommander);

    assert_eq!(loaded.entries[1].config.name, "VS Code Only");
    assert_eq!(loaded.entries[1].source, LaunchConfigSource::VsCode);
}

#[test]
fn generates_workspace_tailored_presets_for_node_and_cargo() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path();
    std::fs::write(root.join("package.json"), r#"{"name":"demo"}"#).expect("package.json");
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"my-cli\"\nversion = \"0.1.0\"\n",
    )
    .expect("Cargo.toml");

    let presets = default_launch_presets(root);
    let names: Vec<&str> = presets.iter().map(|c| c.name.as_str()).collect();
    assert!(names.iter().any(|n| n.contains("Node")));
    assert!(names.iter().any(|n| n.contains("Vitest")));
    assert!(names.iter().any(|n| n.contains("Attach")));
    assert!(names.iter().any(|n| n.contains("Cargo Binary (my-cli)")));
    assert!(names.iter().any(|n| n.contains("Cargo Tests (my-cli)")));
    assert!(
        !names.iter().any(|n| n.contains("Mock")),
        "desktop presets must not advertise Mock DAP"
    );
}

#[test]
fn extracts_cargo_artifact_executable_from_json_stream() {
    let output = r#"
{"reason":"compiler-message","message":{"rendered":"warning"}}
{"reason":"compiler-artifact","target":{"name":"dc-debug"},"executable":"/tmp/target/debug/deps/dc_debug-abc123"}
{"reason":"compiler-artifact","target":{"name":"other"},"executable":"/tmp/target/debug/deps/other-def456"}
"#;
    let bin = parse_cargo_artifact_executable(output, Some("dc-debug"))
        .expect("should find dc-debug executable");
    assert_eq!(bin, PathBuf::from("/tmp/target/debug/deps/dc_debug-abc123"));
}

#[cfg(unix)]
fn create_fake_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, "#!/bin/sh\nexit 0\n").expect("write script");
    let mut perms = std::fs::metadata(path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).expect("chmod");
}

#[cfg(windows)]
fn create_fake_executable(path: &Path) {
    let with_ext = path.with_extension("exe");
    std::fs::write(with_ext, b"fake").expect("write exe");
}

#[test]
fn discovers_adapters_from_path_and_vscode_extensions() {
    let temp = TempDir::new().expect("temp dir");
    let bin_dir = temp.path().join("bin");
    std::fs::create_dir_all(&bin_dir).expect("bin dir");
    create_fake_executable(&bin_dir.join("node"));
    create_fake_executable(&bin_dir.join("python3"));
    create_fake_executable(&bin_dir.join("lldb-dap"));
    create_fake_executable(&bin_dir.join("gdb"));
    create_fake_executable(&bin_dir.join("dlv"));

    let vscode_ext = temp.path().join("vscode-ext");
    let codelldb_dir = vscode_ext
        .join("vadimcn.vscode-lldb-1.10.0")
        .join("adapter");
    std::fs::create_dir_all(&codelldb_dir).expect("codelldb dir");
    create_fake_executable(&codelldb_dir.join("codelldb"));

    let debugpy_dir = vscode_ext
        .join("ms-python.debugpy-2026.6.0")
        .join("bundled")
        .join("libs")
        .join("debugpy")
        .join("adapter");
    std::fs::create_dir_all(&debugpy_dir).expect("debugpy dir");
    std::fs::write(debugpy_dir.join("__main__.py"), "# debugpy").expect("debugpy main");

    let path_env = std::env::join_paths([bin_dir.as_path()]).expect("join PATH");
    let detected = detect_debug_adapters_with_env(
        temp.path(),
        Some(path_env.as_os_str()),
        Some(vscode_ext.as_path()),
    );

    let kinds: Vec<DebugAdapterKind> = detected.iter().map(|a| a.kind).collect();
    assert!(kinds.contains(&DebugAdapterKind::Node));
    assert!(kinds.contains(&DebugAdapterKind::Python));
    assert!(kinds.contains(&DebugAdapterKind::CodeLldb));
    assert!(kinds.contains(&DebugAdapterKind::LldbDap));
    assert!(kinds.contains(&DebugAdapterKind::Gdb));
    assert!(kinds.contains(&DebugAdapterKind::Go));
    assert!(
        !kinds.contains(&DebugAdapterKind::Mock),
        "desktop adapter discovery must not advertise Mock DAP"
    );

    // Node without js-debug-dap MUST NOT fall back to broken `node --inspect-brk=0`
    let node_adapter = detected
        .iter()
        .find(|a| a.kind == DebugAdapterKind::Node)
        .expect("node entry");
    assert!(!node_adapter.available);
    assert!(!node_adapter.args.iter().any(|a| a.contains("inspect-brk")));

    // Installing VS Code ms-vscode.js-debug extension makes Node & Browser TCP DAP available
    let js_debug_dir = vscode_ext.join("ms-vscode.js-debug-1.93.0").join("src");
    std::fs::create_dir_all(&js_debug_dir).expect("js-debug dir");
    std::fs::write(js_debug_dir.join("dapDebugServer.js"), "// dap").expect("dap server");

    let detected_with_ext = detect_debug_adapters_with_env(
        temp.path(),
        Some(path_env.as_os_str()),
        Some(vscode_ext.as_path()),
    );
    let node_ext = detected_with_ext
        .iter()
        .find(|a| a.kind == DebugAdapterKind::Node)
        .expect("node ext entry");
    assert!(node_ext.available);
    assert_eq!(node_ext.transport, AdapterTransportKind::TcpServer);
    assert!(
        node_ext
            .args
            .first()
            .is_some_and(|a| a.ends_with("dapDebugServer.js"))
    );
    assert!(
        detected_with_ext
            .iter()
            .any(|a| a.kind == DebugAdapterKind::Browser && a.available)
    );
}

#[test]
fn builds_zero_config_launches_for_ts_npm_and_tests() {
    let temp = TempDir::new().expect("temp dir");
    std::fs::write(temp.path().join("pnpm-lock.yaml"), "").expect("lockfile");
    let ts_file = temp.path().join("src").join("app.ts");
    let cfg = build_zero_config_file_launch(temp.path(), &ts_file).expect("ts launch");
    assert_eq!(cfg.r#type, "pwa-node");
    assert_eq!(cfg.source_maps, Some(true));

    let npm_cfg = build_zero_config_npm_script_launch(temp.path(), "test:unit", "pnpm");
    assert_eq!(npm_cfg.runtime_executable.as_deref(), Some("pnpm"));
    assert_eq!(npm_cfg.runtime_args, vec!["run", "test:unit"]);

    let test_cfg = build_zero_config_test_launch(
        temp.path(),
        &temp.path().join("src").join("math.spec.ts"),
        Some("adds numbers"),
        Some("vitest"),
    )
    .expect("vitest launch");
    assert_eq!(test_cfg.runtime_executable.as_deref(), Some("pnpm"));
    assert!(test_cfg.runtime_args.contains(&"vitest".to_owned()));
    assert!(test_cfg.runtime_args.contains(&"-t".to_owned()));
    assert!(test_cfg.runtime_args.contains(&"adds numbers".to_owned()));

    // Verify unified ZeroConfigLaunchRequest dispatcher (Single Source of Truth).
    std::fs::write(
        temp.path().join("Cargo.toml"),
        "[package]\nname = \"demo-bin\"\nversion = \"0.1.0\"\n",
    )
    .expect("Cargo.toml");
    let npm_auto = build_zero_config_launch(&crate::models::ZeroConfigLaunchRequest::NpmScript {
        workspace_root: temp.path().to_string_lossy().into_owned(),
        script_name: "dev".to_owned(),
        package_manager: None,
    })
    .expect("auto pm npm script");
    assert_eq!(npm_auto.runtime_executable.as_deref(), Some("pnpm"));
    assert_eq!(npm_auto.runtime_args, vec!["run", "dev"]);

    let cargo_run = build_zero_config_launch(&crate::models::ZeroConfigLaunchRequest::Cargo {
        workspace_root: temp.path().to_string_lossy().into_owned(),
        mode: "run".to_owned(),
        package_name: None,
        test_name: None,
    })
    .expect("cargo run");
    assert_eq!(cargo_run.r#type, "lldb");
    assert_eq!(
        cargo_run.cargo.as_ref().and_then(|c| c.package.as_deref()),
        Some("demo-bin")
    );
    assert!(
        cargo_run
            .cargo
            .as_ref()
            .is_some_and(|c| c.args == vec!["build", "--package", "demo-bin"])
    );
}
