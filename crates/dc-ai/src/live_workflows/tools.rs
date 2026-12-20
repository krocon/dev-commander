use super::{MAX_QA_CITATIONS, MAX_SNIPPET_CHARS, MAX_TOOL_OUTPUT_CHARS};
use crate::agent::{
    AiCodeReviewFinding, AiIgnoreRules, CodeCitation, ReviewCategory, ReviewSeverity,
    redact_agent_secrets,
};
use crate::agent_tools::execute_codebase_search;
use crate::models::AiUsageMetrics;
use crate::transport::LlmToolSpec;
use dc_core::DcResult;
use dc_index::WorkspaceIndexStore;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

// ---------------------------------------------------------------------------
// Internal Tool & Retrieval Helpers
// ---------------------------------------------------------------------------

/// Read-only workspace inspection tools exposed to AI Chat (strictly zero file writes or shell execution).
pub fn builtin_chat_read_tool_specs() -> Vec<LlmToolSpec> {
    vec![
        LlmToolSpec {
            name: "read_file".to_string(),
            description: "Reads a workspace-relative file (respects .dcaiignore/.aiignore and redacts secrets). Supports optional 1-based start_line and end_line.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative file path" },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "end_line": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        },
        LlmToolSpec {
            name: "codebase_search".to_string(),
            description: "Hybrid semantic + FTS5 + import-graph code search across Tree-sitter chunks (respects .dcaiignore/.aiignore and redacts secrets).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Natural-language or symbol query" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 30 },
                    "path_prefix": { "type": "string" },
                    "context_files": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "search_workspace".to_string(),
            description: "Searches workspace files and code symbols via dc-index FTS5 & symbol index.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query text or symbol name" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "list_symbols".to_string(),
            description: "Lists indexed code symbols (functions, structs, classes, interfaces) matching an optional query or workspace-relative file_path.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional symbol name filter" },
                    "file_path": { "type": "string", "description": "Optional workspace-relative file path filter" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }),
        },
    ]
}

