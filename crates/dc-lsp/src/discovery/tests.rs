use super::rust_runnables::strip_comments_preserving_lines;
use super::*;
use tempfile::TempDir;

#[cfg(unix)]
fn create_fake_executable(dir: &Path, name: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    std::fs::create_dir_all(dir).expect("create bin dir");
    let path = dir.join(name);
    std::fs::write(&path, "#!/bin/sh\nexit 0\n").expect("write executable");
    let mut perms = std::fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod");
    path
}

#[cfg(windows)]
fn create_fake_executable(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("create bin dir");
    let path = dir.join(format!("{name}.cmd"));
    std::fs::write(&path, "@echo off\r\n").expect("write executable");
    path
}

#[test]
fn extracts_main_sync_test_and_tokio_test_targets_with_exact_lines() {
    let src = r#"// fn main() {} -> commented out
fn helper() {}

pub fn main() {
    println!("hello");
}

#[cfg(test)]
mod tests {
    /*
    #[test]
    fn ignored_in_block_comment() {}
    */

    #[test]
    fn parses_valid_json() {
        assert_eq!(1 + 1, 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn streams_diagnostics_over_stdio() {
        assert!(true);
    }

    #[test] fn inline_smoke_test() {}
}
"#;

    let targets = extract_rust_runnable_targets(src);
    assert_eq!(targets.len(), 4);

    assert_eq!(targets[0].kind, RustRunnableKind::Main);
    assert_eq!(targets[0].name, "main");
    assert_eq!(targets[0].line, 4);
    assert_eq!(targets[0].command, "cargo run");
    assert_eq!(targets[0].args, vec!["run"]);

    assert_eq!(targets[1].kind, RustRunnableKind::Test);
    assert_eq!(targets[1].name, "parses_valid_json");
    assert_eq!(targets[1].line, 16);
    assert_eq!(targets[1].command, "cargo test parses_valid_json");
    assert_eq!(targets[1].args, vec!["test", "parses_valid_json"]);

    assert_eq!(targets[2].kind, RustRunnableKind::AsyncTest);
    assert_eq!(targets[2].name, "streams_diagnostics_over_stdio");
    assert_eq!(targets[2].line, 22);
    assert_eq!(
        targets[2].command,
        "cargo test streams_diagnostics_over_stdio"
    );

    assert_eq!(targets[3].kind, RustRunnableKind::Test);
    assert_eq!(targets[3].name, "inline_smoke_test");
    assert_eq!(targets[3].line, 26);
    assert_eq!(targets[3].command, "cargo test inline_smoke_test");
}

#[test]
fn detects_local_node_modules_and_global_rust_analyzer() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("project");
    let node_bin = workspace.join("node_modules").join(".bin");
    let global_bin = tmp.path().join("global-bin");
    let cargo_home = tmp.path().join("cargo-home");

    let vtsls_local = create_fake_executable(&node_bin, "vtsls");
    let ng_local = create_fake_executable(&node_bin, "ngserver");
    let vue_global = create_fake_executable(&global_bin, "vue-language-server");
    let _ts_global = create_fake_executable(&global_bin, "typescript-language-server");
    let ra_rustup = create_fake_executable(&cargo_home.join("bin"), "rust-analyzer");

    let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");
    let servers =
        detect_language_servers_with_env(&workspace, Some(path_env.as_os_str()), Some(&cargo_home));

    assert_eq!(servers.len(), 4);

    let ts = servers
        .iter()
        .find(|s| s.kind == LspServerKind::TypeScript)
        .expect("ts server");
    assert_eq!(ts.command, vtsls_local);
    assert_eq!(ts.source, ServerDiscoverySource::WorkspaceNodeModules);
    assert_eq!(ts.args, vec!["--stdio"]);

    let ng = servers
        .iter()
        .find(|s| s.kind == LspServerKind::Angular)
        .expect("angular server");
    assert_eq!(ng.command, ng_local);
    assert_eq!(ng.source, ServerDiscoverySource::WorkspaceNodeModules);

    let vue = servers
        .iter()
        .find(|s| s.kind == LspServerKind::Vue)
        .expect("vue server");
    assert_eq!(vue.command, vue_global);
    assert_eq!(vue.source, ServerDiscoverySource::SystemPath);

    let ra = servers
        .iter()
        .find(|s| s.kind == LspServerKind::RustAnalyzer)
        .expect("rust-analyzer");
    assert_eq!(ra.command, ra_rustup);
    assert_eq!(ra.source, ServerDiscoverySource::Rustup);
}

#[test]
fn locates_cargo_workspace_root_over_member_crate() {
    let tmp = TempDir::new().expect("tempdir");
    let root = tmp.path();
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/a\"]\n",
    )
    .expect("write root manifest");
    let member_src = root.join("crates").join("a").join("src");
    std::fs::create_dir_all(&member_src).expect("create member src");
    std::fs::write(
        root.join("crates").join("a").join("Cargo.toml"),
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
    )
    .expect("write member manifest");
    let file = member_src.join("lib.rs");
    std::fs::write(&file, "pub fn answer() -> u32 { 42 }\n").expect("write lib.rs");

    let found = detect_cargo_workspace_root(&file).expect("workspace root");
    assert_eq!(found, root);
}

