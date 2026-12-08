//! Advanced Git workflows (`crates/dc-git`): hunk/line staging, changelists & shelf,
//! interactive rebase with automatic recovery refs, and Conventional Commits scope suggestion.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, atomic_write_json, read_json_optional,
};
use serde::{Deserialize, Serialize};

pub const CHANGELISTS_FILE_NAME: &str = "changelists.json";
const SHELF_DIR_NAME: &str = "shelf";

static SEQ_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Request describing a unified diff hunk (and optional subset of line indices) to turn into
/// a valid Git patch for staging, unstaging, or reverting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HunkPatchRequest {
    pub file_path: String,
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    /// Raw unified diff hunk body lines prefixed with `' '`, `'+'`, `'-'`, or `'\\'`.
    pub lines: Vec<String>,
    /// Optional 0-based indices into `lines` limiting which `'+'`/`'-'` lines are included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_line_indices: Option<Vec<usize>>,
    /// Set true when building a line-subset patch for `git apply --cached --reverse` (unstaging).
    #[serde(default)]
    pub reverse: bool,
}

/// Named group of uncommitted working-tree files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changelist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub files: Vec<String>,
}

/// Metadata for a shelved unified-diff patch stored outside the Git working tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelvedPatch {
    pub id: String,
    pub name: String,
    pub created_at_ms: u64,
    pub files: Vec<String>,
    pub patch_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_commit: Option<String>,
}

/// Persisted changelists and shelf state for a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangelistState {
    pub active_changelist_id: String,
    pub changelists: Vec<Changelist>,
    pub shelf: Vec<ShelvedPatch>,
}

impl Default for ChangelistState {
    fn default() -> Self {
        Self {
            active_changelist_id: "default".to_string(),
            changelists: vec![Changelist {
                id: "default".to_string(),
                name: "Changes".to_string(),
                comment: String::new(),
                is_default: true,
                files: Vec::new(),
            }],
            shelf: Vec::new(),
        }
    }
}

/// Supported actions in an interactive rebase plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RebaseTodoAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl RebaseTodoAction {
    pub fn as_git_keyword(self) -> &'static str {
        match self {
            Self::Pick => "pick",
            Self::Reword => "reword",
            Self::Edit => "edit",
            Self::Squash => "squash",
            Self::Fixup => "fixup",
            Self::Drop => "drop",
        }
    }
}

/// A single commit entry inside an interactive rebase plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RebasePlanItem {
    pub hash: String,
    pub action: RebaseTodoAction,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_message: Option<String>,
}

/// Outcome of `execute_interactive_rebase`, including the safety recovery ref created beforehand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveRebaseResult {
    pub completed: bool,
    pub has_conflicts: bool,
    #[serde(default)]
    pub paused_for_edit: bool,
    pub recovery_ref: String,
    pub recovery_commit: String,
    pub output: String,
}

// ---------------------------------------------------------------------------
// 1. Hunk & Line-Level Patching
// ---------------------------------------------------------------------------

/// Builds a valid unified-diff patch string for an entire hunk or a selected subset of lines.
pub fn build_hunk_patch(request: &HunkPatchRequest) -> DcResult<String> {
    let clean_path = normalize_repo_rel_path(&request.file_path)?;
    if request.lines.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Hunk patch must contain at least one diff line",
        ));
    }

    let selected: Option<HashSet<usize>> = request
        .selected_line_indices
        .as_ref()
        .map(|indices| indices.iter().copied().collect());

    let mut body_lines: Vec<String> = Vec::with_capacity(request.lines.len());
    let mut old_count = 0usize;
    let mut new_count = 0usize;
    let mut has_changes = false;
    let mut last_kept = false;

    for (idx, line) in request.lines.iter().enumerate() {
        let Some(prefix) = line.chars().next() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Hunk line {idx} is empty; expected ' ', '+', '-', or '\\'"),
            ));
        };

        let is_selected = selected.as_ref().is_none_or(|set| set.contains(&idx));
        match prefix {
            ' ' => {
                body_lines.push(line.clone());
                old_count += 1;
                new_count += 1;
                last_kept = true;
            }
            '+' => {
                if is_selected {
                    body_lines.push(line.clone());
                    new_count += 1;
                    has_changes = true;
                    last_kept = true;
                } else if request.reverse {
                    // Unstaging subset: unselected '+' stays in index -> treat as context.
                    body_lines.push(format!(" {}", &line[1..]));
                    old_count += 1;
                    new_count += 1;
                    last_kept = true;
                } else {
                    // Staging subset: unselected '+' is omitted.
                    last_kept = false;
                }
            }
            '-' => {
                if is_selected {
                    body_lines.push(line.clone());
                    old_count += 1;
                    has_changes = true;
                    last_kept = true;
                } else if request.reverse {
                    // Unstaging subset: unselected '-' remains removed -> omit.
                    last_kept = false;
                } else {
                    // Staging subset: unselected '-' remains in index -> treat as context.
                    body_lines.push(format!(" {}", &line[1..]));
                    old_count += 1;
                    new_count += 1;
                    last_kept = true;
                }
            }
            '\\' => {
                if last_kept {
                    body_lines.push(line.clone());
                }
            }
            other => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid unified diff line prefix '{other}' at line {idx}"),
                ));
            }
        }
    }

    if !has_changes {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Selected hunk lines contain no additions or deletions",
        ));
    }

    let mut patch = String::new();
    patch.push_str(&format!("diff --git a/{clean_path} b/{clean_path}\n"));
    patch.push_str(&format!("--- a/{clean_path}\n"));
    patch.push_str(&format!("+++ b/{clean_path}\n"));
    patch.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        request.old_start, old_count, request.new_start, new_count
    ));
    for line in body_lines {
        patch.push_str(&line);
        patch.push('\n');
    }

    Ok(patch)
}

/// Applies a unified diff patch directly to the Git index (`git apply --cached`).
pub fn stage_hunk_patch(repo: &Path, patch: &str) -> DcResult<()> {
    validate_patch_non_empty(patch)?;
    run_git_with_stdin(repo, &["apply", "--cached", "--unidiff-zero", "-"], patch)?;
    Ok(())
}

/// Reverses a unified diff patch out of the Git index (`git apply --cached --reverse`).
pub fn unstage_hunk_patch(repo: &Path, patch: &str) -> DcResult<()> {
    validate_patch_non_empty(patch)?;
    run_git_with_stdin(
        repo,
        &["apply", "--cached", "--reverse", "--unidiff-zero", "-"],
        patch,
    )?;
    Ok(())
}

