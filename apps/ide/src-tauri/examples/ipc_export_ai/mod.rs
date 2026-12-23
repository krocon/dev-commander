//! AI Providers, Built-in AI Agent, ACP Host, and MCP IDE Server/Client
//! part of the IPC contract export (`export_ipc_types`).

use super::{TypeCollector, ser};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn register_types(c: &mut TypeCollector) {
    // 9. AI Providers & AI Agent
    c.register::<dc_ai::ProviderCredentialStatus>();
    c.register::<dc_ai::CliAgentProfile>();
    c.register::<dc_ai::DiscoveredModelsResult>();
    c.register::<dc_ai::ThinkingConfig>();
    c.register::<dc_ai::InlineCodeResult>();
    c.register::<dc_ai::SandboxStatus>();
    c.register::<dc_ai::BackgroundJobSnapshot>();
    c.register::<dc_ai::AiCodeReviewFinding>();
    c.register::<dc_ai::AiChangeSet>();
    c.register::<dc_ai::AgentCheckpoint>();
    c.register::<dc_ai::AgentPlanStep>();
    c.register::<dc_ai::AgentToolCall>();
    c.register::<dc_ai::AgentMode>();
    c.register::<dc_ai::AgentPlanState>();
    c.register::<dc_ai::AgentSessionStatus>();
    c.register::<dc_ai::AgentBudgetConfig>();
    c.register::<dc_ai::AgentBudgetStatus>();
    c.register::<dc_ai::AgentTranscriptEntry>();
    c.register::<dc_ai::PersistedAgentSession>();
    c.register::<dc_ai::AgentSessionSummary>();
    c.register::<dc_ai::AgentRollbackResult>();
    c.register::<dc_ai::AgentEvent>();
    c.register::<dc_ai::LiveAgentSessionResult>();
    c.register::<dc_ai::TokenBudgetSummary>();

    // 9b. ACP Host (External Coding Agents)
    c.register::<dc_acp::AcpAgentSource>();
    c.register::<dc_acp::AcpAgentDescriptor>();
    c.register::<dc_acp::AcpCustomAgentSpec>();
    c.register::<dc_acp::AcpDefaultMcpSettings>();
    c.register::<dc_acp::AcpRegistrySettings>();
    c.register::<dc_acp::AcpPromptAttachmentKind>();
    c.register::<dc_acp::AcpPromptAttachment>();
    c.register::<dc_acp::AcpStartSessionRequest>();
    c.register::<dc_acp::AcpSessionStatus>();
    c.register::<dc_acp::AcpSessionMode>();
    c.register::<dc_acp::AcpConfigChoice>();
    c.register::<dc_acp::AcpConfigOption>();
    c.register::<dc_acp::AcpAvailableCommand>();
    c.register::<dc_acp::AcpUsageSnapshot>();
    c.register::<dc_acp::AcpSessionInfo>();
    c.register::<dc_acp::AcpPlanStepDto>();
    c.register::<dc_acp::AcpToolLocationDto>();
    c.register::<dc_acp::AcpDiffHunkDto>();
    c.register::<dc_acp::AcpDiffItem>();
    c.register::<dc_acp::AcpToolCallDto>();
    c.register::<dc_acp::AcpPermissionOptionDto>();
    c.register::<dc_acp::AcpPermissionRequestDto>();
    c.register::<dc_acp::AcpPromptTurnResult>();
    c.register::<dc_acp::AcpEvent>();

    // 9c. MCP IDE Server & Upgraded MCP Client (Prompt 014)
    c.register::<dc_mcp::McpTransportKind>();
    c.register::<dc_mcp::McpAuthKind>();
    c.register::<dc_mcp::McpOAuthConfig>();
    c.register::<dc_mcp::McpServerSource>();
    c.register::<dc_mcp::McpServerConfig>();
    c.register::<dc_mcp::McpServerHealth>();
    c.register::<dc_mcp::McpServerStatus>();
    c.register::<dc_mcp::McpToolInfo>();
    c.register::<dc_mcp::McpToolCallResult>();
    c.register::<dc_mcp::McpResourceInfo>();
    c.register::<dc_mcp::McpResourceContent>();
    c.register::<dc_mcp::McpPromptArgument>();
    c.register::<dc_mcp::McpPromptInfo>();
    c.register::<dc_mcp::McpPromptMessage>();
    c.register::<dc_mcp::McpPromptGetResult>();
    c.register::<dc_mcp::McpElicitationMode>();
    c.register::<dc_mcp::McpElicitationAction>();
    c.register::<dc_mcp::McpElicitationRequest>();
    c.register::<dc_mcp::McpElicitationResponse>();
    c.register::<dc_mcp::McpOAuthStartResult>();
    c.register::<dc_mcp::McpClientEvent>();
    c.register::<dc_mcp::McpIdeToolDescriptor>();
    c.register::<dc_mcp::IdeMcpServerConfig>();
    c.register::<dc_mcp::IdeMcpClientInfo>();
    c.register::<dc_mcp::IdeMcpCallStatus>();
    c.register::<dc_mcp::IdeMcpCallLogEntry>();
    c.register::<dc_mcp::IdeMcpApprovalRequest>();
    c.register::<dc_mcp::IdeMcpServerStatus>();
    c.register::<dc_mcp::IdeMcpServerEvent>();
    c.register::<dc_mcp::McpClientSnippetKind>();
    c.register::<dc_mcp::IdeMcpClientConfigSnippet>();
    c.register::<dc_mcp::ProjectMcpServerEntry>();
    c.register::<dc_mcp::ExternalMcpImportCandidate>();
}

