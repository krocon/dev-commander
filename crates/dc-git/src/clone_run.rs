//! Running a clone (Prompt 034): `GitRepo::clone_with_options` with structured progress,
//! cancellation of the whole process tree, cleanup of what this call created, the registry of
//! running clones and the URL history.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};

use crate::clone::{
    CloneDestinationProblem, CloneDestinationState, CloneFailureKind, CloneOptions,
    CloneProgressEvent, CloneProgressPhase, CloneUrlInfo, classify_clone_failure,
    inspect_clone_destination, parse_clone_progress_line, redact_clone_line_with_secret,
    resolve_clone_destination, user_home_dir, validate_clone_depth, validate_clone_url,
};
use crate::hosting::{CloneHttpCredentials, apply_process_local_git_credentials, clone_url_origin};
use crate::repo::{GitRepo, apply_hardened_git_args};

/// Non-progress stderr lines kept for an error message.
const ERROR_TAIL_LINES: usize = 8;
/// How often the cancel flag is checked while Git is silent.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Folder probing for a typed target, mapped to the errors `git_clone_start` reports.
pub fn resolve_clone_target_or_error(raw: &str) -> DcResult<crate::clone::ResolvedCloneTarget> {
    resolve_clone_destination(raw, user_home_dir().as_deref()).map_err(|problem| match problem {
        CloneDestinationProblem::Invalid(key) => DcError::localized(
            DcErrorCode::InvalidPath,
            key,
            Default::default(),
            format!("Invalid clone destination: {raw}"),
        ),
        CloneDestinationProblem::ParentMissing => DcError::localized(
            DcErrorCode::InvalidPath,
            "errors.clone.destination.parentMissing",
            Default::default(),
            format!("The parent folder of {raw} does not exist"),
        ),
    })
}

fn destination_state_error(state: CloneDestinationState, dest: &Path) -> Option<DcError> {
    let (code, key, message) = match state {
        CloneDestinationState::Free | CloneDestinationState::ExistsEmpty => return None,
        CloneDestinationState::ExistsNotEmpty => (
            DcErrorCode::InvalidInput,
            "errors.clone.destinationNotEmpty",
            "The destination folder already exists and is not empty",
        ),
        CloneDestinationState::ParentNotWritable => (
            DcErrorCode::PermissionDenied,
            "errors.clone.destination.parentNotWritable",
            "The parent folder is not writable",
        ),
        CloneDestinationState::ParentMissing => (
            DcErrorCode::InvalidPath,
            "errors.clone.destination.parentMissing",
            "The parent folder does not exist",
        ),
        CloneDestinationState::Invalid | CloneDestinationState::Unchecked => (
            DcErrorCode::InvalidPath,
            "errors.clone.destination.symlink",
            "The destination is a symbolic link",
        ),
    };
    let mut err = DcError::localized(code, key, Default::default(), message);
    err.path = Some(dest.to_string_lossy().into_owned());
    Some(err)
}

/// Identity of a real directory (not a symbolic link, junction or other reparse point): device
/// and inode on Unix, creation time on Windows (stable `std` has no file id there; a directory
/// swapped in during the clone has a different creation time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DirIdentity(u64, u64);

/// What is at a path, without following links.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathProbe {
    Missing,
    Dir(DirIdentity),
    /// A file, symbolic link, junction or other reparse point.
    Other,
}

pub(crate) fn probe_path(path: &Path) -> PathProbe {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return PathProbe::Missing,
        Err(_) => return PathProbe::Other,
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return PathProbe::Other;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        PathProbe::Dir(DirIdentity(meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return PathProbe::Other;
        }
        PathProbe::Dir(DirIdentity(meta.creation_time(), 0))
    }
    #[cfg(not(any(unix, windows)))]
    {
        PathProbe::Dir(DirIdentity(0, 0))
    }
}

/// Removes one entry without following links: a link or file is unlinked, a real directory is
/// removed recursively (`remove_dir_all` never follows links inside).
fn remove_entry(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    }
}

/// Removes what this clone created, identity-safe (Prompt 034, review round 1):
/// - only when the destination is still the very directory this call claimed (same device and
///   inode), never through a symbolic link, junction or reparse point swapped in meanwhile;
/// - the directory is first renamed to a private name next to it and checked again, so a swap
///   between the check and the deletion cannot redirect the deletion;
/// - only `.git` and the top-level entries Git checked out are removed; anything else (written
///   by someone else during the clone) stays, and the folder with it;
/// - the folder itself is removed only if this call created it and it is empty, a folder that
///   existed (empty) before stays; the parent only if this call created it and it is empty.
///   Whatever is left is reported (`leftover`), nothing is deleted silently.
pub(crate) struct CloneCleanup {
    pub(crate) destination: PathBuf,
    pub(crate) created_destination: bool,
    pub(crate) identity: Option<DirIdentity>,
    pub(crate) created_parent: Option<PathBuf>,
    pub(crate) armed: bool,
}