/// Reverts a unified diff patch from the working tree (`git apply --reverse`).
pub fn revert_hunk_patch(repo: &Path, patch: &str) -> DcResult<()> {
    validate_patch_non_empty(patch)?;
    run_git_with_stdin(repo, &["apply", "--reverse", "--unidiff-zero", "-"], patch)?;
    Ok(())
}

/// Parses `git diff` unified diff text into structured `HunkPatchRequest` entries.
pub fn parse_unified_diff_hunks(diff_output: &str) -> Vec<HunkPatchRequest> {
    let mut hunks = Vec::new();
    let mut current_file: Option<String> = None;
    let mut active: Option<HunkPatchRequest> = None;

    for line in diff_output.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(hunk) = active.take() {
                hunks.push(hunk);
            }
            current_file = extract_diff_git_path(rest);
            continue;
        }
        if let Some(stripped) = line.strip_prefix("+++ b/") {
            current_file = Some(stripped.to_string());
            continue;
        }
        if line.starts_with("@@ ") {
            if let Some(hunk) = active.take() {
                hunks.push(hunk);
            }
            if let (Some(file_path), Some((old_start, old_count, new_start, new_count))) =
                (current_file.as_ref(), parse_hunk_header_range(line))
            {
                active = Some(HunkPatchRequest {
                    file_path: file_path.clone(),
                    old_start,
                    old_count,
                    new_start,
                    new_count,
                    lines: Vec::new(),
                    selected_line_indices: None,
                    reverse: false,
                });
            }
            continue;
        }

        if let Some(hunk) = active.as_mut()
            && (line.starts_with(' ')
                || line.starts_with('+')
                || line.starts_with('-')
                || line.starts_with('\\'))
        {
            hunk.lines.push(line.to_string());
        }
    }

    if let Some(hunk) = active {
        hunks.push(hunk);
    }
    hunks
}

// ---------------------------------------------------------------------------
// 2. Changelists & Shelf
// ---------------------------------------------------------------------------

/// Loads persisted changelists and shelf metadata from `storage_dir/changelists.json`.
pub fn load_changelist_state(storage_dir: &Path) -> DcResult<ChangelistState> {
    let path = storage_dir.join(CHANGELISTS_FILE_NAME);
    let state = read_json_optional::<ChangelistState>(&path)?.unwrap_or_default();
    Ok(sanitize_changelist_state(state))
}

/// Atomically persists `ChangelistState` into `storage_dir/changelists.json`.
pub fn save_changelist_state(storage_dir: &Path, state: &ChangelistState) -> DcResult<()> {
    let clean = sanitize_changelist_state(state.clone());
    let path = storage_dir.join(CHANGELISTS_FILE_NAME);
    atomic_write_json(&path, &clean)
}

/// Creates a new named changelist inside `state`.
pub fn create_changelist(
    state: &mut ChangelistState,
    name: &str,
    comment: &str,
) -> DcResult<Changelist> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Changelist name must not be empty",
        ));
    }
    if state
        .changelists
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(trimmed))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Changelist already exists: {trimmed}"),
        ));
    }

    let seq = SEQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let id = format!("cl-{}-{seq}", current_epoch_ms());
    let entry = Changelist {
        id,
        name: trimmed.to_string(),
        comment: comment.trim().to_string(),
        is_default: false,
        files: Vec::new(),
    };
    state.changelists.push(entry.clone());
    Ok(entry)
}

/// Assigns `files` exclusively to `changelist_id`, removing them from any other changelist.
pub fn assign_files_to_changelist(
    state: &mut ChangelistState,
    changelist_id: &str,
    files: &[String],
) -> DcResult<()> {
    if !state.changelists.iter().any(|c| c.id == changelist_id) {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("Changelist not found: {changelist_id}"),
        ));
    }

    let normalized: Vec<String> = files
        .iter()
        .map(|f| normalize_repo_rel_path(f))
        .collect::<DcResult<Vec<_>>>()?;
    let move_set: HashSet<&str> = normalized.iter().map(String::as_str).collect();

    for cl in &mut state.changelists {
        cl.files.retain(|f| !move_set.contains(f.as_str()));
        if cl.id == changelist_id {
            for file in &normalized {
                if !cl.files.contains(file) {
                    cl.files.push(file.clone());
                }
            }
            cl.files.sort();
        }
    }

    Ok(())
}

/// Deletes a non-default changelist, moving any assigned files back to the default changelist.
pub fn delete_changelist(state: &mut ChangelistState, changelist_id: &str) -> DcResult<()> {
    let idx = state
        .changelists
        .iter()
        .position(|c| c.id == changelist_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Changelist not found: {changelist_id}"),
            )
        })?;

    if state.changelists[idx].is_default {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Cannot delete the default changelist",
        ));
    }

    let orphaned = state.changelists.remove(idx).files;
    if let Some(default_cl) = state.changelists.iter_mut().find(|c| c.is_default) {
        for file in orphaned {
            if !default_cl.files.contains(&file) {
                default_cl.files.push(file);
            }
        }
        default_cl.files.sort();
    }

    if state.active_changelist_id == changelist_id {
        state.active_changelist_id = state
            .changelists
            .iter()
            .find(|c| c.is_default)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| "default".to_string());
    }

    Ok(())
}

/// Creates a shelved unified-diff patch from uncommitted changes for `files` (or all tracked
/// changes when `files` is empty), persists it under `storage_dir/shelf/`, and optionally reverts
/// those files in the working tree.
pub fn shelve_changes(
    repo: &Path,
    storage_dir: &Path,
    name: &str,
    files: &[String],
    revert_working_tree: bool,
) -> DcResult<ShelvedPatch> {
    let label = name.trim();
    if label.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Shelf patch name must not be empty",
        ));
    }

    let clean_files: Vec<String> = files
        .iter()
        .map(|f| normalize_repo_rel_path(f))
        .collect::<DcResult<Vec<_>>>()?;

    let base_commit = run_git_capture(repo, &["rev-parse", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut diff_args: Vec<String> = vec!["diff".to_string(), "--binary".to_string()];
    if base_commit.is_some() {
        diff_args.push("HEAD".to_string());
    }
    if !clean_files.is_empty() {
        diff_args.push("--".to_string());
        diff_args.extend(clean_files.iter().cloned());
    }

    let arg_refs: Vec<&str> = diff_args.iter().map(String::as_str).collect();
    let patch_content = run_git_capture(repo, &arg_refs)?;
    if patch_content.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No uncommitted tracked changes found to shelve",
        ));
    }

    let patched_files = extract_patch_file_paths(&patch_content);
    let created_at_ms = current_epoch_ms();
    let seq = SEQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let id = format!("shelf-{created_at_ms}-{seq}");
    let patch_file = format!("{id}.patch");
    let patch_path = storage_dir.join(SHELF_DIR_NAME).join(&patch_file);

    atomic_write_bytes(&patch_path, patch_content.as_bytes())?;

    let entry = ShelvedPatch {
        id,
        name: label.to_string(),
        created_at_ms,
        files: if patched_files.is_empty() {
            clean_files.clone()
        } else {
            patched_files
        },
        patch_file,
        base_commit: base_commit.clone(),
    };

    let mut state = load_changelist_state(storage_dir)?;
    state.shelf.insert(0, entry.clone());
    save_changelist_state(storage_dir, &state)?;

    if revert_working_tree {
        let mut revert_args: Vec<String> = vec!["checkout".to_string()];
        if base_commit.is_some() {
            revert_args.push("HEAD".to_string());
        }
        revert_args.push("--".to_string());
        if entry.files.is_empty() {
            revert_args.push(".".to_string());
        } else {
            revert_args.extend(entry.files.iter().cloned());
        }
        let revert_refs: Vec<&str> = revert_args.iter().map(String::as_str).collect();
        run_git_capture(repo, &revert_refs)?;
    }

    Ok(entry)
}

