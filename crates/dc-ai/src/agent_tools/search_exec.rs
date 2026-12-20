use super::{
    DEFAULT_COMMAND_TIMEOUT_SECS, MAX_COMMAND_TIMEOUT_SECS, MAX_TOOL_OUTPUT_CHARS,
    normalize_rel_path,
};
use crate::agent::{AgentSessionEngine, AiIgnoreRules, glob_match, redact_agent_secrets};
use crate::sandbox::{BackgroundJobManager, SandboxPolicy, execute_in_sandbox};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_index::WorkspaceIndexStore;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Hybrid semantic + FTS5 + import-graph codebase search (`codebase_search`).
///
/// Respects `.dcaiignore`/`.aiignore`, redacts secrets, and reports honestly whether
/// vector embeddings (`hybrid`) or `fts5Only` retrieval was used.
pub async fn execute_codebase_search(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    embed_config: Option<&dc_index::EmbeddingConfig>,
    embed_api_key: Option<&str>,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if query.is_empty() {
        return Err("codebase_search requires a non-empty query".to_string());
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(10)
        .clamp(1, 30) as usize;
    let path_prefix = args
        .get("path_prefix")
        .or_else(|| args.get("pathPrefix"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let context_files: Vec<String> = args
        .get("context_files")
        .or_else(|| args.get("contextFiles"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let options = dc_index::HybridSearchOptions {
        limit,
        context_files,
        path_prefix,
    };

    let result = if let Some(db) = index_db_path {
        // Ensure index has been populated at least once.
        let db_init = db.to_path_buf();
        let ws_init = workspace_root.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut store) = WorkspaceIndexStore::open(&db_init)
                && store.stats().map(|s| s.indexed_files == 0).unwrap_or(false)
            {
                let _ = store.index_workspace(&ws_init, None);
            }
        })
        .await;

        let default_disabled = dc_index::EmbeddingConfig {
            provider: dc_index::EmbeddingProviderKind::Disabled,
            ..dc_index::EmbeddingConfig::default()
        };
        let cfg = embed_config.unwrap_or(&default_disabled);
        let owned_ignore = ignore_rules.clone();
        dc_index::hybrid_search_async(db, query, cfg, embed_api_key, options, move |rel| {
            owned_ignore.is_ignored(rel)
        })
        .await
        .map_err(|e| e.message)?
    } else {
        let ws_owned = workspace_root.to_path_buf();
        let q_owned = query.to_string();
        let owned_ignore = ignore_rules.clone();
        tokio::task::spawn_blocking(move || {
            let mut store = WorkspaceIndexStore::open_in_memory().map_err(|e| e.message)?;
            let _ = store.index_workspace(&ws_owned, None);
            dc_index::hybrid_search_with_vector(&store, &q_owned, "", None, &options, |rel| {
                owned_ignore.is_ignored(rel)
            })
            .map_err(|e| e.message)
        })
        .await
        .map_err(|e| format!("codebase_search task failed: {e}"))??
    };

    let mut redactions = 0usize;
    let mode_label = match result.mode {
        dc_index::SemanticIndexMode::Hybrid => "hybrid (FTS5 + vector + import-graph)",
        dc_index::SemanticIndexMode::Fts5Only => "fts5Only (FTS5 + symbol + import-graph)",
    };

    let mut out = format!(
        "codebase_search mode={mode_label} chunks={}/{} elapsed={}ms\n",
        result.embedded_chunks, result.total_chunks, result.elapsed_ms
    );
    if let Some(notice) = &result.notice {
        out.push_str(&format!("note: {notice}\n"));
    }
    if result.hits.is_empty() {
        out.push_str(&format!("No matches for '{query}'."));
    } else {
        for (idx, hit) in result.hits.iter().enumerate() {
            let (clean_snip, red) = redact_agent_secrets(&hit.snippet);
            redactions = redactions.saturating_add(red);
            let sym = hit.symbol_name.as_deref().unwrap_or("(block)");
            let vec_part = hit
                .vector_score
                .map(|v| format!(" vec={v:.3}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "\n[{}] {}:{}-{} {} (score={:.4}{vec_part}, reasons={})\n{}\n",
                idx + 1,
                hit.rel_path,
                hit.start_line,
                hit.end_line,
                sym,
                hit.score,
                hit.match_reasons.join(", "),
                clean_snip
            ));
        }
    }

    Ok((
        truncate_tool_output(&out),
        result.ignored_filtered as usize,
        redactions,
    ))
}

/// Searches workspace index (`dc-index` FTS5 + symbols).
pub fn execute_search_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if query.is_empty() {
        return Err("search_workspace requires a non-empty query".to_string());
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 50) as usize;
    let mut store = match index_db_path {
        Some(path) => WorkspaceIndexStore::open(path).map_err(|e| e.message)?,
        None => WorkspaceIndexStore::open_in_memory().map_err(|e| e.message)?,
    };
    if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 {
        let _ = store.index_workspace(workspace_root, None);
    }

    let mut excluded = 0usize;
    let mut redactions = 0usize;
    let mut lines = Vec::new();
    if let Ok(syms) = store.search_symbols(query, limit) {
        for sym in syms {
            if ignore_rules.is_ignored(&sym.rel_path) {
                excluded = excluded.saturating_add(1);
                continue;
            }
            lines.push(format!(
                "[symbol] {}:{} {} ({:?})",
                sym.rel_path, sym.line, sym.name, sym.kind
            ));
        }
    }
    if let Ok(hits) = store.search_fulltext(query, limit) {
        for hit in hits {
            if ignore_rules.is_ignored(&hit.rel_path) {
                excluded = excluded.saturating_add(1);
                continue;
            }
            let (clean_snip, red) = redact_agent_secrets(&hit.snippet);
            redactions = redactions.saturating_add(red);
            lines.push(format!("[match] {}: {}", hit.rel_path, clean_snip));
        }
    }
    let text = if lines.is_empty() {
        format!("No workspace index matches for '{query}'.")
    } else {
        truncate_tool_output(&lines.join("\n"))
    };
    Ok((text, excluded, redactions))
}

/// Executes `run_command` **exclusively** through the OS sandbox from Prompt 009
/// (`execute_in_sandbox` for foreground, [`BackgroundJobManager::spawn`] for `background: true`).
/// Never falls back to an unsandboxed `Command::new`.
pub async fn execute_sandboxed_command_v2(
    engine: &AgentSessionEngine,
    bg_jobs: &BackgroundJobManager,
    args: &Value,
) -> Result<String, String> {
    let program = args
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if program.is_empty() || program.contains('\0') {
        return Err("run_command requires a non-empty command program".to_string());
    }
    let cmd_args: Vec<String> = args
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let timeout_secs = args
        .get("timeout_secs")
        .or_else(|| args.get("timeoutSecs"))
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_COMMAND_TIMEOUT_SECS)
        .clamp(1, MAX_COMMAND_TIMEOUT_SECS);
    let background = args
        .get("background")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let policy = SandboxPolicy::new(engine.workspace_root(), Duration::from_secs(timeout_secs));
    if background {
        let snap = bg_jobs.spawn(&policy, program, &cmd_args).await?;
        let text = serde_json::to_string_pretty(&json!({
            "jobId": snap.job_id,
            "command": snap.command,
            "running": snap.running,
            "sandboxed": snap.sandboxed,
            "backend": snap.backend,
            "message": format!("Started sandboxed background job {}. Poll with get_command_output(job_id=\"{}\") or stop with stop_command.", snap.job_id, snap.job_id),
        }))
        .unwrap_or_else(|_| format!("Started background job {}", snap.job_id));
        return Ok(text);
    }

    let result = execute_in_sandbox(&policy, program, &cmd_args).await?;
    let combined = if result.stderr.trim().is_empty() {
        format!(
            "exit_code={} (sandboxed={}, backend={:?})\n{}",
            result.exit_code, result.sandboxed, result.backend, result.stdout
        )
    } else {
        format!(
            "exit_code={} (sandboxed={}, backend={:?})\nstdout:\n{}\nstderr:\n{}",
            result.exit_code, result.sandboxed, result.backend, result.stdout, result.stderr
        )
    };
    let (clean, _) = redact_agent_secrets(&combined);
    Ok(truncate_tool_output(&clean))
}