impl CloneCleanup {
    /// Runs once; returns the folder left behind and why, if anything remained.
    pub(crate) fn run(&mut self) -> Option<Leftover> {
        if !self.armed {
            return None;
        }
        self.armed = false;
        let leftover = self.clean_destination();
        if let Some(parent) = self.created_parent.take()
            && matches!(probe_path(&parent), PathProbe::Dir(_))
        {
            let _ = std::fs::remove_dir(parent);
        }
        leftover
    }

    fn clean_destination(&self) -> Option<Leftover> {
        let dest = &self.destination;
        let changed = || Some(Leftover::new(dest.clone(), LeftoverReason::Changed));
        let id = match (probe_path(dest), self.identity) {
            (PathProbe::Missing, _) => return None,
            (PathProbe::Dir(now), Some(claimed)) if now == claimed => claimed,
            _ => return changed(),
        };
        // Preferred: move the folder to a private name next to it and check it again, so a swap
        // between the check and the deletion cannot redirect it. When that is impossible (parent
        // not writable, a scanner holding a handle on Windows) the cleanup works in place and
        // checks the identity again before every single deletion.
        let private = dest.parent().map(|parent| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            parent.join(format!(".dc-clone-cleanup-{}-{nanos}", std::process::id()))
        });
        let work = match private {
            Some(private) if std::fs::rename(dest, &private).is_ok() => {
                if probe_path(&private) != PathProbe::Dir(id) {
                    let _ = std::fs::rename(&private, dest);
                    return changed();
                }
                private
            }
            _ => dest.clone(),
        };
        let in_place = &work == dest;
        let still_ours = || probe_path(&work) == PathProbe::Dir(id);
        // File-exact: only paths of the clone, then folders that are empty afterwards.
        let paths = crate::clone_cleanup::clone_paths(&work);
        let removal = crate::clone_cleanup::remove_clone_paths(&work, &paths, &still_ours);
        if !still_ours() {
            return changed();
        }
        let git_dir = work.join(".git");
        with_retries(|| match remove_entry(&git_dir) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        });
        let empty = std::fs::read_dir(&work).is_ok_and(|mut e| e.next().is_none());
        if empty && self.created_destination {
            with_retries(|| {
                if still_ours() {
                    std::fs::remove_dir(&work)
                } else {
                    Ok(())
                }
            });
            return if matches!(probe_path(&work), PathProbe::Missing) {
                None
            } else {
                Some(Leftover::new(work, LeftoverReason::Failed))
            };
        }
        // On Windows, NTFS / real-time scanners can transiently hold a directory handle right
        // after `.git` deletion; retry moving the private folder back to `dest` briefly unless
        // another entry already appeared at `dest`.
        let restored = in_place
            || retry_restore(|| {
                if !matches!(probe_path(dest), PathProbe::Missing) {
                    return Err(std::io::Error::new(
                        ErrorKind::AlreadyExists,
                        "destination reappeared before restore",
                    ));
                }
                std::fs::rename(&work, dest)
            });
        if !restored {
            // Could not be moved back: say where it is instead of leaving it there silently.
            return Some(Leftover::new(work, LeftoverReason::Failed));
        }
        if empty {
            None
        } else if removal.failed > 0 || work_has_clone_data(dest) {
            Some(Leftover::new(dest.clone(), LeftoverReason::Failed))
        } else {
            Some(Leftover::new(dest.clone(), LeftoverReason::Foreign))
        }
    }
}

/// `.git` survived the deletion (locked files): the folder still holds data of this clone.
fn work_has_clone_data(dir: &Path) -> bool {
    !matches!(probe_path(&dir.join(".git")), PathProbe::Missing)
}

impl Drop for CloneCleanup {
    fn drop(&mut self) {
        self.run();
    }
}

/// Why the cleanup left a folder behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftoverReason {
    /// The destination was swapped (link, other directory) during the clone: untouched.
    Changed,
    /// It holds files that did not come from this clone: kept with them.
    Foreign,
    /// It could not be cleaned up completely.
    Failed,
    /// Git failed and ran its own cleanup by path before ours; the destination had changed
    /// (e.g. replaced by a link), so Git may have removed files wherever it pointed. Ours did not
    /// touch it. Never reported as "left untouched".
    ChangedAfterGitCleanup,
}

