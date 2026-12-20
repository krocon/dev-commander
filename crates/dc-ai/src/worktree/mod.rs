//! Git worktree isolation, stash-copy protection, confined ignored-file copying,
//! sandboxed worktree setup, base-commit review diffing, hunk/file accept-reject,
//! unmerged-commit deletion guard, and Merge/Rebase/Cherry-Pick integration (`crates/dc-ai`).

mod review;

pub use review::{
    apply_accepted_markers_to_review_diff, apply_session_review_decision,
    compute_session_review_diff, integrate_session_branch,
};

use crate::agent::AiFilePatch;
use crate::sandbox::{SandboxPolicy, detect_sandbox_status, execute_in_sandbox};
use crate::sessions::{GateCheckResult, SessionGateKind, SessionGateStatus};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, resolve_confined_path};
use dc_git::GitRepo;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) const MAX_REVIEW_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_GATE_OUTPUT_CHARS: usize = 8_000;

/// Isolation mode chosen when launching an agent session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SessionIsolationMode {
    Workspace,
    #[default]
    Worktree,
}

/// How uncommitted user changes in the main workspace are treated when creating a worktree.
///
/// Uncommitted user changes are NEVER silently copied: callers explicitly select
/// `CleanHead` (default) or `StashCopy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum WorktreeBasePolicy {
    #[default]
    CleanHead,
    StashCopy,
}

/// Git integration strategy for bringing a worktree session's changes back into the working branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SessionIntegrationStrategy {
    #[default]
    Merge,
    Rebase,
    CherryPick,
}

/// Outcome of provisioning a session's isolated Git worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeProvisionOutcome {
    pub worktree_path: String,
    pub branch_name: String,
    pub base_commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_branch: Option<String>,
    pub stash_copied: bool,
    pub copied_ignored_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub setup_output: Option<String>,
}

/// Structured outcome of deleting (or inspecting) a session worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDeletionReport {
    pub removed: bool,
    pub requires_force: bool,
    pub unmerged_commits: usize,
    pub dirty_files: usize,
    pub branch_deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub worktree_path: Option<String>,
    pub message: String,
}

/// Full review diff of a session's working tree against its `base_commit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionReviewDiff {
    pub session_id: String,
    pub effective_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch_name: Option<String>,
    pub files: Vec<AiFilePatch>,
    pub total_additions: usize,
    pub total_deletions: usize,
    #[serde(default)]
    pub accepted_files: Vec<String>,
    #[serde(default)]
    pub accepted_hunks: Vec<String>,
    #[serde(default)]
    pub accepted_hunk_count: usize,
    #[serde(default)]
    pub total_hunk_count: usize,
}

/// Outcome of integrating a session branch via Merge, Rebase, or Cherry-Pick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionIntegrationResult {
    pub integrated: bool,
    pub strategy: SessionIntegrationStrategy,
    pub has_conflicts: bool,
    pub conflicting_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub conflict_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub commit_hash: Option<String>,
    pub output: String,
}

/// Sanitizes a session title + short session ID into a valid `agent/<slug>` Git branch name.
pub fn build_agent_branch_name(title: &str, session_id: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 28 {
            break;
        }
    }
    let trimmed_slug = slug.trim_matches('-');
    let id_suffix: String = session_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let suffix = if id_suffix.is_empty() {
        "session".to_string()
    } else {
        id_suffix
    };
    if trimmed_slug.is_empty() {
        format!("agent/{suffix}")
    } else {
        format!("agent/{trimmed_slug}-{suffix}")
    }
}

