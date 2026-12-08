//! Cross-platform recursive directory comparison and streaming atomic sync (`crates/dc-diff`).

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

const HASH_BUFFER_BYTES: usize = 16 * 1024;
const BINARY_SNIFF_BYTES: usize = 8 * 1024;
const COPY_BUFFER_BYTES: usize = 64 * 1024;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DirDiffStatus {
    Identical,
    Modified,
    LeftOnly,
    RightOnly,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirDiffFilter {
    #[default]
    All,
    DifferencesOnly,
    LeftOnly,
    RightOnly,
    Identical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirCompareOptions {
    #[serde(default = "default_ignore_patterns")]
    pub ignore_patterns: Vec<String>,
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,
    #[serde(default = "default_true")]
    pub detect_binary: bool,
}

fn default_ignore_patterns() -> Vec<String> {
    vec![
        ".git".to_string(),
        "node_modules".to_string(),
        "target".to_string(),
        ".DS_Store".to_string(),
        "dist".to_string(),
        ".angular".to_string(),
    ]
}

fn default_true() -> bool {
    true
}

impl Default for DirCompareOptions {
    fn default() -> Self {
        Self {
            ignore_patterns: default_ignore_patterns(),
            respect_gitignore: true,
            detect_binary: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DirDiffEntry {
    pub rel_path: String,
    pub is_dir: bool,
    pub status: DirDiffStatus,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub left_modified_ms: Option<u64>,
    pub right_modified_ms: Option<u64>,
    pub left_sha256: Option<String>,
    pub right_sha256: Option<String>,
    #[serde(default)]
    pub is_binary: bool,
}

struct WalkEntry {
    abs_path: PathBuf,
    is_dir: bool,
    size: u64,
    modified_ms: Option<u64>,
}

fn validate_dir(dir: &Path) -> DcResult<()> {
    if !dir.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Directory does not exist",
            dir,
        ));
    }
    if !dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Path is not a directory",
            dir,
        ));
    }
    Ok(())
}

fn modified_ms_from_meta(meta: &fs::Metadata) -> Option<u64> {
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(dur.as_millis()).ok()
}

fn load_gitignore_patterns(root: &Path) -> Vec<String> {
    let gi_path = root.join(".gitignore");
    let Ok(raw) = fs::read_to_string(&gi_path) else {
        return Vec::new();
    };
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('!'))
        .map(|line| {
            line.trim_start_matches('/')
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|line| !line.is_empty())
        .collect()
}

fn should_ignore(name: &str, rel_path: &str, patterns: &[String]) -> bool {
    for raw in patterns {
        let pat = raw.trim().trim_start_matches('/').trim_end_matches('/');
        if pat.is_empty() {
            continue;
        }
        if pat == name || pat == rel_path {
            return true;
        }
        if let Some(ext) = pat.strip_prefix("*.") {
            if name.ends_with(&format!(".{ext}")) {
                return true;
            }
        } else if pat.contains('/') && (rel_path == pat || rel_path.starts_with(&format!("{pat}/")))
        {
            return true;
        }
    }
    false
}

fn is_binary_file(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut buf = [0_u8; BINARY_SNIFF_BYTES];
    let Ok(read) = file.read(&mut buf) else {
        return false;
    };
    buf[..read].contains(&0)
}

fn collect_tree(root: &Path, ignore_patterns: &[String]) -> DcResult<BTreeMap<String, WalkEntry>> {
    validate_dir(root)?;
    let mut map = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];

    while let Some((current_dir, prefix)) = stack.pop() {
        let iter = fs::read_dir(&current_dir).map_err(|err| DcError::from_io(err, &current_dir))?;
        for item in iter {
            let entry = item.map_err(|err| DcError::from_io(err, &current_dir))?;
            let abs_path = entry.path();
            let meta =
                fs::symlink_metadata(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
            let file_type = meta.file_type();
            if file_type.is_symlink() {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            let rel_path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };

            if should_ignore(&name, &rel_path, ignore_patterns) {
                continue;
            }

            let is_dir = file_type.is_dir();
            let modified_ms = modified_ms_from_meta(&meta);
            let size = if is_dir { 0 } else { meta.len() };

            if is_dir {
                stack.push((abs_path.clone(), rel_path.clone()));
            }

            map.insert(
                rel_path,
                WalkEntry {
                    abs_path,
                    is_dir,
                    size,
                    modified_ms,
                },
            );
        }
    }

    Ok(map)
}