#[test]
fn skips_workspace_node_modules_binaries_when_untrusted() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("untrusted-repo");
    let node_bin = workspace.join("node_modules").join(".bin");
    let global_bin = tmp.path().join("global-bin");

    let _evil_vtsls = create_fake_executable(&node_bin, "vtsls");
    let safe_global_ts = create_fake_executable(&global_bin, "typescript-language-server");

    let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");
    let restricted = detect_language_servers_with_env_and_trust(
        &workspace,
        Some(path_env.as_os_str()),
        None,
        false,
    );
    assert!(
        restricted
            .iter()
            .all(|s| s.source != ServerDiscoverySource::WorkspaceNodeModules)
    );
    let ts = restricted
        .iter()
        .find(|s| s.kind == LspServerKind::TypeScript)
        .expect("global fallback");
    assert_eq!(ts.command, safe_global_ts);
    assert_eq!(ts.source, ServerDiscoverySource::SystemPath);
}

#[test]
fn strip_comments_handles_utf8_raw_strings_and_quote_char_literals() {
    let src = r##"fn helper() {
    let euro = "€ // not a comment";
    let quote_char = '"';
    let raw = r#"// also not a comment " still raw"#;
}
#[test]
fn real_test_after_raw_string() {}"##;
    let targets = extract_rust_runnable_targets(src);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].name, "real_test_after_raw_string");
    assert_eq!(targets[0].line, 7);

    let cleaned = strip_comments_preserving_lines(src);
    assert!(cleaned[1].contains("€"));
}

#[test]
fn detects_web_and_sql_servers_with_workspace_trust_gate() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("full-stack");
    let local_bin = workspace.join("node_modules").join(".bin");
    let global_bin = tmp.path().join("global-bin");

    let _local_html = create_fake_executable(&local_bin, "vscode-html-language-server");
    let global_sql = create_fake_executable(&global_bin, "sqls");
    let global_css = create_fake_executable(&global_bin, "vscode-css-language-server");
    let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");

    let untrusted = detect_language_servers_with_env_and_trust(
        &workspace,
        Some(path_env.as_os_str()),
        None,
        false,
    );
    assert!(untrusted.iter().all(|s| s.kind != LspServerKind::Html));
    assert!(
        untrusted
            .iter()
            .any(|s| s.kind == LspServerKind::Sql && s.command == global_sql)
    );
    assert!(
        untrusted
            .iter()
            .any(|s| s.kind == LspServerKind::Css && s.command == global_css)
    );

    let trusted = detect_language_servers_with_env_and_trust(
        &workspace,
        Some(path_env.as_os_str()),
        None,
        true,
    );
    assert!(trusted.iter().any(|s| s.kind == LspServerKind::Html));
    assert!(trusted.iter().any(|s| s.kind == LspServerKind::Sql));
}

#[test]
fn detects_python_and_ruff_servers_with_priority_and_trust_gate() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("py-project");
    let venv_bin = crate::python_env::venv_bin_dir(&workspace.join(".venv"));
    let global_bin = tmp.path().join("global-bin");

    let local_based = create_fake_executable(&venv_bin, "basedpyright-langserver");
    let global_pyright = create_fake_executable(&global_bin, "pyright-langserver");
    let global_ruff = create_fake_executable(&global_bin, "ruff");
    let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");

    // Untrusted workspace MUST skip `.venv/bin/basedpyright-langserver` and use global `pyright-langserver`
    let untrusted = detect_language_servers_with_env_and_trust(
        &workspace,
        Some(path_env.as_os_str()),
        None,
        false,
    );
    let untrusted_py = untrusted
        .iter()
        .find(|s| s.kind == LspServerKind::Python)
        .expect("global pyright");
    assert_eq!(untrusted_py.command, global_pyright);
    assert_eq!(untrusted_py.source, ServerDiscoverySource::SystemPath);
    assert!(untrusted.iter().any(|s| s.kind == LspServerKind::PythonRuff
        && s.command == global_ruff
        && s.args == vec!["server"]));

    // Trusted workspace prefers `.venv/bin/basedpyright-langserver`
    let trusted = detect_language_servers_with_env_and_trust(
        &workspace,
        Some(path_env.as_os_str()),
        None,
        true,
    );
    let trusted_py = trusted
        .iter()
        .find(|s| s.kind == LspServerKind::Python)
        .expect("local basedpyright");
    assert_eq!(trusted_py.command, local_based);
    assert_eq!(trusted_py.source, ServerDiscoverySource::WorkspaceVenv);
    assert_eq!(trusted_py.args, vec!["--stdio"]);
    assert!(
        LspServerKind::Python
            .install_hint()
            .contains("basedpyright")
    );
    assert!(LspServerKind::PythonRuff.install_hint().contains("ruff"));
}

