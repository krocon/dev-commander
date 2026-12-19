#![recursion_limit = "256"]
//! Rust -> TypeScript IPC contract generator (`export_ipc_types`).

use dev_commander_ide_lib::ipc_dtos::{
    ArchRulesCheckResult, BufferSummaryDto, StaticServerInfo, WasmSecurityProbeResult,
    WorkspaceSsrMatch, build_release_ipc_fixture, collab_ipc_golden_fixtures,
    collab_ipc_ts_declarations, extension_ipc_golden_fixtures, extension_ipc_ts_declarations,
    remote_ipc_golden_fixtures, remote_ipc_ts_declarations, sync_onboarding_ipc_golden_fixtures,
    sync_onboarding_ipc_ts_declarations,
};
use dev_commander_ide_lib::test_runner_helpers::build_prompt025_test_fixtures;
use serde_json::{Value, json};
use std::any::TypeId;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use ts_rs::{Config, TS, TypeVisitor};

include!("../src/command_manifest.rs");

mod ipc_export_editor;

struct TypeCollector {
    cfg: Config,
    decls: BTreeMap<String, (TypeId, String)>,
    visited: HashSet<TypeId>,
    collision_error: Option<String>,
}

impl TypeCollector {
    fn new() -> Self {
        Self {
            cfg: Config::new().with_large_int("number"),
            decls: BTreeMap::new(),
            visited: HashSet::new(),
            collision_error: None,
        }
    }

    fn register<T: TS + 'static + ?Sized>(&mut self) {
        self.visit::<T>();
    }
}

impl TypeVisitor for TypeCollector {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if self.collision_error.is_some() {
            return;
        }
        let tid = TypeId::of::<T>();
        if !self.visited.insert(tid) {
            return;
        }
        T::visit_dependencies(self);
        T::visit_generics(self);
        if T::output_path().is_some() {
            let name = T::ident(&self.cfg);
            let decl = T::decl(&self.cfg);
            if let Some((existing_tid, existing_decl)) = self.decls.get(&name) {
                if *existing_tid != tid && *existing_decl != decl {
                    self.collision_error = Some(format!(
                        "Duplicate TypeScript type name `{name}` with conflicting declarations from two distinct Rust types. Add #[ts(rename = \"...\")] to disambiguate."
                    ));
                }
            } else {
                self.decls.insert(name, (tid, decl));
            }
        }
    }
}

fn collect_all_ipc_types() -> Result<BTreeMap<String, String>, String> {
    let mut c = TypeCollector::new();

    // 1. IdeBackendApi / Core / Settings / Layout / Keymap / Workspace / Search / Packages
    c.register::<dc_core::AppInfo>();
    c.register::<StaticServerInfo>();
    c.register::<dc_core::IgnoreFileKind>();
    c.register::<dc_core::IgnoreFileStatus>();
    c.register::<dc_core::CopyReferenceOption>();
    c.register::<dc_core::ExternalTerminalProfile>();
    c.register::<dc_core::ExternalTerminalCommandSpec>();
    c.register::<dc_core::FileTypeOverrides>();
    c.register::<dc_core::SafeDeleteUsage>();
    c.register::<dc_core::SafeDeleteReport>();
    c.register::<dc_core::ThemeDescriptor>();
    c.register::<dc_core::WorkspaceLayout>();
    c.register::<dc_core::KeymapConfig>();
    c.register::<dc_core::KeymapConflict>();
    c.register::<dc_core::WorkspaceState>();
    c.register::<dc_core::WorkspaceSearchOptions>();
    c.register::<dc_core::WorkspaceSearchHit>();
    c.register::<dc_core::ReplaceSummary>();
    c.register::<dc_core::WorkspaceFileEntry>();
    c.register::<dc_core::BookmarkEntry>();
    c.register::<dc_core::WorkspacePackagesReport>();
    c.register::<dc_core::GeneratedFile>();
    c.register::<dc_core::HistorySnapshot>();
    c.register::<dc_core::EditorConfigProps>();
    c.register::<dc_core::ReleaseStatusSnapshot>();
    c.register::<dc_core::UpdateCheckOutcome>();
    c.register::<dc_core::UpdateStageResult>();
    c.register::<dc_core::UpdateInstallRequest>();
    c.register::<dc_core::UpdateInstallOutcome>();
    c.register::<dc_core::WebViewCrashInput>();
    c.register::<dc_core::CrashReportPreview>();
    c.register::<dc_core::CrashReportExportResult>();
    c.register::<dc_core::CrashReportSubmitResult>();

    ipc_export_editor::register_types(&mut c); // 2. Super-Editor

    // 3. File-Compare / Diff
    c.register::<dc_diff::FullDiffResult>();
    c.register::<dc_diff::MergeResult>();
    c.register::<dc_diff::DirDiffEntry>();

    // 4. Git-Browser
    c.register::<dc_git::GitStatusSummary>();
    c.register::<dc_git::RollbackResult>();
    c.register::<dc_git::FileAtRevisionResult>();
    c.register::<dc_git::ChangedFileEntry>();
    c.register::<dc_git::PushPreview>();
    c.register::<dc_git::GitRepoContextSummary>();
    c.register::<dc_git::RemoteWebLink>();
    c.register::<dc_git::CloneOptions>();
    c.register::<dc_git::CloneProgressEvent>();
    c.register::<dc_git::CloneTargetValidation>();
    c.register::<dc_git::CloneFailureKind>();
    c.register::<dc_git::GitOperationKind>();
    c.register::<dc_git::CommitGraphRow>();
    c.register::<dc_git::BranchRef>();
    c.register::<dc_git::WorktreeInfo>();
    c.register::<dc_git::CreateGistRequest>();
    c.register::<dc_git::CreateGistResult>();
    c.register::<dc_git::PullRequestProvider>();
    c.register::<dc_git::CreatePullRequestRequest>();
    c.register::<dc_git::CreatePullRequestResult>();

    // 5. Shell Console
    c.register::<dc_shell::ShellProfile>();
    c.register::<dc_shell::SpawnShellRequest>();
    c.register::<dc_shell::ShellSessionInfo>();
    c.register::<dc_shell::ShellOutputChunk>();

    // 6. Docker
    c.register::<dc_docker::DaemonStatus>();
    c.register::<dc_docker::ContainerInfo>();
    c.register::<dc_docker::ContainerRunRequest>();
    c.register::<dc_docker::ComposeProject>();
    c.register::<dc_docker::RegistryConfig>();

    // 7. LSP
    c.register::<dc_lsp::DetectedServer>();
    c.register::<dc_lsp::PositionEncoding>();
    c.register::<dc_lsp::LspServerStatus>();
    c.register::<dc_lsp::LspServerCapabilitiesSummary>();
    c.register::<dc_lsp::LspDiagnostic>();
    c.register::<dc_lsp::LspPullDiagnosticsResult>();
    c.register::<dc_lsp::LspWorkspaceDiagnosticsResult>();
    c.register::<dc_lsp::LspLocation>();
    c.register::<dc_lsp::LspCompletionList>();
    c.register::<dc_lsp::LspHover>();
    c.register::<dc_lsp::LspCodeAction>();
    c.register::<dc_lsp::LspInlayHint>();
    c.register::<dc_lsp::LspSignatureHelp>();
    c.register::<dc_lsp::LspPrepareRenameResult>();
    c.register::<dc_lsp::LspCodeLens>();
    c.register::<dc_lsp::LspDocumentSymbol>();
    c.register::<dc_lsp::LspSymbolInformation>();
    c.register::<dc_lsp::LspCallHierarchyResult>();
    c.register::<dc_lsp::LspTypeHierarchyResult>();
    c.register::<dc_lsp::LspLinkedEditingRanges>();
    c.register::<dc_lsp::LspDocumentHighlight>();
    c.register::<dc_lsp::LspFoldingRange>();
    c.register::<dc_lsp::LspSelectionRange>();
    c.register::<dc_lsp::LspDocumentLink>();
    c.register::<dc_lsp::LspDocumentChangeStep>();
    c.register::<dc_lsp::LspResourceOperationKind>();
    c.register::<dc_lsp::LspWorkspaceEdit>();
    c.register::<dc_lsp::LspWorkspaceEditPreview>();
    c.register::<dc_lsp::LspDecodedSemanticToken>();

    // 8. SQL / Database
    c.register::<dc_sql::ConnectionTestResult>();
    c.register::<dc_sql::DatabaseSchema>();
    c.register::<dc_sql::QueryResult>();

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

    // 10. Debug
    c.register::<dc_debug::AdapterTransportKind>();
    c.register::<dc_debug::DapCapabilities>();
    c.register::<dc_debug::DetectedDebugAdapter>();
    c.register::<dc_debug::DebugAdapterArchiveKind>();
    c.register::<dc_debug::DebugAdapterManifestArtifact>();
    c.register::<dc_debug::DebugAdapterManifestEntry>();
    c.register::<dc_debug::DebugAdapterRegistryStatus>();
    c.register::<dc_debug::DebugAdapterInstallStage>();
    c.register::<dc_debug::DebugAdapterInstallProgress>();
    c.register::<dc_debug::DebugAdapterInstallResult>();
    c.register::<dc_debug::LaunchConfiguration>();
    c.register::<dc_debug::ZeroConfigLaunchRequest>();
    c.register::<dc_debug::BreakpointSpec>();
    c.register::<dc_debug::DebugSessionSnapshot>();
    c.register::<dc_debug::DebugVariable>();
    c.register::<dc_debug::OsProcessInfo>();

    // 11. Test Runner (Prompt 025 polyglot runners + structured agent test loop)
    c.register::<dc_test::TestDiscoveryResult>();
    c.register::<dc_test::TestRunRequest>();
    c.register::<dc_test::TestRunSummary>();
    c.register::<dc_test::CoverageReport>();
    c.register::<dc_test::TestRunnerDescriptor>();
    c.register::<dc_test::StructuredTestRunReport>();

    // 12. HTTP Client & API Explorer
    c.register::<dc_http::HttpDocument>();
    c.register::<dc_http::HttpResponseData>();
    c.register::<dc_http::HttpHistoryEntry>();
    c.register::<dc_http::ApiExplorerTree>();

    // 13. Extensions & Marketplace
    c.register::<dc_ext::InstalledExtension>();
    c.register::<dc_ext::MarketplaceListing>();
    c.register::<dc_ext::MarketplaceSearchResult>();
    c.register::<dc_ext::InstalledPackageLock>();
    c.register::<dc_ext::InstalledVsixResult>();
    c.register::<dc_ext::InstalledLanguagePackResult>();
    c.register::<dc_ext::SandboxHostState>();
    c.register::<WasmSecurityProbeResult>();

    // 13b. Language Packs & LSP Registry / Custom Servers (Prompt 019)
    c.register::<dc_editor_core::GrammarRuntimeKind>();
    c.register::<dc_editor_core::LanguagePackSource>();
    c.register::<dc_editor_core::LanguageFileAssociations>();
    c.register::<dc_editor_core::LanguageGrammarSpec>();
    c.register::<dc_editor_core::LanguageQueryPaths>();
    c.register::<dc_editor_core::LanguageEditorConfig>();
    c.register::<dc_editor_core::LanguagePackManifest>();
    c.register::<dc_editor_core::LanguagePackStatus>();
    c.register::<dc_editor_core::LanguagePackSuggestion>();
    c.register::<dc_lsp::LspArchiveKind>();
    c.register::<dc_lsp::LspInstallStrategy>();
    c.register::<dc_lsp::LspRegistryArtifact>();
    c.register::<dc_lsp::LspRegistryEntry>();
    c.register::<dc_lsp::InstalledLspServerLock>();
    c.register::<dc_lsp::LspRegistryServerStatus>();
    c.register::<dc_lsp::LspInstallStage>();
    c.register::<dc_lsp::LspInstallProgress>();
    c.register::<dc_lsp::LspInstallResult>();
    c.register::<dc_lsp::CustomLspServerSpec>();
    c.register::<dc_lsp::ProjectLspServerEntry>();
    c.register::<dc_lsp::CustomLspServersSnapshot>();

    // 14. Security Center & Diagnostics
    c.register::<dc_core::WorkspaceTrustState>();
    c.register::<dc_core::TrustDecision>();
    c.register::<dc_core::TrustPromptState>();
    c.register::<dc_core::SecretFinding>();
    c.register::<dc_core::DependencyVulnerability>();
    c.register::<dc_core::DependencyAuditReport>();
    c.register::<dc_core::ProcessResourceSnapshot>();
    c.register::<dc_core::LogEntry>();
    c.register::<dc_core::RecoveryBufferEntry>();
    c.register::<dc_core::BackupGenerationEntry>();
    c.register::<dc_core::EnvProfile>();
    c.register::<dc_core::DiscoveredBuildTarget>();

    // 15. Code Analysis & Indexer
    c.register::<dc_index::IndexStats>();
    c.register::<dc_index::IndexProgressEvent>();
    c.register::<dc_index::SymbolQueryHit>();
    c.register::<dc_index::FullTextQueryHit>();
    c.register::<dc_index::FileMetricsSummary>();
    c.register::<dc_index::CodeCloneGroup>();
    c.register::<dc_index::DeadCodeIssue>();
    c.register::<dc_index::CodeChunkRecord>();
    c.register::<dc_index::EmbeddingProviderKind>();
    c.register::<dc_index::EmbeddingConfig>();
    c.register::<dc_index::SemanticIndexMode>();
    c.register::<dc_index::SemanticIndexStatus>();
    c.register::<dc_index::HybridSearchHit>();
    c.register::<dc_index::HybridSearchResult>();

    // 16. Architecture
    c.register::<dc_arch::ArchGraphReport>();
    c.register::<dc_arch::ImpactAnalysisReport>();
    c.register::<ArchRulesCheckResult>();

    // 17. Productivity
    c.register::<dc_core::ScratchFileEntry>();
    c.register::<dc_core::TodoEntry>();
    c.register::<WorkspaceSsrMatch>();
    c.register::<dc_core::SafeMovePreview>();

    // 18. Workbench Services
    c.register::<dc_core::WorkspaceTask>();
    c.register::<dc_core::ListeningPortInfo>();
    c.register::<dc_core::ProfileStoreState>();

    // 19. Web Studio / DevTools
    c.register::<dc_devtools::DevToolsSnapshot>();
    c.register::<dc_devtools::DomNodeSnapshot>();
    c.register::<dc_devtools::CdpStreamMessage>();
    c.register::<dc_devtools::CdpTargetInfo>();
    c.register::<dc_devtools::CdpEvalResult>();

    // 20. Profiler
    c.register::<dc_profile::HeapSnapshotDeltaRow>();
    c.register::<dc_profile::IdeSelfProfileReport>();

    // 21. Remote & Kubernetes
    c.register::<dc_remote::SshHostConfig>();
    c.register::<dc_remote::SftpEntry>();
    c.register::<dc_remote::ActiveSshTunnelInfo>();
    c.register::<dc_remote::DevContainerConfig>();
    c.register::<dc_k8s::KubeConfigSummary>();
    c.register::<dc_k8s::K8sPodInfo>();
    c.register::<dc_k8s::K8sWorkloadInfo>();
    c.register::<dc_k8s::K8sServiceInfo>();
    c.register::<dc_k8s::K8sSecretEntry>();
    c.register::<dc_k8s::HelmReleaseInfo>();

    // 22. Live Share / Collaboration
    c.register::<dc_collab::CollabParticipant>();
    c.register::<dc_collab::RemotePresence>();
    c.register::<dc_collab::CollabChatMessage>();
    c.register::<dc_collab::CollabSessionSnapshot>();
    c.register::<dc_collab::CollabLiveEvent>();

    if let Some(err) = c.collision_error {
        return Err(err);
    }

    let mut out: BTreeMap<String, String> = c.decls.into_iter().map(|(k, (_, v))| (k, v)).collect();
    out.extend(remote_ipc_ts_declarations());
    out.extend(extension_ipc_ts_declarations());
    out.extend(collab_ipc_ts_declarations());
    out.extend(sync_onboarding_ipc_ts_declarations());
    Ok(out)
}

