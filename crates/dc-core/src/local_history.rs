use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_bytes, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const INDEX_FILE_NAME: &str = "index.json";
const OBJECTS_DIR_NAME: &str = "objects";

static SNAPSHOT_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum HistoryAction {
    Save,
    Rename,
    Delete,
    BatchReplace,
    Label,
    ExternalChange,
    Revert,
    Create,
    VcsUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HistorySnapshot {
    pub id: String,
    pub file_path: String,
    pub timestamp_ms: u64,
    pub action: HistoryAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub sha256: String,
    pub byte_len: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HistoryIndex {
    snapshots: Vec<HistorySnapshot>,
}

/// RAII guard holding both the in-process mutex and the cross-process `index.lock` file.
struct HistoryStoreLockGuard<'a> {
    _mem: std::sync::MutexGuard<'a, ()>,
    lock_file: PathBuf,
}

impl Drop for HistoryStoreLockGuard<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_file);
    }
}

/// Content-addressed Local History store using SHA-256 object deduplication.
pub struct LocalHistoryStore {
    store_dir: PathBuf,
    lock: Mutex<()>,
}

impl LocalHistoryStore {
    pub fn new(store_dir: impl Into<PathBuf>) -> Self {
        Self {
            store_dir: store_dir.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn store_dir(&self) -> &Path {
        &self.store_dir
    }

    /// Records a new snapshot at the current wall-clock timestamp.
    pub fn record_snapshot(
        &self,
        file_path: &Path,
        content: &[u8],
        action: HistoryAction,
        label: Option<String>,
    ) -> DcResult<HistorySnapshot> {
        self.record_snapshot_at(file_path, content, action, label, current_epoch_ms())
    }

    /// Creates a named milestone snapshot for `file_path` with a required non-empty `label`.
    pub fn put_label(
        &self,
        file_path: &Path,
        content: &[u8],
        label: &str,
    ) -> DcResult<HistorySnapshot> {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Local history label must not be empty",
            ));
        }
        self.record_snapshot(
            file_path,
            content,
            HistoryAction::Save,
            Some(trimmed.to_string()),
        )
    }

    /// Records a snapshot with an explicit timestamp (useful for deterministic tests and imports).
    pub fn record_snapshot_at(
        &self,
        file_path: &Path,
        content: &[u8],
        action: HistoryAction,
        label: Option<String>,
        timestamp_ms: u64,
    ) -> DcResult<HistorySnapshot> {
        let normalized_path = normalize_history_path(file_path)?;
        let sha256 = sha256_hex(content);
        let seq = SNAPSHOT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let short_hash = &sha256[..8];
        let id = format!("snap-{timestamp_ms}-{seq}-{short_hash}");

        let _guard = self.acquire_lock()?;
        let object_path = self.object_path(&sha256);
        if !object_path.exists() {
            atomic_write_bytes(&object_path, content)?;
        }

        let clean_label = label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());

        let snapshot = HistorySnapshot {
            id,
            file_path: normalized_path,
            timestamp_ms,
            action,
            label: clean_label,
            sha256,
            byte_len: content.len() as u64,
        };

        let mut index = self.load_index_locked()?;
        index.snapshots.push(snapshot.clone());
        self.save_index_locked(&index)?;
        Ok(snapshot)
    }

    /// Records a snapshot only when the file content differs from the most recent snapshot
    /// for `file_path` (or when an explicit non-empty `label` is provided).
    pub fn record_snapshot_if_changed(
        &self,
        file_path: &Path,
        content: &[u8],
        action: HistoryAction,
        label: Option<String>,
    ) -> DcResult<Option<HistorySnapshot>> {
        let normalized_path = normalize_history_path(file_path)?;
        let sha256 = sha256_hex(content);
        let clean_label = label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());

        let _guard = self.acquire_lock()?;
        let mut index = self.load_index_locked()?;

        if clean_label.is_none()
            && let Some(latest) = index
                .snapshots
                .iter()
                .rev()
                .find(|snap| snap.file_path == normalized_path)
            && latest.sha256 == sha256
        {
            return Ok(None);
        }

        let object_path = self.object_path(&sha256);
        if !object_path.exists() {
            atomic_write_bytes(&object_path, content)?;
        }

        let timestamp_ms = current_epoch_ms();
        let seq = SNAPSHOT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let short_hash = &sha256[..8];
        let snapshot = HistorySnapshot {
            id: format!("snap-{timestamp_ms}-{seq}-{short_hash}"),
            file_path: normalized_path,
            timestamp_ms,
            action,
            label: clean_label,
            sha256,
            byte_len: content.len() as u64,
        };

        index.snapshots.push(snapshot.clone());
        self.save_index_locked(&index)?;
        Ok(Some(snapshot))
    }

    /// Records an initial baseline snapshot when no local history exists yet for `file_path`.
    pub fn record_baseline_if_absent(
        &self,
        file_path: &Path,
        content: &[u8],
    ) -> DcResult<Option<HistorySnapshot>> {
        let normalized_path = normalize_history_path(file_path)?;
        let _guard = self.acquire_lock()?;
        let mut index = self.load_index_locked()?;
        if index
            .snapshots
            .iter()
            .any(|snap| snap.file_path == normalized_path)
        {
            return Ok(None);
        }

        let sha256 = sha256_hex(content);
        let object_path = self.object_path(&sha256);
        if !object_path.exists() {
            atomic_write_bytes(&object_path, content)?;
        }

        let timestamp_ms = current_epoch_ms();
        let seq = SNAPSHOT_COUNTER.fetch_add(1, Ordering::Relaxed);
        let short_hash = &sha256[..8];
        let snapshot = HistorySnapshot {
            id: format!("snap-{timestamp_ms}-{seq}-{short_hash}"),
            file_path: normalized_path,
            timestamp_ms,
            action: HistoryAction::ExternalChange,
            label: Some("Initial baseline".to_string()),
            sha256,
            byte_len: content.len() as u64,
        };

        index.snapshots.push(snapshot.clone());
        self.save_index_locked(&index)?;
        Ok(Some(snapshot))
    }

    /// Lists all snapshots inside `project_root`, sorted newest-first and optionally bounded.
    pub fn list_project_snapshots(
        &self,
        project_root: &Path,
        limit: Option<usize>,
    ) -> DcResult<Vec<HistorySnapshot>> {
        let normalized_root = normalize_history_path(project_root)?;
        let trimmed_root = normalized_root.trim_end_matches('/');
        let prefix = if trimmed_root.is_empty() {
            "/".to_string()
        } else {
            format!("{trimmed_root}/")
        };

        let _guard = self.acquire_lock()?;
        let index = self.load_index_locked()?;

        let mut matched: Vec<(usize, HistorySnapshot)> = index
            .snapshots
            .into_iter()
            .enumerate()
            .filter(|(_, snap)| {
                snap.file_path == trimmed_root || snap.file_path.starts_with(&prefix)
            })
            .collect();

        matched.sort_by(|(idx_a, a), (idx_b, b)| {
            b.timestamp_ms
                .cmp(&a.timestamp_ms)
                .then_with(|| idx_b.cmp(idx_a))
        });

        let iter = matched.into_iter().map(|(_, snap)| snap);
        Ok(match limit {
            Some(max) => iter.take(max).collect(),
            None => iter.collect(),
        })
    }

    /// Searches local history snapshots by label, file path, action, or snapshot content
    /// (case-insensitive) within either a single file or a project/directory subtree.
    pub fn search_snapshots(
        &self,
        scope_path: &Path,
        query: &str,
        is_project_scope: bool,
        limit: Option<usize>,
    ) -> DcResult<Vec<HistorySnapshot>> {
        let trimmed_query = query.trim();
        if trimmed_query.is_empty() {
            return if is_project_scope {
                self.list_project_snapshots(scope_path, limit)
            } else {
                let mut snaps = self.list_snapshots(scope_path)?;
                if let Some(max) = limit {
                    snaps.truncate(max);
                }
                Ok(snaps)
            };
        }

        let needle = trimmed_query.to_lowercase();
        let candidates = if is_project_scope {
            self.list_project_snapshots(scope_path, None)?
        } else {
            self.list_snapshots(scope_path)?
        };

        let _guard = self.acquire_lock()?;
        let mut blob_match_cache: std::collections::HashMap<String, bool> =
            std::collections::HashMap::new();
        let mut results = Vec::new();
        let max_results = limit.unwrap_or(usize::MAX);

        for snap in candidates {
            if results.len() >= max_results {
                break;
            }
            let meta_hit = snap
                .label
                .as_deref()
                .is_some_and(|l| l.to_lowercase().contains(&needle))
                || snap.file_path.to_lowercase().contains(&needle)
                || format!("{:?}", snap.action)
                    .to_lowercase()
                    .contains(&needle);

            if meta_hit {
                results.push(snap);
                continue;
            }

            let content_hit = if let Some(&cached) = blob_match_cache.get(&snap.sha256) {
                cached
            } else {
                let hit = self
                    .validated_object_path(&snap.sha256)
                    .ok()
                    .and_then(|p| std::fs::read(p).ok())
                    .is_some_and(|bytes| {
                        String::from_utf8_lossy(&bytes)
                            .to_lowercase()
                            .contains(&needle)
                    });
                blob_match_cache.insert(snap.sha256.clone(), hit);
                hit
            };

            if content_hit {
                results.push(snap);
            }
        }

        Ok(results)
    }

    /// Restores `snapshot_id` to `target_path`, recording a `"Before revert"` backup snapshot
    /// of the current disk content first when it differs so reverts remain undoable.
    pub fn restore_snapshot_with_backup(
        &self,
        snapshot_id: &str,
        target_path: &Path,
    ) -> DcResult<HistorySnapshot> {
        let bytes = self.read_snapshot_content(snapshot_id)?;
        let target_sha = sha256_hex(&bytes);

        if target_path.is_file()
            && let Ok(current_bytes) = std::fs::read(target_path)
            && sha256_hex(&current_bytes) != target_sha
        {
            let _ = self.record_snapshot_if_changed(
                target_path,
                &current_bytes,
                HistoryAction::Revert,
                Some("Before revert".to_string()),
            );
        }

        atomic_write_bytes(target_path, &bytes)?;
        self.record_snapshot(
            target_path,
            &bytes,
            HistoryAction::Revert,
            Some("Restored from Local History".to_string()),
        )
    }

    /// Lists all snapshots for `file_path`, sorted newest-first.
    pub fn list_snapshots(&self, file_path: &Path) -> DcResult<Vec<HistorySnapshot>> {
        let normalized_path = normalize_history_path(file_path)?;
        let _guard = self.acquire_lock()?;
        let index = self.load_index_locked()?;

        let mut matched: Vec<(usize, HistorySnapshot)> = index
            .snapshots
            .into_iter()
            .enumerate()
            .filter(|(_, snap)| snap.file_path == normalized_path)
            .collect();

        matched.sort_by(|(idx_a, a), (idx_b, b)| {
            b.timestamp_ms
                .cmp(&a.timestamp_ms)
                .then_with(|| idx_b.cmp(idx_a))
        });

        Ok(matched.into_iter().map(|(_, snap)| snap).collect())
    }

    /// Lists every snapshot in the store across all files, sorted newest-first.
    pub fn list_all_snapshots(&self) -> DcResult<Vec<HistorySnapshot>> {
        let _guard = self.acquire_lock()?;
        let index = self.load_index_locked()?;

        let mut items: Vec<(usize, HistorySnapshot)> =
            index.snapshots.into_iter().enumerate().collect();
        items.sort_by(|(idx_a, a), (idx_b, b)| {
            b.timestamp_ms
                .cmp(&a.timestamp_ms)
                .then_with(|| idx_b.cmp(idx_a))
        });
        Ok(items.into_iter().map(|(_, snap)| snap).collect())
    }

    /// Reads the raw content bytes for `snapshot_id`.
    pub fn read_snapshot_content(&self, snapshot_id: &str) -> DcResult<Vec<u8>> {
        let _guard = self.acquire_lock()?;
        let index = self.load_index_locked()?;
        let snapshot = index
            .snapshots
            .iter()
            .find(|snap| snap.id == snapshot_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("History snapshot not found: {snapshot_id}"),
                )
            })?;

        let object_path = self.validated_object_path(&snapshot.sha256)?;
        if !object_path.exists() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Snapshot content object missing from local history store",
                &object_path,
            ));
        }

        std::fs::read(&object_path).map_err(|err| DcError::from_io(err, &object_path))
    }

    /// Restores the content of `snapshot_id` atomically to `target_path`.
    pub fn restore_snapshot(
        &self,
        snapshot_id: &str,
        target_path: &Path,
    ) -> DcResult<HistorySnapshot> {
        let _guard = self.acquire_lock()?;
        let index = self.load_index_locked()?;
        let snapshot = index
            .snapshots
            .iter()
            .find(|snap| snap.id == snapshot_id)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("History snapshot not found: {snapshot_id}"),
                )
            })?;

        let object_path = self.validated_object_path(&snapshot.sha256)?;
        let bytes =
            std::fs::read(&object_path).map_err(|err| DcError::from_io(err, &object_path))?;
        atomic_write_bytes(target_path, &bytes)?;
        Ok(snapshot)
    }

    /// Removes snapshots older than `max_age_ms` relative to now and garbage-collects orphan blobs.
    pub fn prune_older_than(&self, max_age_ms: u64) -> DcResult<usize> {
        self.prune_older_than_at(current_epoch_ms(), max_age_ms)
    }

    /// Removes snapshots older than `max_age_ms` relative to `now_ms` and garbage-collects orphan blobs.
    pub fn prune_older_than_at(&self, now_ms: u64, max_age_ms: u64) -> DcResult<usize> {
        let _guard = self.acquire_lock()?;
        let mut index = self.load_index_locked()?;
        let before = index.snapshots.len();

        index
            .snapshots
            .retain(|snap| now_ms.saturating_sub(snap.timestamp_ms) <= max_age_ms);
        let removed = before.saturating_sub(index.snapshots.len());

        if removed > 0 {
            self.save_index_locked(&index)?;
            self.gc_orphan_objects_locked(&index)?;
        }
        Ok(removed)
    }

    fn acquire_lock(&self) -> DcResult<HistoryStoreLockGuard<'_>> {
        let mem_guard = self.lock.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "Local history store lock was poisoned",
            )
        })?;
        let lock_file = self.store_dir.join("index.lock");
        if let Some(parent) = lock_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&lock_file)
            {
                Ok(mut f) => {
                    let _ = std::io::Write::write_all(
                        &mut f,
                        std::process::id().to_string().as_bytes(),
                    );
                    return Ok(HistoryStoreLockGuard {
                        _mem: mem_guard,
                        lock_file,
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Recover stale locks older than 15 seconds (e.g., from a crashed process).
                    if let Ok(meta) = std::fs::metadata(&lock_file)
                        && let Ok(modified) = meta.modified()
                        && modified
                            .elapsed()
                            .is_ok_and(|age| age > std::time::Duration::from_secs(15))
                    {
                        let _ = std::fs::remove_file(&lock_file);
                        continue;
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err(DcError::with_path(
                            DcErrorCode::IoError,
                            "Timed out acquiring cross-process local history lock",
                            &lock_file,
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(err) => return Err(DcError::from_io(err, &lock_file)),
            }
        }
    }

    fn index_path(&self) -> PathBuf {
        self.store_dir.join(INDEX_FILE_NAME)
    }

    fn objects_dir(&self) -> PathBuf {
        self.store_dir.join(OBJECTS_DIR_NAME)
    }

    fn object_path(&self, sha256: &str) -> PathBuf {
        self.objects_dir().join(sha256)
    }

    fn validated_object_path(&self, sha256: &str) -> DcResult<PathBuf> {
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Invalid snapshot content hash in local history index",
            ));
        }
        Ok(self.object_path(sha256))
    }

    fn load_index_locked(&self) -> DcResult<HistoryIndex> {
        let path = self.index_path();
        Ok(read_json_optional::<HistoryIndex>(&path)?.unwrap_or_default())
    }

    fn save_index_locked(&self, index: &HistoryIndex) -> DcResult<()> {
        atomic_write_json(&self.index_path(), index)
    }

    fn gc_orphan_objects_locked(&self, index: &HistoryIndex) -> DcResult<()> {
        let objects_dir = self.objects_dir();
        if !objects_dir.is_dir() {
            return Ok(());
        }

        let live_hashes: HashSet<&str> = index
            .snapshots
            .iter()
            .map(|snap| snap.sha256.as_str())
            .collect();

        let iter =
            std::fs::read_dir(&objects_dir).map_err(|err| DcError::from_io(err, &objects_dir))?;
        for item in iter {
            let entry = item.map_err(|err| DcError::from_io(err, &objects_dir))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !live_hashes.contains(name.as_str()) {
                let path = entry.path();
                if path.is_file() {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        Ok(())
    }
}

fn normalize_history_path(path: &Path) -> DcResult<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Snapshot file path must not be empty",
        ));
    }
    Ok(trimmed.replace('\\', "/"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn records_deduplicates_lists_reads_and_restores_snapshots() {
        let store_root = TempDir::new().expect("store temp dir");
        let work_root = TempDir::new().expect("work temp dir");
        let store = LocalHistoryStore::new(store_root.path());

        let file_path = Path::new("src/app.component.ts");
        let snap1 = store
            .record_snapshot_at(
                file_path,
                b"export class App { v = 1; }",
                HistoryAction::Save,
                Some("Initial save".to_string()),
                1_000,
            )
            .expect("record snap1");

        let snap2 = store
            .record_snapshot_at(
                file_path,
                b"export class App { v = 2; }",
                HistoryAction::BatchReplace,
                Some("Refactor".to_string()),
                2_000,
            )
            .expect("record snap2");

        // Identical bytes to snap1 should reuse the same SHA-256 blob on disk.
        let snap3 = store
            .record_snapshot_at(
                file_path,
                b"export class App { v = 1; }",
                HistoryAction::Save,
                None,
                3_000,
            )
            .expect("record snap3");

        assert_eq!(snap1.sha256, snap3.sha256);
        assert_ne!(snap1.sha256, snap2.sha256);

        let object_count = fs::read_dir(store_root.path().join("objects"))
            .expect("read objects")
            .count();
        assert_eq!(object_count, 2, "identical content must be deduplicated");

        let history = store.list_snapshots(file_path).expect("list snapshots");
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].id, snap3.id);
        assert_eq!(history[1].id, snap2.id);
        assert_eq!(history[2].id, snap1.id);

        let read_v2 = store
            .read_snapshot_content(&snap2.id)
            .expect("read snap2 content");
        assert_eq!(read_v2, b"export class App { v = 2; }");

        let target_file = work_root.path().join("restored").join("app.component.ts");
        let restored = store
            .restore_snapshot(&snap2.id, &target_file)
            .expect("restore snap2");
        assert_eq!(restored.id, snap2.id);
        assert_eq!(
            fs::read_to_string(&target_file).expect("read restored file"),
            "export class App { v = 2; }"
        );
    }

    #[test]
    fn prunes_expired_snapshots_and_garbage_collects_orphan_objects() {
        let store_root = TempDir::new().expect("store temp dir");
        let store = LocalHistoryStore::new(store_root.path());

        let file_a = Path::new("a.rs");
        let file_b = Path::new("b.rs");

        let old_unique = store
            .record_snapshot_at(file_a, b"old-only", HistoryAction::Delete, None, 1_000)
            .expect("old unique");
        let old_shared = store
            .record_snapshot_at(file_a, b"shared-bytes", HistoryAction::Rename, None, 1_500)
            .expect("old shared");
        let fresh_shared = store
            .record_snapshot_at(file_b, b"shared-bytes", HistoryAction::Save, None, 9_500)
            .expect("fresh shared");

        assert_eq!(old_shared.sha256, fresh_shared.sha256);

        let pruned = store
            .prune_older_than_at(10_000, 2_000)
            .expect("prune old snapshots");
        assert_eq!(pruned, 2);

        // Old unique object must be garbage collected.
        assert!(
            !store_root
                .path()
                .join("objects")
                .join(&old_unique.sha256)
                .exists()
        );
        // Shared object must remain because fresh_shared still references it.
        assert!(
            store_root
                .path()
                .join("objects")
                .join(&fresh_shared.sha256)
                .exists()
        );

        let remaining_a = store.list_snapshots(file_a).expect("list a");
        assert!(remaining_a.is_empty());
        let remaining_b = store.list_snapshots(file_b).expect("list b");
        assert_eq!(remaining_b.len(), 1);
        assert_eq!(remaining_b[0].id, fresh_shared.id);
    }

    #[test]
    fn returns_not_found_for_unknown_snapshot_id() {
        let store_root = TempDir::new().expect("store temp dir");
        let store = LocalHistoryStore::new(store_root.path());

        let err = store
            .read_snapshot_content("snap-missing")
            .expect_err("missing snapshot");
        assert_eq!(err.code, DcErrorCode::NotFound);
    }

    #[test]
    fn put_label_records_named_milestone_and_rejects_blank_labels() {
        let store_root = TempDir::new().expect("store temp dir");
        let store = LocalHistoryStore::new(store_root.path());
        let file_path = Path::new("src/main.rs");

        let blank_err = store
            .put_label(file_path, b"fn main() {}", "   ")
            .expect_err("blank label must fail");
        assert_eq!(blank_err.code, DcErrorCode::InvalidInput);

        let labeled = store
            .put_label(file_path, b"fn main() { /* v1 */ }", "  Before Refactor  ")
            .expect("put label");
        assert_eq!(labeled.label.as_deref(), Some("Before Refactor"));
        assert_eq!(labeled.action, HistoryAction::Save);

        let snapshots = store.list_snapshots(file_path).expect("list snapshots");
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].id, labeled.id);
        assert_eq!(snapshots[0].label.as_deref(), Some("Before Refactor"));
        assert_eq!(
            store
                .read_snapshot_content(&labeled.id)
                .expect("read labeled content"),
            b"fn main() { /* v1 */ }"
        );
    }

    #[test]
    fn rejects_corrupted_sha256_path_traversal_in_history_index() {
        let store_root = TempDir::new().expect("store temp dir");
        let store = LocalHistoryStore::new(store_root.path());
        let evil_index = HistoryIndex {
            snapshots: vec![HistorySnapshot {
                id: "evil-1".to_string(),
                file_path: "src/a.ts".to_string(),
                timestamp_ms: 1,
                byte_len: 10,
                sha256: "../../etc/passwd".to_string(),
                action: HistoryAction::Save,
                label: None,
            }],
        };
        atomic_write_json(&store_root.path().join(INDEX_FILE_NAME), &evil_index)
            .expect("write evil index");

        let err = store
            .read_snapshot_content("evil-1")
            .expect_err("must reject invalid sha256");
        assert_eq!(err.code, DcErrorCode::InvalidPath);
    }

    #[test]
    fn deduplicates_unchanged_snapshots_searches_content_and_backs_up_before_revert() {
        let store_root = TempDir::new().expect("store temp dir");
        let work_root = TempDir::new().expect("work temp dir");
        let store = LocalHistoryStore::new(store_root.path());

        let file_a = work_root.path().join("src/alpha.ts");
        let file_b = work_root.path().join("src/beta.ts");
        let other = Path::new("/outside/project/gamma.ts");

        let baseline = store
            .record_baseline_if_absent(&file_a, b"export const version = 1;\n")
            .expect("baseline")
            .expect("baseline created");
        assert_eq!(baseline.label.as_deref(), Some("Initial baseline"));
        assert!(
            store
                .record_baseline_if_absent(&file_a, b"ignored")
                .expect("second baseline")
                .is_none()
        );

        // Identical content without label must be deduplicated.
        assert!(
            store
                .record_snapshot_if_changed(
                    &file_a,
                    b"export const version = 1;\n",
                    HistoryAction::Save,
                    None
                )
                .expect("dedup save")
                .is_none()
        );

        let snap_v2 = store
            .record_snapshot_if_changed(
                &file_a,
                b"export const version = 2;\nexport const needle = 'WebStormParity';\n",
                HistoryAction::Save,
                None,
            )
            .expect("v2 save")
            .expect("v2 created");
        store
            .record_snapshot(
                &file_b,
                b"export const other = true;\n",
                HistoryAction::Create,
                None,
            )
            .expect("beta");
        store
            .record_snapshot(
                other,
                b"outside content needle WebStormParity",
                HistoryAction::Save,
                None,
            )
            .expect("outside");

        let project_snaps = store
            .list_project_snapshots(work_root.path(), Some(20))
            .expect("project snapshots");
        assert_eq!(project_snaps.len(), 3);
        assert!(
            project_snaps
                .iter()
                .all(|s| !s.file_path.contains("outside"))
        );

        let hits = store
            .search_snapshots(work_root.path(), "webstormparity", true, Some(10))
            .expect("search content");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, snap_v2.id);

        // Write v3 on disk, then revert to baseline: must back up v3 before restoring v1.
        fs::create_dir_all(file_a.parent().expect("parent")).expect("mkdir");
        fs::write(&file_a, b"export const version = 3;\n").expect("write v3");
        let restored = store
            .restore_snapshot_with_backup(&baseline.id, &file_a)
            .expect("restore with backup");
        assert_eq!(restored.action, HistoryAction::Revert);
        assert_eq!(
            fs::read_to_string(&file_a).expect("read restored"),
            "export const version = 1;\n"
        );

        let history_after = store.list_snapshots(&file_a).expect("list after revert");
        assert!(
            history_after
                .iter()
                .any(|s| s.label.as_deref() == Some("Before revert"))
        );
    }
}
