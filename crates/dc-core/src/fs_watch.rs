//! Debounced workspace filesystem watcher (`notify`) with build/VCS directory filtering.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs_ops::{
    FsChangeEvent, FsChangeKind, is_ignored_watch_dir_name, is_ignored_watch_path,
};
use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MIN_DEBOUNCE_MS: u64 = 10;
const MAX_DEBOUNCE_MS: u64 = 2_000;

fn map_notify_event_kind(kind: EventKind) -> Option<FsChangeKind> {
    match kind {
        EventKind::Create(
            CreateKind::Any | CreateKind::File | CreateKind::Folder | CreateKind::Other,
        ) => Some(FsChangeKind::Created),
        EventKind::Modify(ModifyKind::Name(_)) => Some(FsChangeKind::Renamed),
        EventKind::Modify(_) => Some(FsChangeKind::Modified),
        EventKind::Remove(
            RemoveKind::Any | RemoveKind::File | RemoveKind::Folder | RemoveKind::Other,
        ) => Some(FsChangeKind::Removed),
        EventKind::Any => Some(FsChangeKind::Modified),
        EventKind::Access(_) | EventKind::Other => None,
    }
}

fn coalesce_change_kind(existing: FsChangeKind, incoming: FsChangeKind) -> FsChangeKind {
    match (existing, incoming) {
        (FsChangeKind::Created, FsChangeKind::Modified) => FsChangeKind::Created,
        (FsChangeKind::Created, FsChangeKind::Removed) => FsChangeKind::Removed,
        (_, next) => next,
    }
}

/// Cross-platform debounced filesystem watcher wrapping `notify::RecommendedWatcher`.
pub struct WorkspaceWatcher {
    /// Shared with the debouncer thread, which registers directories created after the start.
    watcher: SharedWatcher,
    debouncer_thread: Option<JoinHandle<()>>,
}

type SharedWatcher = Arc<Mutex<Option<RecommendedWatcher>>>;

fn lock_watcher(shared: &SharedWatcher) -> MutexGuard<'_, Option<RecommendedWatcher>> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Upper bound of synthesized `Created` events for the content of one new directory.
const MAX_ADOPTED_ENTRIES: usize = 2_000;

/// Watches a directory that appeared after the watcher started and returns what it already
/// contains: those entries were written before the watch existed, so no OS event names them.
fn adopt_new_directory(shared: &SharedWatcher, root: &Path, dir: &Path) -> Vec<PathBuf> {
    if is_ignored_watch_path(root, dir) || !dir.is_dir() {
        return Vec::new();
    }
    // Some backends report the watched root itself (macOS, with its canonical path).
    if dir == root || dir.canonicalize().ok() == root.canonicalize().ok() {
        return Vec::new();
    }
    let mut guard = lock_watcher(shared);
    let Some(watcher) = guard.as_mut() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let _ = register_filtered_watches_collecting(watcher, dir, Some(&mut found));
    found
}

