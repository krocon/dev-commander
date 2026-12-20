use crate::agent::{
    AgentCheckpoint, AgentPlanStep, AgentSessionEngine, AgentStepStatus, AgentToolCall,
    AgentToolKind, AiChangeSet, AiFilePatch, estimate_tokens,
};
use crate::agent_session::{
    AgentBudgetConfig, AgentBudgetStatus, AgentMode, AgentPlanState, AgentSessionStatus,
    AgentTranscriptEntry, PersistedAgentSession, now_epoch_ms,
};
use crate::agent_tools::{map_tool_name_to_kind, normalize_rel_path};
use crate::models::{
    AiUsageMetrics, ApiProviderConfig, ChatContentBlock, ChatMessage, LlmToolCallRequest,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const COMPACTION_KEEP_RECENT_MESSAGES: usize = 4;
const COMPACTION_MIN_TOOL_RESULT_CHARS: usize = 400;
const COMPACTION_HEAD_CHARS: usize = 160;
const COMPACTION_TAIL_CHARS: usize = 80;

/// Ensures every Assistant message appended to `messages` has protocol-valid structured blocks:
/// preserves Thinking / RedactedThinking / Text / ToolUse verbatim and guarantees 1:1 presence
/// of every emitted [`LlmToolCallRequest`].
pub(crate) fn ensure_protocol_valid_assistant_blocks(
    raw_blocks: &[ChatContentBlock],
    assistant_text: &str,
    tool_calls: &[LlmToolCallRequest],
) -> Vec<ChatContentBlock> {
    let mut blocks = raw_blocks.to_vec();
    let existing_tool_ids: BTreeSet<String> = blocks
        .iter()
        .filter_map(|b| match b {
            ChatContentBlock::ToolUse { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    for call in tool_calls {
        if !existing_tool_ids.contains(&call.id) {
            blocks.push(ChatContentBlock::ToolUse {
                id: call.id.clone(),
                name: call.name.clone(),
                input: call.arguments.clone(),
                thought_signature: call.thought_signature.clone(),
            });
        }
    }
    if blocks.is_empty() && !assistant_text.is_empty() {
        blocks.push(ChatContentBlock::Text {
            text: assistant_text.to_string(),
        });
    }
    blocks
}

/// Compacts older large `ToolResult` blocks when the estimated prompt approaches the model
/// context window, while preserving:
/// - the stable system/rules/tools prefix (untouched for prompt caching),
/// - message 0 (original user goal),
/// - the most recent turns verbatim, and
/// - exact 1:1 `ToolUse` / `ToolResult` ID pairing and `Thinking` / `RedactedThinking` blocks.
pub fn compact_history_if_needed(
    messages: &mut [ChatMessage],
    system_tokens: usize,
    tool_tokens: usize,
    context_window: usize,
    trigger_ratio: f64,
) -> Option<(usize, usize)> {
    if context_window == 0 || messages.len() <= COMPACTION_KEEP_RECENT_MESSAGES + 1 {
        return None;
    }
    let threshold = ((context_window as f64) * trigger_ratio).round() as usize;
    let before_total = system_tokens
        .saturating_add(tool_tokens)
        .saturating_add(estimate_messages_tokens(messages));
    if before_total <= threshold {
        return None;
    }

    let compact_end = messages
        .len()
        .saturating_sub(COMPACTION_KEEP_RECENT_MESSAGES);
    let mut compacted_blocks = 0usize;
    let mut saved_tokens = 0usize;

    for msg in &mut messages[1..compact_end] {
        for block in &mut msg.blocks {
            if let ChatContentBlock::ToolResult {
                tool_name, content, ..
            } = block
                && content.chars().count() > COMPACTION_MIN_TOOL_RESULT_CHARS
                && !content.starts_with("[compacted tool output:")
            {
                let old_tokens = estimate_tokens(content);
                let orig_chars = content.chars().count();
                let head: String = content.chars().take(COMPACTION_HEAD_CHARS).collect();
                let tail: String = content
                    .chars()
                    .rev()
                    .take(COMPACTION_TAIL_CHARS)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                let name_label = tool_name.as_deref().unwrap_or("tool");
                *content = format!(
                    "[compacted tool output: {name_label}, original {orig_chars} chars]\n{head}\n...\n{tail}"
                );
                let new_tokens = estimate_tokens(content);
                saved_tokens = saved_tokens.saturating_add(old_tokens.saturating_sub(new_tokens));
                compacted_blocks = compacted_blocks.saturating_add(1);
            }
        }
    }

    if compacted_blocks > 0 {
        Some((compacted_blocks, saved_tokens))
    } else {
        None
    }
}

pub(super) fn estimate_messages_tokens(messages: &[ChatMessage]) -> usize {
    let mut total = 0usize;
    for msg in messages {
        if msg.blocks.is_empty() {
            total = total.saturating_add(estimate_tokens(&msg.content));
        } else {
            for blk in &msg.blocks {
                match blk {
                    ChatContentBlock::Text { text } => {
                        total = total.saturating_add(estimate_tokens(text));
                    }
                    ChatContentBlock::Thinking { thinking, .. } => {
                        total = total.saturating_add(estimate_tokens(thinking));
                    }
                    ChatContentBlock::RedactedThinking { data } => {
                        total = total.saturating_add(estimate_tokens(data));
                    }
                    ChatContentBlock::ToolUse { name, input, .. } => {
                        total = total
                            .saturating_add(estimate_tokens(name))
                            .saturating_add(estimate_tokens(&input.to_string()));
                    }
                    ChatContentBlock::ToolResult { content, .. } => {
                        total = total.saturating_add(estimate_tokens(content));
                    }
                }
            }
        }
    }
    total
}

pub(super) fn build_agent_v2_system_prompt(
    workspace_root: &Path,
    workspace_trusted: bool,
    mode: AgentMode,
    read_only_subagent: bool,
) -> String {
    if read_only_subagent {
        return format!(
            "You are a focused, read-only research subagent inside Dev Commander for workspace `{}`. \
             Inspect files and symbols using read-only tools (`read_file`, `grep`, `glob`, `search_workspace`, `get_diagnostics`, `find_references`, `go_to_definition`, `git_status`, `git_diff`). \
             Return a concise, accurate summary grounded strictly in what you read. Do not fabricate code or attempt modifications.",
            workspace_root.display()
        );
    }

    match mode {
        AgentMode::Plan => format!(
            "You are Dev Commander's autonomous IDE coding agent operating in PLAN MODE (strictly read-only) on workspace `{}` (trusted: {}). \
             Inspect the codebase with read-only tools (`read_file`, `grep`, `glob`, `search_workspace`, `list_files`, `get_diagnostics`, `find_references`, `go_to_definition`, `git_status`, `git_diff`, `task`). \
             Do NOT attempt to edit files or run commands while in Plan Mode. \
             Once you understand the task, call `submit_plan` with a clear summary and concrete numbered steps for user approval before execution.",
            workspace_root.display(),
            workspace_trusted
        ),
        AgentMode::Execute => format!(
            "You are Dev Commander's autonomous IDE coding agent operating in EXECUTE MODE on workspace `{}` (trusted: {}). \
             Use `read_file` (with `start_line`/`end_line` for large files), `grep`, `glob`, `search_workspace`, and IDE LSP/Git tools to inspect code accurately. \
             Use `edit_file` (exact unique `old_string`/`new_string` replacement, or `replace_all: true`) to modify existing files and `write_file` to create new files; all edits are staged cleanly in the IDE Diff Review queue for user review. \
             Use `rename_symbol` for semantic cross-file renames, `run_tests` for structured workspace test runs, `run_command` (sandboxed, foreground or `background: true` + `get_command_output`/`stop_command`) for verification, and `task` to delegate isolated read-only research. \
             Never invent file contents you have not read. Follow all workspace project rules (`AGENTS.md`/`CLAUDE.md`/`GEMINI.md`).",
            workspace_root.display(),
            workspace_trusted
        ),
    }
}

pub(super) fn parse_submitted_plan(args: &Value) -> (String, Vec<AgentPlanStep>) {
    let summary = args
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Proposed implementation plan")
        .to_string();

    let mut steps = Vec::new();
    if let Some(arr) = args.get("steps").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Implementation step")
                .to_string();
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let tool = item
                .get("tool")
                .and_then(Value::as_str)
                .map(map_tool_name_to_kind);
            steps.push(AgentPlanStep {
                id: format!("plan-step-{}", idx + 1),
                title,
                status: AgentStepStatus::Pending,
                tool,
                detail,
            });
        }
    }
    if steps.is_empty() {
        steps.push(AgentPlanStep {
            id: "plan-step-1".to_string(),
            title: summary.clone(),
            status: AgentStepStatus::Pending,
            tool: None,
            detail: None,
        });
    }
    (summary, steps)
}

pub(super) fn derive_plan_steps_from_text(text: &str) -> Vec<AgentPlanStep> {
    let mut steps = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let cleaned = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| {
                let (num, rest) = trimmed.split_once(". ")?;
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    Some(rest)
                } else {
                    None
                }
            });
        if let Some(item) = cleaned {
            let title = item.trim();
            if !title.is_empty() {
                steps.push(AgentPlanStep {
                    id: format!("plan-step-{}", steps.len() + 1),
                    title: title.chars().take(160).collect(),
                    status: AgentStepStatus::Pending,
                    tool: None,
                    detail: None,
                });
            }
        }
        if steps.len() >= 12 {
            break;
        }
    }
    if steps.is_empty() {
        steps.push(AgentPlanStep {
            id: "plan-step-1".to_string(),
            title: text
                .trim()
                .lines()
                .next()
                .unwrap_or("Execute approved plan")
                .chars()
                .take(140)
                .collect(),
            status: AgentStepStatus::Pending,
            tool: None,
            detail: Some(text.trim().to_string()),
        });
    }
    steps
}

