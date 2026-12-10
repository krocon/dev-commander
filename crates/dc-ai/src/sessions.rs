//! Unified multi-session models, persistent store, restart recovery (`running` -> `interrupted`),
//! concurrency & global budget limits, gate results, and event types (`crates/dc-ai`).

use crate::agent::{AgentApprovalPolicy, AiChangeSet};
use crate::agent_session::{
    AgentBudgetConfig, AgentMode, AgentTranscriptEntry, validate_session_id, workspace_storage_hash,
};
use crate::worktree::{SessionIntegrationStrategy, SessionIsolationMode, WorktreeBasePolicy};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn multi_session_store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

const HUB_INDEX_FILE_NAME: &str = "index.json";
const HUB_SETTINGS_FILE_NAME: &str = "settings.json";

/// Default maximum number of concurrently executing agent sessions (Built-in + ACP combined).
pub const DEFAULT_MAX_CONCURRENT_SESSIONS: usize = 4;
/// Hard ceiling for `max_concurrent_sessions`.
pub const MAX_ALLOWED_CONCURRENT_SESSIONS: usize = 16;
/// Default global USD spending cap across active/non-archived sessions in a workspace.
pub const DEFAULT_GLOBAL_BUDGET_USD: f64 = 10.0;
/// Default global token cap across active/non-archived sessions in a workspace.
pub const DEFAULT_GLOBAL_BUDGET_TOKENS: u64 = 1_000_000;

/// Kind of agent backing a managed session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentSessionKind {
    #[default]
    BuiltIn,
    Acp,
}

/// Unified lifecycle status displayed in the Agent Sessions Center.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ManagedSessionStatus {
    #[default]
    Idle,
    Running,
    AwaitingApproval,
    AwaitingInput,
    Completed,
    Interrupted,
    Cancelled,
    Error,
    Archived,
}

impl ManagedSessionStatus {
    /// Returns `true` when the session currently holds an active execution slot.
    pub fn is_active_run(self) -> bool {
        matches!(self, Self::Running | Self::AwaitingApproval)
    }
}

/// Kind of pre-integration quality gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SessionGateKind {
    Tests,
    Lint,
    Build,
}

/// Execution outcome of an individual gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SessionGateStatus {
    #[default]
    Pending,
    Running,
    Passed,
    Failed,
    Skipped,
}

/// Detailed result of a single gate run (Tests, Lint/Format, or Build).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GateCheckResult {
    pub kind: SessionGateKind,
    pub enabled: bool,
    pub status: SessionGateStatus,
    pub duration_ms: u64,
    pub summary: String,
    pub output_tail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub ran_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub test_report: Option<Box<dc_test::StructuredTestRunReport>>,
}

impl GateCheckResult {
    pub fn pending(kind: SessionGateKind, enabled: bool) -> Self {
        Self {
            kind,
            enabled,
            status: if enabled {
                SessionGateStatus::Pending
            } else {
                SessionGateStatus::Skipped
            },
            duration_ms: 0,
            summary: if enabled {
                "Not run yet".to_string()
            } else {
                "Disabled".to_string()
            },
            output_tail: String::new(),
            ran_at_ms: None,
            test_report: None,
        }
    }
}

/// Configurable pre-integration gate toggles and optional custom commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionGateConfig {
    #[serde(default = "default_true")]
    pub run_tests: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tests_command: Option<String>,
    #[serde(default)]
    pub run_lint: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub lint_command: Option<String>,
    #[serde(default)]
    pub run_build: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub build_command: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for SessionGateConfig {
    fn default() -> Self {
        Self {
            run_tests: true,
            tests_command: None,
            run_lint: false,
            lint_command: None,
            run_build: false,
            build_command: None,
        }
    }
}

/// Persisted gate suite snapshot attached to a managed session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionGateSuiteResult {
    pub tests: GateCheckResult,
    pub lint: GateCheckResult,
    pub build: GateCheckResult,
    pub all_enabled_passed: bool,
}

impl SessionGateSuiteResult {
    pub fn from_config(cfg: &SessionGateConfig) -> Self {
        Self {
            tests: GateCheckResult::pending(SessionGateKind::Tests, cfg.run_tests),
            lint: GateCheckResult::pending(SessionGateKind::Lint, cfg.run_lint),
            build: GateCheckResult::pending(SessionGateKind::Build, cfg.run_build),
            all_enabled_passed: false,
        }
    }

    pub fn recompute_passed(&mut self) {
        let ok = |g: &GateCheckResult| !g.enabled || g.status == SessionGateStatus::Passed;
        self.all_enabled_passed = ok(&self.tests) && ok(&self.lint) && ok(&self.build);
    }
}