pub(super) fn ai_fixtures() -> Result<Value, String> {
    let ai_provider = dc_ai::ProviderCredentialStatus {
        id: "local-ollama".to_string(),
        kind: dc_ai::AiProviderKind::LocalOpenAi,
        label: "Local Ollama".to_string(),
        model: "qwen2.5-coder:14b".to_string(),
        base_url: "http://127.0.0.1:11434".to_string(),
        api_key_env_var: None,
        enabled: true,
        has_credentials: true,
        ready: true,
        credential_source: "local".to_string(),
        capabilities: dc_ai::AiProviderKind::LocalOpenAi.capabilities(),
    };
    let ai_discovered_models = dc_ai::DiscoveredModelsResult {
        provider_id: "anthropic-claude".to_string(),
        provider_kind: dc_ai::AiProviderKind::Anthropic,
        default_model: dc_ai::embedded_model_catalog()
            .default_model_for(dc_ai::AiProviderKind::Anthropic)
            .to_string(),
        models: dc_ai::embedded_model_catalog()
            .models_for_provider(dc_ai::AiProviderKind::Anthropic)
            .into_iter()
            .take(1)
            .collect(),
        from_discovery: true,
        from_cache: false,
        fetched_at_ms: 1_733_500_000_000,
        warning: None,
    };
    Ok(json!({
        "providerStatus": ser(&ai_provider)?,
        "discoveredModels": ser(&ai_discovered_models)?,
    }))
}

