//! Parallel Agent Sessions (Prompt 015), Context Engine (Prompt 016), and Next-Edit /
//! Streamed Inline-Edit / Git AI Workflows (Prompt 017) part of `export_ipc_types`.

use super::{TypeCollector, ser};
use serde_json::{Value, json};

pub(super) fn register_types(c: &mut TypeCollector) {
    // 9c. Parallel Agent Sessions, Worktrees, Review & Gates (Prompt 015)
    c.register::<dc_ai::AgentSessionKind>();
    c.register::<dc_ai::ManagedSessionStatus>();
    c.register::<dc_ai::SessionIsolationMode>();
    c.register::<dc_ai::WorktreeBasePolicy>();
    c.register::<dc_ai::SessionIntegrationStrategy>();
    c.register::<dc_ai::SessionGateKind>();
    c.register::<dc_ai::SessionGateStatus>();
    c.register::<dc_ai::GateCheckResult>();
    c.register::<dc_ai::SessionGateConfig>();
    c.register::<dc_ai::SessionGateSuiteResult>();
    c.register::<dc_ai::AgentSessionGlobalSettings>();
    c.register::<dc_ai::SessionApprovalOption>();
    c.register::<dc_ai::PendingSessionApproval>();
    c.register::<dc_ai::ManagedAgentSession>();
    c.register::<dc_ai::ManagedSessionSummary>();
    c.register::<dc_ai::CreateAgentSessionRequest>();
    c.register::<dc_ai::MultiAgentTargetSpec>();
    c.register::<dc_ai::StartMultiAgentRequest>();
    c.register::<dc_ai::InlineReviewCommentRequest>();
    c.register::<dc_ai::SessionCreatePrRequest>();
    c.register::<dc_ai::WorktreeProvisionOutcome>();
    c.register::<dc_ai::WorktreeDeletionReport>();
    c.register::<dc_ai::SessionReviewDiff>();
    c.register::<dc_ai::SessionIntegrationResult>();
    c.register::<dc_ai::AgentSessionHubEvent>();

    // Context Engine (Prompt 016)
    c.register::<dc_ai::ContextItemKind>();
    c.register::<dc_ai::ContextItem>();
    c.register::<dc_ai::ContextBundle>();
    c.register::<dc_ai::MentionKind>();
    c.register::<dc_ai::ResolveMentionRequest>();
    c.register::<dc_ai::MentionCandidate>();
    c.register::<dc_ai::RuleSourceKind>();
    c.register::<dc_ai::UserRuleEntry>();
    c.register::<dc_ai::ActiveRuleEntry>();
    c.register::<dc_ai::ResolvedRulesReport>();
    c.register::<dc_ai::PersistedChatMessage>();
    c.register::<dc_ai::PersistedChatSessionSummary>();
    c.register::<dc_ai::PersistedChatSession>();
    c.register::<dc_ai::ChatSearchHit>();
    c.register::<dc_ai::ProjectMemoryNote>();
    c.register::<dc_ai::SaveProjectMemoryRequest>();
    c.register::<dc_ai::MemoryProposal>();

    // Next-Edit, Streamed Inline-Edit, Inline-Completion Status & AI Git Workflows (Prompt 017)
    c.register::<dc_ai::InlineCompletionMode>();
    c.register::<dc_ai::InlineCompletionStatusKind>();
    c.register::<dc_ai::InlineCompletionTelemetry>();
    c.register::<dc_ai::InlineCompletionStatusDto>();
    c.register::<dc_ai::InlineCompletionRecentEdit>();
    c.register::<dc_ai::InlineCompletionOpenTabContext>();
    c.register::<dc_ai::InlineCompletionRequest>();
    c.register::<dc_ai::InlineCompletionCandidate>();
    c.register::<dc_ai::InlineCompletionResponse>();
    c.register::<dc_ai::LocalFimModelInfo>();
    c.register::<dc_ai::NextEditMode>();
    c.register::<dc_ai::NextEditHistoryEntry>();
    c.register::<dc_ai::NextEditOpenFileWindow>();
    c.register::<dc_ai::NextEditRequest>();
    c.register::<dc_ai::NextEditProposal>();
    c.register::<dc_ai::NextEditResponse>();
    c.register::<dc_ai::InlineEditScopeMode>();
    c.register::<dc_ai::InlineEditTurn>();
    c.register::<dc_ai::InlineEditStreamEvent>();
    c.register::<dc_ai::GitCommitStyle>();
    c.register::<dc_ai::GitCommitMessageResult>();
    c.register::<dc_ai::GitPrDescriptionResult>();
    c.register::<dc_ai::GitExplainChangesResult>();
    c.register::<dc_ai::GitMergeSuggestionResult>();
    c.register::<dc_ai::GitBranchReviewResult>();
    c.register::<dc_ai::CommandRiskLevel>();
    c.register::<dc_ai::TerminalAiSuggestion>();
    c.register::<dc_ai::TerminalErrorFixResult>();
}

