//! Shared Git subprocess, path normalization, diff header parsing, and timestamp helpers.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use dc_core::{DcError, DcErrorCode, DcResult};

static SEQ_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_seq() -> u64 {
    SEQ_COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(super) fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn normalize_repo_rel_path(path: &str) -> DcResult<String> {
    let normalized = path.trim().replace('\\', "/");
    let stripped = normalized
        .strip_prefix("a/")
        .or_else(|| normalized.strip_prefix("b/"))
        .unwrap_or(&normalized);
    if stripped.is_empty() || stripped.contains('\0') || stripped.contains('\n') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Invalid repository file path: {path}"),
        ));
    }
    Ok(stripped.to_string())
}

pub(super) fn run_git_capture(repo: &Path, args: &[&str]) -> DcResult<String> {
    let mut cmd = Command::new("git");
    crate::repo::apply_hardened_git_args(&mut cmd, args);
    let output = cmd
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|err| DcError::from_io(err, repo))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let msg = combine_output(&output.stdout, &output.stderr);
        Err(DcError::with_path(DcErrorCode::Internal, msg, repo))
    }
}

pub(super) fn run_git_with_stdin(repo: &Path, args: &[&str], stdin_data: &str) -> DcResult<String> {
    let mut cmd = Command::new("git");
    crate::repo::apply_hardened_git_args(&mut cmd, args);
    let mut child = cmd
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| DcError::from_io(err, repo))?;

    // Write stdin on a dedicated thread while `wait_with_output` concurrently drains stdout/stderr
    // so large patches (>64 KB OS pipe buffer) can never deadlock.
    let writer_handle = child.stdin.take().map(|mut stdin| {
        let payload = stdin_data.as_bytes().to_vec();
        std::thread::spawn(move || stdin.write_all(&payload))
    });

    let output = child
        .wait_with_output()
        .map_err(|err| DcError::from_io(err, repo))?;

    if let Some(handle) = writer_handle {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) if !output.status.success() => {
                // Child exited early with an error (e.g., EPIPE); prefer git's stderr below.
                let _ = err;
            }
            Ok(Err(err)) => return Err(DcError::from_io(err, repo)),
            Err(_) => {
                return Err(DcError::new(
                    DcErrorCode::Internal,
                    "git stdin writer thread panicked",
                ));
            }
        }
    }

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let msg = combine_output(&output.stdout, &output.stderr);
        Err(DcError::with_path(DcErrorCode::Internal, msg, repo))
    }
}

pub(super) fn combine_output(stdout: &[u8], stderr: &[u8]) -> String {
    let out = String::from_utf8_lossy(stdout).trim().to_string();
    let err = String::from_utf8_lossy(stderr).trim().to_string();
    match (out.is_empty(), err.is_empty()) {
        (true, true) => String::new(),
        (false, true) => out,
        (true, false) => err,
        (false, false) => format!("{out}\n{err}"),
    }
}

pub fn extract_diff_git_path(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Handle C-quoted git diff header paths: `"a/foo \"b\"/bar.ts" "b/foo \"b\"/bar.ts"`
    if trimmed.starts_with('"') {
        let mut tokens = Vec::new();
        let bytes = trimmed.as_bytes();
        let mut idx = 0_usize;
        while idx < bytes.len() {
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            if bytes[idx] == b'"' {
                idx += 1;
                let mut unescaped = String::new();
                while idx < bytes.len() {
                    if bytes[idx] == b'\\' && idx + 1 < bytes.len() {
                        idx += 1;
                        match bytes[idx] {
                            b'n' => unescaped.push('\n'),
                            b't' => unescaped.push('\t'),
                            b'r' => unescaped.push('\r'),
                            b'"' => unescaped.push('"'),
                            b'\\' => unescaped.push('\\'),
                            other => unescaped.push(other as char),
                        }
                        idx += 1;
                    } else if bytes[idx] == b'"' {
                        idx += 1;
                        break;
                    } else {
                        let ch = trimmed[idx..].chars().next()?;
                        unescaped.push(ch);
                        idx += ch.len_utf8();
                    }
                }
                tokens.push(unescaped);
            } else {
                let start = idx;
                while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
                    idx += 1;
                }
                tokens.push(trimmed[start..idx].to_string());
            }
        }
        let b_tok = tokens.last()?;
        let stripped = b_tok.strip_prefix("b/").unwrap_or(b_tok.as_str());
        return (!stripped.is_empty()).then(|| stripped.to_string());
    }

    // Unquoted `a/<path> b/<path>`: prefer matching exact split where `a/<x>` == `<x>` of `b/<x>`
    // so paths containing the literal substring `" b/"` never split prematurely.
    if let Some(after_a) = trimmed.strip_prefix("a/") {
        for (pos, _) in after_a.match_indices(" b/") {
            let left = &after_a[..pos];
            let right = &after_a[pos + 3..];
            if left == right && !right.is_empty() {
                return Some(right.to_string());
            }
        }
    }

    // Fallback (e.g., rename where left != right): use the last `" b/"` delimiter.
    let (_, b_part) = trimmed.rsplit_once(" b/")?;
    let clean = b_part.trim().trim_matches('"');
    (!clean.is_empty()).then(|| clean.to_string())
}
