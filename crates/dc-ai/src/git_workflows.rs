//! Live LLM-backed Git workflows for Dev Commander (`crates/dc-ai`).
//!
//! Zero template fakes: every workflow requires a real configured AI provider, reads real Git
//! diffs/commits, enforces `.dcaiignore` / sensitive-file exclusion + secret redaction + strict
//! token budgets, and returns structured results.
//!
//! Workflows:
//! 1. Commit Message from staged diff with automatic repo commit-style inference (Conventional
//!    Commits ONLY when the repo's recent commits actually use them).
//! 2. Pull Request Title & Description from branch diff + branch commit history.
//! 3. "Explain Changes" for a single commit or commit range (`a..b`).
//! 4. 3-Way Merge Conflict resolution suggestion (strictly a reviewable proposal, NEVER auto-applied).
//! 5. Branch-Diff Code Review with structured inline findings.

use crate::agent::{AiCodeReviewFinding, AiIgnoreRules, estimate_tokens, redact_agent_secrets};
use crate::claude_cli::stream_claude_cli_chat_with_options;
use crate::inline_completion::is_inline_path_excluded;
use crate::live_workflows::run_ai_code_review_live_with_rules;
use crate::models::{
    AiWorkflow, ApiProviderConfig, ChatMessage, ChatRole, ContextBundle, ResolvedAiRoute,
};
use crate::providers::AiChatRequest;
use crate::rules::UserRuleEntry;
use crate::transport::{AiHttpTransport, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::GitRepo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// Default maximum token budget allocated to raw Git diff text sent to an LLM.
pub const DEFAULT_GIT_DIFF_MAX_TOKENS: usize = 6_000;

/// Detected commit message convention inferred from the repository's recent history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum GitCommitStyle {
    Conventional,
    Freeform,
}

/// Summary of repository commit style inferred from recent commit subjects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitStyleAnalysis {
    pub style: GitCommitStyle,
    pub sample_subjects: Vec<String>,
    pub conventional_ratio_pct: u8,
}

/// Sanitized, `.dcaiignore`-filtered, secret-redacted, and token-bounded Git diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedGitDiff {
    pub diff_text: String,
    pub excluded_files: usize,
    pub redacted_secrets: usize,
    pub truncated: bool,
}

/// Result of LLM commit-message generation from staged changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitMessageResult {
    pub message: String,
    pub style_detected: GitCommitStyle,
    pub excluded_files: usize,
    pub redacted_secrets: usize,
    pub truncated: bool,
    pub provider_label: String,
    pub model: String,
}

/// Result of LLM PR title & description generation from a branch diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitPrDescriptionResult {
    pub title: String,
    pub description: String,
    pub base_branch: String,
    pub head_branch: String,
    pub commit_count: usize,
    pub excluded_files: usize,
    pub redacted_secrets: usize,
    pub truncated: bool,
    pub provider_label: String,
    pub model: String,
}

/// Result of LLM "Explain Changes" for a single commit or commit range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitExplainChangesResult {
    pub target: String,
    pub summary: String,
    pub key_changes: Vec<String>,
    pub risks: Vec<String>,
    pub excluded_files: usize,
    pub redacted_secrets: usize,
    pub truncated: bool,
    pub provider_label: String,
    pub model: String,
}

/// Result of LLM 3-way merge conflict resolution suggestion (NEVER auto-applied).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitMergeSuggestionResult {
    pub file_path: String,
    pub resolved_content: String,
    pub explanation: String,
    pub redacted_secrets: usize,
    pub provider_label: String,
    pub model: String,
}

/// Result of LLM Branch-Diff Code Review with structured inline findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchReviewResult {
    pub base_branch: String,
    pub head_branch: String,
    pub findings: Vec<AiCodeReviewFinding>,
    pub excluded_files: usize,
    pub redacted_secrets: usize,
    pub truncated: bool,
    pub provider_label: String,
    pub model: String,
}