pub(super) fn agent_sessions_fixtures() -> Result<Value, String> {
    let agent_sessions_settings = dc_ai::AgentSessionGlobalSettings::default();
    let agent_session_summary = dc_ai::ManagedSessionSummary {
        id: "asess-1001".to_string(),
        title: "Add multiply helper".to_string(),
        workspace_root: "/workspace".to_string(),
        effective_root: "/config/worktrees/abc/asess-1001".to_string(),
        agent_kind: dc_ai::AgentSessionKind::Acp,
        agent_id: "project:fake-acp".to_string(),
        agent_label: "Fake ACP E2E".to_string(),
        isolation: dc_ai::SessionIsolationMode::Worktree,
        branch_name: Some("agent/add-multiply-1001".to_string()),
        worktree_path: Some("/config/worktrees/abc/asess-1001".to_string()),
        status: dc_ai::ManagedSessionStatus::Completed,
        status_detail: None,
        changed_files_count: 1,
        additions: 4,
        deletions: 0,
        gates: dc_ai::SessionGateSuiteResult::default(),
        used_tokens: 1200,
        used_cost_usd: 0.012,
        cost_known: true,
        duration_ms: 4200,
        created_at_ms: 1_700_000_000_000,
        updated_at_ms: 1_700_000_004_200,
        archived: false,
        comparison_group_id: Some("cmp-1".to_string()),
        entry_source: Some("sessionsCenter".to_string()),
        pull_request_url: None,
        pending_approval: None,
    };
    let agent_session_review = dc_ai::SessionReviewDiff {
        session_id: "asess-1001".to_string(),
        effective_root: "/config/worktrees/abc/asess-1001".to_string(),
        base_commit: Some("deadbeef".to_string()),
        branch_name: Some("agent/add-multiply-1001".to_string()),
        files: vec![dc_ai::AiFilePatch::from_contents(
            "src/math.ts",
            "export const x = 1;\n",
            "export const x = 1;\nexport const y = 2;\n",
        )],
        total_additions: 1,
        total_deletions: 0,
        accepted_files: Vec::new(),
        accepted_hunks: Vec::new(),
        accepted_hunk_count: 0,
        total_hunk_count: 1,
    };
    let agent_session_integration = dc_ai::SessionIntegrationResult {
        integrated: true,
        strategy: dc_ai::SessionIntegrationStrategy::Merge,
        has_conflicts: false,
        conflicting_files: Vec::new(),
        conflict_root: None,
        commit_hash: Some("cafebabe".to_string()),
        output: "Merge made by the 'ort' strategy.".to_string(),
    };
    let agent_session_wt_delete = dc_ai::WorktreeDeletionReport {
        removed: true,
        requires_force: false,
        unmerged_commits: 0,
        dirty_files: 0,
        branch_deleted: true,
        worktree_path: Some("/config/worktrees/abc/asess-1001".to_string()),
        message: "Removed worktree cleanly.".to_string(),
    };
    let agent_session_hub_event = dc_ai::AgentSessionHubEvent::SessionUpdated {
        session: Box::new(agent_session_summary.clone()),
    };
    Ok(json!({
        "settings": ser(&agent_sessions_settings)?,
        "summary": ser(&agent_session_summary)?,
        "reviewDiff": ser(&agent_session_review)?,
        "integrationResult": ser(&agent_session_integration)?,
        "worktreeDeletion": ser(&agent_session_wt_delete)?,
        "hubEvent": ser(&agent_session_hub_event)?,
    }))
}