/// Reads the raw unified-diff patch text for a shelved patch ID.
pub fn read_shelved_patch(storage_dir: &Path, shelf_id: &str) -> DcResult<String> {
    let state = load_changelist_state(storage_dir)?;
    let entry = state
        .shelf
        .iter()
        .find(|s| s.id == shelf_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Shelved patch not found: {shelf_id}"),
            )
        })?;
    let shelf_root = storage_dir.join(SHELF_DIR_NAME);
    let patch_path =
        dc_core::resolve_confined_relative_path(&shelf_root, Path::new(&entry.patch_file))?;
    std::fs::read_to_string(&patch_path).map_err(|err| DcError::from_io(err, &patch_path))
}

/// Applies a shelved patch (optionally filtered to `selected_files`) back to `repo`.
///
/// When `keep_on_shelf` is `false`, removes the shelf entry and deletes its patch file after apply.
pub fn unshelve_patch(
    repo: &Path,
    storage_dir: &Path,
    shelf_id: &str,
    selected_files: Option<&[String]>,
    keep_on_shelf: bool,
) -> DcResult<()> {
    let mut state = load_changelist_state(storage_dir)?;
    let idx = state
        .shelf
        .iter()
        .position(|s| s.id == shelf_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Shelved patch not found: {shelf_id}"),
            )
        })?;

    let shelf_root = storage_dir.join(SHELF_DIR_NAME);
    let patch_path = dc_core::resolve_confined_relative_path(
        &shelf_root,
        Path::new(&state.shelf[idx].patch_file),
    )?;
    let raw_patch =
        std::fs::read_to_string(&patch_path).map_err(|err| DcError::from_io(err, &patch_path))?;

    let patch_to_apply = match selected_files {
        Some(files) if !files.is_empty() => {
            let wanted: HashSet<String> = files
                .iter()
                .map(|f| normalize_repo_rel_path(f))
                .collect::<DcResult<HashSet<_>>>()?;
            let filtered = filter_patch_by_files(&raw_patch, &wanted);
            if filtered.trim().is_empty() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Selected files were not found inside the shelved patch",
                ));
            }
            filtered
        }
        _ => raw_patch,
    };

    run_git_with_stdin(repo, &["apply", "--unidiff-zero", "-"], &patch_to_apply)?;

    if !keep_on_shelf {
        state.shelf.remove(idx);
        save_changelist_state(storage_dir, &state)?;
        let _ = std::fs::remove_file(&patch_path);
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// 3. Interactive Rebase with Automatic Recovery Ref
// ---------------------------------------------------------------------------

/// Validates an interactive rebase plan before generating a Git todo list or modifying history.
pub fn validate_rebase_plan(plan: &[RebasePlanItem]) -> DcResult<()> {
    if plan.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Rebase plan must contain at least one commit",
        ));
    }

    let mut seen_hashes: HashSet<&str> = HashSet::new();
    let mut has_kept_commit = false;

    for (idx, item) in plan.iter().enumerate() {
        let hash = item.hash.trim();
        validate_git_ref(hash)?;
        if !seen_hashes.insert(hash) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Duplicate commit in rebase plan: {hash}"),
            ));
        }

        match item.action {
            RebaseTodoAction::Squash | RebaseTodoAction::Fixup => {
                if !has_kept_commit {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        format!(
                            "Rebase item #{idx} ({hash}) cannot use '{}' without an earlier non-dropped commit",
                            item.action.as_git_keyword()
                        ),
                    ));
                }
            }
            RebaseTodoAction::Pick | RebaseTodoAction::Reword | RebaseTodoAction::Edit => {
                has_kept_commit = true;
            }
            RebaseTodoAction::Drop => {}
        }

        if let Some(ref msg) = item.new_message
            && msg.trim().is_empty()
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Replacement commit message for {hash} must not be empty"),
            ));
        }
    }

    Ok(())
}

/// Formats a validated interactive rebase plan into a Git `git-rebase-todo` document.
pub fn format_rebase_todo(plan: &[RebasePlanItem]) -> DcResult<String> {
    validate_rebase_plan(plan)?;

    let mut out = String::new();
    for item in plan {
        let hash = item.hash.trim();
        let clean_subject = item.subject.replace(['\r', '\n'], " ").trim().to_string();
        if clean_subject.is_empty() {
            out.push_str(&format!("{} {hash}\n", item.action.as_git_keyword()));
        } else {
            out.push_str(&format!(
                "{} {hash} {clean_subject}\n",
                item.action.as_git_keyword()
            ));
        }
    }
    Ok(out)
}

/// Executes a non-interactive `git rebase -i <base_commit>` using the validated `plan`.
///
/// Always records a recovery ref under `refs/dev-commander/rebase-backup/...` pointing to the
/// pre-rebase `HEAD` before touching any commits.
pub fn execute_interactive_rebase(
    repo: &Path,
    base_commit: &str,
    plan: &[RebasePlanItem],
) -> DcResult<InteractiveRebaseResult> {
    let base = base_commit.trim();
    validate_git_ref(base)?;
    let todo_content = format_rebase_todo(plan)?;

    // Record a safety recovery ref pointing to current HEAD before mutating commit history.
    let recovery_commit = run_git_capture(repo, &["rev-parse", "HEAD"])?
        .trim()
        .to_string();
    let seq = SEQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let recovery_ref = format!(
        "refs/dev-commander/rebase-backup/{}-{seq}",
        current_epoch_ms()
    );
    run_git_capture(repo, &["update-ref", &recovery_ref, &recovery_commit])?;

    // Persist helper scripts inside `<git_dir>/dc-rebase-state` while rebase is active so
    // `continue_rebase` after an `Edit` pause or conflict still applies remaining queued messages.
    let git_dir = resolve_git_dir(repo);
    let tmp_dir = git_dir.join("dc-rebase-state");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).map_err(|err| DcError::from_io(err, &tmp_dir))?;

    let result = run_rebase_in_temp_dir(
        repo,
        base,
        plan,
        &todo_content,
        &tmp_dir,
        recovery_ref,
        recovery_commit,
    );

    if !matches!(
        &result,
        Ok(res) if !res.completed && (res.has_conflicts || res.paused_for_edit)
    ) {
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
    result
}

