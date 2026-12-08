use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{
    atomic_write_bytes, atomic_write_json, read_json_optional, resolve_confined_relative_path,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const RECOVERY_DIR_NAME: &str = "recovery";
const BUFFERS_DIR_NAME: &str = "buffers";
const SESSION_LOCK_FILE_NAME: &str = "session.lock";
const BACKUPS_DIR_NAME: &str = "backups";
const BACKUP_MANIFEST_FILE_NAME: &str = "manifest.json";

static BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Hot-Exit persistence policy for unsaved editor buffers across IDE restarts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotExitMode {
    #[default]
    OnExit,
    OnExitAndWindowClose,
    Off,
}

/// Snapshot of a single unsaved or untitled editor buffer stored in the recovery journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryBufferEntry {
    pub buffer_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub file_path: Option<String>,
    pub title: String,
    #[serde(default)]
    pub is_untitled: bool,
    pub content: String,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default)]
    pub cursor_line: usize,
    #[serde(default)]
    pub cursor_col: usize,
    #[serde(default)]
    pub saved_at_ms: u64,
    #[serde(default)]
    pub content_sha256: String,
}

/// Session lock state persisted while a workspace window is running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverySessionState {
    pub workspace_hash: String,
    pub workspace_root: String,
    pub pid: u32,
    pub started_at_ms: u64,
    pub clean_shutdown: bool,
    pub hot_exit_mode: HotExitMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_buffer_id: Option<String>,
    #[serde(default)]
    pub open_tabs: Vec<String>,
}

/// Metadata manifest for a rolling IDE configuration backup generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BackupGenerationEntry {
    pub id: String,
    pub created_at_ms: u64,
    pub label: String,
    pub files: Vec<String>,
    pub total_bytes: u64,
    pub backup_dir: String,
}

/// Write-ahead crash recovery journal and rolling config backup manager.
///
/// Manages recovery state under `config_dir/recovery/<workspace_hash>/` and config backups under
/// `config_dir/backups/`.
pub struct RecoveryJournal {
    config_dir: PathBuf,
    workspace_root: String,
    workspace_hash: String,
    recovery_dir: PathBuf,
}

impl RecoveryJournal {
    /// Creates a new recovery journal bound to `config_dir` and `workspace_root`.
    pub fn new(config_dir: &Path, workspace_root: &Path) -> Self {
        let normalized_root = workspace_root
            .to_string_lossy()
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/");
        let workspace_hash = short_sha256_hex(normalized_root.as_bytes(), 16);
        let recovery_dir = config_dir.join(RECOVERY_DIR_NAME).join(&workspace_hash);

        Self {
            config_dir: config_dir.to_path_buf(),
            workspace_root: normalized_root,
            workspace_hash,
            recovery_dir,
        }
    }

    pub fn workspace_hash(&self) -> &str {
        &self.workspace_hash
    }

    pub fn recovery_dir(&self) -> &Path {
        &self.recovery_dir
    }

    /// Acquires `session.lock` for the active workspace, marking the session active (`clean_shutdown = false`).
    pub fn acquire_session_lock(
        &self,
        hot_exit_mode: HotExitMode,
    ) -> DcResult<RecoverySessionState> {
        let state = RecoverySessionState {
            workspace_hash: self.workspace_hash.clone(),
            workspace_root: self.workspace_root.clone(),
            pid: std::process::id(),
            started_at_ms: current_epoch_ms(),
            clean_shutdown: false,
            hot_exit_mode,
            active_buffer_id: None,
            open_tabs: Vec::new(),
        };
        atomic_write_json(&self.session_lock_path(), &state)?;
        Ok(state)
    }

    /// Releases `session.lock` on a clean IDE exit.
    pub fn release_session_lock(&self) -> DcResult<()> {
        let lock_path = self.session_lock_path();
        if lock_path.is_file() {
            std::fs::remove_file(&lock_path).map_err(|err| DcError::from_io(err, &lock_path))?;
        }
        Ok(())
    }

