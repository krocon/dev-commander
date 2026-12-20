use super::{
    MAX_REVIEW_FILE_BYTES, SessionIntegrationResult, SessionIntegrationStrategy, SessionReviewDiff,
};
use crate::agent::{AiChangeSet, AiFilePatch, PatchReviewStatus};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, resolve_confined_path};
use dc_git::GitRepo;
use std::fs;
use std::path::Path;

/// Computes the complete file-by-file and hunk-by-hunk review diff of `effective_root`
/// against `base_commit`, combining Git changes (committed + uncommitted + untracked)
/// with any unapplied staged patches in `pending_change_set`.
pub fn compute_session_review_diff(
    session_id: &str,
    effective_root: &Path,
    base_commit: Option<&str>,
    branch_name: Option<&str>,
    pending_change_set: Option<&AiChangeSet>,
) -> DcResult<SessionReviewDiff> {
    let mut patches_by_path: std::collections::BTreeMap<String, AiFilePatch> =
        std::collections::BTreeMap::new();

    if effective_root.is_dir() {
        let repo = GitRepo::new(effective_root);
        let base_rev = base_commit
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| repo.head_commit().ok());

        if let Some(ref rev) = base_rev
            && let Ok(changed_paths) = repo.list_changed_paths_against_rev(rev)
        {
            for rel_path in changed_paths {
                let original = repo.file_content_at_revision(rev, &rel_path).ok();
                let existed_before = original.is_some();
                let original_text = original.unwrap_or_default();

                let proposed_text =
                    match resolve_confined_path(effective_root, Path::new(&rel_path)) {
                        Ok(abs) if abs.is_file() => {
                            let too_large = fs::metadata(&abs)
                                .map(|m| m.len() > MAX_REVIEW_FILE_BYTES)
                                .unwrap_or(false);
                            if too_large {
                                "[File exceeds 2 MiB review preview limit]".to_string()
                            } else {
                                fs::read_to_string(&abs)
                                    .unwrap_or_else(|_| "[Binary or non-UTF-8 file]".to_string())
                            }
                        }
                        _ => String::new(),
                    };

                if original_text == proposed_text {
                    continue;
                }
                let mut patch =
                    AiFilePatch::from_contents(&rel_path, &original_text, &proposed_text);
                assign_deterministic_hunk_ids(&mut patch);
                patch.pre_applied_on_disk = true;
                patch.existed_before = Some(existed_before);
                patches_by_path.insert(rel_path, patch);
            }
        }
    }

    // Overlay any staged (unapplied) Built-in change set files.
    if let Some(cs) = pending_change_set {
        for file_patch in &cs.files {
            patches_by_path
                .entry(file_patch.file_path.clone())
                .or_insert_with(|| file_patch.clone());
        }
    }

    let files: Vec<AiFilePatch> = patches_by_path.into_values().collect();
    let total_additions = files.iter().map(|f| f.added_lines).sum();
    let total_deletions = files.iter().map(|f| f.removed_lines).sum();
    let total_hunk_count = files.iter().map(|f| f.hunks.len()).sum();

    Ok(SessionReviewDiff {
        session_id: session_id.to_string(),
        effective_root: effective_root.to_string_lossy().into_owned(),
        base_commit: base_commit.map(ToOwned::to_owned),
        branch_name: branch_name.map(ToOwned::to_owned),
        files,
        total_additions,
        total_deletions,
        accepted_files: Vec::new(),
        accepted_hunks: Vec::new(),
        accepted_hunk_count: 0,
        total_hunk_count,
    })
}