pub(super) fn ai_agent_fixtures() -> Result<Value, String> {
    let ai_review_finding = dc_ai::AiCodeReviewFinding {
        id: "rev-1".to_string(),
        file_path: "src/lib.rs".to_string(),
        line: 14,
        category: dc_ai::ReviewCategory::Security,
        severity: dc_ai::ReviewSeverity::High,
        title: "Validate path confinement".to_string(),
        message: "Resolve relative path against workspace root before writing.".to_string(),
        suggested_fix: Some("resolve_confined_path(root, target)?".to_string()),
        dismissed: false,
    };
    let ai_sandbox = dc_ai::SandboxStatus {
        available: true,
        backend: dc_ai::SandboxBackendKind::MacOsSeatbelt,
        label: "macOS Seatbelt (sandbox-exec)".to_string(),
        isolates_filesystem: true,
        isolates_network: true,
        detail: "Seatbelt active".to_string(),
    };
    let ai_agent_session_summary = dc_ai::AgentSessionSummary {
        id: "agent-sess-1".to_string(),
        title: "Refactor math helper".to_string(),
        workspace_root: "/workspace".to_string(),
        created_at_ms: 1_733_500_000_000,
        updated_at_ms: 1_733_500_005_000,
        status: dc_ai::AgentSessionStatus::Completed,
        mode: dc_ai::AgentMode::Plan,
        plan_state: dc_ai::AgentPlanState::Approved,
        turns: 2,
        used_tokens: 1_240,
        used_cost_usd: 0.012,
        cost_known: true,
        message_count: 4,
        checkpoint_count: 1,
    };
    let ai_agent_budget_status = dc_ai::AgentBudgetStatus {
        used_tokens: 1_240,
        max_tokens: 250_000,
        used_cost_usd: 0.012,
        max_cost_usd: Some(5.0),
        cost_known: true,
        elapsed_secs: 5,
        max_duration_secs: Some(600),
        turns: 2,
        context_tokens_estimate: 1_240,
        context_window: 200_000,
        compactions_count: 0,
        cache_read_tokens: 200,
        cache_creation_tokens: 0,
        thinking_tokens: 120,
    };
    let ai_agent_rollback = dc_ai::AgentRollbackResult {
        checkpoint_id: "cp-1".to_string(),
        restored_files: 1,
        session: None,
    };
    let ai_agent_persisted_session = dc_ai::PersistedAgentSession {
        id: "agent-sess-1".to_string(),
        title: "Refactor math helper".to_string(),
        workspace_root: "/workspace".to_string(),
        created_at_ms: 1_733_500_000_000,
        updated_at_ms: 1_733_500_005_000,
        provider_id: Some("anthropic-claude".to_string()),
        model: Some("claude-sonnet-5-5".to_string()),
        mode: dc_ai::AgentMode::Execute,
        plan_state: dc_ai::AgentPlanState::Approved,
        status: dc_ai::AgentSessionStatus::Completed,
        messages: Vec::new(),
        transcript: vec![dc_ai::AgentTranscriptEntry {
            id: "msg-1".to_string(),
            kind: dc_ai::AgentTranscriptKind::Assistant,
            timestamp_ms: 1_733_500_004_000,
            text: "Updated math helper.".to_string(),
            tool_name: None,
            call_id: None,
            status: None,
            checkpoint_id: Some("cp-1".to_string()),
            arguments_preview: None,
            output_preview: None,
        }],
        plan: Vec::new(),
        proposed_plan_summary: Some("Add multiply helper".to_string()),
        tool_calls: Vec::new(),
        change_set: None,
        usage: dc_ai::AiUsageMetrics {
            input_tokens: Some(820),
            output_tokens: Some(420),
            total_tokens: Some(1_240),
            cache_creation_input_tokens: None,
            cache_read_input_tokens: Some(200),
            thinking_tokens: Some(120),
            estimated_cost_usd: Some(0.012),
            cost_known: true,
        },
        budget_config: dc_ai::AgentBudgetConfig::default(),
        budget_status: ai_agent_budget_status.clone(),
        checkpoints: Vec::new(),
        blocked_tools: Vec::new(),
        touched_files: vec!["src/math.ts".to_string()],
    };
    Ok(json!({
        "reviewFinding": ser(&ai_review_finding)?,
        "sandboxStatus": ser(&ai_sandbox)?,
        "sessionSummary": ser(&ai_agent_session_summary)?,
        "budgetStatus": ser(&ai_agent_budget_status)?,
        "rollbackResult": ser(&ai_agent_rollback)?,
        "persistedSession": ser(&ai_agent_persisted_session)?,
    }))
}

