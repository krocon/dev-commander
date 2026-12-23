use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BOOKMARKS_FILE_NAME: &str = "bookmarks.json";

static BOOKMARK_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkEntry {
    pub id: String,
    pub file_path: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mnemonic: Option<char>,
    pub description: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct BookmarkStoreFile {
    bookmarks: Vec<BookmarkEntry>,
}

/// Persistent store for anonymous and mnemonic (`0-9`, `A-Z`) workspace bookmarks.
pub struct BookmarkStore {
    config_dir: PathBuf,
    lock: Mutex<()>,
}

impl BookmarkStore {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn file_path(&self) -> PathBuf {
        self.config_dir.join(BOOKMARKS_FILE_NAME)
    }

    /// Lists all bookmarks, sorted with mnemonic bookmarks (`0-9`, `A-Z`) first,
    /// followed by anonymous bookmarks ordered by file path and line number.
    pub fn list_bookmarks(&self) -> DcResult<Vec<BookmarkEntry>> {
        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;
        sort_bookmarks(&mut data.bookmarks);
        Ok(data.bookmarks)
    }

    /// Toggles a bookmark at `(file_path, line)`.
    /// Returns `Ok(None)` if an existing bookmark was removed, or `Ok(Some(entry))` if created.
    pub fn toggle_bookmark(
        &self,
        file_path: &str,
        line: usize,
        description: Option<String>,
    ) -> DcResult<Option<BookmarkEntry>> {
        let normalized = normalize_bookmark_path(file_path)?;
        if line == 0 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Bookmark line number must be >= 1",
            ));
        }

        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;

        if let Some(pos) = data
            .bookmarks
            .iter()
            .position(|b| b.file_path == normalized && b.line == line)
        {
            data.bookmarks.remove(pos);
            self.save_locked(&data)?;
            return Ok(None);
        }

        let now = current_epoch_ms();
        let seq = BOOKMARK_SEQ.fetch_add(1, Ordering::Relaxed);
        let entry = BookmarkEntry {
            id: format!("bm-{now}-{seq}"),
            file_path: normalized,
            line,
            mnemonic: None,
            description: description.unwrap_or_default().trim().to_string(),
            created_at_ms: now,
        };
        data.bookmarks.push(entry.clone());
        sort_bookmarks(&mut data.bookmarks);
        self.save_locked(&data)?;
        Ok(Some(entry))
    }

    /// Atomically creates or updates a bookmark at `(file_path, line)` and assigns `mnemonic`
    /// (`'0'-'9'` or `'A'-'Z'`), clearing the same mnemonic from any other bookmark.
    pub fn upsert_mnemonic_bookmark(
        &self,
        file_path: &str,
        line: usize,
        mnemonic: char,
        description: Option<String>,
    ) -> DcResult<BookmarkEntry> {
        let normalized = normalize_bookmark_path(file_path)?;
        if line == 0 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Bookmark line number must be >= 1",
            ));
        }
        let normalized_mnemonic = validate_mnemonic(mnemonic)?;

        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;

        let target_idx = if let Some(pos) = data
            .bookmarks
            .iter()
            .position(|b| b.file_path == normalized && b.line == line)
        {
            if let Some(desc) = description {
                let trimmed = desc.trim();
                if !trimmed.is_empty() && data.bookmarks[pos].description.is_empty() {
                    data.bookmarks[pos].description = trimmed.to_string();
                }
            }
            pos
        } else {
            let now = current_epoch_ms();
            let seq = BOOKMARK_SEQ.fetch_add(1, Ordering::Relaxed);
            data.bookmarks.push(BookmarkEntry {
                id: format!("bm-{now}-{seq}"),
                file_path: normalized,
                line,
                mnemonic: None,
                description: description.unwrap_or_default().trim().to_string(),
                created_at_ms: now,
            });
            data.bookmarks.len() - 1
        };

        for (idx, item) in data.bookmarks.iter_mut().enumerate() {
            if idx != target_idx && item.mnemonic == Some(normalized_mnemonic) {
                item.mnemonic = None;
            }
        }

        data.bookmarks[target_idx].mnemonic = Some(normalized_mnemonic);
        let updated = data.bookmarks[target_idx].clone();
        sort_bookmarks(&mut data.bookmarks);
        self.save_locked(&data)?;
        Ok(updated)
    }

    /// Assigns or clears a mnemonic (`'0'-'9'` or `'A'-'Z'`) on `bookmark_id`.
    /// If another bookmark holds the same mnemonic, it is reassigned cleanly.
    pub fn set_mnemonic(
        &self,
        bookmark_id: &str,
        mnemonic: Option<char>,
    ) -> DcResult<BookmarkEntry> {
        let normalized_mnemonic = match mnemonic {
            Some(ch) => Some(validate_mnemonic(ch)?),
            None => None,
        };

        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;

        let target_idx = data
            .bookmarks
            .iter()
            .position(|b| b.id == bookmark_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Bookmark not found: {bookmark_id}"),
                )
            })?;

        if let Some(ch) = normalized_mnemonic {
            for (idx, item) in data.bookmarks.iter_mut().enumerate() {
                if idx != target_idx && item.mnemonic == Some(ch) {
                    item.mnemonic = None;
                }
            }
        }

        data.bookmarks[target_idx].mnemonic = normalized_mnemonic;
        let updated = data.bookmarks[target_idx].clone();
        sort_bookmarks(&mut data.bookmarks);
        self.save_locked(&data)?;
        Ok(updated)
    }

    /// Finds the bookmark currently assigned to `mnemonic` (`0-9` or `A-Z`).
    pub fn find_by_mnemonic(&self, mnemonic: char) -> DcResult<Option<BookmarkEntry>> {
        let normalized = validate_mnemonic(mnemonic)?;
        let _guard = self.acquire_lock()?;
        let data = self.load_locked()?;
        Ok(data
            .bookmarks
            .into_iter()
            .find(|b| b.mnemonic == Some(normalized)))
    }

    /// Updates the description of an existing bookmark.
    pub fn update_description(
        &self,
        bookmark_id: &str,
        description: String,
    ) -> DcResult<BookmarkEntry> {
        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;
        let item = data
            .bookmarks
            .iter_mut()
            .find(|b| b.id == bookmark_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Bookmark not found: {bookmark_id}"),
                )
            })?;
        item.description = description.trim().to_string();
        let updated = item.clone();
        self.save_locked(&data)?;
        Ok(updated)
    }

    /// Lists bookmarks belonging to `file_path` (normalized with `/` separators), sorted in
    /// standard display order.
    pub fn list_bookmarks_for_file(&self, file_path: &str) -> DcResult<Vec<BookmarkEntry>> {
        let normalized = normalize_bookmark_path(file_path)?;
        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;
        data.bookmarks
            .retain(|b| paths_equal(&b.file_path, &normalized));
        sort_bookmarks(&mut data.bookmarks);
        Ok(data.bookmarks)
    }

    /// Atomically batch-updates persisted 1-based line numbers for bookmarks in `file_path`.
    /// Unknown bookmark IDs or IDs belonging to other files are ignored. Returns `Ok(true)` if
    /// at least one bookmark line changed and was persisted to disk.
    pub fn update_lines_for_file(
        &self,
        file_path: &str,
        updates: &[(String, usize)],
    ) -> DcResult<bool> {
        if updates.is_empty() {
            return Ok(false);
        }
        let normalized = normalize_bookmark_path(file_path)?;
        for (_, line) in updates {
            if *line == 0 {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Bookmark line number must be >= 1",
                ));
            }
        }

        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;
        let mut changed = false;

        for (id, new_line) in updates {
            if let Some(entry) = data
                .bookmarks
                .iter_mut()
                .find(|b| b.id == *id && paths_equal(&b.file_path, &normalized))
                && entry.line != *new_line
            {
                entry.line = *new_line;
                changed = true;
            }
        }

        if changed {
            sort_bookmarks(&mut data.bookmarks);
            self.save_locked(&data)?;
        }
        Ok(changed)
    }

    /// Removes a bookmark by id. Returns `true` if a bookmark was removed.
    pub fn remove_bookmark(&self, bookmark_id: &str) -> DcResult<bool> {
        let _guard = self.acquire_lock()?;
        let mut data = self.load_locked()?;
        let before = data.bookmarks.len();
        data.bookmarks.retain(|b| b.id != bookmark_id);
        let removed = data.bookmarks.len() < before;
        if removed {
            self.save_locked(&data)?;
        }
        Ok(removed)
    }

    fn acquire_lock(&self) -> DcResult<std::sync::MutexGuard<'_, ()>> {
        self.lock
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "Bookmark store lock was poisoned"))
    }

    fn load_locked(&self) -> DcResult<BookmarkStoreFile> {
        Ok(read_json_optional::<BookmarkStoreFile>(&self.file_path())?.unwrap_or_default())
    }

    fn save_locked(&self, data: &BookmarkStoreFile) -> DcResult<()> {
        atomic_write_json(&self.file_path(), data)
    }
}