/// Aborts an in-progress rebase (`git rebase --abort`) and cleans up any persisted rebase state.
pub fn abort_rebase(repo: &Path) -> DcResult<()> {
    let git_dir = resolve_git_dir(repo);
    let _ = std::fs::remove_dir_all(git_dir.join("dc-rebase-state"));
    run_git_capture(repo, &["rebase", "--abort"])?;
    Ok(())
}

/// Continues an in-progress rebase after conflicts or edit pauses are resolved,
/// reusing any persisted `dc-rebase-state` message editor script for remaining `reword`/`squash` steps.
pub fn continue_rebase(repo: &Path) -> DcResult<String> {
    let git_dir = resolve_git_dir(repo);
    let state_dir = git_dir.join("dc-rebase-state");
    let idx_path = state_dir.join("msg_idx.txt");

    let mut cmd = Command::new("git");
    cmd.args(crate::repo::SAFE_GIT_CONFIG_ARGS)
        .args(["rebase", "--continue"])
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0");

    #[cfg(windows)]
    {
        let editor_script = state_dir.join("editor.cmd");
        if editor_script.exists() && idx_path.exists() {
            cmd.env("DC_REBASE_MSG_DIR", state_dir.to_string_lossy().as_ref())
                .env("DC_REBASE_MSG_IDX", idx_path.to_string_lossy().as_ref())
                .env(
                    "GIT_EDITOR",
                    format!("\"{}\"", editor_script.to_string_lossy()),
                );
        } else {
            cmd.env("GIT_EDITOR", platform_noop_editor());
        }
    }

    #[cfg(not(windows))]
    {
        let editor_script = state_dir.join("editor.sh");
        if editor_script.exists() && idx_path.exists() {
            cmd.env("DC_REBASE_MSG_DIR", to_posix_env_path(&state_dir))
                .env("DC_REBASE_MSG_IDX", to_posix_env_path(&idx_path))
                .env("DC_REBASE_EDITOR_SCRIPT", to_posix_env_path(&editor_script))
                .env("GIT_EDITOR", r#"sh "$DC_REBASE_EDITOR_SCRIPT""#);
        } else {
            cmd.env("GIT_EDITOR", platform_noop_editor());
        }
    }

    let output = cmd.output().map_err(|err| DcError::from_io(err, repo))?;

    let combined = combine_output(&output.stdout, &output.stderr);
    let still_in_progress =
        git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists();
    if !still_in_progress {
        let _ = std::fs::remove_dir_all(&state_dir);
    }

    if output.status.success() {
        Ok(combined)
    } else {
        Err(DcError::with_path(DcErrorCode::Internal, combined, repo))
    }
}

fn platform_noop_editor() -> &'static str {
    #[cfg(windows)]
    {
        "cmd /c exit 0"
    }
    #[cfg(not(windows))]
    {
        "true"
    }
}

fn resolve_git_dir(repo: &Path) -> std::path::PathBuf {
    if let Ok(out) = run_git_capture(repo, &["rev-parse", "--git-dir"]) {
        let trimmed = out.trim();
        if !trimmed.is_empty() {
            let p = std::path::PathBuf::from(trimmed);
            return if p.is_absolute() { p } else { repo.join(p) };
        }
    }
    repo.join(".git")
}

/// Computes one `Option<&str>` slot per expected `GIT_EDITOR` invocation during `git rebase -i`:
/// - Every `Reword` invokes `GIT_EDITOR` once.
/// - A contiguous run of `Squash` (with optional interleaved `Fixup`) invokes `GIT_EDITOR` once at the end of the run.
fn build_rebase_editor_slots(plan: &[RebasePlanItem]) -> Vec<Option<&str>> {
    let mut slots: Vec<Option<&str>> = Vec::new();
    let mut idx = 0_usize;
    while idx < plan.len() {
        match plan[idx].action {
            RebaseTodoAction::Reword => {
                slots.push(plan[idx].new_message.as_deref());
                idx += 1;
            }
            RebaseTodoAction::Squash => {
                let mut msg = plan[idx].new_message.as_deref();
                idx += 1;
                while idx < plan.len()
                    && matches!(
                        plan[idx].action,
                        RebaseTodoAction::Squash | RebaseTodoAction::Fixup
                    )
                {
                    if plan[idx].action == RebaseTodoAction::Squash
                        && plan[idx].new_message.is_some()
                    {
                        msg = plan[idx].new_message.as_deref();
                    }
                    idx += 1;
                }
                slots.push(msg);
            }
            _ => {
                idx += 1;
            }
        }
    }
    slots
}