/// Computes a short deterministic hex hash for a repository root path.
pub fn repo_worktree_hash(workspace_root: &Path) -> String {
    let canonical =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let normalized = canonical.to_string_lossy().replace('\\', "/");
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Validates and resolves the target worktree directory for `session_id`.
///
/// Guarantees:
/// - No `..` traversal components.
/// - Always strictly OUTSIDE `workspace_root` (prevents nested Git repos).
/// - Never targets filesystem roots (`/` or drive root).
pub fn resolve_worktree_path(
    config_dir: &Path,
    custom_base_dir: Option<&str>,
    workspace_root: &Path,
    session_id: &str,
) -> DcResult<PathBuf> {
    crate::agent_session::validate_session_id(session_id)?;

    let base_dir = match custom_base_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let p = PathBuf::from(raw);
            if !p.is_absolute() {
                return Err(DcError::new(
                    DcErrorCode::InvalidPath,
                    "Custom worktree base directory must be an absolute path",
                ));
            }
            if p.components().any(|c| matches!(c, Component::ParentDir)) {
                return Err(DcError::new(
                    DcErrorCode::InvalidPath,
                    "Custom worktree base directory must not contain '..' traversal segments",
                ));
            }
            if p.parent().is_none() {
                return Err(DcError::new(
                    DcErrorCode::InvalidPath,
                    "Custom worktree base directory must not be a filesystem root",
                ));
            }
            p
        }
        None => config_dir.join("worktrees"),
    };

    let ws_canon =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let repo_dir = base_dir.join(repo_worktree_hash(&ws_canon));
    let target = repo_dir.join(session_id);

    // Ensure target is strictly outside `workspace_root` (canonicalizing deepest existing
    // ancestor so macOS `/var` -> `/private/var` and non-existent subdirectories match reliably).
    let base_check = canonicalize_with_ancestor_walk(&base_dir);
    if base_check.parent().is_none() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Custom worktree base directory must not resolve to a filesystem root",
        ));
    }
    let target_check = canonicalize_with_ancestor_walk(&target);
    if base_check.starts_with(&ws_canon)
        || target_check.starts_with(&ws_canon)
        || base_dir.starts_with(workspace_root)
        || target.starts_with(workspace_root)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Worktree directory must be outside the repository workspace root",
        ));
    }

    Ok(target)
}

fn canonicalize_with_ancestor_walk(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut cur = path;
    loop {
        if let Ok(canon) = dc_core::canonicalize(cur) {
            let mut out = canon;
            for part in missing.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (cur.file_name(), cur.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_os_string());
                cur = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Validates that a relative path in `copy_ignored_files` is strictly relative and traversal-free.
fn validate_relative_copy_entry(raw: &str) -> DcResult<PathBuf> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Copy entry must not be empty",
        ));
    }
    let path = PathBuf::from(&trimmed);
    if path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Copy entry `{raw}` must be a relative path inside the workspace"),
        ));
    }
    Ok(path)
}

