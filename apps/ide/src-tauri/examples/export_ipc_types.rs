#![recursion_limit = "256"]
//! Rust -> TypeScript IPC contract generator (`export_ipc_types`).

use dev_commander_ide_lib::ipc_dtos::{
    BufferSummaryDto, build_release_ipc_fixture, collab_ipc_golden_fixtures,
    collab_ipc_ts_declarations, extension_ipc_golden_fixtures, extension_ipc_ts_declarations,
    notebook_ipc_ts_declarations, remote_ipc_golden_fixtures, remote_ipc_ts_declarations,
    sync_onboarding_ipc_golden_fixtures, sync_onboarding_ipc_ts_declarations,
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

mod ipc_export_agent_context;
mod ipc_export_ai;
mod ipc_export_core;
mod ipc_export_devtools;
mod ipc_export_editor;
mod ipc_export_git;
mod ipc_export_remote_collab;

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

    ipc_export_core::register_types(&mut c);
    ipc_export_editor::register_types(&mut c);
    ipc_export_git::register_types(&mut c);
    ipc_export_ai::register_types(&mut c);
    ipc_export_agent_context::register_types(&mut c);
    ipc_export_devtools::register_types(&mut c);
    ipc_export_remote_collab::register_types(&mut c);

    if let Some(err) = c.collision_error {
        return Err(err);
    }

    let mut out: BTreeMap<String, String> = c.decls.into_iter().map(|(k, (_, v))| (k, v)).collect();
    out.extend(remote_ipc_ts_declarations());
    out.extend(extension_ipc_ts_declarations());
    out.extend(collab_ipc_ts_declarations());
    out.extend(sync_onboarding_ipc_ts_declarations());
    out.extend(notebook_ipc_ts_declarations());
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

fn editor_fixtures() -> Result<Value, String> {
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
    Ok(json!({
        "bufferSummary": ser(&buffer_summary)?,
        "viewportFrame": ser(&viewport_frame)?,
        "derivedEvent": ser(&derived_event)?,
        "textContextLimits": ser(&text_context_limits)?,
        "textContext": ser(&text_context)?,
        "compare": ipc_export_editor::compare_fixtures()?,
        "stickyLines": ser(&sticky_lines)?,
        "tagDepths": ser(&tag_depths)?,
        "vimKeyResponse": ser(&dc_editor_core::VimKeyResponse {
            frame: viewport_frame,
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
    }))
}

fn build_contract_fixtures() -> Result<Value, String> {
    let (workspace, workspace_search, workspace_packages) = ipc_export_core::workspace_fixtures()?;
    Ok(json!({
        "ideBackend": ipc_export_core::ide_backend_fixtures()?,
        "editor": editor_fixtures()?,
        "diff": ipc_export_core::diff_fixtures()?,
        "git": ipc_export_core::git_status_fixtures()?,
        "gitHosting": ipc_export_git::hosting_fixtures()?,
        "shell": ipc_export_core::shell_fixtures()?,
        "workspace": workspace,
        "workspaceSearch": workspace_search,
        "workspacePackages": workspace_packages,
        "docker": ipc_export_core::docker_fixtures()?,
        "lsp": ipc_export_core::lsp_fixtures()?,
        "database": ipc_export_core::database_fixtures()?,
        "ai": ipc_export_ai::ai_fixtures()?,
        "aiAgent": ipc_export_ai::ai_agent_fixtures()?,
        "debug": ipc_export_devtools::debug_fixtures()?,
        "test": ipc_export_devtools::test_fixtures()?,
        "httpClient": ipc_export_devtools::http_client_fixtures()?,
        "extensions": ipc_export_devtools::extensions_fixtures()?,
        "securityCenter": ipc_export_core::security_center_fixtures()?,
        "codeAnalysis": ipc_export_devtools::code_analysis_fixtures()?,
        "architecture": ipc_export_devtools::architecture_fixtures()?,
        "productivity": ipc_export_core::productivity_fixtures()?,
        "workbenchServices": ipc_export_core::workbench_services_fixtures()?,
        "webStudio": ipc_export_devtools::web_studio_fixtures()?,
        "profiler": ipc_export_devtools::profiler_fixtures()?,
        "marketplace": ipc_export_devtools::marketplace_fixtures()?,
        "remoteK8s": ipc_export_remote_collab::remote_k8s_fixtures()?,
        "collab": ipc_export_remote_collab::collab_fixtures()?,
        "acp": ipc_export_ai::acp_fixtures()?,
        "mcp": ipc_export_ai::mcp_fixtures()?,
        "agentSessions": ipc_export_agent_context::agent_sessions_fixtures()?,
        "contextEngine": ipc_export_agent_context::context_engine_fixtures()?,
        "nextEditGitAi": ipc_export_agent_context::next_edit_git_ai_fixtures()?,
        "languagePacksLsp": ipc_export_devtools::language_packs_lsp_fixtures()?,
        "releaseTrust": build_release_ipc_fixture(),
        "polyglotTests": build_prompt025_test_fixtures()?,
        "remoteWorkspace": remote_ipc_golden_fixtures(),
        "extensionPlatform": extension_ipc_golden_fixtures(),
        "collabV2": collab_ipc_golden_fixtures(),
        "syncOnboarding": sync_onboarding_ipc_golden_fixtures(),
        "requests": ipc_export_devtools::requests_fixtures()?,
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
               WorktreeDeletionReport, StructuredTestRunReport, TestRunnerDescriptor, ExtensionHostSnapshot, StaticRegistryIndex, VsixCompatibilityReport, SettingsSyncConfig, SyncRunOutcome, OnboardingStateDto, OnboardingImportPreview, VcsAccount, RemoteRepositoryPage, HostingPullRequestContext, HostingCreatedPullRequest,\n\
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
               gitHosting: {{ account: VcsAccount; repoPage: RemoteRepositoryPage; prContext: HostingPullRequestContext; createdPr: HostingCreatedPullRequest }};\n\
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