fn run_rebase_in_temp_dir(
    repo: &Path,
    base: &str,
    plan: &[RebasePlanItem],
    todo_content: &str,
    tmp_dir: &Path,
    recovery_ref: String,
    recovery_commit: String,
) -> DcResult<InteractiveRebaseResult> {
    let todo_path = tmp_dir.join("todo.txt");
    atomic_write_bytes(&todo_path, todo_content.as_bytes())?;

    let editor_slots = build_rebase_editor_slots(plan);
    let has_custom_messages = editor_slots.iter().any(Option::is_some);

    let mut cmd = Command::new("git");
    cmd.args(crate::repo::SAFE_GIT_CONFIG_ARGS)
        .args(["rebase", "-i", base])
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0");

    #[cfg(windows)]
    {
        let seq_script = tmp_dir.join("seq_editor.cmd");
        let seq_body = "@echo off\r\ncopy /Y \"%DC_REBASE_TODO%\" \"%~1\" >NUL\r\n";
        atomic_write_bytes(&seq_script, seq_body.as_bytes())?;
        cmd.env("DC_REBASE_TODO", todo_path.to_string_lossy().as_ref())
            .env(
                "GIT_SEQUENCE_EDITOR",
                format!("\"{}\"", seq_script.to_string_lossy()),
            );

        if !has_custom_messages {
            cmd.env("GIT_EDITOR", platform_noop_editor());
        } else {
            for (idx, maybe_msg) in editor_slots.iter().enumerate() {
                if let Some(msg) = maybe_msg {
                    let msg_path = tmp_dir.join(format!("msg_{idx}.txt"));
                    let content = if msg.ends_with('\n') {
                        (*msg).to_string()
                    } else {
                        format!("{msg}\n")
                    };
                    atomic_write_bytes(&msg_path, content.as_bytes())?;
                }
            }
            let idx_path = tmp_dir.join("msg_idx.txt");
            atomic_write_bytes(&idx_path, b"0\r\n")?;

            let editor_script = tmp_dir.join("editor.cmd");
            let script_body = concat!(
                "@echo off\r\n",
                "set /p idx=<\"%DC_REBASE_MSG_IDX%\"\r\n",
                "set \"next=%DC_REBASE_MSG_DIR%\\msg_%idx%.txt\"\r\n",
                "if exist \"%next%\" copy /Y \"%next%\" \"%~1\" >NUL\r\n",
                "set /a next_idx=idx+1\r\n",
                ">\"%DC_REBASE_MSG_IDX%\" echo %next_idx%\r\n",
            );
            atomic_write_bytes(&editor_script, script_body.as_bytes())?;
            cmd.env("DC_REBASE_MSG_DIR", tmp_dir.to_string_lossy().as_ref())
                .env("DC_REBASE_MSG_IDX", idx_path.to_string_lossy().as_ref())
                .env(
                    "GIT_EDITOR",
                    format!("\"{}\"", editor_script.to_string_lossy()),
                );
        }
    }

    #[cfg(not(windows))]
    {
        cmd.env("DC_REBASE_TODO", to_posix_env_path(&todo_path))
            .env("GIT_SEQUENCE_EDITOR", r#"cp "$DC_REBASE_TODO""#);

        if !has_custom_messages {
            cmd.env("GIT_EDITOR", platform_noop_editor());
        } else {
            for (idx, maybe_msg) in editor_slots.iter().enumerate() {
                if let Some(msg) = maybe_msg {
                    let msg_path = tmp_dir.join(format!("msg_{idx}.txt"));
                    let content = if msg.ends_with('\n') {
                        (*msg).to_string()
                    } else {
                        format!("{msg}\n")
                    };
                    atomic_write_bytes(&msg_path, content.as_bytes())?;
                }
            }
            let idx_path = tmp_dir.join("msg_idx.txt");
            atomic_write_bytes(&idx_path, b"0\n")?;

            let editor_script = tmp_dir.join("editor.sh");
            // Always increment msg_idx so skipped (None) Reword/Squash slots never shift subsequent messages.
            let script_body = concat!(
                "idx=$(cat \"$DC_REBASE_MSG_IDX\")\n",
                "next=\"$DC_REBASE_MSG_DIR/msg_${idx}.txt\"\n",
                "if [ -f \"$next\" ]; then\n",
                "  cp \"$next\" \"$1\"\n",
                "fi\n",
                "echo $((idx + 1)) > \"$DC_REBASE_MSG_IDX\"\n",
            );
            atomic_write_bytes(&editor_script, script_body.as_bytes())?;

            cmd.env("DC_REBASE_MSG_DIR", to_posix_env_path(tmp_dir))
                .env("DC_REBASE_MSG_IDX", to_posix_env_path(&idx_path))
                .env("DC_REBASE_EDITOR_SCRIPT", to_posix_env_path(&editor_script))
                .env("GIT_EDITOR", r#"sh "$DC_REBASE_EDITOR_SCRIPT""#);
        }
    }

    let output = cmd.output().map_err(|err| DcError::from_io(err, repo))?;
    let combined = combine_output(&output.stdout, &output.stderr);

    let git_dir = resolve_git_dir(repo);
    let rebase_in_progress =
        git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists();

    if output.status.success() && !rebase_in_progress {
        return Ok(InteractiveRebaseResult {
            completed: true,
            has_conflicts: false,
            paused_for_edit: false,
            recovery_ref,
            recovery_commit,
            output: combined,
        });
    }

    let unmerged_files =
        run_git_capture(repo, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
    let has_conflicts = !unmerged_files.trim().is_empty() || combined.contains("CONFLICT");

    if rebase_in_progress || has_conflicts {
        return Ok(InteractiveRebaseResult {
            completed: false,
            has_conflicts,
            paused_for_edit: rebase_in_progress && !has_conflicts,
            recovery_ref,
            recovery_commit,
            output: combined,
        });
    }

    Err(DcError::with_path(
        DcErrorCode::Internal,
        format!("Interactive rebase failed (recovery ref: {recovery_ref}): {combined}"),
        repo,
    ))
}

// ---------------------------------------------------------------------------
// 4. Conventional Commits Scope Suggestion
// ---------------------------------------------------------------------------

/// Suggests deduplicated Conventional Commit scopes ranked by frequency across `changed_paths`.
pub fn suggest_conventional_scopes(changed_paths: &[String]) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();

    for raw in changed_paths {
        let normalized = raw.trim().replace('\\', "/");
        let trimmed = normalized.trim_start_matches("./").trim_start_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        if let Some(scope) = infer_scope_from_segments(&segments) {
            *counts.entry(scope).or_insert(0) += 1;
        }
    }

    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|(a_scope, a_count), (b_scope, b_count)| {
        b_count.cmp(a_count).then_with(|| a_scope.cmp(b_scope))
    });
    ranked.into_iter().map(|(scope, _)| scope).collect()
}

fn infer_scope_from_segments(segments: &[&str]) -> Option<String> {
    let first = *segments.first()?;
    let lower_first = first.to_ascii_lowercase();

    // Monorepo container directories -> child crate/package/app name.
    if matches!(
        lower_first.as_str(),
        "crates" | "packages" | "apps" | "libs" | "services" | "modules" | "plugins"
    ) && let Some(child) = segments.get(1)
    {
        return sanitize_scope_token(child);
    }

    if lower_first == ".github" {
        return Some("ci".to_string());
    }
    if lower_first == "docs" || lower_first == ".prompts" {
        return Some("docs".to_string());
    }
    if lower_first == "tests" || lower_first == "e2e" {
        return Some("tests".to_string());
    }
    if lower_first == "src" {
        if let Some(child) = segments.get(1) {
            let stem = Path::new(child)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(child);
            return sanitize_scope_token(stem);
        }
        return Some("core".to_string());
    }

    if segments.len() == 1 {
        return match lower_first.as_str() {
            "cargo.toml"
            | "cargo.lock"
            | "package.json"
            | "pnpm-lock.yaml"
            | "pnpm-workspace.yaml" => Some("deps".to_string()),
            "readme.md" | "changelog.md" | "agents.md" | "gemini.md" => Some("docs".to_string()),
            _ => {
                let stem = Path::new(first)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(first);
                sanitize_scope_token(stem)
            }
        };
    }

    sanitize_scope_token(first)
}

fn sanitize_scope_token(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

// ---------------------------------------------------------------------------
// Internal Helpers
// ---------------------------------------------------------------------------

fn sanitize_changelist_state(mut state: ChangelistState) -> ChangelistState {
    if !state.changelists.iter().any(|c| c.is_default) {
        state.changelists.insert(
            0,
            Changelist {
                id: "default".to_string(),
                name: "Changes".to_string(),
                comment: String::new(),
                is_default: true,
                files: Vec::new(),
            },
        );
    }
    if !state
        .changelists
        .iter()
        .any(|c| c.id == state.active_changelist_id)
    {
        state.active_changelist_id = state
            .changelists
            .iter()
            .find(|c| c.is_default)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| "default".to_string());
    }
    state
}

fn normalize_repo_rel_path(path: &str) -> DcResult<String> {
    let normalized = path.trim().replace('\\', "/");
    let stripped = normalized
        .strip_prefix("a/")
        .or_else(|| normalized.strip_prefix("b/"))
        .unwrap_or(&normalized);
    if stripped.is_empty() || stripped.contains('\0') || stripped.contains('\n') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Invalid repository file path: {path}"),
        ));
    }
    Ok(stripped.to_string())
}