    /// Detects whether a previous session ended unexpectedly (stale `session.lock` with
    /// `clean_shutdown == false` whose owning PID is no longer alive, preventing multi-window false alarms).
    pub fn detect_unclean_shutdown(&self) -> DcResult<Option<RecoverySessionState>> {
        let lock_path = self.session_lock_path();
        match read_json_optional::<RecoverySessionState>(&lock_path)? {
            Some(state) if !state.clean_shutdown => {
                // Only report a crash if the lock belongs to a dead process (not another live IDE window).
                if state.pid != 0 && state.pid != std::process::id() && is_process_alive(state.pid)
                {
                    return Ok(None);
                }
                Ok(Some(state))
            }
            _ => Ok(None),
        }
    }

    /// Lists recoverable dirty buffers AND reports any corrupted snapshot files quarantined/skipped.
    pub fn list_recoverable_buffers_checked(
        &self,
    ) -> DcResult<(Vec<RecoveryBufferEntry>, Vec<String>)> {
        let buffers_dir = self.buffers_dir();
        if !buffers_dir.is_dir() {
            return Ok((Vec::new(), Vec::new()));
        }

        let mut entries = Vec::new();
        let mut corrupt_files = Vec::new();
        let iter =
            std::fs::read_dir(&buffers_dir).map_err(|err| DcError::from_io(err, &buffers_dir))?;
        for item in iter {
            let entry = item.map_err(|err| DcError::from_io(err, &buffers_dir))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            match read_json_optional::<RecoveryBufferEntry>(&path) {
                Ok(Some(buf)) => entries.push(buf),
                Ok(None) => {}
                Err(err) => {
                    corrupt_files.push(format!(
                        "{}: {}",
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("unknown"),
                        err.message
                    ));
                }
            }
        }

        entries.sort_by(|a, b| {
            b.saved_at_ms
                .cmp(&a.saved_at_ms)
                .then_with(|| a.buffer_id.cmp(&b.buffer_id))
        });
        Ok((entries, corrupt_files))
    }

    /// Atomically persists an unsaved or untitled editor buffer snapshot into the recovery journal.
    pub fn save_dirty_buffer(
        &self,
        mut entry: RecoveryBufferEntry,
    ) -> DcResult<RecoveryBufferEntry> {
        let safe_id = sanitize_identifier(&entry.buffer_id)?;
        if entry.encoding.trim().is_empty() {
            entry.encoding = default_encoding();
        }
        if entry.saved_at_ms == 0 {
            entry.saved_at_ms = current_epoch_ms();
        }
        entry.content_sha256 = sha256_hex(entry.content.as_bytes());

        let path = self.buffer_path(&safe_id);
        atomic_write_json(&path, &entry)?;
        Ok(entry)
    }

    /// Lists all recoverable dirty buffers for this workspace, sorted newest-first.
    pub fn list_recoverable_buffers(&self) -> DcResult<Vec<RecoveryBufferEntry>> {
        let (entries, _) = self.list_recoverable_buffers_checked()?;
        Ok(entries)
    }

    /// Discards either a single buffered recovery entry (`Some(buffer_id)`) or all recovery entries
    /// and the stale session lock (`None`). Returns the number of discarded buffer files.
    pub fn discard_recovery(&self, buffer_id: Option<&str>) -> DcResult<usize> {
        if let Some(id) = buffer_id {
            let safe_id = sanitize_identifier(id)?;
            let path = self.buffer_path(&safe_id);
            if path.is_file() {
                std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
                return Ok(1);
            }
            return Ok(0);
        }

        let mut removed = 0;
        let buffers_dir = self.buffers_dir();
        if buffers_dir.is_dir() {
            let iter = std::fs::read_dir(&buffers_dir)
                .map_err(|err| DcError::from_io(err, &buffers_dir))?;
            for item in iter {
                let entry = item.map_err(|err| DcError::from_io(err, &buffers_dir))?;
                let path = entry.path();
                if path.is_file() {
                    std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
                    removed += 1;
                }
            }
        }

        self.release_session_lock()?;
        Ok(removed)
    }

