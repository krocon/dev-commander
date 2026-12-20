//! Windows OS sandbox dispatch (`WindowsAppContainer` primary + fail-closed
//! `WindowsRestrictedJob` fallback) and shared Win32 handle / Job Object / pipe helpers.

use super::windows_appcontainer;
use super::{BgJobState, SandboxBackendKind, SandboxExecutionOutput, SandboxPolicy, SandboxStatus};
use std::ffi::OsStr;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, SECURITY_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_QUERY,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemServices::JOB_OBJECT_UILIMIT_ALL;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessAsUserW, GetCurrentProcess,
    GetExitCodeProcess, OpenProcessToken, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};

pub(super) struct OwnedHandle(pub(super) HANDLE);

impl OwnedHandle {
    pub(super) fn into_raw(self) -> HANDLE {
        let raw = self.0;
        std::mem::forget(self);
        raw
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: `self.0` is an exclusively owned valid Win32 handle.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub(super) fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub(super) fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty()
        && !arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"'))
    {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            other => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(other);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

pub(super) fn build_windows_command_line(program: &str, args: &[String]) -> Vec<u16> {
    let mut cmdline = quote_windows_arg(program);
    for arg in args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(arg));
    }
    to_wide_null(OsStr::new(&cmdline))
}

/// Creates a Win32 Job Object with kill-on-close, active-process limit (32), and UI restrictions.
pub(super) fn create_restricted_job_object() -> Result<OwnedHandle, String> {
    // SAFETY: Passing NULL creates an anonymous Job Object owned exclusively by this process.
    let job_raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job_raw.is_null() {
        return Err(format!(
            "CreateJobObjectW failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let job = OwnedHandle(job_raw);

    // SAFETY: Zero-initializing a C POD Win32 struct is valid.
    let mut ext_limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    ext_limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
    ext_limits.BasicLimitInformation.ActiveProcessLimit = 32;
    // SAFETY: `job.0` is valid and `ext_limits` matches `JobObjectExtendedLimitInformation`.
    if unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const ext_limits).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(format!(
            "SetInformationJobObject(ExtendedLimit) failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    let ui_limits = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_ALL,
    };
    // SAFETY: `job.0` is valid and `ui_limits` matches `JobObjectBasicUIRestrictions`.
    let _ = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectBasicUIRestrictions,
            (&raw const ui_limits).cast(),
            std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
    };

    Ok(job)
}

/// Creates an anonymous pipe pair `(read_end, write_end)`.
/// When `child_gets_write` is `true`, the read end is marked non-inheritable; otherwise the write
/// end is marked non-inheritable (for child stdin).
pub(super) fn create_inheritable_pipe(
    label: &str,
    child_gets_write: bool,
) -> Result<(OwnedHandle, OwnedHandle), String> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let mut read_h: HANDLE = std::ptr::null_mut();
    let mut write_h: HANDLE = std::ptr::null_mut();
    // SAFETY: Valid output handle pointers and initialized `SECURITY_ATTRIBUTES`.
    if unsafe { CreatePipe(&mut read_h, &mut write_h, &sa, 0) } == 0 {
        return Err(format!(
            "CreatePipe({label}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let read_owned = OwnedHandle(read_h);
    let write_owned = OwnedHandle(write_h);
    let parent_handle = if child_gets_write {
        read_owned.0
    } else {
        write_owned.0
    };
    // SAFETY: `parent_handle` is a valid newly-created pipe handle; disabling inheritance prevents
    // the child process from keeping the parent's end open.
    if unsafe { SetHandleInformation(parent_handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err(format!(
            "SetHandleInformation({label}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok((read_owned, write_owned))
}

pub(super) fn detect_sandbox_status() -> SandboxStatus {
    windows_appcontainer::detect_sandbox_status()
}

pub(super) async fn execute_in_sandbox(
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
    let status = detect_sandbox_status();
    if status.backend == SandboxBackendKind::WindowsAppContainer && status.available {
        // Fail closed: once AppContainer is detected available, never silently fall back to
        // `WindowsRestrictedJob` or unsandboxed execution on setup/launch failure.
        return windows_appcontainer::execute_in_appcontainer(
            canonical_root,
            policy.allow_network,
            policy.timeout,
            program.to_string(),
            args.to_vec(),
        )
        .await;
    }

    let prog = program.to_string();
    let owned_args = args.to_vec();
    let timeout = policy.timeout;
    tokio::task::spawn_blocking(move || {
        run_in_restricted_job_blocking(&canonical_root, &prog, &owned_args, timeout, None)
    })
    .await
    .map_err(|err| format!("Windows sandbox worker join error: {err}"))?
}

pub(super) async fn spawn_in_sandbox(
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

    let status = detect_sandbox_status();
    if status.backend == SandboxBackendKind::WindowsAppContainer && status.available {
        return windows_appcontainer::spawn_in_appcontainer(
            canonical_root,
            policy.allow_network,
            policy.timeout,
            program.to_string(),
            args.to_vec(),
            display_cmd,
            cancel_flag,
            cancel_notify,
            done_notify,
        )
        .await;
    }

    let state = Arc::new(Mutex::new(BgJobState {
        command: display_cmd,
        running: true,
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
        sandboxed: false,
        backend: SandboxBackendKind::WindowsRestrictedJob,
        truncated: false,
        killed: false,
    }));
    let state_bg = Arc::clone(&state);
    let prog = program.to_string();
    let owned_args = args.to_vec();
    let timeout = policy.timeout;

    tokio::task::spawn_blocking(move || {
        let outcome = run_in_restricted_job_blocking(
            &canonical_root,
            &prog,
            &owned_args,
            timeout,
            Some(&cancel_flag),
        );
        if let Ok(mut g) = state_bg.lock() {
            match outcome {
                Ok(out) => {
                    g.append_stdout(&out.stdout);
                    g.append_stderr(&out.stderr);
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
        done_notify.notify_waiters();
    });

    Ok(state)
}

fn run_in_restricted_job_blocking(
    canonical_root: &Path,
    program: &str,
    args: &[String],
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
) -> Result<SandboxExecutionOutput, String> {
    // 1. Open current process token and derive a restricted token dropping all privileges.
    let mut proc_token: HANDLE = std::ptr::null_mut();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `proc_token` receives the opened handle.
    let opened = unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY,
            &mut proc_token,
        )
    };
    if opened == 0 {
        return Err(format!(
            "OpenProcessToken failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let proc_token = OwnedHandle(proc_token);

    let mut restricted_token: HANDLE = std::ptr::null_mut();
    // SAFETY: `proc_token.0` is valid and all optional SID/privilege slices are null with 0 count.
    let restricted = unsafe {
        CreateRestrictedToken(
            proc_token.0,
            DISABLE_MAX_PRIVILEGE,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            &mut restricted_token,
        )
    };
    if restricted == 0 {
        return Err(format!(
            "CreateRestrictedToken failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let restricted_token = OwnedHandle(restricted_token);

    // 2. Create Job Object with kill-on-close, active-process cap, and UI restrictions.
    let job = create_restricted_job_object()?;

    // 3. Create inheritable stdout / stderr pipes.
    let (stdout_read, stdout_write) = create_inheritable_pipe("stdout", true)?;
    let (stderr_read, stderr_write) = create_inheritable_pipe("stderr", true)?;

    // 4. Spawn suspended process under the restricted token.
    let mut cmdline_wide = build_windows_command_line(program, args);
    let cwd_wide = to_wide_null(canonical_root.as_os_str());

    // SAFETY: Zeroing C POD `STARTUPINFOW` and `PROCESS_INFORMATION` is valid in Win32.
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    startup.dwFlags = STARTF_USESTDHANDLES;
    startup.hStdInput = INVALID_HANDLE_VALUE;
    startup.hStdOutput = stdout_write.0;
    startup.hStdError = stderr_write.0;

    // SAFETY: Zeroing C POD `PROCESS_INFORMATION` is valid in Win32.
    let mut proc_info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

    // SAFETY: All wide strings and handles are valid for the duration of the call.
    let created = unsafe {
        CreateProcessAsUserW(
            restricted_token.0,
            std::ptr::null(),
            cmdline_wide.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_SUSPENDED | CREATE_NO_WINDOW,
            std::ptr::null(),
            cwd_wide.as_ptr(),
            &startup,
            &mut proc_info,
        )
    };
    // Close parent's write ends immediately so EOF is observed on the read pipes.
    drop(stdout_write);
    drop(stderr_write);

    if created == 0 {
        return Err(format!(
            "CreateProcessAsUserW failed for '{program}': {}",
            std::io::Error::last_os_error()
        ));
    }
    let child_proc = OwnedHandle(proc_info.hProcess);
    let child_thread = OwnedHandle(proc_info.hThread);

    // 5. Assign suspended process to Job Object before resuming its primary thread.
    // SAFETY: Both `job.0` and `child_proc.0` are valid handles.
    if unsafe { AssignProcessToJobObject(job.0, child_proc.0) } == 0 {
        // SAFETY: `child_proc.0` was not assigned to `job`, so terminate the suspended child
        // directly via `TerminateProcess` to prevent leaving an orphan process alive.
        unsafe {
            TerminateProcess(child_proc.0, 1);
            WaitForSingleObject(child_proc.0, 2_000);
        }
        return Err(format!(
            "AssignProcessToJobObject failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    // SAFETY: `child_thread.0` is suspended and ready to resume after job assignment.
    unsafe {
        ResumeThread(child_thread.0);
    }

    // Drain stdout & stderr concurrently in helper threads so pipes cannot deadlock.
    // SAFETY: Ownership of both pipe read handles transfers exclusively into `std::fs::File`
    // (which is `Send` and closes the underlying handle on drop).
    let mut stdout_file = unsafe { std::fs::File::from_raw_handle(stdout_read.into_raw().cast()) };
    let mut stderr_file = unsafe { std::fs::File::from_raw_handle(stderr_read.into_raw().cast()) };

    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_file.read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_file.read_to_end(&mut buf);
        buf
    });

    let deadline = std::time::Instant::now() + timeout;
    loop {
        if cancel_flag.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            // SAFETY: Terminate entire job tree on explicit cancellation.
            unsafe {
                TerminateJobObject(job.0, 1);
                WaitForSingleObject(child_proc.0, 2_000);
            }
            return Err(format!(
                "Windows restricted-job command '{program}' cancelled"
            ));
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            // SAFETY: Terminate entire job tree on timeout.
            unsafe {
                TerminateJobObject(job.0, 1);
                WaitForSingleObject(child_proc.0, 2_000);
            }
            return Err(format!(
                "Windows restricted-job command '{program}' timed out after {}s",
                timeout.as_secs()
            ));
        }
        let slice_ms = u32::try_from((deadline - now).as_millis().min(100)).unwrap_or(100);
        // SAFETY: `child_proc.0` is valid.
        let wait_rc = unsafe { WaitForSingleObject(child_proc.0, slice_ms) };
        if wait_rc == WAIT_OBJECT_0 {
            break;
        }
    }

    let mut exit_code: u32 = 1;
    // SAFETY: `child_proc.0` has exited.
    unsafe {
        GetExitCodeProcess(child_proc.0, &mut exit_code);
    }

    let stdout_bytes = out_thread.join().unwrap_or_default();
    let stderr_bytes = err_thread.join().unwrap_or_default();

    // Windows Job Object + Restricted Token without AppContainer ACLs does not isolate
    // filesystem writes or network access; honestly report `sandboxed: false` to stay
    // consistent with `detect_sandbox_status()` (`available: false`).
    Ok(SandboxExecutionOutput {
        exit_code: exit_code as i32,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        sandboxed: false,
        backend: SandboxBackendKind::WindowsRestrictedJob,
    })
}