fn validate_patch_non_empty(patch: &str) -> DcResult<()> {
    if patch.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Unified diff patch must not be empty",
        ));
    }
    Ok(())
}

fn validate_git_ref(value: &str) -> DcResult<()> {
    if value.is_empty()
        || value.starts_with('-')
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\0')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Git reference: {value}"),
        ));
    }
    Ok(())
}

fn run_git_capture(repo: &Path, args: &[&str]) -> DcResult<String> {
    let mut cmd = Command::new("git");
    crate::repo::apply_hardened_git_args(&mut cmd, args);
    let output = cmd
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|err| DcError::from_io(err, repo))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let msg = combine_output(&output.stdout, &output.stderr);
        Err(DcError::with_path(DcErrorCode::Internal, msg, repo))
    }
}

fn run_git_with_stdin(repo: &Path, args: &[&str], stdin_data: &str) -> DcResult<String> {
    let mut cmd = Command::new("git");
    crate::repo::apply_hardened_git_args(&mut cmd, args);
    let mut child = cmd
        .current_dir(repo)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| DcError::from_io(err, repo))?;

    // Write stdin on a dedicated thread while `wait_with_output` concurrently drains stdout/stderr
    // so large patches (>64 KB OS pipe buffer) can never deadlock.
    let writer_handle = child.stdin.take().map(|mut stdin| {
        let payload = stdin_data.as_bytes().to_vec();
        std::thread::spawn(move || stdin.write_all(&payload))
    });

    let output = child
        .wait_with_output()
        .map_err(|err| DcError::from_io(err, repo))?;

    if let Some(handle) = writer_handle {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) if !output.status.success() => {
                // Child exited early with an error (e.g., EPIPE); prefer git's stderr below.
                let _ = err;
            }
            Ok(Err(err)) => return Err(DcError::from_io(err, repo)),
            Err(_) => {
                return Err(DcError::new(
                    DcErrorCode::Internal,
                    "git stdin writer thread panicked",
                ));
            }
        }
    }

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let msg = combine_output(&output.stdout, &output.stderr);
        Err(DcError::with_path(DcErrorCode::Internal, msg, repo))
    }
}

fn combine_output(stdout: &[u8], stderr: &[u8]) -> String {
    let out = String::from_utf8_lossy(stdout).trim().to_string();
    let err = String::from_utf8_lossy(stderr).trim().to_string();
    match (out.is_empty(), err.is_empty()) {
        (true, true) => String::new(),
        (false, true) => out,
        (true, false) => err,
        (false, false) => format!("{out}\n{err}"),
    }
}

pub fn extract_diff_git_path(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Handle C-quoted git diff header paths: `"a/foo \"b\"/bar.ts" "b/foo \"b\"/bar.ts"`
    if trimmed.starts_with('"') {
        let mut tokens = Vec::new();
        let bytes = trimmed.as_bytes();
        let mut idx = 0_usize;
        while idx < bytes.len() {
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            if bytes[idx] == b'"' {
                idx += 1;
                let mut unescaped = String::new();
                while idx < bytes.len() {
                    if bytes[idx] == b'\\' && idx + 1 < bytes.len() {
                        idx += 1;
                        match bytes[idx] {
                            b'n' => unescaped.push('\n'),
                            b't' => unescaped.push('\t'),
                            b'r' => unescaped.push('\r'),
                            b'"' => unescaped.push('"'),
                            b'\\' => unescaped.push('\\'),
                            other => unescaped.push(other as char),
                        }
                        idx += 1;
                    } else if bytes[idx] == b'"' {
                        idx += 1;
                        break;
                    } else {
                        let ch = trimmed[idx..].chars().next()?;
                        unescaped.push(ch);
                        idx += ch.len_utf8();
                    }
                }
                tokens.push(unescaped);
            } else {
                let start = idx;
                while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
                    idx += 1;
                }
                tokens.push(trimmed[start..idx].to_string());
            }
        }
        let b_tok = tokens.last()?;
        let stripped = b_tok.strip_prefix("b/").unwrap_or(b_tok.as_str());
        return (!stripped.is_empty()).then(|| stripped.to_string());
    }

    // Unquoted `a/<path> b/<path>`: prefer matching exact split where `a/<x>` == `<x>` of `b/<x>`
    // so paths containing the literal substring `" b/"` never split prematurely.
    if let Some(after_a) = trimmed.strip_prefix("a/") {
        for (pos, _) in after_a.match_indices(" b/") {
            let left = &after_a[..pos];
            let right = &after_a[pos + 3..];
            if left == right && !right.is_empty() {
                return Some(right.to_string());
            }
        }
    }

    // Fallback (e.g., rename where left != right): use the last `" b/"` delimiter.
    let (_, b_part) = trimmed.rsplit_once(" b/")?;
    let clean = b_part.trim().trim_matches('"');
    (!clean.is_empty()).then(|| clean.to_string())
}

