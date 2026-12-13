//! File-exact removal of what a cancelled or failed clone checked out (Prompt 034, review
//! round 3). Only paths that belong to the clone are deleted: the files and gitlinks of `HEAD`'s
//! tree (Git sets `HEAD` before the checkout starts) and of the index if one was written. A
//! directory is removed only when it is empty afterwards, from the bottom up, so a foreign file in
//! a folder that also exists in the repository survives with that folder.
//!
//! - No link is ever followed: every directory on the way must be a real directory
//!   (`symlink_metadata`, no symbolic link, junction or reparse point).
//! - Exact names only: per directory the entries on disk are read once and a clone path is
//!   deleted only if an entry with exactly that name (byte for byte) exists. On a case-insensitive
//!   file system `D9/F.txt` from the repository therefore never deletes a foreign `d9/f.txt`.
//! - Linear: the paths are grouped by directory and each directory is listed once.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::repo::build_hardened_git_args;

/// Clone paths (`/`-separated, relative to the work tree) from `HEAD`'s tree and the index.
pub(crate) fn clone_paths(work: &Path) -> HashSet<String> {
    let git_dir = work.join(".git");
    let mut paths = HashSet::new();
    let Ok(meta) = std::fs::symlink_metadata(&git_dir) else {
        return paths;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return paths;
    }
    let git_dir_arg = format!("--git-dir={}", git_dir.to_string_lossy());
    let run = |args: &[&str]| -> Vec<u8> {
        Command::new("git")
            .arg(&git_dir_arg)
            .args(build_hardened_git_args(args))
            .current_dir(work)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| {
                if o.status.success() {
                    o.stdout
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default()
    };
    let mut listing = run(&["ls-tree", "-r", "-z", "--full-tree", "--name-only", "HEAD"]);
    if git_dir.join("index").is_file() {
        listing.push(0);
        listing.extend(run(&["ls-files", "-z"]));
    }
    for raw in listing.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let path = String::from_utf8_lossy(raw).into_owned();
        let valid = path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != ".." && seg != ".git");
        if valid {
            paths.insert(path);
        }
    }
    paths
}

/// A real directory (not a link, junction or reparse point)?
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.is_dir() && !meta.file_type().is_symlink() && !is_reparse_point(&meta)
    })
}

/// Junctions and other reparse points (Windows) are never followed.
#[cfg(windows)]
fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Verifies directory chains below `work` once per directory (each directory is listed at most
/// once), so even 60.000 paths in deep trees stay linear.
struct ChainCache<'a> {
    work: &'a Path,
    verdicts: HashMap<String, bool>,
    listings: HashMap<String, HashSet<OsString>>,
}

impl<'a> ChainCache<'a> {
    fn new(work: &'a Path) -> Self {
        Self {
            work,
            verdicts: HashMap::new(),
            listings: HashMap::new(),
        }
    }

    fn abs(&self, rel: &str) -> PathBuf {
        if rel.is_empty() {
            self.work.to_path_buf()
        } else {
            self.work.join(rel)
        }
    }

    /// Entries of `rel` as they are on disk (exact names).
    fn listing(&mut self, rel: &str) -> &HashSet<OsString> {
        if !self.listings.contains_key(rel) {
            let names = names_in(&self.abs(rel));
            self.listings.insert(rel.to_string(), names);
        }
        &self.listings[rel]
    }

    /// Every directory from `work` down to `rel` is a real directory with exactly that name.
    fn safe(&mut self, rel: &str) -> bool {
        if let Some(verdict) = self.verdicts.get(rel) {
            return *verdict;
        }
        let verdict = if rel.is_empty() {
            is_real_dir(self.work)
        } else {
            let (parent, seg) = rel.rsplit_once('/').unwrap_or(("", rel));
            let parent = parent.to_string();
            self.safe(&parent)
                && self.listing(&parent).contains(&OsString::from(seg))
                && is_real_dir(&self.abs(rel))
        };
        self.verdicts.insert(rel.to_string(), verdict);
        verdict
    }
}

fn names_in(dir: &Path) -> HashSet<OsString> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default()
}

/// Result of [`remove_clone_paths`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RemovalOutcome {
    /// Clone paths that exist but could not be removed (locked, permissions, changed chain).
    pub(crate) failed: usize,
}

/// Removes the clone paths in `work` (files, links, empty gitlink folders), then the directories
/// they imply, deepest first, only where empty. `still_ours` is checked before every directory.
pub(crate) fn remove_clone_paths(
    work: &Path,
    paths: &HashSet<String>,
    still_ours: &dyn Fn() -> bool,
) -> RemovalOutcome {
    let mut outcome = RemovalOutcome::default();
    let mut chains = ChainCache::new(work);
    let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut dirs: HashSet<String> = HashSet::new();
    for path in paths {
        let (dir, name) = match path.rsplit_once('/') {
            Some((dir, name)) => (dir.to_string(), name.to_string()),
            None => (String::new(), path.clone()),
        };
        let mut ancestor = dir.as_str();
        while !ancestor.is_empty() && dirs.insert(ancestor.to_string()) {
            ancestor = ancestor.rsplit_once('/').map_or("", |(a, _)| a);
        }
        by_dir.entry(dir).or_default().push(name);
    }
    for (dir, names) in &by_dir {
        if !still_ours() {
            outcome.failed += names.len();
            return outcome;
        }
        if !chains.safe(dir) {
            // Missing (not checked out yet) or no longer a real directory: nothing to delete here.
            continue;
        }
        let base = chains.abs(dir);
        let on_disk = chains.listing(dir).clone();
        for name in names {
            if !on_disk.contains(&OsString::from(name.as_str())) {
                continue;
            }
            let entry = base.join(name);
            let removed = match std::fs::symlink_metadata(&entry) {
                // A gitlink (submodule) is an empty folder in the work tree: only if empty.
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                    std::fs::remove_dir(&entry).is_ok()
                        || std::fs::read_dir(&entry).is_ok_and(|mut e| e.next().is_some())
                }
                Ok(_) => remove_file_retrying(&entry),
                Err(_) => true,
            };
            if !removed {
                outcome.failed += 1;
            }
        }
    }
    let mut dirs: Vec<String> = dirs.into_iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for dir in dirs {
        if !still_ours() {
            return outcome;
        }
        // `safe` was verified before the deletions (names of directories do not change by
        // deleting files); the folder itself is checked again right before `remove_dir`, which
        // fails (and keeps the folder) when anything is left inside, e.g. a foreign file.
        if chains.safe(&dir) && is_real_dir(&chains.abs(&dir)) {
            let _ = std::fs::remove_dir(chains.abs(&dir));
        }
    }
    outcome
}

/// Windows keeps files of a just-terminated process open for a moment.
fn remove_file_retrying(path: &Path) -> bool {
    for attempt in 0..10 {
        match std::fs::remove_file(path) {
            Ok(()) => return true,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return true,
            Err(_) if attempt < 9 && cfg!(windows) => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(_) => return false,
        }
    }
    false
}