fn hash_file_sha256(path: &Path) -> DcResult<String> {
    let mut file = File::open(path).map_err(|err| DcError::from_io(err, path))?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; HASH_BUFFER_BYTES];

    loop {
        let read = file
            .read(&mut buf)
            .map_err(|err| DcError::from_io(err, path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

fn matches_filter(status: DirDiffStatus, filter: DirDiffFilter) -> bool {
    match filter {
        DirDiffFilter::All => true,
        DirDiffFilter::DifferencesOnly => status != DirDiffStatus::Identical,
        DirDiffFilter::LeftOnly => status == DirDiffStatus::LeftOnly,
        DirDiffFilter::RightOnly => status == DirDiffStatus::RightOnly,
        DirDiffFilter::Identical => status == DirDiffStatus::Identical,
    }
}

/// Recursively compares two directories with default ignore patterns (`.git`, `node_modules`, `target`),
/// binary detection, and parent directory status aggregation.
pub fn compare_directories(
    left_dir: &Path,
    right_dir: &Path,
    use_sha256: bool,
    filter: DirDiffFilter,
) -> DcResult<Vec<DirDiffEntry>> {
    compare_directories_with_options(
        left_dir,
        right_dir,
        use_sha256,
        filter,
        &DirCompareOptions::default(),
    )
}

/// Recursively compares two directories with explicit ignore rules, binary detection,
/// SHA-256 hashing, and bottom-up directory status bubble-up.
pub fn compare_directories_with_options(
    left_dir: &Path,
    right_dir: &Path,
    use_sha256: bool,
    filter: DirDiffFilter,
    options: &DirCompareOptions,
) -> DcResult<Vec<DirDiffEntry>> {
    let mut ignore_patterns = options.ignore_patterns.clone();
    if options.respect_gitignore {
        ignore_patterns.extend(load_gitignore_patterns(left_dir));
        ignore_patterns.extend(load_gitignore_patterns(right_dir));
    }

    let left_map = collect_tree(left_dir, &ignore_patterns)?;
    let right_map = collect_tree(right_dir, &ignore_patterns)?;

    let mut all_paths = BTreeSet::new();
    all_paths.extend(left_map.keys().cloned());
    all_paths.extend(right_map.keys().cloned());

    let mut by_path: BTreeMap<String, DirDiffEntry> = BTreeMap::new();

    for rel_path in all_paths {
        let left = left_map.get(&rel_path);
        let right = right_map.get(&rel_path);

        let entry = match (left, right) {
            (Some(l), None) => {
                let is_binary = options.detect_binary && !l.is_dir && is_binary_file(&l.abs_path);
                let left_sha256 = if use_sha256 && !l.is_dir {
                    Some(hash_file_sha256(&l.abs_path)?)
                } else {
                    None
                };
                DirDiffEntry {
                    rel_path: rel_path.clone(),
                    is_dir: l.is_dir,
                    status: DirDiffStatus::LeftOnly,
                    left_size: Some(l.size),
                    right_size: None,
                    left_modified_ms: l.modified_ms,
                    right_modified_ms: None,
                    left_sha256,
                    right_sha256: None,
                    is_binary,
                }
            }
            (None, Some(r)) => {
                let is_binary = options.detect_binary && !r.is_dir && is_binary_file(&r.abs_path);
                let right_sha256 = if use_sha256 && !r.is_dir {
                    Some(hash_file_sha256(&r.abs_path)?)
                } else {
                    None
                };
                DirDiffEntry {
                    rel_path: rel_path.clone(),
                    is_dir: r.is_dir,
                    status: DirDiffStatus::RightOnly,
                    left_size: None,
                    right_size: Some(r.size),
                    left_modified_ms: None,
                    right_modified_ms: r.modified_ms,
                    left_sha256: None,
                    right_sha256,
                    is_binary,
                }
            }
            (Some(l), Some(r)) => {
                let is_binary = options.detect_binary
                    && !l.is_dir
                    && !r.is_dir
                    && (is_binary_file(&l.abs_path) || is_binary_file(&r.abs_path));
                let (status, left_sha256, right_sha256) = if l.is_dir != r.is_dir {
                    (DirDiffStatus::Modified, None, None)
                } else if l.is_dir {
                    (DirDiffStatus::Identical, None, None)
                } else if use_sha256 {
                    let l_hash = hash_file_sha256(&l.abs_path)?;
                    let r_hash = hash_file_sha256(&r.abs_path)?;
                    let status = if l_hash == r_hash {
                        DirDiffStatus::Identical
                    } else {
                        DirDiffStatus::Modified
                    };
                    (status, Some(l_hash), Some(r_hash))
                } else {
                    let status = if l.size == r.size && l.modified_ms == r.modified_ms {
                        DirDiffStatus::Identical
                    } else {
                        DirDiffStatus::Modified
                    };
                    (status, None, None)
                };

                DirDiffEntry {
                    rel_path: rel_path.clone(),
                    is_dir: l.is_dir && r.is_dir,
                    status,
                    left_size: Some(l.size),
                    right_size: Some(r.size),
                    left_modified_ms: l.modified_ms,
                    right_modified_ms: r.modified_ms,
                    left_sha256,
                    right_sha256,
                    is_binary,
                }
            }
            (None, None) => continue,
        };

        by_path.insert(rel_path, entry);
    }

    // Bubble up non-identical status to all shared ancestor directories.
    let modified_ancestors: BTreeSet<String> = {
        let mut ancestors = BTreeSet::new();
        for (rel, entry) in &by_path {
            if entry.status != DirDiffStatus::Identical {
                let mut cur = rel.as_str();
                while let Some((parent, _)) = cur.rsplit_once('/') {
                    ancestors.insert(parent.to_string());
                    cur = parent;
                }
            }
        }
        ancestors
    };

    for anc in modified_ancestors {
        if let Some(dir_entry) = by_path.get_mut(&anc)
            && dir_entry.is_dir
            && dir_entry.status == DirDiffStatus::Identical
        {
            dir_entry.status = DirDiffStatus::Modified;
        }
    }

    Ok(by_path
        .into_values()
        .filter(|entry| matches_filter(entry.status, filter))
        .collect())
}

fn resolve_safe_relative(root: &Path, rel_path: &str) -> DcResult<PathBuf> {
    if rel_path.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Relative path must not be empty",
        ));
    }

    let mut target = root.to_path_buf();
    let mut segment_count = 0_usize;

    for segment in rel_path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Relative path contains disallowed traversal segment",
                rel_path,
            ));
        }
        let path_part = Path::new(segment);
        let mut components = path_part.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(os_seg)), None) => {
                target.push(os_seg);
                segment_count += 1;
            }
            _ => {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Relative path must contain only normal path segments",
                    rel_path,
                ));
            }
        }
    }

    if segment_count == 0 {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Relative path must not be empty",
        ));
    }

    Ok(target)
}