    /// Creates a rolling backup of top-level JSON configuration files in `config_dir` and prunes
    /// oldest backup generations beyond `max_generations`.
    pub fn create_config_backup(
        &self,
        label: &str,
        max_generations: usize,
    ) -> DcResult<BackupGenerationEntry> {
        let created_at_ms = current_epoch_ms();
        let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("backup-{created_at_ms}-{seq:04}");
        let backups_root = self.backups_dir();
        let gen_dir = backups_root.join(&id);
        std::fs::create_dir_all(&gen_dir).map_err(|err| DcError::from_io(err, &gen_dir))?;

        let mut files = Vec::new();
        let mut total_bytes: u64 = 0;

        if self.config_dir.is_dir() {
            let iter = std::fs::read_dir(&self.config_dir)
                .map_err(|err| DcError::from_io(err, &self.config_dir))?;
            for item in iter {
                let entry = item.map_err(|err| DcError::from_io(err, &self.config_dir))?;
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if file_name.starts_with('.') {
                    continue;
                }
                let bytes = std::fs::read(&path).map_err(|err| DcError::from_io(err, &path))?;
                total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                atomic_write_bytes(&gen_dir.join(file_name), &bytes)?;
                files.push(file_name.to_string());
            }
        }

        files.sort();
        let clean_label = if label.trim().is_empty() {
            "Automatic Backup".to_string()
        } else {
            label.trim().to_string()
        };

        let manifest = BackupGenerationEntry {
            id,
            created_at_ms,
            label: clean_label,
            files,
            total_bytes,
            backup_dir: gen_dir.to_string_lossy().into_owned(),
        };
        atomic_write_json(&gen_dir.join(BACKUP_MANIFEST_FILE_NAME), &manifest)?;

        self.prune_config_backups(max_generations.max(1))?;
        Ok(manifest)
    }

    /// Lists all config backup generations under `config_dir/backups/`, sorted newest-first.
    pub fn list_config_backups(&self) -> DcResult<Vec<BackupGenerationEntry>> {
        let backups_root = self.backups_dir();
        if !backups_root.is_dir() {
            return Ok(Vec::new());
        }

        let mut backups = Vec::new();
        let iter =
            std::fs::read_dir(&backups_root).map_err(|err| DcError::from_io(err, &backups_root))?;
        for item in iter {
            let entry = item.map_err(|err| DcError::from_io(err, &backups_root))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let manifest_path = path.join(BACKUP_MANIFEST_FILE_NAME);
            if let Ok(Some(manifest)) = read_json_optional::<BackupGenerationEntry>(&manifest_path)
            {
                backups.push(manifest);
            }
        }

        backups.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(backups)
    }

    /// Restores every backed-up configuration file from `backup_id` atomically into `config_dir`.
    pub fn restore_config_backup(&self, backup_id: &str) -> DcResult<BackupGenerationEntry> {
        let safe_id = sanitize_identifier(backup_id)?;
        let gen_dir = self.backups_dir().join(&safe_id);
        let manifest_path = gen_dir.join(BACKUP_MANIFEST_FILE_NAME);
        let manifest =
            read_json_optional::<BackupGenerationEntry>(&manifest_path)?.ok_or_else(|| {
                DcError::with_path(
                    DcErrorCode::NotFound,
                    format!("Config backup not found: {backup_id}"),
                    &manifest_path,
                )
            })?;

        for file_name in &manifest.files {
            if file_name.contains(['/', '\\']) || file_name == ".." || file_name == "." {
                return Err(DcError::new(
                    DcErrorCode::InvalidPath,
                    format!("Invalid file name in backup manifest: {file_name}"),
                ));
            }
            let src = gen_dir.join(file_name);
            if !src.is_file() {
                continue;
            }
            let bytes = std::fs::read(&src).map_err(|err| DcError::from_io(err, &src))?;
            atomic_write_bytes(&self.config_dir.join(file_name), &bytes)?;
        }

        Ok(manifest)
    }