fn parse_hunk_header_range(line: &str) -> Option<(usize, usize, usize, usize)> {
    let after_open = line.strip_prefix("@@ ")?;
    let header_body = after_open.split(" @@").next()?;
    let mut parts = header_body.split_whitespace();
    let old_token = parts.next()?.strip_prefix('-')?;
    let new_token = parts.next()?.strip_prefix('+')?;
    let (old_start, old_count) = parse_range_pair(old_token)?;
    let (new_start, new_count) = parse_range_pair(new_token)?;
    Some((old_start, old_count, new_start, new_count))
}

fn parse_range_pair(token: &str) -> Option<(usize, usize)> {
    if let Some((start, count)) = token.split_once(',') {
        Some((start.parse().ok()?, count.parse().ok()?))
    } else {
        Some((token.parse().ok()?, 1))
    }
}

fn extract_patch_file_paths(patch: &str) -> Vec<String> {
    let mut unique: BTreeMap<String, ()> = BTreeMap::new();
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ")
            && let Some(path) = extract_diff_git_path(rest)
        {
            unique.insert(path, ());
        }
    }
    unique.into_keys().collect()
}

fn filter_patch_by_files(patch: &str, wanted: &HashSet<String>) -> String {
    let mut out = String::new();
    let mut include_section = false;

    for line in patch.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            include_section = extract_diff_git_path(rest.trim_end_matches(['\r', '\n']))
                .is_some_and(|p| wanted.contains(&p));
        }
        if include_section {
            out.push_str(line);
        }
    }
    out
}