/// Copies a single relative file (or directory tree, without following symlinks into cycles
/// or escaping confinement) from `source_root` to `dest_root` strictly via `resolve_confined_path`.
fn copy_confined_entry(source_root: &Path, dest_root: &Path, rel: &Path) -> DcResult<bool> {
    let raw_src = source_root.join(rel);
    // Inspect symlink metadata first so broken or escaping symlinks are caught cleanly.
    let Ok(raw_meta) = fs::symlink_metadata(&raw_src) else {
        return Ok(false);
    };
    let confined_src = resolve_confined_path(source_root, rel)?;
    if raw_meta.file_type().is_symlink() {
        // Symlink target passed confinement check; only copy regular files, never recurse symlinks.
        let target_meta =
            fs::metadata(&confined_src).map_err(|err| DcError::from_io(err, &confined_src))?;
        if target_meta.is_file() {
            let confined_dest = resolve_confined_path(dest_root, rel)?;
            let bytes =
                fs::read(&confined_src).map_err(|err| DcError::from_io(err, &confined_src))?;
            atomic_write_bytes(&confined_dest, &bytes)?;
            return Ok(true);
        }
        return Ok(false);
    }

    if raw_meta.is_file() {
        let confined_dest = resolve_confined_path(dest_root, rel)?;
        let bytes = fs::read(&confined_src).map_err(|err| DcError::from_io(err, &confined_src))?;
        atomic_write_bytes(&confined_dest, &bytes)?;
        return Ok(true);
    }

    if raw_meta.is_dir() {
        let mut copied_any = false;
        let mut visited_dirs = std::collections::HashSet::new();
        if let Ok(canon) = dc_core::canonicalize(&confined_src) {
            visited_dirs.insert(canon);
        }
        let mut stack = vec![rel.to_path_buf()];
        while let Some(cur_rel) = stack.pop() {
            let cur_src = resolve_confined_path(source_root, &cur_rel)?;
            let entries = fs::read_dir(&cur_src).map_err(|err| DcError::from_io(err, &cur_src))?;
            for entry_res in entries {
                let entry = entry_res.map_err(|err| DcError::from_io(err, &cur_src))?;
                let child_rel = cur_rel.join(entry.file_name());
                let raw_child = source_root.join(&child_rel);
                let child_link_meta = fs::symlink_metadata(&raw_child)
                    .map_err(|err| DcError::from_io(err, &raw_child))?;
                // Never follow directory symlinks inside copied subtrees (prevents symlink cycles).
                if child_link_meta.file_type().is_symlink() {
                    let child_src = resolve_confined_path(source_root, &child_rel)?;
                    let target_meta = fs::metadata(&child_src)
                        .map_err(|err| DcError::from_io(err, &child_src))?;
                    if target_meta.is_file() {
                        let child_dest = resolve_confined_path(dest_root, &child_rel)?;
                        let bytes = fs::read(&child_src)
                            .map_err(|err| DcError::from_io(err, &child_src))?;
                        atomic_write_bytes(&child_dest, &bytes)?;
                        copied_any = true;
                    }
                    continue;
                }
                let child_src = resolve_confined_path(source_root, &child_rel)?;
                if child_link_meta.is_dir() {
                    if let Ok(canon) = dc_core::canonicalize(&child_src)
                        && !visited_dirs.insert(canon)
                    {
                        continue;
                    }
                    stack.push(child_rel);
                } else if child_link_meta.is_file() {
                    let child_dest = resolve_confined_path(dest_root, &child_rel)?;
                    let bytes =
                        fs::read(&child_src).map_err(|err| DcError::from_io(err, &child_src))?;
                    atomic_write_bytes(&child_dest, &bytes)?;
                    copied_any = true;
                }
            }
        }
        return Ok(copied_any);
    }

    Ok(false)
}

/// Provisions an isolated Git worktree for an agent session.
///
/// - Anchors branch `agent/<slug>` on current `HEAD` (`base_commit`).
/// - Leaves user uncommitted changes untouched in `workspace_root` in BOTH modes:
///   - `CleanHead`: worktree starts strictly at clean `HEAD`.
///   - `StashCopy`: creates a dangling stash snapshot via `git stash create` (zero mutation
///     to user's working tree/index/stash stack), applies its binary diff in the new worktree,
///     and copies untracked non-ignored files confined via `resolve_confined_path`.
/// - Copies configured ignored files (`copy_ignored_files`, e.g. `.env`) via `resolve_confined_path`.
pub fn prepare_session_worktree(
    config_dir: &Path,
    custom_base_dir: Option<&str>,
    workspace_root: &Path,
    session_id: &str,
    title: &str,
    base_policy: WorktreeBasePolicy,
    copy_ignored_files: &[String],
) -> DcResult<WorktreeProvisionOutcome> {
    let repo = GitRepo::new(workspace_root);
    let base_commit = repo.head_commit()?;
    let base_branch = repo.current_branch()?;
    let branch_name = build_agent_branch_name(title, session_id);
    let worktree_path =
        resolve_worktree_path(config_dir, custom_base_dir, workspace_root, session_id)?;

    if let Some(parent) = worktree_path.parent() {
        fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }

    repo.add_worktree_from_rev(&worktree_path, &branch_name, &base_commit)?;

    let mut stash_copied = false;
    if base_policy == WorktreeBasePolicy::StashCopy {
        let wt_repo = GitRepo::new(&worktree_path);
        if let Some(stash_oid) = repo.create_stash_snapshot()? {
            let patch = repo.diff_binary_between_revs(&base_commit, &stash_oid)?;
            if !patch.trim().is_empty() {
                wt_repo.apply_patch(&patch, false)?;
                stash_copied = true;
            }
        }
        for rel_str in repo.list_untracked_files()? {
            if let Ok(rel_path) = validate_relative_copy_entry(&rel_str)
                && copy_confined_entry(workspace_root, &worktree_path, &rel_path)?
            {
                stash_copied = true;
            }
        }
    }

    let mut copied_ignored = Vec::new();
    for entry in copy_ignored_files {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rel = validate_relative_copy_entry(trimmed)?;
        if copy_confined_entry(workspace_root, &worktree_path, &rel)? {
            copied_ignored.push(trimmed.replace('\\', "/"));
        }
    }

    Ok(WorktreeProvisionOutcome {
        worktree_path: worktree_path.to_string_lossy().into_owned(),
        branch_name,
        base_commit,
        base_branch,
        stash_copied,
        copied_ignored_files: copied_ignored,
        setup_output: None,
    })
}

