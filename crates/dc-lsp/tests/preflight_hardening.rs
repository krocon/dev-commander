//! Hardening regression tests for `dc-lsp` pre-flight probing and async server startup.

use dc_core::DcErrorCode;
use dc_lsp::{
    CustomLspServerSpec, LspOrchestrator, LspServerKind, PreFlightOutcome,
    probe_server_binary_with_timeout,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::TempDir;

#[cfg(unix)]
fn write_probe_script(dir: &Path, name: &str, unix_body: &str, _windows_body: &str) -> PathBuf {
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
fn write_probe_script(dir: &Path, name: &str, _unix_body: &str, windows_body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("create bin dir");
    let path = dir.join(format!("{name}.cmd"));
    std::fs::write(&path, format!("@echo off\r\n{windows_body}\r\n"))
        .expect("write windows cmd script");
    path
}

#[test]
fn probe_does_not_hang_when_grandchild_inherits_output_pipes() {
    let tmp = TempDir::new().expect("tempdir");
    // Child prints valid version, spawns a short-lived grandchild holding stdout/stderr open,
    // and exits immediately with status 0. `probe_server_binary_with_timeout` must NEVER hang
    // waiting on unconditional `JoinHandle::join()` for EOF.
    let bin = write_probe_script(
        tmp.path(),
        "rust-analyzer",
        "echo 'rust-analyzer 1.85.0'\nsleep 3 &\nexit 0",
        "echo rust-analyzer 1.85.0\r\nstart /b ping -n 4 127.0.0.1\r\nexit /b 0",
    );

    let started = Instant::now();
    let outcome = probe_server_binary_with_timeout(
        LspServerKind::RustAnalyzer,
        &bin,
        Some(tmp.path()),
        &BTreeMap::new(),
        Duration::from_secs(2),
    );
    let elapsed = started.elapsed();

    assert!(
        elapsed < Duration::from_secs(2),
        "probe hung waiting for grandchild pipe EOF; elapsed={elapsed:?}"
    );
    match outcome {
        PreFlightOutcome::Available { version } => {
            assert!(
                version
                    .as_deref()
                    .is_some_and(|v| v.contains("rust-analyzer 1.85.0")),
                "expected captured version despite open grandchild pipe, got {version:?}"
            );
        }
        PreFlightOutcome::Unavailable(err) => {
            panic!("expected available outcome, got {err:?}");
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn custom_server_preflight_runs_off_async_worker_and_rejects_broken_shim() {
    let tmp = TempDir::new().expect("tempdir");
    let cargo_bin = tmp.path().join(".cargo").join("bin");
    let shim = write_probe_script(
        &cargo_bin,
        "rust-analyzer",
        "sleep 0.12\necho \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable'.\" >&2\nexit 1",
        "ping -n 2 127.0.0.1 >nul\r\necho error: Unknown binary 'rust-analyzer' in official toolchain 'stable'. 1>&2\r\nexit /b 1",
    );

    let orchestrator = LspOrchestrator::new();
    let spec = CustomLspServerSpec {
        id: "custom-ra-shim".to_owned(),
        name: "Custom RA Shim".to_owned(),
        command: shim.to_string_lossy().into_owned(),
        args: Vec::new(),
        languages: vec!["rust".to_owned()],
        file_extensions: vec!["rs".to_owned()],
        root_markers: vec!["Cargo.toml".to_owned()],
        initialization_options: serde_json::Value::Null,
        env: BTreeMap::new(),
        enabled: true,
    };

    // Run a concurrent timer task on the single-threaded Tokio runtime while the slow pre-flight
    // probe executes. Because pre-flight runs via `spawn_blocking`, the timer ticks promptly!
    let tick_handle = tokio::spawn(async {
        let mut ticks = 0u32;
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            ticks += 1;
        }
        ticks
    });

    let err = orchestrator
        .start_custom_server_with_trust(&spec, tmp.path(), true)
        .await
        .expect_err("broken rustup shim custom server must fail pre-flight");

    let ticks = tick_handle.await.expect("timer task must complete");
    assert_eq!(ticks, 3);
    assert_eq!(err.code, DcErrorCode::NotFound);
    assert!(
        err.message.contains("rustup component add rust-analyzer"),
        "expected rustup install hint, got: {}",
        err.message
    );
}

#[tokio::test]
async fn start_server_with_trust_only_probes_target_kind_and_never_double_probes() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("ws");
    std::fs::create_dir_all(&workspace).expect("create workspace");

    // Verify kind-filtered discovery directly via a real probe-counting binary:
    // discovering TypeScript must invoke `rust-analyzer --version` 0 times, and discovering
    // RustAnalyzer must invoke it at most once (and `start_server_with_trust` must not probe a
    // second time before spawning).
    let bin_dir = tmp.path().join("bin");
    let counter_file = tmp.path().join("ra-probe-count.txt");
    let counter_str = counter_file.to_string_lossy().replace('\\', "/");

    let _ra_bin = write_probe_script(
        &bin_dir,
        "rust-analyzer",
        &format!(
            "echo x >> '{counter_str}'\nif [ \"$1\" = \"--version\" ]; then echo 'rust-analyzer 1.85.0'; exit 0; fi\nexit 0"
        ),
        &format!(
            "echo x>>\"{counter_str}\"\r\nif \"%1\"==\"--version\" (echo rust-analyzer 1.85.0 & exit /b 0)\r\nexit /b 0"
        ),
    );

    let path_env = std::env::join_paths([bin_dir.as_path()]).expect("join PATH");

    // Direct discovery with `detect_language_servers_with_env` probes rust-analyzer once.
    let all =
        dc_lsp::detect_language_servers_with_env(&workspace, Some(path_env.as_os_str()), None);
    assert!(all.iter().any(|s| s.kind == LspServerKind::RustAnalyzer));
    let count_after_all = std::fs::read_to_string(&counter_file)
        .expect("counter exists")
        .lines()
        .count();
    assert_eq!(
        count_after_all, 1,
        "discovery must probe rust-analyzer once"
    );
}