/// A folder the cleanup left behind instead of deleting it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Leftover {
    pub(crate) path: PathBuf,
    pub(crate) reason: LeftoverReason,
}

impl Leftover {
    fn new(path: PathBuf, reason: LeftoverReason) -> Self {
        Self { path, reason }
    }

    fn note(&self) -> String {
        let why = match self.reason {
            LeftoverReason::Changed => "was left untouched: it changed during the clone",
            LeftoverReason::Foreign => {
                "was kept: it contains files that did not come from this clone"
            }
            LeftoverReason::Failed => "could not be cleaned up",
            LeftoverReason::ChangedAfterGitCleanup => {
                "changed during the clone; Git removed its own files there by name before stopping, \
                 Dev Commander did not touch it further"
            }
        };
        format!("{} {why}", self.path.display())
    }
}

/// Clone error carrying the folder the cleanup left behind (`params.leftover`,
/// `params.leftoverReason`: `changed` / `foreign` / `failed`).
fn with_leftover(mut err: DcError, leftover: Option<Leftover>) -> DcError {
    if let Some(left) = leftover {
        let reason = match left.reason {
            LeftoverReason::Changed => "changed",
            LeftoverReason::Foreign => "foreign",
            LeftoverReason::Failed => "failed",
            LeftoverReason::ChangedAfterGitCleanup => "changedAfterGitCleanup",
        };
        err.params.insert(
            "leftover".to_string(),
            left.path.to_string_lossy().into_owned(),
        );
        err.params
            .insert("leftoverReason".to_string(), reason.to_string());
        err.message = format!("{}\n{}", err.message, left.note());
    }
    err
}

/// Windows keeps files of a just-terminated process open for a moment; deleting them is retried
/// briefly. This repeats only the cleanup, never the Git operation.
fn with_retries(mut op: impl FnMut() -> std::io::Result<()>) {
    for attempt in 0..10 {
        match op() {
            Ok(()) => return,
            Err(err) if err.kind() == ErrorKind::NotFound => return,
            Err(_) if attempt < 9 && cfg!(windows) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(_) => return,
        }
    }
}

/// Retries restoring the private cleanup folder back to `dest` on transient Windows sharing locks,
/// stopping immediately if `dest` reappeared (`AlreadyExists`) or `work` disappeared (`NotFound`).
fn retry_restore(mut op: impl FnMut() -> std::io::Result<()>) -> bool {
    for attempt in 0..15 {
        match op() {
            Ok(()) => return true,
            Err(err) if matches!(err.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => {
                return false;
            }
            Err(_) if attempt < 14 && cfg!(windows) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return false,
        }
    }
    false
}

#[cfg(unix)]
fn terminate_tree(child: &mut Child) {
    if let Ok(pgid) = i32::try_from(child.id())
        && pgid > 0
    {
        // SAFETY: `pgid` is the leader of the process group created by `process_group(0)`;
        // signalling the group stops `git` and its helpers (`git-remote-https`, `ssh`).
        // SIGKILL on purpose: on SIGTERM Git runs its own junk cleanup, which deletes by path and
        // would follow a symbolic link swapped in for the destination. The identity-safe
        // `CloneCleanup` removes what this clone created instead.
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(windows)]
fn terminate_tree(child: &mut Child) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(any(unix, windows)))]
fn terminate_tree(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Reads stderr on its own thread, split at `\r` and `\n`, so the caller can poll the cancel flag
/// even while Git prints nothing.
fn spawn_line_reader(mut stderr: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0_u8; 4096];
        let mut line = Vec::new();
        loop {
            let n = match stderr.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            for &byte in &buf[..n] {
                if byte == b'\r' || byte == b'\n' {
                    if !line.is_empty() {
                        let text = String::from_utf8_lossy(&line).into_owned();
                        line.clear();
                        if tx.send(text).is_err() {
                            return;
                        }
                    }
                } else if line.len() < 8192 {
                    line.push(byte);
                }
            }
        }
        if !line.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
        }
    });
    rx
}

/// Turns stderr lines into throttled progress events and keeps the last non-progress lines.
struct ProgressTracker<'a, F: FnMut(CloneProgressEvent)> {
    info: &'a CloneUrlInfo,
    extra_secret: Option<&'a str>,
    on_progress: F,
    phase: CloneProgressPhase,
    percent: Option<u8>,
    tail: VecDeque<String>,
    empty_repository: bool,
}

