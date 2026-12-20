use super::complete_workflow_prompt;
use super::tools::extract_code_from_markdown;
use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::catalog::embedded_model_catalog;
use crate::claude_cli::stream_claude_cli_chat_with_options;
use crate::memory::{list_project_memories, memories_to_context_items};
use crate::models::{
    AiUsageMetrics, AiWorkflow, ApiProviderConfig, ChatMessage, ChatRole, ContextBundle,
    ContextItem, InlineCodeResult, QuickAiActionKind, ResolvedAiRoute,
};
use crate::providers::{AiChatRequest, build_quick_action_prompt};
use crate::rules::{UserRuleEntry, resolve_effective_rules};
use crate::transport::{AiHttpTransport, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Generates inline code edits (`Cmd+#`) using the configured live LLM provider.
#[allow(clippy::too_many_arguments)]
pub async fn generate_inline_code_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    file_path: &str,
    language: &str,
    original_code: &str,
    prompt: &str,
    previous_proposal: Option<&str>,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<InlineCodeResult> {
    generate_inline_code_live_with_rules(
        provider_config,
        model_override,
        api_key,
        file_path,
        language,
        original_code,
        prompt,
        previous_proposal,
        None,
        &[],
        ignore_rules,
        transport,
        cancel,
    )
    .await
}

/// Generates inline code edits with full multi-format workspace rules and confirmed project memory.
#[allow(clippy::too_many_arguments)]
pub async fn generate_inline_code_live_with_rules(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    file_path: &str,
    language: &str,
    original_code: &str,
    prompt: &str,
    previous_proposal: Option<&str>,
    workspace_root: Option<&Path>,
    user_rules: &[UserRuleEntry],
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<InlineCodeResult> {
    if let Some(rules) = ignore_rules
        && rules.is_ignored(file_path)
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "File is excluded from AI prompts by .dcaiignore / .aiignore",
            file_path,
        ));
    }

    let mut rule_context = resolve_effective_rules(
        workspace_root.filter(|w| w.is_dir()),
        &[file_path.to_string()],
        user_rules,
    )
    .map(|r| r.to_context_bundle())
    .unwrap_or_default();
    if let Some(ws) = workspace_root.filter(|w| w.is_dir())
        && let Ok(notes) = list_project_memories(ws, ignore_rules)
    {
        for item in memories_to_context_items(&notes) {
            rule_context.add_item(item);
        }
    }

    let base_code = previous_proposal.unwrap_or(original_code);
    let user_prompt = build_quick_action_prompt(
        QuickAiActionKind::GenerateInlineCode,
        base_code,
        Some(language),
        Some(prompt),
    );
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "You are Dev Commander's inline code editor for file `{file_path}` ({language}). \
             Follow all attached project rules and return ONLY the updated code block without extra prose."
        )),
        messages: vec![ChatMessage::text(
            "inline-1",
            ChatRole::User,
            user_prompt,
            "",
        )],
        context: rule_context,
        max_tokens: None,
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let result = complete_workflow_prompt(
        provider_config,
        AiWorkflow::InlineCode,
        &req,
        api_key,
        workspace_root,
        ignore_rules,
        transport,
        cancel,
    )
    .await?;
    let proposed_code = extract_code_from_markdown(&result.text);
    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.to_string()
    };

    Ok(InlineCodeResult {
        original_code: original_code.to_string(),
        proposed_code,
        summary: format!(
            "Generated inline edit for {file_path} via {} ({effective_model})",
            provider_config.label
        ),
        provider_label: provider_config.label.clone(),
        model: effective_model,
        usage: result.usage,
    })
}

/// Scope mode for streamed Inline-Edit requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum InlineEditScopeMode {
    #[default]
    Selection,
    EnclosingBlock,
    InsertAtCaret,
}

/// Previous turn in an interactive Inline-Edit popup session (for follow-up instructions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineEditTurn {
    pub instruction: String,
    pub proposed_code: String,
}

/// Streaming event emitted on `Channel<InlineEditStreamEvent>` during `ai_stream_inline_edit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineEditStreamEvent {
    pub stream_id: String,
    pub delta_text: String,
    pub full_text: String,
    pub done: bool,
    #[ts(optional = nullable)]
    pub error: Option<String>,
    #[ts(optional = nullable)]
    pub provider_label: Option<String>,
    #[ts(optional = nullable)]
    pub model: Option<String>,
    pub active_rules_count: usize,
    #[ts(optional = nullable)]
    pub usage: Option<AiUsageMetrics>,
}

