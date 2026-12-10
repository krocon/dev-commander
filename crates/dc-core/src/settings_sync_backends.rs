//! Folder/Cloud-Drive and hardened Git repository backends for Settings Sync,
//! including 3-way hash conflict detection, symlink-escape prevention, bounded reads,
//! and Diff/Merge conflict resolution.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::resolve_confined_path;
use crate::settings_sync::{
    MAX_IMPORT_BYTES, SETTINGS_SYNC_BASE_FILE, SETTINGS_SYNC_GIT_DIR, SYNC_PROFILE_FILE_NAME,
    SettingsSyncConfig, SyncBackendMode, SyncConflictPayload, SyncConflictResolution,
    SyncOutcomeStatus, SyncProfileBundle, SyncRunOutcome, apply_sync_profile_bundle,
    build_sync_profile_bundle, canonical_bundle_hash, diff_bundle_sections,
    load_settings_sync_config, now_ms, parse_and_sanitize_incoming_bundle,
    save_settings_sync_config, serialize_verified_bundle, validate_sync_git_branch,
    validate_sync_git_remote_with_config,
};
use crate::settings_sync_secrets::{
    assert_no_secrets_in_serialized_json, atomic_write_no_symlink, read_regular_file_bounded,
    validate_sync_target_path,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn load_base_snapshot(config_dir: &Path) -> DcResult<Option<(SyncProfileBundle, String)>> {
    let path = config_dir.join(SETTINGS_SYNC_BASE_FILE);
    let Some(raw) = (match std::fs::symlink_metadata(&path) {
        Ok(_) => Some(read_regular_file_bounded(&path, MAX_IMPORT_BYTES)?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(DcError::from_io(err, &path)),
    }) else {
        return Ok(None);
    };
    let (bundle, _) = parse_and_sanitize_incoming_bundle(&raw)?;
    Ok(Some((bundle, raw)))
}

fn save_base_snapshot(config_dir: &Path, json: &str) -> DcResult<()> {
    atomic_write_no_symlink(&config_dir.join(SETTINGS_SYNC_BASE_FILE), json.as_bytes())
}

fn hardened_git_command(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "protocol.ext.allow=never"])
        .args(["-c", "core.symlinks=false"])
        .args(["-c", "core.fsmonitor=false"])
        .args(["-c", "submodule.recurse=false"]);
    cmd
}

fn run_git_checked(cwd: &Path, args: &[&str]) -> DcResult<String> {
    let output = hardened_git_command(cwd)
        .args(args)
        .output()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to run git {:?}: {err}", args.first().unwrap_or(&"")),
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let verb = args.first().copied().unwrap_or("command");
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("git {verb} failed: {stderr}"),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn is_missing_remote_branch_stderr(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("couldn't find remote ref")
        || lower.contains("could not find remote ref")
        || lower.contains("remote ref does not exist")
        || lower.contains("no such ref was fetched")
}

fn ensure_sync_git_clone(config_dir: &Path, remote_url: &str, branch: &str) -> DcResult<PathBuf> {
    let clone_dir = config_dir.join(SETTINGS_SYNC_GIT_DIR);
    if let Ok(meta) = std::fs::symlink_metadata(&clone_dir)
        && meta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to use symlinked Settings Sync Git clone directory.",
            &clone_dir,
        ));
    }
    let git_meta_dir = clone_dir.join(".git");
    if let Ok(gmeta) = std::fs::symlink_metadata(&git_meta_dir)
        && gmeta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to use symlinked .git metadata directory inside Settings Sync clone.",
            &git_meta_dir,
        ));
    }
    if !git_meta_dir.exists() {
        if clone_dir.exists() {
            let _ = std::fs::remove_dir_all(&clone_dir);
        }
        std::fs::create_dir_all(&clone_dir).map_err(|err| DcError::from_io(err, &clone_dir))?;
        run_git_checked(&clone_dir, &["init", "-b", branch])?;
        run_git_checked(&clone_dir, &["config", "user.name", "Dev Commander Sync"])?;
        run_git_checked(
            &clone_dir,
            &["config", "user.email", "sync@dev-commander.local"],
        )?;
        run_git_checked(&clone_dir, &["config", "core.symlinks", "false"])?;
        run_git_checked(&clone_dir, &["remote", "add", "origin", "--", remote_url])?;
    } else {
        run_git_checked(&clone_dir, &["config", "core.symlinks", "false"])?;
        run_git_checked(
            &clone_dir,
            &["remote", "set-url", "origin", "--", remote_url],
        )?;
    }

    let fetch = hardened_git_command(&clone_dir)
        .args(["fetch", "origin", "--", branch])
        .output()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("git fetch failed: {err}")))?;
    if fetch.status.success() {
        run_git_checked(&clone_dir, &["checkout", "-B", branch, "FETCH_HEAD"])?;
    } else {
        let stderr = String::from_utf8_lossy(&fetch.stderr).trim().to_string();
        if is_missing_remote_branch_stderr(&stderr) {
            run_git_checked(&clone_dir, &["checkout", "-B", branch])?;
        } else {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("git fetch failed: {stderr}"),
            ));
        }
    }
    Ok(clone_dir)
}

