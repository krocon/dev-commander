//! Multi-provider AI, CLI agent runner, transparent context collector, and MCP registry (`crates/dc-ai`).

pub mod agent;
pub mod agent_loop;
pub mod agent_session;
pub mod agent_test_args;
pub mod agent_tools;
pub mod catalog;
pub mod chat_store;
pub mod claude_cli;
pub mod credentials;
pub mod git_workflows;
pub mod inline_completion;
mod line_endings;
pub mod live_workflows;
pub mod local_models;
pub mod mcp;
pub mod memory;
pub mod mentions;
pub mod models;
pub mod next_edit;
pub mod providers;
pub mod remote_tools;
pub mod rules;
pub mod sandbox;
pub mod sessions;
pub mod streaming;
pub mod transport;
pub mod worktree;

pub use catalog::{
    DiscoveredModelsResult, ModelApiMode, ModelCatalog, ModelCatalogEntry, ModelCatalogFile,
    ModelDiscoveryCache, ModelPricing, ModelThinkingMode, embedded_model_catalog,
    parse_anthropic_models_response, parse_gemini_models_response, parse_ollama_tags_response,
    parse_openai_models_response,
};
pub use local_models::{LocalAiModelInfo, probe_local_ai_runtimes};

pub use git_workflows::{
    CommitStyleAnalysis, DEFAULT_GIT_DIFF_MAX_TOKENS, GitBranchReviewResult,
    GitCommitMessageResult, GitCommitStyle, GitExplainChangesResult, GitMergeSuggestionResult,
    GitPrDescriptionResult, SanitizedGitDiff, explain_git_changes_live,
    generate_commit_message_live, generate_pr_description_live, infer_commit_style,
    prepare_sanitized_git_diff, review_git_branch_diff_live,
    suggest_merge_conflict_resolution_live,
};
pub use inline_completion::{
    DEFAULT_LOCAL_FIM_BASE_URL, DEFAULT_LOCAL_FIM_MODEL, FimTokenTemplate,
    INLINE_COMPLETION_CACHE_CAPACITY, InlineCompletionCacheKey, InlineCompletionCandidate,
    InlineCompletionCoordinator, InlineCompletionLruCache, InlineCompletionMode,
    InlineCompletionOpenTabContext, InlineCompletionRecentEdit, InlineCompletionRequest,
    InlineCompletionResponse, InlineCompletionStatusDto, InlineCompletionStatusKind,
    InlineCompletionTelemetry, LocalFimModelInfo, MAX_MULTI_LINE_LINES, MAX_PREFIX_CHARS,
    MAX_PREFIX_LINES, MAX_SINGLE_LINE_LINES, MAX_SUFFIX_CHARS, MAX_SUFFIX_LINES,
    TARGET_CLOUD_INLINE_LATENCY_MS, TARGET_LOCAL_INLINE_LATENCY_MS, build_cloud_fim_chat_request,
    build_ollama_fim_payload, build_openai_fim_payload, collect_index_signatures_for_completion,
    detect_local_fim_models, evaluate_inline_completion_status, extract_imports_from_source,
    is_inline_path_excluded, is_sensitive_inline_path, post_process_completion,
    truncate_prefix_window, truncate_suffix_window, validate_local_fim_url,
};
pub use next_edit::{
    NextEditCoordinator, NextEditHistoryEntry, NextEditMode, NextEditOpenFileWindow,
    NextEditProposal, NextEditRejectReason, NextEditRequest, NextEditResponse,
    build_next_edit_prompt, parse_next_edit_proposal, validate_next_edit_proposal,
};