/// Infers whether a repository uses Conventional Commits (`feat(scope): ...`) from recent subjects.
/// Returns `Conventional` ONLY when at least 2 recent commits exist and >= 50% match the schema.
pub fn infer_commit_style(recent_subjects: &[String]) -> CommitStyleAnalysis {
    let mut non_merge: Vec<String> = recent_subjects
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.starts_with("Merge "))
        .take(20)
        .collect();

    if non_merge.is_empty() {
        return CommitStyleAnalysis {
            style: GitCommitStyle::Freeform,
            sample_subjects: Vec::new(),
            conventional_ratio_pct: 0,
        };
    }

    let conv_count = non_merge
        .iter()
        .filter(|subject| is_conventional_commit_subject(subject))
        .count();
    let ratio_pct = ((conv_count * 100) / non_merge.len()) as u8;
    let style = if conv_count >= 2 && conv_count * 2 >= non_merge.len() {
        GitCommitStyle::Conventional
    } else {
        GitCommitStyle::Freeform
    };

    non_merge.truncate(6);
    CommitStyleAnalysis {
        style,
        sample_subjects: non_merge,
        conventional_ratio_pct: ratio_pct,
    }
}

fn is_conventional_commit_subject(subject: &str) -> bool {
    const TYPES: &[&str] = &[
        "feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore",
        "revert",
    ];
    let Some((prefix, rest)) = subject.split_once(':') else {
        return false;
    };
    if !rest.starts_with(' ') || rest.trim().is_empty() {
        return false;
    }
    let clean_prefix = prefix.strip_suffix('!').unwrap_or(prefix);
    let commit_type = match clean_prefix.find('(') {
        Some(open) => {
            if !clean_prefix.ends_with(')') || open == 0 {
                return false;
            }
            let scope = &clean_prefix[open + 1..clean_prefix.len() - 1];
            if scope.is_empty() || scope.contains('\n') {
                return false;
            }
            &clean_prefix[..open]
        }
        None => clean_prefix,
    };
    TYPES.contains(&commit_type)
}

/// Filters a unified git diff by `.dcaiignore` / sensitive filenames, redacts secrets, and bounds
/// the payload to `max_tokens` (UTF-8 char-boundary safe).
pub fn prepare_sanitized_git_diff(
    raw_diff: &str,
    ignore_rules: Option<&AiIgnoreRules>,
    max_tokens: usize,
) -> SanitizedGitDiff {
    let mut kept_sections = String::new();
    let mut excluded_files = 0usize;
    let mut current_section = String::new();
    let mut current_excluded = false;
    let mut saw_diff_header = false;

    let flush = |section: &mut String, excluded: bool, out: &mut String, excl_cnt: &mut usize| {
        if section.is_empty() {
            return;
        }
        if excluded {
            *excl_cnt = excl_cnt.saturating_add(1);
        } else {
            out.push_str(section);
        }
        section.clear();
    };

    for line in raw_diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush(
                &mut current_section,
                current_excluded,
                &mut kept_sections,
                &mut excluded_files,
            );
            saw_diff_header = true;
            let (path_a, path_b) = parse_diff_git_paths(rest);
            current_excluded = is_inline_path_excluded(&path_a, ignore_rules)
                || is_inline_path_excluded(&path_b, ignore_rules);
        }
        current_section.push_str(line);
    }
    flush(
        &mut current_section,
        current_excluded,
        &mut kept_sections,
        &mut excluded_files,
    );

    let filtered = if saw_diff_header {
        kept_sections
    } else {
        raw_diff.to_string()
    };

    let (redacted, redacted_secrets) = redact_agent_secrets(&filtered);
    let max_chars = max_tokens.max(256).saturating_mul(4);
    let (bounded, truncated) =
        if estimate_tokens(&redacted) > max_tokens && redacted.len() > max_chars {
            let mut end = max_chars.min(redacted.len());
            while end > 0 && !redacted.is_char_boundary(end) {
                end -= 1;
            }
            (
                format!(
                    "{}\n\n[diff truncated to token budget of {} tokens]",
                    &redacted[..end],
                    max_tokens
                ),
                true,
            )
        } else {
            (redacted, false)
        };

    SanitizedGitDiff {
        diff_text: bounded,
        excluded_files,
        redacted_secrets,
        truncated,
    }
}

fn parse_diff_git_paths(header_rest: &str) -> (String, String) {
    let trimmed = header_rest.trim();
    if let Some((left, right)) = trimmed.split_once(" b/") {
        let a = left
            .trim()
            .trim_matches('"')
            .strip_prefix("a/")
            .unwrap_or(left.trim())
            .to_string();
        let b = right.trim().trim_matches('"').to_string();
        return (a, b);
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let a = parts
        .first()
        .copied()
        .unwrap_or("")
        .trim_matches('"')
        .strip_prefix("a/")
        .unwrap_or("")
        .to_string();
    let b = parts
        .get(1)
        .copied()
        .unwrap_or("")
        .trim_matches('"')
        .strip_prefix("b/")
        .unwrap_or("")
        .to_string();
    (a, b)
}

struct GitLlmCall<'a> {
    provider_config: &'a ApiProviderConfig,
    model_override: &'a str,
    api_key: Option<&'a str>,
    system_prompt: String,
    user_prompt: String,
    max_tokens: u32,
    workspace_root: Option<&'a Path>,
    ignore_rules: Option<&'a AiIgnoreRules>,
    transport: &'a AiHttpTransport,
    cancel: &'a CancellationHandle,
}

