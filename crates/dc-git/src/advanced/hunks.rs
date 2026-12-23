//! Hunk and line-level unified-diff patch construction, parsing, and application.

use std::collections::HashSet;
use std::path::Path;

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

use super::helpers::{extract_diff_git_path, normalize_repo_rel_path, run_git_with_stdin};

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

fn validate_patch_non_empty(patch: &str) -> DcResult<()> {
    if patch.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Unified diff patch must not be empty",
        ));
    }
    Ok(())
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
