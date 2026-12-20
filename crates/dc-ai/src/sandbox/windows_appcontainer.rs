//! Genuine Windows AppContainer OS sandbox implementation (`#[cfg(target_os = "windows")]`).
//!
//! Enforces kernel-level filesystem write confinement and default-deny network isolation using
//! ephemeral AppContainer profiles, targeted non-destructive workspace NTFS ACLs, isolated
//! `TEMP`/`TMP` redirection, `SECURITY_CAPABILITIES`, explicit handle inheritance allowlists,
//! and Win32 Job Objects with deterministic RAII teardown order.

use super::windows::{
    OwnedHandle, build_windows_command_line, create_inheritable_pipe, create_restricted_job_object,
    to_wide_null,
};
use super::windows_appcontainer_guards::{
    AppContainerProfile, CapabilitySet, IsolatedTempDir, ProcThreadAttrList,
    ToolchainReadOnlyAclGuard, WellKnownSidBuf, WorkspaceAclGuard,
};
use super::{
    BgJobState, SandboxBackendKind, SandboxExecutionOutput, SandboxStatus,
    build_windows_environment_entries, encode_windows_env_block, format_appcontainer_profile_name,
    windows_appcontainer_status, windows_restricted_job_status,
};
use std::io::Read;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;
use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_CAPABILITIES, TOKEN_QUERY, TokenIsAppContainer,
    WinCapabilityInternetClientSid,
};
use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, TerminateJobObject};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess,
    WaitForSingleObject,
};

const APPCONTAINER_PROFILE_PREFIX: &str = "DevCommander.Sb";
const APPCONTAINER_PROBE_PREFIX: &str = "DevCommander.Probe";

static NEXT_PROFILE_SEQ: AtomicU64 = AtomicU64::new(1);
static APPCONTAINER_STATUS_CACHE: OnceLock<SandboxStatus> = OnceLock::new();

// ---------------------------------------------------------------------------
// Availability Probe & Fail-Closed Detection
// ---------------------------------------------------------------------------

