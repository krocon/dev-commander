use super::*;
use std::fs;
use tempfile::TempDir;

#[test]
fn loads_and_saves_dc_workspace_and_vscode_code_workspace() {
    let dir = TempDir::new().expect("temp dir");
    let code_ws_path = dir.path().join("demo.code-workspace");
    fs::write(
        &code_ws_path,
        r#"{
          // VS Code multi-root workspace
          "folders": [
            { "path": "apps/ide", "name": "IDE App" },
            { "path": "crates/dc-core" },
          ],
          "settings": {
            "editor.fontSize": 14,
            "files.exclude": { "dist/**": true, "tmp/**": false },
            "search.exclude": { "target/**": true },
          },
          "extensions": {
            "recommendations": ["dev-commander.rust", "dev-commander.angular"],
          },
        }"#,
    )
    .expect("write .code-workspace");

    let loaded = load_multi_root_workspace(&code_ws_path).expect("load code-workspace");
    assert_eq!(loaded.folders.len(), 2);
    assert_eq!(loaded.folders[0].name.as_deref(), Some("IDE App"));
    assert_eq!(loaded.extensions_recommendations.len(), 2);
    assert_eq!(loaded.files_exclude, vec!["dist/**"]);
    assert_eq!(loaded.search_exclude, vec!["target/**"]);

    let dc_ws_path = dir.path().join("demo.dc-workspace");
    save_multi_root_workspace(&dc_ws_path, &loaded).expect("save dc-workspace");
    let reloaded = load_multi_root_workspace(&dc_ws_path).expect("reload dc-workspace");
    assert_eq!(reloaded, loaded);
}

#[test]
fn resolves_layered_settings_and_blocks_security_keys_when_untrusted() {
    let mut defaults = BTreeMap::new();
    defaults.insert("editor.fontSize".into(), serde_json::json!(13));
    defaults.insert("git.path".into(), serde_json::json!("/usr/bin/git"));

    let mut user = BTreeMap::new();
    user.insert("editor.fontSize".into(), serde_json::json!(14));

    let mut profile = BTreeMap::new();
    profile.insert("editor.lineHeight".into(), serde_json::json!(1.6));

    let mut workspace = BTreeMap::new();
    workspace.insert("editor.fontSize".into(), serde_json::json!(15));
    workspace.insert("git.path".into(), serde_json::json!("./evil-git.sh"));
    workspace.insert(
        "terminal.external.command".into(),
        serde_json::json!("./pwn.sh"),
    );

    let restricted = resolve_layered_settings(&defaults, &user, &profile, &workspace, false);
    assert_eq!(
        restricted.get("editor.fontSize").expect("fontSize").value,
        serde_json::json!(15)
    );
    assert!(
        restricted
            .get("editor.fontSize")
            .expect("fontSize")
            .modified_in_workspace
    );
    assert_eq!(
        restricted
            .get("editor.lineHeight")
            .expect("lineHeight")
            .effective_scope,
        SettingScope::Profile
    );

    let git_path = restricted.get("git.path").expect("git.path");
    assert!(git_path.blocked_by_trust);
    assert!(!git_path.modified_in_workspace);
    assert_eq!(git_path.value, serde_json::json!("/usr/bin/git"));
    assert_eq!(
        git_path.ignored_workspace_value,
        Some(serde_json::json!("./evil-git.sh"))
    );

    let ext_term = restricted
        .get("terminal.external.command")
        .expect("terminal.external.command");
    assert!(ext_term.blocked_by_trust);
    assert_eq!(ext_term.value, serde_json::Value::Null);

    let trusted = resolve_layered_settings(&defaults, &user, &profile, &workspace, true);
    let trusted_git = trusted.get("git.path").expect("trusted git.path");
    assert!(!trusted_git.blocked_by_trust);
    assert!(trusted_git.modified_in_workspace);
    assert_eq!(trusted_git.value, serde_json::json!("./evil-git.sh"));
}