impl Default for SessionGateSuiteResult {
    fn default() -> Self {
        Self::from_config(&SessionGateConfig::default())
    }
}

/// Global settings for parallel agent sessions, worktrees, setup commands, and limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionGlobalSettings {
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent_sessions: usize,
    #[serde(
        default = "default_global_budget_usd",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional = nullable)]
    pub global_budget_usd: Option<f64>,
    #[serde(
        default = "default_global_budget_tokens",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional = nullable)]
    pub global_budget_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub worktree_base_dir: Option<String>,
    #[serde(default)]
    pub default_isolation: SessionIsolationMode,
    #[serde(default)]
    pub default_worktree_base_policy: WorktreeBasePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub setup_command: Option<String>,
    #[serde(default = "default_copy_ignored_files")]
    pub copy_ignored_files: Vec<String>,
    #[serde(default)]
    pub default_gates: SessionGateConfig,
}

fn default_max_concurrent() -> usize {
    DEFAULT_MAX_CONCURRENT_SESSIONS
}

fn default_global_budget_usd() -> Option<f64> {
    Some(DEFAULT_GLOBAL_BUDGET_USD)
}

fn default_global_budget_tokens() -> Option<u64> {
    Some(DEFAULT_GLOBAL_BUDGET_TOKENS)
}

fn default_copy_ignored_files() -> Vec<String> {
    vec![".env".to_string(), ".env.local".to_string()]
}

impl Default for AgentSessionGlobalSettings {
    fn default() -> Self {
        Self {
            max_concurrent_sessions: DEFAULT_MAX_CONCURRENT_SESSIONS,
            global_budget_usd: Some(DEFAULT_GLOBAL_BUDGET_USD),
            global_budget_tokens: Some(DEFAULT_GLOBAL_BUDGET_TOKENS),
            worktree_base_dir: None,
            default_isolation: SessionIsolationMode::Worktree,
            default_worktree_base_policy: WorktreeBasePolicy::CleanHead,
            setup_command: None,
            copy_ignored_files: default_copy_ignored_files(),
            default_gates: SessionGateConfig::default(),
        }
    }
}

impl AgentSessionGlobalSettings {
    pub fn sanitized(mut self) -> Self {
        self.max_concurrent_sessions = self
            .max_concurrent_sessions
            .clamp(1, MAX_ALLOWED_CONCURRENT_SESSIONS);
        self.worktree_base_dir = self
            .worktree_base_dir
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.setup_command = self
            .setup_command
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.copy_ignored_files = self
            .copy_ignored_files
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }
}

/// Selectable permission option reported by an ACP agent when awaiting approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionApprovalOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

/// Full approval payload persisted on a session and emitted via `ApprovalRequested`
/// so both the Agent Sessions Center and the Agent Panel can resolve Built-in and ACP gates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PendingSessionApproval {
    pub session_id: String,
    pub approval_id: String,
    /// `"tool"` | `"plan"` | `"budget"` | `"acp_permission"`
    pub approval_kind: String,
    pub agent_kind: AgentSessionKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command_or_diff_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub plan_markdown: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub budget_spent_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub budget_limit_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub acp_options: Vec<SessionApprovalOption>,
}

/// Complete persisted record of a managed parallel agent session (Built-in OR ACP).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ManagedAgentSession {
    pub id: String,
    pub workspace_root: String,
    pub effective_root: String,
    pub title: String,
    pub agent_kind: AgentSessionKind,
    pub agent_id: String,
    pub agent_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub acp_session_id: Option<String>,
    pub isolation: SessionIsolationMode,
    pub worktree_base_policy: WorktreeBasePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_branch: Option<String>,
    pub status: ManagedSessionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub status_detail: Option<String>,
    #[serde(default)]
    pub mode: AgentMode,
    #[serde(default)]
    pub approval_policy: AgentApprovalPolicy,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub finished_at_ms: Option<u64>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub used_tokens: u64,
    #[serde(default)]
    pub used_cost_usd: f64,
    #[serde(default)]
    pub cost_known: bool,
    #[serde(default)]
    pub budget_config: AgentBudgetConfig,
    #[serde(default)]
    pub changed_files_count: usize,
    #[serde(default)]
    pub additions: usize,
    #[serde(default)]
    pub deletions: usize,
    #[serde(default)]
    pub gates: SessionGateSuiteResult,
    #[serde(default)]
    pub gate_config: SessionGateConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub comparison_group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub entry_source: Option<String>,
    pub initial_prompt: String,
    #[serde(default)]
    pub transcript: Vec<AgentTranscriptEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub change_set: Option<AiChangeSet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub setup_output: Option<String>,
    #[serde(default)]
    pub copied_ignored_files: Vec<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub integrated_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub integration_strategy: Option<SessionIntegrationStrategy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pull_request_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pending_approval: Option<PendingSessionApproval>,
    #[serde(default)]
    pub accepted_review_files: Vec<String>,
    #[serde(default)]
    pub accepted_review_hunks: Vec<String>,
}