fn is_current_process_in_appcontainer() -> Result<bool, String> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `GetCurrentProcess` returns a valid pseudo-handle; `token` receives the handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(format!(
            "OpenProcessToken failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let token = OwnedHandle(token);

    let mut is_ac: u32 = 0;
    let mut ret_len: u32 = 0;
    // SAFETY: `token.0` is valid and `is_ac` matches `TokenIsAppContainer` (`DWORD`).
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenIsAppContainer,
            (&raw mut is_ac).cast(),
            std::mem::size_of::<u32>() as u32,
            &mut ret_len,
        )
    };
    if ok == 0 {
        return Err(format!(
            "GetTokenInformation(TokenIsAppContainer) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(is_ac != 0)
}

fn probe_appcontainer_availability() -> SandboxStatus {
    match is_current_process_in_appcontainer() {
        Ok(true) => {
            return windows_restricted_job_status(
                "host process is already running inside an AppContainer and cannot create nested AppContainer profiles",
            );
        }
        Err(err) => {
            return windows_restricted_job_status(&err);
        }
        Ok(false) => {}
    }

    let pid = std::process::id();
    let seq = NEXT_PROFILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe_name =
        match format_appcontainer_profile_name(APPCONTAINER_PROBE_PREFIX, pid, seq, None) {
            Ok(name) => name,
            Err(err) => return windows_restricted_job_status(&err),
        };

    // Verify both profile creation/cleanup and well-known network capability SID construction.
    let profile = match AppContainerProfile::create_ephemeral(
        &probe_name,
        "Dev Commander Sandbox Probe",
        "Ephemeral AppContainer availability probe",
    ) {
        Ok(p) => p,
        Err(err) => return windows_restricted_job_status(&err),
    };

    if let Err(err) = WellKnownSidBuf::create(WinCapabilityInternetClientSid) {
        drop(profile);
        return windows_restricted_job_status(&err);
    }

    drop(profile);
    windows_appcontainer_status()
}

pub(super) fn detect_sandbox_status() -> SandboxStatus {
    APPCONTAINER_STATUS_CACHE
        .get_or_init(probe_appcontainer_availability)
        .clone()
}

// ---------------------------------------------------------------------------
// Sandboxed Execution & Live-Streaming Background Runner
// ---------------------------------------------------------------------------

enum OutputSink {
    Buffered,
    Live(Arc<Mutex<BgJobState>>),
}

fn spawn_pipe_reader(
    pipe_handle: OwnedHandle,
    live_state: Option<Arc<Mutex<BgJobState>>>,
    is_stderr: bool,
) -> std::thread::JoinHandle<Vec<u8>> {
    // SAFETY: Ownership of `pipe_handle` transfers exclusively into `std::fs::File` (which is
    // `Send` and closes the underlying handle on drop).
    let mut file = unsafe { std::fs::File::from_raw_handle(pipe_handle.into_raw().cast()) };
    std::thread::spawn(move || {
        if let Some(st) = live_state {
            let mut buf = [0u8; 4096];
            while let Ok(n) = file.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let chunk = String::from_utf8_lossy(&buf[..n]);
                if let Ok(mut g) = st.lock() {
                    if is_stderr {
                        g.append_stderr(&chunk);
                    } else {
                        g.append_stdout(&chunk);
                    }
                }
            }
            Vec::new()
        } else {
            let mut buf = Vec::new();
            let _ = file.read_to_end(&mut buf);
            buf
        }
    })
}

fn build_child_env_block(temp_dir: &Path) -> Result<Vec<u16>, String> {
    let temp_str = temp_dir
        .to_str()
        .ok_or_else(|| "Isolated AppContainer temp path is not valid UTF-8".to_string())?;
    let current_vars = std::env::vars_os().filter_map(|(k, v)| {
        let ks = k.into_string().ok()?;
        let vs = v.into_string().ok()?;
        Some((ks, vs))
    });
    let entries = build_windows_environment_entries(current_vars, temp_str)?;
    Ok(encode_windows_env_block(&entries))
}

#[allow(clippy::too_many_arguments)]
fn run_in_appcontainer_blocking(
    canonical_root: &Path,
    allow_network: bool,
    program: &str,
    args: &[String],
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    output_sink: OutputSink,
    started_tx: Option<&mut Option<tokio::sync::oneshot::Sender<Result<(), String>>>>,
) -> Result<SandboxExecutionOutput, String> {
    let pid = std::process::id();
    let seq = NEXT_PROFILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let profile_name = format_appcontainer_profile_name(
        APPCONTAINER_PROFILE_PREFIX,
        pid,
        seq,
        Some(canonical_root),
    )?;

    // Teardown order is enforced by reverse declaration order (and explicit drops below):
    // job & child handles -> pipe threads -> workspace ACL guard -> isolated temp dir -> profile.
    let profile = AppContainerProfile::create_ephemeral(
        &profile_name,
        "Dev Commander Agent Sandbox",
        "Ephemeral AppContainer sandbox for Dev Commander AI agent command execution",
    )?;
    let isolated_temp = IsolatedTempDir::create(&profile, canonical_root, pid, seq)?;
    let _acl_guard = WorkspaceAclGuard::grant(canonical_root, &profile)?;
    let _toolchain_acl =
        ToolchainReadOnlyAclGuard::grant_for_command(program, args, canonical_root, &profile);

    let env_block = build_child_env_block(isolated_temp.path())?;
    let mut capabilities = CapabilitySet::build(allow_network)?;
    let sec_caps = capabilities.security_capabilities(profile.sid());

    let job = create_restricted_job_object()?;

    // Create inheritable stdin (closed write end -> immediate EOF), stdout, and stderr pipes.
    let (stdin_read, stdin_write) = create_inheritable_pipe("stdin", false)?;
    let (stdout_read, stdout_write) = create_inheritable_pipe("stdout", true)?;
    let (stderr_read, stderr_write) = create_inheritable_pipe("stderr", true)?;
    drop(stdin_write);

    let handle_list: [HANDLE; 3] = [stdin_read.0, stdout_write.0, stderr_write.0];

    let mut attr_list = ProcThreadAttrList::new(2)?;
    // SAFETY: `sec_caps` (and its `capabilities` / `profile` backing buffers) and `handle_list`
    // stay alive and immobile on the stack until `attr_list` is dropped immediately after
    // `CreateProcessW`.
    unsafe {
        attr_list.update(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&raw const sec_caps).cast(),
            std::mem::size_of::<SECURITY_CAPABILITIES>(),
        )?;
        attr_list.update(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handle_list.as_ptr().cast(),
            std::mem::size_of_val(&handle_list),
        )?;
    }

    let mut cmdline_wide = build_windows_command_line(program, args);
    let cwd_wide = to_wide_null(canonical_root.as_os_str());

    // SAFETY: Zero-initializing C POD `STARTUPINFOEXW` and `PROCESS_INFORMATION` is valid.
    let mut startup_ex: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup_ex.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup_ex.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup_ex.StartupInfo.hStdInput = stdin_read.0;
    startup_ex.StartupInfo.hStdOutput = stdout_write.0;
    startup_ex.StartupInfo.hStdError = stderr_write.0;
    startup_ex.lpAttributeList = attr_list.as_mut_ptr();

    // SAFETY: Zero-initializing C POD `PROCESS_INFORMATION` is valid.
    let mut proc_info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

    // SAFETY: All buffers (`cmdline_wide`, `env_block`, `cwd_wide`, `startup_ex`, `attr_list`,
    // `sec_caps`, `handle_list`) are valid and live for the entire `CreateProcessW` call.
    // `STARTUPINFOEXW` is `#[repr(C)]` with `StartupInfo` as its first field, and
    // `EXTENDED_STARTUPINFO_PRESENT` instructs Windows to read `STARTUPINFOEXW`.
    let created = unsafe {
        CreateProcessW(
            std::ptr::null(),
            cmdline_wide.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_UNICODE_ENVIRONMENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW,
            env_block.as_ptr().cast(),
            cwd_wide.as_ptr(),
            (&raw const startup_ex).cast(),
            &mut proc_info,
        )
    };

    // Delete attribute list before releasing any referenced buffers/handles, and close parent's
    // copies of child pipe ends so EOF propagates once the child exits.
    drop(attr_list);
    drop(stdin_read);
    drop(stdout_write);
    drop(stderr_write);

    if created == 0 {
        return Err(format!(
            "CreateProcessW(AppContainer) failed for '{program}': {}",
            std::io::Error::last_os_error()
        ));
    }

    let child_proc = OwnedHandle(proc_info.hProcess);
    let child_thread = OwnedHandle(proc_info.hThread);

    // SAFETY: Both `job.0` and `child_proc.0` are valid handles; assign before resuming thread.
    if unsafe { AssignProcessToJobObject(job.0, child_proc.0) } == 0 {
        let os_err = std::io::Error::last_os_error();
        // SAFETY: `child_proc.0` was not assigned to `job`, so terminate the suspended child
        // process directly via `TerminateProcess` to prevent leaving an orphan process alive.
        unsafe {
            TerminateProcess(child_proc.0, 1);
            WaitForSingleObject(child_proc.0, 2_000);
        }
        return Err(format!(
            "AssignProcessToJobObject(AppContainer) failed: {os_err}"
        ));
    }

    // SAFETY: `child_thread.0` is suspended inside the assigned Job Object and ready to resume.
    if unsafe { ResumeThread(child_thread.0) } == u32::MAX {
        let os_err = std::io::Error::last_os_error();
        // SAFETY: Terminate job if resuming primary thread fails.
        unsafe {
            TerminateJobObject(job.0, 1);
            WaitForSingleObject(child_proc.0, 2_000);
        }
        return Err(format!("ResumeThread(AppContainer) failed: {os_err}"));
    }

    if let Some(tx) = started_tx.and_then(Option::take) {
        let _ = tx.send(Ok(()));
    }

    // Drain stdout & stderr concurrently so pipes never deadlock.
    let live_state = match &output_sink {
        OutputSink::Live(st) => Some(Arc::clone(st)),
        OutputSink::Buffered => None,
    };
    let out_thread = spawn_pipe_reader(stdout_read, live_state.as_ref().map(Arc::clone), false);
    let err_thread = spawn_pipe_reader(stderr_read, live_state, true);

    let deadline = std::time::Instant::now() + timeout;
    let mut terminated_reason: Option<String> = None;
    loop {
        if cancel_flag.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            // SAFETY: Terminate entire AppContainer job tree on explicit cancellation.
            unsafe {
                TerminateJobObject(job.0, 1);
                WaitForSingleObject(child_proc.0, 2_000);
            }
            terminated_reason = Some(format!(
                "Windows AppContainer command '{program}' cancelled"
            ));
            break;
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            // SAFETY: Terminate entire AppContainer job tree on timeout.
            unsafe {
                TerminateJobObject(job.0, 1);
                WaitForSingleObject(child_proc.0, 2_000);
            }
            terminated_reason = Some(format!(
                "Windows AppContainer command '{program}' timed out after {}s",
                timeout.as_secs()
            ));
            break;
        }
        let slice_ms = u32::try_from((deadline - now).as_millis().min(50)).unwrap_or(50);
        // SAFETY: `child_proc.0` is a valid process handle.
        let wait_rc = unsafe { WaitForSingleObject(child_proc.0, slice_ms) };
        if wait_rc == WAIT_OBJECT_0 {
            break;
        }
    }

    let mut exit_code: u32 = 1;
    if terminated_reason.is_none() {
        // SAFETY: `child_proc.0` has exited.
        unsafe {
            GetExitCodeProcess(child_proc.0, &mut exit_code);
        }
    }

    // Close process, thread, and job handles before joining pipes and tearing down ACL/profile
    // (closing the job handle also guarantees any surviving grandchild is killed via
    // `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
    drop(child_thread);
    drop(child_proc);
    drop(job);

    let stdout_bytes = out_thread.join().unwrap_or_default();
    let stderr_bytes = err_thread.join().unwrap_or_default();

    if let Some(reason) = terminated_reason {
        return Err(reason);
    }

    Ok(SandboxExecutionOutput {
        exit_code: exit_code as i32,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        sandboxed: true,
        backend: SandboxBackendKind::WindowsAppContainer,
    })
}