/// Checks whether the Git index or working tree stores `SYNC_PROFILE_FILE_NAME` as a symlink
/// (mode `120000` in Git index even when `core.symlinks=false`, OR an OS symlink in the worktree).
fn reject_git_profile_symlink(clone_dir: &Path) -> DcResult<()> {
    let target_file = clone_dir.join(SYNC_PROFILE_FILE_NAME);
    if let Ok(meta) = std::fs::symlink_metadata(&target_file)
        && meta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read or write symlink profile inside Git sync repository.",
            &target_file,
        ));
    }
    let ls = hardened_git_command(clone_dir)
        .args(["ls-files", "--stage", "--", SYNC_PROFILE_FILE_NAME])
        .output()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("git ls-files failed: {err}")))?;
    if !ls.status.success() {
        let stderr = String::from_utf8_lossy(&ls.stderr).trim().to_string();
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("git ls-files failed while verifying sync profile mode: {stderr}"),
        ));
    }
    let stdout = String::from_utf8_lossy(&ls.stdout);
    for line in stdout.lines() {
        if line.trim_start().starts_with("120000 ") {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing Git sync profile stored as a Git symlink (mode 120000).",
                &target_file,
            ));
        }
    }
    Ok(())
}

fn push_git_sync_profile(clone_dir: &Path, branch: &str, profile_json: &str) -> DcResult<()> {
    assert_no_secrets_in_serialized_json(profile_json)?;
    reject_git_profile_symlink(clone_dir)?;
    let target_file = clone_dir.join(SYNC_PROFILE_FILE_NAME);
    atomic_write_no_symlink(&target_file, profile_json.as_bytes())?;
    run_git_checked(clone_dir, &["add", "--", SYNC_PROFILE_FILE_NAME])?;
    let diff = hardened_git_command(clone_dir)
        .args(["diff", "--cached", "--quiet", "--", SYNC_PROFILE_FILE_NAME])
        .status()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("git diff failed: {err}")))?;
    if !diff.success() {
        run_git_checked(
            clone_dir,
            &[
                "commit",
                "-m",
                "chore(sync): update Dev Commander settings profile",
            ],
        )?;
    }
    run_git_checked(
        clone_dir,
        &["push", "origin", "--", &format!("HEAD:refs/heads/{branch}")],
    )?;
    Ok(())
}

