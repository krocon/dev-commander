//! Live Tauri 2 IPC commands for streaming LLM providers, real MCP JSON-RPC 2.0 runtime,
//! autonomous multi-step AI Agent, Code Review, Doc Gen, Terminal AI, and Codebase Q&A.

use crate::commands::{BackendState, app_config_dir};
use crate::editor_commands::{lsp_language_id_for, sync_session_mutations_to_lsp};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_ai::{
    AgentApprovalPolicy, AgentBudgetConfig, AgentBudgetDecision, AgentCheckpoint, AgentEvent,
    AgentLoopV2Context, AgentLoopV2Request, AgentMode, AgentPlanDecision, AgentPlanStep,
    AgentRollbackResult, AgentSessionEngine, AgentSessionStore, AgentSessionSummary, AgentToolHost,
    AiChangeSet, AiCodeReviewFinding, AiHttpTransport, AiIgnoreRules, AiProviderKind,
    AiStreamChunk, AiStreamResult, AiWorkflow, ApiProviderConfig, AsyncBudgetApprover,
    AsyncPlanApprover, AsyncToolApprover, CachedSecretStore, CancellationHandle, ChatMessage,
    ClaudeLoginMode, CliAgentKind, CliAuthStatus, CodebaseQaAnswer, ContextBundle,
    DEFAULT_GIT_DIFF_MAX_TOKENS, DiscoveredModelsResult, GitBranchReviewResult,
    GitCommitMessageResult, GitExplainChangesResult, GitMergeSuggestionResult,
    GitPrDescriptionResult, HostFileEdit, HostFuture, InlineCodeResult,
    InlineCompletionCoordinator, InlineCompletionMode, InlineCompletionRecentEdit,
    InlineCompletionRequest, InlineCompletionResponse, InlineCompletionStatusDto,
    InlineEditScopeMode, InlineEditStreamEvent, InlineEditTurn, LiveAgentSessionResult,
    LocalFimModelInfo, McpClientManager, McpResourceContent, McpResourceInfo, McpServerStatus,
    McpToolCallResult, McpToolInfo, ModelDiscoveryCache, NextEditCoordinator, NextEditHistoryEntry,
    NextEditMode, NextEditRequest, NextEditResponse, OsKeyringStore, PersistedAgentSession,
    ProviderCredentialStatus, SandboxStatus, SecretStore, SecretStoreMcpAdapter,
    TerminalAiSuggestion, TerminalErrorFixResult, ThinkingConfig, answer_codebase_question_live,
    check_claude_auth_status, collect_index_signatures_for_completion, detect_local_fim_models,
    detect_sandbox_status, evaluate_inline_completion_status, explain_and_fix_terminal_output_live,
    explain_git_changes_live, extract_imports_from_source, generate_commit_message_live,
    generate_doc_comment_live, generate_pr_description_live, load_api_providers, load_mcp_servers,
    provider_credential_statuses_with_store, resolve_provider_api_key_with_store,
    review_git_branch_diff_live, run_agent_loop_v2, run_claude_auth_login, run_claude_auth_logout,
    save_api_providers, stream_inline_edit_live, suggest_merge_conflict_resolution_live,
    suggest_terminal_command_live, unsupported_workflow_error,
};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use dc_editor_core::EditorSession;
use dc_git::GitRepo;
use dc_lsp::{
    LocationQueryKind, LspDocumentChangeStep, LspOrchestrator, LspPosition,
    apply_editor_text_edits, effective_ordered_steps, file_uri_to_path, path_to_file_uri,
};
use dc_test::{
    TestFramework, TestRunEvent, TestRunRequest, TestRunScope, TestStatus,
    discover_workspace_tests, run_tests_streaming,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

pub(crate) struct ActiveAgentControl {
    pub(crate) cancel: CancellationHandle,
    pub(crate) pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub(crate) pending_plan: Arc<AsyncMutex<Option<oneshot::Sender<AgentPlanDecision>>>>,
    pub(crate) pending_budget: Arc<AsyncMutex<Option<oneshot::Sender<AgentBudgetDecision>>>>,
}

/// Shared native AI, Agent, and MCP runtime owned by [`BackendState`].
pub struct AiRuntimeRegistry {
    pub transport: AiHttpTransport,
    pub mcp_manager: Arc<McpClientManager>,
    pub secret_store: Arc<CachedSecretStore<OsKeyringStore>>,
    pub inline_completion: Arc<InlineCompletionCoordinator>,
    pub next_edit: Arc<NextEditCoordinator>,
    pub model_discovery: Arc<ModelDiscoveryCache>,
    active_streams: AsyncMutex<HashMap<String, CancellationHandle>>,
    pub(crate) active_agents: Arc<AsyncMutex<HashMap<String, ActiveAgentControl>>>,
    active_claude_login: AsyncMutex<Option<CancellationHandle>>,
    cached_claude_auth: AsyncMutex<Option<CliAuthStatus>>,
    agent_engines: Arc<StdMutex<HashMap<String, AgentSessionEngine>>>,
}

impl Default for AiRuntimeRegistry {
    fn default() -> Self {
        let secret_store = Arc::new(CachedSecretStore::new(OsKeyringStore));
        let mcp_secret_adapter = Arc::new(SecretStoreMcpAdapter::new(Arc::clone(&secret_store)));
        Self {
            transport: AiHttpTransport::default(),
            mcp_manager: Arc::new(McpClientManager::with_secret_store(mcp_secret_adapter)),
            secret_store,
            inline_completion: Arc::new(InlineCompletionCoordinator::default()),
            next_edit: Arc::new(NextEditCoordinator::default()),
            model_discovery: Arc::new(ModelDiscoveryCache::default()),
            active_streams: AsyncMutex::new(HashMap::new()),
            active_agents: Arc::new(AsyncMutex::new(HashMap::new())),
            active_claude_login: AsyncMutex::new(None),
            cached_claude_auth: AsyncMutex::new(None),
            agent_engines: Arc::new(StdMutex::new(HashMap::new())),
        }
    }
}

pub(crate) fn history_dir_for_workspace(config_dir: &Path) -> PathBuf {
    config_dir.join("local-history")
}

pub(crate) fn agent_sessions_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("agent-sessions")
}

fn current_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn paths_match_host(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return ca == cb;
    }
    false
}

/// Real IDE subsystem host bridging `dc-ai` Agent-Loop v2 tools to live LSP (`dc-lsp`),
/// native test runner (`dc-test`), and Git (`dc-git`) inside `apps/ide/src-tauri`.
pub(crate) struct IdeAgentToolHost {
    lsp: Arc<LspOrchestrator>,
    editors: Arc<StdMutex<HashMap<String, EditorSession>>>,
}

impl IdeAgentToolHost {
    pub(crate) fn from_state(state: &BackendState) -> Self {
        Self {
            lsp: Arc::clone(&state.lsp),
            editors: Arc::clone(&state.editors),
        }
    }

    fn sync_abs_path_to_lsp(&self, abs_path: &Path) -> (String, Option<&'static str>) {
        let uri = path_to_file_uri(abs_path);
        let mut detected_lang: Option<&'static str> = None;

        if let Ok(mut guard) = self.editors.lock() {
            for session in guard.values_mut() {
                if session
                    .document()
                    .path()
                    .is_some_and(|p| paths_match_host(p, abs_path))
                {
                    let lang = lsp_language_id_for(session.language(), Some(abs_path));
                    detected_lang = Some(lang);
                    sync_session_mutations_to_lsp(session, &self.lsp);
                    if self.lsp.ropes().get_open(&uri).is_none() {
                        let _ = self.lsp.sync_open_document(
                            &uri,
                            lang,
                            session.document().rope().clone(),
                        );
                    }
                    break;
                }
            }
        }

        self.lsp.ensure_document_synced(&uri, detected_lang);
        (uri, detected_lang)
    }

    fn rel_display_path(workspace_root: &Path, target: &Path) -> String {
        let root_canon =
            std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let target_canon = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
        target_canon
            .strip_prefix(&root_canon)
            .unwrap_or(&target_canon)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

fn parse_test_framework_hint(raw: &str) -> Option<TestFramework> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "vitest" => Some(TestFramework::Vitest),
        "jest" => Some(TestFramework::Jest),
        "playwright" => Some(TestFramework::Playwright),
        "node" | "node-test" => Some(TestFramework::Node),
        "cargo" | "rust" => Some(TestFramework::Cargo),
        "nextest" => Some(TestFramework::Nextest),
        _ => None,
    }
}

