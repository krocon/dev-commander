//! Persistent Agent-Loop v2 session storage, budget/plan state models, and
//! message-level checkpoint rollback (`crates/dc-ai`).

use crate::agent::{
    AgentCheckpoint, AgentPlanStep, AgentSessionEngine, AgentToolCall, AgentToolKind, AiChangeSet,
};
use crate::models::{AiUsageMetrics, ChatMessage};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default token budget when no explicit override is supplied.
pub const DEFAULT_AGENT_BUDGET_MAX_TOKENS: u64 = 200_000;
/// Default cost ceiling in USD when pricing is known for the selected model.
pub const DEFAULT_AGENT_BUDGET_MAX_COST_USD: f64 = 2.00;
/// Default wall-clock runtime budget in seconds before asking the user to continue.
pub const DEFAULT_AGENT_BUDGET_MAX_DURATION_SECS: u64 = 600;
/// Default fraction of model context window at which older tool results are compacted.
pub const DEFAULT_COMPACTION_TRIGGER_RATIO: f64 = 0.75;

const SESSION_INDEX_FILE_NAME: &str = "index.json";

/// Execution mode for Agent-Loop v2.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentMode {
    #[default]
    Execute,
    Plan,
}

impl AgentMode {
    pub fn parse_optional(raw: Option<&str>) -> Self {
        match raw
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "plan" => Self::Plan,
            _ => Self::Execute,
        }
    }
}

/// Lifecycle state of the explicit Plan Mode state machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentPlanState {
    #[default]
    None,
    Planning,
    AwaitingApproval,
    Approved,
    Rejected,
}

/// Persisted lifecycle status of an agent session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentSessionStatus {
    #[default]
    Idle,
    Planning,
    AwaitingPlanApproval,
    Running,
    AwaitingApproval,
    BudgetPaused,
    Completed,
    Cancelled,
    Error,
}

/// Configurable token, cost, runtime, and compaction budget for Agent-Loop v2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentBudgetConfig {
    #[serde(default = "default_budget_max_tokens")]
    pub max_tokens: u64,
    #[serde(
        default = "default_budget_max_cost_usd",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional = nullable)]
    pub max_cost_usd: Option<f64>,
    #[serde(
        default = "default_budget_max_duration_secs",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional = nullable)]
    pub max_duration_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub context_window_override: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub compaction_trigger_ratio: Option<f64>,
}

fn default_budget_max_tokens() -> u64 {
    DEFAULT_AGENT_BUDGET_MAX_TOKENS
}

fn default_budget_max_cost_usd() -> Option<f64> {
    Some(DEFAULT_AGENT_BUDGET_MAX_COST_USD)
}

fn default_budget_max_duration_secs() -> Option<u64> {
    Some(DEFAULT_AGENT_BUDGET_MAX_DURATION_SECS)
}

impl Default for AgentBudgetConfig {
    fn default() -> Self {
        Self {
            max_tokens: DEFAULT_AGENT_BUDGET_MAX_TOKENS,
            max_cost_usd: Some(DEFAULT_AGENT_BUDGET_MAX_COST_USD),
            max_duration_secs: Some(DEFAULT_AGENT_BUDGET_MAX_DURATION_SECS),
            context_window_override: None,
            compaction_trigger_ratio: Some(DEFAULT_COMPACTION_TRIGGER_RATIO),
        }
    }
}

/// Live consumption snapshot streamed to the UI and persisted in session history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentBudgetStatus {
    pub used_tokens: u64,
    pub max_tokens: u64,
    pub used_cost_usd: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub max_cost_usd: Option<f64>,
    pub cost_known: bool,
    pub elapsed_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub max_duration_secs: Option<u64>,
    pub turns: usize,
    pub context_tokens_estimate: u64,
    pub context_window: u64,
    pub compactions_count: usize,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub thinking_tokens: u64,
}

impl AgentBudgetStatus {
    /// Checks whether any configured budget limit (tokens, cost, or elapsed runtime) is exceeded.
    pub fn exceeded_reason(&self) -> Option<String> {
        if self.max_tokens > 0 && self.used_tokens >= self.max_tokens {
            return Some(format!(
                "Token budget reached ({} / {} tokens)",
                self.used_tokens, self.max_tokens
            ));
        }
        if let Some(max_cost) = self.max_cost_usd
            && max_cost > 0.0
            && self.cost_known
            && self.used_cost_usd >= max_cost
        {
            return Some(format!(
                "Cost budget reached (${:.4} / ${:.2})",
                self.used_cost_usd, max_cost
            ));
        }
        if let Some(max_secs) = self.max_duration_secs
            && max_secs > 0
            && self.elapsed_secs >= max_secs
        {
            return Some(format!(
                "Runtime budget reached ({}s / {}s)",
                self.elapsed_secs, max_secs
            ));
        }
        None
    }
}