fn validate_mnemonic(ch: char) -> DcResult<char> {
    let upper = ch.to_ascii_uppercase();
    if upper.is_ascii_digit() || upper.is_ascii_uppercase() {
        Ok(upper)
    } else {
        Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Bookmark mnemonic must be 0-9 or A-Z, got '{ch}'"),
        ))
    }
}

fn normalize_bookmark_path(path: &str) -> DcResult<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Bookmark file path must not be empty",
        ));
    }
    Ok(trimmed.replace('\\', "/"))
}

fn paths_equal(a: &str, b: &str) -> bool {
    let na = a.replace('\\', "/");
    let nb = b.replace('\\', "/");
    if cfg!(windows) {
        na.eq_ignore_ascii_case(&nb)
    } else {
        na == nb
    }
}

fn sort_bookmarks(entries: &mut [BookmarkEntry]) {
    entries.sort_by(|a, b| match (a.mnemonic, b.mnemonic) {
        (Some(ma), Some(mb)) => ma.cmp(&mb),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a
            .file_path
            .cmp(&b.file_path)
            .then_with(|| a.line.cmp(&b.line)),
    });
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
    use tempfile::TempDir;

    #[test]
    fn toggles_persists_and_removes_bookmarks() {
        let dir = TempDir::new().expect("temp dir");
        let store = BookmarkStore::new(dir.path());

        let created = store
            .toggle_bookmark("src/app.ts", 42, Some("Entry point".to_string()))
            .expect("create bookmark")
            .expect("should create");
        assert_eq!(created.file_path, "src/app.ts");
        assert_eq!(created.line, 42);
        assert_eq!(created.description, "Entry point");
        assert_eq!(created.mnemonic, None);
        assert!(store.file_path().exists());

        // Reload from disk using a fresh store instance.
        let reloaded = BookmarkStore::new(dir.path());
        let list = reloaded.list_bookmarks().expect("list reloaded");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, created.id);

        // Toggling same (file, line) removes the bookmark.
        let toggled_off = reloaded
            .toggle_bookmark("src/app.ts", 42, None)
            .expect("toggle off");
        assert!(toggled_off.is_none());
        assert!(reloaded.list_bookmarks().expect("list empty").is_empty());
    }

    #[test]
    fn manages_unique_mnemonics_and_validates_characters() {
        let dir = TempDir::new().expect("temp dir");
        let store = BookmarkStore::new(dir.path());

        let bm1 = store
            .toggle_bookmark("src/a.ts", 10, Some("Alpha".to_string()))
            .expect("bm1")
            .expect("created");
        let bm2 = store
            .toggle_bookmark("src/b.ts", 20, Some("Beta".to_string()))
            .expect("bm2")
            .expect("created");

        // Lowercase mnemonic normalizes to uppercase.
        let updated1 = store.set_mnemonic(&bm1.id, Some('a')).expect("set A");
        assert_eq!(updated1.mnemonic, Some('A'));

        // Reassigning 'A' to bm2 clears it from bm1.
        let updated2 = store.set_mnemonic(&bm2.id, Some('A')).expect("reassign A");
        assert_eq!(updated2.mnemonic, Some('A'));

        let found = store
            .find_by_mnemonic('a')
            .expect("find A")
            .expect("should find bm2");
        assert_eq!(found.id, bm2.id);

        let all = store.list_bookmarks().expect("list all");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, bm2.id); // Mnemonic bookmark sorted first
        assert_eq!(all[1].id, bm1.id);
        assert_eq!(all[1].mnemonic, None);

        // Invalid mnemonic rejected.
        let err = store
            .set_mnemonic(&bm1.id, Some('#'))
            .expect_err("invalid mnemonic");
        assert_eq!(err.code, DcErrorCode::InvalidInput);

        // Removing bookmark works.
        assert!(store.remove_bookmark(&bm1.id).expect("remove bm1"));
        assert!(
            !store
                .remove_bookmark("non-existent")
                .expect("remove missing")
        );
    }

    #[test]
    fn upserts_mnemonic_bookmark_atomically_and_updates_description() {
        let dir = TempDir::new().expect("temp dir");
        let store = BookmarkStore::new(dir.path());

        // Upserting on a line without a bookmark creates it with the normalized mnemonic.
        let created = store
            .upsert_mnemonic_bookmark("src\\main.rs", 15, '3', Some(" Main entry ".to_string()))
            .expect("upsert 3");
        assert_eq!(created.file_path, "src/main.rs");
        assert_eq!(created.line, 15);
        assert_eq!(created.mnemonic, Some('3'));
        assert_eq!(created.description, "Main entry");

        // Upserting on an existing anonymous bookmark preserves its id and description.
        let anon = store
            .toggle_bookmark("src/lib.rs", 40, Some("Keep desc".to_string()))
            .expect("toggle anon")
            .expect("created anon");
        let promoted = store
            .upsert_mnemonic_bookmark("src/lib.rs", 40, 'b', Some("Ignored".to_string()))
            .expect("promote b");
        assert_eq!(promoted.id, anon.id);
        assert_eq!(promoted.mnemonic, Some('B'));
        assert_eq!(promoted.description, "Keep desc");

        // Reassigning '3' to another file/line clears '3' from the previous bookmark.
        let moved = store
            .upsert_mnemonic_bookmark("src/other.rs", 8, '3', None)
            .expect("move 3");
        assert_eq!(moved.mnemonic, Some('3'));
        let list = store.list_bookmarks().expect("list all");
        assert_eq!(list.len(), 3);
        let old = list.iter().find(|b| b.id == created.id).expect("old entry");
        assert_eq!(old.mnemonic, None);
        assert_eq!(
            store
                .find_by_mnemonic('3')
                .expect("find 3")
                .map(|entry| entry.id),
            Some(moved.id.clone())
        );

        // Updating description persists trimmed text and rejects unknown ids.
        let renamed = store
            .update_description(&moved.id, "  Important handler  ".to_string())
            .expect("update description");
        assert_eq!(renamed.description, "Important handler");
        let err = store
            .update_description("missing-id", "x".to_string())
            .expect_err("missing id");
        assert_eq!(err.code, DcErrorCode::NotFound);

        // Invalid line / mnemonic rejected.
        assert_eq!(
            store
                .upsert_mnemonic_bookmark("src/a.rs", 0, '1', None)
                .expect_err("line 0")
                .code,
            DcErrorCode::InvalidInput
        );
        assert_eq!(
            store
                .upsert_mnemonic_bookmark("src/a.rs", 1, '!', None)
                .expect_err("invalid char")
                .code,
            DcErrorCode::InvalidInput
        );
    }

    #[test]
    fn batch_updates_bookmark_lines_for_file_atomically() {
        let dir = TempDir::new().expect("temp dir");
        let store = BookmarkStore::new(dir.path());

        let bm1 = store
            .upsert_mnemonic_bookmark("src/app.ts", 10, '1', Some("Top".to_string()))
            .expect("bm1");
        let bm2 = store
            .toggle_bookmark("src/app.ts", 20, Some("Mid".to_string()))
            .expect("bm2")
            .expect("created");
        let other = store
            .toggle_bookmark("src/other.ts", 5, None)
            .expect("other")
            .expect("created");

        let for_app = store
            .list_bookmarks_for_file("src\\app.ts")
            .expect("list for app");
        assert_eq!(for_app.len(), 2);

        // No-op when lines already match.
        assert!(
            !store
                .update_lines_for_file("src/app.ts", &[(bm1.id.clone(), 10), (bm2.id.clone(), 20)])
                .expect("noop update")
        );

        // Shifts lines for src/app.ts only; ignores other file's bookmark id.
        assert!(
            store
                .update_lines_for_file(
                    "src/app.ts",
                    &[
                        (bm1.id.clone(), 14),
                        (bm2.id.clone(), 24),
                        (other.id.clone(), 99),
                        ("unknown-id".to_string(), 3),
                    ],
                )
                .expect("update lines")
        );

        let all = store.list_bookmarks().expect("list all");
        assert_eq!(
            all.iter().find(|b| b.id == bm1.id).map(|b| b.line),
            Some(14)
        );
        assert_eq!(
            all.iter().find(|b| b.id == bm2.id).map(|b| b.line),
            Some(24)
        );
        assert_eq!(
            all.iter().find(|b| b.id == other.id).map(|b| b.line),
            Some(5)
        );

        // Line 0 rejected.
        assert_eq!(
            store
                .update_lines_for_file("src/app.ts", &[(bm1.id.clone(), 0)])
                .expect_err("line 0")
                .code,
            DcErrorCode::InvalidInput
        );
    }
}