fn read_remote_profile_for_config(
    config_dir: &Path,
    config: &SettingsSyncConfig,
) -> DcResult<(Option<String>, String, Option<PathBuf>)> {
    match config.mode {
        SyncBackendMode::Disabled => Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.syncDisabled",
            BTreeMap::new(),
            "Settings sync is disabled. Choose Folder or Git sync first.",
        )),
        SyncBackendMode::Folder => {
            let folder = config.folder_path.as_deref().ok_or_else(|| {
                DcError::localized(
                    DcErrorCode::InvalidInput,
                    "errors.syncFolderRequired",
                    BTreeMap::new(),
                    "Sync folder path is missing.",
                )
            })?;
            let root = PathBuf::from(folder);
            validate_sync_target_path(&root, Some(config_dir), false)?;
            std::fs::create_dir_all(&root).map_err(|err| DcError::from_io(err, &root))?;
            let direct_target = root.join(SYNC_PROFILE_FILE_NAME);
            if let Ok(meta) = std::fs::symlink_metadata(&direct_target)
                && meta.file_type().is_symlink()
            {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing to read symlink profile in sync folder.",
                    &direct_target,
                ));
            }
            let confined = resolve_confined_path(&root, Path::new(SYNC_PROFILE_FILE_NAME))?;
            let content = match std::fs::symlink_metadata(&confined) {
                Ok(_) => Some(read_regular_file_bounded(&confined, MAX_IMPORT_BYTES)?),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(err) => return Err(DcError::from_io(err, &confined)),
            };
            Ok((content, confined.to_string_lossy().into_owned(), None))
        }
        SyncBackendMode::Git => {
            let remote_url = validate_sync_git_remote_with_config(
                config.git_repo_url.as_deref().unwrap_or(""),
                Some(config_dir),
            )?;
            let branch = validate_sync_git_branch(&config.git_branch)?;
            let clone_dir = ensure_sync_git_clone(config_dir, &remote_url, &branch)?;
            reject_git_profile_symlink(&clone_dir)?;
            let file_path = clone_dir.join(SYNC_PROFILE_FILE_NAME);
            let content = match std::fs::symlink_metadata(&file_path) {
                Ok(_) => Some(read_regular_file_bounded(&file_path, MAX_IMPORT_BYTES)?),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(err) => return Err(DcError::from_io(err, &file_path)),
            };
            Ok((
                content,
                format!("git:{remote_url}@{branch}/{SYNC_PROFILE_FILE_NAME}"),
                Some(clone_dir),
            ))
        }
    }
}

fn write_remote_profile(
    config_dir: &Path,
    config: &SettingsSyncConfig,
    git_clone_dir: Option<&Path>,
    profile_json: &str,
) -> DcResult<()> {
    assert_no_secrets_in_serialized_json(profile_json)?;
    match config.mode {
        SyncBackendMode::Disabled => Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Settings sync is disabled.",
        )),
        SyncBackendMode::Folder => {
            let folder = config.folder_path.as_deref().unwrap_or("");
            let root = PathBuf::from(folder);
            validate_sync_target_path(&root, Some(config_dir), false)?;
            std::fs::create_dir_all(&root).map_err(|err| DcError::from_io(err, &root))?;
            let direct_target = root.join(SYNC_PROFILE_FILE_NAME);
            if let Ok(meta) = std::fs::symlink_metadata(&direct_target)
                && meta.file_type().is_symlink()
            {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing to write to symlink profile in sync folder.",
                    &direct_target,
                ));
            }
            let confined = resolve_confined_path(&root, Path::new(SYNC_PROFILE_FILE_NAME))?;
            atomic_write_no_symlink(&confined, profile_json.as_bytes())
        }
        SyncBackendMode::Git => {
            let clone_dir = git_clone_dir.ok_or_else(|| {
                DcError::new(DcErrorCode::Internal, "Missing managed Git sync checkout.")
            })?;
            let branch = validate_sync_git_branch(&config.git_branch)?;
            push_git_sync_profile(clone_dir, &branch, profile_json)
        }
    }
}