impl<F: FnMut(CloneProgressEvent)> ProgressTracker<'_, F> {
    fn line(&mut self, raw: &str) {
        let redacted =
            redact_clone_line_with_secret(raw.trim(), Some(self.info), self.extra_secret);
        if redacted.is_empty() {
            return;
        }
        if let Some(event) = parse_clone_progress_line(raw) {
            if event.phase == self.phase && event.percent == self.percent {
                return;
            }
            self.phase = event.phase;
            self.percent = event.percent;
            (self.on_progress)(CloneProgressEvent {
                phase: event.phase,
                percent: event.percent,
                message: redacted,
            });
            return;
        }
        if redacted
            .to_ascii_lowercase()
            .contains("cloned an empty repository")
        {
            self.empty_repository = true;
        }
        if self.tail.len() == ERROR_TAIL_LINES {
            self.tail.pop_front();
        }
        self.tail.push_back(redacted.clone());
        (self.on_progress)(CloneProgressEvent {
            phase: self.phase,
            percent: self.percent,
            message: redacted,
        });
    }

    fn tail_text(&self) -> String {
        self.tail.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// Builds the hardened `git clone` command with optional process-local host-scoped credentials.
/// Returns `(command, auth_applied)`. Tokens NEVER appear in `argv` or `.git/config`.
pub fn build_clone_command(
    url: &str,
    dest_str: &str,
    depth: Option<u32>,
    auth: Option<&CloneHttpCredentials>,
) -> (Command, bool) {
    let depth_str = depth.map(|d| d.to_string());
    let mut args = vec!["clone", "--progress"];
    if let Some(depth_val) = depth_str.as_deref() {
        args.extend(["--depth", depth_val]);
    }
    args.extend(["--", url, dest_str]);
    let mut cmd = Command::new("git");
    apply_hardened_git_args(&mut cmd, &args);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let auth_applied =
        auth.is_some_and(|creds| apply_process_local_git_credentials(&mut cmd, creds, url));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    (cmd, auth_applied)
}

impl GitRepo {
    /// Clones `options.url` into `options.destination` without extra account credentials.
    pub fn clone_with_options<F>(
        options: &CloneOptions,
        cancel: &AtomicBool,
        on_progress: F,
    ) -> DcResult<Self>
    where
        F: FnMut(CloneProgressEvent),
    {
        Self::clone_with_auth_options(options, None, cancel, on_progress)
    }

    /// Clones `options.url` into `options.destination` with optional process-local host-scoped
    /// HTTP(S) credentials (Prompt 035 Section 2.A.4).
    ///
    /// Validates URL, depth and target before Git starts, claims the target folder, streams
    /// redacted progress, stops the whole process tree when `cancel` is set and removes what
    /// this call created on cancellation or failure. Never touches a folder that had content.
    pub fn clone_with_auth_options<F>(
        options: &CloneOptions,
        auth: Option<&CloneHttpCredentials>,
        cancel: &AtomicBool,
        on_progress: F,
    ) -> DcResult<Self>
    where
        F: FnMut(CloneProgressEvent),
    {
        let info = validate_clone_url(&options.url)?;
        validate_clone_depth(options.depth)?;
        let target = resolve_clone_target_or_error(&options.destination)?;
        if let Some(err) =
            destination_state_error(inspect_clone_destination(&target), &target.destination)
        {
            return Err(err);
        }
        let destination_existed = !matches!(probe_path(&target.destination), PathProbe::Missing);
        let mut cleanup = CloneCleanup {
            destination: target.destination.clone(),
            created_destination: !destination_existed,
            identity: None,
            created_parent: None,
            armed: true,
        };
        if target.parent_missing {
            match std::fs::create_dir(&target.parent) {
                Ok(()) => cleanup.created_parent = Some(target.parent.clone()),
                // A concurrent clone created it first: fine, but it is not ours to remove.
                Err(err)
                    if err.kind() == ErrorKind::AlreadyExists
                        && matches!(probe_path(&target.parent), PathProbe::Dir(_)) => {}
                Err(err) => {
                    cleanup.armed = false;
                    return Err(DcError::from_io(err, &target.parent));
                }
            }
        }
        if !destination_existed {
            // Claiming the folder first: the cleanup then knows exactly which directory is ours.
            if let Err(err) = std::fs::create_dir(&target.destination) {
                cleanup.created_destination = false;
                cleanup.identity = None;
                let claimed_by_someone = err.kind() == ErrorKind::AlreadyExists;
                cleanup.run_parent_only();
                return Err(if claimed_by_someone {
                    CloneFailureKind::DestinationNotEmpty
                        .to_error("The destination folder was created by someone else")
                } else {
                    DcError::from_io(err, &target.destination)
                });
            }
        }
        match probe_path(&target.destination) {
            PathProbe::Dir(id) => cleanup.identity = Some(id),
            _ => {
                cleanup.armed = false;
                return Err(CloneFailureKind::Other
                    .to_error("The destination changed before the clone started"));
            }
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(CloneFailureKind::Cancelled.to_error("The clone was cancelled"));
        }

        let dest_str = target.destination.to_string_lossy().into_owned();
        let (mut cmd, auth_applied) =
            build_clone_command(info.url.as_str(), dest_str.as_str(), options.depth, auth);
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return Err(CloneFailureKind::GitNotInstalled
                    .to_error("Git is not installed or not on the PATH"));
            }
            Err(err) => return Err(DcError::from_io(err, &target.destination)),
        };
        let Some(stderr) = child.stderr.take() else {
            terminate_tree(&mut child);
            return Err(CloneFailureKind::Other.to_error("Could not read Git's output"));
        };
        let lines = spawn_line_reader(stderr);
        let mut tracker = ProgressTracker {
            info: &info,
            extra_secret: auth.map(|c| c.token.as_str()),
            on_progress,
            phase: CloneProgressPhase::Connecting,
            percent: None,
            tail: VecDeque::new(),
            empty_repository: false,
        };
        let mut cancelled = false;
        loop {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }
            match lines.recv_timeout(POLL_INTERVAL) {
                Ok(line) => tracker.line(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if cancelled {
            terminate_tree(&mut child);
            drop(lines);
            let leftover = cleanup.run();
            return Err(with_leftover(
                CloneFailureKind::Cancelled.to_error("The clone was cancelled"),
                leftover,
            ));
        }
        let status = child
            .wait()
            .map_err(|err| DcError::from_io(err, &target.destination))?;
        if !status.success() {
            let tail = tracker.tail_text();
            let kind = if cancel.load(Ordering::SeqCst) {
                CloneFailureKind::Cancelled
            } else {
                classify_clone_failure(&tail)
            };
            // Git refused a destination that is not empty (content appeared after our check):
            // nothing in it is ours, so nothing is cleaned up.
            let leftover = if kind == CloneFailureKind::DestinationNotEmpty {
                cleanup.armed = false;
                cleanup.run_parent_only();
                None
            } else {
                // Git already ran its own cleanup (by path) when it failed: a swapped destination
                // is then not "untouched".
                cleanup.run().map(|left| match left.reason {
                    LeftoverReason::Changed => {
                        Leftover::new(left.path, LeftoverReason::ChangedAfterGitCleanup)
                    }
                    _ => left,
                })
            };
            let detail = if tail.is_empty() {
                format!("git clone exited with {status}")
            } else {
                tail
            };
            let mut err = kind.to_error(&detail);
            if kind == CloneFailureKind::AuthenticationFailed {
                err.params.insert(
                    "authUsed".to_string(),
                    if auth_applied { "true" } else { "false" }.to_string(),
                );
                if let Some((_, host)) = clone_url_origin(&info.url) {
                    err.params.insert("host".to_string(), host);
                }
            }
            return Err(with_leftover(err, leftover));
        }
        if !target.destination.join(".git").exists() {
            let leftover = cleanup.run();
            return Err(with_leftover(
                CloneFailureKind::Other
                    .to_error("Git reported success, but no repository was created"),
                leftover,
            ));
        }
        cleanup.armed = false;
        (tracker.on_progress)(CloneProgressEvent {
            phase: CloneProgressPhase::Done,
            percent: Some(100),
            message: if tracker.empty_repository {
                "You appear to have cloned an empty repository.".to_string()
            } else {
                info.display_url.clone()
            },
        });
        Ok(GitRepo::new(target.destination))
    }
}

impl CloneCleanup {
    /// Only the parent this call created (used when the destination was claimed by someone else).
    fn run_parent_only(&mut self) -> Option<Leftover> {
        self.armed = false;
        if let Some(parent) = self.created_parent.take()
            && matches!(probe_path(&parent), PathProbe::Dir(_))
        {
            let _ = std::fs::remove_dir(parent);
        }
        None
    }
}

/// Running clones of one app (`clone_id -> cancel flag`).
#[derive(Debug, Default)]
pub struct CloneRegistry {
    running: Mutex<Vec<(String, Arc<AtomicBool>)>>,
}

/// Registry entry of one running clone; removes itself when dropped (success, error, cancel).
pub struct CloneRegistration<'a> {
    registry: &'a CloneRegistry,
    id: String,
    flag: Arc<AtomicBool>,
}