pub(super) fn format_plan_approval_message(plan: &[AgentPlanStep]) -> String {
    let list = plan
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}. {}", i + 1, s.title))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Plan approved by user. You are now in Execute mode with write and command tools enabled. Proceed to execute the approved plan:\n{list}"
    )
}

pub(super) fn build_change_set(
    title: &str,
    turns: usize,
    staged_patches: &BTreeMap<String, AiFilePatch>,
) -> AiChangeSet {
    let files: Vec<AiFilePatch> = staged_patches.values().cloned().collect();
    AiChangeSet::new(
        title.to_string(),
        format!(
            "Proposed {} file edit(s) across {turns} turn(s)",
            files.len()
        ),
        files,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_persisted_session(
    session_id: &str,
    workspace_root: &Path,
    title: &str,
    created_at_ms: u64,
    provider_config: &ApiProviderConfig,
    mode: AgentMode,
    plan_state: AgentPlanState,
    status: AgentSessionStatus,
    messages: &[ChatMessage],
    transcript: &[AgentTranscriptEntry],
    plan: &[AgentPlanStep],
    proposed_plan_summary: &Option<String>,
    tool_calls: &[AgentToolCall],
    staged_patches: &BTreeMap<String, AiFilePatch>,
    usage: AiUsageMetrics,
    budget_config: &AgentBudgetConfig,
    budget_status: &AgentBudgetStatus,
    checkpoints: &[AgentCheckpoint],
    blocked_tools: &[AgentToolKind],
    touched_files: &BTreeSet<String>,
) -> PersistedAgentSession {
    PersistedAgentSession {
        id: session_id.to_string(),
        workspace_root: workspace_root.to_string_lossy().into_owned(),
        title: title.to_string(),
        created_at_ms,
        updated_at_ms: now_epoch_ms(),
        provider_id: Some(provider_config.id.clone()),
        model: Some(provider_config.model.clone()),
        mode,
        plan_state,
        status,
        messages: messages.to_vec(),
        transcript: transcript.to_vec(),
        plan: plan.to_vec(),
        proposed_plan_summary: proposed_plan_summary.clone(),
        tool_calls: tool_calls.to_vec(),
        change_set: (!staged_patches.is_empty())
            .then(|| build_change_set(title, budget_status.turns, staged_patches)),
        usage,
        budget_config: budget_config.clone(),
        budget_status: budget_status.clone(),
        checkpoints: checkpoints.to_vec(),
        blocked_tools: blocked_tools.to_vec(),
        touched_files: touched_files.iter().cloned().collect(),
    }
}

pub(super) fn truncate_inline(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push_str("...");
        s
    }
}

pub(super) fn finalize_usage_detailed(
    input: u64,
    output: u64,
    cache_create: u64,
    cache_read: u64,
    thinking: u64,
    total_sum: u64,
    cost: Option<f64>,
) -> AiUsageMetrics {
    let total = if total_sum > 0 {
        Some(total_sum)
    } else if input > 0 || output > 0 || cache_create > 0 || cache_read > 0 {
        Some(
            input
                .saturating_add(output)
                .saturating_add(cache_create)
                .saturating_add(cache_read),
        )
    } else {
        None
    };
    AiUsageMetrics {
        input_tokens: (input > 0).then_some(input),
        output_tokens: (output > 0).then_some(output),
        total_tokens: total,
        cache_creation_input_tokens: (cache_create > 0).then_some(cache_create),
        cache_read_input_tokens: (cache_read > 0).then_some(cache_read),
        thinking_tokens: (thinking > 0).then_some(thinking),
        estimated_cost_usd: cost,
        cost_known: cost.is_some(),
    }
}

/// Filters `<rel_path>:<line>:<col>...` lines (diagnostics, references, definitions)
/// removing any entry whose workspace-relative path matches `.dcaiignore` / `.aiignore`.
pub(super) fn filter_ignored_path_prefixed_lines(
    raw: &str,
    engine: &AgentSessionEngine,
) -> (String, usize) {
    let mut kept = Vec::new();
    let mut ignored = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        let path_candidate = trimmed
            .split_once(':')
            .map(|(p, _)| normalize_rel_path(p))
            .filter(|p| !p.is_empty());
        if let Some(ref p) = path_candidate
            && engine.is_path_ignored(p)
        {
            ignored = ignored.saturating_add(1);
            continue;
        }
        kept.push(line);
    }
    if ignored > 0 {
        kept.push("[filtered ignored file entries per .dcaiignore]");
    }
    (kept.join("\n"), ignored)
}