/// Runs a shell command strictly inside the OS Sandbox (`execute_in_sandbox`) with
/// `writable_root = worktree_path` (network disabled). Used for worktree setup commands
/// and Lint / Build / custom Test pre-integration gates.
pub async fn run_sandboxed_shell_command(
    worktree_path: &Path,
    command_str: &str,
    timeout: Duration,
) -> DcResult<crate::sandbox::SandboxExecutionOutput> {
    let trimmed = command_str.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Command must not be empty",
        ));
    }
    let status = detect_sandbox_status();
    if !status.available {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Refusing to run command `{trimmed}` without an active OS sandbox ({})",
                status.detail
            ),
        ));
    }

    let (program, args) = shell_invocation(trimmed);
    let policy = SandboxPolicy::new(worktree_path, timeout);
    execute_in_sandbox(&policy, &program, &args)
        .await
        .map_err(|msg| DcError::with_path(DcErrorCode::Internal, msg, worktree_path))
}

#[cfg(unix)]
fn shell_invocation(command_str: &str) -> (String, Vec<String>) {
    (
        "/bin/sh".to_string(),
        vec!["-c".to_string(), command_str.to_string()],
    )
}

#[cfg(windows)]
fn shell_invocation(command_str: &str) -> (String, Vec<String>) {
    (
        "cmd.exe".to_string(),
        vec!["/C".to_string(), command_str.to_string()],
    )
}

/// Runs a worktree setup command (e.g. `pnpm install`) inside the OS sandbox.
pub async fn run_worktree_setup_command(
    worktree_path: &Path,
    setup_command: &str,
    timeout: Duration,
) -> DcResult<String> {
    let out = run_sandboxed_shell_command(worktree_path, setup_command, timeout).await?;
    let combined = combine_output(&out.stdout, &out.stderr);
    if out.exit_code != 0 {
        return Err(DcError::with_path(
            DcErrorCode::Internal,
            format!(
                "Worktree setup command exited with code {}: {}",
                out.exit_code,
                truncate_tail(&combined, 1200)
            ),
            worktree_path,
        ));
    }
    Ok(truncate_tail(&combined, 2400))
}

/// Executes a Lint, Build, or custom Test gate strictly inside the OS sandbox.
pub async fn run_sandboxed_gate(
    kind: SessionGateKind,
    effective_root: &Path,
    command_str: &str,
    timeout: Duration,
) -> GateCheckResult {
    let started = Instant::now();
    let now_ms = now_epoch_ms();
    match run_sandboxed_shell_command(effective_root, command_str, timeout).await {
        Ok(out) => {
            let duration_ms = started.elapsed().as_millis() as u64;
            let combined = combine_output(&out.stdout, &out.stderr);
            let passed = out.exit_code == 0;
            GateCheckResult {
                status: if passed {
                    SessionGateStatus::Passed
                } else {
                    SessionGateStatus::Failed
                },
                duration_ms,
                summary: if passed {
                    format!("Passed (`{command_str}`)")
                } else {
                    format!("Failed with exit code {} (`{command_str}`)", out.exit_code)
                },
                output_tail: truncate_tail(&combined, MAX_GATE_OUTPUT_CHARS),
                ran_at_ms: Some(now_ms),
                ..GateCheckResult::pending(kind, true)
            }
        }
        Err(err) => GateCheckResult {
            status: SessionGateStatus::Failed,
            duration_ms: started.elapsed().as_millis() as u64,
            summary: err.message.clone(),
            output_tail: err.message,
            ran_at_ms: Some(now_ms),
            ..GateCheckResult::pending(kind, true)
        },
    }
}