/// Runs a full Folder or Git settings sync cycle with 3-way conflict detection.
pub fn sync_settings_now(config_dir: &Path) -> DcResult<SyncRunOutcome> {
    let mut config = load_settings_sync_config(config_dir)?;
    let (local_bundle, mut local_audit) =
        build_sync_profile_bundle(config_dir, config.device_label.as_deref())?;
    let local_json = serialize_verified_bundle(&local_bundle, &mut local_audit)?;
    let local_hash = canonical_bundle_hash(&local_bundle)?;

    let (remote_raw, remote_label, git_clone_dir) =
        read_remote_profile_for_config(config_dir, &config)?;

    let Some(remote_text) = remote_raw else {
        write_remote_profile(config_dir, &config, git_clone_dir.as_deref(), &local_json)?;
        save_base_snapshot(config_dir, &local_json)?;
        config.last_sync_at_ms = Some(now_ms());
        config.last_sync_hash = Some(local_hash);
        let saved_cfg = save_settings_sync_config(config_dir, config)?;
        return Ok(SyncRunOutcome {
            status: SyncOutcomeStatus::Pushed,
            message_key: "settingsSync.status.pushed".to_string(),
            changed_sections: vec!["all".to_string()],
            secret_audit: local_audit,
            conflict: None,
            config: saved_cfg,
        });
    };

    let (remote_bundle, mut remote_clean_audit) = parse_and_sanitize_incoming_bundle(&remote_text)?;
    let remote_clean_json = serialize_verified_bundle(&remote_bundle, &mut remote_clean_audit)?;
    let remote_hash = canonical_bundle_hash(&remote_bundle)?;

    if local_hash == remote_hash {
        save_base_snapshot(config_dir, &local_json)?;
        config.last_sync_at_ms = Some(now_ms());
        config.last_sync_hash = Some(local_hash);
        let saved_cfg = save_settings_sync_config(config_dir, config)?;
        return Ok(SyncRunOutcome {
            status: SyncOutcomeStatus::UpToDate,
            message_key: "settingsSync.status.upToDate".to_string(),
            changed_sections: Vec::new(),
            secret_audit: local_audit,
            conflict: None,
            config: saved_cfg,
        });
    }

    let base_entry = load_base_snapshot(config_dir)?;
    let base_hash = match &base_entry {
        Some((b, _)) => Some(canonical_bundle_hash(b)?),
        None => config.last_sync_hash.clone(),
    };
    let changed_sections = diff_bundle_sections(&local_bundle, &remote_bundle);

    if base_hash.as_deref() == Some(remote_hash.as_str()) {
        write_remote_profile(config_dir, &config, git_clone_dir.as_deref(), &local_json)?;
        save_base_snapshot(config_dir, &local_json)?;
        config.last_sync_at_ms = Some(now_ms());
        config.last_sync_hash = Some(local_hash);
        let saved_cfg = save_settings_sync_config(config_dir, config)?;
        return Ok(SyncRunOutcome {
            status: SyncOutcomeStatus::Pushed,
            message_key: "settingsSync.status.pushed".to_string(),
            changed_sections,
            secret_audit: local_audit,
            conflict: None,
            config: saved_cfg,
        });
    }

    if base_hash.as_deref() == Some(local_hash.as_str()) {
        let applied = apply_sync_profile_bundle(config_dir, &remote_bundle)?;
        save_base_snapshot(config_dir, &remote_clean_json)?;
        config.last_sync_at_ms = Some(now_ms());
        config.last_sync_hash = Some(remote_hash);
        let saved_cfg = save_settings_sync_config(config_dir, config)?;
        return Ok(SyncRunOutcome {
            status: SyncOutcomeStatus::Pulled,
            message_key: "settingsSync.status.pulled".to_string(),
            changed_sections: applied,
            secret_audit: remote_clean_audit,
            conflict: None,
            config: saved_cfg,
        });
    }

    Ok(SyncRunOutcome {
        status: SyncOutcomeStatus::Conflict,
        message_key: "settingsSync.status.conflict".to_string(),
        changed_sections: changed_sections.clone(),
        secret_audit: local_audit,
        conflict: Some(SyncConflictPayload {
            local_json,
            remote_json: remote_clean_json,
            base_json: base_entry.map(|(_, raw)| raw),
            changed_sections,
            remote_label,
        }),
        config,
    })
}