/// Applies persisted file-/hunk-level accept markers onto a computed [`SessionReviewDiff`]
/// so the Review UI displays live acceptance progress (e.g. `2/3 hunks accepted`).
pub fn apply_accepted_markers_to_review_diff(
    diff: &mut SessionReviewDiff,
    accepted_files: &[String],
    accepted_hunks: &[String],
) {
    let file_set: std::collections::HashSet<&str> =
        accepted_files.iter().map(String::as_str).collect();
    let hunk_set: std::collections::HashSet<&str> =
        accepted_hunks.iter().map(String::as_str).collect();
    let mut accepted_hunk_count = 0usize;
    let mut total_hunk_count = 0usize;
    let mut active_accepted_files = Vec::new();
    let mut active_accepted_hunks = Vec::new();

    for patch in &mut diff.files {
        let whole_file_accepted = file_set.contains(patch.file_path.as_str());
        let mut all_hunks_accepted = !patch.hunks.is_empty();
        for hunk in &mut patch.hunks {
            total_hunk_count += 1;
            let key = format!("{}::{}", patch.file_path, hunk.id);
            if whole_file_accepted
                || hunk_set.contains(key.as_str())
                || hunk_set.contains(hunk.id.as_str())
            {
                hunk.status = PatchReviewStatus::Accepted;
                accepted_hunk_count += 1;
                active_accepted_hunks.push(key);
            } else {
                all_hunks_accepted = false;
            }
        }
        if whole_file_accepted || (all_hunks_accepted && !patch.hunks.is_empty()) {
            patch.status = PatchReviewStatus::Accepted;
            active_accepted_files.push(patch.file_path.clone());
        }
    }

    diff.accepted_files = active_accepted_files;
    diff.accepted_hunks = active_accepted_hunks;
    diff.accepted_hunk_count = accepted_hunk_count;
    diff.total_hunk_count = total_hunk_count;
}

/// Applies a file-level or hunk-level Accept / Reject decision directly against the session's
/// `effective_root` relative to `base_commit`.
///
/// - Rejecting a hunk re-materializes the file with that hunk reverted to `base_commit`.
/// - Rejecting an entire file restores `base_commit` content (or deletes the file if it was
///   newly created since `base_commit`).
/// - Accepting a file/hunk that is already on disk leaves it intact (or writes `proposed_content`
///   when coming from an unapplied `pending_change_set`).
pub fn apply_session_review_decision(
    effective_root: &Path,
    base_commit: Option<&str>,
    file_path: &str,
    hunk_id: Option<&str>,
    decision: PatchReviewStatus,
    pending_change_set: Option<&mut AiChangeSet>,
) -> DcResult<()> {
    let normalized = file_path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Review file path must not be empty",
        ));
    }
    let confined = resolve_confined_path(effective_root, Path::new(&normalized))?;

    // If the file is an unapplied staged patch in `pending_change_set`, update & materialize it.
    if let Some(cs) = pending_change_set
        && let Some(patch) = cs.files.iter_mut().find(|f| f.file_path == normalized)
        && !patch.pre_applied_on_disk
    {
        if let Some(hid) = hunk_id {
            patch.set_hunk_status(hid, decision);
        } else {
            patch.set_all_status(decision);
        }
        if decision == PatchReviewStatus::Accepted {
            let content = patch.materialize_accepted_content();
            atomic_write_bytes(&confined, content.as_bytes())?;
            patch.pre_applied_on_disk = true;
        }
        return Ok(());
    }

    if decision == PatchReviewStatus::Accepted {
        // Already applied in the worktree against `base_commit`.
        return Ok(());
    }

    // Rejected: revert hunk or entire file back to `base_commit`.
    let repo = GitRepo::new(effective_root);
    let base_rev = base_commit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| repo.head_commit().ok())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Cannot revert review change without a valid base commit",
            )
        })?;

    if let Some(hid) = hunk_id {
        let original_opt = repo.file_content_at_revision(&base_rev, &normalized).ok();
        let existed_before = original_opt.is_some();
        let original_text = original_opt.unwrap_or_default();
        let current_text = if confined.is_file() {
            fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?
        } else {
            String::new()
        };
        let mut patch = AiFilePatch::from_contents(&normalized, &original_text, &current_text);
        assign_deterministic_hunk_ids(&mut patch);
        patch.set_all_status(PatchReviewStatus::Accepted);
        if !patch.set_hunk_status(hid, PatchReviewStatus::Rejected) {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Review hunk `{hid}` not found in `{normalized}`"),
            ));
        }
        let next_content = patch.materialize_accepted_content();
        if !existed_before && next_content.is_empty() {
            if confined.is_file() {
                fs::remove_file(&confined).map_err(|err| DcError::from_io(err, &confined))?;
            }
        } else {
            atomic_write_bytes(&confined, next_content.as_bytes())?;
        }
    } else if let Ok(original_bytes) = repo.file_bytes_at_revision(&base_rev, &normalized) {
        // Restore raw bytes so binary files are never corrupted by lossy UTF-8 conversion.
        atomic_write_bytes(&confined, &original_bytes)?;
    } else if confined.is_file() {
        fs::remove_file(&confined).map_err(|err| DcError::from_io(err, &confined))?;
    }

    Ok(())
}