pub(super) fn context_engine_fixtures() -> Result<Value, String> {
    let ctx_mention_item = dc_ai::build_sanitized_text_item(
        "mention-file-1".to_string(),
        dc_ai::ContextItemKind::OpenFile,
        "@file:math.ts".to_string(),
        Some("src/math.ts".to_string()),
        "export function add(a: number, b: number) { return a + b; }",
        24 * 1024,
    );
    let ctx_mention_candidate = dc_ai::MentionCandidate {
        kind: dc_ai::MentionKind::File,
        target: "src/math.ts".to_string(),
        label: "math.ts".to_string(),
        detail: "src/math.ts".to_string(),
    };
    let ctx_rules_report = dc_ai::ResolvedRulesReport {
        rules: vec![dc_ai::ActiveRuleEntry {
            id: "rule:AGENTS.md".to_string(),
            source_kind: dc_ai::RuleSourceKind::AgentsMd,
            title: "AGENTS.md".to_string(),
            path: "AGENTS.md".to_string(),
            scope: "root".to_string(),
            match_reason: "Workspace root rule".to_string(),
            matched_glob: None,
            precedence: 10,
            byte_len: 28,
            token_estimate: 7,
            truncated: false,
            truncation_notice: None,
            content: "Always run tests before done".to_string(),
        }],
        total_bytes: 28,
        total_tokens: 7,
    };
    let ctx_semantic_status = dc_index::SemanticIndexStatus {
        mode: dc_index::SemanticIndexMode::Hybrid,
        provider: dc_index::EmbeddingProviderKind::Ollama,
        model: "nomic-embed-text".to_string(),
        cloud_consent: false,
        total_chunks: 42,
        embedded_chunks: 42,
        pending_chunks: 0,
        vector_dimensions: 768,
        exact_scan_limit: 50_000,
        reason: "Hybrid active (FTS5 + 42 vectors + import graph, model 'nomic-embed-text')."
            .to_string(),
    };
    let ctx_hybrid_result = dc_index::HybridSearchResult {
        query: "add numbers".to_string(),
        mode: dc_index::SemanticIndexMode::Hybrid,
        model: "nomic-embed-text".to_string(),
        hits: vec![dc_index::HybridSearchHit {
            chunk_id: "src/math.ts#1-3#0".to_string(),
            rel_path: "src/math.ts".to_string(),
            symbol_name: Some("add".to_string()),
            symbol_kind: Some("function".to_string()),
            start_line: 1,
            end_line: 3,
            language: "typescript".to_string(),
            snippet: "export function add(a: number, b: number) { return a + b; }".to_string(),
            score: 0.025,
            fts_score: 1.5,
            vector_score: Some(0.91),
            graph_boost: 0.003,
            match_reasons: vec!["FTS5 #1".to_string(), "Vector cosine 0.91".to_string()],
        }],
        elapsed_ms: 4,
        total_chunks: 42,
        embedded_chunks: 42,
        ignored_filtered: 0,
        notice: None,
    };
    let ctx_memory_note = dc_ai::ProjectMemoryNote {
        id: "memory:build-rules".to_string(),
        slug: "build-rules".to_string(),
        title: "Build Rules".to_string(),
        rel_path: ".dc/memory/build-rules.md".to_string(),
        content: "Use pnpm check before commit.".to_string(),
        tags: vec!["ci".to_string()],
        source: "agent-confirmed".to_string(),
        updated_at_ms: 1_765_000_000_000,
        byte_len: 29,
        token_estimate: 8,
    };
    let ctx_chat_summary = dc_ai::PersistedChatSessionSummary {
        id: "chat-1".to_string(),
        title: "Context Engine Design".to_string(),
        workspace_root: "/workspace".to_string(),
        provider_id: "anthropic-claude".to_string(),
        model: "claude-sonnet-4-6".to_string(),
        created_at_ms: 1_765_000_000_000,
        updated_at_ms: 1_765_000_005_000,
        message_count: 2,
        preview: "Use hybrid search.".to_string(),
    };
    let req_resolve_mention = dc_ai::ResolveMentionRequest {
        kind: Some(dc_ai::MentionKind::File),
        target: Some("src/math.ts".to_string()),
        ..Default::default()
    };
    Ok(json!({
        "mentionItem": ser(&ctx_mention_item)?,
        "mentionCandidate": ser(&ctx_mention_candidate)?,
        "rulesReport": ser(&ctx_rules_report)?,
        "semanticStatus": ser(&ctx_semantic_status)?,
        "hybridSearch": ser(&ctx_hybrid_result)?,
        "memoryNote": ser(&ctx_memory_note)?,
        "chatSummary": ser(&ctx_chat_summary)?,
        "resolveMentionRequest": ser(&req_resolve_mention)?,
    }))
}

