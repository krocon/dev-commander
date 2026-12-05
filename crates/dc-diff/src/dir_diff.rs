//! Cross-platform recursive directory comparison and atomic sync (`crates/dc-diff`).

use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const HASH_BUFFER_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

fn collect_tree(root: &Path) -> DcResult<BTreeMap<String, WalkEntry>> {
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
                name
            } else {
                format!("{prefix}/{name}")
            };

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

/// Recursively compares two directories by size, timestamp, and optional SHA-256 content hash.
pub fn compare_directories(
    left_dir: &Path,
    right_dir: &Path,
    use_sha256: bool,
    filter: DirDiffFilter,
) -> DcResult<Vec<DirDiffEntry>> {
    let left_map = collect_tree(left_dir)?;
    let right_map = collect_tree(right_dir)?;

    let mut all_paths = BTreeSet::new();
    all_paths.extend(left_map.keys().cloned());
    all_paths.extend(right_map.keys().cloned());

    let mut entries = Vec::with_capacity(all_paths.len());

    for rel_path in all_paths {
        let left = left_map.get(&rel_path);
        let right = right_map.get(&rel_path);

        let entry = match (left, right) {
            (Some(l), None) => {
                let left_sha256 = if use_sha256 && !l.is_dir {
                    Some(hash_file_sha256(&l.abs_path)?)
                } else {
                    None
                };
                DirDiffEntry {
                    rel_path,
                    is_dir: l.is_dir,
                    status: DirDiffStatus::LeftOnly,
                    left_size: Some(l.size),
                    right_size: None,
                    left_modified_ms: l.modified_ms,
                    right_modified_ms: None,
                    left_sha256,
                    right_sha256: None,
                }
            }
            (None, Some(r)) => {
                let right_sha256 = if use_sha256 && !r.is_dir {
                    Some(hash_file_sha256(&r.abs_path)?)
                } else {
                    None
                };
                DirDiffEntry {
                    rel_path,
                    is_dir: r.is_dir,
                    status: DirDiffStatus::RightOnly,
                    left_size: None,
                    right_size: Some(r.size),
                    left_modified_ms: None,
                    right_modified_ms: r.modified_ms,
                    left_sha256: None,
                    right_sha256,
                }
            }
            (Some(l), Some(r)) => {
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
                    rel_path,
                    is_dir: l.is_dir && r.is_dir,
                    status,
                    left_size: Some(l.size),
                    right_size: Some(r.size),
                    left_modified_ms: l.modified_ms,
                    right_modified_ms: r.modified_ms,
                    left_sha256,
                    right_sha256,
                }
            }
            (None, None) => continue,
        };

        if matches_filter(entry.status, filter) {
            entries.push(entry);
        }
    }

    Ok(entries)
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

fn sync_entry(src_root: &Path, dst_root: &Path, rel_path: &str) -> DcResult<()> {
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
            let iter = fs::read_dir(&cur_src).map_err(|err| DcError::from_io(err, &cur_src))?;
            for item in iter {
                let entry = item.map_err(|err| DcError::from_io(err, &cur_src))?;
                let child_src = entry.path();
                let child_dst = cur_dst.join(entry.file_name());
                let meta = fs::symlink_metadata(&child_src)
                    .map_err(|err| DcError::from_io(err, &child_src))?;
                if meta.file_type().is_symlink() {
                    continue;
                }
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
                    let bytes =
                        fs::read(&child_src).map_err(|err| DcError::from_io(err, &child_src))?;
                    atomic_write_bytes(&child_dst, &bytes)?;
                }
            }
        }
        return Ok(());
    }

    let bytes = fs::read(&src_path).map_err(|err| DcError::from_io(err, &src_path))?;
    atomic_write_bytes(&dst_path, &bytes)
}

/// Synchronizes a single file or directory entry from `left_dir` to `right_dir` atomically.
pub fn sync_entry_left_to_right(left_dir: &Path, right_dir: &Path, rel_path: &str) -> DcResult<()> {
    sync_entry(left_dir, right_dir, rel_path)
}

/// Synchronizes a single file or directory entry from `right_dir` to `left_dir` atomically.
pub fn sync_entry_right_to_left(left_dir: &Path, right_dir: &Path, rel_path: &str) -> DcResult<()> {
    sync_entry(right_dir, left_dir, rel_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn compares_directories_with_sha256_and_filters() {
        let left = TempDir::new().expect("create left temp dir");
        let right = TempDir::new().expect("create right temp dir");

        fs::create_dir_all(left.path().join("src")).expect("create left/src");
        fs::create_dir_all(right.path().join("src")).expect("create right/src");

        fs::write(left.path().join("same.txt"), "identical content").expect("write left same");
        fs::write(right.path().join("same.txt"), "identical content").expect("write right same");

        // Same byte length (5 bytes), different content -> SHA-256 catches modification.
        fs::write(left.path().join("src/app.rs"), "aaaaa").expect("write left app");
        fs::write(right.path().join("src/app.rs"), "bbbbb").expect("write right app");

        fs::write(left.path().join("only_left.md"), "left only").expect("write left only");
        fs::write(right.path().join("only_right.md"), "right only").expect("write right only");

        let all = compare_directories(left.path(), right.path(), true, DirDiffFilter::All)
            .expect("compare all");
        assert_eq!(all.len(), 5);

        let by_path = |p: &str| all.iter().find(|e| e.rel_path == p).expect("entry present");

        assert_eq!(by_path("same.txt").status, DirDiffStatus::Identical);
        assert_eq!(
            by_path("same.txt").left_sha256,
            by_path("same.txt").right_sha256
        );
        assert!(by_path("same.txt").left_sha256.is_some());

        assert_eq!(by_path("src/app.rs").status, DirDiffStatus::Modified);
        assert_ne!(
            by_path("src/app.rs").left_sha256,
            by_path("src/app.rs").right_sha256
        );

        assert_eq!(by_path("only_left.md").status, DirDiffStatus::LeftOnly);
        assert_eq!(by_path("only_right.md").status, DirDiffStatus::RightOnly);
        assert_eq!(by_path("src").status, DirDiffStatus::Identical);
        assert!(by_path("src").is_dir);

        let diffs = compare_directories(
            left.path(),
            right.path(),
            true,
            DirDiffFilter::DifferencesOnly,
        )
        .expect("compare diffs");
        assert_eq!(diffs.len(), 3);

        let left_only =
            compare_directories(left.path(), right.path(), false, DirDiffFilter::LeftOnly)
                .expect("compare left only");
        assert_eq!(left_only.len(), 1);
        assert_eq!(left_only[0].rel_path, "only_left.md");
        assert!(left_only[0].left_sha256.is_none());

        let right_only =
            compare_directories(left.path(), right.path(), false, DirDiffFilter::RightOnly)
                .expect("compare right only");
        assert_eq!(right_only.len(), 1);
        assert_eq!(right_only[0].rel_path, "only_right.md");
    }

    #[test]
    fn syncs_entries_atomically_both_directions_and_rejects_traversal() {
        let left = TempDir::new().expect("create left temp dir");
        let right = TempDir::new().expect("create right temp dir");

        fs::create_dir_all(left.path().join("nested")).expect("create left/nested");
        fs::write(left.path().join("nested/config.json"), "{\"v\": 2}").expect("write left config");
        fs::write(right.path().join("readme.md"), "# From Right").expect("write right readme");

        sync_entry_left_to_right(left.path(), right.path(), "nested/config.json")
            .expect("sync left to right");
        assert_eq!(
            fs::read_to_string(right.path().join("nested/config.json")).expect("read synced right"),
            "{\"v\": 2}"
        );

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