/// Polls output of a running or finished sandboxed background job (`get_command_output`).
pub async fn execute_get_command_output(
    bg_jobs: &BackgroundJobManager,
    args: &Value,
) -> Result<String, String> {
    let job_id = args
        .get("job_id")
        .or_else(|| args.get("jobId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if job_id.is_empty() {
        return Err("get_command_output requires a non-empty job_id".to_string());
    }
    let wait_ms = args
        .get("wait_ms")
        .or_else(|| args.get("waitMs"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(10_000);
    let snap = bg_jobs.get_output(job_id, wait_ms).await?;
    let (clean_stdout, _) = redact_agent_secrets(&snap.stdout);
    let (clean_stderr, _) = redact_agent_secrets(&snap.stderr);
    let mut out = format!(
        "job_id={} running={} exit_code={:?} killed={} sandboxed={}\n",
        snap.job_id, snap.running, snap.exit_code, snap.killed, snap.sandboxed
    );
    if !clean_stdout.is_empty() {
        out.push_str("stdout:\n");
        out.push_str(&clean_stdout);
        if !clean_stdout.ends_with('\n') {
            out.push('\n');
        }
    }
    if !clean_stderr.is_empty() {
        out.push_str("stderr:\n");
        out.push_str(&clean_stderr);
        if !clean_stderr.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(truncate_tool_output(&out))
}

/// Terminates a sandboxed background job (`stop_command`).
pub async fn execute_stop_command(
    bg_jobs: &BackgroundJobManager,
    args: &Value,
) -> Result<String, String> {
    let job_id = args
        .get("job_id")
        .or_else(|| args.get("jobId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if job_id.is_empty() {
        return Err("stop_command requires a non-empty job_id".to_string());
    }
    let snap = bg_jobs.kill(job_id).await?;
    Ok(format!(
        "Stopped background job {} (running={}, killed={}, exit_code={:?})",
        snap.job_id, snap.running, snap.killed, snap.exit_code
    ))
}

pub(super) fn collect_walk_files(
    workspace_root: &Path,
    start: &Path,
    ignore_rules: &AiIgnoreRules,
    glob_filter: Option<&str>,
    limit: usize,
    ignored_count: &mut usize,
) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if start.is_file() {
        if let Ok(rel) = start.strip_prefix(workspace_root) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ignore_rules.is_ignored(&rel_str) {
                *ignored_count = ignored_count.saturating_add(1);
            } else if matches_optional_glob(glob_filter, &rel_str) {
                out.push((rel_str, start.to_path_buf()));
            }
        }
        return out;
    }

    let mut stack = vec![start.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        // Push directories in reverse so popping visits them in deterministic sorted order.
        let mut subdirs = Vec::new();
        for child in children {
            if out.len() >= limit {
                break;
            }
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular" | ".venv"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Ok(rel) = child.strip_prefix(workspace_root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ignore_rules.is_ignored(&rel_str) {
                *ignored_count = ignored_count.saturating_add(1);
                continue;
            }
            if meta.is_dir() {
                subdirs.push(child);
            } else if meta.is_file() && matches_optional_glob(glob_filter, &rel_str) {
                out.push((rel_str, child));
            }
        }
        for sub in subdirs.into_iter().rev() {
            stack.push(sub);
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub(super) fn matches_optional_glob(glob_filter: Option<&str>, rel_path: &str) -> bool {
    let Some(pat) = glob_filter else {
        return true;
    };
    if glob_match(pat, rel_path) {
        return true;
    }
    if !pat.contains('/')
        && let Some(base) = rel_path.rsplit('/').next()
    {
        return glob_match(pat, base);
    }
    false
}

pub(crate) fn truncate_tool_output(text: &str) -> String {
    if text.chars().count() <= MAX_TOOL_OUTPUT_CHARS {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
        format!("{truncated}\n... [truncated]")
    }
}

/// Helper to validate 1-based LSP coordinates from tool arguments.
pub(crate) fn parse_line_col_args(args: &Value) -> Result<(String, u32, u32), String> {
    let path = args
        .get("path")
        .or_else(|| args.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if path.is_empty() {
        return Err("Tool requires a non-empty workspace-relative 'path'".to_string());
    }
    let line = args
        .get("line")
        .and_then(Value::as_u64)
        .filter(|&v| v >= 1)
        .ok_or_else(|| "Tool requires a 1-based integer 'line'".to_string())? as u32;
    let column =
        args.get("column")
            .and_then(Value::as_u64)
            .filter(|&v| v >= 1)
            .ok_or_else(|| "Tool requires a 1-based integer 'column'".to_string())? as u32;
    Ok((normalize_rel_path(path), line, column))
}

/// Helper returning a `DcError` when an invalid path escapes the workspace.
pub fn ensure_confined_workspace_path(workspace_root: &Path, rel: &str) -> DcResult<PathBuf> {
    let norm = normalize_rel_path(rel);
    if norm.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Relative workspace path must not be empty",
        ));
    }
    dc_core::resolve_confined_relative_path(workspace_root, Path::new(&norm))
}