pub(super) fn next_edit_git_ai_fixtures() -> Result<Value, String> {
    let p17_enclosing_block = dc_editor_core::EnclosingBlockRange {
        node_kind: "function_declaration".to_string(),
        start_line: 3,
        start_column: 1,
        end_line: 6,
        end_column: 2,
        start_byte: 14,
        end_byte: 98,
        text: "function add(a: number, b: number) {\n  return a + b;\n}".to_string(),
        buffer_version: 2,
    };
    let p17_recent_edit = dc_editor_core::RecentEditEntry {
        version: 2,
        start_line: 4,
        end_line: 4,
        old_text: "a + b".to_string(),
        new_text: "a + b + c".to_string(),
        timestamp_ms: 1_765_000_010_000,
    };
    let p17_inline_status = dc_ai::InlineCompletionStatusDto {
        state: dc_ai::InlineCompletionStatusKind::NoModel,
        configured_mode: dc_ai::InlineCompletionMode::LocalFim,
        active_model: None,
        active_provider_label: None,
        local_models_count: 0,
        cloud_provider_available: true,
        cloud_provider_label: Some("Anthropic Claude".to_string()),
        cloud_opt_in_recommended: true,
        telemetry: dc_ai::InlineCompletionTelemetry {
            sample_count: 3,
            cache_hits: 1,
            last_latency_ms: Some(12),
            p50_latency_ms: Some(12),
            p95_latency_ms: Some(24),
            target_local_ms: 300,
            target_cloud_ms: 600,
        },
    };
    let p17_next_edit_req = dc_ai::NextEditRequest {
        request_id: "ne-contract-1".to_string(),
        buffer_id: "buf-1".to_string(),
        file_path: "src/math.ts".to_string(),
        language: "typescript".to_string(),
        document_version: 4,
        caret_line: 1,
        caret_column: 20,
        window_start_line: 1,
        document_window: "export function add(a: number, b: number) {\n  return a + b;\n}"
            .to_string(),
        recent_edits: vec![dc_ai::NextEditHistoryEntry {
            file_path: "src/math.ts".to_string(),
            version: 4,
            start_line: 1,
            end_line: 1,
            old_text: "b: number)".to_string(),
            new_text: "b: number, c: number)".to_string(),
        }],
        open_files: Vec::new(),
        mode: dc_ai::NextEditMode::CloudFastModel,
        model: None,
        provider_id: None,
        base_url: None,
        workspace_root: Some("/workspace".to_string()),
    };
    let p17_next_edit_resp = dc_ai::NextEditResponse {
        request_id: "ne-contract-1".to_string(),
        proposal: Some(dc_ai::NextEditProposal {
            proposal_id: "ne-contract-1-v4".to_string(),
            target_buffer_id: "buf-1".to_string(),
            target_file_path: "src/math.ts".to_string(),
            expected_version: 4,
            start_line: 2,
            start_column: 3,
            end_line: 2,
            end_column: 16,
            original_text: "return a + b;".to_string(),
            replacement_text: "return a + b + c;".to_string(),
            rationale: "Include new parameter c".to_string(),
            provider_label: "Anthropic Claude".to_string(),
            model: "claude-sonnet-5-5".to_string(),
            latency_ms: 42,
        }),
        cancelled: false,
        stale: false,
        excluded_by_ignore: false,
        redacted_secrets: 0,
        latency_ms: 42,
    };
    let p17_inline_stream_event = dc_ai::InlineEditStreamEvent {
        stream_id: "ie-1".to_string(),
        delta_text: "return a + b;".to_string(),
        full_text: "return a + b;".to_string(),
        done: true,
        error: None,
        provider_label: Some("Anthropic Claude".to_string()),
        model: Some("claude-sonnet-5-5".to_string()),
        active_rules_count: 2,
        usage: None,
    };
    let p17_commit_msg = dc_ai::GitCommitMessageResult {
        message: "feat(editor): anchor inline edits to rope positions".to_string(),
        style_detected: dc_ai::GitCommitStyle::Conventional,
        excluded_files: 0,
        redacted_secrets: 0,
        truncated: false,
        provider_label: "Anthropic Claude".to_string(),
        model: "claude-sonnet-5-5".to_string(),
    };
    let p17_pr_desc = dc_ai::GitPrDescriptionResult {
        title: "Add Rope-anchored inline edits".to_string(),
        description: "## Summary\nRemoves indexOf replacement.".to_string(),
        base_branch: "main".to_string(),
        head_branch: "feature/inline-edit".to_string(),
        commit_count: 2,
        excluded_files: 0,
        redacted_secrets: 0,
        truncated: false,
        provider_label: "Anthropic Claude".to_string(),
        model: "claude-sonnet-5-5".to_string(),
    };
    let p17_explain = dc_ai::GitExplainChangesResult {
        target: "main..HEAD".to_string(),
        summary: "Adds Next-Edit and streamed Inline-Edit.".to_string(),
        key_changes: vec!["Replaced indexOf with Rope anchors".to_string()],
        risks: Vec::new(),
        excluded_files: 0,
        redacted_secrets: 0,
        truncated: false,
        provider_label: "Anthropic Claude".to_string(),
        model: "claude-sonnet-5-5".to_string(),
    };
    let p17_merge_sug = dc_ai::GitMergeSuggestionResult {
        file_path: "src/config.ts".to_string(),
        resolved_content: "export const retries = 3;".to_string(),
        explanation: "Keeps retry bump alongside timeout change.".to_string(),
        redacted_secrets: 0,
        provider_label: "Anthropic Claude".to_string(),
        model: "claude-sonnet-5-5".to_string(),
    };
    let p17_branch_review = dc_ai::GitBranchReviewResult {
        base_branch: "main".to_string(),
        head_branch: "feature/inline-edit".to_string(),
        findings: Vec::new(),
        excluded_files: 0,
        redacted_secrets: 0,
        truncated: false,
        provider_label: "Anthropic Claude".to_string(),
        model: "claude-sonnet-5-5".to_string(),
    };
    let p17_terminal_fix = dc_ai::TerminalErrorFixResult {
        explanation: "Port 1460 is already bound.".to_string(),
        root_cause: "EADDRINUSE".to_string(),
        suggested_command: Some("lsof -i :1460".to_string()),
        risk: dc_ai::CommandRiskLevel::ReadOnly,
        requires_confirmation: true,
        shell: "zsh".to_string(),
        redacted_secrets: 0,
        provider_label: "Anthropic Claude".to_string(),
        model: "claude-sonnet-5-5".to_string(),
    };
    Ok(json!({
        "enclosingBlock": ser(&p17_enclosing_block)?,
        "recentEdit": ser(&p17_recent_edit)?,
        "inlineStatus": ser(&p17_inline_status)?,
        "nextEditRequest": ser(&p17_next_edit_req)?,
        "nextEditResponse": ser(&p17_next_edit_resp)?,
        "inlineEditStreamEvent": ser(&p17_inline_stream_event)?,
        "commitMessage": ser(&p17_commit_msg)?,
        "prDescription": ser(&p17_pr_desc)?,
        "explainChanges": ser(&p17_explain)?,
        "mergeSuggestion": ser(&p17_merge_sug)?,
        "branchReview": ser(&p17_branch_review)?,
        "terminalFix": ser(&p17_terminal_fix)?,
    }))
}