pub(super) async fn execute_in_appcontainer(
    canonical_root: PathBuf,
    allow_network: bool,
    timeout: Duration,
    program: String,
    args: Vec<String>,
) -> Result<SandboxExecutionOutput, String> {
    tokio::task::spawn_blocking(move || {
        run_in_appcontainer_blocking(
            &canonical_root,
            allow_network,
            &program,
            &args,
            timeout,
            None,
            OutputSink::Buffered,
            None,
        )
    })
    .await
    .map_err(|err| format!("Windows AppContainer worker join error: {err}"))?
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn spawn_in_appcontainer(
    canonical_root: PathBuf,
    allow_network: bool,
    timeout: Duration,
    program: String,
    args: Vec<String>,
    display_cmd: String,
    cancel_flag: Arc<AtomicBool>,
    _cancel_notify: Arc<Notify>,
    done_notify: Arc<Notify>,
) -> Result<Arc<Mutex<BgJobState>>, String> {
    let state = Arc::new(Mutex::new(BgJobState {
        command: display_cmd,
        running: true,
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        sandboxed: true,
        backend: SandboxBackendKind::WindowsAppContainer,
        truncated: false,
        killed: false,
    }));

    let (started_tx, started_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let state_bg = Arc::clone(&state);

    tokio::task::spawn_blocking(move || {
        let mut started_slot = Some(started_tx);
        let outcome = run_in_appcontainer_blocking(
            &canonical_root,
            allow_network,
            &program,
            &args,
            timeout,
            Some(&cancel_flag),
            OutputSink::Live(Arc::clone(&state_bg)),
            Some(&mut started_slot),
        );
        let startup_err = match &outcome {
            Ok(_) => None,
            Err(err_msg) => Some(err_msg.clone()),
        };
        if let Ok(mut g) = state_bg.lock() {
            match outcome {
                Ok(out) => {
                    g.exit_code = Some(out.exit_code);
                    g.killed = cancel_flag.load(Ordering::SeqCst);
                }
                Err(err_msg) => {
                    g.append_stderr(&err_msg);
                    g.exit_code = Some(-1);
                    g.killed = true;
                }
            }
            g.running = false;
        }
        if let Some(tx) = started_slot.take() {
            let _ = tx.send(Err(startup_err.unwrap_or_else(|| {
                "Windows AppContainer background job exited before signaling startup".to_string()
            })));
        }
        done_notify.notify_waiters();
    });

    match started_rx.await {
        Ok(Ok(())) => Ok(state),
        Ok(Err(err)) => Err(err),
        Err(_) => {
            let detail = state.lock().map(|g| g.stderr.clone()).unwrap_or_default();
            if detail.is_empty() {
                Err("Windows AppContainer background job failed during startup".to_string())
            } else {
                Err(detail)
            }
        }
    }
}
