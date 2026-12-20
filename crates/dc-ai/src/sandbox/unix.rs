//! Unix (macOS Seatbelt & Linux Bubblewrap / Landlock LSM) OS sandbox implementations.

use super::{BgJobState, SandboxBackendKind, SandboxExecutionOutput, SandboxPolicy, SandboxStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

fn kill_unix_process_group(pid: u32) {
    if pid > 0 && pid <= i32::MAX as u32 {
        // SAFETY: sending `SIGKILL` to the dedicated process group `-pid` created via
        // `Command::process_group(0)` terminates both the sandbox wrapper and all grandchildren
        // (e.g. `sh -c "sleep 30"`) so no orphaned child holds stdout/stderr pipes open.
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn spawn_tokio_sandbox_child(
    mut cmd: tokio::process::Command,
    timeout: Duration,
    backend: SandboxBackendKind,
    sandboxed: bool,
    display_cmd: String,
    cancel_flag: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
    done_notify: Arc<Notify>,
) -> Result<Arc<Mutex<BgJobState>>, String> {
    use tokio::io::AsyncReadExt;

    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("Failed to spawn background sandboxed command: {err}"))?;
    let child_pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let state = Arc::new(Mutex::new(BgJobState {
        command: display_cmd,
        running: true,
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        sandboxed,
        backend,
        truncated: false,
        killed: false,
    }));

    let out_handle = stdout_pipe.map(|mut pipe| {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Ok(mut g) = st.lock() {
                    g.append_stdout(&text);
                }
            }
        })
    });

    let err_handle = stderr_pipe.map(|mut pipe| {
        let st = Arc::clone(&state);
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Ok(mut g) = st.lock() {
                    g.append_stderr(&text);
                }
            }
        })
    });

    let waiter_state = Arc::clone(&state);
    tokio::spawn(async move {
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        let (exit_code, killed) = loop {
            if cancel_flag.load(Ordering::SeqCst) {
                if let Some(pid) = child_pid {
                    kill_unix_process_group(pid);
                }
                let _ = child.kill().await;
                let _ = child.wait().await;
                break (Some(-1), true);
            }
            tokio::select! {
                biased;
                _ = cancel_notify.notified() => {
                    if cancel_flag.load(Ordering::SeqCst) {
                        if let Some(pid) = child_pid {
                            kill_unix_process_group(pid);
                        }
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        break (Some(-1), true);
                    }
                }
                _ = &mut deadline => {
                    if let Some(pid) = child_pid {
                        kill_unix_process_group(pid);
                    }
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    if let Ok(mut g) = waiter_state.lock() {
                        g.append_stderr(&format!("\n[background command timed out after {}s]", timeout.as_secs()));
                    }
                    break (Some(-1), true);
                }
                status = child.wait() => {
                    let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
                    break (Some(code), cancel_flag.load(Ordering::SeqCst));
                }
            }
        };

        let drain_timeout = Duration::from_millis(if killed { 150 } else { 1000 });
        let drain = |opt: Option<tokio::task::JoinHandle<()>>| async move {
            if let Some(h) = opt {
                let abort_h = h.abort_handle();
                if tokio::time::timeout(drain_timeout, h).await.is_err() {
                    abort_h.abort();
                }
            }
        };
        tokio::join!(drain(out_handle), drain(err_handle));
        if let Ok(mut g) = waiter_state.lock() {
            g.running = false;
            g.exit_code = exit_code;
            g.killed = killed;
        }
        done_notify.notify_waiters();
    });

    Ok(state)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use crate::sandbox::build_macos_seatbelt_profile;
    use std::path::Path;
    use std::process::Stdio;
    use tokio::process::Command;

    const SANDBOX_EXEC_BIN: &str = "/usr/bin/sandbox-exec";

    pub fn detect_sandbox_status() -> SandboxStatus {
        if Path::new(SANDBOX_EXEC_BIN).is_file() {
            SandboxStatus {
                available: true,
                backend: SandboxBackendKind::MacOsSeatbelt,
                label: "macOS Seatbelt (sandbox-exec)".to_string(),
                isolates_filesystem: true,
                isolates_network: true,
                detail: "Writes confined strictly to the active workspace root; network access disabled by default.".to_string(),
            }
        } else {
            SandboxStatus::unavailable(
                "/usr/bin/sandbox-exec was not found; auto-approval is downgraded to ask.",
            )
        }
    }

    pub async fn execute_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<SandboxExecutionOutput, String> {
        if !Path::new(SANDBOX_EXEC_BIN).is_file() {
            return Err("macOS sandbox-exec is unavailable on this host".to_string());
        }
        let canonical_root = dc_core::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;
        let profile = build_macos_seatbelt_profile(&canonical_root, policy.allow_network)?;

        let mut cmd = Command::new(SANDBOX_EXEC_BIN);
        cmd.arg("-p")
            .arg(&profile)
            .arg("--")
            .arg(program)
            .args(args)
            .current_dir(&canonical_root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = tokio::time::timeout(policy.timeout, cmd.output())
            .await
            .map_err(|_| {
                format!(
                    "Sandboxed command '{program}' timed out after {}s",
                    policy.timeout.as_secs()
                )
            })?
            .map_err(|err| format!("Failed to spawn sandboxed command '{program}': {err}"))?;

        Ok(SandboxExecutionOutput {
            exit_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            sandboxed: true,
            backend: SandboxBackendKind::MacOsSeatbelt,
        })
    }

    pub async fn spawn_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
        display_cmd: String,
        cancel_flag: Arc<AtomicBool>,
        cancel_notify: Arc<Notify>,
        done_notify: Arc<Notify>,
    ) -> Result<Arc<Mutex<BgJobState>>, String> {
        if !Path::new(SANDBOX_EXEC_BIN).is_file() {
            return Err("macOS sandbox-exec is unavailable on this host".to_string());
        }
        let canonical_root = dc_core::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;
        let profile = build_macos_seatbelt_profile(&canonical_root, policy.allow_network)?;

        let mut cmd = Command::new(SANDBOX_EXEC_BIN);
        cmd.arg("-p")
            .arg(&profile)
            .arg("--")
            .arg(program)
            .args(args)
            .current_dir(&canonical_root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        spawn_tokio_sandbox_child(
            cmd,
            policy.timeout,
            SandboxBackendKind::MacOsSeatbelt,
            true,
            display_cmd,
            cancel_flag,
            cancel_notify,
            done_notify,
        )
        .await
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::sync::OnceLock;
    use tokio::process::Command;

    const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1 << 0;
    const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

    // Landlock FS access rights (ABI v1)
    const LANDLOCK_ACCESS_FS_EXECUTE: u64 = 1 << 0;
    const LANDLOCK_ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
    const LANDLOCK_ACCESS_FS_READ_FILE: u64 = 1 << 2;
    const LANDLOCK_ACCESS_FS_READ_DIR: u64 = 1 << 3;
    const LANDLOCK_ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
    const LANDLOCK_ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
    const LANDLOCK_ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
    const LANDLOCK_ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
    const LANDLOCK_ACCESS_FS_MAKE_REG: u64 = 1 << 8;
    const LANDLOCK_ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
    const LANDLOCK_ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
    const LANDLOCK_ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
    const LANDLOCK_ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
    // Landlock FS access right (ABI v3): prevents truncating existing files outside workspace.
    const LANDLOCK_ACCESS_FS_TRUNCATE: u64 = 1 << 14;

    // Landlock network access rights (ABI v4)
    const LANDLOCK_ACCESS_NET_BIND_TCP: u64 = 1 << 0;
    const LANDLOCK_ACCESS_NET_CONNECT_TCP: u64 = 1 << 1;

    const LANDLOCK_FS_READ_ONLY: u64 =
        LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR;
    const LANDLOCK_FS_ALL_V1: u64 = LANDLOCK_ACCESS_FS_EXECUTE
        | LANDLOCK_ACCESS_FS_WRITE_FILE
        | LANDLOCK_ACCESS_FS_READ_FILE
        | LANDLOCK_ACCESS_FS_READ_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_FILE
        | LANDLOCK_ACCESS_FS_MAKE_CHAR
        | LANDLOCK_ACCESS_FS_MAKE_DIR
        | LANDLOCK_ACCESS_FS_MAKE_REG
        | LANDLOCK_ACCESS_FS_MAKE_SOCK
        | LANDLOCK_ACCESS_FS_MAKE_FIFO
        | LANDLOCK_ACCESS_FS_MAKE_BLOCK
        | LANDLOCK_ACCESS_FS_MAKE_SYM;

    #[repr(C)]
    struct LandlockRulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
    }

    #[repr(C, packed)]
    struct LandlockPathBeneathAttr {
        allowed_access: u64,
        parent_fd: i32,
    }

    static VERIFIED_BWRAP: OnceLock<Option<PathBuf>> = OnceLock::new();

    fn find_bwrap_candidate() -> Option<PathBuf> {
        for candidate in ["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("bwrap");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    fn probe_bwrap_executable(candidate: &Path) -> bool {
        let true_bin = ["/bin/true", "/usr/bin/true"]
            .into_iter()
            .find(|p| Path::new(p).is_file())
            .unwrap_or("true");
        let Ok(mut child) = std::process::Command::new(candidate)
            .args([
                "--ro-bind",
                "/",
                "/",
                "--unshare-net",
                "--unshare-pid",
                "--die-with-parent",
                "--new-session",
                "--",
                true_bin,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
            }
        }
    }

    fn find_verified_bwrap_binary() -> Option<PathBuf> {
        VERIFIED_BWRAP
            .get_or_init(|| {
                let candidate = find_bwrap_candidate()?;
                if probe_bwrap_executable(&candidate) {
                    Some(candidate)
                } else {
                    None
                }
            })
            .clone()
    }

    fn detect_landlock_abi_version() -> Option<i64> {
        // SAFETY: `landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION)` is the
        // documented read-only kernel ABI probe; passing NULL + size 0 performs no memory deref.
        let abi = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<libc::c_void>(),
                0usize,
                LANDLOCK_CREATE_RULESET_VERSION,
            )
        };
        if abi >= 1 { Some(abi) } else { None }
    }

    pub fn detect_sandbox_status() -> SandboxStatus {
        if let Some(bwrap) = find_verified_bwrap_binary() {
            return SandboxStatus {
                available: true,
                backend: SandboxBackendKind::LinuxBubblewrap,
                label: "Linux Bubblewrap (bwrap)".to_string(),
                isolates_filesystem: true,
                isolates_network: true,
                detail: format!(
                    "Using {} with read-only root, writable workspace bind mount, and --unshare-net.",
                    bwrap.display()
                ),
            };
        }
        if let Some(abi) = detect_landlock_abi_version() {
            let isolates_network = abi >= 4;
            return SandboxStatus {
                available: isolates_network,
                backend: SandboxBackendKind::LinuxLandlock,
                label: format!("Linux Landlock LSM (ABI v{abi})"),
                isolates_filesystem: true,
                isolates_network,
                detail: if isolates_network {
                    "Landlock ABI v4+ enforces workspace write confinement and TCP network denial."
                        .to_string()
                } else {
                    format!(
                        "Landlock ABI v{abi} enforces filesystem write confinement but lacks network isolation; install bubblewrap (bwrap) with user namespaces enabled for full isolation. Auto-approval is downgraded to ask."
                    )
                },
            };
        }
        SandboxStatus::unavailable(
            "Neither usable bubblewrap (bwrap) nor Linux Landlock LSM is available; auto-approval is automatically downgraded to ask.",
        )
    }

    /// Pre-allocated Landlock plan built in the parent process BEFORE `fork()`, so the
    /// `pre_exec` child hook performs zero heap allocations and remains async-signal-safe.
    struct PreparedLandlockPlan {
        attr: LandlockRulesetAttr,
        attr_size: usize,
        rules: Vec<(CString, u64, bool)>,
    }

    fn prepare_landlock_plan(
        canonical_root: &Path,
        allow_network: bool,
        abi: i64,
    ) -> Result<PreparedLandlockPlan, String> {
        let handled_fs = if abi >= 3 {
            LANDLOCK_FS_ALL_V1 | LANDLOCK_ACCESS_FS_TRUNCATE
        } else {
            LANDLOCK_FS_ALL_V1
        };
        let attr = LandlockRulesetAttr {
            handled_access_fs: handled_fs,
            handled_access_net: if !allow_network && abi >= 4 {
                LANDLOCK_ACCESS_NET_BIND_TCP | LANDLOCK_ACCESS_NET_CONNECT_TCP
            } else {
                0
            },
        };
        let attr_size = if abi >= 4 {
            std::mem::size_of::<LandlockRulesetAttr>()
        } else {
            std::mem::size_of::<u64>()
        };

        let root_c = CString::new("/")
            .map_err(|_| "Landlock root path contains interior NUL".to_string())?;
        let ws_c = CString::new(canonical_root.as_os_str().as_bytes())
            .map_err(|_| "Landlock workspace path contains interior NUL".to_string())?;
        let mut rules = vec![
            (root_c, LANDLOCK_FS_READ_ONLY, true),
            (ws_c, handled_fs, true),
        ];

        if Path::new("/dev/null").exists() {
            let dev_null_access = LANDLOCK_ACCESS_FS_READ_FILE
                | LANDLOCK_ACCESS_FS_WRITE_FILE
                | if abi >= 3 {
                    LANDLOCK_ACCESS_FS_TRUNCATE
                } else {
                    0
                };
            if let Ok(dev_null_c) = CString::new("/dev/null") {
                rules.push((dev_null_c, dev_null_access, false));
            }
        }

        Ok(PreparedLandlockPlan {
            attr,
            attr_size,
            rules,
        })
    }

    /// Async-signal-safe Landlock application invoked inside `CommandExt::pre_exec`.
    /// Performs zero heap allocations and calls only direct syscalls (`open`, `close`,
    /// `prctl`, `landlock_*`) on pre-allocated `CString` paths.
    fn apply_landlock_plan_in_child(plan: &PreparedLandlockPlan) -> std::io::Result<()> {
        // SAFETY: `plan.attr` is initialized and valid for `plan.attr_size` bytes.
        let raw_fd = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                (&plan.attr as *const LandlockRulesetAttr).cast::<libc::c_void>(),
                plan.attr_size,
                0u32,
            )
        };
        if raw_fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let ruleset_fd = raw_fd as i32;

        let result = (|| -> std::io::Result<()> {
            for (c_path, allowed_access, required) in &plan.rules {
                // SAFETY: `c_path` was pre-allocated before `fork()` and is NUL-terminated.
                let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
                if fd < 0 {
                    if *required {
                        return Err(std::io::Error::last_os_error());
                    }
                    continue;
                }
                let rule = LandlockPathBeneathAttr {
                    allowed_access: *allowed_access,
                    parent_fd: fd,
                };
                // SAFETY: `ruleset_fd` and `rule.parent_fd` are open FDs; `rule` is valid.
                let rc = unsafe {
                    libc::syscall(
                        libc::SYS_landlock_add_rule,
                        ruleset_fd,
                        LANDLOCK_RULE_PATH_BENEATH,
                        (&rule as *const LandlockPathBeneathAttr).cast::<libc::c_void>(),
                        0u32,
                    )
                };
                // SAFETY: `fd` was opened above and is owned exclusively by this loop iteration.
                unsafe {
                    libc::close(fd);
                }
                if rc < 0 && *required {
                    return Err(std::io::Error::last_os_error());
                }
            }
            // SAFETY: PR_SET_NO_NEW_PRIVS is required prior to `landlock_restrict_self`.
            if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: `ruleset_fd` is a valid Landlock ruleset descriptor.
            if unsafe { libc::syscall(libc::SYS_landlock_restrict_self, ruleset_fd, 0u32) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        })();

        // SAFETY: `ruleset_fd` was returned by `landlock_create_ruleset` and is closed once.
        unsafe {
            libc::close(ruleset_fd);
        }
        result
    }

    pub async fn execute_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
    ) -> Result<SandboxExecutionOutput, String> {
        let canonical_root = dc_core::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;

        if let Some(bwrap) = find_verified_bwrap_binary() {
            let mut cmd = Command::new(&bwrap);
            cmd.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
                .arg("--bind")
                .arg(&canonical_root)
                .arg(&canonical_root)
                .arg("--chdir")
                .arg(&canonical_root)
                .args(["--die-with-parent", "--unshare-pid", "--new-session"]);
            if !policy.allow_network {
                cmd.arg("--unshare-net");
            }
            cmd.arg("--")
                .arg(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let output = tokio::time::timeout(policy.timeout, cmd.output())
                .await
                .map_err(|_| {
                    format!(
                        "Sandboxed command '{program}' timed out after {}s",
                        policy.timeout.as_secs()
                    )
                })?
                .map_err(|err| format!("Failed to spawn bwrap sandbox for '{program}': {err}"))?;

            return Ok(SandboxExecutionOutput {
                exit_code: output.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                sandboxed: true,
                backend: SandboxBackendKind::LinuxBubblewrap,
            });
        }

        if let Some(abi) = detect_landlock_abi_version() {
            let isolates_network = abi >= 4;
            if !policy.allow_network && !isolates_network {
                return Err(format!(
                    "Linux Landlock ABI v{abi} lacks TCP network isolation (requires ABI v4+ or bubblewrap); refusing to claim full sandbox isolation"
                ));
            }
            let landlock_plan = prepare_landlock_plan(&canonical_root, policy.allow_network, abi)?;
            let mut std_cmd = std::process::Command::new(program);
            std_cmd
                .args(args)
                .current_dir(&canonical_root)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            use std::os::unix::process::CommandExt;
            // SAFETY: `landlock_plan` pre-allocates all `CString` paths in the parent before
            // `fork()`; `apply_landlock_plan_in_child` performs zero heap allocations and calls
            // only async-signal-safe syscalls (`open`, `close`, `prctl`, `landlock_*`).
            unsafe {
                std_cmd.pre_exec(move || apply_landlock_plan_in_child(&landlock_plan));
            }

            let mut cmd = Command::from(std_cmd);
            cmd.kill_on_drop(true);
            let output = tokio::time::timeout(policy.timeout, cmd.output())
                .await
                .map_err(|_| {
                    format!(
                        "Landlock-sandboxed command '{program}' timed out after {}s",
                        policy.timeout.as_secs()
                    )
                })?
                .map_err(|err| {
                    format!("Failed to spawn Landlock-sandboxed command '{program}': {err}")
                })?;

            return Ok(SandboxExecutionOutput {
                exit_code: output.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                sandboxed: true,
                backend: SandboxBackendKind::LinuxLandlock,
            });
        }

        Err("No Linux OS sandbox (bwrap or Landlock) is available on this host".to_string())
    }

    pub async fn spawn_in_sandbox(
        policy: &SandboxPolicy,
        program: &str,
        args: &[String],
        display_cmd: String,
        cancel_flag: Arc<AtomicBool>,
        cancel_notify: Arc<Notify>,
        done_notify: Arc<Notify>,
    ) -> Result<Arc<Mutex<BgJobState>>, String> {
        let canonical_root = dc_core::canonicalize(&policy.writable_root).map_err(|err| {
            format!(
                "Failed to canonicalize sandbox workspace root '{}': {err}",
                policy.writable_root.display()
            )
        })?;

        if let Some(bwrap) = find_verified_bwrap_binary() {
            let mut cmd = Command::new(&bwrap);
            cmd.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
                .arg("--bind")
                .arg(&canonical_root)
                .arg(&canonical_root)
                .arg("--chdir")
                .arg(&canonical_root)
                .args(["--die-with-parent", "--unshare-pid", "--new-session"]);
            if !policy.allow_network {
                cmd.arg("--unshare-net");
            }
            cmd.arg("--")
                .arg(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            return spawn_tokio_sandbox_child(
                cmd,
                policy.timeout,
                SandboxBackendKind::LinuxBubblewrap,
                true,
                display_cmd,
                cancel_flag,
                cancel_notify,
                done_notify,
            )
            .await;
        }

        if let Some(abi) = detect_landlock_abi_version() {
            let isolates_network = abi >= 4;
            if !policy.allow_network && !isolates_network {
                return Err(format!(
                    "Linux Landlock ABI v{abi} lacks TCP network isolation (requires ABI v4+ or bubblewrap); refusing to claim full sandbox isolation"
                ));
            }
            let landlock_plan = prepare_landlock_plan(&canonical_root, policy.allow_network, abi)?;
            let mut std_cmd = std::process::Command::new(program);
            std_cmd
                .args(args)
                .current_dir(&canonical_root)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            use std::os::unix::process::CommandExt;
            // SAFETY: `landlock_plan` pre-allocates all `CString` paths in the parent before
            // `fork()`; `apply_landlock_plan_in_child` performs zero heap allocations and calls
            // only async-signal-safe syscalls (`open`, `close`, `prctl`, `landlock_*`).
            unsafe {
                std_cmd.pre_exec(move || apply_landlock_plan_in_child(&landlock_plan));
            }
            let mut cmd = Command::from(std_cmd);
            cmd.kill_on_drop(true);

            return spawn_tokio_sandbox_child(
                cmd,
                policy.timeout,
                SandboxBackendKind::LinuxLandlock,
                true,
                display_cmd,
                cancel_flag,
                cancel_notify,
                done_notify,
            )
            .await;
        }

        Err("No Linux OS sandbox (bwrap or Landlock) is available on this host".to_string())
    }
}

pub(super) use imp::{detect_sandbox_status, execute_in_sandbox, spawn_in_sandbox};
