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
    inspect_clone_destination, parse_clone_progress_line, redact_clone_line,
    resolve_clone_destination, user_home_dir, validate_clone_depth, validate_clone_url,
};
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

/// Removes what this clone created: the destination it created (or the contents of a destination
/// that was empty before) and the parent folder it created when that is empty again.
struct CloneCleanup {
    destination: PathBuf,
    destination_existed: bool,
    created_parent: Option<PathBuf>,
    armed: bool,
}

impl CloneCleanup {
    fn run(&mut self) {
        if !self.armed {
            return;
        }
        self.armed = false;
        if self.destination_existed {
            if let Ok(entries) = std::fs::read_dir(&self.destination) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    with_retries(|| {
                        let is_dir = entry
                            .file_type()
                            .map(|t| t.is_dir() && !t.is_symlink())
                            .unwrap_or(false);
                        if is_dir {
                            std::fs::remove_dir_all(&path)
                        } else {
                            std::fs::remove_file(&path)
                        }
                    });
                }
            }
        } else {
            with_retries(|| match std::fs::remove_dir_all(&self.destination) {
                Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
                other => other,
            });
        }
        if let Some(parent) = self.created_parent.take() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

impl Drop for CloneCleanup {
    fn drop(&mut self) {
        self.run();
    }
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

#[cfg(unix)]
fn terminate_tree(child: &mut Child) {
    if let Ok(pgid) = i32::try_from(child.id())
        && pgid > 0
    {
        // SAFETY: `pgid` is the leader of the process group created by `process_group(0)`;
        // signalling the group stops `git` and its helpers (`git-remote-https`, `ssh`).
        unsafe {
            libc::kill(-pgid, libc::SIGTERM);
        }
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: as above; escalates for helpers that ignored SIGTERM.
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
    on_progress: F,
    phase: CloneProgressPhase,
    percent: Option<u8>,
    tail: VecDeque<String>,
    empty_repository: bool,
}

impl<F: FnMut(CloneProgressEvent)> ProgressTracker<'_, F> {
    fn line(&mut self, raw: &str) {
        let redacted = redact_clone_line(raw.trim(), Some(self.info));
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

impl GitRepo {
    /// Clones `options.url` into `options.destination` (Prompt 034 2.B.3).
    ///
    /// Validates URL, depth and target before Git starts, claims the target folder, streams
    /// redacted progress, stops the whole process tree when `cancel` is set and removes what
    /// this call created on cancellation or failure. Never touches a folder that had content.
    pub fn clone_with_options<F>(
        options: &CloneOptions,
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
        let mut cleanup = CloneCleanup {
            destination: target.destination.clone(),
            destination_existed: target.destination.exists(),
            created_parent: None,
            armed: true,
        };
        if target.parent_missing {
            std::fs::create_dir(&target.parent)
                .map_err(|err| DcError::from_io(err, &target.parent))?;
            cleanup.created_parent = Some(target.parent.clone());
        }
        if !cleanup.destination_existed {
            // Claiming the folder first makes the cleanup safe: whatever is inside afterwards
            // was written by this clone.
            if let Err(err) = std::fs::create_dir(&target.destination) {
                cleanup.armed = err.kind() != ErrorKind::AlreadyExists;
                if !cleanup.armed {
                    cleanup.run_parent_only();
                }
                return Err(if err.kind() == ErrorKind::AlreadyExists {
                    CloneFailureKind::DestinationNotEmpty
                        .to_error("The destination folder was created by someone else")
                } else {
                    DcError::from_io(err, &target.destination)
                });
            }
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(CloneFailureKind::Cancelled.to_error("The clone was cancelled"));
        }

        let dest_str = target.destination.to_string_lossy().into_owned();
        let depth = options.depth.map(|d| d.to_string());
        let mut args = vec!["clone", "--progress"];
        if let Some(depth) = depth.as_deref() {
            args.extend(["--depth", depth]);
        }
        args.extend(["--", info.url.as_str(), dest_str.as_str()]);
        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, &args);
        cmd.env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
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
            cleanup.run();
            return Err(CloneFailureKind::Cancelled.to_error("The clone was cancelled"));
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
            cleanup.run();
            let detail = if tail.is_empty() {
                format!("git clone exited with {status}")
            } else {
                tail
            };
            return Err(kind.to_error(&detail));
        }
        if !target.destination.join(".git").exists() {
            cleanup.run();
            return Err(CloneFailureKind::Other
                .to_error("Git reported success, but no repository was created"));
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
    fn run_parent_only(&mut self) {
        if let Some(parent) = self.created_parent.take() {
            let _ = std::fs::remove_dir(parent);
        }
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
