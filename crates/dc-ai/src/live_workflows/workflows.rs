use super::complete_workflow_prompt;
use super::tools::{
    detect_secret_findings, extract_code_from_markdown, parse_llm_review_findings,
    parse_terminal_command_json, retrieve_verified_citations,
};
use crate::agent::{
    AiCodeReviewFinding, AiIgnoreRules, CodebaseQaAnswer, CommandRiskLevel, TerminalAiSuggestion,
    TokenBudgetSummary, classify_terminal_command_risk, estimate_tokens, redact_agent_secrets,
};
use crate::memory::{list_project_memories, memories_to_context_items};
use crate::models::{
    AiWorkflow, ApiProviderConfig, ChatMessage, ChatRole, ContextBundle, ContextItem,
    ContextItemKind,
};
use crate::providers::AiChatRequest;
use crate::rules::{UserRuleEntry, resolve_effective_rules};
use crate::transport::{AiHttpTransport, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// Runs a live LLM-backed code review on a unified git diff or source snippet, returning
/// structured findings plus guaranteed defense-in-depth secret leak detection.
#[allow(clippy::too_many_arguments)]
pub async fn run_ai_code_review_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    diff_or_code: &str,
    file_path: &str,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    run_ai_code_review_live_with_rules(
        provider_config,
        model_override,
        api_key,
        diff_or_code,
        file_path,
        None,
        &[],
        ignore_rules,
        transport,
        cancel,
    )
    .await
}

/// Runs a live LLM-backed code review with full multi-format workspace rules and project memory.
#[allow(clippy::too_many_arguments)]
pub async fn run_ai_code_review_live_with_rules(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    diff_or_code: &str,
    file_path: &str,
    workspace_root: Option<&Path>,
    user_rules: &[UserRuleEntry],
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    if let Some(rules) = ignore_rules
        && !file_path.is_empty()
        && rules.is_ignored(file_path)
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Target file is excluded from AI Code Review by .dcaiignore / .aiignore",
            file_path,
        ));
    }

    let review_ref_paths: Vec<String> = if file_path.is_empty() {
        Vec::new()
    } else {
        vec![file_path.to_string()]
    };
    let mut rule_context = resolve_effective_rules(
        workspace_root.filter(|w| w.is_dir()),
        &review_ref_paths,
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

    // Defense-in-depth: detect raw secrets locally BEFORE redacting & sending to LLM.
    let mut guaranteed_secret_findings = detect_secret_findings(diff_or_code, file_path);

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(
            "You are a senior code reviewer. Inspect the provided diff/code against all attached \
             project rules for bugs, security vulnerabilities, performance issues, maintainability \
             problems, and missing tests. Respond ONLY with a valid JSON array of objects with keys: \
             filePath (string), line (integer >= 1), category (\"bug\"|\"security\"|\"performance\"|\"maintainability\"|\"missingTest\"), \
             severity (\"critical\"|\"high\"|\"medium\"|\"low\"), title (string), message (string), suggestedFix (string or null)."
                .to_string(),
        ),
        messages: vec![ChatMessage::text(
            "review-1",
            ChatRole::User,
            format!("File / scope: {file_path}\n\n```diff\n{diff_or_code}\n```"),
            "",
        )],
        context: rule_context,
        max_tokens: None,
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::CodeReview,
        &req,
        api_key,
        workspace_root,
        ignore_rules,
        transport,
        cancel,
    )
    .await?;

    let mut llm_findings = parse_llm_review_findings(&res.text, file_path);
    guaranteed_secret_findings.append(&mut llm_findings);
    Ok(guaranteed_secret_findings)
}

/// Generates idiomatic Rustdoc / TSDoc / JSDoc documentation using the live LLM provider.
#[allow(clippy::too_many_arguments)]
pub async fn generate_doc_comment_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    code: &str,
    language: &str,
    symbol_name: &str,
    ignore_rules: Option<&AiIgnoreRules>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<String> {
    let style = match language.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => "Rustdoc (`///` with # Arguments, # Returns, # Errors, # Examples)",
        "js" | "javascript" | "jsx" => "JSDoc (`/** ... */` with @param, @returns, @throws)",
        _ => "TSDoc (`/** ... */` with @param, @returns, @example)",
    };

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "Write a concise, accurate {style} doc comment for `{symbol_name}`. \
             Return ONLY the doc comment block without repeating the function body."
        )),
        messages: vec![ChatMessage::text(
            "doc-1",
            ChatRole::User,
            format!("```{language}\n{code}\n```"),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(2048),
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::DocGeneration,
        &req,
        api_key,
        None,
        ignore_rules,
        transport,
        cancel,
    )
    .await?;
    Ok(extract_code_from_markdown(&res.text))
}