/// Filters `git_status` lines of the form `<Status> [staged=..., unstaged=...] <path>`
/// or porcelain `<XY> <path>` removing ignored workspace files.
pub(super) fn filter_ignored_git_status_lines(
    raw: &str,
    engine: &AgentSessionEngine,
) -> (String, usize) {
    let mut kept = Vec::new();
    let mut ignored = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        let path_candidate = if let Some((_, after_bracket)) = trimmed.split_once("] ") {
            Some(normalize_rel_path(after_bracket))
        } else if trimmed.starts_with("Branch:") || trimmed.starts_with("Working tree") {
            None
        } else {
            trimmed
                .split_whitespace()
                .last()
                .map(normalize_rel_path)
                .filter(|p| !p.is_empty())
        };
        if let Some(ref p) = path_candidate
            && engine.is_path_ignored(p)
        {
            ignored = ignored.saturating_add(1);
            continue;
        }
        kept.push(line);
    }
    if ignored > 0 {
        kept.push("[filtered ignored file entries per .dcaiignore]");
    }
    (kept.join("\n"), ignored)
}

/// Parses a `diff --git a/<p1> b/<p2>` header line and returns `(p1, p2)` normalized.
fn parse_git_diff_header_paths(header_line: &str) -> Option<(String, String)> {
    let rest = header_line.strip_prefix("diff --git ")?;
    let (a_part, b_part) = rest.split_once(" b/")?;
    let a_path = a_part
        .strip_prefix("a/")
        .unwrap_or(a_part)
        .trim_matches('"');
    let b_path = b_part.trim_matches('"');
    Some((normalize_rel_path(a_path), normalize_rel_path(b_path)))
}

