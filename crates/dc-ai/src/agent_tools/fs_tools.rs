use super::search_exec::{collect_walk_files, truncate_tool_output};
use super::{
    MAX_GREP_FILE_BYTES, MAX_GREP_REGEX_SIZE, PreparedStagedEdit, format_unified_diff_preview,
    normalize_rel_path,
};
use crate::agent::{AgentSessionEngine, AiFilePatch, AiIgnoreRules, redact_agent_secrets};
use dc_core::DcError;
use regex::RegexBuilder;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Reads a file slice (`read_file`), checking staged overlay first, then disk, while enforcing
/// `.dcaiignore`, path confinement, and secret redaction.
pub fn execute_read_file(
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<(String, usize, usize, Option<String>), String> {
    execute_read_file_in_workspace(
        engine.workspace_root(),
        engine.ignore_rules(),
        staged_patches,
        args,
    )
}

/// Owned-path variant of [`execute_read_file`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_read_file_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<(String, usize, usize, Option<String>), String> {
    let rel_raw = args
        .get("path")
        .or_else(|| args.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if rel_raw.is_empty() {
        return Err("read_file requires a non-empty path".to_string());
    }
    let rel = normalize_rel_path(rel_raw);
    if ignore_rules.is_ignored(&rel) {
        return Err("File excluded by .dcaiignore / .aiignore".to_string());
    }

    let (raw, redactions) = if let Some(patch) = staged_patches.get(&rel) {
        let (clean, red) = redact_agent_secrets(&patch.proposed_content);
        (clean, red)
    } else {
        let confined = dc_core::resolve_confined_path(workspace_root, Path::new(&rel))
            .map_err(|e| e.message)?;
        let text =
            fs::read_to_string(&confined).map_err(|e| DcError::from_io(e, &confined).message)?;
        redact_agent_secrets(&text)
    };

    let start_line = args
        .get("start_line")
        .or_else(|| args.get("startLine"))
        .and_then(Value::as_u64)
        .map(|v| v.max(1) as usize);
    let end_line = args
        .get("end_line")
        .or_else(|| args.get("endLine"))
        .and_then(Value::as_u64)
        .map(|v| v.max(1) as usize);

    let total_lines = raw.lines().count();
    let content = if start_line.is_some() || end_line.is_some() {
        let start = start_line.unwrap_or(1);
        let end = end_line.unwrap_or(total_lines.max(start));
        if start > end {
            return Err(format!(
                "Invalid line range: start_line ({start}) > end_line ({end})"
            ));
        }
        let body = raw
            .lines()
            .enumerate()
            .filter_map(|(idx, line)| {
                let line_no = idx + 1;
                (line_no >= start && line_no <= end).then(|| format!("{line_no}: {line}"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("[{rel} lines {start}..={end} of {total_lines}]\n{body}")
    } else {
        raw
    };

    Ok((truncate_tool_output(&content), 0, redactions, Some(rel)))
}

/// Prepares an exact string-replacement edit (`edit_file`) against the staged overlay (or disk)
/// without writing directly to disk. Enforces uniqueness unless `replace_all: true`.
pub fn prepare_edit_file(
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<PreparedStagedEdit, String> {
    let file_path_raw = args
        .get("file_path")
        .or_else(|| args.get("filePath"))
        .or_else(|| args.get("path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if file_path_raw.is_empty() {
        return Err("edit_file requires a non-empty file_path".to_string());
    }
    let rel = normalize_rel_path(file_path_raw);
    if engine.is_path_ignored(&rel) {
        return Err("Refusing to edit file excluded by .dcaiignore / .aiignore".to_string());
    }
    let old_string = args
        .get("old_string")
        .or_else(|| args.get("oldString"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let new_string = args
        .get("new_string")
        .or_else(|| args.get("newString"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let replace_all = args
        .get("replace_all")
        .or_else(|| args.get("replaceAll"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if old_string.is_empty() {
        return Err(
            "edit_file requires a non-empty old_string (use write_file to create a new file)"
                .to_string(),
        );
    }
    if old_string == new_string {
        return Err("edit_file old_string and new_string are identical (no-op)".to_string());
    }

    let abs = engine.resolve_confined_path(&rel).map_err(|e| e.message)?;
    let (original_disk, current_base) = if let Some(existing_patch) = staged_patches.get(&rel) {
        (
            existing_patch.original_content.clone(),
            existing_patch.proposed_content.clone(),
        )
    } else {
        if !abs.is_file() {
            return Err(format!(
                "File '{rel}' does not exist (use write_file to create a new file)"
            ));
        }
        let disk = fs::read_to_string(&abs)
            .map_err(|err| format!("Failed to read '{rel}' for edit_file: {err}"))?;
        (disk.clone(), disk)
    };

    // Models write `\n`; a CRLF checkout must still match, and keeps its line endings.
    let (old_s, new_s) =
        crate::line_endings::adapt_edit_to_file(&current_base, old_string, new_string);
    let (old_string, new_string) = (old_s.as_ref(), new_s.as_ref());
    let match_count = current_base.matches(old_string).count();
    if match_count == 0 {
        return Err(format!(
            "edit_file failed: old_string was not found in '{rel}'. Read the file with read_file and provide the exact target text."
        ));
    }
    if !replace_all && match_count > 1 {
        return Err(format!(
            "edit_file failed: old_string matched {match_count} locations in '{rel}'. Provide more surrounding context for a unique match or set replace_all: true."
        ));
    }

    let updated = if replace_all {
        current_base.replace(old_string, new_string)
    } else {
        current_base.replacen(old_string, new_string, 1)
    };

    let patch = AiFilePatch::from_contents(rel.clone(), original_disk, updated);
    let diff_preview = format_unified_diff_preview(&patch);
    let summary_msg = format!(
        "Staged edit_file for {} ({} replacement(s), +{} / -{}, {} hunk(s)) in Diff Review queue",
        patch.file_path,
        match_count,
        patch.added_lines,
        patch.removed_lines,
        patch.hunks.len()
    );

    Ok(PreparedStagedEdit {
        patch,
        diff_preview,
        summary_msg,
    })
}

/// Prepares a new file creation (or explicit overwrite) (`write_file`) staged into the Review-Queue.
pub fn prepare_write_file(
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<PreparedStagedEdit, String> {
    let file_path_raw = args
        .get("file_path")
        .or_else(|| args.get("filePath"))
        .or_else(|| args.get("path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if file_path_raw.is_empty() {
        return Err("write_file requires a non-empty file_path".to_string());
    }
    let rel = normalize_rel_path(file_path_raw);
    if engine.is_path_ignored(&rel) {
        return Err("Refusing to write file excluded by .dcaiignore / .aiignore".to_string());
    }
    let content = args
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| "write_file requires a string 'content' parameter".to_string())?;
    let overwrite = args
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let abs = engine.resolve_confined_path(&rel).map_err(|e| e.message)?;
    let exists_on_disk = abs.is_file();
    let exists_staged = staged_patches.contains_key(&rel);
    if (exists_on_disk || exists_staged) && !overwrite {
        return Err(format!(
            "write_file refused: '{rel}' already exists. Use edit_file for surgical edits or set overwrite: true."
        ));
    }

    let original_disk = if let Some(existing_patch) = staged_patches.get(&rel) {
        existing_patch.original_content.clone()
    } else if exists_on_disk {
        fs::read_to_string(&abs).unwrap_or_default()
    } else {
        String::new()
    };

    let patch = AiFilePatch::from_contents(rel.clone(), original_disk, content.to_string());
    let diff_preview = format_unified_diff_preview(&patch);
    let summary_msg = format!(
        "Staged write_file for {} (+{} / -{}, {} hunk(s)) in Diff Review queue",
        patch.file_path,
        patch.added_lines,
        patch.removed_lines,
        patch.hunks.len()
    );

    Ok(PreparedStagedEdit {
        patch,
        diff_preview,
        summary_msg,
    })
}

/// Fast regex workspace search (`grep`) with optional path and glob filtering, `.dcaiignore`
/// enforcement, binary skipping, and secret redaction.
pub fn execute_grep(
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    execute_grep_in_workspace(engine.workspace_root(), engine.ignore_rules(), args)
}

/// Owned-path variant of [`execute_grep`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_grep_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if pattern.is_empty() {
        return Err("grep requires a non-empty regex pattern".to_string());
    }
    let case_insensitive = args
        .get("case_insensitive")
        .or_else(|| args.get("caseInsensitive"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .size_limit(MAX_GREP_REGEX_SIZE)
        .build()
        .map_err(|err| format!("Invalid regex pattern '{pattern}': {err}"))?;

    let subpath = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".");
    let glob_filter = args
        .get("glob")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\\', "/"));
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, 200) as usize;

    let search_root = match subpath {
        Some(sub) => {
            dc_core::resolve_confined_path(workspace_root, Path::new(sub)).map_err(|e| e.message)?
        }
        None => workspace_root.to_path_buf(),
    };
    if !search_root.exists() {
        return Err(format!(
            "grep target path does not exist: {}",
            search_root.display()
        ));
    }

    let mut hits = Vec::new();
    let mut ignored_count = 0usize;
    let mut redactions = 0usize;

    let files = collect_walk_files(
        workspace_root,
        &search_root,
        ignore_rules,
        glob_filter.as_deref(),
        5_000,
        &mut ignored_count,
    );

    'outer: for (rel, abs) in files {
        let Ok(meta) = fs::metadata(&abs) else {
            continue;
        };
        if meta.len() > MAX_GREP_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&abs) else {
            continue;
        };
        // Skip binary files containing NUL bytes.
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                let (clean_line, red) = redact_agent_secrets(line.trim());
                redactions = redactions.saturating_add(red);
                let clipped: String = clean_line.chars().take(240).collect();
                hits.push(format!("{rel}:{}: {clipped}", idx + 1));
                if hits.len() >= limit {
                    break 'outer;
                }
            }
        }
    }

    let output = if hits.is_empty() {
        format!("No grep matches for /{pattern}/.")
    } else {
        hits.join("\n")
    };
    Ok((truncate_tool_output(&output), ignored_count, redactions))
}

/// Workspace file finder (`glob`) matching paths with our ReDoS-free O(P*T) glob matcher.
pub fn execute_glob(engine: &AgentSessionEngine, args: &Value) -> Result<(String, usize), String> {
    execute_glob_in_workspace(engine.workspace_root(), engine.ignore_rules(), args)
}

/// Owned-path variant of [`execute_glob`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_glob_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    args: &Value,
) -> Result<(String, usize), String> {
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if pattern.is_empty() {
        return Err("glob requires a non-empty pattern".to_string());
    }
    let normalized_pat = pattern.trim_start_matches("./").replace('\\', "/");
    let subpath = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 500) as usize;

    let base = match subpath {
        Some(sub) => {
            dc_core::resolve_confined_path(workspace_root, Path::new(sub)).map_err(|e| e.message)?
        }
        None => workspace_root.to_path_buf(),
    };
    if !base.exists() {
        return Err(format!("glob base path does not exist: {}", base.display()));
    }

    let mut ignored = 0usize;
    let files = collect_walk_files(
        workspace_root,
        &base,
        ignore_rules,
        Some(&normalized_pat),
        limit,
        &mut ignored,
    );

    if files.is_empty() {
        Ok((format!("No files matched glob '{pattern}'."), ignored))
    } else {
        let lines: Vec<String> = files.into_iter().map(|(rel, _)| rel).collect();
        Ok((lines.join("\n"), ignored))
    }
}

/// Lists non-ignored files in a directory (`list_files`).
pub fn execute_list_files(
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(String, usize), String> {
    execute_list_files_in_workspace(engine.workspace_root(), engine.ignore_rules(), args)
}

/// Owned-path variant of [`execute_list_files`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_list_files_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    args: &Value,
) -> Result<(String, usize), String> {
    let subpath = args
        .get("path")
        .or_else(|| args.get("subpath"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    let base = match subpath {
        Some(sub) => {
            dc_core::resolve_confined_path(workspace_root, Path::new(sub)).map_err(|e| e.message)?
        }
        None => workspace_root.to_path_buf(),
    };
    if !base.is_dir() {
        return Err(format!(
            "Target directory does not exist: {}",
            base.display()
        ));
    }
    let mut ignored = 0usize;
    let files = collect_walk_files(
        workspace_root,
        &base,
        ignore_rules,
        None,
        limit,
        &mut ignored,
    );
    let lines: Vec<String> = files.into_iter().map(|(rel, _)| rel).collect();
    Ok((lines.join("\n"), ignored))
}