pub(super) fn summarize_chat_tool_invocation(name: &str, args: &Value) -> String {
    match name {
        "read_file" => {
            let p = args.get("path").and_then(Value::as_str).unwrap_or("");
            format!("read_file({p})")
        }
        "codebase_search" => {
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            format!("codebase_search(\"{q}\")")
        }
        "search_workspace" => {
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            format!("search_workspace(\"{q}\")")
        }
        "list_symbols" => {
            let q = args
                .get("query")
                .or_else(|| args.get("file_path"))
                .or_else(|| args.get("filePath"))
                .and_then(Value::as_str)
                .unwrap_or("*");
            format!("list_symbols({q})")
        }
        other => other.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_chat_read_tool(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    embed_config: Option<&dc_index::EmbeddingConfig>,
    embed_api_key: Option<&str>,
    name: &str,
    args: &Value,
    excluded_by_ignore: &mut usize,
    redacted_secrets: &mut usize,
) -> Result<String, String> {
    match name {
        "codebase_search" => {
            match execute_codebase_search(
                workspace_root,
                ignore_rules,
                index_db_path,
                embed_config,
                embed_api_key,
                args,
            )
            .await
            {
                Ok((out, ignored_cnt, red)) => {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                    *redacted_secrets = redacted_secrets.saturating_add(red);
                    Ok(out)
                }
                Err(e) => Err(e),
            }
        }
        "read_file" => {
            let rel_path = args
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if rel_path.is_empty() {
                return Err("read_file requires a non-empty path".to_string());
            }
            if ignore_rules.is_ignored(rel_path) {
                *excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                return Err("File excluded by .dcaiignore / .aiignore".to_string());
            }
            let abs = dc_core::resolve_confined_relative_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let raw = fs::read_to_string(&abs)
                .map_err(|err| format!("Failed to read '{rel_path}': {err}"))?;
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

            let sliced = if start_line.is_some() || end_line.is_some() {
                let start = start_line.unwrap_or(1);
                let end = end_line.unwrap_or(usize::MAX);
                raw.lines()
                    .enumerate()
                    .filter_map(|(idx, line)| {
                        let line_no = idx + 1;
                        (line_no >= start && line_no <= end).then(|| format!("{line_no}: {line}"))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                raw
            };
            let (clean, red) = redact_agent_secrets(&sliced);
            *redacted_secrets = redacted_secrets.saturating_add(red);
            Ok(truncate_tool_output(&clean))
        }
        "search_workspace" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(15) as usize;
            match search_workspace_with_index(
                workspace_root,
                ignore_rules,
                index_db_path,
                query,
                limit.clamp(1, 50),
            ) {
                Ok((hits_text, ignored_cnt, red)) => {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                    *redacted_secrets = redacted_secrets.saturating_add(red);
                    Ok(truncate_tool_output(&hits_text))
                }
                Err(e) => Err(e.message),
            }
        }
        "list_symbols" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let file_filter = args
                .get("file_path")
                .or_else(|| args.get("filePath"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(40) as usize;
            match list_workspace_symbols(
                workspace_root,
                ignore_rules,
                index_db_path,
                query,
                file_filter,
                limit.clamp(1, 100),
            ) {
                Ok((sym_text, ignored_cnt)) => {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(ignored_cnt);
                    Ok(truncate_tool_output(&sym_text))
                }
                Err(e) => Err(e.message),
            }
        }
        other => Err(format!(
            "Tool '{other}' is not allowed in read-only AI Chat mode (only read_file, codebase_search, search_workspace, list_symbols are permitted)."
        )),
    }
}

fn list_workspace_symbols(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    query: &str,
    file_filter: Option<&str>,
    limit: usize,
) -> DcResult<(String, usize)> {
    let store = open_or_build_index(workspace_root, index_db_path)?;
    let normalized_filter = file_filter.map(|f| f.replace('\\', "/"));
    let syms = store.search_symbols(query, limit.saturating_mul(2).max(limit))?;
    let mut excluded = 0usize;
    let mut lines = Vec::new();
    for sym in syms {
        if ignore_rules.is_ignored(&sym.rel_path) {
            excluded = excluded.saturating_add(1);
            continue;
        }
        if let Some(ref f) = normalized_filter
            && !sym.rel_path.replace('\\', "/").ends_with(f.as_str())
        {
            continue;
        }
        lines.push(format!(
            "{}:{} {} ({:?})",
            sym.rel_path, sym.line, sym.name, sym.kind
        ));
        if lines.len() >= limit {
            break;
        }
    }
    if lines.is_empty() {
        Ok(("No matching workspace symbols found.".to_string(), excluded))
    } else {
        Ok((lines.join("\n"), excluded))
    }
}

fn open_or_build_index(
    workspace_root: &Path,
    index_db_path: Option<&Path>,
) -> DcResult<WorkspaceIndexStore> {
    let mut store = match index_db_path {
        Some(path) => WorkspaceIndexStore::open(path)?,
        None => WorkspaceIndexStore::open_in_memory()?,
    };
    let stats = store.stats()?;
    if stats.indexed_files == 0 {
        let _ = store.index_workspace(workspace_root, None)?;
    }
    Ok(store)
}

pub(super) fn retrieve_verified_citations(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    question: &str,
) -> DcResult<(Vec<CodeCitation>, usize, usize)> {
    let store = open_or_build_index(workspace_root, index_db_path)?;
    let keywords = extract_keywords(question);
    let mut excluded_by_ignore = 0usize;
    let mut redacted_secrets = 0usize;
    let mut seen_keys: BTreeSet<(String, u32)> = BTreeSet::new();
    let mut citations: Vec<CodeCitation> = Vec::new();

    // Count ignored files present in the index so token budget accounting stays transparent.
    if let Ok(indexed_files) = store.list_files() {
        for f in &indexed_files {
            if ignore_rules.is_ignored(&f.rel_path) {
                excluded_by_ignore = excluded_by_ignore.saturating_add(1);
            }
        }
    }

    for kw in &keywords {
        if let Ok(sym_hits) = store.search_symbols(kw, 12) {
            for hit in sym_hits {
                if ignore_rules.is_ignored(&hit.rel_path) {
                    continue;
                }
                if seen_keys.insert((hit.rel_path.clone(), hit.line))
                    && let Some((line_text, red)) =
                        read_verified_line(workspace_root, &hit.rel_path, hit.line)
                {
                    redacted_secrets = redacted_secrets.saturating_add(red);
                    citations.push(CodeCitation {
                        file_path: hit.rel_path,
                        line: hit.line,
                        snippet: line_text,
                    });
                }
            }
        }
        if let Ok(ft_hits) = store.search_fulltext(kw, 12) {
            for hit in ft_hits {
                if ignore_rules.is_ignored(&hit.rel_path) {
                    continue;
                }
                if let Some((line_no, snippet, red)) =
                    find_keyword_line(workspace_root, &hit.rel_path, kw)
                    && seen_keys.insert((hit.rel_path.clone(), line_no))
                {
                    redacted_secrets = redacted_secrets.saturating_add(red);
                    citations.push(CodeCitation {
                        file_path: hit.rel_path,
                        line: line_no,
                        snippet,
                    });
                }
            }
        }
    }

    citations.truncate(MAX_QA_CITATIONS);
    Ok((citations, excluded_by_ignore, redacted_secrets))
}

fn search_workspace_with_index(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    query: &str,
    limit: usize,
) -> DcResult<(String, usize, usize)> {
    let store = open_or_build_index(workspace_root, index_db_path)?;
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

    if lines.is_empty() {
        Ok((
            format!("No workspace index matches for '{query}'."),
            excluded,
            redactions,
        ))
    } else {
        Ok((lines.join("\n"), excluded, redactions))
    }
}

fn read_verified_line(workspace_root: &Path, rel_path: &str, line: u32) -> Option<(String, usize)> {
    let abs = dc_core::resolve_confined_relative_path(workspace_root, Path::new(rel_path)).ok()?;
    let raw = fs::read_to_string(&abs).ok()?;
    let idx = line.saturating_sub(1) as usize;
    let found = raw.lines().nth(idx)?;
    let (clean, red) = redact_agent_secrets(found.trim());
    Some((clean.chars().take(MAX_SNIPPET_CHARS).collect(), red))
}

fn find_keyword_line(
    workspace_root: &Path,
    rel_path: &str,
    keyword: &str,
) -> Option<(u32, String, usize)> {
    let abs = dc_core::resolve_confined_relative_path(workspace_root, Path::new(rel_path)).ok()?;
    let raw = fs::read_to_string(&abs).ok()?;
    let kw_lower = keyword.to_ascii_lowercase();
    for (idx, line) in raw.lines().enumerate() {
        if line.to_ascii_lowercase().contains(&kw_lower) {
            let (clean, red) = redact_agent_secrets(line.trim());
            return Some((
                (idx + 1) as u32,
                clean.chars().take(MAX_SNIPPET_CHARS).collect(),
                red,
            ));
        }
    }
    None
}

fn extract_keywords(question: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "where", "what", "when", "which", "does", "from", "into", "with", "this", "that", "have",
        "about", "how", "the", "and", "for", "are", "was", "were", "can", "you",
    ];
    let mut kws: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 3 && !STOP.contains(&s.as_str()))
        .collect();
    kws.sort();
    kws.dedup();
    kws
}

pub(super) fn extract_code_from_markdown(text: &str) -> String {
    let trimmed = text.trim();
    if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after[body_start..];
        if let Some(end) = body.rfind("```") {
            return body[..end].trim_end_matches('\n').to_string();
        }
    }
    trimmed.to_string()
}

pub(super) fn detect_secret_findings(
    diff_or_code: &str,
    file_path: &str,
) -> Vec<AiCodeReviewFinding> {
    let mut findings = Vec::new();
    for (idx, line) in diff_or_code.lines().enumerate() {
        let (_, hits) = redact_agent_secrets(line);
        if hits > 0 {
            findings.push(AiCodeReviewFinding {
                id: format!("rev-sec-{}", idx + 1),
                file_path: file_path.to_string(),
                line: (idx + 1) as u32,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::Critical,
                title: "Hardcoded secret or private key detected".to_string(),
                message: "Credential or private key literal detected; move secrets to environment variables or OS keyring.".to_string(),
                suggested_fix: Some("Load credential from environment variable or OS keyring".to_string()),
                dismissed: false,
            });
        }
    }
    findings
}

pub(super) fn parse_llm_review_findings(raw: &str, default_file: &str) -> Vec<AiCodeReviewFinding> {
    let json_text = extract_code_from_markdown(raw);
    let parsed: Option<Vec<Value>> = serde_json::from_str(&json_text).ok().or_else(|| {
        let start = json_text.find('[')?;
        let end = json_text.rfind(']')?;
        serde_json::from_str(&json_text[start..=end]).ok()
    });
    let Some(items) = parsed else {
        return Vec::new();
    };

    items
        .into_iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let title = item.get("title")?.as_str()?.trim().to_string();
            let (clean_title, _) = redact_agent_secrets(&title);
            let message_raw = item
                .get("message")
                .or_else(|| item.get("description"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let (clean_message, _) = redact_agent_secrets(message_raw);
            let file = item
                .get("filePath")
                .or_else(|| item.get("file_path"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default_file)
                .to_string();
            let line = item.get("line").and_then(Value::as_u64).unwrap_or(1).max(1) as u32;
            let category = match item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("maintainability")
                .to_ascii_lowercase()
                .as_str()
            {
                "bug" => ReviewCategory::Bug,
                "security" => ReviewCategory::Security,
                "performance" => ReviewCategory::Performance,
                "missingtest" | "missing_test" => ReviewCategory::MissingTest,
                _ => ReviewCategory::Maintainability,
            };
            let severity = match item
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("medium")
                .to_ascii_lowercase()
                .as_str()
            {
                "critical" => ReviewSeverity::Critical,
                "high" => ReviewSeverity::High,
                "low" => ReviewSeverity::Low,
                _ => ReviewSeverity::Medium,
            };
            let suggested_fix = item
                .get("suggestedFix")
                .or_else(|| item.get("suggested_fix"))
                .and_then(Value::as_str)
                .map(|s| redact_agent_secrets(s.trim()).0)
                .filter(|s| !s.is_empty());

            Some(AiCodeReviewFinding {
                id: format!("rev-llm-{}", idx + 1),
                file_path: file,
                line,
                category,
                severity,
                title: clean_title,
                message: clean_message,
                suggested_fix,
                dismissed: false,
            })
        })
        .collect()
}

pub(super) fn parse_terminal_command_json(raw: &str, goal: &str) -> (String, String) {
    let cleaned = extract_code_from_markdown(raw);
    let parsed: Option<Value> = serde_json::from_str(&cleaned).ok().or_else(|| {
        let start = cleaned.find('{')?;
        let end = cleaned.rfind('}')?;
        serde_json::from_str(&cleaned[start..=end]).ok()
    });
    if let Some(val) = parsed
        && let Some(cmd) = val
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        let explanation = val
            .get("explanation")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("AI-generated shell command for your goal.")
            .to_string();
        return (cmd.to_string(), explanation);
    }
    let first_line = cleaned
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    (
        first_line,
        format!("AI-generated command for goal: {}", goal.trim()),
    )
}

pub(super) fn truncate_tool_output(text: &str) -> String {
    if text.chars().count() <= MAX_TOOL_OUTPUT_CHARS {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
        format!("{truncated}\n... [truncated]")
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn finalize_usage_detailed(
    input: u64,
    output: u64,
    cache_create: u64,
    cache_read: u64,
    thinking: u64,
    total: u64,
    cost: Option<f64>,
) -> AiUsageMetrics {
    AiUsageMetrics {
        input_tokens: (input > 0).then_some(input),
        output_tokens: (output > 0).then_some(output),
        total_tokens: (total > 0).then_some(total),
        cache_creation_input_tokens: (cache_create > 0).then_some(cache_create),
        cache_read_input_tokens: (cache_read > 0).then_some(cache_read),
        thinking_tokens: (thinking > 0).then_some(thinking),
        estimated_cost_usd: cost,
        cost_known: cost.is_some(),
    }
}
