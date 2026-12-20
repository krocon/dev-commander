use super::helpers::{
    build_sanitized_text_item, filter_unified_diff_by_ignore, require_workspace, to_workspace_rel,
};
use super::{MentionHostSnapshot, ResolveMentionRequest, next_mention_id};
use crate::agent::AiIgnoreRules;
use crate::models::{ContextItem, ContextItemKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::GitRepo;
use std::path::Path;

pub(super) fn resolve_git_diff_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let repo = GitRepo::new(ws);
    let mode = req
        .target
        .as_deref()
        .map(str::trim)
        .unwrap_or("workingTree");

    let (raw_diff, label) = if mode.eq_ignore_ascii_case("staged") {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(ws)
            .args(["diff", "--cached", "--no-ext-diff", "--no-color"])
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|err| DcError::from_io(err, ws))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("git diff --cached failed: {stderr}"),
            ));
        }
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            "@git-diff (staged)".to_string(),
        )
    } else if let Some(branch) = mode
        .strip_prefix("branch:")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if branch.starts_with('-') {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Invalid branch name for @git-diff",
            ));
        }
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(ws)
            .args([
                "diff",
                "--no-ext-diff",
                "--no-color",
                &format!("{branch}...HEAD"),
            ])
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|err| DcError::from_io(err, ws))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("git diff against '{branch}' failed: {stderr}"),
            ));
        }
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            format!("@git-diff (vs {branch})"),
        )
    } else {
        let diff = repo.create_patch(None)?;
        (diff, "@git-diff (working tree)".to_string())
    };

    let (filtered_diff, skipped_files) = filter_unified_diff_by_ignore(&raw_diff, ignore);
    let body = if filtered_diff.trim().is_empty() {
        if skipped_files > 0 {
            format!(
                "No attachable git diff hunks ({skipped_files} modified file(s) excluded by .dcaiignore/.aiignore)."
            )
        } else {
            "Working tree has no diff changes.".to_string()
        }
    } else if skipped_files > 0 {
        format!(
            "# Note: {skipped_files} file diff section(s) omitted due to .dcaiignore/.aiignore\n{filtered_diff}"
        )
    } else {
        filtered_diff
    };

    Ok(build_sanitized_text_item(
        next_mention_id("git-diff"),
        ContextItemKind::GitDiff,
        req.label.clone().unwrap_or(label),
        Some(ws.to_string_lossy().into_owned()),
        &body,
        max_bytes,
    ))
}

pub(super) fn resolve_commit_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let repo = GitRepo::new(ws);
    let raw_hash = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HEAD");
    if raw_hash.starts_with('-') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Invalid commit reference for @commit",
        ));
    }
    let detail = repo.commit_detail(raw_hash)?;
    let raw_patch = repo
        .create_patch(Some(&detail.commit.hash))
        .unwrap_or_default();
    let (filtered_patch, skipped_files) = filter_unified_diff_by_ignore(&raw_patch, ignore);
    let allowed_files: Vec<String> = detail
        .changed_files
        .iter()
        .filter(|f| !ignore.is_ignored(&f.path))
        .map(|f| {
            format!(
                "  {:?} {} (+{} -{})",
                f.status, f.path, f.additions, f.deletions
            )
        })
        .collect();

    let mut payload = format!(
        "Commit: {} ({})\nAuthor: {} <{}>\nDate: {}\nSubject: {}\n",
        detail.commit.hash,
        detail.commit.short_hash,
        detail.commit.author,
        detail.author_email,
        detail.commit.timestamp,
        detail.commit.subject
    );
    if !detail.body.trim().is_empty() {
        payload.push_str(&format!("\n{}\n", detail.body.trim()));
    }
    if !allowed_files.is_empty() {
        payload.push_str("\nChanged files:\n");
        payload.push_str(&allowed_files.join("\n"));
        payload.push('\n');
    }
    if skipped_files > 0 {
        payload.push_str(&format!(
            "\n# Note: {skipped_files} file diff section(s) omitted due to .dcaiignore/.aiignore\n"
        ));
    }
    if !filtered_patch.trim().is_empty() {
        payload.push_str("\nDiff:\n");
        payload.push_str(&filtered_patch);
    }

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@commit:{}", detail.commit.short_hash));
    Ok(build_sanitized_text_item(
        next_mention_id("commit"),
        ContextItemKind::Commit,
        label,
        Some(detail.commit.hash),
        &payload,
        max_bytes,
    ))
}