/// Streams an Inline-Edit response directly into an inline editor diff with full multi-format
/// workspace rules (`resolve_effective_rules`), confirmed project memories, `@`-mention context
/// items (`extra_context`), Tree-sitter enclosing block / insert-at-caret scope, and multi-turn
/// follow-up instructions.
#[allow(clippy::too_many_arguments)]
pub async fn stream_inline_edit_live<F>(
    stream_id: &str,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    file_path: &str,
    language: &str,
    original_code: &str,
    prompt: &str,
    scope_mode: InlineEditScopeMode,
    enclosing_node_kind: Option<&str>,
    surrounding_prefix: Option<&str>,
    surrounding_suffix: Option<&str>,
    conversation_history: &[InlineEditTurn],
    extra_context: Option<ContextBundle>,
    workspace_root: Option<&Path>,
    user_rules: &[UserRuleEntry],
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
    mut on_event: F,
) -> DcResult<InlineCodeResult>
where
    F: FnMut(InlineEditStreamEvent),
{
    if crate::inline_completion::is_inline_path_excluded(file_path, ignore_rules) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "File is excluded from AI prompts by .dcaiignore / sensitive file rules",
            file_path,
        ));
    }

    let mut rule_context = ContextBundle::default();
    let mut ref_paths: Vec<String> = vec![file_path.to_string()];
    if let Some(extra) = extra_context {
        for item in extra.items {
            if let Some(ref p) = item.path {
                if crate::inline_completion::is_inline_path_excluded(p, ignore_rules) {
                    continue;
                }
                ref_paths.push(p.clone());
            }
            let (clean_content, _) = redact_agent_secrets(&item.content);
            rule_context.add_item(ContextItem {
                content: clean_content,
                ..item
            });
        }
    }

    let mut active_rules_count = 0usize;
    if workspace_root.is_some_and(Path::is_dir) || !user_rules.is_empty() {
        let ws_owned = workspace_root.filter(|w| w.is_dir()).map(Path::to_path_buf);
        let refs_owned = ref_paths;
        let user_owned = user_rules.to_vec();
        if let Ok(Ok(report)) = tokio::task::spawn_blocking(move || {
            resolve_effective_rules(ws_owned.as_deref(), &refs_owned, &user_owned)
        })
        .await
        {
            active_rules_count = report.rules.len();
            for item in report.to_context_items() {
                rule_context.add_item(item);
            }
        }
    }
    if let Some(ws) = workspace_root.filter(|w| w.is_dir()) {
        let ws_owned = ws.to_path_buf();
        let ignore_owned = ignore_rules.cloned();
        if let Ok(Ok(notes)) = tokio::task::spawn_blocking(move || {
            list_project_memories(&ws_owned, ignore_owned.as_ref())
        })
        .await
        {
            for item in memories_to_context_items(&notes) {
                rule_context.add_item(item);
            }
        }
    }

    let (clean_orig, _) = redact_agent_secrets(original_code);
    let scope_desc = match scope_mode {
        InlineEditScopeMode::Selection => {
            "Replace ONLY the selected code block below, preserving indentation and surrounding style."
                .to_string()
        }
        InlineEditScopeMode::EnclosingBlock => {
            let kind = enclosing_node_kind.unwrap_or("block");
            format!(
                "Update ONLY the enclosing `{kind}` block below, preserving its surrounding indentation and API contract."
            )
        }
        InlineEditScopeMode::InsertAtCaret => {
            "Generate ONLY the code to INSERT directly at the caret between <BEFORE_CARET> and <AFTER_CARET>. Do NOT repeat surrounding lines."
                .to_string()
        }
    };

    let system_prompt = format!(
        "You are Dev Commander's streaming inline code editor for `{file_path}` ({language}). \
         {scope_desc} Follow all attached workspace/user rules and @-mention context. \
         Output ONLY the raw target code without explanations or markdown prose."
    );

    let mut messages = Vec::new();
    let initial_target_block = match scope_mode {
        InlineEditScopeMode::InsertAtCaret => {
            let (clean_pre, _) = redact_agent_secrets(surrounding_prefix.unwrap_or(""));
            let (clean_suf, _) = redact_agent_secrets(surrounding_suffix.unwrap_or(""));
            format!(
                "<BEFORE_CARET>\n{clean_pre}\n</BEFORE_CARET>\n<AFTER_CARET>\n{clean_suf}\n</AFTER_CARET>"
            )
        }
        InlineEditScopeMode::Selection | InlineEditScopeMode::EnclosingBlock => {
            format!("```{language}\n{clean_orig}\n```")
        }
    };

    if conversation_history.is_empty() {
        messages.push(ChatMessage::text(
            "inline-u-0",
            ChatRole::User,
            format!(
                "Instruction: {}\n\nTarget:\n{initial_target_block}",
                prompt.trim()
            ),
            "",
        ));
    } else {
        for (idx, turn) in conversation_history.iter().enumerate() {
            let user_text = if idx == 0 {
                format!(
                    "Instruction: {}\n\nTarget:\n{initial_target_block}",
                    turn.instruction.trim()
                )
            } else {
                format!("Follow-up instruction: {}", turn.instruction.trim())
            };
            messages.push(ChatMessage::text(
                format!("inline-u-{idx}"),
                ChatRole::User,
                user_text,
                "",
            ));
            let (clean_prop, _) = redact_agent_secrets(&turn.proposed_code);
            messages.push(ChatMessage::text(
                format!("inline-a-{idx}"),
                ChatRole::Assistant,
                clean_prop,
                "",
            ));
        }
        messages.push(ChatMessage::text(
            format!("inline-u-{}", conversation_history.len()),
            ChatRole::User,
            format!(
                "Follow-up instruction: {}\nReturn ONLY the complete updated target code.",
                prompt.trim()
            ),
            "",
        ));
    }

    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.trim().to_string()
    };
    let catalog_max = embedded_model_catalog()
        .default_max_tokens_for(provider_config.kind, &effective_model)
        .min(4_096);

    let req = AiChatRequest {
        model: effective_model.clone(),
        system_prompt: Some(system_prompt),
        messages,
        context: rule_context,
        max_tokens: Some(catalog_max),
        temperature: Some(0.1),
        enable_prompt_caching: true,
        stream: true,
        ..AiChatRequest::default()
    };

    let mut accumulated = String::new();
    let stream_id_owned = stream_id.to_string();
    let provider_label = provider_config.label.clone();
    let model_for_ev = effective_model.clone();

    let result = match ResolvedAiRoute::for_workflow(provider_config, AiWorkflow::InlineCode)? {
        ResolvedAiRoute::Http(http_cfg) => {
            transport
                .stream_chat(&http_cfg, &req, api_key, ignore_rules, cancel, |chunk| {
                    if !chunk.delta_text.is_empty() {
                        accumulated.push_str(&chunk.delta_text);
                        let cleaned_so_far = extract_code_from_markdown_streaming(&accumulated);
                        on_event(InlineEditStreamEvent {
                            stream_id: stream_id_owned.clone(),
                            delta_text: chunk.delta_text,
                            full_text: cleaned_so_far,
                            done: false,
                            error: None,
                            provider_label: Some(provider_label.clone()),
                            model: Some(model_for_ev.clone()),
                            active_rules_count,
                            usage: None,
                        });
                    }
                })
                .await?
        }
        ResolvedAiRoute::Cli(cli_cfg) => {
            stream_claude_cli_chat_with_options(
                cli_cfg.raw(),
                &req,
                workspace_root,
                ignore_rules,
                false,
                cancel,
                |chunk| {
                    if !chunk.delta_text.is_empty() {
                        accumulated.push_str(&chunk.delta_text);
                        let cleaned_so_far = extract_code_from_markdown_streaming(&accumulated);
                        on_event(InlineEditStreamEvent {
                            stream_id: stream_id_owned.clone(),
                            delta_text: chunk.delta_text,
                            full_text: cleaned_so_far,
                            done: false,
                            error: None,
                            provider_label: Some(provider_label.clone()),
                            model: Some(model_for_ev.clone()),
                            active_rules_count,
                            usage: None,
                        });
                    }
                },
            )
            .await?
        }
    };

    let proposed_code = extract_code_from_markdown(&result.text);
    on_event(InlineEditStreamEvent {
        stream_id: stream_id.to_string(),
        delta_text: String::new(),
        full_text: proposed_code.clone(),
        done: true,
        error: None,
        provider_label: Some(provider_config.label.clone()),
        model: Some(effective_model.clone()),
        active_rules_count,
        usage: Some(result.usage.clone()),
    });

    Ok(InlineCodeResult {
        original_code: original_code.to_string(),
        proposed_code,
        summary: format!(
            "Streamed inline edit for {file_path} via {} ({effective_model})",
            provider_config.label
        ),
        provider_label: provider_config.label.clone(),
        model: effective_model,
        usage: result.usage,
    })
}

fn extract_code_from_markdown_streaming(text: &str) -> String {
    let trimmed = text.trim_start_matches(['\r', '\n']);
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let Some(nl) = after_open.find('\n') else {
            return String::new();
        };
        let body = &after_open[nl + 1..];
        if let Some(close) = body.rfind("```") {
            return body[..close].trim_end_matches('\n').to_string();
        }
        return body.to_string();
    }
    text.to_string()
}