pub(super) fn acp_fixtures() -> Result<Value, String> {
    let acp_agent = dc_acp::AcpAgentDescriptor {
        id: "claude-code".to_string(),
        name: "Claude Code (ACP)".to_string(),
        description: "Anthropic Claude Code via ACP adapter".to_string(),
        version: Some("1.0.0".to_string()),
        source: dc_acp::AcpAgentSource::Builtin,
        command: "npx".to_string(),
        args: vec![
            "-y".to_string(),
            "@agentclientprotocol/claude-agent-acp".to_string(),
        ],
        env: BTreeMap::new(),
        installed: true,
        available: true,
        resolved_binary: Some("/usr/local/bin/npx".to_string()),
        install_hint: "npm install -g @agentclientprotocol/claude-agent-acp".to_string(),
        homepage: Some("https://github.com/agentclientprotocol/claude-agent-acp".to_string()),
        requires_runtime: Some("npx".to_string()),
        runtime_available: true,
        requires_workspace_trust: true,
    };
    let acp_registry_settings = dc_acp::AcpRegistrySettings::default();
    let acp_session_info = dc_acp::AcpSessionInfo {
        session_id: "acp-sess-1".to_string(),
        acp_session_id: "remote-sess-1".to_string(),
        agent_id: "claude-code".to_string(),
        agent_name: "Claude Code (ACP)".to_string(),
        agent_version: Some("1.0.0".to_string()),
        workspace_root: "/workspace".to_string(),
        status: dc_acp::AcpSessionStatus::Ready,
        modes: vec![dc_acp::AcpSessionMode {
            id: "code".to_string(),
            name: "Code".to_string(),
            description: Some("Edit code".to_string()),
        }],
        current_mode_id: Some("code".to_string()),
        config_options: vec![dc_acp::AcpConfigOption {
            id: "model".to_string(),
            name: "Model".to_string(),
            description: None,
            category: Some("model".to_string()),
            kind: "select".to_string(),
            current_value: "claude-sonnet".to_string(),
            choices: vec![dc_acp::AcpConfigChoice {
                value: "claude-sonnet".to_string(),
                name: "Claude Sonnet".to_string(),
                description: None,
                group: None,
            }],
        }],
        available_commands: vec![dc_acp::AcpAvailableCommand {
            name: "review".to_string(),
            description: "Review changes".to_string(),
            input_hint: None,
        }],
        supports_load_session: true,
        supports_embedded_context: true,
        supports_image: true,
        forwarded_mcp_servers: vec!["Workspace FS".to_string()],
        stderr_tail: Vec::new(),
    };
    let acp_turn_result = dc_acp::AcpPromptTurnResult {
        session_id: "acp-sess-1".to_string(),
        stop_reason: "end_turn".to_string(),
        usage: Some(dc_acp::AcpUsageSnapshot {
            used_tokens: 1_200,
            context_window: 200_000,
            input_tokens: None,
            output_tokens: None,
            cached_read_tokens: None,
            thought_tokens: None,
            cost_amount: Some(0.004),
            cost_currency: Some("USD".to_string()),
        }),
    };
    let acp_event = dc_acp::AcpEvent::PermissionRequested {
        session_id: "acp-sess-1".to_string(),
        request: dc_acp::AcpPermissionRequestDto {
            request_id: "acp-perm-1".to_string(),
            session_id: "acp-sess-1".to_string(),
            tool_call_id: "tc-1".to_string(),
            title: "Edit src/math.ts".to_string(),
            tool_name: Some("write_text_file".to_string()),
            kind: "edit".to_string(),
            preview: None,
            options: vec![dc_acp::AcpPermissionOptionDto {
                option_id: "allow_once".to_string(),
                name: "Allow Once".to_string(),
                kind: "allow_once".to_string(),
            }],
        },
    };
    Ok(json!({
        "agent": ser(&acp_agent)?,
        "registrySettings": ser(&acp_registry_settings)?,
        "sessionInfo": ser(&acp_session_info)?,
        "turnResult": ser(&acp_turn_result)?,
        "event": ser(&acp_event)?,
    }))
}