pub use agent::{
    AIIGNORE_FILE_NAME, AgentApprovalPolicy, AgentCheckpoint, AgentCheckpointFile, AgentEvent,
    AgentPlanStep, AgentSessionEngine, AgentStepStatus, AgentToolCall, AgentToolKind, AiChangeSet,
    AiCodeReviewFinding, AiFilePatch, AiIgnoreRules, AiPatchHunk, CodeCitation, CodebaseQaAnswer,
    CommandRiskLevel, DCAIIGNORE_FILE_NAME, DEFAULT_COMMAND_ALLOWLIST_PREFIXES, PatchReviewStatus,
    ReviewCategory, ReviewSeverity, TerminalAiSuggestion, TokenBudgetSummary,
    classify_terminal_command_risk, command_matches_allowlist, estimate_token_budget,
    estimate_tokens, redact_agent_secrets,
};
pub use agent_loop::{
    AgentLoopV2Context, AgentLoopV2Request, AsyncBudgetApprover, AsyncPlanApprover,
    MAX_SUBAGENT_DEPTH, compact_history_if_needed, run_agent_loop_v2,
};
pub use agent_session::{
    AgentBudgetConfig, AgentBudgetDecision, AgentBudgetStatus, AgentMode, AgentPlanDecision,
    AgentPlanState, AgentRollbackResult, AgentSessionStatus, AgentSessionStore,
    AgentSessionSummary, AgentTranscriptEntry, AgentTranscriptKind,
    DEFAULT_AGENT_BUDGET_MAX_COST_USD, DEFAULT_AGENT_BUDGET_MAX_DURATION_SECS,
    DEFAULT_AGENT_BUDGET_MAX_TOKENS, DEFAULT_COMPACTION_TRIGGER_RATIO, PersistedAgentSession,
    validate_session_id, workspace_storage_hash,
};
pub use agent_tools::{
    AgentToolHost, HostFileEdit, HostFuture, NoopAgentToolHost, PreparedStagedEdit,
    builtin_agent_tool_specs_v2, collect_scoped_rule_files, execute_codebase_search,
    format_command_approval_preview, format_unified_diff_preview, map_tool_name_to_kind,
    prepare_edit_file, prepare_write_file,
};
pub use chat_store::{
    ChatHistoryStore, ChatSearchHit, PersistedChatMessage, PersistedChatSession,
    PersistedChatSessionSummary,
};
pub use memory::{
    MemoryProposal, PROJECT_MEMORY_REL_DIR, ProjectMemoryNote, SaveProjectMemoryRequest,
    delete_project_memory, list_project_memories, memories_to_context_items, sanitize_memory_slug,
    save_project_memory, validate_memory_slug,
};
pub use mentions::{
    ActiveSelectionSnapshot, DEFAULT_MAX_MENTION_BYTES, MAX_IMAGE_ATTACHMENT_BYTES,
    MAX_MENTION_BYTES_CAP, MAX_URL_FETCH_BYTES, MentionCandidate, MentionHostSnapshot, MentionKind,
    OpenTabSnapshot, ProblemSnapshot, ResolveMentionRequest, TerminalOutputSnapshot,
    TestFailureSnapshot, build_sanitized_text_item, filter_unified_diff_by_ignore,
    is_public_routable_ip, list_mention_candidates, resolve_mention, validate_safe_https_url,
};
pub use rules::{
    ActiveRuleEntry, ResolvedRulesReport, RuleSourceKind, USER_RULES_FILE_NAME, UserRuleEntry,
    load_user_rules, resolve_effective_rules, save_user_rules,
};
pub use sandbox::{
    BackgroundJobManager, BackgroundJobSnapshot, SandboxBackendKind, SandboxExecutionOutput,
    SandboxPolicy, SandboxStatus, build_macos_seatbelt_profile, detect_sandbox_status,
    escape_sbpl_string, execute_in_sandbox,
};
pub use sessions::{
    AgentSessionGlobalSettings, AgentSessionHubEvent, AgentSessionKind, CreateAgentSessionRequest,
    DEFAULT_GLOBAL_BUDGET_TOKENS, DEFAULT_GLOBAL_BUDGET_USD, DEFAULT_MAX_CONCURRENT_SESSIONS,
    GateCheckResult, InlineReviewCommentRequest, MAX_ALLOWED_CONCURRENT_SESSIONS,
    ManagedAgentSession, ManagedSessionStatus, ManagedSessionSummary, MultiAgentTargetSpec,
    MultiSessionStore, PendingSessionApproval, SessionApprovalOption, SessionCreatePrRequest,
    SessionGateConfig, SessionGateKind, SessionGateStatus, SessionGateSuiteResult,
    StartMultiAgentRequest, format_inline_review_prompt,
};
pub use worktree::{
    SessionIntegrationResult, SessionIntegrationStrategy, SessionIsolationMode, SessionReviewDiff,
    WorktreeBasePolicy, WorktreeDeletionReport, WorktreeProvisionOutcome,
    apply_accepted_markers_to_review_diff, apply_session_review_decision, build_agent_branch_name,
    compute_session_review_diff, inspect_worktree_unmerged, integrate_session_branch,
    prepare_session_worktree, remove_session_worktree, repo_worktree_hash, resolve_worktree_path,
    run_sandboxed_gate, run_sandboxed_shell_command, run_worktree_setup_command,
};