/// Generates an OS- and shell-aware terminal command using the live LLM provider.
///
/// Safety invariant: ALWAYS classifies risk locally via [`classify_terminal_command_risk`]
/// and ALWAYS sets `requires_confirmation = true`.
#[allow(clippy::too_many_arguments)]
pub async fn suggest_terminal_command_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    goal: &str,
    shell: &str,
    os: &str,
    cwd: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<TerminalAiSuggestion> {
    let cwd_hint = cwd.unwrap_or(".");
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "You translate developer goals into a single precise shell command for shell `{shell}` on OS `{os}` (cwd `{cwd_hint}`). \
             Respond ONLY with a JSON object: {{\"command\": \"...\", \"explanation\": \"...\"}}."
        )),
        messages: vec![ChatMessage::text(
            "term-1",
            ChatRole::User,
            goal.trim().to_string(),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(1024),
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::TerminalSuggest,
        &req,
        api_key,
        cwd.map(Path::new),
        None,
        transport,
        cancel,
    )
    .await?;

    let (command, explanation) = parse_terminal_command_json(&res.text, goal);
    let risk = classify_terminal_command_risk(&command);

    Ok(TerminalAiSuggestion {
        command,
        explanation,
        risk,
        requires_confirmation: true,
        shell: shell.to_string(),
        os: os.to_string(),
    })
}

/// Structured result of LLM-based "Explain / Fix Error" on selected terminal output.
/// Safety invariant: `requires_confirmation` is ALWAYS `true` and `risk` is classified locally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalErrorFixResult {
    pub explanation: String,
    pub root_cause: String,
    #[ts(optional = nullable)]
    pub suggested_command: Option<String>,
    pub risk: CommandRiskLevel,
    pub requires_confirmation: bool,
    pub shell: String,
    pub redacted_secrets: usize,
    pub provider_label: String,
    pub model: String,
}