/// Copies `src` to `dst` in bounded 64 KiB chunks into a sibling temp file followed by atomic rename.
fn stream_atomic_copy(src: &Path, dst: &Path) -> DcResult<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".dc-sync-{}-{}-{}.tmp",
        std::process::id(),
        seq,
        dst.file_name().and_then(|n| n.to_str()).unwrap_or("file")
    );
    let tmp_path = parent.join(tmp_name);

    let copy_res = (|| -> io::Result<()> {
        let mut reader = File::open(src)?;
        let mut writer = File::create(&tmp_path)?;
        let mut buf = [0_u8; COPY_BUFFER_BYTES];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
        }
        writer.flush()?;
        writer.sync_all()?;
        Ok(())
    })();

    if let Err(err) = copy_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(DcError::from_io(err, dst));
    }

    if let Err(err) = fs::rename(&tmp_path, dst) {
        let _ = fs::remove_file(&tmp_path);
        return Err(DcError::from_io(err, dst));
    }
    Ok(())
}

fn sync_entry(
    src_root: &Path,
    dst_root: &Path,
    rel_path: &str,
    delete_stale: bool,
) -> DcResult<()> {
    validate_dir(src_root)?;
    validate_dir(dst_root)?;

    let _ = resolve_safe_relative(src_root, rel_path)?;
    let _ = resolve_safe_relative(dst_root, rel_path)?;
    let src_path = dc_core::resolve_confined_relative_path(src_root, Path::new(rel_path))?;
    let dst_path = dc_core::resolve_confined_relative_path(dst_root, Path::new(rel_path))?;

    let src_meta = fs::symlink_metadata(&src_path).map_err(|_| {
        DcError::with_path(
            DcErrorCode::NotFound,
            "Source entry does not exist",
            &src_path,
        )
    })?;
    if src_meta.file_type().is_symlink() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to sync symlink source entry",
            &src_path,
        ));
    }
    if let Ok(dst_meta) = fs::symlink_metadata(&dst_path)
        && dst_meta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to overwrite symlink destination entry",
            &dst_path,
        ));
    }

    if src_meta.file_type().is_dir() {
        fs::create_dir_all(&dst_path).map_err(|err| DcError::from_io(err, &dst_path))?;
        let mut stack = vec![(src_path, dst_path)];
        while let Some((cur_src, cur_dst)) = stack.pop() {
            let mut src_names = BTreeSet::new();
            let iter = fs::read_dir(&cur_src).map_err(|err| DcError::from_io(err, &cur_src))?;
            for item in iter {
                let entry = item.map_err(|err| DcError::from_io(err, &cur_src))?;
                let child_src = entry.path();
                let child_name = entry.file_name();
                let child_dst = cur_dst.join(&child_name);
                let meta = fs::symlink_metadata(&child_src)
                    .map_err(|err| DcError::from_io(err, &child_src))?;
                if meta.file_type().is_symlink() {
                    continue;
                }
                src_names.insert(child_name);
                if let Ok(dst_child_meta) = fs::symlink_metadata(&child_dst)
                    && dst_child_meta.file_type().is_symlink()
                {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Refusing to overwrite symlink destination entry",
                        &child_dst,
                    ));
                }
                if meta.file_type().is_dir() {
                    fs::create_dir_all(&child_dst)
                        .map_err(|err| DcError::from_io(err, &child_dst))?;
                    stack.push((child_src, child_dst));
                } else {
                    stream_atomic_copy(&child_src, &child_dst)?;
                }
            }

            if delete_stale {
                let dst_iter =
                    fs::read_dir(&cur_dst).map_err(|err| DcError::from_io(err, &cur_dst))?;
                for item in dst_iter {
                    let dst_entry = item.map_err(|err| DcError::from_io(err, &cur_dst))?;
                    if src_names.contains(&dst_entry.file_name()) {
                        continue;
                    }
                    let stale_path = dst_entry.path();
                    let stale_meta = fs::symlink_metadata(&stale_path)
                        .map_err(|err| DcError::from_io(err, &stale_path))?;
                    if stale_meta.file_type().is_symlink() {
                        continue;
                    }
                    if stale_meta.file_type().is_dir() {
                        fs::remove_dir_all(&stale_path)
                            .map_err(|err| DcError::from_io(err, &stale_path))?;
                    } else {
                        fs::remove_file(&stale_path)
                            .map_err(|err| DcError::from_io(err, &stale_path))?;
                    }
                }
            }
        }
        return Ok(());
    }

    stream_atomic_copy(&src_path, &dst_path)
}