/// Compact row DTO rendered in the GuiExpert Table of the Agent Sessions Center.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ManagedSessionSummary {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    pub effective_root: String,
    pub agent_kind: AgentSessionKind,
    pub agent_id: String,
    pub agent_label: String,
    pub isolation: SessionIsolationMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub worktree_path: Option<String>,
    pub status: ManagedSessionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub status_detail: Option<String>,
    pub changed_files_count: usize,
    pub additions: usize,
    pub deletions: usize,
    pub gates: SessionGateSuiteResult,
    pub used_tokens: u64,
    pub used_cost_usd: f64,
    pub cost_known: bool,
    pub duration_ms: u64,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub comparison_group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub entry_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pull_request_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pending_approval: Option<PendingSessionApproval>,
}

impl From<&ManagedAgentSession> for ManagedSessionSummary {
    fn from(s: &ManagedAgentSession) -> Self {
        Self {
            id: s.id.clone(),
            title: s.title.clone(),
            workspace_root: s.workspace_root.clone(),
            effective_root: s.effective_root.clone(),
            agent_kind: s.agent_kind,
            agent_id: s.agent_id.clone(),
            agent_label: s.agent_label.clone(),
            isolation: s.isolation,
            branch_name: s.branch_name.clone(),
            worktree_path: s.worktree_path.clone(),
            status: s.status,
            status_detail: s.status_detail.clone(),
            changed_files_count: s.changed_files_count,
            additions: s.additions,
            deletions: s.deletions,
            gates: s.gates.clone(),
            used_tokens: s.used_tokens,
            used_cost_usd: s.used_cost_usd,
            cost_known: s.cost_known,
            duration_ms: s.duration_ms,
            created_at_ms: s.created_at_ms,
            updated_at_ms: s.updated_at_ms,
            archived: s.archived,
            comparison_group_id: s.comparison_group_id.clone(),
            entry_source: s.entry_source.clone(),
            pull_request_url: s.pull_request_url.clone(),
            pending_approval: s.pending_approval.clone(),
        }
    }
}

/// Request to create and optionally immediately start a managed agent session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CreateAgentSessionRequest {
    pub workspace_root: String,
    pub title: String,
    pub prompt: String,
    pub agent_kind: AgentSessionKind,
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub agent_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub model: Option<String>,
    #[serde(default)]
    pub isolation: SessionIsolationMode,
    #[serde(default)]
    pub worktree_base_policy: WorktreeBasePolicy,
    #[serde(default)]
    pub mode: AgentMode,
    #[serde(default)]
    pub approval_policy: AgentApprovalPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub budget: Option<AgentBudgetConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub setup_command_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub copy_ignored_files_override: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub gate_config: Option<SessionGateConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub comparison_group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub entry_source: Option<String>,
    #[serde(default = "default_true")]
    pub auto_start: bool,
}

/// Agent target descriptor inside a Multi-Agent comparison fan-out request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MultiAgentTargetSpec {
    pub agent_kind: AgentSessionKind,
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub agent_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub model: Option<String>,
}

/// Request to launch the same task across multiple agents in parallel isolated worktrees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StartMultiAgentRequest {
    pub workspace_root: String,
    pub title: String,
    pub prompt: String,
    pub targets: Vec<MultiAgentTargetSpec>,
    #[serde(default)]
    pub worktree_base_policy: WorktreeBasePolicy,
    #[serde(default)]
    pub mode: AgentMode,
    #[serde(default)]
    pub approval_policy: AgentApprovalPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub gate_config: Option<SessionGateConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub entry_source: Option<String>,
}

/// Request to send an inline review comment ("change this like so") as a follow-up prompt
/// to the same agent session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineReviewCommentRequest {
    pub workspace_root: String,
    pub session_id: String,
    pub file_path: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub hunk_header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub diff_excerpt: Option<String>,
    pub comment: String,
}

/// Request to create a Pull/Merge Request from a session's worktree branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionCreatePrRequest {
    pub workspace_root: String,
    pub session_id: String,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default = "default_true")]
    pub push_branch: bool,
}

