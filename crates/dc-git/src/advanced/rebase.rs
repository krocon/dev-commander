//! Interactive rebase plan validation, todo generation, recovery refs, and execution.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use serde::{Deserialize, Serialize};

use super::helpers::{combine_output, current_epoch_ms, next_seq, run_git_capture};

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
    let seq = next_seq();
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
    crate::repo::apply_hardened_git_args(&mut cmd, &["rebase", "--continue"]);
    cmd.current_dir(repo)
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

fn resolve_git_dir(repo: &Path) -> PathBuf {
    if let Ok(out) = run_git_capture(repo, &["rev-parse", "--git-dir"]) {
        let trimmed = out.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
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
    crate::repo::apply_hardened_git_args(&mut cmd, &["rebase", "-i", base]);
    cmd.current_dir(repo)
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

#[cfg(not(windows))]
fn to_posix_env_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