impl CloneRegistration<'_> {
    /// The cancel flag to pass to [`GitRepo::clone_with_options`].
    pub fn flag(&self) -> &AtomicBool {
        &self.flag
    }
}

impl Drop for CloneRegistration<'_> {
    fn drop(&mut self) {
        self.registry
            .lock()
            .retain(|(id, flag)| !(id == &self.id && Arc::ptr_eq(flag, &self.flag)));
    }
}

fn valid_clone_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl CloneRegistry {
    /// Empty registry (usable in a `static`).
    pub const fn new() -> Self {
        Self {
            running: Mutex::new(Vec::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, Arc<AtomicBool>)>> {
        self.running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Registers a clone; the id must be unique among running clones.
    pub fn register(&self, id: &str) -> DcResult<CloneRegistration<'_>> {
        if !valid_clone_id(id) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Clone id must be 1-128 characters [A-Za-z0-9_-]",
            ));
        }
        let mut running = self.lock();
        if running.iter().any(|(existing, _)| existing == id) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("A clone with id {id} is already running"),
            ));
        }
        let flag = Arc::new(AtomicBool::new(false));
        running.push((id.to_string(), Arc::clone(&flag)));
        Ok(CloneRegistration {
            registry: self,
            id: id.to_string(),
            flag,
        })
    }

    /// Requests cancellation; `false` when no clone with this id is running.
    pub fn cancel(&self, id: &str) -> bool {
        let running = self.lock();
        let mut found = false;
        for (existing, flag) in running.iter() {
            if existing == id {
                flag.store(true, Ordering::SeqCst);
                found = true;
            }
        }
        found
    }

    /// Number of running clones.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether no clone is running.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Requests cancellation of every running clone without waiting (each cleans up itself).
    pub fn cancel_all(&self) -> usize {
        let running = self.lock();
        for (_, flag) in running.iter() {
            flag.store(true, Ordering::SeqCst);
        }
        running.len()
    }

    /// Cancels every running clone and waits (up to `timeout`) until all have cleaned up.
    pub fn cancel_all_and_wait(&self, timeout: Duration) -> bool {
        for (_, flag) in self.lock().iter() {
            flag.store(true, Ordering::SeqCst);
        }
        let deadline = Instant::now() + timeout;
        while !self.is_empty() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}