/// Real-time event broadcast by the Session Hub to the UI over `Channel<AgentSessionHubEvent>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentSessionHubEvent {
    SessionUpdated {
        session: Box<ManagedSessionSummary>,
    },
    TranscriptAppended {
        session_id: String,
        entry: AgentTranscriptEntry,
    },
    StreamDelta {
        session_id: String,
        channel: String,
        text: String,
    },
    ApprovalRequested {
        session_id: String,
        approval: Box<PendingSessionApproval>,
    },
    GatesUpdated {
        session_id: String,
        gates: SessionGateSuiteResult,
    },
    SessionDeleted {
        session_id: String,
    },
}

/// Formats an inline review comment into a clear, actionable follow-up prompt for the agent.
pub fn format_inline_review_prompt(req: &InlineReviewCommentRequest) -> String {
    let mut out = format!(
        "Inline review comment on `{}` (line {}):\n{}\n",
        req.file_path.trim(),
        req.line.max(1),
        req.comment.trim()
    );
    if let Some(header) = req
        .hunk_header
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(&format!("\nHunk: `{header}`\n"));
    }
    if let Some(excerpt) = req
        .diff_excerpt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(&format!("\n```diff\n{excerpt}\n```\n"));
    }
    out.push_str("\nPlease update the code in this worktree accordingly.");
    out
}

/// Persistent on-disk store for managed multi-agent sessions and global settings under
/// `<app_config_dir>/agent-sessions-hub/`.
#[derive(Debug, Clone)]
pub struct MultiSessionStore {
    root_dir: PathBuf,
}

impl MultiSessionStore {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn settings_path(&self) -> PathBuf {
        self.root_dir.join(HUB_SETTINGS_FILE_NAME)
    }

    fn workspace_dir(&self, workspace_root: &Path) -> PathBuf {
        self.root_dir.join(workspace_storage_hash(workspace_root))
    }

    fn session_file_path(&self, workspace_root: &Path, session_id: &str) -> DcResult<PathBuf> {
        validate_session_id(session_id)?;
        Ok(self
            .workspace_dir(workspace_root)
            .join(format!("{session_id}.json")))
    }

    fn index_file_path(&self, workspace_root: &Path) -> PathBuf {
        self.workspace_dir(workspace_root).join(HUB_INDEX_FILE_NAME)
    }

    pub fn load_settings(&self) -> DcResult<AgentSessionGlobalSettings> {
        let loaded: Option<AgentSessionGlobalSettings> = read_json_optional(&self.settings_path())?;
        Ok(loaded.unwrap_or_default().sanitized())
    }

    pub fn save_settings(
        &self,
        settings: &AgentSessionGlobalSettings,
    ) -> DcResult<AgentSessionGlobalSettings> {
        let clean = settings.clone().sanitized();
        atomic_write_json(&self.settings_path(), &clean)?;
        Ok(clean)
    }

    fn save_session_unlocked(&self, session: &ManagedAgentSession) -> DcResult<()> {
        validate_session_id(&session.id)?;
        let ws = Path::new(&session.workspace_root);
        let session_path = self.session_file_path(ws, &session.id)?;
        atomic_write_json(&session_path, session)?;

        let index_path = self.index_file_path(ws);
        let mut summaries: Vec<ManagedSessionSummary> =
            read_json_optional(&index_path)?.unwrap_or_default();
        summaries.retain(|s| s.id != session.id);
        summaries.push(ManagedSessionSummary::from(session));
        summaries.sort_by_key(|s| std::cmp::Reverse(s.updated_at_ms));
        atomic_write_json(&index_path, &summaries)?;
        Ok(())
    }

    pub fn save_session(&self, session: &ManagedAgentSession) -> DcResult<()> {
        let _guard = multi_session_store_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        self.save_session_unlocked(session)
    }