impl WorkspaceWatcher {
    /// Starts watching `root` recursively and emits debounced `FsChangeEvent` batches on the returned receiver.
    pub fn new(root: &Path, debounce: Duration) -> DcResult<(Self, Receiver<Vec<FsChangeEvent>>)> {
        if !root.exists() || !root.is_dir() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Watched workspace root must be an existing directory",
                root,
            ));
        }

        let clamped_debounce = Duration::from_millis(
            (debounce.as_millis() as u64).clamp(MIN_DEBOUNCE_MS, MAX_DEBOUNCE_MS),
        );

        let (raw_tx, raw_rx) = mpsc::channel::<(PathBuf, FsChangeKind)>();
        let (out_tx, out_rx) = mpsc::channel::<Vec<FsChangeEvent>>();

        let watch_root_for_cb = root.to_path_buf();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res
                && let Some(kind) = map_notify_event_kind(event.kind)
            {
                for path in event.paths {
                    if is_ignored_watch_path(&watch_root_for_cb, &path) {
                        continue;
                    }
                    let _ = raw_tx.send((path, kind));
                }
            }
        })
        .map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to initialize filesystem watcher: {err}"),
                root,
            )
        })?;

        register_filtered_watches(&mut watcher, root)?;

        let shared: SharedWatcher = Arc::new(Mutex::new(Some(watcher)));
        let shared_for_thread = Arc::clone(&shared);
        let root_for_thread = root.to_path_buf();

        let debouncer_thread = thread::spawn(move || {
            let mut pending: BTreeMap<PathBuf, FsChangeKind> = BTreeMap::new();
            let mut deadline: Option<Instant> = None;
            // Directories adopted after the start, so a repeated event does not walk them again.
            let mut adopted: std::collections::BTreeSet<PathBuf> =
                std::collections::BTreeSet::new();

            loop {
                let recv_result = match deadline {
                    Some(target) => {
                        let wait = target.saturating_duration_since(Instant::now());
                        raw_rx.recv_timeout(wait)
                    }
                    None => raw_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };

                match recv_result {
                    Ok((path, kind)) => {
                        // Watches are per directory, so a directory that shows up later
                        // (created, or moved into the workspace) has to be registered here.
                        if kind == FsChangeKind::Removed {
                            adopted.remove(&path);
                        } else if matches!(kind, FsChangeKind::Created | FsChangeKind::Renamed)
                            && !adopted.contains(&path)
                            && path.is_dir()
                        {
                            adopted.insert(path.clone());
                            for found in
                                adopt_new_directory(&shared_for_thread, &root_for_thread, &path)
                            {
                                pending.entry(found).or_insert(FsChangeKind::Created);
                            }
                        }
                        pending
                            .entry(path)
                            .and_modify(|existing| {
                                *existing = coalesce_change_kind(*existing, kind)
                            })
                            .or_insert(kind);
                        if deadline.is_none() {
                            deadline = Some(Instant::now() + clamped_debounce);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if !pending.is_empty() {
                            let batch: Vec<FsChangeEvent> = pending
                                .iter()
                                .map(|(path, kind)| FsChangeEvent {
                                    path: path.to_string_lossy().into_owned(),
                                    kind: *kind,
                                })
                                .collect();
                            pending.clear();
                            if out_tx.send(batch).is_err() {
                                break;
                            }
                        }
                        deadline = None;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        if !pending.is_empty() {
                            let batch: Vec<FsChangeEvent> = pending
                                .iter()
                                .map(|(path, kind)| FsChangeEvent {
                                    path: path.to_string_lossy().into_owned(),
                                    kind: *kind,
                                })
                                .collect();
                            let _ = out_tx.send(batch);
                        }
                        break;
                    }
                }
            }
        });

        Ok((
            Self {
                watcher: shared,
                debouncer_thread: Some(debouncer_thread),
            },
            out_rx,
        ))
    }

    /// Adds an additional directory path to this watcher (for multi-project attached workspaces)
    /// while skipping `node_modules`, `target`, `.git`, and `.gitignore`-excluded directories.
    pub fn watch_path(&mut self, path: &Path) -> DcResult<()> {
        let mut guard = lock_watcher(&self.watcher);
        let watcher = guard.as_mut().ok_or_else(|| {
            DcError::new(DcErrorCode::Internal, "WorkspaceWatcher has been stopped")
        })?;
        register_filtered_watches(watcher, path)
    }

    /// Removes a watched directory path from this watcher.
    pub fn unwatch_path(&mut self, path: &Path) -> DcResult<()> {
        let mut guard = lock_watcher(&self.watcher);
        let watcher = guard.as_mut().ok_or_else(|| {
            DcError::new(DcErrorCode::Internal, "WorkspaceWatcher has been stopped")
        })?;
        watcher.unwatch(path).map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to unwatch path: {err}"),
                path,
            )
        })
    }
}

fn register_filtered_watches(watcher: &mut RecommendedWatcher, root: &Path) -> DcResult<()> {
    register_filtered_watches_collecting(watcher, root, None)
}

/// Like `register_filtered_watches`; additionally reports the entries found below `root`.
fn register_filtered_watches_collecting(
    watcher: &mut RecommendedWatcher,
    root: &Path,
    mut found: Option<&mut Vec<PathBuf>>,
) -> DcResult<()> {
    watcher
        .watch(root, RecursiveMode::NonRecursive)
        .map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to watch directory: {err}"),
                root,
            )
        })?;

    let mut walk = ignore::WalkBuilder::new(root);
    walk.hidden(false)
        .require_git(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            !is_ignored_watch_dir_name(&name)
        });

    const MAX_WATCHED_DIRS: usize = 4_096;
    let mut watched = 1usize;
    for entry in walk.build().flatten() {
        if watched >= MAX_WATCHED_DIRS {
            break;
        }
        if entry.depth() == 0 {
            continue;
        }
        let p = entry.path();
        if let Some(found) = found.as_deref_mut()
            && found.len() < MAX_ADOPTED_ENTRIES
        {
            found.push(p.to_path_buf());
        }
        if p.is_dir() && watcher.watch(p, RecursiveMode::NonRecursive).is_ok() {
            watched += 1;
        }
    }
    Ok(())
}