/// User response when the agent pauses on a budget threshold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentBudgetDecision {
    Extend {
        #[serde(default)]
        add_tokens: u64,
        #[serde(default)]
        add_cost_usd: Option<f64>,
        #[serde(default)]
        add_duration_secs: Option<u64>,
    },
    Abort,
}

/// User response when the agent pauses in Plan Mode awaiting plan approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentPlanDecision {
    Approve {
        #[serde(default)]
        modified_steps: Option<Vec<AgentPlanStep>>,
    },
    Revise {
        feedback: String,
    },
    Reject,
}

/// Kind of entry in the human-readable persisted session transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentTranscriptKind {
    User,
    Assistant,
    Thinking,
    ToolCall,
    Plan,
    Subagent,
    System,
}

/// Single persisted transcript item rendered in the Agent UI timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentTranscriptEntry {
    pub id: String,
    pub kind: AgentTranscriptKind,
    pub timestamp_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub arguments_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_preview: Option<String>,
}

/// Complete persisted Agent-Loop v2 session stored under `<app_config_dir>/agent-sessions/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAgentSession {
    pub id: String,
    pub workspace_root: String,
    pub title: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: AgentMode,
    #[serde(default)]
    pub plan_state: AgentPlanState,
    #[serde(default)]
    pub status: AgentSessionStatus,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub transcript: Vec<AgentTranscriptEntry>,
    #[serde(default)]
    pub plan: Vec<AgentPlanStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub proposed_plan_summary: Option<String>,
    #[serde(default)]
    pub tool_calls: Vec<AgentToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub change_set: Option<AiChangeSet>,
    #[serde(default)]
    pub usage: AiUsageMetrics,
    #[serde(default)]
    pub budget_config: AgentBudgetConfig,
    #[serde(default)]
    pub budget_status: AgentBudgetStatus,
    #[serde(default)]
    pub checkpoints: Vec<AgentCheckpoint>,
    #[serde(default)]
    pub blocked_tools: Vec<AgentToolKind>,
    #[serde(default)]
    pub touched_files: Vec<String>,
}

/// Lightweight metadata entry for listing persisted sessions in the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionSummary {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub status: AgentSessionStatus,
    pub mode: AgentMode,
    pub plan_state: AgentPlanState,
    pub turns: usize,
    pub used_tokens: u64,
    pub used_cost_usd: f64,
    pub cost_known: bool,
    pub message_count: usize,
    pub checkpoint_count: usize,
}

impl From<&PersistedAgentSession> for AgentSessionSummary {
    fn from(s: &PersistedAgentSession) -> Self {
        Self {
            id: s.id.clone(),
            title: s.title.clone(),
            workspace_root: s.workspace_root.clone(),
            created_at_ms: s.created_at_ms,
            updated_at_ms: s.updated_at_ms,
            status: s.status,
            mode: s.mode,
            plan_state: s.plan_state,
            turns: s.budget_status.turns,
            used_tokens: s.budget_status.used_tokens,
            used_cost_usd: s.budget_status.used_cost_usd,
            cost_known: s.budget_status.cost_known,
            message_count: s.transcript.len(),
            checkpoint_count: s.checkpoints.len(),
        }
    }
}

/// Outcome of rolling back a session + workspace files to a specific checkpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentRollbackResult {
    pub checkpoint_id: String,
    pub restored_files: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub session: Option<PersistedAgentSession>,
}

/// Computes a deterministic, traversal-free hex hash identifying a workspace root directory.
pub fn workspace_storage_hash(workspace_root: &Path) -> String {
    let canonical =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let normalized = canonical.to_string_lossy().replace('\\', "/");
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Validates a session identifier so it can safely be used as a JSON filename stem.
pub fn validate_session_id(session_id: &str) -> DcResult<()> {
    let trimmed = session_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 96
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid agent session ID '{session_id}'"),
        ));
    }
    Ok(())
}

pub(crate) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Persistent on-disk store for Agent-Loop v2 sessions under `<app_config_dir>/agent-sessions/`.
#[derive(Debug, Clone)]
pub struct AgentSessionStore {
    root_dir: PathBuf,
}