/// Filters unified `git diff` output per `diff --git` file section so files excluded by
/// `.dcaiignore` / `.aiignore` can never leak into the LLM context.
pub(super) fn filter_ignored_diff_sections(
    raw: &str,
    engine: &AgentSessionEngine,
) -> (String, usize) {
    if !raw.contains("diff --git ") {
        return (raw.to_string(), 0);
    }
    let mut kept_lines = Vec::new();
    let mut current_ignored = false;
    let mut ignored_files = 0usize;

    for line in raw.lines() {
        if line.starts_with("diff --git ") {
            if let Some((a_path, b_path)) = parse_git_diff_header_paths(line) {
                current_ignored =
                    engine.is_path_ignored(&a_path) || engine.is_path_ignored(&b_path);
                if current_ignored {
                    ignored_files = ignored_files.saturating_add(1);
                    continue;
                }
            } else {
                current_ignored = false;
            }
        }
        if !current_ignored {
            kept_lines.push(line);
        }
    }

    if ignored_files > 0 {
        kept_lines.push("[filtered ignored file diff(s) per .dcaiignore]");
    }
    let out = kept_lines.join("\n");
    if out.trim().is_empty() && ignored_files > 0 {
        (
            "No diff output (all modified files are excluded by .dcaiignore).".to_string(),
            ignored_files,
        )
    } else {
        (out, ignored_files)
    }
}