pub use live_workflows::{
    AsyncToolApprover, DEFAULT_CHAT_SYSTEM_PROMPT, InlineEditScopeMode, InlineEditStreamEvent,
    InlineEditTurn, LiveAgentSessionResult, TerminalErrorFixResult, answer_codebase_question_live,
    builtin_chat_read_tool_specs, explain_and_fix_terminal_output_live, generate_doc_comment_live,
    generate_inline_code_live, generate_inline_code_live_with_rules, run_ai_code_review_live,
    run_ai_code_review_live_with_rules, run_live_agent_session,
    run_streaming_chat_with_context_options, run_streaming_chat_with_read_tools,
    stream_inline_edit_live, suggest_terminal_command_live,
};

pub use claude_cli::{
    ClaudeLoginMode, ClaudeStreamEvent, CliAuthStatus, build_claude_cli_args,
    build_claude_cli_prompts, check_claude_auth_status, parse_claude_auth_status,
    parse_claude_stream_json_line, resolve_cli_binary, run_claude_auth_login,
    run_claude_auth_logout, stream_claude_cli_chat, stream_claude_cli_chat_with_options,
};
pub use credentials::{
    CachedSecretStore, InMemorySecretStore, KEYRING_SERVICE_NAME, OsKeyringStore, SecretStore,
    build_macos_security_add_stdin, encode_hex_lower, validate_secret_account,
    validate_secret_value,
};
pub use mcp::{
    IdeMcpBridgeSnapshot, MCP_SERVERS_FILE_NAME, McpClientManager, SecretStoreMcpAdapter,
    handle_ide_bridge_jsonrpc, list_exposed_ide_tools, list_exposed_tools_for_server,
    load_mcp_servers, save_mcp_servers, validate_mcp_server,
};
pub use models::{
    AiProviderCapabilities, AiProviderKind, AiStreamChunk, AiToolCallStreamDelta, AiUsageMetrics,
    AiWorkflow, ApiProviderConfig, ChatContentBlock, ChatMessage, ChatRole, ChatToolEvent,
    ChatToolEventStatus, CliAgentKind, CliAgentProfile, CliProviderConfig, ContextBundle,
    ContextItem, ContextItemKind, HttpProviderConfig, HttpProviderKind, InlineCodeResult,
    McpIdeToolDescriptor, McpResourceContent, McpResourceInfo, McpServerConfig, McpServerHealth,
    McpServerStatus, McpToolCallResult, McpToolInfo, McpTransportKind, ProviderCredentialStatus,
    QuickAiActionKind, ResolvedAiRoute, ThinkingConfig, ThinkingEffort, is_loopback_host,
    is_valid_env_var_name, looks_like_raw_secret, redact_secret, redact_secrets_in_text,
    unsupported_workflow_error, validate_provider_base_url,
};
pub use providers::{
    AI_PROVIDERS_FILE_NAME, AiChatRequest, AiHttpRequest, AnthropicProvider, CliAgentCommand,
    CliAgentMode, GeminiProvider, HttpAiProvider, HttpMethod, LocalOpenAiProvider, OpenAiProvider,
    PROJECT_RULE_FILES, SseStreamAssembler, build_cli_agent_command, build_quick_action_prompt,
    collect_project_rule_files, default_api_providers, default_claude_code_cli_provider,
    default_cli_agent_profiles, detect_cli_agents, detect_cli_agents_in_path,
    estimate_cost_for_usage, estimate_cost_usd, http_provider_for_kind, load_api_providers,
    load_default_ai_provider_setting, parse_non_stream_response, provider_credential_statuses,
    provider_credential_statuses_with_store, resolve_provider_api_key,
    resolve_provider_api_key_with_store, resolve_provider_for_workflow, save_api_providers,
};
pub use streaming::{ParsedTurnOutput, parse_non_stream_turn_response, parse_provider_sse_data};
pub use transport::{
    AiHttpTransport, AiStreamResult, AiTransportConfig, CancellationHandle, LlmToolCallRequest,
    LlmToolSpec, LlmTurnOutput, SanitizationStats, sanitize_chat_request,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn sample_chat_request() -> AiChatRequest {
        let mut context = ContextBundle::default();
        context.add_item(ContextItem::new(
            "ctx-1",
            ContextItemKind::Selection,
            "@selection",
            Some("src/main.rs".to_string()),
            "fn add(a: i32, b: i32) -> i32 { a + b }",
            true,
        ));
        context.add_item(ContextItem::new(
            "ctx-excluded",
            ContextItemKind::OpenFile,
            "@ignored.rs",
            Some("src/ignored.rs".to_string()),
            "should not be sent",
            false,
        ));

        AiChatRequest {
            model: String::new(),
            system_prompt: Some("You are Dev Commander AI.".to_string()),
            messages: vec![ChatMessage::text(
                "m1",
                ChatRole::User,
                "Explain this function.",
                "2026-12-04T20:00:00Z",
            )],
            context,
            max_tokens: Some(1024),
            temperature: Some(0.2),
            stream: true,
            ..AiChatRequest::default()
        }
    }

    #[test]
    fn assembles_anthropic_mock_sse_stream_across_split_chunks() {
        let sse_fixture = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_01\",\"usage\":{\"input_tokens\":42}}}\n\n",
            ": keep-alive ping\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello \"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"from Claude!\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":17}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );

        let mut assembler = SseStreamAssembler::new(HttpProviderKind::Anthropic);
        let mut chunks = Vec::new();
        for slice in sse_fixture.as_bytes().chunks(29) {
            chunks.extend(assembler.push_bytes(slice).expect("parse anthropic chunk"));
        }
        chunks.extend(assembler.finish().expect("finish anthropic stream"));

        assert_eq!(assembler.assembled_text(), "Hello from Claude!");
        assert!(assembler.is_done());
        assert_eq!(assembler.finish_reason(), Some("end_turn"));
        assert_eq!(assembler.usage_tokens(), Some(17));
        assert!(chunks.iter().any(|c| c.done));
    }

    #[test]
    fn assembles_openai_mock_sse_stream_with_done_sentinel() {
        let sse_fixture = concat!(
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\"},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"fn \"},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"main() {}\"},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"total_tokens\":64}}\r\n\r\n",
            "data: [DONE]\r\n\r\n"
        );

        let mut assembler = SseStreamAssembler::new(HttpProviderKind::OpenAi);
        for slice in sse_fixture.as_bytes().chunks(23) {
            assembler.push_bytes(slice).expect("parse openai sse chunk");
        }
        assembler.finish().expect("finish openai stream");

        assert_eq!(assembler.assembled_text(), "fn main() {}");
        assert!(assembler.is_done());
        assert_eq!(assembler.finish_reason(), Some("stop"));
        assert_eq!(assembler.usage_tokens(), Some(64));
    }

    #[test]
    fn assembles_gemini_mock_sse_stream() {
        let sse_fixture = concat!(
            "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Gemini \"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"4 Neon\"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\" ready.\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"totalTokenCount\":128}}\n\n"
        );

        let mut assembler = SseStreamAssembler::new(HttpProviderKind::Gemini);
        for slice in sse_fixture.as_bytes().chunks(31) {
            assembler.push_bytes(slice).expect("parse gemini sse chunk");
        }
        assembler.finish().expect("finish gemini stream");

        assert_eq!(assembler.assembled_text(), "Gemini 4 Neon ready.");
        assert!(assembler.is_done());
        assert_eq!(assembler.finish_reason(), Some("STOP"));
        assert_eq!(assembler.usage_tokens(), Some(128));
    }

    #[test]
    fn assembles_local_ollama_openai_and_native_streams() {
        // 1. OpenAI-compatible SSE stream from Ollama / LM Studio
        let openai_sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"local \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"qwen2.5\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut assembler = SseStreamAssembler::new(HttpProviderKind::LocalOpenAi);
        assembler
            .push_str(openai_sse)
            .expect("parse local openai sse");
        assert_eq!(assembler.assembled_text(), "local qwen2.5");
        assert!(assembler.is_done());

        // 2. Native Ollama JSON frames
        let ollama_native = concat!(
            "{\"message\":{\"role\":\"assistant\",\"content\":\"hello \"},\"done\":false}\n\n",
            "{\"message\":{\"role\":\"assistant\",\"content\":\"ollama\"},\"done\":true,\"done_reason\":\"stop\",\"eval_count\":19}\n\n"
        );
        let mut native_assembler = SseStreamAssembler::new(HttpProviderKind::LocalOpenAi);
        native_assembler
            .push_str(ollama_native)
            .expect("parse native ollama");
        assert_eq!(native_assembler.assembled_text(), "hello ollama");
        assert!(native_assembler.is_done());
        assert_eq!(native_assembler.usage_tokens(), Some(19));
    }

    #[test]
    fn request_builders_and_debug_never_leak_api_keys_and_reject_cli_from_http() {
        let providers = default_api_providers();
        let req = sample_chat_request();
        let fake_secret = "sk-ant-api03-supersecretvalue999999";

        for cfg in &providers {
            let serialized = serde_json::to_string(cfg).expect("serialize provider config");
            assert!(!serialized.contains(fake_secret));
            assert!(!serialized.contains("sk-"));
            cfg.validate().expect("default provider config valid");

            if cfg.kind.capabilities().is_cli {
                assert!(
                    HttpProviderConfig::try_from_config(cfg).is_err(),
                    "CLI provider must be rejected from HttpProviderConfig"
                );
                continue;
            }

            let http_cfg = HttpProviderConfig::try_from_config(cfg).expect("http provider cfg");
            let provider = http_provider_for_kind(http_cfg.http_kind());
            let key = match http_cfg.http_kind() {
                HttpProviderKind::LocalOpenAi => None,
                _ => Some(fake_secret),
            };
            let http = provider
                .build_request(&http_cfg, &req, key)
                .expect("build http request");

            assert_eq!(http.method, HttpMethod::Post);
            assert_ne!(http.method.as_str(), "CLI");

            let debug_output = format!("{http:?}");
            assert!(
                !debug_output.contains(fake_secret),
                "Debug output leaked secret for {:?}",
                cfg.kind
            );

            // Included context is present; excluded context is absent.
            let body_json = http.body.to_string();
            assert!(body_json.contains("fn add(a: i32, b: i32)"));
            assert!(!body_json.contains("should not be sent"));
        }
    }

    #[test]
    fn secret_redaction_and_config_validation_reject_raw_keys() {
        assert_eq!(redact_secret(""), "");
        assert_eq!(redact_secret("sk-proj-secret123"), "[REDACTED]");

        let scrubbed = redact_secrets_in_text(
            "Authorization: Bearer sk-proj-abc12345 failed for key=AIzaSyTestKey12345",
        );
        assert!(!scrubbed.contains("sk-proj-abc12345"));
        assert!(!scrubbed.contains("AIzaSyTestKey12345"));
        assert!(scrubbed.contains("[REDACTED]"));

        let bad_cfg = ApiProviderConfig {
            id: "bad".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Bad".to_string(),
            model: "claude-sonnet-5-5".to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: Some("sk-ant-api03-raw-key".to_string()),
            enabled: true,
        };
        assert!(bad_cfg.validate().is_err());
        let debug_str = format!("{bad_cfg:?}");
        assert!(!debug_str.contains("sk-ant-api03-raw-key"));
    }

    #[test]
    fn collects_project_rule_files_into_transparent_context_bundle() {
        let dir = TempDir::new().expect("create temp workspace");
        fs::write(dir.path().join("AGENTS.md"), "# Agents rules\nUse Rust.").expect("write AGENTS");
        fs::write(dir.path().join("CLAUDE.md"), "# Claude rules\nNo unwrap.")
            .expect("write CLAUDE");
        fs::write(dir.path().join("GEMINI.md"), "# Gemini rules\nUse signals.")
            .expect("write GEMINI");

        let mut bundle = collect_project_rule_files(dir.path()).expect("collect rules");
        assert_eq!(bundle.items.len(), 3);
        assert!(
            bundle
                .items
                .iter()
                .all(|i| i.kind == ContextItemKind::ProjectRules)
        );
        assert!(bundle.items.iter().all(|i| i.included));
        let full_bytes = bundle.total_bytes;
        assert!(full_bytes > 0);

        // User toggles off CLAUDE.md and byte count updates transparently.
        assert!(bundle.set_included("rule-claude-md", false));
        assert!(bundle.total_bytes < full_bytes);
        let rendered = bundle.render_prompt_section();
        assert!(rendered.contains("AGENTS.md"));
        assert!(!rendered.contains("No unwrap."));
        assert!(rendered.contains("GEMINI.md"));
    }

    #[test]
    fn detects_cli_agents_in_path_and_builds_commands() {
        let bin_dir = TempDir::new().expect("create temp bin dir");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let claude_path = bin_dir.path().join("claude");
            fs::write(&claude_path, "#!/bin/sh\necho ok\n").expect("write mock claude");
            let mut perms = fs::metadata(&claude_path).expect("metadata").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&claude_path, perms).expect("chmod");
        }
        #[cfg(windows)]
        {
            fs::write(bin_dir.path().join("claude.cmd"), "@echo ok\r\n")
                .expect("write mock claude");
        }

        let path_val = std::env::join_paths([bin_dir.path()]).expect("join path");
        let profiles = detect_cli_agents_in_path(Some(path_val.as_os_str()));
        let claude = profiles
            .iter()
            .find(|p| p.kind == CliAgentKind::ClaudeCode)
            .expect("claude profile");
        let gemini = profiles
            .iter()
            .find(|p| p.kind == CliAgentKind::GeminiCli)
            .expect("gemini profile");
        let codex = profiles
            .iter()
            .find(|p| p.kind == CliAgentKind::CodexCli)
            .expect("codex profile");

        assert!(claude.available);
        assert!(!gemini.available);
        assert!(!codex.available);

        let interactive = build_cli_agent_command(claude, CliAgentMode::Interactive, None, None)
            .expect("interactive cmd");
        assert_eq!(interactive.program, "claude");
        assert!(interactive.args.is_empty());

        let headless_claude = build_cli_agent_command(
            claude,
            CliAgentMode::HeadlessJson,
            Some("Fix tests"),
            Some(bin_dir.path()),
        )
        .expect("headless claude");
        assert!(headless_claude.args.contains(&"stream-json".to_string()));
        assert!(headless_claude.cwd.is_some());

        let headless_codex =
            build_cli_agent_command(codex, CliAgentMode::HeadlessJson, Some("Audit diff"), None)
                .expect("headless codex");
        assert_eq!(headless_codex.args[0], "exec");
        assert_eq!(headless_codex.args[1], "--json");
    }

    #[test]
    fn builds_prompts_for_all_quick_ai_actions() {
        let explain = build_quick_action_prompt(
            QuickAiActionKind::ExplainCode,
            "const x = 1;",
            Some("ts"),
            None,
        );
        assert!(explain.contains("Explain"));

        let fix = build_quick_action_prompt(
            QuickAiActionKind::FixDiagnostic,
            "let x: number = 'a';",
            Some("ts"),
            Some("TS2322: Type 'string' is not assignable to type 'number'"),
        );
        assert!(fix.contains("TS2322"));

        let tests = build_quick_action_prompt(
            QuickAiActionKind::GenerateUnitTests,
            "pub fn sum(a: i32, b: i32) -> i32 { a + b }",
            Some("rust"),
            None,
        );
        assert!(tests.contains("unit tests"));

        let commit = build_quick_action_prompt(
            QuickAiActionKind::GenerateCommitMessage,
            "+fn new_feature() {}",
            None,
            None,
        );
        assert!(commit.contains("Conventional Commit"));

        let inline = build_quick_action_prompt(
            QuickAiActionKind::GenerateInlineCode,
            "function greet() {}",
            Some("ts"),
            Some("Accept a name parameter"),
        );
        assert!(inline.contains("Accept a name parameter"));
    }

    #[test]
    fn mcp_config_roundtrip_and_explicit_opt_in_guard() {
        let dir = TempDir::new().expect("create temp config dir");
        assert!(load_mcp_servers(dir.path()).expect("load empty").is_empty());

        // Default-deny opt-in guard
        assert!(list_exposed_ide_tools(false).is_empty());
        let tools = list_exposed_ide_tools(true);
        assert!(tools.len() >= 4);
        assert!(tools.iter().all(|t| t.read_only));

        let servers = vec![
            McpServerConfig {
                id: "mcp-fs".to_string(),
                name: "Workspace Context".to_string(),
                command: "npx".to_string(),
                args: vec![
                    "-y".to_string(),
                    "@modelcontextprotocol/server-filesystem".to_string(),
                ],
                enabled: true,
                expose_ide_context_opt_in: false,
                transport: McpTransportKind::Stdio,
                ..McpServerConfig::default()
            },
            McpServerConfig {
                id: "mcp-ide".to_string(),
                name: "Dev Commander IDE Bridge".to_string(),
                command: "dc".to_string(),
                args: vec!["mcp".to_string()],
                enabled: true,
                expose_ide_context_opt_in: true,
                transport: McpTransportKind::Stdio,
                ..McpServerConfig::default()
            },
        ];

        assert!(list_exposed_tools_for_server(&servers[0]).is_empty());
        assert!(!list_exposed_tools_for_server(&servers[1]).is_empty());

        save_mcp_servers(dir.path(), &servers).expect("save mcp servers");
        let loaded = load_mcp_servers(dir.path()).expect("load mcp servers");
        assert_eq!(loaded, servers);

        // Reject raw secret in MCP server arguments
        let leaky = vec![McpServerConfig {
            id: "mcp-bad".to_string(),
            name: "Leaky".to_string(),
            command: "node".to_string(),
            args: vec!["--token".to_string(), "sk-ant-api03-leak".to_string()],
            enabled: true,
            expose_ide_context_opt_in: false,
            transport: McpTransportKind::Stdio,
            ..McpServerConfig::default()
        }];
        assert!(save_mcp_servers(dir.path(), &leaky).is_err());
    }

    #[test]
    fn merges_claude_code_cli_into_legacy_provider_configs_and_resolves_keyring_and_claude_login() {
        let dir = TempDir::new().expect("temp dir");
        // Write a legacy ai_providers.json without claude-code-cli
        let legacy = vec![ApiProviderConfig {
            id: "anthropic-claude".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic Claude".to_string(),
            model: "claude-sonnet-5-5".to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: Some("DC_TEST_KEYRING_ANTHROPIC_KEY".to_string()),
            enabled: true,
        }];
        save_api_providers(dir.path(), &legacy).expect("save legacy");
        let loaded = load_api_providers(dir.path()).expect("load merged");
        assert!(
            loaded
                .iter()
                .any(|p| p.id == "claude-code-cli" && p.kind == AiProviderKind::ClaudeCodeCli),
            "load_api_providers must merge claude-code-cli into legacy files"
        );

        let store = InMemorySecretStore::new();
        store
            .set_secret(
                "DC_TEST_KEYRING_ANTHROPIC_KEY",
                "sk-ant-test-key-from-store",
            )
            .expect("store secret");

        let claude_auth = CliAuthStatus {
            agent: CliAgentKind::ClaudeCode,
            installed: true,
            logged_in: true,
            auth_method: Some("claude.ai".to_string()),
            account_label: Some("user@example.com".to_string()),
            subscription: Some("pro".to_string()),
            detail: None,
        };

        let statuses = provider_credential_statuses_with_store(&loaded, &store, Some(&claude_auth));
        let cli_status = statuses
            .iter()
            .find(|s| s.id == "claude-code-cli")
            .expect("cli status");
        assert!(cli_status.ready);
        assert!(cli_status.has_credentials);
        assert_eq!(cli_status.credential_source, "claude-login:pro");

        let api_status = statuses
            .iter()
            .find(|s| s.id == "anthropic-claude")
            .expect("api status");
        assert!(api_status.ready);
        assert!(api_status.has_credentials);
        assert_eq!(
            api_status.credential_source,
            "keyring:DC_TEST_KEYRING_ANTHROPIC_KEY"
        );
    }

    #[test]
    fn resolve_provider_for_workflow_prefers_logged_in_claude_cli_over_local_ollama_and_honors_default_setting()
     {
        let dir = TempDir::new().expect("temp dir");
        let isolated_providers = vec![
            default_claude_code_cli_provider(),
            ApiProviderConfig {
                id: "anthropic-claude".to_string(),
                kind: AiProviderKind::Anthropic,
                label: "Anthropic Claude".to_string(),
                model: "claude-sonnet-5-5".to_string(),
                base_url: "https://api.anthropic.com".to_string(),
                api_key_env_var: Some("DC_TEST_RESOLVE_ANTHROPIC_KEY".to_string()),
                enabled: true,
            },
            ApiProviderConfig {
                id: "openai-gpt".to_string(),
                kind: AiProviderKind::OpenAi,
                label: "OpenAI ChatGPT / Codex".to_string(),
                model: "gpt-6.2-sol".to_string(),
                base_url: "https://api.openai.com".to_string(),
                api_key_env_var: Some("DC_TEST_RESOLVE_OPENAI_KEY".to_string()),
                enabled: true,
            },
            ApiProviderConfig {
                id: "google-gemini".to_string(),
                kind: AiProviderKind::Gemini,
                label: "Google Gemini".to_string(),
                model: "gemini-4-neon".to_string(),
                base_url: "https://generativelanguage.googleapis.com".to_string(),
                api_key_env_var: Some("DC_TEST_RESOLVE_GEMINI_KEY".to_string()),
                enabled: true,
            },
            ApiProviderConfig {
                id: "local-ollama".to_string(),
                kind: AiProviderKind::LocalOpenAi,
                label: "Local Ollama".to_string(),
                model: "qwen2.5-coder:14b".to_string(),
                base_url: "http://127.0.0.1:11434".to_string(),
                api_key_env_var: None,
                enabled: true,
            },
        ];
        save_api_providers(dir.path(), &isolated_providers).expect("save isolated providers");

        let store = InMemorySecretStore::new();
        let claude_logged_in = CliAuthStatus {
            agent: CliAgentKind::ClaudeCode,
            installed: true,
            logged_in: true,
            auth_method: Some("claude.ai".to_string()),
            account_label: Some("user@example.com".to_string()),
            subscription: Some("max".to_string()),
            detail: None,
        };
        let claude_logged_out = CliAuthStatus {
            agent: CliAgentKind::ClaudeCode,
            installed: true,
            logged_in: false,
            auth_method: None,
            account_label: None,
            subscription: None,
            detail: None,
        };

        // 1. With Claude Code logged in and no API keys, every CLI-compatible workflow must pick
        //    claude-code-cli instead of falling back to http://127.0.0.1:11434 (Local Ollama).
        for workflow in [
            AiWorkflow::GitWorkflow,
            AiWorkflow::CodeReview,
            AiWorkflow::DocGeneration,
            AiWorkflow::TerminalSuggest,
            AiWorkflow::CodebaseQa,
            AiWorkflow::Chat,
            AiWorkflow::InlineCode,
        ] {
            let (cfg, key) = resolve_provider_for_workflow(
                dir.path(),
                None,
                workflow,
                &store,
                Some(&claude_logged_in),
            )
            .expect("resolve with logged-in Claude CLI");
            assert_eq!(
                cfg.kind,
                AiProviderKind::ClaudeCodeCli,
                "workflow {workflow:?} must select ClaudeCodeCli when logged in"
            );
            assert!(key.is_none());
        }

        // 2. HTTP-only workflows must never auto-select ClaudeCodeCli even when logged in.
        for workflow in [
            AiWorkflow::AgentLoop,
            AiWorkflow::InlineFim,
            AiWorkflow::NextEdit,
        ] {
            let (cfg, _) = resolve_provider_for_workflow(
                dir.path(),
                None,
                workflow,
                &store,
                Some(&claude_logged_in),
            )
            .expect("HTTP-only workflow resolves LocalOpenAi fallback");
            assert_eq!(cfg.kind, AiProviderKind::LocalOpenAi);
        }

        // 3. When Claude Code is NOT logged in and no cloud key exists, fall back to Local Ollama.
        let (fallback_cfg, _) = resolve_provider_for_workflow(
            dir.path(),
            None,
            AiWorkflow::GitWorkflow,
            &store,
            Some(&claude_logged_out),
        )
        .expect("logged-out Claude CLI falls back to Local Ollama");
        assert_eq!(fallback_cfg.kind, AiProviderKind::LocalOpenAi);

        // 4. Persisted Settings > Tools `aiDefaultProvider = "claude-code"` keeps Claude Code CLI
        //    selected for GitWorkflow even when another cloud API key (e.g. OpenAI) is configured,
        //    while AgentLoop automatically picks the ready OpenAI HTTP provider.
        store
            .set_secret("DC_TEST_RESOLVE_OPENAI_KEY", "sk-test-openai-key-12345")
            .expect("store openai key");
        fs::write(
            dir.path().join("ide_settings.json"),
            r#"{"languagesAndTools":{"aiDefaultProvider":"claude-code"}}"#,
        )
        .expect("write ide_settings.json");

        let (git_cfg, git_key) = resolve_provider_for_workflow(
            dir.path(),
            None,
            AiWorkflow::GitWorkflow,
            &store,
            Some(&claude_logged_in),
        )
        .expect("resolve preferred claude-code for GitWorkflow");
        assert_eq!(git_cfg.kind, AiProviderKind::ClaudeCodeCli);
        assert!(git_key.is_none());

        let (agent_cfg, agent_key) = resolve_provider_for_workflow(
            dir.path(),
            None,
            AiWorkflow::AgentLoop,
            &store,
            Some(&claude_logged_in),
        )
        .expect("resolve HTTP provider for AgentLoop");
        assert_eq!(agent_cfg.kind, AiProviderKind::OpenAi);
        assert_eq!(agent_key.as_deref(), Some("sk-test-openai-key-12345"));

        // 5. Switching `aiDefaultProvider` to `"gemini-cli"` without a Gemini key still picks a
        //    ready provider (OpenAI here, or Claude CLI if no cloud keys exist).
        fs::write(
            dir.path().join("ide_settings.json"),
            r#"{"languagesAndTools":{"aiDefaultProvider":"gemini-cli"}}"#,
        )
        .expect("write gemini preference");
        let (fallback_cloud, _) = resolve_provider_for_workflow(
            dir.path(),
            None,
            AiWorkflow::GitWorkflow,
            &store,
            Some(&claude_logged_in),
        )
        .expect("missing gemini key falls through to ready cloud provider");
        assert_eq!(fallback_cloud.kind, AiProviderKind::OpenAi);

        // With a Gemini key present, `aiDefaultProvider = "gemini-cli"` selects Google Gemini.
        store
            .set_secret("DC_TEST_RESOLVE_GEMINI_KEY", "AIza-test-gemini-key-12345")
            .expect("store gemini key");
        let (gemini_cfg, gemini_key) = resolve_provider_for_workflow(
            dir.path(),
            None,
            AiWorkflow::GitWorkflow,
            &store,
            Some(&claude_logged_in),
        )
        .expect("resolve preferred gemini-cli");
        assert_eq!(gemini_cfg.kind, AiProviderKind::Gemini);
        assert_eq!(gemini_key.as_deref(), Some("AIza-test-gemini-key-12345"));
    }
}