fn rewrite_simple_array_syntax(input: &str) -> String {
    // Convert simple `Array<Ident>` (without nested `<` or spaces) to `Ident[]`
    // so generated types satisfy `@typescript-eslint/array-type`.
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if input[i..].starts_with("Array<") {
            let start = i + 6;
            let mut depth = 1usize;
            let mut j = start;
            while j < bytes.len() && depth > 0 {
                match bytes[j] {
                    b'<' => depth += 1,
                    b'>' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth == 0 {
                let inner_raw = &input[start..j - 1];
                let inner = rewrite_simple_array_syntax(inner_raw);
                let is_simple = !inner.contains('|')
                    && !inner.contains('&')
                    && !inner.contains('{')
                    && !inner.contains(' ')
                    && !inner.contains(',');
                if is_simple {
                    out.push_str(&inner);
                    out.push_str("[]");
                } else {
                    out.push('(');
                    out.push_str(&inner);
                    out.push_str(")[]");
                }
                i = j;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn to_exported_decl(raw_decl: &str) -> String {
    let normalized = rewrite_simple_array_syntax(raw_decl.trim());
    let body = normalized.strip_prefix("export ").unwrap_or(&normalized);
    // Convert plain struct object declarations `type Foo = { ... };` (without top-level union `|`)
    // to `export interface Foo { ... }` so output satisfies `@typescript-eslint/consistent-type-definitions`.
    if let Some(rest) = body.strip_prefix("type ")
        && let Some((name, rhs)) = rest.split_once(" = ")
    {
        let rhs_trimmed = rhs.trim();
        let rhs_no_semi = rhs_trimmed.strip_suffix(';').unwrap_or(rhs_trimmed).trim();
        if rhs_no_semi.starts_with('{') && rhs_no_semi.ends_with('}') {
            // Check whether closing brace at end matches opening brace at index 0
            let mut depth = 0usize;
            let mut closes_at_end = true;
            for (idx, b) in rhs_no_semi.bytes().enumerate() {
                match b {
                    b'{' => depth += 1,
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 && idx + 1 < rhs_no_semi.len() {
                            closes_at_end = false;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if closes_at_end {
                return format!("export interface {} {}", name.trim(), rhs_no_semi);
            }
        }
    }
    format!("export {body}")
}

fn render_typescript(decls: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    out.push_str(
        "// AUTO-GENERATED BY `cargo run -p dev-commander-ide --bin export_ipc_types` — DO NOT EDIT MANUALLY.\n",
    );
    out.push_str("// Source of truth: Rust `#[derive(ts_rs::TS)]` DTOs + `command_manifest::APP_COMMANDS`.\n");
    out.push_str(
        "// Run `pnpm ipc:types:generate` after changing Rust IPC structs or command names.\n\n",
    );

    // Emit command name union + const array from APP_COMMANDS
    out.push_str("export const IDE_IPC_COMMANDS = [\n");
    for cmd in APP_COMMANDS {
        out.push_str(&format!("  '{cmd}',\n"));
    }
    out.push_str("] as const;\n\n");
    out.push_str("export type IdeIpcCommandName = (typeof IDE_IPC_COMMANDS)[number];\n\n");

    // Emit JsonValue alias if referenced by any ts-rs declaration
    if decls.values().any(|d| d.contains("JsonValue")) && !decls.contains_key("JsonValue") {
        out.push_str(
            "export type JsonValue = number | string | boolean | JsonValue[] | Record<string, JsonValue | undefined> | null;\n\n",
        );
    }

    for decl in decls.values() {
        out.push_str(&to_exported_decl(decl));
        out.push_str("\n\n");
    }

    out
}

fn ser<T: serde::Serialize>(val: &T) -> Result<Value, String> {
    serde_json::to_value(val).map_err(|err| format!("failed to serialize contract fixture: {err}"))
}

fn build_contract_fixtures() -> Result<Value, String> {
    // 1. IdeBackendApi (Core)
    let app_info = dc_core::AppInfo {
        name: "Dev Commander".to_string(),
        version: "1.0.0".to_string(),
        os: "macos".to_string(),
        arch: "aarch64".to_string(),
        tauri_version: "2.13.0".to_string(),
    };
    let theme = dc_core::builtin_themes()
        .into_iter()
        .next()
        .ok_or_else(|| "builtin_themes() returned empty list".to_string())?;
    let layout = dc_core::WorkspaceLayout::default();
    let keymap = dc_core::KeymapConfig::with_profile(dc_core::KeymapProfileId::WebstormMacos);

    // 2. Editor
    let editor_session = dc_editor_core::EditorSession::from_text(
        "export function add(a: number, b: number) {\n  return a + b;\n}\n",
    );
    let viewport_frame = editor_session.viewport_frame(1, 20, 0, 120);
    let (text_context_limits, text_context) =
        ipc_export_editor::text_context_fixtures(&editor_session);
    let (sticky_lines, tag_depths) = ipc_export_editor::structure_fixtures()?;
    let derived_event = dc_editor_core::EditorDerivedEvent::MinimapUpdated {
        buffer_id: "buf-1".to_string(),
        document_revision: 1,
        lines: vec!["export function add(a: number, b: number) {".to_string()],
    };
    let buffer_summary = BufferSummaryDto {
        id: "buf-1".to_string(),
        title: "math.ts".to_string(),
        path: Some("/workspace/src/math.ts".to_string()),
        language: dc_editor_core::LanguageId::TypeScript,
        dirty: false,
        line_count: 12,
        total_bytes: 256,
        line_ending: dc_editor_core::LineEnding::Lf,
        encoding: dc_editor_core::EncodingKind::Utf8,
        indent_style: dc_editor_core::IndentStyle {
            use_tabs: false,
            size: 2,
        },
        read_only: false,
        truncated: false,
        large_file_warning: None,
        large_file_profile: dc_editor_core::evaluate_large_file_profile(256, 12, 42),
    };

    // 3. Diff
    let diff_result = dc_diff::compute_diff(
        "const a = 1;\nconst b = 2;\n",
        "const a = 1;\nconst b = 3;\n",
        &dc_diff::DiffOptions::default(),
    );
    let merge_result = dc_diff::merge_three_way("a\nb\n", "a\nleft\n", "a\nright\n");

    // 4. Git
    let git_status = dc_git::GitStatusSummary {
        branch: Some("main".to_string()),
        head_hash: Some("abcdef1234567890".to_string()),
        detached: false,
        ahead: 1,
        behind: 0,
        files: vec![dc_git::WorkingTreeFile {
            path: "src/math.ts".to_string(),
            old_path: None,
            status: dc_git::FileStatusKind::Modified,
            staged: true,
            unstaged: false,
        }],
        has_conflicts: false,
    };

    // 5. Shell
    let shell_profile = dc_shell::ShellProfile {
        id: "zsh".to_string(),
        label: "Zsh".to_string(),
        kind: dc_shell::ShellKind::Shell,
        command: "/bin/zsh".to_string(),
        args: vec!["-l".to_string()],
        available: true,
        custom: false,
        env: None,
    };
    let shell_session = dc_shell::ShellSessionInfo {
        session_id: "sess-1".to_string(),
        profile_id: "zsh".to_string(),
        command: "/bin/zsh".to_string(),
        cwd: "/workspace".to_string(),
        cols: 120,
        rows: 32,
        pid: Some(4242),
    };

    // 6. Workspace
    let workspace_state = dc_core::WorkspaceState {
        open_projects: vec![dc_core::ProjectMetadata {
            id: "proj-1".to_string(),
            name: "sample".to_string(),
            root_path: "/workspace/sample".to_string(),
            monogram: "SA".to_string(),
            accent_color: "#4a88ff".to_string(),
            marks: BTreeMap::new(),
        }],
        active_project_id: Some("proj-1".to_string()),
        recent_projects: Vec::new(),
    };

    // 7. Workspace Search
    let search_hit = dc_core::WorkspaceSearchHit {
        file_path: "/workspace/src/math.ts".to_string(),
        rel_path: "src/math.ts".to_string(),
        line_number: 3,
        column: 17,
        end_column: 20,
        line_text: "export function add(a: number, b: number): number {".to_string(),
        matched_text: "add".to_string(),
    };

    // 8. Workspace Packages
    let packages_report = dc_core::WorkspacePackagesReport {
        package_manager: dc_core::PackageManagerKind::Pnpm,
        is_monorepo: true,
        workspace_globs: vec!["packages/*".to_string()],
        packages: Vec::new(),
    };

    // 9. Docker
    let docker_daemon = dc_docker::DaemonStatus {
        available: true,
        runtime: dc_docker::DaemonRuntime::DockerDesktop,
        socket_path: Some("/var/run/docker.sock".to_string()),
        version: Some("27.1.0".to_string()),
        message: "Docker daemon ready".to_string(),
    };
    let docker_container = dc_docker::ContainerInfo {
        id: "abcdef1234567890".to_string(),
        short_id: "abcdef123456".to_string(),
        name: "pg-dev".to_string(),
        image: "postgres:16".to_string(),
        state: dc_docker::ContainerState::Running,
        status: "Up 2 minutes".to_string(),
        ports: vec!["5432/tcp".to_string()],
        created_at: "2026-12-08T12:00:00Z".to_string(),
        compose_project: Some("dev".to_string()),
        compose_service: Some("db".to_string()),
    };

    // 10. LSP
    let lsp_status = dc_lsp::LspServerStatus {
        kind: dc_lsp::LspServerKind::RustAnalyzer,
        server_id: Some("rust-analyzer".to_string()),
        name: "rust-analyzer".to_string(),
        version: Some("0.3.2300".to_string()),
        state: dc_lsp::LspServerState::Ready,
        binary_path: Some("/usr/local/bin/rust-analyzer".to_string()),
        workspace_root: Some("/workspace".to_string()),
        position_encoding: dc_lsp::PositionEncoding::Utf8,
        progress: None,
        message: Some("Ready".to_string()),
        restart_count: 0,
    };
    let lsp_diagnostic = dc_lsp::LspDiagnostic {
        uri: "file:///workspace/src/lib.rs".to_string(),
        range: dc_lsp::LspRange {
            start: dc_lsp::LspPosition { line: 3, column: 5 },
            end: dc_lsp::LspPosition {
                line: 3,
                column: 13,
            },
        },
        severity: dc_lsp::DiagnosticSeverity::Error,
        code: Some("E0308".to_string()),
        source: Some("rustc".to_string()),
        server_kind: Some(dc_lsp::LspServerKind::RustAnalyzer),
        message: "mismatched types".to_string(),
        tags: Vec::new(),
    };

    // 11. Database / SQL
    let sql_test = dc_sql::ConnectionTestResult {
        ok: true,
        dialect: dc_sql::SqlDialect::Sqlite,
        server_version: Some("3.46.0".to_string()),
        elapsed_ms: 4,
        message: "Connected".to_string(),
        warnings: Vec::new(),
    };
    let sql_query = dc_sql::QueryResult {
        columns: vec!["id".to_string(), "name".to_string()],
        rows: vec![vec![
            dc_sql::SqlCellValue::Integer(1),
            dc_sql::SqlCellValue::Text("alpha".to_string()),
        ]],
        total_rows_returned: 1,
        truncated: false,
        elapsed_ms: 2,
        affected_rows: 0,
    };

    // 12. AI Providers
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
    let req_thinking_config = dc_ai::ThinkingConfig {
        enabled: true,
        effort: dc_ai::ThinkingEffort::High,
        budget_tokens: None,
    };

    // 13. AI Agent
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

    // 13b. ACP Host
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
    let req_acp_start = dc_acp::AcpStartSessionRequest {
        agent_id: "claude-code".to_string(),
        workspace_root: "/workspace".to_string(),
        resume_acp_session_id: None,
        extra_env: BTreeMap::new(),
    };

    // 14. Debug
    let debug_adapter = dc_debug::DetectedDebugAdapter {
        kind: dc_debug::DebugAdapterKind::Node,
        name: "vscode-js-debug".to_string(),
        command: PathBuf::from("/usr/local/bin/node"),
        args: vec![
            "dapDebugServer.js".to_string(),
            "0".to_string(),
            "127.0.0.1".to_string(),
        ],
        source: dc_debug::AdapterDiscoverySource::IdeManaged,
        transport: dc_debug::AdapterTransportKind::TcpServer,
        env: BTreeMap::new(),
        available: true,
        adapter_id: Some("vscode-js-debug".to_string()),
        version: Some("1.140.1".to_string()),
        description: Some("Node.js / TypeScript TCP DAP adapter".to_string()),
    };
    let debug_registry_status = dc_debug::DebugAdapterRegistryStatus {
        id: "vscode-js-debug".to_string(),
        display_name: "JavaScript / TypeScript Debugger (vscode-js-debug)".to_string(),
        adapter_kinds: vec![
            dc_debug::DebugAdapterKind::Node,
            dc_debug::DebugAdapterKind::Browser,
        ],
        languages: vec!["javascript".to_string(), "typescript".to_string()],
        version: "1.140.1".to_string(),
        installed_version: Some("1.140.1".to_string()),
        license: "MIT".to_string(),
        homepage: "https://github.com/microsoft/vscode-js-debug".to_string(),
        description: "Microsoft official DAP server".to_string(),
        transport: dc_debug::AdapterTransportKind::TcpServer,
        installed: true,
        managed_by_ide: true,
        supports_auto_install: true,
        download_url: Some(
            "https://github.com/microsoft/vscode-js-debug/releases/download/v1.140.1/js-debug-dap-v1.140.1.tar.gz"
                .to_string(),
        ),
        download_sha256: Some(
            "c72fab31bcbfdce6ad1f42adfd28eff8d4681dd3b03b5e2e6f9e72e6f9927faf".to_string(),
        ),
        requires_runtime: Some("node".to_string()),
        runtime_available: true,
        source: Some(dc_debug::AdapterDiscoverySource::IdeManaged),
        resolved_command: Some("/usr/local/bin/node dapDebugServer.js 0 127.0.0.1".to_string()),
        install_hint: "Install via Dev Commander Adapter Registry.".to_string(),
    };
    let debug_breakpoint = dc_debug::BreakpointSpec {
        id: "bp-1".to_string(),
        file_path: "/workspace/scripts/debug-target.mjs".to_string(),
        line: 2,
        column: None,
        condition: None,
        hit_condition: None,
        log_message: None,
        enabled: true,
        group: None,
        verified: true,
        message: None,
        adapter_id: Some(1),
        hit_count: 0,
    };
    let debug_session_snapshot = dc_debug::DebugSessionSnapshot {
        session_id: "dbg-1".to_string(),
        parent_session_id: None,
        child_session_ids: vec!["dbg-2".to_string()],
        name: "Node Debug Target".to_string(),
        adapter_kind: dc_debug::DebugAdapterKind::Node,
        state: dc_debug::DebugSessionState::Paused,
        active_thread_id: Some(1),
        active_frame_id: Some(1),
        stop_reason: Some("breakpoint".to_string()),
        active_file: Some("/workspace/scripts/debug-target.mjs".to_string()),
        active_line: Some(2),
        threads: Vec::new(),
        stack_frames: Vec::new(),
        scopes: Vec::new(),
        breakpoints: vec![debug_breakpoint.clone()],
        breakpoints_muted: false,
        exception_filters: Vec::new(),
        inline_values: Vec::new(),
        capabilities: dc_debug::DapCapabilities::default(),
    };
    let req_launch_config = dc_debug::LaunchConfiguration {
        name: "Node Debug Target".to_string(),
        r#type: "node".to_string(),
        request: dc_debug::LaunchRequestKind::Launch,
        program: Some("/workspace/scripts/debug-target.mjs".to_string()),
        args: vec!["--flag".to_string()],
        cwd: Some("/workspace".to_string()),
        env: BTreeMap::from([("NODE_ENV".to_string(), "test".to_string())]),
        stop_on_entry: Some(false),
        ..dc_debug::LaunchConfiguration::default()
    };
    let req_spawn_shell = dc_shell::SpawnShellRequest {
        profile_id: Some("zsh".to_string()),
        command: None,
        args: Vec::new(),
        cwd: Some("/workspace".to_string()),
        cols: 120,
        rows: 32,
        env: BTreeMap::new(),
        env_remove: None,
    };
    let req_test_run = dc_test::TestRunRequest {
        run_id: "run-1".to_string(),
        workspace_root: "/workspace".to_string(),
        framework: dc_test::TestFramework::Vitest,
        runner_id: None,
        scope: dc_test::TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };
    let req_container_run = dc_docker::ContainerRunRequest {
        image: "alpine:3.20".to_string(),
        name: Some("dev-alpine".to_string()),
        ports: vec!["8080:80".to_string()],
        env: vec!["ENV=dev".to_string()],
        detach: true,
    };
    let req_workspace_search = dc_core::WorkspaceSearchOptions {
        query: "add".to_string(),
        case_sensitive: true,
        whole_word: false,
        regex: false,
        file_masks: Vec::new(),
        scope: dc_core::SearchScope::Project,
        max_results: 100,
    };
    let req_create_gist = dc_git::CreateGistRequest {
        provider: dc_git::GistProvider::GitHubGist,
        file_name: "math.ts".to_string(),
        content: "export const x = 1;\n".to_string(),
        description: "Sample snippet".to_string(),
        visibility: dc_git::GistVisibility::Secret,
        open_in_browser: false,
        copy_url: true,
    };
    let ide_safe_delete = dc_core::SafeDeleteReport {
        target_path: "/workspace/src/legacy.ts".to_string(),
        can_safely_delete: false,
        usages: vec![dc_core::SafeDeleteUsage {
            file_path: "/workspace/src/app.ts".to_string(),
            rel_path: "src/app.ts".to_string(),
            line: 2,
            column: 10,
            line_text: "import { legacy } from './legacy';".to_string(),
            reference_kind: "import".to_string(),
        }],
    };
    let ide_create_gist_result = dc_git::CreateGistResult {
        id: "gist-1".to_string(),
        url: "https://gist.github.com/user/gist-1".to_string(),
        provider: dc_git::GistProvider::GitHubGist,
        visibility: dc_git::GistVisibility::Secret,
        file_name: "math.ts".to_string(),
        is_mock: false,
    };

    // 15. Test Runner
    let test_discovery = dc_test::TestDiscoveryResult {
        workspace_root: "/workspace".to_string(),
        frameworks: vec![dc_test::DetectedFramework {
            framework: dc_test::TestFramework::Vitest,
            runner_id: None,
            config_path: "vitest.config.ts".to_string(),
            root_dir: "/workspace".to_string(),
        }],
        roots: Vec::new(),
        total_files: 1,
        total_suites: 1,
        total_tests: 2,
    };
    let test_summary = dc_test::TestRunSummary {
        run_id: "run-1".to_string(),
        framework: Some(dc_test::TestFramework::Vitest),
        total: 2,
        passed: 2,
        failed: 0,
        skipped: 0,
        errors: 0,
        duration_ms: 145,
        cancelled: false,
    };

    // 16. HTTP Client
    let http_doc = dc_http::parse_http_document(
        "### Health\nGET http://127.0.0.1:8080/health\nAccept: application/json\n",
    );

    // 17. Extensions
    let ext_installed = dc_ext::InstalledExtension {
        manifest: dc_ext::ExtensionManifest {
            id: "acme.lang-pack".to_string(),
            name: "Lang Pack".to_string(),
            version: "1.0.0".to_string(),
            publisher: "acme".to_string(),
            description: "Language support".to_string(),
            license: "MIT".to_string(),
            icon: None,
            readme_path: None,
            categories: vec!["Programming Languages".to_string()],
            engines: dc_ext::ExtensionEngines {
                dev_commander: ">=1.0.0".to_string(),
            },
            permissions: vec![dc_ext::ExtensionPermission::WorkspaceRead],
            ..dc_ext::ExtensionManifest::default()
        },
        source: dc_ext::ExtensionSource::BuiltIn,
        enabled: true,
        install_dir: Some("/extensions/acme.lang-pack".to_string()),
        readme_markdown: None,
        issues: Vec::new(),
        valid: true,
    };

    // 18. Security Center
    let trust_state = dc_core::WorkspaceTrustState {
        trusted_folders: vec!["/workspace/trusted".to_string()],
        restricted_folders: vec!["/workspace/untrusted".to_string()],
        trust_all: false,
    };
    let secret_finding = dc_core::SecretFinding {
        file_path: "src/config.ts".to_string(),
        line: 5,
        column: 12,
        rule_id: "aws-access-key".to_string(),
        description: "AWS Access Key ID".to_string(),
        severity: dc_core::VulnerabilitySeverity::High,
        redacted_preview: "AKIA************MPLE".to_string(),
    };
    let dep_audit = dc_core::DependencyAuditReport {
        vulnerabilities: vec![dc_core::DependencyVulnerability {
            package_name: "demo-pkg".to_string(),
            installed_version: "1.0.0".to_string(),
            advisory_id: "GHSA-0000-0000-0000".to_string(),
            title: "Prototype pollution".to_string(),
            severity: dc_core::VulnerabilitySeverity::High,
            fixed_version: Some("1.0.1".to_string()),
            url: Some("https://github.com/advisories/GHSA-0000-0000-0000".to_string()),
            source: "pnpm-audit".to_string(),
            license: Some("MIT".to_string()),
        }],
        tools_executed: vec!["pnpm audit".to_string()],
        warnings: Vec::new(),
        offline_or_unavailable: false,
    };
    let process_snapshot = dc_core::ProcessResourceSnapshot {
        pid: 1234,
        name: "dev-commander-ide".to_string(),
        subsystem: "ide".to_string(),
        cpu_percent: 2.5,
        rss_kb: 131_072,
        uptime_secs: 60,
        command: "dev-commander-ide".to_string(),
    };
    let log_entry = dc_core::LogEntry {
        timestamp_ms: 1_733_500_000_000,
        level: dc_core::LogLevel::Info,
        subsystem: "security".to_string(),
        message: "Workspace trust verified".to_string(),
    };
    let recovery_entry = dc_core::RecoveryBufferEntry {
        buffer_id: "buf-rec-1".to_string(),
        file_path: Some("/workspace/src/app.ts".to_string()),
        title: "app.ts".to_string(),
        is_untitled: false,
        content: "export const recovered = true;\n".to_string(),
        encoding: "utf-8".to_string(),
        cursor_line: 1,
        cursor_col: 1,
        saved_at_ms: 1_733_500_000_000,
        content_sha256: "abcdef0123456789".to_string(),
    };
    let backup_entry = dc_core::BackupGenerationEntry {
        id: "bk-1".to_string(),
        created_at_ms: 1_733_500_000_000,
        label: "Pre-upgrade".to_string(),
        files: vec!["settings.json".to_string()],
        total_bytes: 2048,
        backup_dir: "/tmp/backups/bk-1".to_string(),
    };
    let env_profile = dc_core::EnvProfile {
        name: ".env.local".to_string(),
        source_file: Some("/workspace/.env.local".to_string()),
        entries: vec![dc_core::EnvVarEntry {
            key: "API_TOKEN".to_string(),
            value: "secret-value".to_string(),
            display_value: "******".to_string(),
            is_secret: true,
            line: 1,
            comment: None,
        }],
    };
    let build_target = dc_core::DiscoveredBuildTarget {
        id: "make:build".to_string(),
        name: "make build".to_string(),
        system: dc_core::BuildSystemKind::Make,
        command: "make".to_string(),
        args: vec!["build".to_string()],
        source_file: "Makefile".to_string(),
        line: 1,
        description: Some("Build workspace".to_string()),
        problem_matcher: "$gcc".to_string(),
    };

    // 19. Code Analysis
    let file_metrics = dc_index::FileMetricsSummary {
        rel_path: "src/math.ts".to_string(),
        language: "typescript".to_string(),
        total_lines: 20,
        sloc: 16,
        comment_lines: 2,
        blank_lines: 2,
        class_count: 0,
        function_count: 1,
        avg_cyclomatic: 1.0,
        max_cyclomatic: 3,
        avg_cognitive: 0.5,
        max_cognitive: 2,
        maintainability_index: 84.5,
        functions: vec![dc_index::FunctionComplexityMetric {
            name: "add".to_string(),
            kind: "function".to_string(),
            start_line: 1,
            end_line: 5,
            line_count: 5,
            param_count: 2,
            max_nesting: 1,
            cyclomatic_complexity: 1,
            cognitive_complexity: 0,
        }],
    };
    let code_clone = dc_index::CodeCloneGroup {
        id: "clone-1".to_string(),
        clone_type: "Type-1".to_string(),
        token_count: 42,
        line_count: 6,
        similarity: 0.98,
        instances: vec![dc_index::CodeCloneInstance {
            rel_path: "src/a.ts".to_string(),
            start_line: 1,
            end_line: 6,
            snippet: "return a + b;".to_string(),
        }],
    };
    let dead_code = dc_index::DeadCodeIssue {
        kind: dc_index::DeadCodeIssueKind::UnusedExport,
        rel_path: "src/unused.ts".to_string(),
        symbol: Some("legacyHelper".to_string()),
        line: 8,
        message: "Exported symbol has no callers".to_string(),
        confidence: 0.9,
    };
    let index_progress = dc_index::IndexProgressEvent {
        phase: "scanning".to_string(),
        processed_files: 5,
        total_files: 10,
        current_file: Some("src/math.ts".to_string()),
        elapsed_ms: 42,
    };

    // 20. Architecture
    let arch_report = dc_arch::ArchGraphReport {
        level: dc_arch::ArchGraphLevel::Workspace,
        layout: dc_arch::LayoutMode::Layered,
        nodes: vec![dc_arch::ArchNode {
            id: "pkg:ui-kit".to_string(),
            label: "@dev-commander/ui-kit".to_string(),
            kind: dc_arch::ArchNodeKind::WorkspacePackage,
            group: "packages".to_string(),
            path: Some("packages/ui-kit/package.json".to_string()),
            line: Some(1),
            language: Some("typescript".to_string()),
            is_external: false,
            is_test: false,
            in_cycle: false,
            x: 10.0,
            y: 20.0,
            layer: 0,
            metadata: BTreeMap::new(),
        }],
        edges: Vec::new(),
        cycles: Vec::new(),
        coupling: Vec::new(),
        violations: Vec::new(),
    };

    // 21. Productivity
    let scratch_entry = dc_core::ScratchFileEntry {
        name: "scratch-1.ts".to_string(),
        path: "/tmp/scratches/scratch-1.ts".to_string(),
        language: "typescript".to_string(),
        byte_len: 32,
        modified_ms: 1_733_500_000_000,
    };
    let todo_entry = dc_core::TodoEntry {
        file_path: "src/app.ts".to_string(),
        line: 9,
        end_line: 9,
        column: 3,
        tag: "TODO".to_string(),
        text: "Refactor helper".to_string(),
        continuation_lines: Vec::new(),
    };
    let ssr_match = WorkspaceSsrMatch {
        file_path: "/workspace/src/app.ts".to_string(),
        match_item: dc_editor_core::SsrMatch {
            file_path: Some("/workspace/src/app.ts".to_string()),
            line: 4,
            start_col: 3,
            end_col: 20,
            matched_text: "console.log(val)".to_string(),
            captures: BTreeMap::from([("ARG".to_string(), "val".to_string())]),
            replacement_preview: "logger.debug(val)".to_string(),
        },
    };
    let safe_move = dc_core::SafeMovePreview {
        old_path: "/workspace/src/old.ts".to_string(),
        new_path: "/workspace/src/new.ts".to_string(),
        edits: vec![dc_core::ImportUpdateEdit {
            file_path: "/workspace/src/app.ts".to_string(),
            rel_path: "src/app.ts".to_string(),
            line: 1,
            old_import: "./old".to_string(),
            new_import: "./new".to_string(),
            line_before: "import { x } from './old';".to_string(),
            line_after: "import { x } from './new';".to_string(),
        }],
        affected_files: 1,
        history_snapshot_ids: Vec::new(),
    };

    // 22. Workbench Services
    let workspace_task = dc_core::WorkspaceTask {
        id: "task-build".to_string(),
        label: "Build".to_string(),
        command: "pnpm".to_string(),
        args: vec!["build".to_string()],
        cwd: Some("/workspace".to_string()),
        task_type: "shell".to_string(),
        group: Some("build".to_string()),
        is_background: false,
        depends_on: Vec::new(),
        problem_matcher: Vec::new(),
        source: "tasks.json".to_string(),
    };
    let listening_port = dc_core::ListeningPortInfo {
        port: 1460,
        protocol: "tcp".to_string(),
        address: "127.0.0.1".to_string(),
        pid: Some(4321),
        process_name: "node".to_string(),
        url: "http://127.0.0.1:1460".to_string(),
    };
    let profile_store = dc_core::ProfileStoreState::with_keymap_profile(keymap.active_profile);

    // 23. Web Studio / DevTools
    let dom_node = dc_devtools::DomNodeSnapshot {
        node_id: 1,
        node_type: 1,
        node_name: "DIV".to_string(),
        local_name: "div".to_string(),
        attributes: BTreeMap::from([("class".to_string(), "app".to_string())]),
        node_value: String::new(),
        children: Vec::new(),
    };
    let devtools_snapshot = dc_devtools::DevToolsSnapshot {
        console_logs: vec![dc_devtools::ConsoleLogEntry {
            id: "c-1".to_string(),
            level: dc_devtools::ConsoleEntryLevel::Log,
            text: "Booted".to_string(),
            args: vec!["Booted".to_string()],
            timestamp_ms: 1_733_500_000_000.0,
            source_url: Some("http://127.0.0.1:41730/main.js".to_string()),
            line_number: Some(12),
            stack_trace: Vec::new(),
        }],
        network_requests: Vec::new(),
        dom_document: Some(dom_node.clone()),
        css_inspections: BTreeMap::new(),
    };
    let cdp_stream = dc_devtools::CdpStreamMessage {
        kind: "event".to_string(),
        method: "Runtime.consoleAPICalled".to_string(),
        snapshot: devtools_snapshot.clone(),
    };
    let api_tree = dc_http::ApiExplorerTree {
        kind: dc_http::ApiSpecKind::OpenApi3,
        title: "Sample API".to_string(),
        version: Some("1.0.0".to_string()),
        base_url: Some("http://127.0.0.1:8080".to_string()),
        security_schemes: BTreeMap::new(),
        endpoints: vec![dc_http::ApiEndpointNode {
            id: "get-health".to_string(),
            method: "GET".to_string(),
            path: "/health".to_string(),
            operation_id: Some("getHealth".to_string()),
            summary: Some("Health check".to_string()),
            tags: vec!["system".to_string()],
            parameters: Vec::new(),
            request_body_content_type: None,
            request_body_example: None,
            graphql_operation: None,
            security_schemes: Vec::new(),
        }],
    };

    // 24. Profiler
    let heap_delta = dc_profile::HeapSnapshotDeltaRow {
        constructor_name: "Array".to_string(),
        delta_objects: 50,
        delta_shallow_bytes: 4096,
        delta_retained_bytes: 8192,
        is_suspected_leak: true,
    };
    let os_process = dc_debug::OsProcessInfo {
        pid: 8888,
        name: "node".to_string(),
        command_line: "node src/debug-target.mjs".to_string(),
        debug_port: Some(9229),
        runtime: "node".to_string(),
    };

    // 25. Marketplace
    let marketplace_listing = dc_ext::MarketplaceListing {
        id: "rust-lang.rust-analyzer".to_string(),
        name: "rust-analyzer".to_string(),
        publisher: "rust-lang".to_string(),
        verified_publisher: true,
        version: "0.3.2000".to_string(),
        available_versions: vec!["0.3.2000".to_string()],
        description: "Rust language support".to_string(),
        readme_markdown: "# rust-analyzer".to_string(),
        changelog_markdown: String::new(),
        categories: vec![dc_ext::MarketplaceCategory::Languages],
        registry: dc_ext::RegistryKind::OpenVsx,
        downloads: 1_000_000,
        rating: 4.9,
        updated_at: "2026-12-01".to_string(),
        engine_requirement: ">=1.0.0".to_string(),
        sha256: "0123456789abcdef".to_string(),
        permissions: vec![dc_ext::ExtensionPermission::WorkspaceRead],
    };
    let marketplace_search = dc_ext::MarketplaceSearchResult {
        items: vec![marketplace_listing.clone()],
        total_count: 1,
        page: 1,
        page_size: 20,
        has_more: false,
    };
    let package_lock = dc_ext::InstalledPackageLock {
        id: "rust-lang.rust-analyzer".to_string(),
        version: "0.3.2000".to_string(),
        pinned: false,
        sha256: "0123456789abcdef".to_string(),
        previous_version: None,
        previous_sha256: None,
        approved_permissions: vec![dc_ext::ExtensionPermission::WorkspaceRead],
    };
    let vsix_result = dc_ext::InstalledVsixResult {
        lock: package_lock.clone(),
        install_dir: "/tmp/ext/rust-analyzer".to_string(),
        extracted_files: vec!["package.json".to_string()],
        bytes_downloaded: 1024,
    };
    let sandbox_host = dc_ext::SandboxHostState {
        extension_id: "acme.wasm".to_string(),
        commands: vec![dc_ext::RegisteredHostCommand {
            id: "acme.hello".to_string(),
            title: "Hello".to_string(),
        }],
        status_bar_items: vec![dc_ext::StatusBarItemState {
            id: "acme.status".to_string(),
            text: "OK".to_string(),
            tooltip: Some("Extension healthy".to_string()),
        }],
        editor_decorations: vec![dc_ext::EditorDecorationState {
            file_path: "src/app.ts".to_string(),
            line: 1,
            message: "hint".to_string(),
            severity: "info".to_string(),
        }],
        read_files: BTreeMap::new(),
        written_files: Vec::new(),
        fetched_urls: Vec::new(),
        spawned_processes: Vec::new(),
        fuel_consumed: 120,
        memory_used_bytes: 65_536,
        diagnostics_log: Vec::new(),
    };
    let wasm_probe = WasmSecurityProbeResult {
        extension_id: "acme.wasm".to_string(),
        ok: false,
        blocked_reason: Some("fuel exhausted".to_string()),
        fuel_consumed: 500_000,
        fuel_limit: 500_000,
        duration_ms: 4,
    };

    // 26. Remote & Kubernetes
    let ssh_host = dc_remote::SshHostConfig {
        alias: "dev-box".to_string(),
        host_name: Some("10.0.0.5".to_string()),
        user: Some("dev".to_string()),
        port: Some(22),
        identity_file: Some("~/.ssh/id_ed25519".to_string()),
        proxy_jump: None,
        forward_agent: false,
        local_forwards: Vec::new(),
        remote_forwards: Vec::new(),
    };
    let sftp_entry = dc_remote::SftpEntry {
        name: "src".to_string(),
        path: "/home/dev/src".to_string(),
        is_dir: true,
        size_bytes: 4096,
        permissions: "drwxr-xr-x".to_string(),
        modified_ms: 1_733_500_000_000,
    };
    let ssh_tunnel = dc_remote::ActiveSshTunnelInfo {
        id: "tun-1".to_string(),
        host_alias: "dev-box".to_string(),
        kind: dc_remote::SshTunnelKind::Local,
        local_port: 5432,
        remote_target: "127.0.0.1:5432".to_string(),
        pid: Some(9001),
        active: true,
    };
    let devcontainer = dc_remote::DevContainerConfig {
        name: "Rust & Node".to_string(),
        image: Some("mcr.microsoft.com/devcontainers/rust:1".to_string()),
        build: None,
        docker_compose_file: Vec::new(),
        service: None,
        workspace_folder: Some("/workspaces/app".to_string()),
        forward_ports: vec![1460],
        mounts: Vec::new(),
        features: Vec::new(),
        post_create_command: None,
        post_start_command: None,
        post_attach_command: None,
        initialize_command: None,
        on_create_command: None,
        update_content_command: None,
        remote_env: BTreeMap::new(),
        run_args: Vec::new(),
        source_path: Some(".devcontainer/devcontainer.json".to_string()),
    };
    let kube_summary = dc_k8s::KubeConfigSummary {
        current_context: Some("staging".to_string()),
        contexts: vec![dc_k8s::KubeContextInfo {
            name: "staging".to_string(),
            cluster: "staging-cluster".to_string(),
            namespace: "default".to_string(),
            user: "dev".to_string(),
            is_production: false,
        }],
        clusters: vec![dc_k8s::KubeClusterEntry {
            name: "staging-cluster".to_string(),
            server: "https://127.0.0.1:6443".to_string(),
        }],
        users: vec!["dev".to_string()],
    };
    let k8s_pod = dc_k8s::K8sPodInfo {
        name: "api-0".to_string(),
        namespace: "default".to_string(),
        status: "Running".to_string(),
        ready: "1/1".to_string(),
        restarts: 0,
        cpu: "12m".to_string(),
        memory: "64Mi".to_string(),
        age: "5m".to_string(),
        node: "node-1".to_string(),
        containers: vec!["api".to_string()],
        ports: vec![8080],
        labels: BTreeMap::new(),
    };
    let k8s_workload = dc_k8s::K8sWorkloadInfo {
        kind: dc_k8s::K8sResourceKind::Deployment,
        name: "api".to_string(),
        namespace: "default".to_string(),
        desired_replicas: 2,
        ready_replicas: 2,
        available_replicas: 2,
        image: "ghcr.io/acme/api:1.0".to_string(),
        age: "1h".to_string(),
        rollout_revision: 1,
        ports: vec![8080],
    };
    let k8s_service = dc_k8s::K8sServiceInfo {
        name: "api-svc".to_string(),
        namespace: "default".to_string(),
        service_type: "ClusterIP".to_string(),
        cluster_ip: "10.96.0.10".to_string(),
        external_ip: None,
        ports: vec!["80:8080/TCP".to_string()],
        selector: BTreeMap::new(),
    };
    let k8s_secret = dc_k8s::K8sSecretEntry {
        name: "api-secret".to_string(),
        namespace: "default".to_string(),
        secret_type: "Opaque".to_string(),
        data: BTreeMap::from([("TOKEN".to_string(), "********".to_string())]),
        masked: true,
        key_count: 1,
        age: "1h".to_string(),
    };
    let helm_release = dc_k8s::HelmReleaseInfo {
        name: "api-chart".to_string(),
        namespace: "default".to_string(),
        chart: "api-1.0.0".to_string(),
        app_version: "1.0.0".to_string(),
        revision: 1,
        status: "deployed".to_string(),
        updated: "2026-12-08T12:00:00Z".to_string(),
        values_preview: "replicaCount: 2".to_string(),
    };

    // 27. Collab
    let collab_participant = dc_collab::CollabParticipant {
        id: "host-1".to_string(),
        site_id: 1,
        name: "Alice".to_string(),
        role: dc_collab::ParticipantRole::Host,
        permissions: dc_collab::ParticipantPermissions {
            can_edit: true,
            can_run_terminal: true,
            can_control_debugger: true,
        },
        color_token: "--dc-accent".to_string(),
        fingerprint: "sha256:abc123".to_string(),
        following_id: None,
    };
    let collab_presence = dc_collab::RemotePresence {
        participant_id: "host-1".to_string(),
        name: "Alice".to_string(),
        color_token: "--dc-accent".to_string(),
        file_path: "src/app.ts".to_string(),
        line: 3,
        column: 5,
        selection_end_line: None,
        selection_end_col: Some(12),
        following_id: None,
    };
    let collab_chat = dc_collab::CollabChatMessage {
        id: "msg-1".to_string(),
        sender_id: "host-1".to_string(),
        sender_name: "Alice".to_string(),
        text: "Reviewing diff".to_string(),
        code_ref: Some("src/app.ts:3".to_string()),
        timestamp_ms: 1_733_500_000_000,
    };
    let collab_snapshot = dc_collab::CollabSessionSnapshot {
        session_id: "sess-collab-1".to_string(),
        invite_token: "dc-live-token".to_string(),
        invite_expires_at_ms: 1_733_503_600_000,
        host_id: "host-1".to_string(),
        active: true,
        participants: vec![collab_participant.clone()],
        pending_requests: Vec::new(),
        presences: vec![collab_presence.clone()],
        chat: vec![collab_chat.clone()],
        spotlight: None,
        shared_files: vec!["src/app.ts".to_string()],
    };
    let collab_event = dc_collab::CollabLiveEvent::Snapshot {
        snapshot: collab_snapshot.clone(),
    };

    // 25. MCP IDE Server & Upgraded MCP Client (Prompt 014)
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

    // --- Parallel Agent Sessions & Worktrees (Prompt 015) ---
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
    let req_create_agent_session = dc_ai::CreateAgentSessionRequest {
        workspace_root: "/workspace".to_string(),
        title: "Add multiply helper".to_string(),
        prompt: "Implement multiply".to_string(),
        agent_kind: dc_ai::AgentSessionKind::BuiltIn,
        agent_id: "builtin".to_string(),
        agent_label: Some("Built-in".to_string()),
        provider_id: None,
        model: None,
        isolation: dc_ai::SessionIsolationMode::Worktree,
        worktree_base_policy: dc_ai::WorktreeBasePolicy::CleanHead,
        mode: dc_ai::AgentMode::Execute,
        approval_policy: dc_ai::AgentApprovalPolicy::Ask,
        budget: None,
        setup_command_override: None,
        copy_ignored_files_override: None,
        gate_config: None,
        comparison_group_id: None,
        entry_source: Some("sessionsCenter".to_string()),
        auto_start: true,
    };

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
        "ideBackend": {
            "appInfo": ser(&app_info)?,
            "theme": ser(&theme)?,
            "layout": ser(&layout)?,
            "keymap": ser(&keymap)?,
            "safeDeleteReport": ser(&ide_safe_delete)?,
            "createGistResult": ser(&ide_create_gist_result)?,
        },
        "editor": {
            "bufferSummary": ser(&buffer_summary)?,
            "viewportFrame": ser(&viewport_frame)?,
            "derivedEvent": ser(&derived_event)?,
            "textContextLimits": ser(&text_context_limits)?,
            "textContext": ser(&text_context)?,
            "compare": ipc_export_editor::compare_fixtures()?,
            "stickyLines": ser(&sticky_lines)?,
            "tagDepths": ser(&tag_depths)?,
            "vimKeyResponse": ser(&dc_editor_core::VimKeyResponse {
                frame: viewport_frame.clone(),
                handled: true,
                status: dc_editor_core::VimStatusDto {
                    enabled: true,
                    mode: dc_editor_core::VimMode::Normal,
                    pending_keys: String::new(),
                    command_prefix: String::new(),
                    command_line: String::new(),
                    recording_register: None,
                    active_register: None,
                    search_pattern: None,
                    status_message: None,
                },
                host_action: None,
                clipboard_write: None,
                status_message: None,
            })?,
            "spellIssue": ser(&dc_editor_core::SpellIssue {
                line_number: 1,
                start_col: 4,
                end_col: 11,
                word: "funtion".to_string(),
                suggestions: vec!["function".to_string()],
            })?,
        },
        "diff": {
            "fullDiffResult": ser(&diff_result)?,
            "mergeResult": ser(&merge_result)?,
        },
        "git": {
            "status": ser(&git_status)?,
        },
        "shell": {
            "profile": ser(&shell_profile)?,
            "sessionInfo": ser(&shell_session)?,
        },
        "workspace": {
            "state": ser(&workspace_state)?,
        },
        "workspaceSearch": {
            "hit": ser(&search_hit)?,
        },
        "workspacePackages": {
            "report": ser(&packages_report)?,
        },
        "docker": {
            "daemonStatus": ser(&docker_daemon)?,
            "container": ser(&docker_container)?,
        },
        "lsp": {
            "status": ser(&lsp_status)?,
            "diagnostic": ser(&lsp_diagnostic)?,
        },
        "database": {
            "testResult": ser(&sql_test)?,
            "queryResult": ser(&sql_query)?,
        },
        "ai": {
            "providerStatus": ser(&ai_provider)?,
            "discoveredModels": ser(&ai_discovered_models)?,
        },
        "aiAgent": {
            "reviewFinding": ser(&ai_review_finding)?,
            "sandboxStatus": ser(&ai_sandbox)?,
            "sessionSummary": ser(&ai_agent_session_summary)?,
            "budgetStatus": ser(&ai_agent_budget_status)?,
            "rollbackResult": ser(&ai_agent_rollback)?,
            "persistedSession": ser(&ai_agent_persisted_session)?,
        },
        "debug": {
            "adapter": ser(&debug_adapter)?,
            "registryStatus": ser(&debug_registry_status)?,
            "sessionSnapshot": ser(&debug_session_snapshot)?,
        },
        "test": {
            "discovery": ser(&test_discovery)?,
            "summary": ser(&test_summary)?,
        },
        "httpClient": {
            "document": ser(&http_doc)?,
        },
        "extensions": {
            "installed": ser(&ext_installed)?,
        },
        "securityCenter": {
            "trustState": ser(&trust_state)?,
            "secretFinding": ser(&secret_finding)?,
            "auditReport": ser(&dep_audit)?,
            "processSnapshot": ser(&process_snapshot)?,
            "logEntry": ser(&log_entry)?,
            "recoveryBuffer": ser(&recovery_entry)?,
            "backupGeneration": ser(&backup_entry)?,
            "envProfile": ser(&env_profile)?,
            "buildTarget": ser(&build_target)?,
        },
        "codeAnalysis": {
            "fileMetrics": ser(&file_metrics)?,
            "cloneGroup": ser(&code_clone)?,
            "deadCode": ser(&dead_code)?,
            "indexProgress": ser(&index_progress)?,
        },
        "architecture": {
            "graphReport": ser(&arch_report)?,
        },
        "productivity": {
            "scratch": ser(&scratch_entry)?,
            "todo": ser(&todo_entry)?,
            "ssrMatch": ser(&ssr_match)?,
            "safeMove": ser(&safe_move)?,
        },
        "workbenchServices": {
            "task": ser(&workspace_task)?,
            "port": ser(&listening_port)?,
            "profileStore": ser(&profile_store)?,
        },
        "webStudio": {
            "domNode": ser(&dom_node)?,
            "snapshot": ser(&devtools_snapshot)?,
            "cdpStream": ser(&cdp_stream)?,
            "apiTree": ser(&api_tree)?,
        },
        "profiler": {
            "heapDelta": ser(&heap_delta)?,
            "osProcess": ser(&os_process)?,
        },
        "marketplace": {
            "listing": ser(&marketplace_listing)?,
            "searchResult": ser(&marketplace_search)?,
            "packageLock": ser(&package_lock)?,
            "vsixResult": ser(&vsix_result)?,
            "sandboxHost": ser(&sandbox_host)?,
            "wasmProbe": ser(&wasm_probe)?,
        },
        "remoteK8s": {
            "sshHost": ser(&ssh_host)?,
            "sftpEntry": ser(&sftp_entry)?,
            "sshTunnel": ser(&ssh_tunnel)?,
            "devContainer": ser(&devcontainer)?,
            "kubeSummary": ser(&kube_summary)?,
            "pod": ser(&k8s_pod)?,
            "workload": ser(&k8s_workload)?,
            "service": ser(&k8s_service)?,
            "secret": ser(&k8s_secret)?,
            "helmRelease": ser(&helm_release)?,
        },
        "collab": {
            "participant": ser(&collab_participant)?,
            "presence": ser(&collab_presence)?,
            "chat": ser(&collab_chat)?,
            "snapshot": ser(&collab_snapshot)?,
            "liveEvent": ser(&collab_event)?,
        },
        "acp": {
            "agent": ser(&acp_agent)?,
            "registrySettings": ser(&acp_registry_settings)?,
            "sessionInfo": ser(&acp_session_info)?,
            "turnResult": ser(&acp_turn_result)?,
            "event": ser(&acp_event)?,
        },
        "mcp": {
            "ideServerStatus": ser(&mcp_ide_status)?,
            "ideCallLogEntry": ser(&mcp_ide_call_log)?,
            "clientSnippet": ser(&mcp_ide_snippet)?,
            "promptInfo": ser(&mcp_prompt_info)?,
            "elicitationRequest": ser(&mcp_elicitation_request)?,
            "projectEntry": ser(&mcp_project_entry)?,
        },
        "agentSessions": {
            "settings": ser(&agent_sessions_settings)?,
            "summary": ser(&agent_session_summary)?,
            "reviewDiff": ser(&agent_session_review)?,
            "integrationResult": ser(&agent_session_integration)?,
            "worktreeDeletion": ser(&agent_session_wt_delete)?,
            "hubEvent": ser(&agent_session_hub_event)?,
        },
        "contextEngine": {
            "mentionItem": ser(&ctx_mention_item)?,
            "mentionCandidate": ser(&ctx_mention_candidate)?,
            "rulesReport": ser(&ctx_rules_report)?,
            "semanticStatus": ser(&ctx_semantic_status)?,
            "hybridSearch": ser(&ctx_hybrid_result)?,
            "memoryNote": ser(&ctx_memory_note)?,
            "chatSummary": ser(&ctx_chat_summary)?,
            "resolveMentionRequest": ser(&req_resolve_mention)?,
        },
        "nextEditGitAi": {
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
        },
        "languagePacksLsp": {
            "languagePackStatus": ser(&dc_editor_core::LanguagePackStatus {
                manifest: dc_editor_core::LanguagePackManifest {
                    id: "go".to_string(),
                    name: "Go".to_string(),
                    version: "2.0.4".to_string(),
                    license: "MIT".to_string(),
                    upstream: "https://github.com/tree-sitter/tree-sitter-go".to_string(),
                    file_associations: dc_editor_core::LanguageFileAssociations {
                        extensions: vec!["go".to_string()],
                        filenames: vec!["go.mod".to_string()],
                        shebangs: Vec::new(),
                    },
                    grammar: dc_editor_core::LanguageGrammarSpec {
                        kind: dc_editor_core::GrammarRuntimeKind::Wasm,
                        symbol_name: "go".to_string(),
                        wasm_path: Some("tree-sitter-go.wasm.gz".to_string()),
                        sha256: Some("a".repeat(64)),
                    },
                    queries: dc_editor_core::LanguageQueryPaths {
                        highlights: Some("highlights.scm".to_string()),
                        folds: Some("folds.scm".to_string()),
                        indents: Some("indents.scm".to_string()),
                        injections: Some("injections.scm".to_string()),
                        outline: Some("outline.scm".to_string()),
                        textobjects: None,
                    },
                    editor_config: dc_editor_core::LanguageEditorConfig::default(),
                    lsp_server_ids: vec!["gopls".to_string()],
                    test_runners: Vec::new(),
                    source: dc_editor_core::LanguagePackSource::BuiltInWasm,
                    enabled: true,
                },
                loaded: true,
                has_highlights_query: true,
                has_folds_query: true,
                has_outline_query: true,
                install_dir: None,
            })?,
            "languagePackSuggestion": ser(&dc_editor_core::LanguagePackSuggestion {
                file_path: "/workspace/main.ex".to_string(),
                extension: Some("ex".to_string()),
                active_pack_id: None,
                disabled_pack_id: None,
                suggested_pack_name: Some("Elixir".to_string()),
                can_install_via_extensions: true,
                message: "No language pack is installed for '.ex' (Elixir).".to_string(),
            })?,
            "lspRegistryStatus": ser(&dc_lsp::LspRegistryServerStatus {
                id: "gopls".to_string(),
                display_name: "gopls (Go Language Server)".to_string(),
                server_kind: dc_lsp::LspServerKind::Go,
                languages: vec!["go".to_string()],
                file_extensions: vec!["go".to_string()],
                root_markers: vec!["go.mod".to_string()],
                version: "0.18.1".to_string(),
                installed_version: None,
                update_available: false,
                license: "BSD-3-Clause".to_string(),
                homepage: "https://pkg.go.dev/golang.org/x/tools/gopls".to_string(),
                description: "Official Go language server.".to_string(),
                install_strategy: dc_lsp::LspInstallStrategy::GoInstall,
                installed: false,
                managed_by_ide: false,
                supports_auto_install: true,
                matches_active_file: true,
                requires_runtime: Some("go".to_string()),
                runtime_available: true,
                source: None,
                resolved_command: None,
                install_hint: "go install golang.org/x/tools/gopls@v0.18.1".to_string(),
            })?,
            "customServersSnapshot": ser(&dc_lsp::CustomLspServersSnapshot {
                user_servers: vec![dc_lsp::CustomLspServerSpec {
                    id: "custom-go".to_string(),
                    name: "Custom Go Server".to_string(),
                    command: "/usr/local/bin/gopls".to_string(),
                    args: vec!["serve".to_string()],
                    languages: vec!["go".to_string()],
                    file_extensions: vec!["go".to_string()],
                    root_markers: vec!["go.mod".to_string()],
                    initialization_options: json!({}),
                    env: std::collections::BTreeMap::new(),
                    enabled: true,
                }],
                project_servers: Vec::new(),
                project_config_path: None,
                workspace_trusted: true,
            })?,
        },
        "releaseTrust": build_release_ipc_fixture(), "polyglotTests": build_prompt025_test_fixtures()?,
        "remoteWorkspace": remote_ipc_golden_fixtures(),
        "extensionPlatform": extension_ipc_golden_fixtures(), "collabV2": collab_ipc_golden_fixtures(), "syncOnboarding": sync_onboarding_ipc_golden_fixtures(),
        "requests": {
            "launchConfiguration": ser(&req_launch_config)?,
            "breakpoint": ser(&debug_breakpoint)?,
            "spawnShell": ser(&req_spawn_shell)?,
            "testRun": ser(&req_test_run)?,
            "containerRun": ser(&req_container_run)?,
            "workspaceSearch": ser(&req_workspace_search)?,
            "createGist": ser(&req_create_gist)?,
            "thinkingConfig": ser(&req_thinking_config)?,
            "acpStartSession": ser(&req_acp_start)?,
            "createAgentSession": ser(&req_create_agent_session)?,
        },
    }))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut out_ts: Option<PathBuf> = None;
    let mut out_fixtures: Option<PathBuf> = None;

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--out-ts" => {
                let next = args
                    .get(idx + 1)
                    .ok_or_else(|| "--out-ts requires a file path".to_string())?;
                out_ts = Some(PathBuf::from(next));
                idx += 2;
            }
            "--out-fixtures" => {
                let next = args
                    .get(idx + 1)
                    .ok_or_else(|| "--out-fixtures requires a file path".to_string())?;
                out_fixtures = Some(PathBuf::from(next));
                idx += 2;
            }
            other => {
                return Err(format!(
                    "Unknown argument `{other}`. Usage: export_ipc_types --out-ts <path> [--out-fixtures <path>]"
                ));
            }
        }
    }

    let out_ts = out_ts.ok_or_else(|| "Missing required `--out-ts <path>` argument".to_string())?;
    let decls = collect_all_ipc_types()?;
    let rendered = render_typescript(&decls);

    if let Some(parent) = out_ts.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "Failed to create parent dir for {}: {err}",
                out_ts.display()
            )
        })?;
    }
    fs::write(&out_ts, rendered)
        .map_err(|err| format!("Failed to write {}: {err}", out_ts.display()))?;

    if let Some(fixtures_path) = out_fixtures {
        let fixtures = build_contract_fixtures()?;
        let pretty = serde_json::to_string_pretty(&fixtures)
            .map_err(|err| format!("Failed to format contract fixtures JSON: {err}"))?;
        let ts_fixtures = format!(
            "// AUTO-GENERATED BY `cargo run -p dev-commander-ide --bin export_ipc_types` — DO NOT EDIT MANUALLY.\n\
             // Real Rust `serde_json`-serialized wire payloads statically typed against generated `ts-rs` interfaces.\n\n\
             import type {{\n\
               AcpAgentDescriptor, AcpEvent, ReleaseStatusSnapshot, UpdateCheckOutcome, UpdateStageResult, UpdateInstallRequest, UpdateInstallOutcome, CrashReportSummary, CrashReportPreview, CrashReportExportResult, CrashReportSubmitResult,\n\
               AcpPromptTurnResult,\n\
               AcpRegistrySettings,\n\
               AcpSessionInfo,\n\
               AcpStartSessionRequest,\n\
               ActiveSshTunnelInfo,\n\
               AgentBudgetStatus,\n\
               AgentRollbackResult,\n\
               AgentSessionGlobalSettings,\n\
               AgentSessionHubEvent,\n\
               AgentSessionSummary,\n\
               AiCodeReviewFinding,\n\
               ApiExplorerTree,\n\
               AppInfo,\n\
               ArchGraphReport,\n\
               BackupGenerationEntry,\n\
               BreakpointSpec,\n\
               BufferSummaryDto,\n\
               EditorDerivedEvent,\n\
               SpellIssue, StickyLine, TagLineDepths, TextContextLimits, TextContextSlice, CompareSource, CompareApplyResult, ClipboardText, ReadOnlyReason,\n\
               ViewportFrame,\n\
               VimKeyResponse,\n\
               CdpStreamMessage,\n\
               CodeCloneGroup,\n\
               CollabChatMessage, CollabGuestJoinResult, CollabLiveEvent, CollabParticipant, CollabSessionSnapshot, CollabSharedAgentSession, CollabSharedFileInfo, CollabSharedTerminalInfo, NetworkInterfaceInfo,\n\
               ConnectionTestResult,\n\
               ContainerInfo,\n\
               ContainerRunRequest,\n\
               ContextItem,\n\
               CreateAgentSessionRequest,\n\
               CreateGistRequest,\n\
               CreateGistResult,\n\
               CustomLspServersSnapshot,\n\
               DaemonStatus,\n\
               DeadCodeIssue,\n\
               DebugAdapterRegistryStatus,\n\
               DebugSessionSnapshot,\n\
               DependencyAuditReport,\n\
               DetectedDebugAdapter,\n\
               DevContainerConfig,\n\
               DevToolsSnapshot,\n\
               DiscoveredBuildTarget,\n\
               DiscoveredModelsResult,\n\
               DomNodeSnapshot,\n\
               EnvProfile,\n\
               FileMetricsSummary,\n\
               FullDiffResult,\n\
               GitStatusSummary,\n\
               HeapSnapshotDeltaRow,\n\
               HelmReleaseInfo,\n\
               HttpDocument,\n\
               HybridSearchResult,\n\
               IdeMcpCallLogEntry,\n\
               IdeMcpClientConfigSnippet,\n\
               IdeMcpServerStatus,\n\
               IndexProgressEvent,\n\
               InstalledExtension,\n\
               EnclosingBlockRange,\n\
               GitBranchReviewResult,\n\
               GitCommitMessageResult,\n\
               GitExplainChangesResult,\n\
               GitMergeSuggestionResult,\n\
               GitPrDescriptionResult,\n\
               InlineCompletionStatusDto,\n\
               InlineEditStreamEvent,\n\
               InstalledPackageLock,\n\
               InstalledVsixResult,\n\
               NextEditRequest,\n\
               NextEditResponse,\n\
               RecentEditEntry,\n\
               TerminalErrorFixResult,\n\
               K8sPodInfo,\n\
               K8sSecretEntry,\n\
               K8sServiceInfo,\n\
               K8sWorkloadInfo,\n\
               KeymapConfig,\n\
               KubeConfigSummary,\n\
               LanguagePackStatus,\n\
               LanguagePackSuggestion,\n\
               LaunchConfiguration,\n\
               ListeningPortInfo,\n\
               LogEntry,\n\
               LspDiagnostic,\n\
               LspRegistryServerStatus,\n\
               LspServerStatus,\n\
               ManagedSessionSummary,\n\
               MarketplaceListing,\n\
               MarketplaceSearchResult,\n\
               McpElicitationRequest,\n\
               McpPromptInfo,\n\
               MentionCandidate,\n\
               MergeResult,\n\
               OsProcessInfo,\n\
               PersistedAgentSession,\n\
               PersistedChatSessionSummary,\n\
               ProcessResourceSnapshot,\n\
               ProfileStoreState,\n\
               ProjectMcpServerEntry,\n\
               ProjectMemoryNote,\n\
               ProviderCredentialStatus,\n\
               QueryResult,\n\
               RecoveryBufferEntry,\n\
               RemoteBootstrapReport, RemoteConnectionStatusDto, RemotePresence, RemoteReconnectResult,\n\
               ResolveMentionRequest,\n\
               ResolvedRulesReport,\n\
               SafeDeleteReport,\n\
               SafeMovePreview,\n\
               SandboxHostState,\n\
               SandboxStatus,\n\
               ScratchFileEntry,\n\
               SecretFinding,\n\
               SemanticIndexStatus,\n\
               SessionIntegrationResult,\n\
               SessionReviewDiff,\n\
               SftpEntry,\n\
               ShellProfile,\n\
               ShellSessionInfo,\n\
               SpawnShellRequest,\n\
               SshHostConfig,\n\
               TestDiscoveryResult,\n\
               TestRunRequest,\n\
               TestRunSummary,\n\
               ThemeDescriptor,\n\
               ThinkingConfig,\n\
               TodoEntry,\n\
               WasmSecurityProbeResult, WslDistroInfo,\n\
               WorkspaceLayout,\n\
               WorkspacePackagesReport,\n\
               WorkspaceSearchHit,\n\
               WorkspaceSearchOptions,\n\
               WorkspaceSsrMatch,\n\
               WorkspaceState,\n\
               WorkspaceTask,\n\
               WorkspaceTrustState,\n\
               WorktreeDeletionReport, StructuredTestRunReport, TestRunnerDescriptor, ExtensionHostSnapshot, StaticRegistryIndex, VsixCompatibilityReport, SettingsSyncConfig, SyncRunOutcome, OnboardingStateDto, OnboardingImportPreview,\n\
             }} from './ipc-types';\n\n\
             export interface RustIpcContractFixtures {{\n\
               ideBackend: {{\n\
                 appInfo: AppInfo;\n\
                 theme: ThemeDescriptor;\n\
                 layout: WorkspaceLayout;\n\
                 keymap: KeymapConfig;\n\
                 safeDeleteReport: SafeDeleteReport;\n\
                 createGistResult: CreateGistResult;\n\
               }};\n\
               editor: {{ bufferSummary: BufferSummaryDto; viewportFrame: ViewportFrame; derivedEvent: EditorDerivedEvent; textContextLimits: TextContextLimits; textContext: TextContextSlice; compare: {{ source: CompareSource; applyResult: CompareApplyResult; clipboardText: ClipboardText; clipboardEmpty: ClipboardText }}; stickyLines: StickyLine[]; tagDepths: TagLineDepths; vimKeyResponse: VimKeyResponse; spellIssue: SpellIssue }};\n\
               diff: {{ fullDiffResult: FullDiffResult; mergeResult: MergeResult }};\n\
               git: {{ status: GitStatusSummary }};\n\
               shell: {{ profile: ShellProfile; sessionInfo: ShellSessionInfo }};\n\
               workspace: {{ state: WorkspaceState }};\n\
               workspaceSearch: {{ hit: WorkspaceSearchHit }};\n\
               workspacePackages: {{ report: WorkspacePackagesReport }};\n\
               docker: {{ daemonStatus: DaemonStatus; container: ContainerInfo }};\n\
               lsp: {{ status: LspServerStatus; diagnostic: LspDiagnostic }};\n\
               database: {{ testResult: ConnectionTestResult; queryResult: QueryResult }};\n\
               ai: {{ providerStatus: ProviderCredentialStatus; discoveredModels: DiscoveredModelsResult }};\n\
               aiAgent: {{\n\
                 reviewFinding: AiCodeReviewFinding;\n\
                 sandboxStatus: SandboxStatus;\n\
                 sessionSummary: AgentSessionSummary;\n\
                 budgetStatus: AgentBudgetStatus;\n\
                 rollbackResult: AgentRollbackResult;\n\
                 persistedSession: PersistedAgentSession;\n\
               }};\n\
               debug: {{ adapter: DetectedDebugAdapter; registryStatus: DebugAdapterRegistryStatus; sessionSnapshot: DebugSessionSnapshot }};\n\
               test: {{ discovery: TestDiscoveryResult; summary: TestRunSummary }};\n\
               httpClient: {{ document: HttpDocument }};\n\
               extensions: {{ installed: InstalledExtension }};\n\
               securityCenter: {{\n\
                 trustState: WorkspaceTrustState;\n\
                 secretFinding: SecretFinding;\n\
                 auditReport: DependencyAuditReport;\n\
                 processSnapshot: ProcessResourceSnapshot;\n\
                 logEntry: LogEntry;\n\
                 recoveryBuffer: RecoveryBufferEntry;\n\
                 backupGeneration: BackupGenerationEntry;\n\
                 envProfile: EnvProfile;\n\
                 buildTarget: DiscoveredBuildTarget;\n\
               }};\n\
               codeAnalysis: {{\n\
                 fileMetrics: FileMetricsSummary;\n\
                 cloneGroup: CodeCloneGroup;\n\
                 deadCode: DeadCodeIssue;\n\
                 indexProgress: IndexProgressEvent;\n\
               }};\n\
               architecture: {{ graphReport: ArchGraphReport }};\n\
               productivity: {{\n\
                 scratch: ScratchFileEntry;\n\
                 todo: TodoEntry;\n\
                 ssrMatch: WorkspaceSsrMatch;\n\
                 safeMove: SafeMovePreview;\n\
               }};\n\
               workbenchServices: {{ task: WorkspaceTask; port: ListeningPortInfo; profileStore: ProfileStoreState }};\n\
               webStudio: {{\n\
                 domNode: DomNodeSnapshot;\n\
                 snapshot: DevToolsSnapshot;\n\
                 cdpStream: CdpStreamMessage;\n\
                 apiTree: ApiExplorerTree;\n\
               }};\n\
               profiler: {{ heapDelta: HeapSnapshotDeltaRow; osProcess: OsProcessInfo }};\n\
               marketplace: {{\n\
                 listing: MarketplaceListing;\n\
                 searchResult: MarketplaceSearchResult;\n\
                 packageLock: InstalledPackageLock;\n\
                 vsixResult: InstalledVsixResult;\n\
                 sandboxHost: SandboxHostState;\n\
                 wasmProbe: WasmSecurityProbeResult;\n\
               }};\n\
               remoteK8s: {{\n\
                 sshHost: SshHostConfig;\n\
                 sftpEntry: SftpEntry;\n\
                 sshTunnel: ActiveSshTunnelInfo;\n\
                 devContainer: DevContainerConfig;\n\
                 kubeSummary: KubeConfigSummary;\n\
                 pod: K8sPodInfo;\n\
                 workload: K8sWorkloadInfo;\n\
                 service: K8sServiceInfo;\n\
                 secret: K8sSecretEntry;\n\
                 helmRelease: HelmReleaseInfo;\n\
               }};\n\
               collab: {{\n\
                 participant: CollabParticipant;\n\
                 presence: RemotePresence;\n\
                 chat: CollabChatMessage;\n\
                 snapshot: CollabSessionSnapshot;\n\
                 liveEvent: CollabLiveEvent;\n\
               }};\n\
               acp: {{\n\
                 agent: AcpAgentDescriptor;\n\
                 registrySettings: AcpRegistrySettings;\n\
                 sessionInfo: AcpSessionInfo;\n\
                 turnResult: AcpPromptTurnResult;\n\
                 event: AcpEvent;\n\
               }};\n\
               mcp: {{\n\
                 ideServerStatus: IdeMcpServerStatus;\n\
                 ideCallLogEntry: IdeMcpCallLogEntry;\n\
                 clientSnippet: IdeMcpClientConfigSnippet;\n\
                 promptInfo: McpPromptInfo;\n\
                 elicitationRequest: McpElicitationRequest;\n\
                 projectEntry: ProjectMcpServerEntry;\n\
               }};\n\
               agentSessions: {{\n\
                 settings: AgentSessionGlobalSettings;\n\
                 summary: ManagedSessionSummary;\n\
                 reviewDiff: SessionReviewDiff;\n\
                 integrationResult: SessionIntegrationResult;\n\
                 worktreeDeletion: WorktreeDeletionReport;\n\
                 hubEvent: AgentSessionHubEvent;\n\
               }};\n\
               contextEngine: {{\n\
                 mentionItem: ContextItem;\n\
                 mentionCandidate: MentionCandidate;\n\
                 rulesReport: ResolvedRulesReport;\n\
                 semanticStatus: SemanticIndexStatus;\n\
                 hybridSearch: HybridSearchResult;\n\
                 memoryNote: ProjectMemoryNote;\n\
                 chatSummary: PersistedChatSessionSummary;\n\
                 resolveMentionRequest: ResolveMentionRequest;\n\
               }};\n\
               nextEditGitAi: {{\n\
                 enclosingBlock: EnclosingBlockRange;\n\
                 recentEdit: RecentEditEntry;\n\
                 inlineStatus: InlineCompletionStatusDto;\n\
                 nextEditRequest: NextEditRequest;\n\
                 nextEditResponse: NextEditResponse;\n\
                 inlineEditStreamEvent: InlineEditStreamEvent;\n\
                 commitMessage: GitCommitMessageResult;\n\
                 prDescription: GitPrDescriptionResult;\n\
                 explainChanges: GitExplainChangesResult;\n\
                 mergeSuggestion: GitMergeSuggestionResult;\n\
                 branchReview: GitBranchReviewResult;\n\
                 terminalFix: TerminalErrorFixResult;\n\
               }};\n\
               languagePacksLsp: {{ languagePackStatus: LanguagePackStatus; languagePackSuggestion: LanguagePackSuggestion; lspRegistryStatus: LspRegistryServerStatus; customServersSnapshot: CustomLspServersSnapshot; }};\n\
               releaseTrust: {{ statusSnapshot: ReleaseStatusSnapshot; checkOutcome: UpdateCheckOutcome; stageResult: UpdateStageResult; installRequest: UpdateInstallRequest; installOutcome: UpdateInstallOutcome; crashSummary: CrashReportSummary; crashPreview: CrashReportPreview; crashExport: CrashReportExportResult; crashSubmit: CrashReportSubmitResult; }};\n\
               polyglotTests: {{ runners: TestRunnerDescriptor[]; structuredReport: StructuredTestRunReport; }};\n\
               remoteWorkspace: {{ remoteConnectionStatus: RemoteConnectionStatusDto; remoteBootstrapReport: RemoteBootstrapReport; remoteReconnectResult: RemoteReconnectResult; wslDistro: WslDistroInfo; }};\n\
               extensionPlatform: {{ extensionHostSnapshot: ExtensionHostSnapshot; vsixCompatibilityReport: VsixCompatibilityReport; staticRegistryIndex: StaticRegistryIndex; }};\n\
               collabV2: {{ networkInterface: NetworkInterfaceInfo; sharedFile: CollabSharedFileInfo; sharedTerminal: CollabSharedTerminalInfo; sharedAgent: CollabSharedAgentSession; guestJoinResult: CollabGuestJoinResult; }}; syncOnboarding: {{ syncConfig: SettingsSyncConfig; syncRunOutcome: SyncRunOutcome; onboardingState: OnboardingStateDto; onboardingPreview: OnboardingImportPreview; }};\n\
               requests: {{ launchConfiguration: LaunchConfiguration; breakpoint: BreakpointSpec; spawnShell: SpawnShellRequest; testRun: TestRunRequest; containerRun: ContainerRunRequest; workspaceSearch: WorkspaceSearchOptions; createGist: CreateGistRequest; thinkingConfig: ThinkingConfig; acpStartSession: AcpStartSessionRequest; createAgentSession: CreateAgentSessionRequest; }};\n\
             }}\n\n\
             export const RUST_IPC_CONTRACT_FIXTURES: RustIpcContractFixtures = {pretty};\n"
        );
        if let Some(parent) = fixtures_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("mkdir {}: {err}", fixtures_path.display()))?;
        }
        fs::write(&fixtures_path, ts_fixtures)
            .map_err(|err| format!("Failed to write {}: {err}", fixtures_path.display()))?;
    }

    eprintln!(
        "Exported {} Rust IPC TypeScript types + {} command names.",
        decls.len(),
        APP_COMMANDS.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("export_ipc_types error: {err}");
            ExitCode::FAILURE
        }
    }
}