#[cfg(not(windows))]
fn to_posix_env_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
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
    use crate::GitRepo;
    use std::fs;
    use tempfile::TempDir;

    fn init_test_repo() -> (TempDir, GitRepo) {
        let dir = TempDir::new().expect("create repo tempdir");
        let repo = GitRepo::init(dir.path()).expect("git init");
        for (key, val) in [
            ("user.name", "Dev Commander Test"),
            ("user.email", "test@dev-commander.local"),
            ("commit.gpgsign", "false"),
            // Git for Windows defaults to `core.autocrlf=true`, which rewrites LF to CRLF on checkout.
            ("core.autocrlf", "false"),
        ] {
            let status = Command::new("git")
                .args(["config", key, val])
                .current_dir(dir.path())
                .status()
                .expect("git config");
            assert!(status.success());
        }
        let _ = Command::new("git")
            .args(["symbolic-ref", "HEAD", "refs/heads/main"])
            .current_dir(dir.path())
            .status();
        (dir, repo)
    }

    #[test]
    fn stages_and_unstages_individual_hunks_and_selected_lines() {
        let (dir, repo) = init_test_repo();
        let file = dir.path().join("demo.txt");
        fs::write(&file, "line1\nline2\nline3\nline4\nline5\n").expect("write base");
        repo.stage_file("demo.txt").expect("stage base");
        repo.commit("chore: base file", false).expect("commit base");

        // Modify line2 and add line6.
        fs::write(&file, "line1\nline2-mod\nline3\nline4\nline5\nline6-new\n")
            .expect("write modified");

        let diff_out = run_git_capture(dir.path(), &["diff", "-U1", "demo.txt"]).expect("git diff");
        let hunks = parse_unified_diff_hunks(&diff_out);
        assert_eq!(hunks.len(), 2, "expected 2 separate hunks");

        // Stage ONLY the first hunk (line2 modification).
        let first_patch = build_hunk_patch(&hunks[0]).expect("build first hunk patch");
        stage_hunk_patch(dir.path(), &first_patch).expect("stage first hunk");

        let staged_diff =
            run_git_capture(dir.path(), &["diff", "--cached", "demo.txt"]).expect("staged diff");
        assert!(staged_diff.contains("+line2-mod"));
        assert!(!staged_diff.contains("+line6-new"));

        // Unstage the first hunk cleanly.
        unstage_hunk_patch(dir.path(), &first_patch).expect("unstage first hunk");
        let staged_after =
            run_git_capture(dir.path(), &["diff", "--cached", "demo.txt"]).expect("staged after");
        assert!(staged_after.trim().is_empty());

        // Line-subset staging inside a multi-addition hunk.
        fs::write(&file, "line1\nextraA\nextraB\nline2\nline3\nline4\nline5\n")
            .expect("write multi-add");
        let add_diff = run_git_capture(dir.path(), &["diff", "-U1", "demo.txt"]).expect("add diff");
        let mut add_hunk = parse_unified_diff_hunks(&add_diff)
            .into_iter()
            .next()
            .expect("one hunk");
        let extra_a_idx = add_hunk
            .lines
            .iter()
            .position(|l| l == "+extraA")
            .expect("extraA index");
        add_hunk.selected_line_indices = Some(vec![extra_a_idx]);

        let partial_patch = build_hunk_patch(&add_hunk).expect("build partial line patch");
        stage_hunk_patch(dir.path(), &partial_patch).expect("stage single line");
        let partial_staged =
            run_git_capture(dir.path(), &["diff", "--cached", "demo.txt"]).expect("partial staged");
        assert!(partial_staged.contains("+extraA"));
        assert!(!partial_staged.contains("+extraB"));
    }

    #[test]
    fn manages_changelists_and_shelve_selective_unshelve_lifecycle() {
        let (dir, repo) = init_test_repo();
        let storage = TempDir::new().expect("storage tempdir");

        fs::write(dir.path().join("a.rs"), "pub fn a() -> i32 { 1 }\n").expect("write a");
        fs::write(dir.path().join("b.rs"), "pub fn b() -> i32 { 1 }\n").expect("write b");
        repo.stage_file("a.rs").expect("stage a");
        repo.stage_file("b.rs").expect("stage b");
        repo.commit("feat: init a and b", false).expect("commit");

        // Changelist creation, assignment, persistence, and deletion.
        let mut state = load_changelist_state(storage.path()).expect("load default state");
        let debug_cl =
            create_changelist(&mut state, "Do Not Commit", "local logging").expect("create cl");
        assign_files_to_changelist(&mut state, &debug_cl.id, &["b.rs".to_string()])
            .expect("assign b.rs");
        save_changelist_state(storage.path(), &state).expect("save state");

        let reloaded = load_changelist_state(storage.path()).expect("reload state");
        assert_eq!(reloaded.changelists.len(), 2);
        assert_eq!(reloaded.changelists[1].files, vec!["b.rs"]);

        // Modify both files, shelve with revert, then selectively unshelve only `a.rs` keeping shelf.
        fs::write(dir.path().join("a.rs"), "pub fn a() -> i32 { 2 }\n").expect("mod a");
        fs::write(dir.path().join("b.rs"), "pub fn b() -> i32 { 2 }\n").expect("mod b");

        let shelved = shelve_changes(
            dir.path(),
            storage.path(),
            "WIP experiment",
            &["a.rs".to_string(), "b.rs".to_string()],
            true,
        )
        .expect("shelve changes");
        assert_eq!(shelved.files, vec!["a.rs", "b.rs"]);
        assert_eq!(
            fs::read_to_string(dir.path().join("a.rs")).expect("read reverted a"),
            "pub fn a() -> i32 { 1 }\n"
        );

        let raw_patch = read_shelved_patch(storage.path(), &shelved.id).expect("read shelf");
        assert!(raw_patch.contains("a.rs"));
        assert!(raw_patch.contains("b.rs"));

        // Apply only `a.rs` while keeping patch on shelf.
        unshelve_patch(
            dir.path(),
            storage.path(),
            &shelved.id,
            Some(&["a.rs".to_string()]),
            true,
        )
        .expect("selective unshelve");
        assert_eq!(
            fs::read_to_string(dir.path().join("a.rs")).expect("read unshelved a"),
            "pub fn a() -> i32 { 2 }\n"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("b.rs")).expect("read still reverted b"),
            "pub fn b() -> i32 { 1 }\n"
        );
        assert_eq!(
            load_changelist_state(storage.path())
                .expect("shelf still present")
                .shelf
                .len(),
            1
        );

        // Apply `b.rs` and drop from shelf.
        unshelve_patch(
            dir.path(),
            storage.path(),
            &shelved.id,
            Some(&["b.rs".to_string()]),
            false,
        )
        .expect("unshelve b and delete");
        assert_eq!(
            fs::read_to_string(dir.path().join("b.rs")).expect("read unshelved b"),
            "pub fn b() -> i32 { 2 }\n"
        );
        assert!(
            load_changelist_state(storage.path())
                .expect("shelf emptied")
                .shelf
                .is_empty()
        );
    }

    #[test]
    fn validates_and_executes_interactive_rebase_with_recovery_ref() {
        let (dir, repo) = init_test_repo();

        fs::write(dir.path().join("f1.txt"), "base\n").expect("write f1");
        repo.stage_file("f1.txt").expect("stage f1");
        let base_hash = repo.commit("chore: base", false).expect("commit base");

        fs::write(dir.path().join("f2.txt"), "second\n").expect("write f2");
        repo.stage_file("f2.txt").expect("stage f2");
        let c1 = repo
            .commit("feat: first feature", false)
            .expect("commit c1");

        fs::write(dir.path().join("f3.txt"), "fixup\n").expect("write f3");
        repo.stage_file("f3.txt").expect("stage f3");
        let c2 = repo.commit("fix: typo fixup", false).expect("commit c2");

        fs::write(dir.path().join("f4.txt"), "dropme\n").expect("write f4");
        repo.stage_file("f4.txt").expect("stage f4");
        let c3 = repo.commit("chore: temp debug", false).expect("commit c3");

        // Invalid plan: first commit cannot be Fixup.
        let invalid = vec![RebasePlanItem {
            hash: c1.clone(),
            action: RebaseTodoAction::Fixup,
            subject: "invalid".to_string(),
            new_message: None,
        }];
        assert_eq!(
            validate_rebase_plan(&invalid)
                .expect_err("reject leading fixup")
                .code,
            DcErrorCode::InvalidInput
        );

        // Valid plan: reword c1, fixup c2 into c1, drop c3.
        let plan = vec![
            RebasePlanItem {
                hash: c1.clone(),
                action: RebaseTodoAction::Reword,
                subject: "feat: first feature".to_string(),
                new_message: Some("feat(core): polished feature".to_string()),
            },
            RebasePlanItem {
                hash: c2.clone(),
                action: RebaseTodoAction::Fixup,
                subject: "fix: typo fixup".to_string(),
                new_message: None,
            },
            RebasePlanItem {
                hash: c3.clone(),
                action: RebaseTodoAction::Drop,
                subject: "chore: temp debug".to_string(),
                new_message: None,
            },
        ];

        let todo = format_rebase_todo(&plan).expect("format todo");
        assert!(todo.contains(&format!("reword {c1}")));
        assert!(todo.contains(&format!("fixup {c2}")));
        assert!(todo.contains(&format!("drop {c3}")));

        let res = execute_interactive_rebase(dir.path(), &base_hash, &plan)
            .expect("execute interactive rebase");
        assert!(res.completed);
        assert!(!res.has_conflicts);
        assert_eq!(res.recovery_commit, c3);
        assert!(
            res.recovery_ref
                .starts_with("refs/dev-commander/rebase-backup/")
        );

        // Verify recovery ref actually points to the pre-rebase HEAD commit.
        let resolved_recovery = run_git_capture(dir.path(), &["rev-parse", &res.recovery_ref])
            .expect("resolve recovery ref");
        assert_eq!(resolved_recovery.trim(), c3);

        // Verify resulting commit history: base + 1 combined reworded commit, and f4.txt dropped!
        let subjects = run_git_capture(dir.path(), &["log", "--pretty=format:%s"]).expect("log");
        let lines: Vec<&str> = subjects.lines().collect();
        assert_eq!(lines, vec!["feat(core): polished feature", "chore: base"]);
        assert!(dir.path().join("f2.txt").exists());
        assert!(dir.path().join("f3.txt").exists());
        assert!(!dir.path().join("f4.txt").exists());
    }

    #[test]
    fn suggests_conventional_scopes_ranked_by_frequency() {
        let paths = vec![
            "crates/dc-git/src/advanced.rs".to_string(),
            "crates/dc-git/src/pr.rs".to_string(),
            "packages/git-browser/src/lib/pr-panel.ts".to_string(),
            "docs/architecture.md".to_string(),
            ".github/workflows/ci.yml".to_string(),
        ];
        let scopes = suggest_conventional_scopes(&paths);
        assert_eq!(scopes[0], "dc-git");
        assert!(scopes.contains(&"git-browser".to_string()));
        assert!(scopes.contains(&"docs".to_string()));
        assert!(scopes.contains(&"ci".to_string()));
    }

    #[test]
    fn run_git_with_stdin_handles_large_256kb_payload_without_pipe_deadlock() {
        let dir = TempDir::new().expect("temp repo");
        run_git_capture(dir.path(), &["init"]).expect("git init");
        // 300 KB payload > typical 64 KB OS pipe buffer; `git hash-object --stdin` reads all stdin
        // and outputs a hash to stdout.
        let large_payload = "line of content for pipe deadlock test\n".repeat(8_000);
        assert!(large_payload.len() > 256 * 1024);
        let hash = run_git_with_stdin(dir.path(), &["hash-object", "--stdin"], &large_payload)
            .expect("hash-object must not deadlock");
        assert_eq!(hash.trim().len(), 40);
    }
}