pub(super) fn resolve_problems_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let filter_path = req
        .target
        .as_deref()
        .map(|p| to_workspace_rel(workspace_root, p))
        .filter(|s| !s.is_empty());

    let mut lines = Vec::new();
    let mut ignored_count = 0usize;
    for prob in &host.problems {
        let rel = to_workspace_rel(workspace_root, &prob.path);
        if ignore.is_ignored(&rel) {
            ignored_count += 1;
            continue;
        }
        if let Some(ref fp) = filter_path
            && rel != *fp
        {
            continue;
        }
        let src = prob.source.as_deref().unwrap_or("lsp");
        lines.push(format!(
            "[{}] {}:{}:{} ({src}): {}",
            prob.severity, rel, prob.line, prob.column, prob.message
        ));
    }

    let payload = if lines.is_empty() {
        if ignored_count > 0 {
            format!("No attachable diagnostics ({ignored_count} skipped by .dcaiignore).")
        } else {
            "No active LSP diagnostics / problems reported.".to_string()
        }
    } else {
        format!(
            "Workspace Problems ({}):\n{}",
            lines.len(),
            lines.join("\n")
        )
    };

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@problems ({})", lines.len()));
    Ok(build_sanitized_text_item(
        next_mention_id("problems"),
        ContextItemKind::Diagnostics,
        label,
        filter_path,
        &payload,
        max_bytes,
    ))
}

pub(super) fn resolve_terminal_mention(
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let payload = if let Some(term) = &host.terminal_output
        && !term.lines.is_empty()
    {
        let cwd_line = term
            .cwd
            .as_deref()
            .map(|c| format!("Working directory: {c}\n"))
            .unwrap_or_default();
        format!(
            "Terminal Session: {}\n{cwd_line}Recent output:\n{}",
            term.session_id,
            term.lines.join("\n")
        )
    } else if let Some(inline) = req
        .inline_payload
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        inline.to_string()
    } else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "No recent terminal output available for @terminal",
        ));
    };

    let label = req.label.clone().unwrap_or_else(|| "@terminal".to_string());
    Ok(build_sanitized_text_item(
        next_mention_id("terminal"),
        ContextItemKind::TerminalError,
        label,
        host.terminal_output.as_ref().and_then(|t| t.cwd.clone()),
        &payload,
        max_bytes,
    ))
}

pub(super) fn resolve_test_failures_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let mut blocks = Vec::new();
    for f in &host.test_failures {
        if let Some(ref fp) = f.file_path {
            let rel = to_workspace_rel(workspace_root, fp);
            if ignore.is_ignored(&rel) {
                continue;
            }
        }
        let loc = match (&f.file_path, f.line) {
            (Some(fp), Some(l)) => format!(" ({}:{l})", to_workspace_rel(workspace_root, fp)),
            (Some(fp), None) => format!(" ({})", to_workspace_rel(workspace_root, fp)),
            _ => String::new(),
        };
        let mut entry = format!("FAIL {} :: {}{loc}\n  {}", f.suite, f.test_name, f.message);
        if let Some(stack) = f.stack.as_deref().filter(|s| !s.trim().is_empty()) {
            entry.push_str(&format!("\n  Stack:\n{stack}"));
        }
        blocks.push(entry);
    }

    let payload = if blocks.is_empty() {
        "No recent test failures recorded.".to_string()
    } else {
        format!(
            "Failed Tests ({}):\n\n{}",
            blocks.len(),
            blocks.join("\n\n")
        )
    };

    Ok(build_sanitized_text_item(
        next_mention_id("test-failures"),
        ContextItemKind::TestFailures,
        format!("@test-failures ({})", blocks.len()),
        None,
        &payload,
        max_bytes,
    ))
}