async fn run_git_llm_prompt(call: GitLlmCall<'_>) -> DcResult<(String, String)> {
    let GitLlmCall {
        provider_config,
        model_override,
        api_key,
        system_prompt,
        user_prompt,
        max_tokens,
        workspace_root,
        ignore_rules,
        transport,
        cancel,
    } = call;
    let req = AiChatRequest {
        model: model_override.to_string(),
        system_prompt: Some(system_prompt),
        messages: vec![ChatMessage::text(
            "git-ai-1",
            ChatRole::User,
            user_prompt,
            "",
        )],
        context: ContextBundle::default(),
        max_tokens: Some(max_tokens),
        temperature: Some(0.15),
        enable_prompt_caching: false,
        stream: false,
        ..AiChatRequest::default()
    };

    let res = match ResolvedAiRoute::for_workflow(provider_config, AiWorkflow::GitWorkflow)? {
        ResolvedAiRoute::Http(http_cfg) => {
            transport
                .complete_chat(&http_cfg, &req, api_key, ignore_rules, cancel)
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
                |_| {},
            )
            .await?
        }
    };

    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.trim().to_string()
    };
    Ok((res.text, effective_model))
}

/// Generates a real LLM commit message from the repository's staged diff, automatically deriving
/// commit-message style from recent commits (Conventional Commits ONLY if the repo uses them).
#[allow(clippy::too_many_arguments)]
pub async fn generate_commit_message_live(
    repo_path: &Path,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    max_diff_tokens: usize,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<GitCommitMessageResult> {
    let repo_owned = repo_path.to_path_buf();
    let (raw_diff, recent_subjects, ignore_rules) = tokio::task::spawn_blocking(move || {
        let repo = GitRepo::new(&repo_owned);
        let diff = repo.diff_staged_unified()?;
        let subjects = repo.recent_commit_subjects(20).unwrap_or_default();
        let ignore = AiIgnoreRules::load_from_workspace(&repo_owned).ok();
        Ok::<_, DcError>((diff, subjects, ignore))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Git task join error: {err}")))??;

    if raw_diff.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No staged changes found. Stage files before generating a commit message.",
        ));
    }

    let sanitized = prepare_sanitized_git_diff(&raw_diff, ignore_rules.as_ref(), max_diff_tokens);
    if sanitized.diff_text.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "All staged files are excluded by .dcaiignore / sensitive file rules.",
        ));
    }

    let style_analysis = infer_commit_style(&recent_subjects);
    let style_instruction = match style_analysis.style {
        GitCommitStyle::Conventional => {
            "This repository uses Conventional Commits (`type(scope): summary`). \
             Write a single concise Conventional Commit subject line (<= 72 chars) plus an optional \
             short body separated by a blank line if the diff spans multiple distinct changes."
        }
        GitCommitStyle::Freeform => {
            "This repository does NOT use Conventional Commits prefixes (`feat:`, `fix:`, etc.). \
             Do NOT prepend Conventional Commit prefixes. Match the repository's natural commit style \
             shown in the recent examples below (concise imperative summary <= 72 chars)."
        }
    };

    let examples_block = if style_analysis.sample_subjects.is_empty() {
        String::new()
    } else {
        format!(
            "Recent commit subjects in this repository:\n{}\n\n",
            style_analysis
                .sample_subjects
                .iter()
                .map(|s| format!("- {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };

    let system_prompt = format!(
        "You write accurate Git commit messages directly from staged unified diffs. \
         {style_instruction} Return ONLY the commit message text without quotes or markdown fences."
    );
    let user_prompt = format!(
        "{examples_block}Staged diff:\n```diff\n{}\n```",
        sanitized.diff_text
    );

    let (raw_text, effective_model) = run_git_llm_prompt(GitLlmCall {
        provider_config,
        model_override,
        api_key,
        system_prompt,
        user_prompt,
        max_tokens: 300,
        workspace_root: Some(repo_path),
        ignore_rules: ignore_rules.as_ref(),
        transport,
        cancel,
    })
    .await?;

    let message = clean_commit_message(&raw_text);
    if message.is_empty() {
        return Err(DcError::new(
            DcErrorCode::Internal,
            "AI provider returned an empty commit message.",
        ));
    }

    Ok(GitCommitMessageResult {
        message,
        style_detected: style_analysis.style,
        excluded_files: sanitized.excluded_files,
        redacted_secrets: sanitized.redacted_secrets,
        truncated: sanitized.truncated,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

/// Generates a Pull Request title and structured Markdown description from the real branch diff
/// (`base_branch...head_branch`) and branch commits.
#[allow(clippy::too_many_arguments)]
pub async fn generate_pr_description_live(
    repo_path: &Path,
    base_branch: &str,
    head_branch: Option<&str>,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    max_diff_tokens: usize,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<GitPrDescriptionResult> {
    let repo_owned = repo_path.to_path_buf();
    let base_owned = base_branch.trim().to_string();
    let head_owned = head_branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let (resolved_head, raw_diff, subjects, ignore_rules) =
        tokio::task::spawn_blocking(move || {
            let repo = GitRepo::new(&repo_owned);
            let head = match head_owned {
                Some(h) => h,
                None => repo
                    .current_branch()
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "HEAD".to_string()),
            };
            let diff = repo.diff_between_revs_unified(&base_owned, &head)?;
            let commits = repo
                .commit_subjects_between(&base_owned, &head, 30)
                .unwrap_or_default();
            let ignore = AiIgnoreRules::load_from_workspace(&repo_owned).ok();
            Ok::<_, DcError>((head, diff, commits, ignore))
        })
        .await
        .map_err(|err| {
            DcError::new(DcErrorCode::Internal, format!("Git task join error: {err}"))
        })??;

    if raw_diff.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("No diff between '{base_branch}' and '{resolved_head}'."),
        ));
    }

    let sanitized = prepare_sanitized_git_diff(&raw_diff, ignore_rules.as_ref(), max_diff_tokens);
    let commits_list = if subjects.is_empty() {
        "(none)".to_string()
    } else {
        subjects
            .iter()
            .map(|s| format!("- {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let system_prompt = "You write clear, accurate Pull Request titles and descriptions from real Git branch diffs. \
        Respond ONLY with a valid JSON object: \
        {\"title\": \"concise PR title <= 72 chars\", \"description\": \"Markdown summary with ## Summary, ## Changes, and ## Testing\"}."
        .to_string();
    let user_prompt = format!(
        "Base branch: {base_branch}\nHead branch: {resolved_head}\n\nCommits:\n{commits_list}\n\nBranch diff:\n```diff\n{}\n```",
        sanitized.diff_text
    );

    let (raw_text, effective_model) = run_git_llm_prompt(GitLlmCall {
        provider_config,
        model_override,
        api_key,
        system_prompt,
        user_prompt,
        max_tokens: 1_200,
        workspace_root: Some(repo_path),
        ignore_rules: ignore_rules.as_ref(),
        transport,
        cancel,
    })
    .await?;

    let (title, description) = parse_pr_json(&raw_text, &resolved_head);
    Ok(GitPrDescriptionResult {
        title,
        description,
        base_branch: base_branch.trim().to_string(),
        head_branch: resolved_head,
        commit_count: subjects.len(),
        excluded_files: sanitized.excluded_files,
        redacted_secrets: sanitized.redacted_secrets,
        truncated: sanitized.truncated,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

/// Explains a single commit hash or commit range (`a..b`) from its real Git diff.
#[allow(clippy::too_many_arguments)]
pub async fn explain_git_changes_live(
    repo_path: &Path,
    commit_or_range: &str,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    max_diff_tokens: usize,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<GitExplainChangesResult> {
    let target = commit_or_range.trim().to_string();
    if target.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "A commit hash or commit range is required.",
        ));
    }

    let repo_owned = repo_path.to_path_buf();
    let target_clone = target.clone();
    let (raw_diff, ignore_rules) = tokio::task::spawn_blocking(move || {
        let repo = GitRepo::new(&repo_owned);
        let diff = repo.diff_commit_or_range_unified(&target_clone)?;
        let ignore = AiIgnoreRules::load_from_workspace(&repo_owned).ok();
        Ok::<_, DcError>((diff, ignore))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Git task join error: {err}")))??;

    if raw_diff.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("No diff content found for '{target}'."),
        ));
    }

    let sanitized = prepare_sanitized_git_diff(&raw_diff, ignore_rules.as_ref(), max_diff_tokens);

    let system_prompt = "You explain Git commits and commit ranges accurately from their real diffs. \
        Respond ONLY with a valid JSON object: \
        {\"summary\": \"2-3 sentence overview\", \"keyChanges\": [\"bullet 1\", \"bullet 2\"], \"risks\": [\"potential risk or empty array\"]}."
        .to_string();
    let user_prompt = format!(
        "Target: {target}\n\nDiff:\n```diff\n{}\n```",
        sanitized.diff_text
    );

    let (raw_text, effective_model) = run_git_llm_prompt(GitLlmCall {
        provider_config,
        model_override,
        api_key,
        system_prompt,
        user_prompt,
        max_tokens: 1_000,
        workspace_root: Some(repo_path),
        ignore_rules: ignore_rules.as_ref(),
        transport,
        cancel,
    })
    .await?;

    let (summary, key_changes, risks) = parse_explain_json(&raw_text);
    Ok(GitExplainChangesResult {
        target,
        summary,
        key_changes,
        risks,
        excluded_files: sanitized.excluded_files,
        redacted_secrets: sanitized.redacted_secrets,
        truncated: sanitized.truncated,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

/// Suggests a resolution for a 3-way merge conflict chunk. Strictly returns a reviewable
/// suggestion and NEVER writes to disk or mutates merge output automatically.
#[allow(clippy::too_many_arguments)]
pub async fn suggest_merge_conflict_resolution_live(
    repo_path: Option<&Path>,
    file_path: &str,
    base_content: &str,
    left_content: &str,
    right_content: &str,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<GitMergeSuggestionResult> {
    let ignore_rules = match repo_path.map(std::path::Path::to_path_buf) {
        Some(root) => tokio::task::spawn_blocking(move || {
            if root.is_dir() {
                AiIgnoreRules::load_from_workspace(&root).ok()
            } else {
                None
            }
        })
        .await
        .ok()
        .flatten(),
        None => None,
    };

    if is_inline_path_excluded(file_path, ignore_rules.as_ref()) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "File is excluded from AI prompts by .dcaiignore / sensitive file rules",
            file_path,
        ));
    }

    let (clean_base, r1) = redact_agent_secrets(base_content);
    let (clean_left, r2) = redact_agent_secrets(left_content);
    let (clean_right, r3) = redact_agent_secrets(right_content);
    let redacted_secrets = r1.saturating_add(r2).saturating_add(r3);

    let system_prompt = "You assist with 3-way Git merge conflicts by proposing a clean, \
        reviewable merged snippet that preserves the intent of both sides whenever compatible. \
        Respond ONLY with a valid JSON object: \
        {\"resolvedContent\": \"exact merged text without conflict markers\", \"explanation\": \"concise rationale\"}."
        .to_string();
    let user_prompt = format!(
        "File: {file_path}\n\n<BASE>\n{clean_base}\n</BASE>\n\n<CURRENT_LEFT>\n{clean_left}\n</CURRENT_LEFT>\n\n<INCOMING_RIGHT>\n{clean_right}\n</INCOMING_RIGHT>"
    );

    let (raw_text, effective_model) = run_git_llm_prompt(GitLlmCall {
        provider_config,
        model_override,
        api_key,
        system_prompt,
        user_prompt,
        max_tokens: 1_200,
        workspace_root: repo_path,
        ignore_rules: ignore_rules.as_ref(),
        transport,
        cancel,
    })
    .await?;

    let (resolved_content, explanation) = parse_merge_suggestion_json(&raw_text);
    Ok(GitMergeSuggestionResult {
        file_path: file_path.to_string(),
        resolved_content,
        explanation,
        redacted_secrets,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

/// Reviews the real branch diff (`base_branch...head_branch`) using active workspace rules and
/// returns structured inline findings (`filePath`, `line`, `severity`, `category`, `suggestedFix`).
#[allow(clippy::too_many_arguments)]
pub async fn review_git_branch_diff_live(
    repo_path: &Path,
    base_branch: &str,
    head_branch: Option<&str>,
    provider_config: &ApiProviderConfig,
    model_override: &str,
    api_key: Option<&str>,
    user_rules: &[UserRuleEntry],
    max_diff_tokens: usize,
    transport: &AiHttpTransport,
    cancel: &CancellationHandle,
) -> DcResult<GitBranchReviewResult> {
    let repo_owned = repo_path.to_path_buf();
    let base_owned = base_branch.trim().to_string();
    let head_owned = head_branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let (resolved_head, raw_diff, ignore_rules) = tokio::task::spawn_blocking(move || {
        let repo = GitRepo::new(&repo_owned);
        let head = match head_owned {
            Some(h) => h,
            None => repo
                .current_branch()
                .ok()
                .flatten()
                .unwrap_or_else(|| "HEAD".to_string()),
        };
        let diff = repo.diff_between_revs_unified(&base_owned, &head)?;
        let ignore = AiIgnoreRules::load_from_workspace(&repo_owned).ok();
        Ok::<_, DcError>((head, diff, ignore))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Git task join error: {err}")))??;

    let effective_model = if model_override.trim().is_empty() {
        provider_config.model.clone()
    } else {
        model_override.trim().to_string()
    };

    if raw_diff.trim().is_empty() {
        return Ok(GitBranchReviewResult {
            base_branch: base_branch.trim().to_string(),
            head_branch: resolved_head,
            findings: Vec::new(),
            excluded_files: 0,
            redacted_secrets: 0,
            truncated: false,
            provider_label: provider_config.label.clone(),
            model: effective_model,
        });
    }

    let sanitized = prepare_sanitized_git_diff(&raw_diff, ignore_rules.as_ref(), max_diff_tokens);

    let findings = run_ai_code_review_live_with_rules(
        provider_config,
        model_override,
        api_key,
        &sanitized.diff_text,
        &format!("branch:{base_branch}...{resolved_head}"),
        Some(repo_path),
        user_rules,
        ignore_rules.as_ref(),
        transport,
        cancel,
    )
    .await?;

    Ok(GitBranchReviewResult {
        base_branch: base_branch.trim().to_string(),
        head_branch: resolved_head,
        findings,
        excluded_files: sanitized.excluded_files,
        redacted_secrets: sanitized.redacted_secrets,
        truncated: sanitized.truncated,
        provider_label: provider_config.label.clone(),
        model: effective_model,
    })
}

fn clean_commit_message(raw: &str) -> String {
    let trimmed = raw.trim();
    let unfenced = if let Some(after) = trimmed.strip_prefix("```") {
        let body = after.find('\n').map(|i| &after[i + 1..]).unwrap_or(after);
        body.rfind("```").map(|end| &body[..end]).unwrap_or(body)
    } else {
        trimmed
    };
    unfenced
        .trim()
        .trim_matches('"')
        .trim_matches('`')
        .trim()
        .to_string()
}

fn extract_json_from_text(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    let body = if let Some(after) = trimmed.strip_prefix("```") {
        let b = after.find('\n').map(|i| &after[i + 1..]).unwrap_or(after);
        b.rfind("```").map(|end| &b[..end]).unwrap_or(b)
    } else {
        trimmed
    };
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if end < start {
        return None;
    }
    serde_json::from_str(&body[start..=end]).ok()
}

fn parse_pr_json(raw: &str, head_branch: &str) -> (String, String) {
    if let Some(val) = extract_json_from_text(raw) {
        let title = val
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("Changes from {head_branch}"));
        let desc = val
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if !desc.is_empty() {
            return (title, desc);
        }
    }
    let trimmed = raw.trim();
    let mut lines = trimmed.lines();
    let title = lines
        .next()
        .unwrap_or(head_branch)
        .trim_start_matches('#')
        .trim()
        .to_string();
    let body = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    (
        title,
        if body.is_empty() {
            trimmed.to_string()
        } else {
            body
        },
    )
}

fn parse_explain_json(raw: &str) -> (String, Vec<String>, Vec<String>) {
    if let Some(val) = extract_json_from_text(raw) {
        let summary = val
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let key_changes = val
            .get("keyChanges")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let risks = val
            .get("risks")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if !summary.is_empty() {
            return (summary, key_changes, risks);
        }
    }
    (raw.trim().to_string(), Vec::new(), Vec::new())
}

fn parse_merge_suggestion_json(raw: &str) -> (String, String) {
    if let Some(val) = extract_json_from_text(raw)
        && let Some(resolved) = val.get("resolvedContent").and_then(Value::as_str)
    {
        let explanation = val
            .get("explanation")
            .and_then(Value::as_str)
            .unwrap_or("Suggested merge resolution combining both sides.")
            .trim()
            .to_string();
        return (resolved.to_string(), explanation);
    }
    let clean = clean_commit_message(raw);
    (
        clean,
        "Suggested merge resolution generated by AI.".to_string(),
    )
}
