//! Remote workspace tool-execution bridge for the built-in AI Agent (`crates/dc-ai`).
//!
//! When connected to a remote `dc-server`, LLM API keys remain strictly local in the OS
//! Keychain and LLM HTTP requests originate from the local client, while workspace tools
//! (`read_file`, `grep`, `glob`, `list_files`, `search_workspace`, `codebase_search`,
//! `edit_file`, `write_file`, `run_command`, `get_command_output`, `stop_command`) execute
//! on the remote target via [`AgentToolHost::execute_remote_tool`].

use crate::agent::{AgentSessionEngine, AiFilePatch};
use crate::agent_loop::ReadToolOutcome;
use crate::agent_tools::{
    AgentToolHost, PreparedStagedEdit, execute_sandboxed_command_v2, execute_stop_command,
    format_unified_diff_preview, normalize_rel_path, prepare_edit_file, prepare_write_file,
};
use crate::sandbox::BackgroundJobManager;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;

/// Outcome returned by [`AgentToolHost::execute_remote_tool`].
#[derive(Debug, Clone)]
pub struct RemoteToolOutput {
    pub output: String,
    pub ignored_count: usize,
    pub redactions: usize,
    pub touched_path: Option<String>,
    pub staged_edit: Option<PreparedStagedEdit>,
}

const REMOTE_READ_TOOLS: &[&str] = &[
    "read_file",
    "grep",
    "glob",
    "list_files",
    "list_symbols",
    "search_workspace",
    "codebase_search",
    "get_command_output",
];

pub(crate) async fn try_execute_remote_read_tool(
    tool_host: &dyn AgentToolHost,
    tool_name: &str,
    arguments: &Value,
    staged_patches: &BTreeMap<String, AiFilePatch>,
) -> Option<ReadToolOutcome> {
    if !REMOTE_READ_TOOLS.contains(&tool_name) {
        return None;
    }
    let fut = tool_host.execute_remote_tool(tool_name, arguments, staged_patches)?;
    match fut.await {
        Ok(res) => Some(ReadToolOutcome {
            result: Ok(res.output),
            ignored: res.ignored_count,
            redactions: res.redactions,
            touched_path: res.touched_path,
            subagent_usage: None,
        }),
        Err(err) => Some(ReadToolOutcome {
            result: Err(err),
            ignored: 0,
            redactions: 0,
            touched_path: None,
            subagent_usage: None,
        }),
    }
}

pub(crate) async fn prepare_edit_file_or_remote(
    tool_host: &dyn AgentToolHost,
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    arguments: &Value,
) -> Result<PreparedStagedEdit, String> {
    if let Some(fut) = tool_host.execute_remote_tool("edit_file", arguments, staged_patches) {
        let res = fut.await?;
        return res.staged_edit.ok_or_else(|| {
            "Remote edit_file did not return a prepared staged edit patch".to_string()
        });
    }
    prepare_edit_file(engine, staged_patches, arguments)
}

pub(crate) async fn prepare_write_file_or_remote(
    tool_host: &dyn AgentToolHost,
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    arguments: &Value,
) -> Result<PreparedStagedEdit, String> {
    if let Some(fut) = tool_host.execute_remote_tool("write_file", arguments, staged_patches) {
        let res = fut.await?;
        return res.staged_edit.ok_or_else(|| {
            "Remote write_file did not return a prepared staged edit patch".to_string()
        });
    }
    prepare_write_file(engine, staged_patches, arguments)
}

pub(crate) async fn execute_command_or_remote(
    tool_host: &dyn AgentToolHost,
    engine: &AgentSessionEngine,
    bg_jobs: &BackgroundJobManager,
    tool_name: &str,
    arguments: &Value,
) -> Result<String, String> {
    let empty_patches = BTreeMap::new();
    if let Some(fut) = tool_host.execute_remote_tool(tool_name, arguments, &empty_patches) {
        return fut.await.map(|r| r.output);
    }
    match tool_name {
        "run_command" => execute_sandboxed_command_v2(engine, bg_jobs, arguments).await,
        "stop_command" => execute_stop_command(bg_jobs, arguments).await,
        other => Err(format!("Unsupported command tool '{other}'")),
    }
}

pub(crate) async fn prepare_legacy_propose_edit_or_remote(
    tool_host: Option<&dyn AgentToolHost>,
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(AiFilePatch, String, String), String> {
    let empty_patches = BTreeMap::new();
    if let Some(host) = tool_host
        && let Some(fut) = host.execute_remote_tool("propose_edit", args, &empty_patches)
    {
        let res = fut.await?;
        let staged = res.staged_edit.ok_or_else(|| {
            "Remote propose_edit did not return a prepared staged edit patch".to_string()
        })?;
        return Ok((staged.patch, staged.diff_preview, staged.summary_msg));
    }
    prepare_legacy_propose_edit(engine, args)
}

pub(crate) fn prepare_legacy_propose_edit(
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(AiFilePatch, String, String), String> {
    let file_path = args
        .get("file_path")
        .or_else(|| args.get("filePath"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let proposed = args
        .get("proposed_content")
        .or_else(|| args.get("proposedContent"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if file_path.is_empty() {
        return Err("propose_edit requires a non-empty file_path".to_string());
    }
    let rel = normalize_rel_path(file_path);
    if engine.is_path_ignored(&rel) {
        return Err("Refusing to edit file excluded by .dcaiignore / .aiignore".to_string());
    }
    let abs = engine.resolve_confined_path(&rel).map_err(|e| e.message)?;
    let original = if abs.is_file() {
        fs::read_to_string(&abs).unwrap_or_default()
    } else {
        String::new()
    };
    let patch = AiFilePatch::from_contents(rel, original, proposed.to_string());
    let diff_preview = format_unified_diff_preview(&patch);
    let msg = format!(
        "Staged patch for {} (+{} / -{}, {} hunk(s))",
        patch.file_path,
        patch.added_lines,
        patch.removed_lines,
        patch.hunks.len()
    );
    Ok((patch, diff_preview, msg))
}