#[test]
fn recognizes_extensionless_filenames_for_dockerfile_and_ruby() {
    assert_eq!(
        server_kinds_for_path(Path::new("/repo/Dockerfile")).map(|p| p.primary),
        Some(LspServerKind::Dockerfile)
    );
    assert_eq!(
        server_kinds_for_path(Path::new("/repo/Dockerfile.prod")).map(|p| p.primary),
        Some(LspServerKind::Dockerfile)
    );
    assert_eq!(
        server_kinds_for_path(Path::new("/repo/Containerfile")).map(|p| p.primary),
        Some(LspServerKind::Dockerfile)
    );
    assert_eq!(
        server_kinds_for_path(Path::new("/repo/Gemfile")).map(|p| p.primary),
        Some(LspServerKind::Ruby)
    );
    assert_eq!(
        server_kinds_for_path(Path::new("/repo/Rakefile")).map(|p| p.primary),
        Some(LspServerKind::Ruby)
    );
}

#[test]
fn builds_isolated_env_for_gem_and_python_ide_managed_servers() {
    let dir = Path::new("/ide-cfg/lsp-servers/ruby-lsp/0.23.16");
    let gem_env = build_ide_managed_server_env(crate::registry::LspInstallStrategy::Gem, dir);
    let expected_gem = dir.join("gem").to_string_lossy().into_owned();
    assert_eq!(gem_env.get("GEM_HOME"), Some(&expected_gem));
    assert!(
        gem_env
            .get("GEM_PATH")
            .is_some_and(|p| p.starts_with(&expected_gem)),
        "GEM_PATH must include isolated gem dir: {gem_env:?}"
    );

    let py_dir = Path::new("/ide-cfg/lsp-servers/basedpyright/1.28.2");
    let py_env = build_ide_managed_server_env(crate::registry::LspInstallStrategy::Uv, py_dir);
    assert_eq!(
        py_env.get("VIRTUAL_ENV"),
        Some(&py_dir.join("venv").to_string_lossy().into_owned())
    );

    let go_opts = registry_init_options_for_kind(LspServerKind::Go)
        .expect("gopls should have registry initializationOptions");
    assert_eq!(go_opts.get("staticcheck"), Some(&Value::Bool(true)));
    assert_eq!(go_opts.get("usePlaceholders"), Some(&Value::Bool(true)));
}

#[test]
fn augmented_path_discovers_user_and_system_toolchains_preserving_base_precedence() {
    let tmp = TempDir::new().expect("tempdir");
    let base_bin = tmp.path().join("base-bin");
    let sys_bin = tmp.path().join("sys-bin");
    let fake_home = tmp.path().join("home");
    let cargo_bin = fake_home.join(".cargo").join("bin");
    let volta_bin = fake_home.join(".volta").join("bin");

    std::fs::create_dir_all(&base_bin).expect("base_bin");
    std::fs::create_dir_all(&sys_bin).expect("sys_bin");
    std::fs::create_dir_all(&cargo_bin).expect("cargo_bin");
    std::fs::create_dir_all(&volta_bin).expect("volta_bin");

    let npm_sys = create_fake_executable(&sys_bin, "npm");

    #[cfg(unix)]
    let (nvm_v20_bin, nvm_v22_bin) = {
        let nvm_root = fake_home.join(".nvm");
        let v20 = nvm_root
            .join("versions")
            .join("node")
            .join("v20.18.0")
            .join("bin");
        let v22 = nvm_root
            .join("versions")
            .join("node")
            .join("v22.14.0")
            .join("bin");
        let alias_dir = nvm_root.join("alias");
        std::fs::create_dir_all(&v20).expect("nvm v20");
        std::fs::create_dir_all(&v22).expect("nvm v22");
        std::fs::create_dir_all(&alias_dir).expect("nvm alias");
        std::fs::write(alias_dir.join("default"), "20\n").expect("write default alias");
        (v20, v22)
    };

    // Base PATH omits sys_bin (simulating a minimal macOS Finder/Dock GUI PATH).
    let base_path = std::env::join_paths([base_bin.as_path()]).expect("join base");
    let dirs = augmented_path_dirs_with_system(
        Some(base_path.as_os_str()),
        Some(&fake_home),
        vec![sys_bin.clone(), sys_bin.clone()],
    );

    assert_eq!(dirs.first(), Some(&base_bin));
    assert!(dirs.contains(&cargo_bin));
    assert!(dirs.contains(&volta_bin));
    assert_eq!(
        dirs.iter().filter(|d| *d == &sys_bin).count(),
        1,
        "duplicate dirs must be deduplicated"
    );

    #[cfg(unix)]
    {
        let pos_v20 = dirs
            .iter()
            .position(|d| d == &nvm_v20_bin)
            .expect("nvm default v20 present");
        let pos_v22 = dirs
            .iter()
            .position(|d| d == &nvm_v22_bin)
            .expect("nvm v22 present");
        assert!(
            pos_v20 < pos_v22,
            "nvm default alias (v20) must precede other installed nvm versions: {dirs:?}"
        );
    }

    assert_eq!(resolve_executable_in_dirs(&dirs, "npm"), Some(npm_sys));
}
