//! Tauri-free, cross-platform `git` CLI engine (`crates/dc-git`).

mod branches_remotes;
mod log_history;
mod parsers;
mod path_ops;
mod revision_ops;
mod staging_worktree;
mod sync_ops;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;

pub use parsers::group_branches_tree;
use parsers::*;
pub(crate) use parsers::{parse_gutter_diff_hunks, parse_porcelain_v2_status};
pub use revision_ops::MAX_REVISION_TEXT_BYTES;
pub use staging_worktree::MAX_STASH_PATCH_BYTES;

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_relative_path};
use regex::RegexBuilder;

use crate::graph::build_commit_graph_rows;
use crate::models::{
    BlameLine, BranchKind, BranchRef, BranchTreeNode, ChangedFileEntry, CommitDetail, CommitEntry,
    CommitFilter, CommitGraphRow, FileAtRevisionResult, FileStatusKind, GitStatusSummary,
    GutterDiffHunk, GutterDiffHunkKind, MergeBranchResult, RemoteInfo, ResetMode, RollbackResult,
    StashEntry, WorkingTreeFile, WorktreeInfo,
};

const FIELD_SEP: char = '\x1f';
const RECORD_SEP: char = '\x1e';

/// Hardened `git -c ...` overrides prepended to remote-capable Git operations (`clone`,
/// `fetch`, `pull`, `push`, `ls-remote`) without breaking legitimate SSH transports
/// (`git@github.com:...` / `ssh://...`) in trusted workspaces.
pub const SAFE_GIT_REMOTE_ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.external=false",
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "log.showSignature=false",
    "-c",
    "gpg.program=false",
    "-c",
    "gpg.openpgp.program=false",
    "-c",
    "gpg.x509.program=false",
    "-c",
    "gpg.ssh.program=false",
];

/// Hardened `git -c ...` overrides prepended to strictly local Git operations, adding
/// `core.sshCommand=false` on top of [`SAFE_GIT_REMOTE_ARGS`].
pub const SAFE_GIT_LOCAL_ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.external=false",
    "-c",
    "core.sshCommand=false",
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "log.showSignature=false",
    "-c",
    "gpg.program=false",
    "-c",
    "gpg.openpgp.program=false",
    "-c",
    "gpg.x509.program=false",
    "-c",
    "gpg.ssh.program=false",
];

/// Builds the full hardened argument vector for a `git` invocation.
///
/// - Remote transport subcommands (`clone`, `fetch`, `pull`, `push`, `ls-remote`) NEVER inject
///   `-c core.sshCommand=false`, preserving SSH remotes in trusted workspaces.
/// - Strictly local subcommands inject `-c core.sshCommand=false` as defense-in-depth.
/// - Explicitly signed commits (`commit -S` / `--gpg-sign`) keep the user's configured GPG
///   program; all other commands disable `log.showSignature` and all `gpg.*.program` hooks.
/// - Diff-capable subcommands (`diff`, `show`, `log`, `diff-*`) inject `--no-ext-diff` and
///   `--no-textconv` so Git's built-in diff engine runs safely while poisoned hooks remain inert.
pub fn build_hardened_git_args(args: &[&str]) -> Vec<String> {
    let sub = args.first().copied().unwrap_or("");
    let is_remote_op = matches!(sub, "clone" | "fetch" | "pull" | "push" | "ls-remote");
    let is_signed_commit = sub == "commit"
        && args
            .iter()
            .any(|a| *a == "-S" || a.starts_with("--gpg-sign"));

    let mut out = Vec::with_capacity(args.len() + 20);
    for pair in [
        "core.fsmonitor=false",
        "diff.external=false",
        "protocol.ext.allow=never",
        "log.showSignature=false",
    ] {
        out.push("-c".to_string());
        out.push(pair.to_string());
    }
    if !is_remote_op {
        out.push("-c".to_string());
        out.push("core.sshCommand=false".to_string());
    }
    if !is_signed_commit {
        for pair in [
            "gpg.program=false",
            "gpg.openpgp.program=false",
            "gpg.x509.program=false",
            "gpg.ssh.program=false",
        ] {
            out.push("-c".to_string());
            out.push(pair.to_string());
        }
    }
    if let Some((&sub_cmd, rest)) = args.split_first() {
        out.push(sub_cmd.to_string());
        if matches!(
            sub_cmd,
            "diff" | "show" | "log" | "diff-tree" | "diff-index" | "diff-files"
        ) {
            out.push("--no-ext-diff".to_string());
            out.push("--no-textconv".to_string());
        }
        for arg in rest {
            out.push((*arg).to_string());
        }
    }
    out
}

/// Appends the hardened `git -c ...` overrides and subcommand `args` to `cmd`.
pub fn apply_hardened_git_args(cmd: &mut Command, args: &[&str]) {
    cmd.args(build_hardened_git_args(args));
}

/// Tauri-free handle to a local Git repository.
#[derive(Debug, Clone)]
pub struct GitRepo {
    root: PathBuf,
}

impl GitRepo {
    /// Opens a handle pointing to an existing repository directory.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Returns the repository root path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Initializes a new Git repository at `path` (creating directories if needed).
    pub fn init(path: impl AsRef<Path>) -> DcResult<Self> {
        let root = path.as_ref().to_path_buf();
        if !root.exists() {
            std::fs::create_dir_all(&root).map_err(|e| DcError::from_io(e, &root))?;
        }
        let repo = Self { root };
        repo.run_git(&["init"])?;
        Ok(repo)
    }