/// Synchronizes a single file or directory entry from `left_dir` to `right_dir` via streaming atomic copy.
pub fn sync_entry_left_to_right(left_dir: &Path, right_dir: &Path, rel_path: &str) -> DcResult<()> {
    sync_entry(left_dir, right_dir, rel_path, false)
}

/// Synchronizes a single file or directory entry from `right_dir` to `left_dir` via streaming atomic copy.
pub fn sync_entry_right_to_left(left_dir: &Path, right_dir: &Path, rel_path: &str) -> DcResult<()> {
    sync_entry(right_dir, left_dir, rel_path, false)
}

/// Synchronizes `rel_path` from `left_dir` to `right_dir`, optionally deleting stale destination files.
pub fn sync_entry_left_to_right_with_options(
    left_dir: &Path,
    right_dir: &Path,
    rel_path: &str,
    delete_stale: bool,
) -> DcResult<()> {
    sync_entry(left_dir, right_dir, rel_path, delete_stale)
}

/// Synchronizes `rel_path` from `right_dir` to `left_dir`, optionally deleting stale destination files.
pub fn sync_entry_right_to_left_with_options(
    left_dir: &Path,
    right_dir: &Path,
    rel_path: &str,
    delete_stale: bool,
) -> DcResult<()> {
    sync_entry(right_dir, left_dir, rel_path, delete_stale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn compares_directories_with_sha256_bubble_up_ignores_and_binary_detection() {
        let left = TempDir::new().expect("create left temp dir");
        let right = TempDir::new().expect("create right temp dir");

        fs::create_dir_all(left.path().join("src")).expect("create left/src");
        fs::create_dir_all(right.path().join("src")).expect("create right/src");
        fs::create_dir_all(left.path().join("clean_dir")).expect("create left/clean_dir");
        fs::create_dir_all(right.path().join("clean_dir")).expect("create right/clean_dir");

        // Ignored directories (.git, node_modules, target) must never be walked or returned.
        fs::create_dir_all(left.path().join(".git/objects")).expect("create .git");
        fs::write(left.path().join(".git/HEAD"), "ref: refs/heads/main").expect("write HEAD");
        fs::create_dir_all(left.path().join("node_modules/pkg")).expect("create node_modules");
        fs::write(left.path().join("node_modules/pkg/index.js"), "x").expect("write nm");
        fs::create_dir_all(left.path().join("target/debug")).expect("create target");
        fs::write(left.path().join("target/debug/bin"), [0_u8, 1, 2]).expect("write target");

        fs::write(left.path().join("same.txt"), "identical content").expect("write left same");
        fs::write(right.path().join("same.txt"), "identical content").expect("write right same");
        fs::write(left.path().join("clean_dir/ok.txt"), "same").expect("write left clean");
        fs::write(right.path().join("clean_dir/ok.txt"), "same").expect("write right clean");

        // Same byte length (5 bytes), different content -> SHA-256 catches modification and bubbles up to `src`.
        fs::write(left.path().join("src/app.rs"), "aaaaa").expect("write left app");
        fs::write(right.path().join("src/app.rs"), "bbbbb").expect("write right app");

        fs::write(left.path().join("only_left.md"), "left only").expect("write left only");
        fs::write(
            right.path().join("only_right.bin"),
            [0x89, 0x50, 0x4E, 0x47, 0x00, 0x01],
        )
        .expect("write binary");

        let all = compare_directories(left.path(), right.path(), true, DirDiffFilter::All)
            .expect("compare all");
        assert!(!all.iter().any(|e| e.rel_path.starts_with(".git")));
        assert!(!all.iter().any(|e| e.rel_path.starts_with("node_modules")));
        assert!(!all.iter().any(|e| e.rel_path.starts_with("target")));

        let by_path = |p: &str| all.iter().find(|e| e.rel_path == p).expect("entry present");

        assert_eq!(by_path("same.txt").status, DirDiffStatus::Identical);
        assert_eq!(by_path("clean_dir").status, DirDiffStatus::Identical);
        assert_eq!(by_path("src/app.rs").status, DirDiffStatus::Modified);
        // Folder status MUST bubble up Modified when any child differs!
        assert_eq!(by_path("src").status, DirDiffStatus::Modified);
        assert!(by_path("src").is_dir);

        assert_eq!(by_path("only_left.md").status, DirDiffStatus::LeftOnly);
        assert!(!by_path("only_left.md").is_binary);
        assert_eq!(by_path("only_right.bin").status, DirDiffStatus::RightOnly);
        assert!(by_path("only_right.bin").is_binary);

        let diffs = compare_directories(
            left.path(),
            right.path(),
            true,
            DirDiffFilter::DifferencesOnly,
        )
        .expect("compare diffs");
        assert!(diffs.iter().any(|e| e.rel_path == "src"));
        assert!(diffs.iter().any(|e| e.rel_path == "src/app.rs"));
        assert!(!diffs.iter().any(|e| e.rel_path == "clean_dir"));
    }

    #[test]
    fn syncs_entries_atomically_both_directions_deletes_stale_and_rejects_traversal() {
        let left = TempDir::new().expect("create left temp dir");
        let right = TempDir::new().expect("create right temp dir");

        fs::create_dir_all(left.path().join("nested")).expect("create left/nested");
        fs::create_dir_all(right.path().join("nested")).expect("create right/nested");
        fs::write(left.path().join("nested/config.json"), "{\"v\": 2}").expect("write left config");
        fs::write(right.path().join("nested/stale.txt"), "stale").expect("write stale");
        fs::write(right.path().join("readme.md"), "# From Right").expect("write right readme");

        sync_entry_left_to_right_with_options(left.path(), right.path(), "nested", true)
            .expect("sync dir with delete_stale");
        assert_eq!(
            fs::read_to_string(right.path().join("nested/config.json")).expect("read synced right"),
            "{\"v\": 2}"
        );
        assert!(!right.path().join("nested/stale.txt").exists());

        sync_entry_right_to_left(left.path(), right.path(), "readme.md")
            .expect("sync right to left");
        assert_eq!(
            fs::read_to_string(left.path().join("readme.md")).expect("read synced left"),
            "# From Right"
        );

        let after_sync = compare_directories(
            left.path(),
            right.path(),
            true,
            DirDiffFilter::DifferencesOnly,
        )
        .expect("compare after sync");
        assert!(after_sync.is_empty());

        let err = sync_entry_left_to_right(left.path(), right.path(), "../escape.txt")
            .expect_err("reject path traversal");
        assert_eq!(err.code, DcErrorCode::InvalidPath);

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = TempDir::new().expect("outside dir");
            let secret = outside.path().join("secret.txt");
            fs::write(&secret, "top-secret").expect("write secret");
            symlink(&secret, left.path().join("linked.txt")).expect("symlink src");
            let sym_err = sync_entry_left_to_right(left.path(), right.path(), "linked.txt")
                .expect_err("must reject symlink source");
            assert_eq!(sym_err.code, DcErrorCode::PermissionDenied);
        }
    }
}