    fn prune_config_backups(&self, max_generations: usize) -> DcResult<()> {
        let backups = self.list_config_backups()?;
        let backups_root = self.backups_dir();
        for obsolete in backups.into_iter().skip(max_generations) {
            let Ok(safe_id) = sanitize_identifier(&obsolete.id) else {
                continue;
            };
            if safe_id != obsolete.id {
                continue;
            }
            let Ok(dir) = resolve_confined_relative_path(&backups_root, Path::new(&safe_id)) else {
                continue;
            };
            if let Ok(meta) = std::fs::symlink_metadata(&dir)
                && meta.file_type().is_dir()
            {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
        Ok(())
    }

    fn session_lock_path(&self) -> PathBuf {
        self.recovery_dir.join(SESSION_LOCK_FILE_NAME)
    }

    fn buffers_dir(&self) -> PathBuf {
        self.recovery_dir.join(BUFFERS_DIR_NAME)
    }

    fn buffer_path(&self, safe_id: &str) -> PathBuf {
        self.buffers_dir().join(format!("{safe_id}.json"))
    }

    fn backups_dir(&self) -> PathBuf {
        self.config_dir.join(BACKUPS_DIR_NAME)
    }
}

fn default_encoding() -> String {
    "UTF-8".to_string()
}

fn sanitize_identifier(raw: &str) -> DcResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Recovery identifier must not be empty",
        ));
    }
    if trimmed.contains("..") || trimmed.contains(['/', '\\']) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Recovery identifier must not contain path separators or traversal",
        ));
    }
    let clean: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean == "." {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Recovery identifier is invalid",
        ));
    }
    Ok(clean)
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

fn short_sha256_hex(bytes: &[u8], len: usize) -> String {
    let full = sha256_hex(bytes);
    full.chars().take(len).collect()
}