/// Inspects unmerged commits and uncommitted dirty files for a session worktree.
///
/// Fails closed: if Git cannot inspect the branch or worktree status, returns an error so
/// non-forced worktree deletion can never silently discard unverified changes.
pub fn inspect_worktree_unmerged(
    workspace_root: &Path,
    worktree_path: &Path,
    branch_name: Option<&str>,
    base_ref: Option<&str>,
) -> DcResult<(usize, usize)> {
    let main_repo = GitRepo::new(workspace_root);
    let target_ref = match base_ref.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => r.to_string(),
        None => main_repo
            .current_branch()?
            .unwrap_or_else(|| "HEAD".to_string()),
    };

    let unmerged_commits =
        if let Some(branch) = branch_name.map(str::trim).filter(|s| !s.is_empty()) {
            main_repo.count_unmerged_commits(branch, &target_ref)?
        } else {
            0
        };

    let dirty_files = if worktree_path.is_dir() {
        GitRepo::new(worktree_path).status()?.files.len()
    } else {
        0
    };

    Ok((unmerged_commits, dirty_files))
}

/// Removes a session worktree (and optionally its branch) with strict backend protection
/// against losing unmerged commits or uncommitted edits unless `force == true`.
pub fn remove_session_worktree(
    workspace_root: &Path,
    worktree_path: &Path,
    branch_name: Option<&str>,
    base_ref: Option<&str>,
    delete_branch: bool,
    force: bool,
) -> DcResult<WorktreeDeletionReport> {
    let (unmerged_commits, dirty_files) = match inspect_worktree_unmerged(
        workspace_root,
        worktree_path,
        branch_name,
        base_ref,
    ) {
        Ok(counts) => counts,
        Err(err) if !force => {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                format!(
                    "Worktree deletion blocked (fail-closed: could not verify unmerged commits/status: {err}). Confirm with force=true to delete."
                ),
                worktree_path,
            ));
        }
        Err(_) => (0, 0),
    };

    if (unmerged_commits > 0 || dirty_files > 0) && !force {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!(
                "Worktree deletion blocked: {unmerged_commits} unmerged commit(s) and {dirty_files} uncommitted file(s) exist. Confirm with force=true to delete."
            ),
            worktree_path,
        ));
    }

    let main_repo = GitRepo::new(workspace_root);
    if worktree_path.exists() {
        main_repo.remove_worktree(worktree_path, force || dirty_files > 0)?;
    }
    let _ = main_repo.prune_worktrees();

    let mut branch_deleted = false;
    if delete_branch
        && let Some(branch) = branch_name.map(str::trim).filter(|s| !s.is_empty())
        && main_repo
            .delete_branch(branch, force || unmerged_commits > 0)
            .is_ok()
    {
        branch_deleted = true;
    }

    Ok(WorktreeDeletionReport {
        removed: true,
        requires_force: false,
        unmerged_commits,
        dirty_files,
        branch_deleted,
        worktree_path: Some(worktree_path.to_string_lossy().into_owned()),
        message: format!(
            "Removed worktree (unmerged commits discarded: {unmerged_commits}, dirty files discarded: {dirty_files})"
        ),
    })
}

pub(super) fn combine_output(stdout: &str, stderr: &str) -> String {
    match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => stdout.trim().to_string(),
        (true, false) => stderr.trim().to_string(),
        (false, false) => format!("{}\n{}", stdout.trim(), stderr.trim()),
    }
}

pub(super) fn truncate_tail(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let skip = total - max_chars;
    let tail: String = text.chars().skip(skip).collect();
    format!("...[truncated]...\n{tail}")
}

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