impl AgentToolHost for IdeAgentToolHost {
    fn get_diagnostics<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut diagnostics =
                if let Some(rel) = rel_path.map(str::trim).filter(|s| !s.is_empty()) {
                    let confined = resolve_confined_path(workspace_root, Path::new(rel))
                        .map_err(|e| e.message)?;
                    let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
                    let mut diags = self.lsp.diagnostics_for_uri(&uri);
                    if diags.is_empty()
                        && let Ok(pulled) = self.lsp.pull_document_diagnostics(&uri, lang).await
                    {
                        diags = pulled.diagnostics;
                    }
                    diags
                } else {
                    let root_canon = std::fs::canonicalize(workspace_root)
                        .unwrap_or_else(|_| workspace_root.to_path_buf());
                    self.lsp
                        .all_diagnostics()
                        .into_iter()
                        .filter(|d| {
                            file_uri_to_path(&d.uri).is_some_and(|p| {
                                let canon = std::fs::canonicalize(&p).unwrap_or(p);
                                canon.starts_with(&root_canon)
                            })
                        })
                        .collect()
                };

            if diagnostics.is_empty() {
                return Ok("No LSP diagnostics reported.".to_string());
            }

            diagnostics.sort_by(|a, b| {
                a.uri
                    .cmp(&b.uri)
                    .then_with(|| a.range.start.line.cmp(&b.range.start.line))
                    .then_with(|| a.range.start.column.cmp(&b.range.start.column))
            });

            let mut lines = Vec::new();
            for d in diagnostics.iter().take(200) {
                let path_str = file_uri_to_path(&d.uri)
                    .map(|p| Self::rel_display_path(workspace_root, &p))
                    .unwrap_or_else(|| d.uri.clone());
                let code = d
                    .code
                    .as_deref()
                    .map(|c| format!(" ({c})"))
                    .unwrap_or_default();
                let source = d
                    .source
                    .as_deref()
                    .map(|s| format!("[{s}] "))
                    .unwrap_or_default();
                lines.push(format!(
                    "{}:{}:{} [{:?}]{} {}{}",
                    path_str,
                    d.range.start.line,
                    d.range.start.column,
                    d.severity,
                    code,
                    source,
                    d.message.replace('\n', " ")
                ));
            }
            if diagnostics.len() > 200 {
                lines.push(format!("... ({} total diagnostics)", diagnostics.len()));
            }
            Ok(lines.join("\n"))
        })
    }

    fn find_references<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
        include_declaration: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let confined = resolve_confined_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let locations = self
                .lsp
                .merged_locations(
                    &uri,
                    lang,
                    LocationQueryKind::References {
                        include_declaration,
                    },
                    LspPosition {
                        line: line.max(1),
                        column: column.max(1),
                    },
                )
                .await
                .map_err(|e| e.message)?;

            if locations.is_empty() {
                return Ok("No references found.".to_string());
            }
            let lines: Vec<String> = locations
                .iter()
                .take(200)
                .map(|loc| {
                    let display = file_uri_to_path(&loc.uri)
                        .map(|p| Self::rel_display_path(workspace_root, &p))
                        .unwrap_or_else(|| loc.uri.clone());
                    format!(
                        "{}:{}:{}",
                        display, loc.range.start.line, loc.range.start.column
                    )
                })
                .collect();
            Ok(lines.join("\n"))
        })
    }

    fn go_to_definition<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let confined = resolve_confined_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let locations = self
                .lsp
                .merged_locations(
                    &uri,
                    lang,
                    LocationQueryKind::Definition,
                    LspPosition {
                        line: line.max(1),
                        column: column.max(1),
                    },
                )
                .await
                .map_err(|e| e.message)?;

            if locations.is_empty() {
                return Ok("No definition found.".to_string());
            }
            let lines: Vec<String> = locations
                .iter()
                .take(100)
                .map(|loc| {
                    let display = file_uri_to_path(&loc.uri)
                        .map(|p| Self::rel_display_path(workspace_root, &p))
                        .unwrap_or_else(|| loc.uri.clone());
                    format!(
                        "{}:{}:{}",
                        display, loc.range.start.line, loc.range.start.column
                    )
                })
                .collect();
            Ok(lines.join("\n"))
        })
    }

    fn rename_symbol<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
        new_name: &'a str,
    ) -> HostFuture<'a, Result<Vec<HostFileEdit>, String>> {
        Box::pin(async move {
            let confined = resolve_confined_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let Some(ws_edit) = self
                .lsp
                .rename(
                    &uri,
                    lang,
                    LspPosition {
                        line: line.max(1),
                        column: column.max(1),
                    },
                    new_name,
                )
                .await
                .map_err(|e| e.message)?
            else {
                return Ok(Vec::new());
            };

            let steps = effective_ordered_steps(&ws_edit);
            let mut per_file: BTreeMap<String, (String, String)> = BTreeMap::new();
            for step in steps {
                if let LspDocumentChangeStep::TextEdits {
                    uri: edit_uri,
                    edits,
                } = step
                {
                    let Some(target) = file_uri_to_path(&edit_uri) else {
                        continue;
                    };
                    let confined_target =
                        resolve_confined_path(workspace_root, &target).map_err(|e| e.message)?;
                    let rel_key = Self::rel_display_path(workspace_root, &confined_target);
                    let (original, current) = if let Some((orig, cur)) = per_file.get(&rel_key) {
                        (orig.clone(), cur.clone())
                    } else {
                        let initial = self
                            .lsp
                            .ropes()
                            .get_open(&edit_uri)
                            .map(|r| r.to_string())
                            .or_else(|| std::fs::read_to_string(&confined_target).ok())
                            .unwrap_or_default();
                        (initial.clone(), initial)
                    };
                    let updated = apply_editor_text_edits(&current, &edits);
                    per_file.insert(rel_key, (original, updated));
                }
            }

            let out = per_file
                .into_iter()
                .filter(|(_, (orig, proposed))| orig != proposed)
                .map(
                    |(file_path, (original_content, proposed_content))| HostFileEdit {
                        file_path,
                        original_content,
                        proposed_content,
                    },
                )
                .collect();
            Ok(out)
        })
    }

    fn run_tests<'a>(
        &'a self,
        workspace_root: &'a Path,
        filter: Option<&'a str>,
        file_path: Option<&'a str>,
        framework: Option<&'a str>,
        cancel: &'a CancellationHandle,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let ws_owned = workspace_root.to_path_buf();
            let chosen_framework = if let Some(hint) = framework.and_then(parse_test_framework_hint)
            {
                hint
            } else {
                let ws_for_disc = ws_owned.clone();
                let discovery =
                    tokio::task::spawn_blocking(move || discover_workspace_tests(&ws_for_disc))
                        .await
                        .map_err(|e| format!("Test discovery join error: {e}"))?
                        .map_err(|e| e.message)?;
                discovery
                    .frameworks
                    .first()
                    .map(|f| f.framework)
                    .ok_or_else(|| {
                        "No supported test framework (Vitest, Jest, Playwright, Node, Cargo, Nextest) detected in workspace."
                            .to_string()
                    })?
            };

            let target_files = if let Some(fp) = file_path.map(str::trim).filter(|s| !s.is_empty())
            {
                let confined =
                    resolve_confined_path(workspace_root, Path::new(fp)).map_err(|e| e.message)?;
                vec![Self::rel_display_path(workspace_root, &confined)]
            } else {
                Vec::new()
            };

            let scope = if !target_files.is_empty() {
                TestRunScope::File
            } else if filter.map(str::trim).is_some_and(|s| !s.is_empty()) {
                TestRunScope::SingleTest
            } else {
                TestRunScope::All
            };

            let request = TestRunRequest {
                run_id: format!("agent-test-{}", current_epoch_ms()),
                workspace_root: workspace_root.to_string_lossy().into_owned(),
                framework: chosen_framework,
                scope,
                target_files,
                test_name_pattern: filter
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                test_ids: Vec::new(),
                collect_coverage: false,
                watch: false,
                extra_args: Vec::new(),
            };

            let atomic_cancel = Arc::new(AtomicBool::new(cancel.is_cancelled()));
            let bridge_flag = Arc::clone(&atomic_cancel);
            let bridge_handle = cancel.clone();
            let cancel_bridge = tokio::spawn(async move {
                bridge_handle.cancelled().await;
                bridge_flag.store(true, Ordering::Relaxed);
            });

            let mut failures = Vec::new();
            let mut output_tail = Vec::new();
            let run_res =
                run_tests_streaming(&request, Arc::clone(&atomic_cancel), |ev| match ev {
                    TestRunEvent::TestFinished {
                        full_name,
                        status,
                        failure,
                        ..
                    } => {
                        if matches!(status, TestStatus::Failed | TestStatus::Error) {
                            let msg = failure
                                .map(|f| f.message)
                                .unwrap_or_else(|| "failed".to_string());
                            failures.push(format!("FAIL {full_name}: {msg}"));
                        }
                    }
                    TestRunEvent::Output { line, .. } => {
                        if output_tail.len() >= 120 {
                            output_tail.remove(0);
                        }
                        output_tail.push(line);
                    }
                    _ => {}
                })
                .await;

            cancel_bridge.abort();
            let summary = run_res.map_err(|e| e.message)?;

            let mut report = format!(
                "Test run ({:?}): total={}, passed={}, failed={}, skipped={}, errors={}, duration={}ms, cancelled={}",
                chosen_framework,
                summary.total,
                summary.passed,
                summary.failed,
                summary.skipped,
                summary.errors,
                summary.duration_ms,
                summary.cancelled
            );
            if !failures.is_empty() {
                report.push_str("\n\nFailures:\n");
                report.push_str(&failures.join("\n"));
            }
            if !output_tail.is_empty() {
                report.push_str("\n\nOutput:\n");
                report.push_str(&output_tail.join("\n"));
            }
            Ok(report)
        })
    }

    fn git_status<'a>(
        &'a self,
        workspace_root: &'a Path,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let ws = workspace_root.to_path_buf();
            tokio::task::spawn_blocking(move || {
                let status = GitRepo::new(ws).status().map_err(|e| e.message)?;
                let branch = status.branch.as_deref().unwrap_or("(detached)");
                let mut lines = vec![format!(
                    "Branch: {branch} (ahead {}, behind {}, conflicts={})",
                    status.ahead, status.behind, status.has_conflicts
                )];
                if status.files.is_empty() {
                    lines.push("Working tree clean.".to_string());
                } else {
                    for f in status.files.iter().take(200) {
                        lines.push(format!(
                            "{:?} [staged={}, unstaged={}] {}",
                            f.status, f.staged, f.unstaged, f.path
                        ));
                    }
                }
                Ok(lines.join("\n"))
            })
            .await
            .map_err(|e| format!("git_status task join error: {e}"))?
        })
    }

    fn git_diff<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: Option<&'a str>,
        staged: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let ws = workspace_root.to_path_buf();
            let confined_rel = if let Some(rp) = rel_path.map(str::trim).filter(|s| !s.is_empty()) {
                let confined =
                    resolve_confined_path(workspace_root, Path::new(rp)).map_err(|e| e.message)?;
                Some(Self::rel_display_path(workspace_root, &confined))
            } else {
                None
            };
            tokio::task::spawn_blocking(move || {
                let mut args: Vec<String> = vec!["diff".to_string()];
                if staged {
                    args.push("--cached".to_string());
                }
                if let Some(rel) = confined_rel {
                    args.push("--".to_string());
                    args.push(rel);
                }
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let mut cmd = std::process::Command::new("git");
                dc_git::apply_hardened_git_args(&mut cmd, &arg_refs);
                let out = cmd
                    .current_dir(&ws)
                    .env("LC_ALL", "C")
                    .env("GIT_TERMINAL_PROMPT", "0")
                    .output()
                    .map_err(|e| format!("Failed to invoke git diff: {e}"))?;
                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(format!("git diff failed: {}", stderr.trim()));
                }
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                if text.trim().is_empty() {
                    Ok("No diff output.".to_string())
                } else {
                    Ok(text)
                }
            })
            .await
            .map_err(|e| format!("git_diff task join error: {e}"))?
        })
    }
}