/// Integrates a session's branch into `workspace_root`'s active working branch using
/// `Merge`, `Rebase`, or `CherryPick`.
///
/// Automatically stages & commits any uncommitted changes in `worktree_path` onto
/// `branch_name` first so no reviewed edits are left behind.
pub fn integrate_session_branch(
    workspace_root: &Path,
    worktree_path: &Path,
    branch_name: &str,
    base_commit: &str,
    strategy: SessionIntegrationStrategy,
    commit_message: Option<&str>,
) -> DcResult<SessionIntegrationResult> {
    let wt_repo = GitRepo::new(worktree_path);
    let auto_msg = commit_message
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("chore(agent): apply changes from {branch_name}"));
    let _ = wt_repo.stage_all_and_commit(&auto_msg)?;

    let main_repo = GitRepo::new(workspace_root);
    let mut conflict_root: Option<String> = None;
    let res = match strategy {
        SessionIntegrationStrategy::Merge => {
            let r = main_repo.merge_branch_with_message(branch_name, commit_message)?;
            if r.has_conflicts {
                conflict_root = Some(workspace_root.to_string_lossy().into_owned());
            }
            r
        }
        SessionIntegrationStrategy::Rebase => {
            // Rebase the agent branch INSIDE its isolated worktree onto the target branch so
            // existing commits on `main` NEVER have their SHAs rewritten and `main` is never
            // left in a detached/conflicted state.
            let target_ref = main_repo
                .current_branch()?
                .unwrap_or(main_repo.head_commit()?);
            let rebase_res = wt_repo.rebase(&target_ref)?;
            if !rebase_res.merged || rebase_res.has_conflicts {
                if rebase_res.has_conflicts {
                    conflict_root = Some(worktree_path.to_string_lossy().into_owned());
                }
                rebase_res
            } else {
                // Fast-forward `main` cleanly onto the rebased agent branch tip.
                let ff_res = main_repo.merge_ff_only(branch_name)?;
                if ff_res.has_conflicts {
                    conflict_root = Some(workspace_root.to_string_lossy().into_owned());
                }
                ff_res
            }
        }
        SessionIntegrationStrategy::CherryPick => {
            let r = main_repo.cherry_pick_range(base_commit, branch_name)?;
            if r.has_conflicts {
                conflict_root = Some(workspace_root.to_string_lossy().into_owned());
            }
            r
        }
    };

    let commit_hash = if res.merged {
        main_repo.head_commit().ok()
    } else {
        None
    };

    Ok(SessionIntegrationResult {
        integrated: res.merged,
        strategy,
        has_conflicts: res.has_conflicts,
        conflicting_files: res.conflicting_files,
        conflict_root,
        commit_hash,
        output: res.output,
    })
}

fn assign_deterministic_hunk_ids(patch: &mut AiFilePatch) {
    for (idx, hunk) in patch.hunks.iter_mut().enumerate() {
        hunk.id = format!("hunk-{idx}-L{}-{}", hunk.old_start, hunk.new_start);
    }
}