    /// Returns current HEAD metadata and working-tree/index file status.
    ///
    /// Runs without optional locks (`GIT_OPTIONAL_LOCKS=0`): `git status` would otherwise take
    /// `index.lock` for an opportunistic index refresh, and the status refreshes of the IDE run
    /// in the background, right next to Stash, Pull or Rebase (Checklist E19).
    pub fn status(&self) -> DcResult<GitStatusSummary> {
        let out = self.run_git_raw_opts(
            &["status", "--porcelain=v2", "--branch", "-uall", "-z"],
            true,
        )?;
        if !out.success {
            return Err(git_failure(&out, "status", &self.root));
        }
        Ok(parse_porcelain_v2_status(&out.stdout))
    }

    /// Read-only query without optional locks (see [`Self::status`]).
    fn run_git_readonly(&self, args: &[&str]) -> DcResult<String> {
        let out = self.run_git_raw_opts(args, true)?;
        if !out.success {
            return Err(git_failure(
                &out,
                args.first().copied().unwrap_or_default(),
                &self.root,
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Runs a writing operation and repeats it, a bounded number of times, while another Git
    /// process holds `index.lock`. Git refuses such an operation before it changes anything, so
    /// a repeat is safe; a lock that stays (a crashed Git) still ends in Git's own error.
    pub(super) fn retry_on_index_lock<T>(
        &self,
        mut operation: impl FnMut() -> DcResult<T>,
    ) -> DcResult<T> {
        let mut attempt = 0;
        loop {
            match operation() {
                Err(err) if attempt < INDEX_LOCK_RETRIES && is_index_lock_busy(&err) => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(INDEX_LOCK_RETRY_MS));
                }
                other => return other,
            }
        }
    }

    /// Resolves the actual `.git` directory (supporting both standard repos and linked worktrees).
    pub fn git_dir(&self) -> DcResult<PathBuf> {
        let out = self.run_git(&["rev-parse", "--git-dir"])?;
        let trimmed = out.trim();
        let path = PathBuf::from(trimmed);
        if path.is_absolute() {
            Ok(path)
        } else {
            Ok(self.root.join(path))
        }
    }

    fn run_git_combined(&self, args: &[&str]) -> DcResult<String> {
        let out = self.run_git_raw(args)?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let combined = match (stdout.is_empty(), stderr.is_empty()) {
            (true, true) => String::new(),
            (false, true) => stdout,
            (true, false) => stderr,
            (false, false) => format!("{stdout}\n{stderr}"),
        };
        if out.success {
            Ok(combined)
        } else {
            let message = if combined.is_empty() {
                format!("git {} failed", args.first().copied().unwrap_or_default())
            } else {
                combined
            };
            Err(DcError::with_path(
                DcErrorCode::Internal,
                message,
                &self.root,
            ))
        }
    }

    fn run_git_with_stdin(&self, args: &[&str], stdin_data: &str) -> DcResult<String> {
        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, args);
        let mut child = cmd
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        let writer = child.stdin.take().map(|mut stdin| {
            let payload = stdin_data.as_bytes().to_vec();
            std::thread::spawn(move || stdin.write_all(&payload))
        });

        let output = child
            .wait_with_output()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        if let Some(handle) = writer {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(_)) if !output.status.success() => {}
                Ok(Err(err)) => return Err(DcError::from_io(err, &self.root)),
                Err(_) => {
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        "git stdin writer thread panicked",
                    ));
                }
            }
        }

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if output.status.success() {
            Ok(if stdout.is_empty() { stderr } else { stdout })
        } else {
            let msg = if stderr.is_empty() { stdout } else { stderr };
            Err(DcError::with_path(DcErrorCode::Internal, msg, &self.root))
        }
    }

    fn run_git(&self, args: &[&str]) -> DcResult<String> {
        let bytes = self.run_git_bytes(args)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn run_git_bytes(&self, args: &[&str]) -> DcResult<Vec<u8>> {
        let out = self.run_git_raw(args)?;
        if out.success {
            Ok(out.stdout)
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let message = if stderr.is_empty() {
                format!("git {} failed", args.first().copied().unwrap_or_default())
            } else {
                stderr
            };
            Err(DcError::with_path(
                DcErrorCode::Internal,
                message,
                &self.root,
            ))
        }
    }

    fn run_git_raw(&self, args: &[&str]) -> DcResult<GitOutput> {
        self.run_git_raw_opts(args, false)
    }

    fn run_git_raw_opts(&self, args: &[&str], no_optional_locks: bool) -> DcResult<GitOutput> {
        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, args);
        if no_optional_locks {
            cmd.env("GIT_OPTIONAL_LOCKS", "0");
        }
        let output = cmd
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .output()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        Ok(GitOutput {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}

/// How often and how long a writing operation waits for a foreign `index.lock` (1 s in total).
const INDEX_LOCK_RETRIES: u32 = 10;
const INDEX_LOCK_RETRY_MS: u64 = 100;

/// Git's refusal because another Git process holds the index lock.
fn is_index_lock_busy(err: &DcError) -> bool {
    err.message.contains("index.lock")
        && (err.message.contains("File exists") || err.message.contains("Another git process"))
}

fn git_failure(out: &GitOutput, sub: &str, root: &Path) -> DcError {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let message = if stderr.is_empty() {
        format!("git {sub} failed")
    } else {
        stderr
    };
    DcError::with_path(DcErrorCode::Internal, message, root)
}

struct GitOutput {
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