    pub fn load_session(
        &self,
        workspace_root: &Path,
        session_id: &str,
    ) -> DcResult<ManagedAgentSession> {
        let path = self.session_file_path(workspace_root, session_id)?;
        let loaded: Option<ManagedAgentSession> = read_json_optional(&path)?;
        loaded.ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Managed agent session not found: {session_id}"),
            )
        })
    }

    fn recover_interrupted_sessions_unlocked(
        &self,
        workspace_root: &Path,
        active_runtime_ids: &HashSet<String>,
    ) -> DcResult<Vec<ManagedAgentSession>> {
        let index_path = self.index_file_path(workspace_root);
        let summaries: Vec<ManagedSessionSummary> =
            read_json_optional(&index_path)?.unwrap_or_default();
        let mut recovered = Vec::new();
        let now = now_epoch_ms();

        for summary in summaries {
            if summary.status.is_active_run()
                && !active_runtime_ids.contains(&summary.id)
                && let Ok(mut full) = self.load_session(workspace_root, &summary.id)
            {
                if full.status.is_active_run() {
                    full.status = ManagedSessionStatus::Interrupted;
                    full.status_detail =
                        Some("Interrupted by IDE restart - resume to continue".to_string());
                    full.pending_approval = None;
                    full.updated_at_ms = now;
                    self.save_session_unlocked(&full)?;
                    recovered.push(full);
                } else {
                    // Reconcile stale index entry without clobbering completed session file.
                    self.save_session_unlocked(&full)?;
                }
            }
        }
        Ok(recovered)
    }

    /// Recovers any persisted sessions that were `Running` or `AwaitingApproval` before an IDE
    /// restart (i.e. not present in `active_runtime_ids`) by transitioning them atomically to
    /// `ManagedSessionStatus::Interrupted` while preserving their full transcript, worktree,
    /// cost, and gate history.
    pub fn recover_interrupted_sessions(
        &self,
        workspace_root: &Path,
        active_runtime_ids: &HashSet<String>,
    ) -> DcResult<Vec<ManagedAgentSession>> {
        let _guard = multi_session_store_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        self.recover_interrupted_sessions_unlocked(workspace_root, active_runtime_ids)
    }

    /// Lists managed session summaries for `workspace_root` (newest first), automatically
    /// reconciling any orphaned `Running`/`AwaitingApproval` sessions into `Interrupted`.
    pub fn list_sessions(
        &self,
        workspace_root: &Path,
        include_archived: bool,
        active_runtime_ids: &HashSet<String>,
    ) -> DcResult<Vec<ManagedSessionSummary>> {
        let _guard = multi_session_store_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _ = self.recover_interrupted_sessions_unlocked(workspace_root, active_runtime_ids)?;
        let index_path = self.index_file_path(workspace_root);
        let mut summaries: Vec<ManagedSessionSummary> =
            read_json_optional(&index_path)?.unwrap_or_default();
        if !include_archived {
            summaries.retain(|s| !s.archived && s.status != ManagedSessionStatus::Archived);
        }
        summaries.sort_by_key(|s| std::cmp::Reverse(s.updated_at_ms));
        Ok(summaries)
    }

    pub fn delete_session(&self, workspace_root: &Path, session_id: &str) -> DcResult<bool> {
        let _guard = multi_session_store_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let path = self.session_file_path(workspace_root, session_id)?;
        let existed = if path.is_file() {
            fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
            true
        } else {
            false
        };
        let index_path = self.index_file_path(workspace_root);
        if index_path.is_file() {
            let mut summaries: Vec<ManagedSessionSummary> =
                read_json_optional(&index_path)?.unwrap_or_default();
            let before = summaries.len();
            summaries.retain(|s| s.id != session_id);
            if summaries.len() != before {
                atomic_write_json(&index_path, &summaries)?;
            }
        }
        Ok(existed)
    }

    /// Enforces `max_concurrent_sessions`, `global_budget_usd`, and `global_budget_tokens`
    /// strictly in Rust before starting or resuming `additional_sessions`.
    pub fn check_start_limits(
        &self,
        workspace_root: &Path,
        active_runtime_ids: &HashSet<String>,
        additional_sessions: usize,
    ) -> DcResult<()> {
        let settings = self.load_settings()?;
        let active_count = active_runtime_ids.len();
        if active_count.saturating_add(additional_sessions) > settings.max_concurrent_sessions {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Concurrent session limit reached ({active_count} active, requesting +{additional_sessions}, max {})",
                    settings.max_concurrent_sessions
                ),
            ));
        }

        let summaries = self.list_sessions(workspace_root, false, active_runtime_ids)?;
        let total_cost_usd: f64 = summaries
            .iter()
            .filter(|s| s.cost_known)
            .map(|s| s.used_cost_usd)
            .sum();
        let total_tokens: u64 = summaries.iter().map(|s| s.used_tokens).sum();

        if let Some(max_usd) = settings.global_budget_usd
            && max_usd > 0.0
            && total_cost_usd >= max_usd
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Global session cost budget reached (${total_cost_usd:.4} / ${max_usd:.2}). Raise the limit in Agent Sessions Settings to start more sessions."
                ),
            ));
        }

        if let Some(max_tokens) = settings.global_budget_tokens
            && max_tokens > 0
            && total_tokens >= max_tokens
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Global session token budget reached ({total_tokens} / {max_tokens} tokens). Raise the limit in Agent Sessions Settings to start more sessions."
                ),
            ));
        }

        Ok(())
    }
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