pub(crate) fn resolve_provider_and_key(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: AiWorkflow,
    secret_store: &dyn SecretStore,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    let providers = load_api_providers(config_dir)?;
    let chosen = if let Some(pid) = provider_id.map(str::trim).filter(|s| !s.is_empty()) {
        providers
            .iter()
            .find(|p| p.id == pid)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {pid}"),
                )
            })?
    } else {
        providers
            .iter()
            .find(|p| {
                p.enabled
                    && p.kind.supports_workflow(workflow)
                    && p.kind.capabilities().supports_http_chat
                    && p.kind != AiProviderKind::LocalOpenAi
                    && resolve_provider_api_key_with_store(p, secret_store).is_some()
            })
            .or_else(|| {
                providers.iter().find(|p| {
                    p.enabled
                        && p.kind.supports_workflow(workflow)
                        && p.kind == AiProviderKind::LocalOpenAi
                })
            })
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "No compatible AI provider configured. Save an API key in Keychain, set ANTHROPIC_API_KEY / OPENAI_API_KEY / GEMINI_API_KEY, or enable Local Ollama.",
                )
            })?
    };

    chosen.validate()?;
    if !chosen.kind.supports_workflow(workflow) {
        return Err(unsupported_workflow_error(&chosen, workflow));
    }
    if chosen.kind.capabilities().is_cli {
        return Ok((chosen, None));
    }
    let key = resolve_provider_api_key_with_store(&chosen, secret_store).map(|(k, _)| k);
    if chosen.kind != AiProviderKind::LocalOpenAi && key.is_none() {
        let env_hint = chosen.api_key_env_var.as_deref().unwrap_or("API_KEY");
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "No API key found for {} ({}). Save a key in OS Keychain, set environment variable {}, or switch to Claude Code (CLI / Login) / Local Ollama.",
                chosen.label, chosen.model, env_hint
            ),
        ));
    }
    Ok((chosen, key))
}

fn resolve_provider_for_discovery(
    config_dir: &Path,
    provider_id: &str,
    secret_store: &dyn SecretStore,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    let providers = load_api_providers(config_dir)?;
    let chosen = providers
        .into_iter()
        .find(|p| p.id == provider_id.trim())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Configured AI provider not found: {provider_id}"),
            )
        })?;
    chosen.validate()?;
    let key = if chosen.kind.capabilities().is_cli {
        None
    } else {
        resolve_provider_api_key_with_store(&chosen, secret_store).map(|(k, _)| k)
    };
    Ok((chosen, key))
}

async fn get_or_refresh_claude_auth(state: &BackendState, force_refresh: bool) -> CliAuthStatus {
    let registry = &state.ai_registry;
    if !force_refresh {
        if let Some(cached) = registry.cached_claude_auth.lock().await.clone() {
            return cached;
        }
        if require_trusted_workspace_or_active(None, state).is_err() {
            return CliAuthStatus {
                agent: CliAgentKind::ClaudeCode,
                installed: false,
                logged_in: false,
                auth_method: None,
                account_label: None,
                subscription: None,
                detail: Some("Workspace restricted; Claude CLI probe skipped".to_string()),
            };
        }
    }
    let fresh = check_claude_auth_status().await;
    *registry.cached_claude_auth.lock().await = Some(fresh.clone());
    fresh
}

fn parse_approval_policy(raw: &str) -> AgentApprovalPolicy {
    match raw.trim() {
        "allowlist" | "autoSafeAskCommands" | "autoApproveSafeAskCommands" => {
            AgentApprovalPolicy::Allowlist
        }
        "auto" | "supervisedWorkspace" | "supervisedWorkspaceOnly" => AgentApprovalPolicy::Auto,
        _ => AgentApprovalPolicy::Ask,
    }
}

#[tauri::command]
pub async fn ai_sandbox_status() -> DcResult<SandboxStatus> {
    tokio::task::spawn_blocking(detect_sandbox_status)
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))
}

fn load_workspace_ignore(workspace_root: Option<&str>) -> Option<AiIgnoreRules> {
    let root = workspace_root.map(str::trim).filter(|s| !s.is_empty())?;
    AiIgnoreRules::load_from_workspace(Path::new(root)).ok()
}