/// File in the app config directory with the repository URL history (runtime state, not a
/// setting; never synced).
pub const CLONE_URL_HISTORY_FILE_NAME: &str = "clone-url-history.json";
/// Entries kept in the URL history.
pub const MAX_CLONE_URL_HISTORY: usize = 20;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CloneUrlHistory {
    urls: Vec<String>,
}

fn sanitize_history(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for url in urls {
        let Ok(info) = validate_clone_url(&url) else {
            continue;
        };
        if !out.contains(&info.display_url) {
            out.push(info.display_url);
        }
        if out.len() == MAX_CLONE_URL_HISTORY {
            break;
        }
    }
    out
}

/// URL history, newest first, without credentials.
pub fn load_clone_url_history(config_dir: &Path) -> DcResult<Vec<String>> {
    let stored =
        read_json_optional::<CloneUrlHistory>(&config_dir.join(CLONE_URL_HISTORY_FILE_NAME))?
            .unwrap_or_default();
    Ok(sanitize_history(stored.urls))
}

/// Puts `url` (without credentials) on top of the history.
pub fn record_clone_url(config_dir: &Path, url: &str) -> DcResult<Vec<String>> {
    let mut urls = vec![url.to_string()];
    urls.extend(load_clone_url_history(config_dir)?);
    let urls = sanitize_history(urls);
    atomic_write_json(
        &config_dir.join(CLONE_URL_HISTORY_FILE_NAME),
        &CloneUrlHistory { urls: urls.clone() },
    )?;
    Ok(urls)
}

/// Empties the history.
pub fn clear_clone_url_history(config_dir: &Path) -> DcResult<()> {
    atomic_write_json(
        &config_dir.join(CLONE_URL_HISTORY_FILE_NAME),
        &CloneUrlHistory::default(),
    )
}