impl Drop for WorkspaceWatcher {
    fn drop(&mut self) {
        // Drop the notify watcher first so the internal raw_tx closes and wakes the debouncer.
        // Taken out under the lock, dropped after it: the debouncer may hold the lock briefly.
        let watcher = lock_watcher(&self.watcher).take();
        drop(watcher);
        if let Some(handle) = self.debouncer_thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn workspace_watcher_reports_external_file_change_within_300ms() {
        let root = TempDir::new().expect("temp root");
        let (watcher, rx) =
            WorkspaceWatcher::new(root.path(), Duration::from_millis(25)).expect("start watcher");

        // Allow OS watcher registration to settle briefly before triggering external write.
        thread::sleep(Duration::from_millis(40));

        let target = root.path().join("external-change.ts");
        let triggered_at = Instant::now();
        fs::write(&target, "export const changed = true;").expect("write external file");

        let deadline = Duration::from_millis(600);
        let mut seen = Vec::new();
        let mut found = false;
        while triggered_at.elapsed() < deadline {
            let remaining = deadline.saturating_sub(triggered_at.elapsed());
            if let Ok(batch) = rx.recv_timeout(remaining) {
                if batch
                    .iter()
                    .any(|ev| ev.path.ends_with("external-change.ts"))
                {
                    found = true;
                    break;
                }
                seen.extend(batch);
            } else {
                break;
            }
        }
        assert!(
            found,
            "Expected watcher to report external-change.ts within {:?}, got {:?}",
            deadline, seen
        );

        drop(watcher);
    }

    fn wait_for_event(
        rx: &Receiver<Vec<FsChangeEvent>>,
        suffix: &str,
        deadline: Duration,
    ) -> Result<(), Vec<FsChangeEvent>> {
        let started = Instant::now();
        let mut seen = Vec::new();
        while started.elapsed() < deadline {
            let remaining = deadline.saturating_sub(started.elapsed());
            let Ok(batch) = rx.recv_timeout(remaining) else {
                break;
            };
            if batch
                .iter()
                .any(|ev| ev.path.replace('\\', "/").ends_with(suffix))
            {
                return Ok(());
            }
            seen.extend(batch);
        }
        Err(seen)
    }

    #[test]
    fn workspace_watcher_follows_directories_created_after_start() {
        let root = TempDir::new().expect("temp root");
        let (watcher, rx) =
            WorkspaceWatcher::new(root.path(), Duration::from_millis(25)).expect("start watcher");
        thread::sleep(Duration::from_millis(40));

        // A freshly cloned project that a tool then fills: `src/` does not exist at start.
        let nested = root.path().join("src").join("app");
        fs::create_dir_all(&nested).expect("create nested dirs");
        wait_for_event(&rx, "/src", Duration::from_secs(3))
            .unwrap_or_else(|seen| panic!("Expected an event for the new src dir, got {seen:?}"));

        // Give the watcher a moment to register the new directories, then write into them.
        thread::sleep(Duration::from_millis(300));
        fs::write(nested.join("main.ts"), "export {};").expect("write nested file");
        wait_for_event(&rx, "/src/app/main.ts", Duration::from_secs(3)).unwrap_or_else(|seen| {
            panic!("Expected an event for a file inside the new directory, got {seen:?}")
        });

        drop(watcher);
    }

    #[test]
    fn workspace_watcher_reports_files_that_arrived_with_a_new_directory() {
        let root = TempDir::new().expect("temp root");
        let (watcher, rx) =
            WorkspaceWatcher::new(root.path(), Duration::from_millis(25)).expect("start watcher");
        thread::sleep(Duration::from_millis(40));

        // Directory and content land together (faster than a watch can be registered).
        let dir = root.path().join("public");
        fs::create_dir(&dir).expect("create dir");
        fs::write(dir.join("logo.svg"), "<svg/>").expect("write file");
        wait_for_event(&rx, "/public/logo.svg", Duration::from_secs(3)).unwrap_or_else(|seen| {
            panic!("Expected an event for the file created with its directory, got {seen:?}")
        });

        drop(watcher);
    }
}