/// Resolves a Settings Sync conflict by keeping Local, pulling Remote, or applying Merged JSON.
pub fn resolve_sync_conflict(
    config_dir: &Path,
    resolution: SyncConflictResolution,
    merged_json: Option<&str>,
) -> DcResult<SyncRunOutcome> {
    let mut config = load_settings_sync_config(config_dir)?;
    let (remote_raw, _, git_clone_dir) = read_remote_profile_for_config(config_dir, &config)?;

    match resolution {
        SyncConflictResolution::UseLocal => {
            let (local_bundle, mut audit) =
                build_sync_profile_bundle(config_dir, config.device_label.as_deref())?;
            let local_json = serialize_verified_bundle(&local_bundle, &mut audit)?;
            let local_hash = canonical_bundle_hash(&local_bundle)?;
            write_remote_profile(config_dir, &config, git_clone_dir.as_deref(), &local_json)?;
            save_base_snapshot(config_dir, &local_json)?;
            config.last_sync_at_ms = Some(now_ms());
            config.last_sync_hash = Some(local_hash);
            let saved = save_settings_sync_config(config_dir, config)?;
            Ok(SyncRunOutcome {
                status: SyncOutcomeStatus::Pushed,
                message_key: "settingsSync.status.resolvedLocal".to_string(),
                changed_sections: vec!["all".to_string()],
                secret_audit: audit,
                conflict: None,
                config: saved,
            })
        }
        SyncConflictResolution::UseRemote => {
            let remote_text = remote_raw.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    "Remote sync profile no longer exists.",
                )
            })?;
            let (remote_bundle, mut audit) = parse_and_sanitize_incoming_bundle(&remote_text)?;
            let clean_json = serialize_verified_bundle(&remote_bundle, &mut audit)?;
            let applied = apply_sync_profile_bundle(config_dir, &remote_bundle)?;
            let remote_hash = canonical_bundle_hash(&remote_bundle)?;
            save_base_snapshot(config_dir, &clean_json)?;
            config.last_sync_at_ms = Some(now_ms());
            config.last_sync_hash = Some(remote_hash);
            let saved = save_settings_sync_config(config_dir, config)?;
            Ok(SyncRunOutcome {
                status: SyncOutcomeStatus::Pulled,
                message_key: "settingsSync.status.resolvedRemote".to_string(),
                changed_sections: applied,
                secret_audit: audit,
                conflict: None,
                config: saved,
            })
        }
        SyncConflictResolution::UseMerged => {
            let raw = merged_json.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Merged JSON payload is required for UseMerged conflict resolution.",
                )
            })?;
            let (merged_bundle, mut audit) = parse_and_sanitize_incoming_bundle(raw)?;
            let clean_json = serialize_verified_bundle(&merged_bundle, &mut audit)?;
            let applied = apply_sync_profile_bundle(config_dir, &merged_bundle)?;
            let merged_hash = canonical_bundle_hash(&merged_bundle)?;
            write_remote_profile(config_dir, &config, git_clone_dir.as_deref(), &clean_json)?;
            save_base_snapshot(config_dir, &clean_json)?;
            config.last_sync_at_ms = Some(now_ms());
            config.last_sync_hash = Some(merged_hash);
            let saved = save_settings_sync_config(config_dir, config)?;
            Ok(SyncRunOutcome {
                status: SyncOutcomeStatus::Pushed,
                message_key: "settingsSync.status.resolvedMerged".to_string(),
                changed_sections: applied,
                secret_audit: audit,
                conflict: None,
                config: saved,
            })
        }
    }
}