/// Returns `true` if a process with `pid` is currently alive on the host OS.
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        // `pid_t` is signed: larger values cannot be real PIDs, and procps `kill` wraps
        // `u32::MAX` to `-1` ("every process"), which would falsely report alive.
        if i32::try_from(pid).is_err() {
            return false;
        }
        // On Unix, `kill -0 <pid>` probes process existence without sending a signal.
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(windows)]
    {
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .output()
            .is_ok_and(|out| {
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
            })
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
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
    fn detects_crash_recovers_dirty_and_untitled_buffers_and_cleans_up() {
        let config_dir = TempDir::new().expect("config dir");
        let workspace = TempDir::new().expect("workspace dir");

        let journal = RecoveryJournal::new(config_dir.path(), workspace.path());
        assert!(
            journal
                .detect_unclean_shutdown()
                .expect("no crash yet")
                .is_none()
        );

        let lock = journal
            .acquire_session_lock(HotExitMode::OnExit)
            .expect("acquire lock");
        assert!(!lock.clean_shutdown);
        assert_eq!(lock.hot_exit_mode, HotExitMode::OnExit);

        let saved_dirty = journal
            .save_dirty_buffer(RecoveryBufferEntry {
                buffer_id: "buf-1".to_string(),
                file_path: Some("src/app.ts".to_string()),
                title: "app.ts".to_string(),
                is_untitled: false,
                content: "export const recovered = true;\n".to_string(),
                encoding: "UTF-8".to_string(),
                cursor_line: 1,
                cursor_col: 12,
                saved_at_ms: 1_000,
                content_sha256: String::new(),
            })
            .expect("save dirty buffer");
        assert_eq!(saved_dirty.content_sha256.len(), 64);

        journal
            .save_dirty_buffer(RecoveryBufferEntry {
                buffer_id: "untitled-1".to_string(),
                file_path: None,
                title: "Untitled-1".to_string(),
                is_untitled: true,
                content: "scratch notes before crash".to_string(),
                encoding: "UTF-8".to_string(),
                cursor_line: 0,
                cursor_col: 5,
                saved_at_ms: 2_000,
                content_sha256: String::new(),
            })
            .expect("save untitled buffer");

        // Simulate restart after crash (session lock was never released).
        let restarted = RecoveryJournal::new(config_dir.path(), workspace.path());
        let unclean = restarted
            .detect_unclean_shutdown()
            .expect("detect unclean")
            .expect("unclean session present");
        assert_eq!(unclean.workspace_hash, lock.workspace_hash);

        let recoverable = restarted
            .list_recoverable_buffers()
            .expect("list recoverable");
        assert_eq!(recoverable.len(), 2);
        assert_eq!(recoverable[0].buffer_id, "untitled-1");
        assert!(recoverable[0].is_untitled);
        assert_eq!(recoverable[1].buffer_id, "buf-1");
        assert_eq!(recoverable[1].content, "export const recovered = true;\n");

        // Discard single entry.
        assert_eq!(
            restarted
                .discard_recovery(Some("buf-1"))
                .expect("discard one"),
            1
        );
        assert_eq!(
            restarted
                .list_recoverable_buffers()
                .expect("remaining")
                .len(),
            1
        );

        // Discard all and verify clean state.
        assert_eq!(restarted.discard_recovery(None).expect("discard all"), 1);
        assert!(
            restarted
                .list_recoverable_buffers()
                .expect("empty")
                .is_empty()
        );
        assert!(
            restarted
                .detect_unclean_shutdown()
                .expect("clean after discard")
                .is_none()
        );

        // Clean session acquire + release leaves no crash marker.
        restarted
            .acquire_session_lock(HotExitMode::OnExitAndWindowClose)
            .expect("re-acquire");
        restarted.release_session_lock().expect("release lock");
        assert!(
            restarted
                .detect_unclean_shutdown()
                .expect("clean shutdown")
                .is_none()
        );
    }

    #[test]
    fn creates_prunes_and_restores_rolling_config_backups() {
        let config_dir = TempDir::new().expect("config dir");
        let workspace = TempDir::new().expect("workspace dir");
        let journal = RecoveryJournal::new(config_dir.path(), workspace.path());

        let settings_path = config_dir.path().join("settings.json");
        fs::write(&settings_path, r#"{"version":1}"#).expect("write v1");
        let b1 = journal.create_config_backup("v1", 2).expect("backup v1");
        assert_eq!(b1.files, vec!["settings.json"]);

        fs::write(&settings_path, r#"{"version":2}"#).expect("write v2");
        let b2 = journal.create_config_backup("v2", 2).expect("backup v2");

        fs::write(&settings_path, r#"{"version":3}"#).expect("write v3");
        let b3 = journal.create_config_backup("v3", 2).expect("backup v3");

        // Only 2 newest generations must survive pruning.
        let backups = journal.list_config_backups().expect("list backups");
        assert_eq!(backups.len(), 2);
        assert_eq!(backups[0].id, b3.id);
        assert_eq!(backups[1].id, b2.id);
        assert!(!backups.iter().any(|b| b.id == b1.id));

        // Corrupt current settings and restore generation v2.
        fs::write(&settings_path, r#"{"version":999}"#).expect("overwrite settings");
        let restored = journal.restore_config_backup(&b2.id).expect("restore v2");
        assert_eq!(restored.label, "v2");
        assert_eq!(
            fs::read_to_string(&settings_path).expect("read restored settings"),
            r#"{"version":2}"#
        );
    }

    #[test]
    fn rejects_path_traversal_in_recovery_and_backup_identifiers() {
        let config_dir = TempDir::new().expect("config dir");
        let workspace = TempDir::new().expect("workspace dir");
        let journal = RecoveryJournal::new(config_dir.path(), workspace.path());

        let bad_buf = RecoveryBufferEntry {
            buffer_id: "../escape".to_string(),
            file_path: None,
            title: "bad".to_string(),
            is_untitled: true,
            content: "x".to_string(),
            encoding: "UTF-8".to_string(),
            cursor_line: 0,
            cursor_col: 0,
            saved_at_ms: 1,
            content_sha256: String::new(),
        };
        assert_eq!(
            journal.save_dirty_buffer(bad_buf).expect_err("escape").code,
            DcErrorCode::InvalidPath
        );
        assert_eq!(
            journal
                .restore_config_backup("../other")
                .expect_err("escape backup")
                .code,
            DcErrorCode::InvalidPath
        );
    }
}