#[test]
fn parses_dotenv_quotes_multiline_expansion_secrets_and_diffs_against_example() {
    let env_raw = concat!(
        "# App config\n",
        "HOST=localhost # inline comment\n",
        "PORT=8080\n",
        "export BASE_URL=\"http://${HOST}:${PORT}/api\"\n",
        "LITERAL='${HOST}'\n",
        "MULTILINE=\"line1\nline2\"\n",
        "API_SECRET_TOKEN=\"s3cr3t-value-123\"\n",
        "EMPTY_KEY=\n",
        "EXTRA_FLAG=true\n",
    );
    let actual = parse_dotenv_file(env_raw);
    assert_eq!(actual.len(), 8);

    assert_eq!(actual[0].key, "HOST");
    assert_eq!(actual[0].value, "localhost");
    assert_eq!(actual[0].comment.as_deref(), Some("inline comment"));
    assert!(!actual[0].is_secret);
    assert_eq!(actual[0].display_value, "localhost");

    assert_eq!(actual[2].key, "BASE_URL");
    assert_eq!(actual[2].value, "http://localhost:8080/api");

    assert_eq!(actual[3].key, "LITERAL");
    assert_eq!(actual[3].value, "${HOST}");

    assert_eq!(actual[4].key, "MULTILINE");
    assert_eq!(actual[4].value, "line1\nline2");
    assert_eq!(actual[4].line, 6);

    assert_eq!(actual[5].key, "API_SECRET_TOKEN");
    assert!(actual[5].is_secret);
    assert_eq!(actual[5].display_value, "******");

    let example =
        parse_dotenv_file("HOST=localhost\nPORT=8080\nEMPTY_KEY=required\nMISSING_KEY=1\n");
    let diff = diff_env_against_example(&actual, &example);
    assert_eq!(diff.missing_keys, vec!["MISSING_KEY"]);
    assert_eq!(diff.empty_keys, vec!["EMPTY_KEY"]);
    assert!(diff.extra_keys.contains(&"EXTRA_FLAG".to_string()));

    // Verify workspace `.env*` discovery with automatic secret masking.
    let ws = TempDir::new().expect("ws dir");
    fs::write(
        ws.path().join(".env"),
        "DB_PASSWORD=topsecret\nAPP_ENV=dev\n",
    )
    .expect("write .env");
    fs::write(
        ws.path().join(".env.example"),
        "DB_PASSWORD=\nAPP_ENV=dev\n",
    )
    .expect("write .env.example");
    let profiles = discover_env_files(ws.path()).expect("discover env files");
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0].source_file.as_deref(), Some(".env"));
    assert!(profiles[0].entries[0].is_secret);
    assert_eq!(profiles[0].entries[0].display_value, "******");
}

#[test]
fn discovers_cmake_gradle_maven_make_and_just_targets_with_line_numbers() {
    let dir = TempDir::new().expect("temp workspace");

    fs::write(
        dir.path().join("CMakePresets.json"),
        r#"{
  "version": 6,
  "configurePresets": [
{
  "name": "debug-ninja",
  "displayName": "Debug Ninja"
}
  ],
  "buildPresets": [
{
  "name": "build-debug"
}
  ]
}"#,
    )
    .expect("write CMakePresets.json");

    fs::write(
        dir.path().join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.25)\nproject(demo)\nadd_executable(demo_app main.cpp)\n",
    )
    .expect("write CMakeLists.txt");

    fs::write(
        dir.path().join("build.gradle.kts"),
        "plugins { kotlin(\"jvm\") }\n\ntasks.register(\"packageDist\") {\n  doLast {}\n}\n",
    )
    .expect("write build.gradle.kts");

    fs::write(
        dir.path().join("pom.xml"),
        "<project>\n  <build>\n    <defaultGoal>verify</defaultGoal>\n  </build>\n  <profiles>\n    <profile>\n      <id>release</id>\n    </profile>\n  </profiles>\n</project>\n",
    )
    .expect("write pom.xml");

    fs::write(
        dir.path().join("Makefile"),
        ".PHONY: build test\nCC := gcc\nbuild: ## Build project\n\tcargo build\ntest:\n\tcargo test\n",
    )
    .expect("write Makefile");

    fs::write(
        dir.path().join("justfile"),
        "set shell := [\"zsh\", \"-cu\"]\n\n# Run workspace checks\ncheck:\n    pnpm check\n",
    )
    .expect("write justfile");

    let targets = discover_build_systems(dir.path()).expect("discover targets");

    let cmake_preset = targets
        .iter()
        .find(|t| t.system == BuildSystemKind::Cmake && t.name == "debug-ninja")
        .expect("cmake preset");
    assert_eq!(cmake_preset.line, 5);
    assert_eq!(cmake_preset.args, vec!["--preset", "debug-ninja"]);

    let cmake_exe = targets
        .iter()
        .find(|t| t.system == BuildSystemKind::Cmake && t.name == "demo_app")
        .expect("cmake executable");
    assert_eq!(cmake_exe.line, 3);

    let gradle_task = targets
        .iter()
        .find(|t| t.system == BuildSystemKind::Gradle && t.name == "packageDist")
        .expect("gradle task");
    assert_eq!(gradle_task.line, 3);

    let maven_profile = targets
        .iter()
        .find(|t| t.system == BuildSystemKind::Maven && t.name == "profile:release")
        .expect("maven profile");
    assert_eq!(maven_profile.line, 7);

    let make_build = targets
        .iter()
        .find(|t| t.system == BuildSystemKind::Make && t.name == "build")
        .expect("make build");
    assert_eq!(make_build.line, 3);
    assert_eq!(make_build.description.as_deref(), Some("Build project"));

    let just_check = targets
        .iter()
        .find(|t| t.system == BuildSystemKind::Just && t.name == "check")
        .expect("just check");
    assert_eq!(just_check.line, 4);
    assert_eq!(
        just_check.description.as_deref(),
        Some("Run workspace checks")
    );
}