fn collect_git_diff_for_scope(workspace_root: &Path, scope: &str) -> String {
    let args: &[&str] = match scope {
        "branchVsBase" | "openPr" => &["diff", "HEAD~1..HEAD"],
        _ => &["diff", "HEAD"],
    };
    let mut cmd = std::process::Command::new("git");
    dc_git::apply_hardened_git_args(&mut cmd, args);
    let output = cmd
        .current_dir(workspace_root)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output();
    match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------
// Direct LLM Provider Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_list_providers(
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        Ok(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_save_providers(
    providers: Vec<ApiProviderConfig>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        save_api_providers(&dir, &providers)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_set_provider_api_key(
    provider_id: String,
    api_key: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {provider_id}"),
                )
            })?;
        let account = target
            .api_key_env_var
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Provider '{}' does not use an API key", target.label),
                )
            })?;
        secret_store.set_secret(account, &api_key)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_delete_provider_api_key(
    provider_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {provider_id}"),
                )
            })?;
        let account = target
            .api_key_env_var
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Provider '{}' does not use an API key", target.label),
                )
            })?;
        let _ = secret_store.delete_secret(account)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_claude_auth_status(state: State<'_, BackendState>) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    Ok(get_or_refresh_claude_auth(&state, true).await)
}

#[tauri::command]
pub async fn ai_claude_auth_login(
    mode: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    let cancel = CancellationHandle::new();
    {
        let mut active = state.ai_registry.active_claude_login.lock().await;
        if let Some(prev) = active.replace(cancel.clone()) {
            prev.cancel();
        }
    }

    let login_mode = ClaudeLoginMode::parse_optional(mode.as_deref());
    let result = run_claude_auth_login(login_mode, &cancel).await;

    {
        let mut active = state.ai_registry.active_claude_login.lock().await;
        *active = None;
    }

    if let Ok(ref status) = result {
        *state.ai_registry.cached_claude_auth.lock().await = Some(status.clone());
    }
    result
}