pub(super) fn mcp_fixtures() -> Result<Value, String> {
    let mcp_ide_status = dc_mcp::IdeMcpServerStatus {
        running: true,
        port: Some(49152),
        url: Some("http://127.0.0.1:49152/mcp".to_string()),
        protocol_version: dc_mcp::MCP_LATEST_PROTOCOL_VERSION.to_string(),
        allow_write_tools: false,
        lockfile_path: Some("/config/ide-mcp-server.json".to_string()),
        exposed_tool_count: 18,
        connected_clients: vec![dc_mcp::IdeMcpClientInfo {
            session_id: "sess-1".to_string(),
            client_name: "claude-code".to_string(),
            client_version: Some("1.0.0".to_string()),
            protocol_version: dc_mcp::MCP_LATEST_PROTOCOL_VERSION.to_string(),
            connected_at_ms: 1_733_600_000_000,
            last_seen_ms: 1_733_600_001_000,
            call_count: 2,
        }],
        total_calls: 2,
    };
    let mcp_ide_call_log = dc_mcp::IdeMcpCallLogEntry {
        id: "call-1".to_string(),
        timestamp_ms: 1_733_600_001_000,
        session_id: "sess-1".to_string(),
        client_name: "claude-code".to_string(),
        tool_name: "ide_get_diagnostics".to_string(),
        read_only: true,
        duration_ms: 4,
        status: dc_mcp::IdeMcpCallStatus::Ok,
        error_message: None,
    };
    let mcp_ide_snippet = dc_mcp::IdeMcpClientConfigSnippet {
        client_kind: dc_mcp::McpClientSnippetKind::ClaudeCode,
        title: "Claude Code CLI".to_string(),
        target_path_hint: "Run in terminal".to_string(),
        format: "shell".to_string(),
        content: "claude mcp add --transport stdio dev-commander -- dc mcp".to_string(),
        notes: "Uses dc mcp bridge.".to_string(),
    };
    let mcp_prompt_info = dc_mcp::McpPromptInfo {
        server_id: "srv-1".to_string(),
        name: "review_pr".to_string(),
        title: Some("Review PR".to_string()),
        description: Some("Reviews a pull request".to_string()),
        arguments: vec![dc_mcp::McpPromptArgument {
            name: "branch".to_string(),
            description: Some("Target branch".to_string()),
            required: true,
        }],
    };
    let mcp_elicitation_request = dc_mcp::McpElicitationRequest {
        request_id: "elicit-1".to_string(),
        server_id: "srv-1".to_string(),
        server_name: "Test MCP".to_string(),
        mode: dc_mcp::McpElicitationMode::Form,
        message: "Select target environment".to_string(),
        requested_schema: Some(json!({
            "type": "object",
            "properties": { "env": { "type": "string" } },
            "required": ["env"]
        })),
        url: None,
        target_host: None,
    };
    let mcp_project_entry = dc_mcp::ProjectMcpServerEntry {
        config: dc_mcp::McpServerConfig {
            id: "project-repo-tools".to_string(),
            name: "repo-tools".to_string(),
            command: "node".to_string(),
            args: vec!["scripts/mcp.js".to_string()],
            enabled: false,
            transport: dc_mcp::McpTransportKind::Stdio,
            source: dc_mcp::McpServerSource::ProjectMcpJson,
            ..dc_mcp::McpServerConfig::default()
        },
        source_file: ".mcp.json".to_string(),
        signature_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            .to_string(),
        approved: false,
        workspace_trusted: true,
    };
    Ok(json!({
        "ideServerStatus": ser(&mcp_ide_status)?,
        "ideCallLogEntry": ser(&mcp_ide_call_log)?,
        "clientSnippet": ser(&mcp_ide_snippet)?,
        "promptInfo": ser(&mcp_prompt_info)?,
        "elicitationRequest": ser(&mcp_elicitation_request)?,
        "projectEntry": ser(&mcp_project_entry)?,
    }))
}
