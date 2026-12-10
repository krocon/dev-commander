//! Allowlisted subprocess execution sandbox for WASM extensions (`crates/dc-ext`).
//!
//! Enforces:
//! - Workspace Trust MUST be true (fail-closed in Restricted Mode).
//! - Program MUST be an explicitly declared bare binary name in `allowed_processes` and MUST
//!   pass `dc_editor_core::validate_declarative_runner_program` (rejects shells, path separators,
//!   `..`, whitespace, null bytes, and shell metacharacters).
//! - `cwd` is strictly confined within `workspace_root`.
//! - Bounded timeout and bounded stdout/stderr output capture.

use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_relative_path};
use dc_editor_core::validate_declarative_runner_program;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Maximum stdout or stderr bytes captured from an extension subprocess (256 KiB).
pub const MAX_EXT_PROCESS_OUTPUT_BYTES: usize = 256 * 1024;
/// Maximum execution wall-clock timeout for an extension subprocess (10 seconds).
pub const MAX_EXT_PROCESS_TIMEOUT_MS: u64 = 10_000;
/// Maximum argument length allowed per argv entry.
const MAX_ARG_LEN: usize = 4096;
/// Maximum argument count allowed.
const MAX_ARGS_COUNT: usize = 64;

/// Policy governing subprocess invocation from a WASM extension.
#[derive(Debug, Clone)]
pub struct ExtensionProcessPolicy {
    pub workspace_trusted: bool,
    pub allowed_processes: Vec<String>,
    pub timeout: Duration,
}

/// Output captured from a guarded subprocess run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedProcessOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Validates that a program name declared in a manifest or requested at runtime is a safe,
/// non-shell bare executable name.
pub fn validate_extension_process_program(program: &str) -> DcResult<()> {
    validate_declarative_runner_program(program)
        .map_err(|msg| DcError::new(DcErrorCode::PermissionDenied, msg))
}

/// Executes `program` with `args` strictly inside `workspace_root` after validating trust,
/// allowlist membership, argument safety, and confined `cwd`.
pub fn run_extension_process_guarded(
    workspace_root: &Path,
    program: &str,
    args: &[String],
    cwd_relative: Option<&str>,
    policy: &ExtensionProcessPolicy,
) -> DcResult<GuardedProcessOutput> {
    if !policy.workspace_trusted {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Process execution by extensions is blocked in Restricted Mode (untrusted workspace)",
        ));
    }

    validate_extension_process_program(program)?;

    if !policy.allowed_processes.iter().any(|p| p == program) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Process '{program}' is not declared in allowedProcesses"),
        ));
    }

    if args.len() > MAX_ARGS_COUNT {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Process argument count exceeds limit ({MAX_ARGS_COUNT})"),
        ));
    }
    for arg in args {
        if arg.len() > MAX_ARG_LEN || arg.contains('\0') {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Process argument contains null byte or exceeds maximum length",
            ));
        }
    }

    let cwd = match cwd_relative.map(str::trim).filter(|s| !s.is_empty()) {
        Some(rel) => {
            resolve_confined_relative_path(workspace_root, Path::new(rel)).map_err(|_| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Process cwd '{rel}' escapes workspace root"),
                )
            })?
        }
        None => workspace_root.to_path_buf(),
    };

    let mut child = Command::new(program)
        .args(args)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to spawn declared process '{program}': {err}"),
            )
        })?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut reader) = stdout_pipe {
            let _ = reader
                .take(MAX_EXT_PROCESS_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut reader) = stderr_pipe {
            let _ = reader
                .take(MAX_EXT_PROCESS_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now()
        + policy
            .timeout
            .min(Duration::from_millis(MAX_EXT_PROCESS_TIMEOUT_MS));
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        format!(
                            "Extension subprocess '{program}' exceeded timeout ({} ms)",
                            policy.timeout.as_millis()
                        ),
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed waiting for process '{program}': {err}"),
                ));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();

    Ok(GuardedProcessOutput {
        exit_code,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn denies_untrusted_unlisted_shell_and_traversal_processes() {
        let ws = TempDir::new().expect("ws");

        let untrusted = ExtensionProcessPolicy {
            workspace_trusted: false,
            allowed_processes: vec!["git".to_string()],
            timeout: Duration::from_secs(2),
        };
        let err = run_extension_process_guarded(ws.path(), "git", &[], None, &untrusted)
            .expect_err("untrusted workspace must deny process");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        let trusted = ExtensionProcessPolicy {
            workspace_trusted: true,
            allowed_processes: vec!["git".to_string(), "sh".to_string()],
            timeout: Duration::from_secs(2),
        };
        let unlisted = run_extension_process_guarded(ws.path(), "curl", &[], None, &trusted)
            .expect_err("unlisted binary must be denied");
        assert_eq!(unlisted.code, DcErrorCode::PermissionDenied);

        let shell = run_extension_process_guarded(ws.path(), "sh", &[], None, &trusted)
            .expect_err("shell interpreter must always be denied");
        assert_eq!(shell.code, DcErrorCode::PermissionDenied);

        let path_sep = run_extension_process_guarded(ws.path(), "./evil", &[], None, &trusted)
            .expect_err("relative path binary must be denied");
        assert_eq!(path_sep.code, DcErrorCode::PermissionDenied);

        let inject = run_extension_process_guarded(ws.path(), "git;id", &[], None, &trusted)
            .expect_err("shell metacharacter must be denied");
        assert_eq!(inject.code, DcErrorCode::PermissionDenied);
    }
}