#[tauri::command]
pub async fn ai_claude_auth_cancel(state: State<'_, BackendState>) -> DcResult<bool> {
    let mut active = state.ai_registry.active_claude_login.lock().await;
    if let Some(handle) = active.take() {
        handle.cancel();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_claude_auth_logout(state: State<'_, BackendState>) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    let status = run_claude_auth_logout().await?;
    *state.ai_registry.cached_claude_auth.lock().await = Some(status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn ai_discover_models(
    provider_id: String,
    force_refresh: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<DiscoveredModelsResult> {
    require_trusted_workspace_or_active(None, &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_for_discovery(&dir, &provider_id, secret_store.as_ref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    Ok(state
        .ai_registry
        .model_discovery
        .discover(
            &provider_cfg,
            api_key.as_deref(),
            &state.ai_registry.transport,
            force_refresh.unwrap_or(false),
        )
        .await)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_stream_chat(
    stream_id: String,
    provider_id: String,
    model: String,
    messages: Vec<ChatMessage>,
    context: ContextBundle,
    workspace_root: Option<String>,
    system_prompt: Option<String>,
    thinking: Option<ThinkingConfig>,
    enable_read_tools: Option<bool>,
    on_chunk: Channel<AiStreamChunk>,
    state: State<'_, BackendState>,
) -> DcResult<AiStreamResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let dir_clone = dir.clone();
    let ws_clone = workspace_root.clone();
    let (provider_cfg, api_key, ignore_rules, index_db, user_rules, embed_cfg, embed_api_key) =
        tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &dir_clone,
                Some(&pid_clone),
                AiWorkflow::Chat,
                secret_store.as_ref(),
            )?;
            let ignore_rules = load_workspace_ignore(ws_clone.as_deref());
            let ws_path_opt = ws_clone
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let index_db = ws_path_opt
                .as_deref()
                .map(|ws| crate::indexer_arch_commands::workspace_index_db_path(&dir_clone, ws));
            let trusted = ws_path_opt
                .as_deref()
                .is_some_and(crate::trust::is_workspace_trusted);
            let (embed_cfg, embed_api_key) =
                crate::context_commands::load_effective_embedding_runtime_sync(
                    &dir_clone,
                    trusted,
                    secret_store.as_ref(),
                );
            let user_rules = dc_ai::load_user_rules(&dir_clone).unwrap_or_default();
            Ok::<_, DcError>((
                provider_cfg,
                api_key,
                ignore_rules,
                index_db,
                user_rules,
                embed_cfg,
                embed_api_key,
            ))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    let cancel = CancellationHandle::new();

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .insert(stream_id.clone(), cancel.clone());

    let result = dc_ai::run_streaming_chat_with_context_options(
        &provider_cfg,
        &model,
        api_key.as_deref(),
        messages,
        context,
        system_prompt.as_deref(),
        thinking,
        enable_read_tools.unwrap_or(true),
        workspace_root.as_deref().map(Path::new),
        index_db.as_deref(),
        ignore_rules.as_ref(),
        &user_rules,
        Some(&embed_cfg),
        embed_api_key.as_deref(),
        &state.ai_registry.transport,
        &cancel,
        |chunk| {
            let _ = on_chunk.send(chunk);
        },
    )
    .await;

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .remove(&stream_id);
    result
}

#[tauri::command]
pub async fn ai_cancel_stream(stream_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    if let Some(handle) = state
        .ai_registry
        .active_streams
        .lock()
        .await
        .get(&stream_id)
    {
        handle.cancel();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_generate_inline_code(
    provider_id: String,
    model: String,
    file_path: String,
    language: String,
    original_code: String,
    prompt: String,
    previous_proposal: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCodeResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let ws_clone = workspace_root.clone();
    let (provider_cfg, api_key, user_rules, ignore_rules) =
        tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &dir,
                Some(&pid_clone),
                AiWorkflow::InlineCode,
                secret_store.as_ref(),
            )?;
            let user_rules = dc_ai::load_user_rules(&dir).unwrap_or_default();
            let ignore_rules = load_workspace_ignore(ws_clone.as_deref());
            Ok::<_, DcError>((provider_cfg, api_key, user_rules, ignore_rules))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    dc_ai::generate_inline_code_live_with_rules(
        &provider_cfg,
        &model,
        api_key.as_deref(),
        &file_path,
        &language,
        &original_code,
        &prompt,
        previous_proposal.as_deref(),
        workspace_root.as_deref().map(Path::new),
        &user_rules,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

// ---------------------------------------------------------------------------
// Autonomous AI Agent, Diff Review, Code Review, Docs, Terminal AI & Q&A
// ---------------------------------------------------------------------------

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_agent_run(
    session_id: String,
    workspace_root: String,
    goal: String,
    provider_id: Option<String>,
    model: Option<String>,
    approval_policy: String,
    command_allowlist: Option<Vec<String>>,
    max_tokens: Option<usize>,
    mode: Option<String>,
    resume_session_id: Option<String>,
    budget: Option<AgentBudgetConfig>,
    thinking: Option<ThinkingConfig>,
    extra_context: Option<ContextBundle>,
    on_event: Channel<AgentEvent>,
    state: State<'_, BackendState>,
) -> DcResult<LiveAgentSessionResult> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;

    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let dir_clone = dir.clone();
    let pid_clone = provider_id.clone();
    let policy = parse_approval_policy(&approval_policy);
    let hist_dir = history_dir_for_workspace(&dir);
    let sessions_dir = agent_sessions_dir(&dir);
    let ws_for_setup = ws_path.clone();
    let allowlist_for_setup = command_allowlist.filter(|p| !p.is_empty());
    let resume_id_for_setup = resume_session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let (mut provider_cfg, api_key, engine, resume_session) =
        tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &dir_clone,
                pid_clone.as_deref(),
                AiWorkflow::AgentLoop,
                secret_store.as_ref(),
            )?;
            let mut engine = AgentSessionEngine::new(&ws_for_setup, &hist_dir, true, policy)?;
            if let Some(prefixes) = allowlist_for_setup {
                engine = engine.with_command_allowlist(prefixes);
            }
            let resume_session = if let Some(rid) = resume_id_for_setup {
                Some(AgentSessionStore::new(&sessions_dir).load_session(&ws_for_setup, &rid)?)
            } else {
                None
            };
            Ok::<_, DcError>((provider_cfg, api_key, engine, resume_session))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        provider_cfg.model = m.to_string();
    }

    let cancel = CancellationHandle::new();
    let pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let pending_plan: Arc<AsyncMutex<Option<oneshot::Sender<AgentPlanDecision>>>> =
        Arc::new(AsyncMutex::new(None));
    let pending_budget: Arc<AsyncMutex<Option<oneshot::Sender<AgentBudgetDecision>>>> =
        Arc::new(AsyncMutex::new(None));

    state.ai_registry.active_agents.lock().await.insert(
        session_id.clone(),
        ActiveAgentControl {
            cancel: cancel.clone(),
            pending_approvals: Arc::clone(&pending_approvals),
            pending_plan: Arc::clone(&pending_plan),
            pending_budget: Arc::clone(&pending_budget),
        },
    );

    let approvals_for_cb = Arc::clone(&pending_approvals);
    let cancel_for_cb = cancel.clone();
    let approver: AsyncToolApprover = Box::new(move |call| {
        let map = Arc::clone(&approvals_for_cb);
        let cancel_handle = cancel_for_cb.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            map.lock().await.insert(call.id.clone(), tx);
            let approved = tokio::select! {
                _ = cancel_handle.cancelled() => false,
                res = rx => res.unwrap_or(false),
            };
            map.lock().await.remove(&call.id);
            approved
        })
    });

    let plan_slot_for_cb = Arc::clone(&pending_plan);
    let cancel_for_plan = cancel.clone();
    let plan_approver: AsyncPlanApprover = Box::new(move |_summary, _steps| {
        let slot = Arc::clone(&plan_slot_for_cb);
        let cancel_handle = cancel_for_plan.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            *slot.lock().await = Some(tx);
            let decision = tokio::select! {
                _ = cancel_handle.cancelled() => AgentPlanDecision::Reject,
                res = rx => res.unwrap_or(AgentPlanDecision::Reject),
            };
            *slot.lock().await = None;
            decision
        })
    });

    let budget_slot_for_cb = Arc::clone(&pending_budget);
    let cancel_for_budget = cancel.clone();
    let budget_approver: AsyncBudgetApprover = Box::new(move |_reason, _status| {
        let slot = Arc::clone(&budget_slot_for_cb);
        let cancel_handle = cancel_for_budget.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            *slot.lock().await = Some(tx);
            let decision = tokio::select! {
                _ = cancel_handle.cancelled() => AgentBudgetDecision::Abort,
                res = rx => res.unwrap_or(AgentBudgetDecision::Abort),
            };
            *slot.lock().await = None;
            decision
        })
    });

    let dir_setup = dir.clone();
    let ws_setup = ws_path.clone();
    let secret_store_embed = Arc::clone(&state.ai_registry.secret_store);
    let trusted_agent = engine.workspace_trusted();
    let (index_db, user_rules, embed_cfg, embed_api_key) = tokio::task::spawn_blocking(move || {
        let index_db = crate::indexer_arch_commands::workspace_index_db_path(&dir_setup, &ws_setup);
        let user_rules = dc_ai::load_user_rules(&dir_setup).unwrap_or_default();
        let (embed_cfg, embed_api_key) =
            crate::context_commands::load_effective_embedding_runtime_sync(
                &dir_setup,
                trusted_agent,
                secret_store_embed.as_ref(),
            );
        (index_db, user_rules, embed_cfg, embed_api_key)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?;
    let session_store = AgentSessionStore::new(agent_sessions_dir(&dir));
    let tool_host = IdeAgentToolHost::from_state(&state);

    let parsed_mode = match mode.as_deref().map(str::trim) {
        Some("plan") => AgentMode::Plan,
        _ => AgentMode::Execute,
    };

    let mut effective_budget = budget.unwrap_or_default();
    if let Some(limit) = max_tokens {
        effective_budget.max_tokens = limit as u64;
    }

    let request = AgentLoopV2Request {
        session_id: session_id.clone(),
        goal: goal.clone(),
        mode: parsed_mode,
        resume_session,
        budget: effective_budget,
        thinking,
        subagent_depth: 0,
        read_only_subagent: false,
        user_rules,
        extra_context: extra_context.unwrap_or_default(),
        embed_config: Some(embed_cfg),
        embed_api_key,
    };

    let ctx = AgentLoopV2Context {
        engine: &engine,
        provider_config: &provider_cfg,
        api_key: api_key.as_deref(),
        transport: &state.ai_registry.transport,
        mcp_manager: Some(&state.ai_registry.mcp_manager),
        index_db_path: Some(&index_db),
        session_store: Some(&session_store),
        tool_host: Some(&tool_host),
        cancel: &cancel,
        tool_approver: Some(&approver),
        plan_approver: Some(&plan_approver),
        budget_approver: Some(&budget_approver),
    };

    let res = run_agent_loop_v2(request, ctx, |ev| {
        let _ = on_event.send(ev);
    })
    .await;

    state
        .ai_registry
        .active_agents
        .lock()
        .await
        .remove(&session_id);
    res
}

#[tauri::command]
pub async fn ai_agent_respond_approval(
    session_id: String,
    call_id: String,
    approved: bool,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(None, &state)?;
    let maybe_map = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_approvals));
    let Some(map) = maybe_map else {
        return Ok(false);
    };
    let sender = map.lock().await.remove(&call_id);
    if let Some(tx) = sender {
        let _ = tx.send(approved);
        state.session_hub.mark_approval_resolved(&session_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_respond_plan(
    session_id: String,
    action: String,
    feedback: Option<String>,
    modified_steps: Option<Vec<AgentPlanStep>>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(None, &state)?;
    let maybe_slot = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_plan));
    let Some(slot) = maybe_slot else {
        return Ok(false);
    };
    let decision = match action.trim() {
        "approve" => AgentPlanDecision::Approve { modified_steps },
        "revise" => AgentPlanDecision::Revise {
            feedback: feedback.unwrap_or_default(),
        },
        _ => AgentPlanDecision::Reject,
    };
    if let Some(tx) = slot.lock().await.take() {
        let _ = tx.send(decision);
        state.session_hub.mark_approval_resolved(&session_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_respond_budget(
    session_id: String,
    continue_run: bool,
    add_tokens: Option<u64>,
    add_cost_usd: Option<f64>,
    add_duration_secs: Option<u64>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(None, &state)?;
    let maybe_slot = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_budget));
    let Some(slot) = maybe_slot else {
        return Ok(false);
    };
    let decision = if continue_run {
        AgentBudgetDecision::Extend {
            add_tokens: add_tokens.unwrap_or(100_000),
            add_cost_usd: Some(add_cost_usd.unwrap_or(2.0)),
            add_duration_secs: Some(add_duration_secs.unwrap_or(300)),
        }
    } else {
        AgentBudgetDecision::Abort
    };
    if let Some(tx) = slot.lock().await.take() {
        let _ = tx.send(decision);
        state.session_hub.mark_approval_resolved(&session_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_cancel(session_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    if let Some(ctrl) = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
    {
        ctrl.cancel.cancel();
        let mut pending = ctrl.pending_approvals.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(false);
        }
        if let Some(tx) = ctrl.pending_plan.lock().await.take() {
            let _ = tx.send(AgentPlanDecision::Reject);
        }
        if let Some(tx) = ctrl.pending_budget.lock().await.take() {
            let _ = tx.send(AgentBudgetDecision::Abort);
        }
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_apply_changeset(
    workspace_root: String,
    mut change_set: AiChangeSet,
    checkpoint_label: Option<String>,
    session_id: Option<String>,
    message_id: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<AgentCheckpoint> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);
    let sessions_dir = agent_sessions_dir(&dir);
    let engines = Arc::clone(&state.ai_registry.agent_engines);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        let (history_len, transcript_len) = if let Some(ref sid) = session_id {
            let store = AgentSessionStore::new(&sessions_dir);
            if let Ok(sess) = store.load_session(&ws_path, sid) {
                (Some(sess.messages.len()), Some(sess.transcript.len()))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        let checkpoint = {
            let mut guard = engines.lock().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
            })?;
            let engine = match guard.entry(workspace_root.clone()) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
                    &ws_path,
                    &hist_dir,
                    true,
                    AgentApprovalPolicy::Ask,
                )?),
            };
            engine.apply_change_set_with_metadata(
                &mut change_set,
                checkpoint_label.as_deref(),
                session_id.clone(),
                message_id.clone(),
                history_len,
                transcript_len,
            )?
        };

        if let Some(ref sid) = session_id {
            let store = AgentSessionStore::new(&sessions_dir);
            if let Ok(mut sess) = store.load_session(&ws_path, sid) {
                sess.checkpoints.push(checkpoint.clone());
                if let Some(ref mid) = message_id
                    && let Some(entry) = sess.transcript.iter_mut().rev().find(|e| e.id == *mid)
                {
                    entry.checkpoint_id = Some(checkpoint.id.clone());
                } else if let Some(last) = sess.transcript.last_mut()
                    && last.checkpoint_id.is_none()
                {
                    last.checkpoint_id = Some(checkpoint.id.clone());
                }
                sess.updated_at_ms = current_epoch_ms();
                let _ = store.save_session(&sess);
            }
        }

        for entry in &checkpoint.files {
            let abs = ws_path.join(&entry.relative_path);
            crate::acp_commands::reload_open_buffers_for_path(&editors, &lsp, &abs, None);
        }

        Ok(checkpoint)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_restore_checkpoint(
    workspace_root: String,
    checkpoint_id: String,
    state: State<'_, BackendState>,
) -> DcResult<usize> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);
    let engines = Arc::clone(&state.ai_registry.agent_engines);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        let mut guard = engines.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
        })?;
        let engine = match guard.entry(workspace_root.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
                &ws_path,
                &hist_dir,
                true,
                AgentApprovalPolicy::Ask,
            )?),
        };
        let cp_files = engine
            .get_checkpoint(&checkpoint_id)
            .map(|cp| cp.files)
            .unwrap_or_default();
        let restored = engine.restore_checkpoint(&checkpoint_id)?;
        for entry in &cp_files {
            let abs = ws_path.join(&entry.relative_path);
            crate::acp_commands::reload_open_buffers_for_path(&editors, &lsp, &abs, None);
        }
        Ok(restored)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_list_sessions(
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AgentSessionSummary>> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let ws_path = PathBuf::from(workspace_root);
    let sessions_dir = agent_sessions_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || {
        AgentSessionStore::new(sessions_dir).list_sessions(&ws_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_load_session(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<PersistedAgentSession> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let ws_path = PathBuf::from(workspace_root);
    let sessions_dir = agent_sessions_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || {
        AgentSessionStore::new(sessions_dir).load_session(&ws_path, &session_id)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_delete_session(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let ws_path = PathBuf::from(workspace_root);
    let sessions_dir = agent_sessions_dir(&app_config_dir());
    tokio::task::spawn_blocking(move || {
        AgentSessionStore::new(sessions_dir).delete_session(&ws_path, &session_id)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_agent_rollback_to_checkpoint(
    workspace_root: String,
    checkpoint_id: String,
    session_id: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<AgentRollbackResult> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let ws_path = PathBuf::from(&workspace_root);
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);
    let sessions_dir = agent_sessions_dir(&dir);
    let engines = Arc::clone(&state.ai_registry.agent_engines);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        let mut guard = engines.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
        })?;
        let engine = match guard.entry(workspace_root.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
                &ws_path,
                &hist_dir,
                true,
                AgentApprovalPolicy::Ask,
            )?),
        };
        let cp_files = engine
            .get_checkpoint(&checkpoint_id)
            .map(|cp| cp.files)
            .unwrap_or_default();
        let store = AgentSessionStore::new(&sessions_dir);
        let res = store.rollback_to_checkpoint(engine, session_id.as_deref(), &checkpoint_id)?;
        for entry in &cp_files {
            let abs = ws_path.join(&entry.relative_path);
            crate::acp_commands::reload_open_buffers_for_path(&editors, &lsp, &abs, None);
        }
        Ok(res)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_code_review_live(
    workspace_root: String,
    scope: String,
    file_path: Option<String>,
    diff_or_code: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::CodeReview,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let ws_path = PathBuf::from(&workspace_root);
    let ignore_rules = AiIgnoreRules::load_from_workspace(&ws_path).ok();

    let payload = match diff_or_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(provided) => provided.to_string(),
        None => {
            let ws_clone = ws_path.clone();
            let scope_clone = scope.clone();
            tokio::task::spawn_blocking(move || collect_git_diff_for_scope(&ws_clone, &scope_clone))
                .await
                .map_err(|err| {
                    DcError::new(DcErrorCode::Internal, format!("Git diff join: {err}"))
                })?
        }
    };

    if payload.trim().is_empty() {
        return Ok(Vec::new());
    }

    let cfg_review = app_config_dir();
    let user_rules = tokio::task::spawn_blocking(move || {
        dc_ai::load_user_rules(&cfg_review).unwrap_or_default()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("User rules join: {err}")))?;
    let cancel = CancellationHandle::new();
    dc_ai::run_ai_code_review_live_with_rules(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &payload,
        file_path.as_deref().unwrap_or(&scope),
        Some(&ws_path),
        &user_rules,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_generate_docs_live(
    code: String,
    language: String,
    symbol_name: String,
    provider_id: Option<String>,
    model: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::DocGeneration,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let ignore_rules = load_workspace_ignore(workspace_root.as_deref());
    let cancel = CancellationHandle::new();

    generate_doc_comment_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &code,
        &language,
        &symbol_name,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_suggest_terminal_command_live(
    goal: String,
    shell: String,
    os: String,
    cwd: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<TerminalAiSuggestion> {
    require_trusted_workspace_or_active(cwd.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::TerminalSuggest,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    suggest_terminal_command_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &goal,
        &shell,
        &os,
        cwd.as_deref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_codebase_qa_live(
    workspace_root: String,
    question: String,
    max_tokens: Option<usize>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CodebaseQaAnswer> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let dir_clone = dir.clone();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir_clone,
            provider_id.as_deref(),
            AiWorkflow::CodebaseQa,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let ws_path = PathBuf::from(&workspace_root);
    let index_db = crate::indexer_arch_commands::workspace_index_db_path(&dir, &ws_path);
    let cancel = CancellationHandle::new();

    answer_codebase_question_live(
        &ws_path,
        &question,
        max_tokens.unwrap_or(128_000),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        Some(&index_db),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

// ---------------------------------------------------------------------------
// Real Async MCP Client Commands (Stdio & SSE/Streamable HTTP)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn mcp_start_server(
    server_id: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpServerStatus> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let dir = app_config_dir();
    let dir_for_io = dir.clone();
    let ws_for_io = ws_path.clone();
    let sid = server_id.clone();
    let cfg = tokio::task::spawn_blocking(move || -> DcResult<dc_ai::McpServerConfig> {
        let mut servers = load_mcp_servers(&dir_for_io)?;
        if ws_for_io.is_dir()
            && let Ok(project_entries) =
                dc_mcp::discover_project_mcp_servers(&dir_for_io, &ws_for_io, true)
        {
            servers.extend(project_entries.into_iter().map(|entry| entry.config));
        }
        servers.into_iter().find(|s| s.id == sid).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("MCP server configuration not found: {sid}"),
            )
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    state
        .ai_registry
        .mcp_manager
        .start_server_with_policy(&cfg, &ws_path, true, Some(&dir))
        .await
}

#[tauri::command]
pub async fn mcp_stop_server(server_id: String, state: State<'_, BackendState>) -> DcResult<()> {
    state.ai_registry.mcp_manager.stop_server(&server_id).await
}

#[tauri::command]
pub async fn mcp_server_statuses(state: State<'_, BackendState>) -> DcResult<Vec<McpServerStatus>> {
    Ok(state.ai_registry.mcp_manager.list_all_statuses().await)
}

#[tauri::command]
pub async fn mcp_list_tools(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpToolInfo>> {
    state.ai_registry.mcp_manager.list_tools(&server_id).await
}

#[tauri::command]
pub async fn mcp_call_tool(
    server_id: String,
    tool_name: String,
    arguments: Value,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpToolCallResult> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .call_tool(&server_id, &tool_name, arguments)
        .await
}

#[tauri::command]
pub async fn mcp_list_resources(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpResourceInfo>> {
    state
        .ai_registry
        .mcp_manager
        .list_resources(&server_id)
        .await
}

#[tauri::command]
pub async fn mcp_read_resource(
    server_id: String,
    uri: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpResourceContent> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .read_resource(&server_id, &uri)
        .await
}

// ---------------------------------------------------------------------------
// Inline Ghost-Text / Fill-in-the-Middle (FIM) Completion Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_inline_completion(
    mut request: InlineCompletionRequest,
    state: State<'_, BackendState>,
) -> DcResult<InlineCompletionResponse> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();

    // Enrich extended context (imports, dc-index symbol signatures, recent buffer edits) in spawn_blocking.
    let editors = Arc::clone(&state.editors);
    let ws_for_ctx = request.workspace_root.clone();
    let dir_for_ctx = dir.clone();
    let file_for_ctx = request.file_path.clone();
    let lang_for_ctx = request.language.clone();
    let buf_for_ctx = request.buffer_id.clone();
    let prefix_tail: String = request
        .prefix
        .chars()
        .rev()
        .take(320)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let need_imports = request.imports.is_empty();
    let need_sigs = request.index_signatures.is_empty();
    let need_recent = request.recent_edits.is_empty();
    let existing_imports = request.imports.clone();

    if need_imports || need_sigs || need_recent {
        let enriched = tokio::task::spawn_blocking(move || {
            let mut imports = existing_imports;
            let mut recent_edits = Vec::new();
            if let Ok(guard) = editors.lock() {
                if let Some(session) = guard.get(&buf_for_ctx)
                    && need_imports
                {
                    let doc_head = session
                        .document()
                        .slice_chars(0, session.document().len_chars().min(4_000));
                    imports = extract_imports_from_source(&doc_head, &lang_for_ctx);
                }
                if need_recent {
                    for sess in guard.values() {
                        let p = sess
                            .document()
                            .path()
                            .map(|path| path.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if p.is_empty() {
                            continue;
                        }
                        for entry in sess.recent_edits(2) {
                            let snippet = if !entry.new_text.trim().is_empty() {
                                entry.new_text
                            } else {
                                entry.old_text
                            };
                            if !snippet.trim().is_empty() {
                                recent_edits.push(InlineCompletionRecentEdit {
                                    file_path: p.clone(),
                                    line: entry.start_line,
                                    snippet,
                                });
                            }
                        }
                    }
                    recent_edits.truncate(4);
                }
            }
            let mut sigs = Vec::new();
            if need_sigs
                && let Some(ws) = ws_for_ctx
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                let ws_path = PathBuf::from(ws);
                let db_path =
                    crate::indexer_arch_commands::workspace_index_db_path(&dir_for_ctx, &ws_path);
                let ignore_rules = AiIgnoreRules::load_from_workspace(&ws_path).ok();
                sigs = collect_index_signatures_for_completion(
                    &ws_path,
                    Some(&db_path),
                    &file_for_ctx,
                    &imports,
                    &prefix_tail,
                    ignore_rules.as_ref(),
                );
            }
            (imports, sigs, recent_edits)
        })
        .await
        .ok();
        if let Some((imports, sigs, recent_edits)) = enriched {
            if request.imports.is_empty() {
                request.imports = imports;
            }
            if request.index_signatures.is_empty() {
                request.index_signatures = sigs;
            }
            if request.recent_edits.is_empty() {
                request.recent_edits = recent_edits;
            }
        }
    }

    let cloud_creds: Option<(ApiProviderConfig, Option<String>)> = if request.mode
        == InlineCompletionMode::CloudFim
    {
        let secret_store = Arc::clone(&state.ai_registry.secret_store);
        let provider_id = request.provider_id.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            resolve_provider_and_key(
                &dir,
                provider_id.as_deref(),
                AiWorkflow::InlineFim,
                secret_store.as_ref(),
            )
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?;
        resolved.ok()
    } else {
        None
    };

    let cloud_ref = cloud_creds.as_ref().map(|(cfg, key)| (cfg, key.as_deref()));

    state
        .ai_registry
        .inline_completion
        .complete(&request, cloud_ref, &state.ai_registry.transport)
        .await
}

#[tauri::command]
pub async fn ai_cancel_inline_completion(
    request_id: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let _ = state
        .ai_registry
        .inline_completion
        .cancel_request(&request_id);
    Ok(())
}

#[tauri::command]
pub async fn ai_detect_local_fim_models(
    base_url: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LocalFimModelInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    detect_local_fim_models(base_url.as_deref(), &state.ai_registry.transport).await
}

#[tauri::command]
pub async fn ai_inline_completion_status(
    configured_mode: InlineCompletionMode,
    cloud_opt_in_accepted: bool,
    local_base_url: Option<String>,
    configured_local_model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCompletionStatusDto> {
    require_trusted_workspace_or_active(None, &state)?;
    let local_models = if configured_mode == InlineCompletionMode::Disabled {
        Vec::new()
    } else {
        detect_local_fim_models(local_base_url.as_deref(), &state.ai_registry.transport)
            .await
            .unwrap_or_default()
    };

    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let cloud_info: Option<(String, String)> = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir).ok()?;
        providers.into_iter().find_map(|p| {
            if p.enabled
                && p.kind.supports_workflow(AiWorkflow::InlineFim)
                && p.kind != AiProviderKind::LocalOpenAi
                && resolve_provider_api_key_with_store(&p, secret_store.as_ref()).is_some()
            {
                Some((p.label, p.model))
            } else {
                None
            }
        })
    })
    .await
    .ok()
    .flatten();

    let telemetry = state.ai_registry.inline_completion.telemetry_snapshot();
    Ok(evaluate_inline_completion_status(
        configured_mode,
        cloud_opt_in_accepted,
        &local_models,
        configured_local_model.as_deref(),
        cloud_info.as_ref().map(|(l, _)| l.as_str()),
        cloud_info.as_ref().map(|(_, m)| m.as_str()),
        telemetry,
    ))
}

#[tauri::command]
pub async fn ai_next_edit_predict(
    mut request: NextEditRequest,
    state: State<'_, BackendState>,
) -> DcResult<NextEditResponse> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;

    // Pull live buffer edit history if the caller did not already include it.
    if request.recent_edits.is_empty() && !request.buffer_id.trim().is_empty() {
        let editors = Arc::clone(&state.editors);
        let buf_id = request.buffer_id.clone();
        let file_path = request.file_path.clone();
        if let Ok(entries) = tokio::task::spawn_blocking(move || {
            let guard = editors.lock().ok()?;
            let sess = guard.get(&buf_id)?;
            Some(
                sess.recent_edits(8)
                    .into_iter()
                    .map(|e| NextEditHistoryEntry {
                        file_path: file_path.clone(),
                        version: e.version,
                        start_line: e.start_line,
                        end_line: e.end_line,
                        old_text: e.old_text,
                        new_text: e.new_text,
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .await
            && let Some(hist) = entries
        {
            request.recent_edits = hist;
        }
    }

    let cloud_creds: Option<(ApiProviderConfig, Option<String>)> = if request.mode
        == NextEditMode::CloudFastModel
    {
        let dir = app_config_dir();
        let secret_store = Arc::clone(&state.ai_registry.secret_store);
        let provider_id = request.provider_id.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            resolve_provider_and_key(
                &dir,
                provider_id.as_deref(),
                AiWorkflow::NextEdit,
                secret_store.as_ref(),
            )
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?;
        resolved.ok()
    } else {
        None
    };

    let editors_for_ver = Arc::clone(&state.editors);
    let cloud_ref = cloud_creds.as_ref().map(|(cfg, key)| (cfg, key.as_deref()));

    state
        .ai_registry
        .next_edit
        .predict(&request, cloud_ref, &state.ai_registry.transport, |bid| {
            editors_for_ver
                .lock()
                .ok()
                .and_then(|guard| guard.get(bid).map(|s| s.document().revision()))
        })
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_stream_inline_edit(
    stream_id: String,
    provider_id: Option<String>,
    model: Option<String>,
    file_path: String,
    language: String,
    original_code: String,
    prompt: String,
    scope_mode: Option<InlineEditScopeMode>,
    enclosing_node_kind: Option<String>,
    surrounding_prefix: Option<String>,
    surrounding_suffix: Option<String>,
    conversation_history: Option<Vec<InlineEditTurn>>,
    extra_context: Option<ContextBundle>,
    workspace_root: Option<String>,
    on_event: Channel<InlineEditStreamEvent>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCodeResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let ws_clone = workspace_root.clone();
    let (provider_cfg, api_key, user_rules, ignore_rules) =
        tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &dir,
                pid_clone.as_deref(),
                AiWorkflow::InlineCode,
                secret_store.as_ref(),
            )?;
            let user_rules = dc_ai::load_user_rules(&dir).unwrap_or_default();
            let ignore_rules = load_workspace_ignore(ws_clone.as_deref());
            Ok::<_, DcError>((provider_cfg, api_key, user_rules, ignore_rules))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    let cancel = CancellationHandle::new();
    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .insert(stream_id.clone(), cancel.clone());

    let history = conversation_history.unwrap_or_default();
    let res = stream_inline_edit_live(
        &stream_id,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &file_path,
        &language,
        &original_code,
        &prompt,
        scope_mode.unwrap_or_default(),
        enclosing_node_kind.as_deref(),
        surrounding_prefix.as_deref(),
        surrounding_suffix.as_deref(),
        &history,
        extra_context,
        workspace_root.as_deref().map(Path::new),
        &user_rules,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
        |ev| {
            let _ = on_event.send(ev);
        },
    )
    .await;

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .remove(&stream_id);
    res
}

// ---------------------------------------------------------------------------
// Live LLM-backed Git Workflows & Terminal Explain/Fix (Prompt 017)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_git_generate_commit_message(
    repo_path: String,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<GitCommitMessageResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::GitWorkflow,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    generate_commit_message_live(
        Path::new(&repo_path),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
pub async fn ai_git_generate_pr_description(
    repo_path: String,
    base_branch: String,
    head_branch: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<GitPrDescriptionResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::GitWorkflow,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    generate_pr_description_live(
        Path::new(&repo_path),
        &base_branch,
        head_branch.as_deref(),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
pub async fn ai_git_explain_changes(
    repo_path: String,
    commit_or_range: String,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<GitExplainChangesResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::GitWorkflow,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    explain_git_changes_live(
        Path::new(&repo_path),
        &commit_or_range,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_git_suggest_merge_resolution(
    repo_path: Option<String>,
    file_path: String,
    base_content: String,
    left_content: String,
    right_content: String,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<GitMergeSuggestionResult> {
    require_trusted_workspace_or_active(repo_path.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::GitWorkflow,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    suggest_merge_conflict_resolution_live(
        repo_path.as_deref().map(Path::new),
        &file_path,
        &base_content,
        &left_content,
        &right_content,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
pub async fn ai_git_review_branch_diff(
    repo_path: String,
    base_branch: String,
    head_branch: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<GitBranchReviewResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key, user_rules) = tokio::task::spawn_blocking(move || {
        let (cfg, key) = resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::CodeReview,
            secret_store.as_ref(),
        )?;
        let rules = dc_ai::load_user_rules(&dir).unwrap_or_default();
        Ok::<_, DcError>((cfg, key, rules))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    review_git_branch_diff_live(
        Path::new(&repo_path),
        &base_branch,
        head_branch.as_deref(),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &user_rules,
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_terminal_explain_and_fix(
    selected_output: String,
    last_command: Option<String>,
    exit_code: Option<i32>,
    shell: String,
    os: String,
    cwd: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<TerminalErrorFixResult> {
    require_trusted_workspace_or_active(cwd.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::TerminalSuggest,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let cancel = CancellationHandle::new();

    explain_and_fix_terminal_output_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &selected_output,
        last_command.as_deref(),
        exit_code,
        &shell,
        &os,
        cwd.as_deref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_ai::InMemorySecretStore;
    use tempfile::TempDir;

    #[test]
    fn tauri_resolve_provider_blocks_cli_for_agent_loop_and_auto_picks_http_only() {
        let dir = TempDir::new().expect("tempdir");
        let store = InMemorySecretStore::new();

        // Explicit CLI provider selection for AgentLoop must fail with ACP (Prompt 013) error.
        let err = resolve_provider_and_key(
            dir.path(),
            Some("claude-code-cli"),
            AiWorkflow::AgentLoop,
            &store,
        )
        .expect_err("CLI provider must be rejected for AgentLoop in Tauri command layer");
        assert!(err.message.contains("ACP"));
        assert!(err.message.contains("013"));

        // Explicit CLI provider selection for InlineFim must also fail cleanly.
        let fim_err = resolve_provider_and_key(
            dir.path(),
            Some("claude-code-cli"),
            AiWorkflow::InlineFim,
            &store,
        )
        .expect_err("CLI provider must be rejected for InlineFim in Tauri command layer");
        assert!(fim_err.message.contains("CLI"));

        // Explicit CLI provider selection for Chat succeeds without requiring an API key.
        let (chat_cfg, chat_key) = resolve_provider_and_key(
            dir.path(),
            Some("claude-code-cli"),
            AiWorkflow::Chat,
            &store,
        )
        .expect("CLI provider must resolve cleanly for Chat");
        assert_eq!(chat_cfg.kind, AiProviderKind::ClaudeCodeCli);
        assert!(chat_key.is_none());

        // Auto-selection (provider_id = None) for AgentLoop picks HTTP provider (Local Ollama when no cloud key), never CLI.
        let (auto_cfg, _) =
            resolve_provider_and_key(dir.path(), None, AiWorkflow::AgentLoop, &store)
                .expect("AgentLoop auto-resolve should fall back to Local Ollama");
        assert!(auto_cfg.kind.capabilities().supports_agent_loop);
        assert_ne!(auto_cfg.kind, AiProviderKind::ClaudeCodeCli);

        // With Anthropic key stored in secret store, AgentLoop auto-selects Anthropic HTTP provider with current catalog default model.
        store
            .set_secret("ANTHROPIC_API_KEY", "sk-ant-test-tauri-key-12345")
            .expect("store key");
        let (cloud_cfg, cloud_key) =
            resolve_provider_and_key(dir.path(), None, AiWorkflow::AgentLoop, &store)
                .expect("AgentLoop should prefer configured HTTP cloud provider");
        assert_eq!(cloud_cfg.kind, AiProviderKind::Anthropic);
        assert_eq!(cloud_cfg.model, "claude-sonnet-5-5");
        assert_eq!(cloud_key.as_deref(), Some("sk-ant-test-tauri-key-12345"));
    }

    #[tokio::test]
    async fn tauri_registry_model_discovery_returns_offline_catalog_for_cli_and_unauthenticated_http()
     {
        let dir = TempDir::new().expect("tempdir");
        let store = InMemorySecretStore::new();
        let registry = AiRuntimeRegistry::default();

        let (ant_cfg, ant_key) =
            resolve_provider_for_discovery(dir.path(), "anthropic-claude", &store)
                .expect("resolve anthropic provider");
        assert!(ant_key.is_none());
        let ant_res = registry
            .model_discovery
            .discover(&ant_cfg, ant_key.as_deref(), &registry.transport, false)
            .await;
        assert!(!ant_res.from_discovery);
        assert_eq!(ant_res.default_model, "claude-sonnet-5-5");
        assert!(ant_res.models.iter().any(|m| m.id == "claude-opus-5-5"));
        assert!(ant_res.models.iter().any(|m| m.id == "claude-fable-5-2"));

        let (cli_cfg, cli_key) =
            resolve_provider_for_discovery(dir.path(), "claude-code-cli", &store)
                .expect("resolve cli provider");
        assert!(cli_key.is_none());
        let cli_res = registry
            .model_discovery
            .discover(&cli_cfg, None, &registry.transport, false)
            .await;
        assert_eq!(cli_res.default_model, "claude-sonnet-5-5");
        assert!(!cli_res.models.is_empty());
    }

    #[tokio::test]
    async fn restricted_mode_skips_claude_cli_probe_without_poisoning_cache() {
        let trust_dir = TempDir::new().expect("trust tempdir");
        let untrusted_ws = TempDir::new().expect("workspace tempdir");
        let _trust_guard = crate::trust::TestTrustDirGuard::new(trust_dir.path());

        let state = BackendState::default();
        state.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));

        let status = get_or_refresh_claude_auth(&state, false).await;
        assert_eq!(status.agent, CliAgentKind::ClaudeCode);
        assert!(!status.installed);
        assert!(!status.logged_in);
        assert_eq!(
            status.detail.as_deref(),
            Some("Workspace restricted; Claude CLI probe skipped")
        );
        assert!(
            state.ai_registry.cached_claude_auth.lock().await.is_none(),
            "restricted mode fallback must not poison cached_claude_auth"
        );
    }
}