impl AgentSessionStore {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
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
        self.workspace_dir(workspace_root)
            .join(SESSION_INDEX_FILE_NAME)
    }

    /// Atomically persists `session` and updates the workspace session index.
    pub fn save_session(&self, session: &PersistedAgentSession) -> DcResult<()> {
        validate_session_id(&session.id)?;
        let ws = Path::new(&session.workspace_root);
        let session_path = self.session_file_path(ws, &session.id)?;
        atomic_write_json(&session_path, session)?;

        let index_path = self.index_file_path(ws);
        let mut summaries: Vec<AgentSessionSummary> =
            read_json_optional(&index_path)?.unwrap_or_default();
        summaries.retain(|s| s.id != session.id);
        summaries.push(AgentSessionSummary::from(session));
        summaries.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
        atomic_write_json(&index_path, &summaries)?;
        Ok(())
    }

    /// Loads a full persisted session from disk by workspace and session ID.
    pub fn load_session(
        &self,
        workspace_root: &Path,
        session_id: &str,
    ) -> DcResult<PersistedAgentSession> {
        let path = self.session_file_path(workspace_root, session_id)?;
        let loaded: Option<PersistedAgentSession> = read_json_optional(&path)?;
        loaded.ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Persisted agent session not found: {session_id}"),
            )
        })
    }

    /// Lists all persisted session summaries for `workspace_root`, newest first.
    pub fn list_sessions(&self, workspace_root: &Path) -> DcResult<Vec<AgentSessionSummary>> {
        let index_path = self.index_file_path(workspace_root);
        let mut summaries: Vec<AgentSessionSummary> =
            read_json_optional(&index_path)?.unwrap_or_default();
        summaries.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
        Ok(summaries)
    }

    /// Deletes a persisted session and updates the workspace index.
    pub fn delete_session(&self, workspace_root: &Path, session_id: &str) -> DcResult<bool> {
        let path = self.session_file_path(workspace_root, session_id)?;
        let existed = if path.is_file() {
            fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
            true
        } else {
            false
        };

        let index_path = self.index_file_path(workspace_root);
        if index_path.is_file() {
            let mut summaries: Vec<AgentSessionSummary> =
                read_json_optional(&index_path)?.unwrap_or_default();
            let before = summaries.len();
            summaries.retain(|s| s.id != session_id);
            if summaries.len() != before {
                atomic_write_json(&index_path, &summaries)?;
            }
        }
        Ok(existed)
    }

    /// Restores disk files recorded in `checkpoint_id` AND every subsequent checkpoint of the
    /// session in reverse chronological order (`cp_n -> ... -> cp_target`), removing files
    /// created in later turns (`existed_before: false`) and rewinding the persisted session's
    /// protocol history & transcript back to the exact message point captured by `checkpoint_id`.
    pub fn rollback_to_checkpoint(
        &self,
        engine: &AgentSessionEngine,
        session_id: Option<&str>,
        checkpoint_id: &str,
    ) -> DcResult<AgentRollbackResult> {
        let target_checkpoint = engine.get_checkpoint(checkpoint_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Agent checkpoint not found: {checkpoint_id}"),
            )
        })?;

        let effective_session_id = session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| target_checkpoint.session_id.clone());

        let mut loaded_session = effective_session_id
            .as_deref()
            .and_then(|sid| self.load_session(engine.workspace_root(), sid).ok());

        let mut restored_paths: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();

        if let Some(ref mut sess) = loaded_session {
            if let Some(target_idx) = sess
                .checkpoints
                .iter()
                .position(|cp| cp.id == checkpoint_id)
            {
                // Unwind ALL checkpoints from the latest back down to `target_idx` (inclusive)
                // in strict reverse order — including any apply checkpoints recorded in `engine`
                // at/after `target_checkpoint` that were not yet persisted into `sess.checkpoints`
                // (for example if an apply ran concurrently with session persistence).
                let mut seen_ids: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                let mut unwind_ids: Vec<String> = Vec::new();

                for cp in engine.list_checkpoints() {
                    let belongs_to_session = cp.session_id.is_none()
                        || cp.session_id.as_deref() == effective_session_id.as_deref();
                    if belongs_to_session
                        && cp.id != checkpoint_id
                        && cp.created_at_ms >= target_checkpoint.created_at_ms
                        && !sess.checkpoints[target_idx..]
                            .iter()
                            .any(|sc| sc.id == cp.id)
                        && seen_ids.insert(cp.id.clone())
                    {
                        unwind_ids.push(cp.id);
                    }
                }

                for cp in sess.checkpoints[target_idx..].iter().rev() {
                    if seen_ids.insert(cp.id.clone()) {
                        unwind_ids.push(cp.id.clone());
                    }
                }

                for cp_id in &unwind_ids {
                    if let Some(cp_rec) = engine.get_checkpoint(cp_id) {
                        engine.restore_checkpoint(cp_id)?;
                        for f in &cp_rec.files {
                            restored_paths.insert(f.relative_path.clone());
                        }
                    }
                }

                // Truncate protocol history, transcript, and checkpoints cleanly to the target point.
                if let Some(hist_len) = target_checkpoint.history_len
                    && sess.messages.len() > hist_len
                {
                    sess.messages.truncate(hist_len);
                }
                if let Some(trans_len) = target_checkpoint.transcript_len
                    && sess.transcript.len() > trans_len
                {
                    sess.transcript.truncate(trans_len);
                }
                sess.checkpoints.truncate(target_idx);
            } else {
                // Target checkpoint not yet indexed in `sess.checkpoints` — unwind any session
                // checkpoints (and engine checkpoints for this session) strictly newer than
                // `target_checkpoint`, then restore `target_checkpoint`.
                let mut seen_ids: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                let mut later_ids: Vec<String> = Vec::new();
                for cp in engine.list_checkpoints() {
                    let belongs_to_session = cp.session_id.is_none()
                        || cp.session_id.as_deref() == effective_session_id.as_deref();
                    if belongs_to_session
                        && cp.id != checkpoint_id
                        && cp.created_at_ms >= target_checkpoint.created_at_ms
                        && seen_ids.insert(cp.id.clone())
                    {
                        later_ids.push(cp.id);
                    }
                }
                for cp in sess
                    .checkpoints
                    .iter()
                    .rev()
                    .filter(|cp| cp.created_at_ms >= target_checkpoint.created_at_ms)
                {
                    if cp.id != checkpoint_id && seen_ids.insert(cp.id.clone()) {
                        later_ids.push(cp.id.clone());
                    }
                }
                for cp_id in &later_ids {
                    if let Some(cp_rec) = engine.get_checkpoint(cp_id) {
                        engine.restore_checkpoint(cp_id)?;
                        for f in &cp_rec.files {
                            restored_paths.insert(f.relative_path.clone());
                        }
                    }
                }
                engine.restore_checkpoint(checkpoint_id)?;
                for f in &target_checkpoint.files {
                    restored_paths.insert(f.relative_path.clone());
                }
                if let Some(hist_len) = target_checkpoint.history_len
                    && sess.messages.len() > hist_len
                {
                    sess.messages.truncate(hist_len);
                }
                if let Some(trans_len) = target_checkpoint.transcript_len
                    && sess.transcript.len() > trans_len
                {
                    sess.transcript.truncate(trans_len);
                }
                sess.checkpoints
                    .retain(|cp| cp.created_at_ms < target_checkpoint.created_at_ms);
            }

            sess.change_set = None;
            sess.status = AgentSessionStatus::Idle;
            sess.updated_at_ms = now_epoch_ms();
            self.save_session(sess)?;
        } else {
            let mut later_ids: Vec<String> = Vec::new();
            for cp in engine.list_checkpoints() {
                let belongs_to_session = cp.session_id.is_none()
                    || cp.session_id.as_deref() == effective_session_id.as_deref();
                if belongs_to_session
                    && cp.id != checkpoint_id
                    && cp.created_at_ms >= target_checkpoint.created_at_ms
                {
                    later_ids.push(cp.id);
                }
            }
            for cp_id in &later_ids {
                if let Some(cp_rec) = engine.get_checkpoint(cp_id) {
                    engine.restore_checkpoint(cp_id)?;
                    for f in &cp_rec.files {
                        restored_paths.insert(f.relative_path.clone());
                    }
                }
            }
            let count = engine.restore_checkpoint(checkpoint_id)?;
            for f in &target_checkpoint.files {
                restored_paths.insert(f.relative_path.clone());
            }
            if restored_paths.is_empty() && count > 0 {
                return Ok(AgentRollbackResult {
                    checkpoint_id: checkpoint_id.to_string(),
                    restored_files: count,
                    session: None,
                });
            }
        }

        Ok(AgentRollbackResult {
            checkpoint_id: checkpoint_id.to_string(),
            restored_files: restored_paths.len(),
            session: loaded_session,
        })
    }
}
