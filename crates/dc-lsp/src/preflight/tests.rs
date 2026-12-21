use super::*;
use crate::client::LspClient;
use crate::discovery::{ServerDiscoverySource, detect_language_servers_with_env};
use tempfile::TempDir;

#[cfg(unix)]
fn write_test_script(dir: &Path, name: &str, unix_body: &str, _windows_body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    std::fs::create_dir_all(dir).expect("create bin dir");
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{unix_body}\n")).expect("write unix script");
    let mut perms = std::fs::metadata(&path).expect("meta").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod +x");
    path
}

#[cfg(windows)]
fn write_test_script(dir: &Path, name: &str, _unix_body: &str, windows_body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("create bin dir");
    let path = dir.join(format!("{name}.cmd"));
    std::fs::write(&path, format!("@echo off\r\n{windows_body}\r\n"))
        .expect("write windows cmd script");
    path
}

#[test]
fn genuine_rust_analyzer_version_passes_preflight() {
    let tmp = TempDir::new().expect("tempdir");
    let bin = write_test_script(
        tmp.path(),
        "rust-analyzer",
        "echo 'rust-analyzer 1.85.0 (4d91de4e48 2025-02-17)'\nexit 0",
        "echo rust-analyzer 1.85.0 (4d91de4e48 2025-02-17)\r\nexit /b 0",
    );

    let outcome = probe_server_binary(
        LspServerKind::RustAnalyzer,
        &bin,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    assert!(
        outcome.is_available(),
        "expected available, got {outcome:?}"
    );
    match outcome {
        PreFlightOutcome::Available { version } => {
            assert!(
                version
                    .as_deref()
                    .is_some_and(|v| v.contains("rust-analyzer 1.85.0")),
                "unexpected version: {version:?}"
            );
        }
        PreFlightOutcome::Unavailable(err) => panic!("unexpected failure: {err:?}"),
    }
}

#[test]
fn rustup_unknown_binary_shim_fails_with_actionable_hint() {
    let tmp = TempDir::new().expect("tempdir");
    let cargo_bin = tmp.path().join(".cargo").join("bin");
    let shim = write_test_script(
        &cargo_bin,
        "rust-analyzer",
        "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable-aarch64-apple-darwin'.\" >&2\nexit 1",
        "echo error: Unknown binary 'rust-analyzer' in official toolchain 'stable-x86_64-pc-windows-msvc'. 1>&2\r\nexit /b 1",
    );

    assert!(is_likely_rustup_shim_path(&shim));
    let outcome = probe_server_binary(
        LspServerKind::RustAnalyzer,
        &shim,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    let failure = outcome.failure().expect("shim must fail pre-flight");
    assert_eq!(failure.kind, PreFlightFailureKind::MissingRustupComponent);
    assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
    assert_eq!(failure.exit_code, Some(1));
    assert!(failure.detail.contains("Unknown binary"));

    let err = failure.to_dc_error(LspServerKind::RustAnalyzer);
    assert_eq!(err.code, DcErrorCode::NotFound);
    assert!(
        err.message.contains("rustup component add rust-analyzer"),
        "missing install hint in error: {}",
        err.message
    );
}

#[test]
fn rustup_not_installed_and_generic_nonzero_fail_with_actionable_hint() {
    let tmp = TempDir::new().expect("tempdir");
    let not_installed = write_test_script(
        &tmp.path().join("shim1"),
        "rust-analyzer",
        "echo \"error: 'rust-analyzer' is not installed for the toolchain 'stable'.\" >&2\nexit 1",
        "echo error: 'rust-analyzer' is not installed for the toolchain 'stable'. 1>&2\r\nexit /b 1",
    );
    let outcome1 = probe_server_binary(
        LspServerKind::RustAnalyzer,
        &not_installed,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    let failure1 = outcome1.failure().expect("not-installed shim must fail");
    assert_eq!(failure1.kind, PreFlightFailureKind::MissingRustupComponent);
    assert_eq!(failure1.install_hint, RUST_ANALYZER_INSTALL_HINT);

    let generic_fail = write_test_script(
        &tmp.path().join("shim2"),
        "rust-analyzer",
        "echo 'fatal: broken wrapper' >&2\nexit 127",
        "echo fatal: broken wrapper 1>&2\r\nexit /b 127",
    );
    let outcome2 = probe_server_binary(
        LspServerKind::RustAnalyzer,
        &generic_fail,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    let failure2 = outcome2.failure().expect("non-zero binary must fail");
    assert_eq!(failure2.kind, PreFlightFailureKind::NonZeroExit);
    assert_eq!(failure2.exit_code, Some(127));
    assert_eq!(failure2.install_hint, RUST_ANALYZER_INSTALL_HINT);
    assert!(
        failure2
            .to_dc_error(LspServerKind::RustAnalyzer)
            .message
            .contains("rustup component add rust-analyzer")
    );
}

#[test]
fn slow_hanging_binary_times_out_and_is_killed_cleanly() {
    let tmp = TempDir::new().expect("tempdir");
    let slow = write_test_script(
        tmp.path(),
        "rust-analyzer",
        "exec sleep 30",
        "ping -n 30 127.0.0.1 >nul",
    );

    let started = Instant::now();
    let outcome = probe_server_binary_with_timeout(
        LspServerKind::RustAnalyzer,
        &slow,
        Some(tmp.path()),
        &BTreeMap::new(),
        Duration::from_millis(150),
    );
    let elapsed = started.elapsed();

    let failure = outcome.failure().expect("hanging binary must time out");
    assert_eq!(failure.kind, PreFlightFailureKind::TimedOut);
    assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
    assert!(
        elapsed < Duration::from_secs(5),
        "probe must return promptly after killing timed-out child, took {elapsed:?}"
    );
}

#[test]
fn nonexistent_binary_fails_cleanly_as_spawn_error() {
    let tmp = TempDir::new().expect("tempdir");
    let missing = tmp.path().join("does-not-exist").join("rust-analyzer");

    let outcome = probe_server_binary(
        LspServerKind::RustAnalyzer,
        &missing,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    let failure = outcome.failure().expect("missing binary must fail");
    assert_eq!(failure.kind, PreFlightFailureKind::SpawnError);
    assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
    assert!(
        failure
            .to_dc_error(LspServerKind::RustAnalyzer)
            .message
            .contains("rustup component add rust-analyzer")
    );
}

#[test]
fn classify_probe_output_handles_rustup_variants_without_false_positives() {
    let bin = Path::new("/Users/dev/.cargo/bin/rust-analyzer");

    let ok = classify_probe_output(
        LspServerKind::RustAnalyzer,
        bin,
        Some(0),
        true,
        "rust-analyzer 0.3.2345-standalone (abc1234 2025-03-03)\n",
        "",
    );
    assert!(ok.is_available());

    for sample in [
        "error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.",
        "error: 'rust-analyzer' is not installed for the toolchain 'stable'.",
        "To install, run `rustup component add rust-analyzer`",
        "error: the 'rust-analyzer' binary is not applicable to the toolchain",
        "error: no default toolchain is configured",
    ] {
        let res =
            classify_probe_output(LspServerKind::RustAnalyzer, bin, Some(1), false, "", sample);
        let failure = res.failure().expect("rustup error must fail");
        assert_eq!(
            failure.kind,
            PreFlightFailureKind::MissingRustupComponent,
            "failed to classify: {sample}"
        );
        assert_eq!(failure.install_hint, RUST_ANALYZER_INSTALL_HINT);
    }
}

#[test]
fn discovery_skips_broken_rustup_shim_and_falls_back_to_working_binary() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("rust-project");
    std::fs::create_dir_all(&workspace).expect("create workspace");

    let cargo_home = tmp.path().join("cargo-home");
    let cargo_bin = cargo_home.join("bin");
    let _broken_shim = write_test_script(
        &cargo_bin,
        "rust-analyzer",
        "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.\" >&2\nexit 1",
        "echo error: Unknown binary 'rust-analyzer' in official toolchain 'stable'. 1>&2\r\nexit /b 1",
    );

    // Case 1: Only broken rustup shim exists in PATH and CARGO_HOME/bin -> NOT detected!
    let only_shim_path = std::env::join_paths([cargo_bin.as_path()]).expect("join paths");
    let detected_none = detect_language_servers_with_env(
        &workspace,
        Some(only_shim_path.as_os_str()),
        Some(&cargo_home),
    );
    assert!(
        detected_none
            .iter()
            .all(|s| s.kind != LspServerKind::RustAnalyzer),
        "broken rustup shim in PATH must not be reported as available: {detected_none:?}"
    );

    // Case 1b: Broken rustup shim exists ONLY in CARGO_HOME/bin (empty PATH) -> NOT detected!
    let detected_cargo_only = detect_language_servers_with_env(&workspace, None, Some(&cargo_home));
    assert!(
        detected_cargo_only
            .iter()
            .all(|s| s.kind != LspServerKind::RustAnalyzer),
        "broken rustup shim in CARGO_HOME/bin must not be reported as available: {detected_cargo_only:?}"
    );

    // Case 2: Broken rustup shim precedes a genuine binary in PATH -> genuine binary wins!
    let homebrew_bin = tmp.path().join("homebrew-bin");
    let working_ra = write_test_script(
        &homebrew_bin,
        "rust-analyzer",
        "echo 'rust-analyzer 1.85.0'\nexit 0",
        "echo rust-analyzer 1.85.0\r\nexit /b 0",
    );
    let combined_path =
        std::env::join_paths([cargo_bin.as_path(), homebrew_bin.as_path()]).expect("join");
    let detected_fallback = detect_language_servers_with_env(
        &workspace,
        Some(combined_path.as_os_str()),
        Some(&cargo_home),
    );
    let ra = detected_fallback
        .iter()
        .find(|s| s.kind == LspServerKind::RustAnalyzer)
        .expect("working rust-analyzer after broken shim must be detected");
    assert_eq!(ra.command, working_ra);
    assert_eq!(ra.source, ServerDiscoverySource::SystemPath);
}

#[test]
fn lsp_client_spawn_fails_fast_on_broken_rustup_shim() {
    let tmp = TempDir::new().expect("tempdir");
    let cargo_bin = tmp.path().join(".cargo").join("bin");
    let shim = write_test_script(
        &cargo_bin,
        "rust-analyzer",
        "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.\" >&2\nexit 1",
        "echo error: Unknown binary 'rust-analyzer' in official toolchain 'stable'. 1>&2\r\nexit /b 1",
    );

    let server = DetectedServer {
        kind: LspServerKind::RustAnalyzer,
        server_id: Some("rust-analyzer".to_owned()),
        name: "rust-analyzer".to_owned(),
        command: shim,
        args: Vec::new(),
        source: ServerDiscoverySource::Rustup,
        initialization_options: None,
        env: BTreeMap::new(),
    };

    let err = match LspClient::spawn(&server, tmp.path(), 0) {
        Ok(_) => panic!("broken rustup shim must fail fast before spawning LSP transport"),
        Err(err) => err,
    };
    assert_eq!(err.code, DcErrorCode::NotFound);
    assert!(
        err.message.contains("rustup component add rust-analyzer"),
        "error must contain actionable rustup install command, got: {}",
        err.message
    );
}

#[test]
fn windows_cargo_home_path_comparison_and_kind_filtered_discovery_work() {
    assert!(windows_paths_equal_case_insensitive(
        Path::new(r"C:\Users\Alice\.cargo\bin"),
        Path::new(r"c:/users/alice/.cargo/bin\"),
    ));
    assert!(!windows_paths_equal_case_insensitive(
        Path::new(r"C:\Users\Alice\.cargo\bin"),
        Path::new(r"C:\Users\Bob\.cargo\bin"),
    ));

    let tmp = TempDir::new().expect("tempdir");
    let bin = tmp.path().join("bin");
    let log = tmp.path().join("probes.txt");
    let log_s = log.to_string_lossy().replace('\\', "/");
    let _ra = write_test_script(
        &bin,
        "rust-analyzer",
        &format!("echo p >> '{log_s}'\necho 'rust-analyzer 1.85.0'\nexit 0"),
        &format!("echo p>>\"{log_s}\"\r\necho rust-analyzer 1.85.0\r\nexit /b 0"),
    );
    let path_env = std::env::join_paths([bin.as_path()]).expect("join PATH");

    // Requesting TypeScript must NEVER probe rust-analyzer.
    let ts = crate::discovery::detect_with_env_filtered(
        tmp.path(),
        Some(path_env.as_os_str()),
        None,
        true,
        Some(LspServerKind::TypeScript),
    );
    assert!(ts.is_empty());
    assert!(
        !log.exists(),
        "unrelated server kind must not probe rust-analyzer"
    );

    // Requesting RustAnalyzer probes exactly once.
    let ra = crate::discovery::detect_with_env_filtered(
        tmp.path(),
        Some(path_env.as_os_str()),
        None,
        true,
        Some(LspServerKind::RustAnalyzer),
    );
    assert_eq!(ra.len(), 1);
    assert_eq!(
        std::fs::read_to_string(&log).expect("log").lines().count(),
        1
    );
}

#[test]
fn basedpyright_langserver_preflight_uses_sibling_cli_or_handles_missing_transport() {
    let tmp = TempDir::new().expect("tempdir");

    // Case 1: Standalone `basedpyright-langserver` rejecting `--version` with vscode-languageserver's
    // "Connection input stream is not set" error (no sibling `basedpyright` CLI present).
    let no_sibling_dir = tmp.path().join("no-sibling");
    let lsp_only = write_test_script(
        &no_sibling_dir,
        "basedpyright-langserver",
        "echo \"Error: Connection input stream is not set. Use arguments of createConnection or set command line parameters: '--node-ipc', '--stdio' or '--socket={number}'\" >&2\nexit 1",
        "echo Error: Connection input stream is not set. Use arguments of createConnection or set command line parameters: '--node-ipc', '--stdio' or '--socket={number}' 1>&2\r\nexit /b 1",
    );
    let outcome_only = probe_server_binary(
        LspServerKind::Python,
        &lsp_only,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    assert!(
        outcome_only.is_available(),
        "basedpyright-langserver transport-flag error must be treated as available: {outcome_only:?}"
    );

    // Case 2: Sibling `basedpyright` CLI exists alongside `basedpyright-langserver` -> returns version!
    let with_sibling_dir = tmp.path().join("with-sibling");
    let lsp_with_sibling = write_test_script(
        &with_sibling_dir,
        "basedpyright-langserver",
        "echo \"Error: Connection input stream is not set. --stdio\" >&2\nexit 1",
        "echo Error: Connection input stream is not set. --stdio 1>&2\r\nexit /b 1",
    );
    let _cli = write_test_script(
        &with_sibling_dir,
        "basedpyright",
        "echo 'basedpyright 1.29.1'\nexit 0",
        "echo basedpyright 1.29.1\r\nexit /b 0",
    );
    let outcome_sibling = probe_server_binary(
        LspServerKind::Python,
        &lsp_with_sibling,
        Some(tmp.path()),
        &BTreeMap::new(),
    );
    match outcome_sibling {
        PreFlightOutcome::Available { version } => {
            assert!(
                version
                    .as_deref()
                    .is_some_and(|v| v.contains("basedpyright 1.29.1")),
                "expected sibling basedpyright version, got {version:?}"
            );
        }
        PreFlightOutcome::Unavailable(err) => {
            panic!("expected available via sibling CLI, got {err:?}")
        }
    }
}