/// Explains selected terminal output / error trace via the live LLM provider and optionally
/// proposes a single safe shell fix command (always requiring explicit user confirmation).
#[allow(clippy::too_many_arguments)]
pub async fn explain_and_fix_terminal_output_live(
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    selected_output: &str,
    last_command: Option<&str>,
    exit_code: Option<i32>,
    shell: &str,
    os: &str,
    cwd: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<TerminalErrorFixResult> {
    if selected_output.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Select terminal output or provide error text before requesting an AI explanation.",
        ));
    }

    let (clean_output, mut redacted_secrets) = redact_agent_secrets(selected_output);
    let clean_cmd = last_command.map(|c| {
        let (clean, r) = redact_agent_secrets(c);
        redacted_secrets = redacted_secrets.saturating_add(r);
        clean
    });
    let cwd_hint = cwd.unwrap_or(".");
    let exit_hint = exit_code
        .map(|c| c.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let bounded_output: String = clean_output.chars().take(8_000).collect();
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(format!(
            "You are a senior developer diagnosing terminal output in shell `{shell}` on `{os}` (cwd `{cwd_hint}`). \
             Explain the error clearly and, if a shell command fixes or verifies it, suggest ONE concise command. \
             Respond ONLY with a valid JSON object: \
             {{\"explanation\": \"...\", \"rootCause\": \"...\", \"suggestedCommand\": \"...\" or null}}."
        )),
        messages: vec![ChatMessage::text(
            "term-fix-1",
            ChatRole::User,
            format!(
                "Last command: {}\nExit code: {exit_hint}\n\nSelected terminal output:\n```\n{bounded_output}\n```",
                clean_cmd.as_deref().unwrap_or("(unknown)"),
            ),
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(1_024),
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::TerminalSuggest,
        &req,
        api_key,
        cwd.map(Path::new),
        None,
        transport,
        cancel,
    )
    .await?;

    let (explanation, root_cause, suggested_command) = parse_terminal_error_fix_json(&res.text);
    let risk = suggested_command
        .as_deref()
        .map(classify_terminal_command_risk)
        .unwrap_or(CommandRiskLevel::ReadOnly);
    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.trim().to_string()
    };

    Ok(TerminalErrorFixResult {
        explanation,
        root_cause,
        suggested_command,
        risk,
        requires_confirmation: true,
        shell: shell.to_string(),
        redacted_secrets,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

fn parse_terminal_error_fix_json(raw: &str) -> (String, String, Option<String>) {
    let trimmed = raw.trim();
    let body = if let Some(after) = trimmed.strip_prefix("```") {
        let b = after.find('\n').map(|i| &after[i + 1..]).unwrap_or(after);
        b.rfind("```").map(|end| &b[..end]).unwrap_or(b)
    } else {
        trimmed
    };
    if let (Some(start), Some(end)) = (body.find('{'), body.rfind('}'))
        && end >= start
        && let Ok(val) = serde_json::from_str::<Value>(&body[start..=end])
    {
        let explanation = val
            .get("explanation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let root_cause = val
            .get("rootCause")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let suggested_command = val
            .get("suggestedCommand")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        if !explanation.is_empty() {
            return (explanation, root_cause, suggested_command);
        }
    }
    (trimmed.to_string(), String::new(), None)
}

/// Answers a codebase architecture question by retrieving matching files and symbols via
/// `dc-index` FTS5 + symbol index (strictly enforcing `.dcaiignore`/`.aiignore` and secret
/// redaction), verifying every `file:line` citation, and synthesizing the answer with the LLM.
#[allow(clippy::too_many_arguments)]
pub async fn answer_codebase_question_live(
    workspace_root: &Path,
    question: &str,
    max_tokens: usize,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    index_db_path: Option<&Path>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<CodebaseQaAnswer> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let ignore_rules = AiIgnoreRules::load_from_workspace(workspace_root)?;
    let (clean_question, question_redactions) = redact_agent_secrets(question.trim());
    let (citations, mut excluded_by_ignore, mut redacted_secrets) = retrieve_verified_citations(
        workspace_root,
        &ignore_rules,
        index_db_path,
        &clean_question,
    )?;
    redacted_secrets = redacted_secrets.saturating_add(question_redactions);

    let mut context_bundle = ContextBundle::default();
    for (idx, cit) in citations.iter().enumerate() {
        context_bundle.add_item(ContextItem::new(
            format!("qa-cit-{idx}"),
            ContextItemKind::OpenFile,
            format!("{}:{}", cit.file_path, cit.line),
            Some(cit.file_path.clone()),
            cit.snippet.clone(),
            true,
        ));
    }

    let citations_summary = if citations.is_empty() {
        "No direct indexed file matches found.".to_string()
    } else {
        citations
            .iter()
            .map(|c| format!("- {}:{} -> {}", c.file_path, c.line, c.snippet))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(
            "You are Dev Commander's Codebase Q&A assistant. Answer the developer's question \
             concisely using ONLY the verified workspace excerpts provided. Cite relevant \
             `file:line` references from the excerpts."
                .to_string(),
        ),
        messages: vec![ChatMessage::text(
            "qa-1",
            ChatRole::User,
            format!(
                "Question: {clean_question}\n\nVerified indexed excerpts:\n{citations_summary}"
            ),
            "",
        )],
        context: context_bundle,
        max_tokens: None,
        temperature: Some(0.1),
        stream: false,
        ..AiChatRequest::default()
    };

    let res = complete_workflow_prompt(
        provider_config,
        AiWorkflow::CodebaseQa,
        &req,
        api_key,
        Some(workspace_root),
        Some(&ignore_rules),
        transport,
        cancel,
    )
    .await?;

    excluded_by_ignore = excluded_by_ignore.saturating_add(res.excluded_by_ignore);
    redacted_secrets = redacted_secrets.saturating_add(res.redacted_secrets);

    let used_tokens = res
        .usage
        .total_tokens
        .map(|t| t as usize)
        .unwrap_or_else(|| estimate_tokens(&clean_question) + estimate_tokens(&res.text));

    Ok(CodebaseQaAnswer {
        question: clean_question,
        answer: res.text.trim().to_string(),
        citations,
        budget: TokenBudgetSummary {
            used_tokens,
            max_tokens,
            excluded_by_ignore,
            redacted_secrets,
        },
    })
}
