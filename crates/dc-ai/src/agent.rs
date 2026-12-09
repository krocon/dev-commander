//! Autonomous IDE Agent Mode, Multi-File AI Editing, AI Code Review, Doc Gen,
//! Terminal AI Agent, and Codebase Q&A with `.dcaiignore` & secret redaction (`crates/dc-ai`).

use crate::agent_session::{AgentBudgetStatus, workspace_storage_hash};
use crate::models::{ContextBundle, ContextItem, redact_secrets_in_text};
use crate::sandbox::{SandboxStatus, detect_sandbox_status};
use dc_core::{
    DcError, DcErrorCode, DcResult, HistoryAction, LocalHistoryStore, atomic_write_bytes,
    atomic_write_json, read_json_optional,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// File name of the workspace AI exclusion file (`.gitignore`-like patterns).
pub const DCAIIGNORE_FILE_NAME: &str = ".dcaiignore";

/// Alternate workspace AI exclusion file supported alongside `.dcaiignore`.
pub const AIIGNORE_FILE_NAME: &str = ".aiignore";

#[cfg(test)]
const MAX_QA_FILES: usize = 500;
#[cfg(test)]
const MAX_QA_FILE_BYTES: usize = 256 * 1024;
#[cfg(test)]
const MAX_QA_CITATIONS: usize = 8;

static ID_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn next_id(prefix: &str) -> String {
    let seq = ID_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{seq}")
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Approval policy controlling when the autonomous IDE agent requires explicit user confirmation.
///
/// - `Ask` (default): requires explicit user approval before every edit and command.
/// - `Allowlist`: auto-approves safe edits and shell commands matching explicit non-shell prefixes,
///   **only when an OS sandbox is active**.
/// - `Auto`: auto-approves edits and shell commands inside the workspace, **only when an OS sandbox
///   is active**; automatically downgrades to `Ask` whenever the sandbox is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ts_rs::TS)]
pub enum AgentApprovalPolicy {
    #[default]
    #[serde(
        rename = "ask",
        alias = "askEvery",
        alias = "askBeforeEveryEditAndCommand"
    )]
    Ask,
    #[serde(
        rename = "allowlist",
        alias = "autoSafeAskCommands",
        alias = "autoApproveSafeAskCommands"
    )]
    Allowlist,
    #[serde(
        rename = "auto",
        alias = "supervisedWorkspace",
        alias = "supervisedWorkspaceOnly"
    )]
    Auto,
}

/// Default read-only / test / lint command prefixes permitted under [`AgentApprovalPolicy::Allowlist`]
/// when the host OS sandbox is active.
pub const DEFAULT_COMMAND_ALLOWLIST_PREFIXES: &[&str] = &[
    "cargo test",
    "cargo check",
    "cargo clippy",
    "pnpm test",
    "pnpm lint",
    "pnpm build",
    "git status",
    "git diff",
    "git log",
];

const FORBIDDEN_ALLOWLIST_INTERPRETERS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "csh",
    "tcsh",
    "ash",
    "cmd",
    "powershell",
    "pwsh",
    "osascript",
    "eval",
    "exec",
    "env",
    "sudo",
    "su",
    "doas",
    "xargs",
    "python",
    "python3",
    "node",
    "perl",
    "ruby",
];

fn normalize_program_basename(program: &str) -> String {
    let base = Path::new(program.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program.trim())
        .to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            return stripped.to_string();
        }
    }
    base
}

fn contains_shell_metacharacters(token: &str) -> bool {
    token.contains(';')
        || token.contains('|')
        || token.contains('&')
        || token.contains('`')
        || token.contains("$(")
        || token.contains('>')
        || token.contains('<')
        || token.contains('\n')
        || token.contains('\r')
        || token.contains('\0')
}

/// Returns `true` iff `(program, args)` matches one of `allowlist_prefixes` on token boundaries,
/// does not invoke a shell/script interpreter, and contains no shell chaining metacharacters.
pub fn command_matches_allowlist(
    program: &str,
    args: &[String],
    allowlist_prefixes: &[String],
) -> bool {
    let prog_trimmed = program.trim();
    if prog_trimmed.is_empty()
        || prog_trimmed.contains('/')
        || prog_trimmed.contains('\\')
        || contains_shell_metacharacters(prog_trimmed)
    {
        return false;
    }
    let prog_base = normalize_program_basename(prog_trimmed);
    if prog_base.is_empty() || FORBIDDEN_ALLOWLIST_INTERPRETERS.contains(&prog_base.as_str()) {
        return false;
    }
    if args.iter().any(|a| contains_shell_metacharacters(a)) {
        return false;
    }

    let mut tokens = Vec::with_capacity(1 + args.len());
    tokens.push(prog_base);
    for arg in args {
        tokens.push(arg.trim().to_ascii_lowercase());
    }

    for entry in allowlist_prefixes {
        let prefix_tokens: Vec<String> = entry
            .split_whitespace()
            .map(|t| t.to_ascii_lowercase())
            .collect();
        if prefix_tokens.is_empty() {
            continue;
        }
        if FORBIDDEN_ALLOWLIST_INTERPRETERS.contains(&prefix_tokens[0].as_str()) {
            continue;
        }
        if tokens.len() >= prefix_tokens.len() && tokens[..prefix_tokens.len()] == prefix_tokens[..]
        {
            return true;
        }
    }
    false
}

/// Curated IDE tools available to the autonomous agent loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentToolKind {
    ReadFile,
    SearchWorkspace,
    ListSymbols,
    GetDiagnostics,
    ProposeEdit,
    EditFile,
    WriteFile,
    Grep,
    Glob,
    FindReferences,
    GoToDefinition,
    RenameSymbol,
    GitStatus,
    GitDiff,
    RunTests,
    RunShellCommand,
    GetCommandOutput,
    StopCommand,
    SubagentTask,
    SubmitPlan,
    ProposeMemory,
    McpTool,
}

impl AgentToolKind {
    /// Returns `true` for inspection-only tools that never mutate files or execute external commands.
    pub fn is_read_only(self) -> bool {
        matches!(
            self,
            Self::ReadFile
                | Self::SearchWorkspace
                | Self::ListSymbols
                | Self::GetDiagnostics
                | Self::Grep
                | Self::Glob
                | Self::FindReferences
                | Self::GoToDefinition
                | Self::GitStatus
                | Self::GitDiff
                | Self::GetCommandOutput
                | Self::SubagentTask
                | Self::SubmitPlan
                | Self::ProposeMemory
        )
    }

    /// Returns `true` if this tool modifies files/review queue or runs commands.
    pub fn is_mutating_or_exec(self) -> bool {
        !self.is_read_only()
    }

    /// Returns `true` if this tool executes shell commands, git subprocesses, tests, LSP rename,
    /// or external MCP tools and is therefore forbidden when the workspace is in Restricted Mode.
    pub fn requires_workspace_trust(self) -> bool {
        matches!(
            self,
            Self::RunShellCommand
                | Self::StopCommand
                | Self::McpTool
                | Self::RunTests
                | Self::GitStatus
                | Self::GitDiff
                | Self::RenameSymbol
        )
    }
}

/// Execution status of a single step in an agent plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentStepStatus {
    Pending,
    InProgress,
    Completed,
    Skipped,
    Failed,
    Cancelled,
}

/// Visible step in the autonomous agent's execution plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentPlanStep {
    pub id: String,
    pub title: String,
    pub status: AgentStepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tool: Option<AgentToolKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
}

/// Structured record of a single IDE tool invocation issued by the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolCall {
    pub id: String,
    pub tool: AgentToolKind,
    pub arguments: Value,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub blocked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_preview: Option<String>,
    /// Concrete command string or unified diff preview presented in the UI approval gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub approval_preview: Option<String>,
}

/// Review state of a proposed file patch or individual diff hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum PatchReviewStatus {
    Pending,
    Accepted,
    Rejected,
    Edited,
}

/// Individual reviewable hunk inside an [`AiFilePatch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiPatchHunk {
    pub id: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub old_text: String,
    pub new_text: String,
    pub status: PatchReviewStatus,
}

/// Proposed edit for a single workspace file inside an [`AiChangeSet`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiFilePatch {
    pub file_path: String,
    pub original_content: String,
    pub proposed_content: String,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub hunks: Vec<AiPatchHunk>,
    pub status: PatchReviewStatus,
    /// `true` when an external agent (e.g. ACP `fs/write_text_file`) already wrote
    /// `proposed_content` to disk prior to user review, so Reject/Revert/Partial-Hunk
    /// decisions must rewrite (or remove) the file on disk and checkpoints must snapshot
    /// `original_content` (pre-write) instead of the already-mutated disk file.
    #[serde(default)]
    pub pre_applied_on_disk: bool,
    /// Pre-write existence flag for `pre_applied_on_disk` patches (`Some(false)` means the
    /// external agent created a brand-new file that must be removed on Reject/Restore).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub existed_before: Option<bool>,
}

impl AiFilePatch {
    /// Builds a structured file patch with deterministic diff hunks between `original` and `proposed`.
    pub fn from_contents(
        file_path: impl Into<String>,
        original: impl Into<String>,
        proposed: impl Into<String>,
    ) -> Self {
        let original_content = original.into();
        let proposed_content = proposed.into();
        let hunks = compute_patch_hunks(&original_content, &proposed_content);
        let mut added_lines = 0usize;
        let mut removed_lines = 0usize;
        for hunk in &hunks {
            added_lines = added_lines.saturating_add(hunk.new_lines as usize);
            removed_lines = removed_lines.saturating_add(hunk.old_lines as usize);
        }
        Self {
            file_path: file_path.into(),
            original_content,
            proposed_content,
            added_lines,
            removed_lines,
            hunks,
            status: PatchReviewStatus::Pending,
            pre_applied_on_disk: false,
            existed_before: None,
        }
    }

    /// Updates a single hunk's review status and recomputes the file-level status.
    pub fn set_hunk_status(&mut self, hunk_id: &str, status: PatchReviewStatus) -> bool {
        let mut found = false;
        for hunk in &mut self.hunks {
            if hunk.id == hunk_id {
                hunk.status = status;
                found = true;
            }
        }
        if found {
            self.recompute_status_from_hunks();
        }
        found
    }

    /// Applies `status` to the file and every hunk within it.
    pub fn set_all_status(&mut self, status: PatchReviewStatus) {
        self.status = status;
        for hunk in &mut self.hunks {
            hunk.status = status;
        }
    }

    /// Returns `true` if the file has any accepted (or manually edited) change to write.
    pub fn has_accepted_changes(&self) -> bool {
        if self.hunks.is_empty() {
            return matches!(
                self.status,
                PatchReviewStatus::Accepted | PatchReviewStatus::Edited
            ) && self.original_content != self.proposed_content;
        }
        self.hunks.iter().any(|h| {
            matches!(
                h.status,
                PatchReviewStatus::Accepted | PatchReviewStatus::Edited
            )
        })
    }

    /// Materializes the final file contents with only accepted/edited hunks applied.
    pub fn materialize_accepted_content(&self) -> String {
        if self.hunks.is_empty() {
            return if matches!(
                self.status,
                PatchReviewStatus::Accepted | PatchReviewStatus::Edited
            ) {
                self.proposed_content.clone()
            } else {
                self.original_content.clone()
            };
        }

        if self.hunks.iter().all(|h| {
            matches!(
                h.status,
                PatchReviewStatus::Accepted | PatchReviewStatus::Edited
            )
        }) {
            return self.proposed_content.clone();
        }

        if !self.has_accepted_changes() {
            return self.original_content.clone();
        }

        let orig_lines: Vec<&str> = split_preserving_lines(&self.original_content);
        let mut out = String::with_capacity(self.proposed_content.len());
        let mut cursor: usize = 0;

        for hunk in &self.hunks {
            let start_idx = (hunk.old_start.saturating_sub(1)) as usize;
            let end_idx = start_idx
                .saturating_add(hunk.old_lines as usize)
                .min(orig_lines.len());
            if start_idx > cursor && cursor < orig_lines.len() {
                for line in &orig_lines[cursor..start_idx.min(orig_lines.len())] {
                    out.push_str(line);
                }
            }

            if matches!(
                hunk.status,
                PatchReviewStatus::Accepted | PatchReviewStatus::Edited
            ) {
                out.push_str(&hunk.new_text);
            } else {
                out.push_str(&hunk.old_text);
            }
            cursor = end_idx;
        }

        if cursor < orig_lines.len() {
            for line in &orig_lines[cursor..] {
                out.push_str(line);
            }
        }
        out
    }

    fn recompute_status_from_hunks(&mut self) {
        if self.hunks.is_empty() {
            return;
        }
        if self
            .hunks
            .iter()
            .all(|h| h.status == PatchReviewStatus::Accepted)
        {
            self.status = PatchReviewStatus::Accepted;
        } else if self
            .hunks
            .iter()
            .all(|h| h.status == PatchReviewStatus::Rejected)
        {
            self.status = PatchReviewStatus::Rejected;
        } else if self
            .hunks
            .iter()
            .all(|h| h.status == PatchReviewStatus::Pending)
        {
            self.status = PatchReviewStatus::Pending;
        } else {
            self.status = PatchReviewStatus::Edited;
        }
    }
}

/// Atomic multi-file AI change set managed by the AI Diff Review queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiChangeSet {
    pub id: String,
    pub title: String,
    pub description: String,
    pub created_at_ms: u64,
    pub files: Vec<AiFilePatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub checkpoint_id: Option<String>,
}

impl AiChangeSet {
    pub fn new(
        title: impl Into<String>,
        description: impl Into<String>,
        files: Vec<AiFilePatch>,
    ) -> Self {
        Self {
            id: next_id("changeset"),
            title: title.into(),
            description: description.into(),
            created_at_ms: current_epoch_ms(),
            files,
            checkpoint_id: None,
        }
    }

    /// Sets the review status of every hunk in the matching file.
    pub fn set_file_status(&mut self, file_path: &str, status: PatchReviewStatus) -> bool {
        let normalized = normalize_rel_path_str(file_path);
        for file in &mut self.files {
            if normalize_rel_path_str(&file.file_path) == normalized {
                file.set_all_status(status);
                return true;
            }
        }
        false
    }

    /// Sets the review status of a single hunk inside `file_path`.
    pub fn set_hunk_status(
        &mut self,
        file_path: &str,
        hunk_id: &str,
        status: PatchReviewStatus,
    ) -> bool {
        let normalized = normalize_rel_path_str(file_path);
        for file in &mut self.files {
            if normalize_rel_path_str(&file.file_path) == normalized {
                return file.set_hunk_status(hunk_id, status);
            }
        }
        false
    }

    /// Marks every file and hunk in the change set as [`PatchReviewStatus::Accepted`].
    pub fn accept_all(&mut self) {
        for file in &mut self.files {
            file.set_all_status(PatchReviewStatus::Accepted);
        }
    }

    /// Marks every file and hunk in the change set as [`PatchReviewStatus::Rejected`].
    pub fn reject_all(&mut self) {
        for file in &mut self.files {
            file.set_all_status(PatchReviewStatus::Rejected);
        }
    }
}

/// Individual file state captured inside an [`AgentCheckpoint`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentCheckpointFile {
    pub relative_path: String,
    pub existed_before: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub snapshot_id: Option<String>,
}

/// Named Local-History-backed persistent checkpoint created before an agent applies edits
/// or at message boundaries for per-message rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentCheckpoint {
    pub id: String,
    pub label: String,
    pub created_at_ms: u64,
    pub files: Vec<AgentCheckpointFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub history_len: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub transcript_len: Option<usize>,
}

/// Streaming event emitted by the agent loop over IPC channels to the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentEvent {
    PlanUpdated {
        steps: Vec<AgentPlanStep>,
    },
    PlanApprovalRequested {
        summary: String,
        steps: Vec<AgentPlanStep>,
    },
    PlanApproved {
        steps: Vec<AgentPlanStep>,
    },
    StepStatusChanged {
        step_id: String,
        status: AgentStepStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        detail: Option<String>,
    },
    ToolCallArgumentsDelta {
        call_id: String,
        tool_name: String,
        arguments_delta: String,
    },
    ToolCallStarted {
        call: AgentToolCall,
    },
    ToolCallRequested {
        call: AgentToolCall,
    },
    ToolCallCompleted {
        call: AgentToolCall,
    },
    ToolCallBlocked {
        call_id: String,
        tool: AgentToolKind,
        reason: String,
    },
    ChangeSetProposed {
        change_set: AiChangeSet,
    },
    MemoryProposed {
        proposal: crate::memory::MemoryProposal,
    },
    CheckpointCreated {
        checkpoint: AgentCheckpoint,
    },
    MessageDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    BudgetUpdated {
        status: AgentBudgetStatus,
    },
    BudgetExceeded {
        reason: String,
        status: AgentBudgetStatus,
    },
    ContextCompacted {
        compacted_blocks: usize,
        saved_tokens: usize,
    },
    SubagentStarted {
        call_id: String,
        prompt: String,
    },
    SubagentCompleted {
        call_id: String,
        summary: String,
    },
    SessionPersisted {
        session_id: String,
    },
    Completed {
        summary: String,
    },
    Cancelled {
        reason: String,
    },
    Error {
        message: String,
    },
}

/// Parsed `.dcaiignore` exclusion rules protecting sensitive files from AI context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiIgnoreRules {
    patterns: Vec<IgnorePattern>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IgnorePattern {
    pattern: String,
    negated: bool,
    dir_only: bool,
}

impl AiIgnoreRules {
    /// Parses `.dcaiignore` file content into matchable rules.
    pub fn parse(content: &str) -> Self {
        let mut patterns = Vec::new();
        for raw_line in content.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (negated, rest) = match trimmed.strip_prefix('!') {
                Some(after) => (true, after.trim()),
                None => (false, trimmed),
            };
            if rest.is_empty() {
                continue;
            }
            let dir_only = rest.ends_with('/');
            let normalized = rest
                .trim_start_matches("./")
                .trim_start_matches('/')
                .trim_end_matches('/')
                .replace('\\', "/");
            if !normalized.is_empty() {
                patterns.push(IgnorePattern {
                    pattern: normalized,
                    negated,
                    dir_only,
                });
            }
        }
        Self { patterns }
    }

    /// Loads `<workspace_root>/.aiignore` and `<workspace_root>/.dcaiignore` if present;
    /// returns empty rules if neither exists.
    pub fn load_from_workspace(workspace_root: &Path) -> DcResult<Self> {
        let mut combined = String::new();
        for file_name in [AIIGNORE_FILE_NAME, DCAIIGNORE_FILE_NAME] {
            let ignore_path = workspace_root.join(file_name);
            if ignore_path.is_file() {
                let content = fs::read_to_string(&ignore_path)
                    .map_err(|err| DcError::from_io(err, &ignore_path))?;
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&content);
            }
        }
        if combined.is_empty() {
            return Ok(Self::default());
        }
        Ok(Self::parse(&combined))
    }

    /// Returns `true` if `relative_path` is excluded by the `.dcaiignore` rules.
    pub fn is_ignored(&self, relative_path: &str) -> bool {
        let normalized = normalize_rel_path_str(relative_path);
        if normalized.is_empty() {
            return false;
        }
        let mut ignored = false;
        for rule in &self.patterns {
            if rule_matches_path(rule, &normalized) {
                ignored = !rule.negated;
            }
        }
        ignored
    }
}

fn rule_matches_path(rule: &IgnorePattern, normalized_path: &str) -> bool {
    if rule.dir_only {
        if normalized_path == rule.pattern
            || normalized_path
                .strip_prefix(&rule.pattern)
                .is_some_and(|rest| rest.starts_with('/'))
        {
            return true;
        }
        // Check any parent directory segment matches the pattern.
        let segments: Vec<&str> = normalized_path.split('/').collect();
        for idx in 0..segments.len().saturating_sub(1) {
            if glob_match(&rule.pattern, segments[idx]) {
                return true;
            }
            let prefix = segments[..=idx].join("/");
            if glob_match(&rule.pattern, &prefix) {
                return true;
            }
        }
        return false;
    }

    if !rule.pattern.contains('/') {
        // Basename or any path segment match (gitignore semantics).
        if let Some(file_name) = normalized_path.rsplit('/').next()
            && glob_match(&rule.pattern, file_name)
        {
            return true;
        }
        for segment in normalized_path.split('/') {
            if glob_match(&rule.pattern, segment) {
                return true;
            }
        }
    }

    glob_match(&rule.pattern, normalized_path)
}

pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_slice(&p, &t)
}

fn glob_match_slice(pattern: &[char], text: &[char]) -> bool {
    // O(P * T) dynamic programming matcher to guarantee zero exponential ReDoS backtracking.
    let p_len = pattern.len();
    let t_len = text.len();
    let mut dp = vec![vec![false; t_len + 1]; p_len + 1];
    dp[p_len][t_len] = true;

    for pi in (0..p_len).rev() {
        let is_double_star = pi + 1 < p_len && pattern[pi] == '*' && pattern[pi + 1] == '*';
        if is_double_star {
            let next_pi = if pi + 2 < p_len && pattern[pi + 2] == '/' {
                pi + 3
            } else {
                pi + 2
            };
            // `**` (or `**/`) matches 0..=remaining characters in `text`.
            let mut suffix_any = false;
            for ti in (0..=t_len).rev() {
                if dp[next_pi][ti] {
                    suffix_any = true;
                }
                dp[pi][ti] = suffix_any;
            }
            continue;
        }

        match pattern[pi] {
            '*' => {
                // Single `*` matches zero or more non-'/' characters.
                for ti in (0..=t_len).rev() {
                    let match_empty = dp[pi + 1][ti];
                    let match_one = ti < t_len && text[ti] != '/' && dp[pi][ti + 1];
                    dp[pi][ti] = match_empty || match_one;
                }
            }
            '?' => {
                for ti in 0..t_len {
                    if text[ti] != '/' {
                        dp[pi][ti] = dp[pi + 1][ti + 1];
                    }
                }
            }
            ch => {
                for ti in 0..t_len {
                    if text[ti] == ch {
                        dp[pi][ti] = dp[pi + 1][ti + 1];
                    }
                }
            }
        }
    }

    dp[0][0]
}

/// Redacts AWS, GitHub, OpenAI, Anthropic, Google, Slack, generic bearer/key tokens,
/// and PEM private key blocks from `input`. Returns `(redacted_text, redaction_count)`.
pub fn redact_agent_secrets(input: &str) -> (String, usize) {
    let mut count = 0usize;

    // 1. Redact multi-line PEM private key blocks completely.
    let (after_pem, pem_count) = redact_pem_blocks(input);
    count = count.saturating_add(pem_count);

    // 2. Redact AWS access keys, GitHub tokens, OpenAI/Anthropic/Google/Slack tokens, and labeled secrets.
    let (after_tokens, token_count) = redact_structured_tokens(&after_pem);
    count = count.saturating_add(token_count);

    // 3. Pass through the base crate redactor as a final defense-in-depth layer.
    let final_text = redact_secrets_in_text(&after_tokens);
    if final_text != after_tokens {
        count = count.saturating_add(1);
    }

    (final_text, count)
}

fn redact_pem_blocks(input: &str) -> (String, usize) {
    const BEGIN_PREFIX: &str = "-----BEGIN ";
    const PRIVATE_KEY_MARKER: &str = "PRIVATE KEY-----";
    const END_PREFIX: &str = "-----END ";

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut count = 0usize;

    while let Some(start_idx) = rest.find(BEGIN_PREFIX) {
        let candidate = &rest[start_idx..];
        let header_end = candidate.find('\n').unwrap_or(candidate.len());
        let header_line = &candidate[..header_end];

        if header_line.contains(PRIVATE_KEY_MARKER) {
            out.push_str(&rest[..start_idx]);
            out.push_str("[REDACTED_PEM_KEY]");
            count = count.saturating_add(1);

            if let Some(end_marker_pos) = candidate.find(END_PREFIX) {
                let after_end_prefix = &candidate[end_marker_pos..];
                let end_line_len = after_end_prefix
                    .find('\n')
                    .map(|idx| idx + 1)
                    .unwrap_or(after_end_prefix.len());
                rest = &after_end_prefix[end_line_len..];
            } else {
                // Unterminated PEM private key block: scrub remainder of text safely.
                rest = "";
            }
        } else {
            let advance = start_idx + BEGIN_PREFIX.len();
            out.push_str(&rest[..advance]);
            rest = &rest[advance..];
        }
    }
    out.push_str(rest);
    (out, count)
}

fn redact_structured_tokens(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut count = 0usize;

    while !rest.is_empty() {
        if let Some((prefix_len, after_prefix)) = match_extended_secret_prefix(rest) {
            out.push_str(&rest[..prefix_len]);
            let token_len = after_prefix
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';' | ')' | ']' | '}')
                })
                .unwrap_or(after_prefix.len());
            if token_len > 0 {
                out.push_str("[REDACTED]");
                count = count.saturating_add(1);
                rest = &after_prefix[token_len..];
            } else {
                rest = after_prefix;
            }
            continue;
        }

        if let Some(aws_len) = match_aws_access_key_id(rest) {
            out.push_str("[REDACTED]");
            count = count.saturating_add(1);
            rest = &rest[aws_len..];
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }

    (out, count)
}

fn match_aws_access_key_id(text: &str) -> Option<usize> {
    if !(text.starts_with("AKIA") || text.starts_with("ASIA")) {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    let is_key_chars = bytes[..20]
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if !is_key_chars {
        return None;
    }
    if let Some(&next) = bytes.get(20)
        && (next.is_ascii_alphanumeric() || next == b'_')
    {
        return None;
    }
    Some(20)
}

fn match_extended_secret_prefix(text: &str) -> Option<(usize, &str)> {
    const LABELED: &[&str] = &[
        "AWS_SECRET_ACCESS_KEY=",
        "aws_secret_access_key=",
        "OPENAI_API_KEY=",
        "ANTHROPIC_API_KEY=",
        "GITHUB_TOKEN=",
        "Bearer ",
        "bearer ",
        "x-api-key: ",
        "x-goog-api-key: ",
        "api_key=",
        "secret_key=",
        "key=",
    ];
    for prefix in LABELED {
        if let Some(after) = text.strip_prefix(prefix) {
            // Avoid double-redacting already redacted placeholders.
            if after.starts_with("[REDACTED]") {
                return None;
            }
            return Some((prefix.len(), after));
        }
    }

    const RAW_PREFIXES: &[&str] = &[
        "sk-ant-",
        "sk-proj-",
        "sk-live-",
        "sk-test-",
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "AIza",
        "xoxb-",
        "xoxp-",
        "xoxa-",
    ];
    for prefix in RAW_PREFIXES {
        if text.starts_with(prefix) {
            return Some((0, text));
        }
    }

    // Generic OpenAI-style `sk-` keys of length >= 12 characters.
    if text.starts_with("sk-") {
        let token_len = text
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';' | ')' | ']' | '}')
            })
            .unwrap_or(text.len());
        if token_len >= 12 {
            return Some((0, text));
        }
    }

    None
}

/// Summary of token usage, `.dcaiignore` exclusions, and secret redactions before a prompt call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TokenBudgetSummary {
    pub used_tokens: usize,
    pub max_tokens: usize,
    pub excluded_by_ignore: usize,
    pub redacted_secrets: usize,
}

/// Deterministic token count estimate (roughly 4 UTF-8 bytes per token).
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.len().div_ceil(4)
    }
}

/// Computes a transparent [`TokenBudgetSummary`] over context items after applying `.dcaiignore`
/// exclusions and secret redaction.
pub fn estimate_token_budget(
    items: &[ContextItem],
    ignore_rules: &AiIgnoreRules,
    max_tokens: usize,
) -> TokenBudgetSummary {
    let mut used_tokens = 0usize;
    let mut excluded_by_ignore = 0usize;
    let mut redacted_secrets = 0usize;

    for item in items {
        if !item.included {
            continue;
        }
        if let Some(path) = &item.path
            && ignore_rules.is_ignored(path)
        {
            excluded_by_ignore = excluded_by_ignore.saturating_add(1);
            continue;
        }
        let (clean, redactions) = redact_agent_secrets(&item.content);
        redacted_secrets = redacted_secrets.saturating_add(redactions);
        used_tokens = used_tokens.saturating_add(estimate_tokens(&clean));
    }

    TokenBudgetSummary {
        used_tokens,
        max_tokens,
        excluded_by_ignore,
        redacted_secrets,
    }
}

/// Deterministic result returned by [`AgentSessionEngine::run_mock_agent_session`] (tests only).
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MockAgentSessionResult {
    pub plan: Vec<AgentPlanStep>,
    pub events: Vec<AgentEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_set: Option<AiChangeSet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<AgentCheckpoint>,
    pub budget: TokenBudgetSummary,
    pub blocked_tools: Vec<AgentToolKind>,
    pub cancelled: bool,
}

/// Stateful autonomous IDE agent session engine enforcing Workspace Trust, OS command sandbox,
/// approval gates, `.dcaiignore`, secret redaction, cancellation, and Local History checkpoints.
pub struct AgentSessionEngine {
    workspace_root: PathBuf,
    workspace_trusted: bool,
    approval_policy: AgentApprovalPolicy,
    sandbox_status: SandboxStatus,
    command_allowlist: Vec<String>,
    ignore_rules: AiIgnoreRules,
    history_store: LocalHistoryStore,
    checkpoint_index_path: PathBuf,
    cancelled: Arc<AtomicBool>,
    checkpoints: Mutex<BTreeMap<String, AgentCheckpoint>>,
}

impl AgentSessionEngine {
    /// Creates a new agent session rooted at `workspace_root` with checkpoints stored in `history_store_dir`.
    /// Automatically loads previously persisted checkpoints for this workspace from disk.
    pub fn new(
        workspace_root: impl Into<PathBuf>,
        history_store_dir: impl Into<PathBuf>,
        workspace_trusted: bool,
        approval_policy: AgentApprovalPolicy,
    ) -> DcResult<Self> {
        let workspace_root = workspace_root.into();
        let history_dir = history_store_dir.into();
        let ignore_rules = AiIgnoreRules::load_from_workspace(&workspace_root)?;
        let ws_hash = workspace_storage_hash(&workspace_root);
        let checkpoint_index_path = history_dir
            .join("agent-checkpoints")
            .join(format!("{ws_hash}.json"));
        let persisted: Vec<AgentCheckpoint> =
            read_json_optional(&checkpoint_index_path)?.unwrap_or_default();
        let mut checkpoints = BTreeMap::new();
        for cp in persisted {
            checkpoints.insert(cp.id.clone(), cp);
        }
        Ok(Self {
            workspace_root,
            workspace_trusted,
            approval_policy,
            sandbox_status: detect_sandbox_status(),
            command_allowlist: DEFAULT_COMMAND_ALLOWLIST_PREFIXES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            ignore_rules,
            history_store: LocalHistoryStore::new(history_dir),
            checkpoint_index_path,
            cancelled: Arc::new(AtomicBool::new(false)),
            checkpoints: Mutex::new(checkpoints),
        })
    }

    /// Overrides the detected [`SandboxStatus`] (primarily for deterministic policy testing).
    pub fn with_sandbox_status(mut self, status: SandboxStatus) -> Self {
        self.sandbox_status = status;
        self
    }

    /// Configures custom command allowlist prefixes used by [`AgentApprovalPolicy::Allowlist`].
    pub fn with_command_allowlist(mut self, prefixes: Vec<String>) -> Self {
        self.command_allowlist = prefixes
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        self
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    pub fn workspace_trusted(&self) -> bool {
        self.workspace_trusted
    }

    pub fn approval_policy(&self) -> AgentApprovalPolicy {
        self.approval_policy
    }

    pub fn sandbox_status(&self) -> &SandboxStatus {
        &self.sandbox_status
    }

    pub fn command_allowlist(&self) -> &[String] {
        &self.command_allowlist
    }

    /// Returns the effective approval policy after enforcing the non-negotiable rule that
    /// [`AgentApprovalPolicy::Auto`] automatically downgrades to [`AgentApprovalPolicy::Ask`]
    /// whenever the host OS sandbox is unavailable.
    pub fn effective_approval_policy(&self) -> AgentApprovalPolicy {
        if !self.sandbox_status.available && self.approval_policy == AgentApprovalPolicy::Auto {
            return AgentApprovalPolicy::Ask;
        }
        self.approval_policy
    }

    pub fn ignore_rules(&self) -> &AiIgnoreRules {
        &self.ignore_rules
    }

    /// Triggers cooperative cancellation of an in-flight agent session.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Resets the cancellation flag before starting a new session.
    pub fn reset_cancellation(&self) {
        self.cancelled.store(false, Ordering::SeqCst);
    }

    /// Returns a shared handle to the cancellation flag for cross-thread cancel buttons.
    pub fn cancellation_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Returns `true` if `relative_path` is excluded by the workspace `.dcaiignore` file.
    pub fn is_path_ignored(&self, relative_path: &str) -> bool {
        self.ignore_rules.is_ignored(relative_path)
    }

    /// Authorizes an agent tool call against Workspace Trust, sandbox availability, and
    /// [`AgentApprovalPolicy`].
    ///
    /// - In Restricted Mode (`workspace_trusted == false`), `RunShellCommand`, `McpTool`, and
    ///   `RunTests` are unconditionally blocked regardless of `user_approved`.
    /// - **No policy ever auto-approves `RunShellCommand` without an active OS sandbox.**
    pub fn authorize_tool(&self, tool: AgentToolKind, user_approved: bool) -> Result<(), String> {
        if !self.workspace_trusted && tool.requires_workspace_trust() {
            return Err(format!(
                "Tool {:?} is blocked in Restricted Mode because workspace is untrusted",
                tool
            ));
        }

        if tool.is_read_only() {
            return Ok(());
        }

        let effective = self.effective_approval_policy();

        // Non-negotiable invariant: shell execution is NEVER auto-approved without an active OS sandbox.
        if tool == AgentToolKind::RunShellCommand && !self.sandbox_status.available {
            return if user_approved {
                Ok(())
            } else {
                Err(format!(
                    "Shell command requires explicit user approval because the OS sandbox is unavailable ({})",
                    self.sandbox_status.detail
                ))
            };
        }

        match effective {
            AgentApprovalPolicy::Ask => {
                if user_approved {
                    Ok(())
                } else {
                    Err(format!(
                        "Tool {:?} requires explicit user approval under Ask policy",
                        tool
                    ))
                }
            }
            AgentApprovalPolicy::Allowlist => match tool {
                AgentToolKind::ProposeEdit
                | AgentToolKind::EditFile
                | AgentToolKind::WriteFile
                | AgentToolKind::RenameSymbol => Ok(()),
                AgentToolKind::RunTests
                | AgentToolKind::RunShellCommand
                | AgentToolKind::StopCommand
                | AgentToolKind::McpTool => {
                    if user_approved {
                        Ok(())
                    } else {
                        Err(format!(
                            "Command tool {:?} requires explicit user approval or allowlist match under Allowlist policy",
                            tool
                        ))
                    }
                }
                _ => Ok(()),
            },
            AgentApprovalPolicy::Auto => Ok(()),
        }
    }

    /// Authorizes a concrete shell command invocation `(program, args)` against Workspace Trust,
    /// OS sandbox availability, and [`AgentApprovalPolicy`] (`ask` / `allowlist` / `auto`).
    ///
    /// **No policy ever auto-approves a shell command when the OS sandbox is unavailable.**
    pub fn authorize_command(
        &self,
        program: &str,
        args: &[String],
        user_approved: bool,
    ) -> Result<(), String> {
        if !self.workspace_trusted {
            return Err(
                "Shell command is blocked in Restricted Mode because workspace is untrusted"
                    .to_string(),
            );
        }
        if !self.sandbox_status.available {
            return if user_approved {
                Ok(())
            } else {
                Err(format!(
                    "OS sandbox unavailable ({}): policy downgraded to 'ask', explicit approval required for '{program}'",
                    self.sandbox_status.label
                ))
            };
        }

        match self.effective_approval_policy() {
            AgentApprovalPolicy::Ask => {
                if user_approved {
                    Ok(())
                } else {
                    Err(format!(
                        "Command '{program}' requires explicit user approval under 'ask' policy"
                    ))
                }
            }
            AgentApprovalPolicy::Allowlist => {
                if user_approved
                    || command_matches_allowlist(program, args, &self.command_allowlist)
                {
                    Ok(())
                } else {
                    Err(format!(
                        "Command '{program}' is not on the allowlist and requires explicit user approval"
                    ))
                }
            }
            AgentApprovalPolicy::Auto => Ok(()),
        }
    }

    /// Builds a sanitized prompt section and [`TokenBudgetSummary`] from `bundle`,
    /// omitting `.dcaiignore`-matched files and redacting all secrets.
    pub fn build_sanitized_prompt_context(
        &self,
        bundle: &ContextBundle,
        max_tokens: usize,
    ) -> (String, TokenBudgetSummary) {
        let mut out = String::new();
        let mut used_tokens = 0usize;
        let mut excluded_by_ignore = 0usize;
        let mut redacted_secrets = 0usize;

        for item in bundle.included_items() {
            if let Some(path) = &item.path
                && self.ignore_rules.is_ignored(path)
            {
                excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                continue;
            }
            let (clean_content, redactions) = redact_agent_secrets(&item.content);
            redacted_secrets = redacted_secrets.saturating_add(redactions);
            used_tokens = used_tokens.saturating_add(estimate_tokens(&clean_content));

            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str("### ");
            out.push_str(&item.label);
            if let Some(path) = &item.path {
                out.push_str(" (");
                out.push_str(path);
                out.push(')');
            }
            out.push('\n');
            out.push_str(&clean_content);
        }

        let summary = TokenBudgetSummary {
            used_tokens,
            max_tokens,
            excluded_by_ignore,
            redacted_secrets,
        };
        (out, summary)
    }

    /// Resolves a workspace-confined relative path for trusted tools inside `dc-ai`.
    pub fn resolve_confined_path(&self, relative_path: &str) -> DcResult<PathBuf> {
        let normalized = normalize_rel_path_str(relative_path);
        resolve_workspace_path(&self.workspace_root, &normalized)
    }

    /// Reads a workspace file safely (rejecting path escape and `.dcaiignore` matches)
    /// and redacts any secrets before the text can enter an AI prompt.
    pub fn read_workspace_file_sanitized(&self, relative_path: &str) -> DcResult<(String, usize)> {
        let normalized = normalize_rel_path_str(relative_path);
        if self.ignore_rules.is_ignored(&normalized) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is excluded from AI context by .dcaiignore",
                &normalized,
            ));
        }
        let abs_path = resolve_workspace_path(&self.workspace_root, &normalized)?;
        let raw = fs::read_to_string(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
        Ok(redact_agent_secrets(&raw))
    }

    /// Creates a [`LocalHistoryStore`]-backed persistent checkpoint capturing every file in `relative_paths`.
    pub fn create_checkpoint(
        &self,
        label: impl Into<String>,
        relative_paths: &[String],
    ) -> DcResult<AgentCheckpoint> {
        self.create_message_checkpoint(label, relative_paths, None, None, None, None)
    }

    /// Creates a persistent checkpoint optionally linked to a specific agent session & message position
    /// so rollback restores both disk files and session transcript state across restarts.
    pub fn create_message_checkpoint(
        &self,
        label: impl Into<String>,
        relative_paths: &[String],
        session_id: Option<String>,
        message_id: Option<String>,
        history_len: Option<usize>,
        transcript_len: Option<usize>,
    ) -> DcResult<AgentCheckpoint> {
        let empty = BTreeMap::new();
        self.create_message_checkpoint_with_overrides(
            label,
            relative_paths,
            &empty,
            session_id,
            message_id,
            history_len,
            transcript_len,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn create_message_checkpoint_with_overrides(
        &self,
        label: impl Into<String>,
        relative_paths: &[String],
        pre_write_overrides: &BTreeMap<String, (bool, Vec<u8>)>,
        session_id: Option<String>,
        message_id: Option<String>,
        history_len: Option<usize>,
        transcript_len: Option<usize>,
    ) -> DcResult<AgentCheckpoint> {
        let label = label.into();
        let mut files = Vec::with_capacity(relative_paths.len());
        let mut seen = BTreeSet::new();

        for rel in relative_paths {
            let normalized = normalize_rel_path_str(rel);
            if !seen.insert(normalized.clone()) {
                continue;
            }
            let abs_path = resolve_workspace_path(&self.workspace_root, &normalized)?;
            if let Some((existed_before, orig_bytes)) = pre_write_overrides.get(&normalized) {
                if *existed_before {
                    let snapshot = self.history_store.record_snapshot(
                        Path::new(&normalized),
                        orig_bytes,
                        HistoryAction::BatchReplace,
                        Some(label.clone()),
                    )?;
                    files.push(AgentCheckpointFile {
                        relative_path: normalized,
                        existed_before: true,
                        snapshot_id: Some(snapshot.id),
                    });
                } else {
                    files.push(AgentCheckpointFile {
                        relative_path: normalized,
                        existed_before: false,
                        snapshot_id: None,
                    });
                }
            } else if abs_path.is_file() {
                let bytes = fs::read(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
                let snapshot = self.history_store.record_snapshot(
                    Path::new(&normalized),
                    &bytes,
                    HistoryAction::BatchReplace,
                    Some(label.clone()),
                )?;
                files.push(AgentCheckpointFile {
                    relative_path: normalized,
                    existed_before: true,
                    snapshot_id: Some(snapshot.id),
                });
            } else {
                files.push(AgentCheckpointFile {
                    relative_path: normalized,
                    existed_before: false,
                    snapshot_id: None,
                });
            }
        }

        let created_at_ms = current_epoch_ms();
        let checkpoint = AgentCheckpoint {
            id: format!(
                "checkpoint-{created_at_ms}-{}",
                ID_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
            label,
            created_at_ms,
            files,
            session_id,
            message_id,
            history_len,
            transcript_len,
        };
        {
            let mut guard = self.checkpoints.lock().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "Agent checkpoint lock poisoned")
            })?;
            // Reload persisted checkpoints from disk before inserting so separate engine instances
            // (e.g. `ai_agent_run` vs `ai_agent_apply_changeset`) can never clobber each other.
            if let Ok(Some(persisted)) =
                read_json_optional::<Vec<AgentCheckpoint>>(&self.checkpoint_index_path)
            {
                for cp in persisted {
                    guard.entry(cp.id.clone()).or_insert(cp);
                }
            }
            guard.insert(checkpoint.id.clone(), checkpoint.clone());
            let list: Vec<&AgentCheckpoint> = guard.values().collect();
            atomic_write_json(&self.checkpoint_index_path, &list)?;
        }
        Ok(checkpoint)
    }

    pub fn get_checkpoint(&self, checkpoint_id: &str) -> Option<AgentCheckpoint> {
        if let Ok(Some(persisted)) =
            read_json_optional::<Vec<AgentCheckpoint>>(&self.checkpoint_index_path)
            && let Ok(mut guard) = self.checkpoints.lock()
        {
            for cp in persisted {
                guard.entry(cp.id.clone()).or_insert(cp);
            }
            if let Some(found) = guard.get(checkpoint_id) {
                return Some(found.clone());
            }
        }
        if let Ok(guard) = self.checkpoints.lock() {
            return guard.get(checkpoint_id).cloned();
        }
        None
    }

    pub fn list_checkpoints(&self) -> Vec<AgentCheckpoint> {
        if let Ok(Some(persisted)) =
            read_json_optional::<Vec<AgentCheckpoint>>(&self.checkpoint_index_path)
            && let Ok(mut guard) = self.checkpoints.lock()
        {
            for cp in persisted {
                guard.entry(cp.id.clone()).or_insert(cp);
            }
        }
        let mut list: Vec<AgentCheckpoint> = self
            .checkpoints
            .lock()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default();
        list.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        list
    }

    /// Atomically applies all accepted files/hunks in `change_set` after recording a
    /// persistent [`LocalHistoryStore`] checkpoint so the entire round can be rolled back in one click.
    pub fn apply_change_set(
        &self,
        change_set: &mut AiChangeSet,
        checkpoint_label: Option<&str>,
    ) -> DcResult<AgentCheckpoint> {
        self.apply_change_set_with_metadata(change_set, checkpoint_label, None, None, None, None)
    }

    /// Atomically applies accepted changes and links the created persistent checkpoint to
    /// an agent session/message position for per-message rollback across restarts.
    pub fn apply_change_set_with_metadata(
        &self,
        change_set: &mut AiChangeSet,
        checkpoint_label: Option<&str>,
        session_id: Option<String>,
        message_id: Option<String>,
        history_len: Option<usize>,
        transcript_len: Option<usize>,
    ) -> DcResult<AgentCheckpoint> {
        if self.is_cancelled() {
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                "Agent session was cancelled before applying change set",
            ));
        }

        let target_patches: Vec<&AiFilePatch> = change_set
            .files
            .iter()
            .filter(|patch| patch.has_accepted_changes() || patch.pre_applied_on_disk)
            .collect();

        if target_patches.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "No accepted files or hunks to apply in change set",
            ));
        }

        // Validate every target path up front before mutating any file.
        enum PlannedMutation {
            Write(PathBuf, String),
            Remove(PathBuf),
        }
        let mut planned_mutations: Vec<PlannedMutation> = Vec::with_capacity(target_patches.len());
        let mut pre_write_overrides: BTreeMap<String, (bool, Vec<u8>)> = BTreeMap::new();
        let mut checkpoint_paths: Vec<String> = Vec::with_capacity(target_patches.len());

        for patch in &target_patches {
            let normalized = normalize_rel_path_str(&patch.file_path);
            if self.ignore_rules.is_ignored(&normalized) {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing to modify file excluded by .dcaiignore",
                    &normalized,
                ));
            }
            let abs_path = resolve_workspace_path(&self.workspace_root, &normalized)?;
            checkpoint_paths.push(normalized.clone());

            if patch.pre_applied_on_disk {
                let existed = patch
                    .existed_before
                    .unwrap_or(!patch.original_content.is_empty());
                pre_write_overrides.insert(
                    normalized,
                    (existed, patch.original_content.as_bytes().to_vec()),
                );
                if !patch.has_accepted_changes() && !existed {
                    planned_mutations.push(PlannedMutation::Remove(abs_path));
                } else {
                    let next_content = patch.materialize_accepted_content();
                    planned_mutations.push(PlannedMutation::Write(abs_path, next_content));
                }
            } else {
                let next_content = patch.materialize_accepted_content();
                planned_mutations.push(PlannedMutation::Write(abs_path, next_content));
            }
        }

        let label = checkpoint_label
            .map(str::to_string)
            .unwrap_or_else(|| format!("AI Agent: {}", change_set.title));
        let checkpoint = self.create_message_checkpoint_with_overrides(
            label,
            &checkpoint_paths,
            &pre_write_overrides,
            session_id,
            message_id,
            history_len,
            transcript_len,
        )?;

        for mutation in planned_mutations {
            let res = match mutation {
                PlannedMutation::Write(abs_path, content) => {
                    atomic_write_bytes(&abs_path, content.as_bytes()).map_err(|e| (abs_path, e))
                }
                PlannedMutation::Remove(abs_path) => {
                    if abs_path.is_file() {
                        fs::remove_file(&abs_path)
                            .map_err(|err| DcError::from_io(err, &abs_path))
                            .map_err(|e| (abs_path, e))
                    } else {
                        Ok(())
                    }
                }
            };
            if let Err((abs_path, write_err)) = res {
                // Atomic multi-file guarantee: roll back every previously written file to pre-apply state.
                let rollback_note = match self.restore_checkpoint(&checkpoint.id) {
                    Ok(restored) => format!("rolled back {restored} file(s) cleanly"),
                    Err(rb_err) => format!("rollback encountered an error: {}", rb_err.message),
                };
                return Err(DcError::with_path(
                    write_err.code,
                    format!(
                        "Atomic multi-file apply failed ({}; {rollback_note})",
                        write_err.message
                    ),
                    &abs_path,
                ));
            }
        }

        change_set.checkpoint_id = Some(checkpoint.id.clone());
        Ok(checkpoint)
    }

    /// Restores every file tracked in `checkpoint_id` back to its pre-agent state
    /// (restoring existing files from `LocalHistoryStore` and removing newly created files).
    pub fn restore_checkpoint(&self, checkpoint_id: &str) -> DcResult<usize> {
        let checkpoint = self.get_checkpoint(checkpoint_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Agent checkpoint not found: {checkpoint_id}"),
            )
        })?;

        let mut restored_count = 0usize;
        for entry in &checkpoint.files {
            let abs_path = resolve_workspace_path(&self.workspace_root, &entry.relative_path)?;
            if entry.existed_before {
                let Some(snapshot_id) = &entry.snapshot_id else {
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        format!(
                            "Checkpoint entry missing snapshot ID for {}",
                            entry.relative_path
                        ),
                    ));
                };
                self.history_store
                    .restore_snapshot(snapshot_id, &abs_path)?;
                restored_count = restored_count.saturating_add(1);
            } else if abs_path.is_file() {
                fs::remove_file(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
                restored_count = restored_count.saturating_add(1);
            }
        }
        Ok(restored_count)
    }

    /// Runs a deterministic multi-step mock agent loop for unit tests.
    ///
    /// Exercises planning, `.dcaiignore` filtering, secret redaction, Workspace Trust enforcement,
    /// cooperative cancellation, multi-file patch creation, and optional checkpointed apply.
    #[cfg(test)]
    pub fn run_mock_agent_session(
        &mut self,
        goal: &str,
        target_files: &[String],
        user_approved_commands: bool,
        auto_apply: bool,
        max_tokens: usize,
    ) -> DcResult<MockAgentSessionResult> {
        let mut events: Vec<AgentEvent> = Vec::new();
        let mut blocked_tools: Vec<AgentToolKind> = Vec::new();
        let mut plan = vec![
            AgentPlanStep {
                id: "step-1".to_string(),
                title: "Inspect workspace files & apply .dcaiignore".to_string(),
                status: AgentStepStatus::Pending,
                tool: Some(AgentToolKind::ReadFile),
                detail: None,
            },
            AgentPlanStep {
                id: "step-2".to_string(),
                title: "Propose multi-file change set".to_string(),
                status: AgentStepStatus::Pending,
                tool: Some(AgentToolKind::ProposeEdit),
                detail: None,
            },
            AgentPlanStep {
                id: "step-3".to_string(),
                title: "Verify changes with shell & MCP checks".to_string(),
                status: AgentStepStatus::Pending,
                tool: Some(AgentToolKind::RunShellCommand),
                detail: None,
            },
        ];

        events.push(AgentEvent::PlanUpdated {
            steps: plan.clone(),
        });

        if self.is_cancelled() {
            for step in &mut plan {
                step.status = AgentStepStatus::Cancelled;
            }
            events.push(AgentEvent::Cancelled {
                reason: "Cancelled before starting plan".to_string(),
            });
            return Ok(MockAgentSessionResult {
                plan,
                events,
                change_set: None,
                checkpoint: None,
                budget: TokenBudgetSummary {
                    used_tokens: 0,
                    max_tokens,
                    excluded_by_ignore: 0,
                    redacted_secrets: 0,
                },
                blocked_tools,
                cancelled: true,
            });
        }

        // Step 1: Read non-ignored files and sanitize secrets.
        plan[0].status = AgentStepStatus::InProgress;
        events.push(AgentEvent::StepStatusChanged {
            step_id: "step-1".to_string(),
            status: AgentStepStatus::InProgress,
            detail: Some(format!("Scanning {} target files", target_files.len())),
        });

        let mut bundle = ContextBundle::default();
        let mut file_originals: Vec<(String, String)> = Vec::new();

        for (idx, rel) in target_files.iter().enumerate() {
            if self.is_cancelled() {
                plan[0].status = AgentStepStatus::Cancelled;
                events.push(AgentEvent::Cancelled {
                    reason: "Cancelled during file inspection".to_string(),
                });
                let (_, budget) = self.build_sanitized_prompt_context(&bundle, max_tokens);
                return Ok(MockAgentSessionResult {
                    plan,
                    events,
                    change_set: None,
                    checkpoint: None,
                    budget,
                    blocked_tools,
                    cancelled: true,
                });
            }

            let normalized = normalize_rel_path_str(rel);
            let call_id = next_id("call");
            let abs_path = resolve_workspace_path(&self.workspace_root, &normalized)?;
            let raw = if abs_path.is_file() {
                fs::read_to_string(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?
            } else {
                String::new()
            };

            bundle.add_item(ContextItem::new(
                format!("agent-file-{idx}"),
                crate::models::ContextItemKind::OpenFile,
                normalized.clone(),
                Some(normalized.clone()),
                raw.clone(),
                true,
            ));

            if self.is_path_ignored(&normalized) {
                events.push(AgentEvent::ToolCallBlocked {
                    call_id,
                    tool: AgentToolKind::ReadFile,
                    reason: format!("Excluded by .dcaiignore: {normalized}"),
                });
                continue;
            }

            let (sanitized, _) = redact_agent_secrets(&raw);
            let call = AgentToolCall {
                id: call_id,
                tool: AgentToolKind::ReadFile,
                arguments: json!({ "path": normalized }),
                approved: true,
                blocked_reason: None,
                output_preview: Some(sanitized.chars().take(120).collect()),
                approval_preview: None,
            };
            events.push(AgentEvent::ToolCallCompleted { call });
            file_originals.push((normalized, sanitized));
        }

        let (_sanitized_prompt, budget) = self.build_sanitized_prompt_context(&bundle, max_tokens);
        plan[0].status = AgentStepStatus::Completed;
        events.push(AgentEvent::StepStatusChanged {
            step_id: "step-1".to_string(),
            status: AgentStepStatus::Completed,
            detail: Some(format!(
                "Loaded {} files ({} ignored, {} secrets redacted)",
                file_originals.len(),
                budget.excluded_by_ignore,
                budget.redacted_secrets
            )),
        });

        // Step 2: Propose multi-file change set.
        plan[1].status = AgentStepStatus::InProgress;
        events.push(AgentEvent::StepStatusChanged {
            step_id: "step-2".to_string(),
            status: AgentStepStatus::InProgress,
            detail: None,
        });

        let mut change_set: Option<AiChangeSet> = None;
        let mut checkpoint: Option<AgentCheckpoint> = None;

        if let Err(reason) = self.authorize_tool(
            AgentToolKind::ProposeEdit,
            user_approved_commands || auto_apply,
        ) {
            blocked_tools.push(AgentToolKind::ProposeEdit);
            events.push(AgentEvent::ToolCallBlocked {
                call_id: next_id("call"),
                tool: AgentToolKind::ProposeEdit,
                reason: reason.clone(),
            });
            plan[1].status = AgentStepStatus::Skipped;
            plan[1].detail = Some(reason);
        } else {
            let (clean_goal, _) = redact_agent_secrets(goal);
            let mut patches = Vec::with_capacity(file_originals.len());
            for (path, original) in &file_originals {
                let marker = build_deterministic_agent_comment(path, &clean_goal);
                let proposed = if original.is_empty() {
                    format!("{marker}\n")
                } else if original.ends_with('\n') {
                    format!("{original}{marker}\n")
                } else {
                    format!("{original}\n{marker}\n")
                };
                patches.push(AiFilePatch::from_contents(
                    path.clone(),
                    original.clone(),
                    proposed,
                ));
            }

            let mut proposed_set = AiChangeSet::new(
                clean_goal.clone(),
                format!("Agent edits for: {clean_goal}"),
                patches,
            );

            if auto_apply && !proposed_set.files.is_empty() {
                proposed_set.accept_all();
                let cp = self.apply_change_set(
                    &mut proposed_set,
                    Some(&format!("Mock Agent: {clean_goal}")),
                )?;
                events.push(AgentEvent::CheckpointCreated {
                    checkpoint: cp.clone(),
                });
                checkpoint = Some(cp);
            }

            events.push(AgentEvent::ChangeSetProposed {
                change_set: proposed_set.clone(),
            });
            change_set = Some(proposed_set);
            plan[1].status = AgentStepStatus::Completed;
            events.push(AgentEvent::StepStatusChanged {
                step_id: "step-2".to_string(),
                status: AgentStepStatus::Completed,
                detail: None,
            });
        }

        // Step 3: Attempt shell & MCP verification tools (strictly gated by Workspace Trust + Approval Policy).
        plan[2].status = AgentStepStatus::InProgress;
        let mut step3_blocked = false;

        for verification_tool in [AgentToolKind::RunShellCommand, AgentToolKind::McpTool] {
            let call_id = next_id("call");
            match self.authorize_tool(verification_tool, user_approved_commands) {
                Ok(()) => {
                    let call = AgentToolCall {
                        id: call_id,
                        tool: verification_tool,
                        arguments: json!({ "goal": goal }),
                        approved: true,
                        blocked_reason: None,
                        output_preview: Some("Mock verification passed (exit 0)".to_string()),
                        approval_preview: None,
                    };
                    events.push(AgentEvent::ToolCallCompleted { call });
                }
                Err(reason) => {
                    step3_blocked = true;
                    blocked_tools.push(verification_tool);
                    events.push(AgentEvent::ToolCallBlocked {
                        call_id,
                        tool: verification_tool,
                        reason,
                    });
                }
            }
        }

        plan[2].status = if step3_blocked {
            AgentStepStatus::Skipped
        } else {
            AgentStepStatus::Completed
        };
        events.push(AgentEvent::StepStatusChanged {
            step_id: "step-3".to_string(),
            status: plan[2].status,
            detail: None,
        });

        let summary = format!(
            "Mock agent finished '{}' ({} patches, {} blocked tools)",
            goal,
            change_set.as_ref().map_or(0, |cs| cs.files.len()),
            blocked_tools.len()
        );
        events.push(AgentEvent::Completed { summary });

        Ok(MockAgentSessionResult {
            plan,
            events,
            change_set,
            checkpoint,
            budget,
            blocked_tools,
            cancelled: false,
        })
    }
}

#[cfg(test)]
fn build_deterministic_agent_comment(path: &str, goal: &str) -> String {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let single_line_goal = goal.replace(['\r', '\n'], " ");
    match ext.as_str() {
        "py" | "sh" | "toml" | "yaml" | "yml" => format!("# ai-agent: {single_line_goal}"),
        "html" | "xml" | "md" => format!("<!-- ai-agent: {single_line_goal} -->"),
        "sql" => format!("-- ai-agent: {single_line_goal}"),
        _ => format!("// ai-agent: {single_line_goal}"),
    }
}

// ---------------------------------------------------------------------------
// AI Code Review & Documentation Generation
// ---------------------------------------------------------------------------

/// Category of an AI Code Review finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ReviewCategory {
    Bug,
    Security,
    Performance,
    Maintainability,
    MissingTest,
}

/// Severity of an AI Code Review finding.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum ReviewSeverity {
    Critical,
    High,
    Medium,
    Low,
}

/// Structured inline/table finding produced by code-review workflows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiCodeReviewFinding {
    pub id: String,
    pub file_path: String,
    pub line: u32,
    pub category: ReviewCategory,
    pub severity: ReviewSeverity,
    pub title: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub suggested_fix: Option<String>,
    pub dismissed: bool,
}

/// Deterministic heuristic code-review helper for unit tests only.
#[cfg(test)]
pub fn run_ai_code_review(diff_or_code: &str, file_path: &str) -> Vec<AiCodeReviewFinding> {
    let normalized_path = normalize_rel_path_str(file_path);
    let is_diff = diff_or_code
        .lines()
        .any(|l| l.starts_with("@@ ") || l.starts_with("+++ "));
    let is_rust = normalized_path.ends_with(".rs");
    let is_ts_or_js = normalized_path.ends_with(".ts")
        || normalized_path.ends_with(".tsx")
        || normalized_path.ends_with(".js")
        || normalized_path.ends_with(".jsx");
    let is_test_file = normalized_path.contains("test")
        || normalized_path.contains(".spec.")
        || normalized_path.contains("_test.");

    let mut findings: Vec<AiCodeReviewFinding> = Vec::new();
    let mut current_line: u32 = 0;
    let mut in_rust_test_mod = false;
    let mut loop_depth: usize = 0;
    let mut has_exported_symbol = false;
    let mut has_test_assertion = false;
    let mut exported_line: u32 = 1;

    for raw_line in diff_or_code.lines() {
        let code_line = if is_diff {
            if let Some(hunk_line) = parse_unified_diff_new_start(raw_line) {
                current_line = hunk_line.saturating_sub(1);
                continue;
            }
            if raw_line.starts_with("+++")
                || raw_line.starts_with("---")
                || raw_line.starts_with('-')
            {
                continue;
            }
            current_line = current_line.saturating_add(1);
            if let Some(added) = raw_line.strip_prefix('+') {
                added
            } else {
                continue;
            }
        } else {
            current_line = current_line.saturating_add(1);
            raw_line
        };

        let trimmed = code_line.trim();
        if trimmed.contains("#[cfg(test)]") {
            in_rust_test_mod = true;
        }
        if trimmed.starts_with("for ")
            || trimmed.starts_with("while ")
            || trimmed.starts_with("loop ")
        {
            loop_depth = loop_depth.saturating_add(1);
        }

        if (trimmed.starts_with("pub fn ")
            || trimmed.starts_with("export function ")
            || trimmed.starts_with("export class "))
            && !has_exported_symbol
        {
            has_exported_symbol = true;
            exported_line = current_line;
        }
        if trimmed.contains("#[test]")
            || trimmed.contains("it(")
            || trimmed.contains("test(")
            || trimmed.contains("expect(")
            || trimmed.contains("assert")
        {
            has_test_assertion = true;
        }

        // Security: hardcoded secrets / keys
        let (_, secret_hits) = redact_agent_secrets(code_line);
        if secret_hits > 0 {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::Critical,
                title: "Hardcoded secret or private key detected".to_string(),
                message: "Potential credential or private key literal found in source; move secrets to OS keyring or environment variables.".to_string(),
                suggested_fix: Some("std::env::var(\"API_KEY\")".to_string()),
                dismissed: false,
            });
        }

        // Security: dangerous eval / XSS / SQL string concatenation
        if trimmed.contains("eval(")
            || trimmed.contains("innerHTML")
            || trimmed.contains("dangerouslySetInnerHTML")
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::High,
                title: "Unsafe dynamic code or HTML injection sink".to_string(),
                message: "Avoid eval(), innerHTML, or unsanitized HTML injection sinks; use textContent or parameterized rendering.".to_string(),
                suggested_fix: Some("element.textContent = value;".to_string()),
                dismissed: false,
            });
        }

        let upper = trimmed.to_ascii_uppercase();
        if (upper.contains("SELECT ")
            || upper.contains("DELETE FROM ")
            || upper.contains("UPDATE "))
            && (trimmed.contains("format!(") || trimmed.contains("${") || trimmed.contains(" + "))
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::Critical,
                title: "Potential SQL injection via string interpolation".to_string(),
                message: "Constructing SQL queries with string interpolation or concatenation risks SQL injection; use bound parameters.".to_string(),
                suggested_fix: Some("Use parameterized query placeholders ($1 / ?)".to_string()),
                dismissed: false,
            });
        }

        // Bug: Rust .unwrap() / .expect() outside tests
        if is_rust
            && !in_rust_test_mod
            && !is_test_file
            && (trimmed.contains(".unwrap()") || trimmed.contains(".expect("))
            && !trimmed.starts_with("//")
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Bug,
                severity: ReviewSeverity::High,
                title: "Panic-prone .unwrap()/.expect() in non-test Rust code".to_string(),
                message: "Propagate errors with `?` or return a typed `DcResult` instead of panicking in production code.".to_string(),
                suggested_fix: Some("Replace `.unwrap()` with `?` or `.ok_or_else(...)`".to_string()),
                dismissed: false,
            });
        }

        // Bug: Rust todo!() / unimplemented!()
        if is_rust && (trimmed.contains("todo!(") || trimmed.contains("unimplemented!(")) {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Bug,
                severity: ReviewSeverity::High,
                title: "Unfinished placeholder macro can panic at runtime".to_string(),
                message: "Remove `todo!()` / `unimplemented!()` before merging.".to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }

        // Bug: swallowed catch block in TS/JS
        if is_ts_or_js && (trimmed.contains("catch {}") || trimmed.contains("catch (e) {}")) {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Bug,
                severity: ReviewSeverity::Medium,
                title: "Empty catch block silently swallows errors".to_string(),
                message: "Log or rethrow caught exceptions so failures remain observable."
                    .to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }

        // Performance: clone inside loop or JSON deep-clone idiom
        if loop_depth > 0 && trimmed.contains(".clone()") {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Performance,
                severity: ReviewSeverity::Medium,
                title: "Allocation via .clone() inside a loop".to_string(),
                message: "Consider borrowing (`&T` / `&str`) or hoisting the allocation outside the loop.".to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }
        if trimmed.contains("JSON.parse(JSON.stringify(") {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Performance,
                severity: ReviewSeverity::Medium,
                title: "Expensive JSON roundtrip clone".to_string(),
                message: "Use `structuredClone(...)` or targeted shallow copies instead of `JSON.parse(JSON.stringify(...))`.".to_string(),
                suggested_fix: Some("structuredClone(value)".to_string()),
                dismissed: false,
            });
        }

        // Maintainability: `any` in TypeScript or leftover `console.log`
        if normalized_path.ends_with(".ts")
            && (trimmed.contains(": any") || trimmed.contains("<any>"))
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Maintainability,
                severity: ReviewSeverity::Low,
                title: "Explicit `any` weakens TypeScript type safety".to_string(),
                message: "Prefer `unknown` with type narrowing or an explicit interface."
                    .to_string(),
                suggested_fix: Some("Replace `: any` with `: unknown`".to_string()),
                dismissed: false,
            });
        }
        if is_ts_or_js && trimmed.contains("console.log(") {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Maintainability,
                severity: ReviewSeverity::Low,
                title: "Debug console.log statement left in source".to_string(),
                message:
                    "Remove ad-hoc `console.log` calls or route through the structured logger."
                        .to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }

        if trimmed == "}" && loop_depth > 0 {
            loop_depth = loop_depth.saturating_sub(1);
        }
    }

    if has_exported_symbol && !has_test_assertion && !is_test_file {
        findings.push(AiCodeReviewFinding {
            id: next_id("review"),
            file_path: normalized_path,
            line: exported_line,
            category: ReviewCategory::MissingTest,
            severity: ReviewSeverity::Medium,
            title: "New public symbol has no accompanying unit test".to_string(),
            message: "Add targeted unit tests covering happy paths and edge cases for the new public API.".to_string(),
            suggested_fix: None,
            dismissed: false,
        });
    }

    findings
}

#[cfg(test)]
fn parse_unified_diff_new_start(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("@@ ")?;
    let plus_pos = rest.find('+')?;
    let after_plus = &rest[plus_pos + 1..];
    let end = after_plus.find([',', ' ']).unwrap_or(after_plus.len());
    after_plus[..end].parse::<u32>().ok()
}

/// Deterministic doc-comment helper for unit tests only.
#[cfg(test)]
pub fn generate_doc_comment(code: &str, language: &str, symbol_name: &str) -> String {
    let lang = language.trim().to_ascii_lowercase();
    let sig_line = code
        .lines()
        .find(|line| line.contains(symbol_name))
        .unwrap_or("")
        .trim();
    let params = extract_signature_params(sig_line);
    let has_result_or_error = sig_line.contains("Result<")
        || sig_line.contains("DcResult<")
        || code.contains("throw new ");
    let return_type = extract_return_type(sig_line);

    match lang.as_str() {
        "rust" | "rs" => {
            let mut out = format!("/// Executes `{symbol_name}`.\n");
            if !params.is_empty() {
                out.push_str("///\n/// # Arguments\n///\n");
                for (name, ty) in &params {
                    if let Some(ty) = ty {
                        out.push_str(&format!("/// * `{name}` (`{ty}`) - Input parameter.\n"));
                    } else {
                        out.push_str(&format!("/// * `{name}` - Input parameter.\n"));
                    }
                }
            }
            if let Some(ret) = &return_type {
                out.push_str(&format!("///\n/// # Returns\n///\n/// Returns `{ret}`.\n"));
            }
            if has_result_or_error {
                out.push_str(
                    "///\n/// # Errors\n///\n/// Returns an error if validation or I/O fails.\n",
                );
            }
            out.push_str("///\n/// # Examples\n///\n/// ```no_run\n");
            let arg_list: Vec<String> = params.iter().map(|(n, _)| n.clone()).collect();
            out.push_str(&format!(
                "/// let _ = {symbol_name}({});\n/// ```",
                arg_list.join(", ")
            ));
            out
        }
        "js" | "javascript" | "jsx" => {
            let mut out = format!("/**\n * Executes `{symbol_name}`.\n *\n");
            for (name, ty) in &params {
                let js_ty = ty.as_deref().unwrap_or("*");
                out.push_str(&format!(
                    " * @param {{{js_ty}}} {name} - Input parameter.\n"
                ));
            }
            let js_ret = return_type.as_deref().unwrap_or("*");
            out.push_str(&format!(" * @returns {{{js_ret}}} Computed result.\n"));
            if has_result_or_error {
                out.push_str(" * @throws {Error} When input validation fails.\n");
            }
            out.push_str(" */");
            out
        }
        _ => {
            // TSDoc default (TypeScript / TSX / fallback)
            let mut out = format!("/**\n * Executes `{symbol_name}`.\n *\n");
            for (name, ty) in &params {
                if let Some(ty) = ty {
                    out.push_str(&format!(" * @param {name} - Input value of type `{ty}`.\n"));
                } else {
                    out.push_str(&format!(" * @param {name} - Input parameter.\n"));
                }
            }
            if let Some(ret) = &return_type {
                out.push_str(&format!(" * @returns Value of type `{ret}`.\n"));
            } else {
                out.push_str(" * @returns Computed result.\n");
            }
            if has_result_or_error {
                out.push_str(" * @throws Error when preconditions fail.\n");
            }
            let arg_list: Vec<String> = params.iter().map(|(n, _)| n.clone()).collect();
            out.push_str(&format!(
                " * @example\n * ```ts\n * {symbol_name}({});\n * ```\n */",
                arg_list.join(", ")
            ));
            out
        }
    }
}

#[cfg(test)]
fn extract_signature_params(sig_line: &str) -> Vec<(String, Option<String>)> {
    let Some(open) = sig_line.find('(') else {
        return Vec::new();
    };
    let rest = &sig_line[open + 1..];
    let Some(close) = rest.find(')') else {
        return Vec::new();
    };
    let inside = rest[..close].trim();
    if inside.is_empty() {
        return Vec::new();
    }

    let mut params = Vec::new();
    for part in inside.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty()
            || trimmed == "self"
            || trimmed == "&self"
            || trimmed == "&mut self"
            || trimmed == "mut self"
        {
            continue;
        }
        if let Some((lhs, rhs)) = trimmed.split_once(':') {
            let clean_name = lhs
                .trim()
                .trim_start_matches("mut ")
                .trim_end_matches('?')
                .to_string();
            let clean_ty = rhs.split('=').next().unwrap_or(rhs).trim().to_string();
            if !clean_name.is_empty() {
                params.push((clean_name, (!clean_ty.is_empty()).then_some(clean_ty)));
            }
        } else {
            let clean_name = trimmed
                .split('=')
                .next()
                .unwrap_or(trimmed)
                .trim()
                .trim_end_matches('?')
                .to_string();
            if !clean_name.is_empty() {
                params.push((clean_name, None));
            }
        }
    }
    params
}

#[cfg(test)]
fn extract_return_type(sig_line: &str) -> Option<String> {
    if let Some(arrow_pos) = sig_line.find("->") {
        let after = &sig_line[arrow_pos + 2..];
        let end = after.find('{').unwrap_or(after.len());
        let ty = after[..end].trim();
        if !ty.is_empty() {
            return Some(ty.to_string());
        }
    }
    if let Some(close_paren) = sig_line.rfind(')') {
        let after = sig_line[close_paren + 1..].trim();
        if let Some(after_colon) = after.strip_prefix(':') {
            let end = after_colon.find('{').unwrap_or(after_colon.len());
            let ty = after_colon[..end].trim();
            if !ty.is_empty() {
                return Some(ty.to_string());
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Terminal AI Agent
// ---------------------------------------------------------------------------

/// Risk classification badge for terminal commands generated or analyzed by the AI agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CommandRiskLevel {
    ReadOnly,
    ModifiesFiles,
    Destructive,
}

/// Platform- and shell-aware terminal command suggestion with mandatory safety metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalAiSuggestion {
    pub command: String,
    pub explanation: String,
    pub risk: CommandRiskLevel,
    pub requires_confirmation: bool,
    pub shell: String,
    pub os: String,
}

/// Classifies a shell command as `ReadOnly`, `ModifiesFiles`, or `Destructive`.
pub fn classify_terminal_command_risk(command: &str) -> CommandRiskLevel {
    let lower = command.to_ascii_lowercase();
    let normalized = lower.split_whitespace().collect::<Vec<_>>().join(" ");

    const DESTRUCTIVE_PATTERNS: &[&str] = &[
        "rm -rf",
        "rm -fr",
        "rm -r -f",
        "rm -f -r",
        "remove-item -recurse -force",
        "del /s /q",
        "rmdir /s /q",
        "git reset --hard",
        "git push --force",
        "git push -f",
        "git push origin --force",
        "git clean -fd",
        "git clean -fdx",
        "drop table",
        "drop database",
        "truncate table",
        "mkfs",
        "dd if=",
        "chmod -r 777",
        "shutdown",
        "reboot",
    ];
    if DESTRUCTIVE_PATTERNS
        .iter()
        .any(|pat| normalized.contains(pat))
    {
        return CommandRiskLevel::Destructive;
    }

    const MODIFYING_PATTERNS: &[&str] = &[
        "git reset --soft",
        "git commit",
        "git checkout",
        "git merge",
        "git rebase",
        "git stash",
        "rm ",
        "mv ",
        "cp ",
        "mkdir ",
        "touch ",
        "chmod ",
        "chown ",
        "pnpm install",
        "npm install",
        "cargo fmt",
        "cargo fix",
        "sed -i",
        "remove-item ",
        "set-content ",
        " > ",
        " >> ",
    ];
    if MODIFYING_PATTERNS
        .iter()
        .any(|pat| normalized.contains(pat))
    {
        return CommandRiskLevel::ModifiesFiles;
    }

    CommandRiskLevel::ReadOnly
}

/// Deterministic terminal-command heuristic for unit tests only.
#[cfg(test)]
pub fn suggest_terminal_command(goal: &str, shell: &str, os: &str) -> TerminalAiSuggestion {
    let shell_norm = shell.trim().to_ascii_lowercase();
    let os_norm = os.trim().to_ascii_lowercase();
    let goal_lower = goal.trim().to_ascii_lowercase();
    let is_pwsh = shell_norm.contains("pwsh")
        || shell_norm.contains("powershell")
        || os_norm.contains("windows");

    let (command, explanation) = if goal_lower.contains("rm -rf")
        || ((goal_lower.contains("delete") || goal_lower.contains("remove"))
            && (goal_lower.contains("force")
                || goal_lower.contains("recursively")
                || goal_lower.contains("all files")))
    {
        if is_pwsh {
            (
                "Remove-Item -Recurse -Force ./target".to_string(),
                "Recursively and forcefully deletes the target directory and all contents."
                    .to_string(),
            )
        } else {
            (
                "rm -rf ./target".to_string(),
                "Recursively and forcefully deletes the target directory without prompts."
                    .to_string(),
            )
        }
    } else if goal_lower.contains("reset --hard")
        || (goal_lower.contains("hard") && goal_lower.contains("reset"))
    {
        (
            "git reset --hard HEAD~1".to_string(),
            "Discards uncommitted changes and resets the branch pointer to the previous commit."
                .to_string(),
        )
    } else if goal_lower.contains("force push")
        || goal_lower.contains("push --force")
        || goal_lower.contains("push -f")
    {
        (
            "git push --force origin HEAD".to_string(),
            "Overwrites remote branch history with the current local HEAD.".to_string(),
        )
    } else if goal_lower.contains("drop table") || goal_lower.contains("drop database") {
        (
            "psql -c \"DROP TABLE users;\"".to_string(),
            "Permanently drops the specified SQL table and all of its rows.".to_string(),
        )
    } else if goal_lower.contains("soft") && goal_lower.contains("reset") {
        (
            "git reset --soft HEAD~1".to_string(),
            "Moves HEAD back one commit while keeping all changes staged in the index.".to_string(),
        )
    } else if (goal_lower.contains("10 mb")
        || goal_lower.contains("large")
        || goal_lower.contains("groesser"))
        && goal_lower.contains("file")
    {
        if is_pwsh {
            (
                "Get-ChildItem -Recurse -File | Where-Object { $_.FullName -notmatch 'node_modules' -and $_.Length -gt 10MB } | Select-Object FullName, Length".to_string(),
                "Lists files larger than 10 MB while excluding node_modules.".to_string(),
            )
        } else {
            (
                "find . -path '*/node_modules' -prune -o -type f -size +10M -print".to_string(),
                "Finds all files larger than 10 MB while pruning node_modules.".to_string(),
            )
        }
    } else if goal_lower.contains("port")
        && (goal_lower.contains("listen") || goal_lower.contains("open"))
    {
        if is_pwsh {
            (
                "Get-NetTCPConnection -State Listen | Select-Object LocalAddress, LocalPort, OwningProcess".to_string(),
                "Lists local listening TCP ports and their owning PIDs.".to_string(),
            )
        } else if os_norm.contains("mac") || os_norm.contains("darwin") {
            (
                "lsof -iTCP -sTCP:LISTEN -n -P".to_string(),
                "Lists all TCP listening sockets and owning processes on macOS.".to_string(),
            )
        } else {
            (
                "ss -tulnp".to_string(),
                "Lists all listening TCP/UDP sockets and processes on Linux.".to_string(),
            )
        }
    } else if goal_lower.contains("test") && goal_lower.contains("rust") {
        (
            "cargo test --workspace".to_string(),
            "Runs all unit and integration tests across the Cargo workspace.".to_string(),
        )
    } else if goal_lower.contains("status") || goal_lower.contains("git") {
        (
            "git status --short --branch".to_string(),
            "Displays compact branch tracking info and working tree status.".to_string(),
        )
    } else if goal_lower.contains("disk") || goal_lower.contains("size") {
        if is_pwsh {
            (
                "Get-ChildItem | Select-Object Name, Length".to_string(),
                "Inspects file sizes in the current directory.".to_string(),
            )
        } else {
            (
                "du -sh *".to_string(),
                "Summarizes disk usage for each entry in the current directory.".to_string(),
            )
        }
    } else {
        let trimmed_goal = goal.trim();
        let raw_risk = classify_terminal_command_risk(trimmed_goal);
        if raw_risk == CommandRiskLevel::Destructive {
            (
                trimmed_goal.to_string(),
                "Destructive command detected; review carefully before confirming execution."
                    .to_string(),
            )
        } else if is_pwsh {
            (
                "Get-ChildItem".to_string(),
                format!("Safe read-only starting command for goal: {trimmed_goal}"),
            )
        } else {
            (
                "ls -la".to_string(),
                format!("Safe read-only starting command for goal: {trimmed_goal}"),
            )
        }
    };

    let risk = classify_terminal_command_risk(&command);
    // Destructive commands ALWAYS require confirmation; Dev Commander never auto-executes commands.
    let requires_confirmation = true;

    TerminalAiSuggestion {
        command,
        explanation,
        risk,
        requires_confirmation,
        shell: shell.to_string(),
        os: os.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Codebase Q&A with Verified Citations
// ---------------------------------------------------------------------------

/// Verified clickable `file:line` citation returned by Codebase Q&A.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeCitation {
    pub file_path: String,
    pub line: u32,
    pub snippet: String,
}

/// Answer to a codebase-wide question with verified citations and transparent budget stats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodebaseQaAnswer {
    pub question: String,
    pub answer: String,
    pub citations: Vec<CodeCitation>,
    pub budget: TokenBudgetSummary,
}

/// Answers a codebase architecture question deterministically in unit tests.
#[cfg(test)]
pub fn answer_codebase_question_mock(
    workspace_root: &Path,
    question: &str,
    max_tokens: usize,
) -> DcResult<CodebaseQaAnswer> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let ignore_rules = AiIgnoreRules::load_from_workspace(workspace_root)?;
    let keywords = extract_question_keywords(question);

    let mut excluded_by_ignore = 0usize;
    let mut redacted_secrets = 0usize;
    let mut used_tokens = 0usize;
    let mut scored_hits: Vec<(usize, CodeCitation)> = Vec::new();

    let mut files = Vec::new();
    collect_workspace_files_bounded(workspace_root, &mut files)?;

    for abs_path in files {
        let Ok(rel) = abs_path.strip_prefix(workspace_root) else {
            continue;
        };
        let rel_str = normalize_rel_path_str(&rel.to_string_lossy());
        if ignore_rules.is_ignored(&rel_str) {
            excluded_by_ignore = excluded_by_ignore.saturating_add(1);
            continue;
        }

        let Ok(meta) = fs::metadata(&abs_path) else {
            continue;
        };
        if meta.len() as usize > MAX_QA_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&abs_path) else {
            continue;
        };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let (clean_text, redactions) = redact_agent_secrets(&text);
        redacted_secrets = redacted_secrets.saturating_add(redactions);
        used_tokens = used_tokens.saturating_add(estimate_tokens(&clean_text));

        for (idx, line) in clean_text.lines().enumerate() {
            let line_lower = line.to_ascii_lowercase();
            let score = keywords
                .iter()
                .filter(|kw| line_lower.contains(kw.as_str()))
                .count();
            if score > 0 {
                let snippet: String = line.trim().chars().take(160).collect();
                scored_hits.push((
                    score,
                    CodeCitation {
                        file_path: rel_str.clone(),
                        line: (idx + 1) as u32,
                        snippet,
                    },
                ));
            }
        }
    }

    scored_hits.sort_by(|(score_a, cit_a), (score_b, cit_b)| {
        score_b
            .cmp(score_a)
            .then_with(|| cit_a.file_path.cmp(&cit_b.file_path))
            .then_with(|| cit_a.line.cmp(&cit_b.line))
    });

    let citations: Vec<CodeCitation> = scored_hits
        .into_iter()
        .take(MAX_QA_CITATIONS)
        .map(|(_, c)| c)
        .collect();

    let answer = if citations.is_empty() {
        format!(
            "No direct matches found in indexed workspace files for: \"{}\".",
            question.trim()
        )
    } else {
        let refs: Vec<String> = citations
            .iter()
            .map(|c| format!("{}:{}", c.file_path, c.line))
            .collect();
        format!(
            "Found {} relevant references for \"{}\": {}.",
            citations.len(),
            question.trim(),
            refs.join(", ")
        )
    };

    Ok(CodebaseQaAnswer {
        question: question.to_string(),
        answer,
        citations,
        budget: TokenBudgetSummary {
            used_tokens,
            max_tokens,
            excluded_by_ignore,
            redacted_secrets,
        },
    })
}

#[cfg(test)]
fn collect_workspace_files_bounded(current: &Path, out: &mut Vec<PathBuf>) -> DcResult<()> {
    if out.len() >= MAX_QA_FILES {
        return Ok(());
    }
    let entries = fs::read_dir(current).map_err(|err| DcError::from_io(err, current))?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DcError::from_io(err, current))?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        if out.len() >= MAX_QA_FILES {
            break;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(name, ".git" | "node_modules" | "target" | "dist") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_workspace_files_bounded(&path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
fn extract_question_keywords(question: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "where", "what", "when", "which", "does", "from", "into", "with", "this", "that", "have",
        "about", "werden", "wird", "fliesst", "wie", "wo", "ein", "eine", "und", "der", "die",
        "das", "for", "are", "the", "and", "how",
    ];
    let mut keywords: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|tok| tok.to_ascii_lowercase())
        .filter(|tok| tok.len() >= 3 && !STOP_WORDS.contains(&tok.as_str()))
        .collect();
    keywords.sort();
    keywords.dedup();
    keywords
}

// ---------------------------------------------------------------------------
// Path & Diff Helpers
// ---------------------------------------------------------------------------

fn normalize_rel_path_str(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

fn resolve_workspace_path(workspace_root: &Path, relative_path: &str) -> DcResult<PathBuf> {
    if relative_path.trim().is_empty() || relative_path.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Workspace relative path must not be empty",
        ));
    }

    let rel = Path::new(relative_path);
    if rel.is_absolute() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Absolute paths are not permitted outside workspace root",
            rel,
        ));
    }
    for comp in rel.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Path escapes workspace root",
                    rel,
                ));
            }
            Component::Normal(_) | Component::CurDir => {}
        }
    }

    let joined = dc_core::resolve_confined_relative_path(workspace_root, rel)?;
    Ok(joined)
}

fn split_preserving_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n').collect()
}

fn compute_patch_hunks(original: &str, proposed: &str) -> Vec<AiPatchHunk> {
    if original == proposed {
        return Vec::new();
    }

    let old_lines = split_preserving_lines(original);
    let new_lines = split_preserving_lines(proposed);

    // Line-aligned LCS DP for modest files; falls back to single trimmed hunk for very large inputs.
    if old_lines.len().saturating_mul(new_lines.len()) <= 250_000 {
        let m = old_lines.len();
        let n = new_lines.len();
        let mut dp = vec![vec![0u32; n + 1]; m + 1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                if old_lines[i] == new_lines[j] {
                    dp[i][j] = dp[i + 1][j + 1] + 1;
                } else {
                    dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
                }
            }
        }

        let mut hunks = Vec::new();
        let mut i = 0usize;
        let mut j = 0usize;
        while i < m || j < n {
            if i < m && j < n && old_lines[i] == new_lines[j] {
                i += 1;
                j += 1;
                continue;
            }
            let old_start = i;
            let new_start = j;
            while i < m || j < n {
                if i < m && j < n && old_lines[i] == new_lines[j] {
                    break;
                }
                if i < m && (j == n || dp[i + 1][j] >= dp[i][j + 1]) {
                    i += 1;
                } else if j < n {
                    j += 1;
                }
            }
            let old_slice = &old_lines[old_start..i];
            let new_slice = &new_lines[new_start..j];
            hunks.push(AiPatchHunk {
                id: next_id("hunk"),
                old_start: (old_start + 1) as u32,
                old_lines: old_slice.len() as u32,
                new_start: (new_start + 1) as u32,
                new_lines: new_slice.len() as u32,
                old_text: old_slice.concat(),
                new_text: new_slice.concat(),
                status: PatchReviewStatus::Pending,
            });
        }
        return hunks;
    }

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let old_slice = &old_lines[prefix..old_end];
    let new_slice = &new_lines[prefix..new_end];

    vec![AiPatchHunk {
        id: next_id("hunk"),
        old_start: (prefix + 1) as u32,
        old_lines: old_slice.len() as u32,
        new_start: (prefix + 1) as u32,
        new_lines: new_slice.len() as u32,
        old_text: old_slice.concat(),
        new_text: new_slice.concat(),
        status: PatchReviewStatus::Pending,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn redacts_aws_github_openai_anthropic_and_pem_secrets_with_zero_leak() {
        let aws_key = "AKIAIOSFODNN7EXAMPLE";
        let aws_secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
        let gh_token = "ghp_1234567890abcdefghijklmnopqrstuv";
        let openai_key = "sk-proj-OpenAiSecretValue987654321";
        let anthropic_key = "sk-ant-api03-AnthropicSecretValue999";
        let pem_body = "MIIEowIBAAKCAQEA7fakeKeyMaterialLine123456789";

        let raw = format!(
            "aws={aws_key}\nAWS_SECRET_ACCESS_KEY={aws_secret}\ngh={gh_token}\n\
             openai={openai_key}\nanthropic={anthropic_key}\n\
             -----BEGIN RSA PRIVATE KEY-----\n{pem_body}\n-----END RSA PRIVATE KEY-----\n\
             safe_line=hello"
        );

        let (redacted, count) = redact_agent_secrets(&raw);
        assert!(count >= 6, "expected at least 6 redactions, got {count}");
        for leaked in [
            aws_key,
            aws_secret,
            gh_token,
            openai_key,
            anthropic_key,
            pem_body,
        ] {
            assert!(
                !redacted.contains(leaked),
                "secret leaked after redaction: {leaked}"
            );
        }
        assert!(redacted.contains("[REDACTED]"));
        assert!(redacted.contains("[REDACTED_PEM_KEY]"));
        assert!(redacted.contains("safe_line=hello"));
    }

    #[test]
    fn workspace_trust_blocks_shell_and_mcp_in_restricted_mode() {
        let ws = TempDir::new().expect("ws temp dir");
        let hist = TempDir::new().expect("hist temp dir");
        fs::write(ws.path().join("app.rs"), "pub fn run() {}\n").expect("write app.rs");

        // Even with Auto and user_approved=true, Restricted Mode MUST block shell & MCP!
        let mut engine =
            AgentSessionEngine::new(ws.path(), hist.path(), false, AgentApprovalPolicy::Auto)
                .expect("init untrusted engine");

        assert!(
            engine
                .authorize_tool(AgentToolKind::ReadFile, false)
                .is_ok()
        );
        assert!(
            engine
                .authorize_tool(AgentToolKind::RunShellCommand, true)
                .is_err()
        );
        assert!(engine.authorize_tool(AgentToolKind::McpTool, true).is_err());

        let result = engine
            .run_mock_agent_session("Add docs", &["app.rs".to_string()], true, false, 8_000)
            .expect("run mock session");

        assert!(
            result
                .blocked_tools
                .contains(&AgentToolKind::RunShellCommand)
        );
        assert!(result.blocked_tools.contains(&AgentToolKind::McpTool));
        assert!(result.events.iter().any(|e| matches!(
            e,
            AgentEvent::ToolCallBlocked {
                tool: AgentToolKind::RunShellCommand,
                ..
            }
        )));
    }

    #[test]
    fn dcaiignore_and_secret_redaction_prevent_leaks_in_prompt_and_session() {
        let ws = TempDir::new().expect("ws temp dir");
        let hist = TempDir::new().expect("hist temp dir");
        fs::write(
            ws.path().join(DCAIIGNORE_FILE_NAME),
            "# Sensitive exclusions\n.env\nsecrets/\n*.pem\n",
        )
        .expect("write .dcaiignore");
        fs::create_dir_all(ws.path().join("secrets")).expect("mkdir secrets");
        fs::write(ws.path().join(".env"), "SECRET=super-secret-env").expect("write .env");
        fs::write(
            ws.path().join("secrets/prod.txt"),
            "prod_password=do-not-read",
        )
        .expect("write secrets/prod.txt");
        fs::write(
            ws.path().join("src.rs"),
            "const KEY: &str = \"sk-ant-api03-neverleakme\";\npub fn ok() {}\n",
        )
        .expect("write src.rs");

        let mut engine =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Allowlist)
                .expect("init engine");

        assert!(engine.is_path_ignored(".env"));
        assert!(engine.is_path_ignored("secrets/prod.txt"));
        assert!(engine.is_path_ignored("certs/server.pem"));
        assert!(!engine.is_path_ignored("src.rs"));

        let err = engine
            .read_workspace_file_sanitized(".env")
            .expect_err(".env must be blocked by .dcaiignore");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        let (sanitized, redactions) = engine
            .read_workspace_file_sanitized("src.rs")
            .expect("read src.rs");
        assert_eq!(redactions, 1);
        assert!(!sanitized.contains("sk-ant-api03-neverleakme"));

        let res = engine
            .run_mock_agent_session(
                "Audit module",
                &[
                    ".env".to_string(),
                    "secrets/prod.txt".to_string(),
                    "src.rs".to_string(),
                ],
                true,
                false,
                4096,
            )
            .expect("run mock session");

        assert_eq!(res.budget.excluded_by_ignore, 2);
        assert!(res.budget.redacted_secrets >= 1);
        let events_json = serde_json::to_string(&res.events).expect("serialize events");
        assert!(!events_json.contains("super-secret-env"));
        assert!(!events_json.contains("do-not-read"));
        assert!(!events_json.contains("sk-ant-api03-neverleakme"));
    }

    #[test]
    fn multi_file_changeset_checkpoint_and_restore_roundtrip() {
        let ws = TempDir::new().expect("ws temp dir");
        let hist = TempDir::new().expect("hist temp dir");
        let file_a = ws.path().join("src/a.ts");
        let file_b = ws.path().join("src/b.ts");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(&file_a, "export const a = 1;\n").expect("write a.ts");
        fs::write(&file_b, "export const b = 2;\n").expect("write b.ts");

        let engine =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
                .expect("init engine");

        let mut change_set = AiChangeSet::new(
            "Refactor constants",
            "Update a.ts, keep b.ts rejected, add c.ts",
            vec![
                AiFilePatch::from_contents(
                    "src/a.ts",
                    "export const a = 1;\n",
                    "export const a = 10;\n",
                ),
                AiFilePatch::from_contents(
                    "src/b.ts",
                    "export const b = 2;\n",
                    "export const b = 20;\n",
                ),
                AiFilePatch::from_contents("src/c.ts", "", "export const c = 30;\n"),
            ],
        );

        assert!(change_set.set_file_status("src/a.ts", PatchReviewStatus::Accepted));
        assert!(change_set.set_file_status("src/b.ts", PatchReviewStatus::Rejected));
        assert!(change_set.set_file_status("src/c.ts", PatchReviewStatus::Accepted));

        let checkpoint = engine
            .apply_change_set(&mut change_set, Some("Before refactor"))
            .expect("apply change set");

        assert_eq!(
            change_set.checkpoint_id.as_deref(),
            Some(checkpoint.id.as_str())
        );
        assert_eq!(
            fs::read_to_string(&file_a).expect("read a"),
            "export const a = 10;\n"
        );
        assert_eq!(
            fs::read_to_string(&file_b).expect("read b"),
            "export const b = 2;\n"
        );
        assert_eq!(
            fs::read_to_string(ws.path().join("src/c.ts")).expect("read c"),
            "export const c = 30;\n"
        );

        let restored = engine
            .restore_checkpoint(&checkpoint.id)
            .expect("restore checkpoint");
        assert_eq!(restored, 2);
        assert_eq!(
            fs::read_to_string(&file_a).expect("read a restored"),
            "export const a = 1;\n"
        );
        assert!(
            !ws.path().join("src/c.ts").exists(),
            "newly created file must be removed on restore"
        );
    }

    #[test]
    fn cancellation_stops_agent_session_and_blocks_apply() {
        let ws = TempDir::new().expect("ws temp dir");
        let hist = TempDir::new().expect("hist temp dir");
        fs::write(ws.path().join("demo.rs"), "fn main() {}\n").expect("write demo.rs");

        let mut engine =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
                .expect("init engine");

        engine.cancel();
        let res = engine
            .run_mock_agent_session("Edit demo", &["demo.rs".to_string()], true, true, 4096)
            .expect("cancelled mock session");
        assert!(res.cancelled);
        assert!(res.change_set.is_none());

        let mut cs = AiChangeSet::new(
            "Should cancel",
            "desc",
            vec![AiFilePatch::from_contents(
                "demo.rs",
                "fn main() {}\n",
                "fn main() { println!(); }\n",
            )],
        );
        cs.accept_all();
        let err = engine
            .apply_change_set(&mut cs, None)
            .expect_err("apply must fail when cancelled");
        assert_eq!(err.code, DcErrorCode::Cancelled);
    }

    #[test]
    fn ai_code_review_detects_security_bugs_perf_maintainability_and_missing_tests() {
        let rust_diff = concat!(
            "@@ -1,2 +1,7 @@\n",
            "+pub fn query_user(id: &str) -> String {\n",
            "+    let token = \"AKIAIOSFODNN7EXAMPLE\";\n",
            "+    let sql = format!(\"SELECT * FROM users WHERE id = '{}'\", id);\n",
            "+    for item in [1, 2] {\n",
            "+        let _ = sql.clone();\n",
            "+    }\n",
            "+    std::env::var(\"X\").unwrap()\n",
            "+}\n"
        );

        let findings = run_ai_code_review(rust_diff, "crates/dc-ai/src/demo.rs");
        assert!(
            findings
                .iter()
                .any(|f| f.category == ReviewCategory::Security
                    && f.severity == ReviewSeverity::Critical)
        );
        assert!(findings.iter().any(|f| f.category == ReviewCategory::Bug));
        assert!(
            findings
                .iter()
                .any(|f| f.category == ReviewCategory::Performance)
        );
        assert!(
            findings
                .iter()
                .any(|f| f.category == ReviewCategory::MissingTest)
        );
        // Must never leak raw secret inside findings
        let serialized = serde_json::to_string(&findings).expect("serialize findings");
        assert!(!serialized.contains("AKIAIOSFODNN7EXAMPLE"));
    }

    #[test]
    fn generates_rustdoc_tsdoc_and_jsdoc_comments() {
        let rust_doc = generate_doc_comment(
            "pub fn apply_discount(amount: f64, rate: f64) -> DcResult<f64> {",
            "rust",
            "apply_discount",
        );
        assert!(rust_doc.contains("/// # Arguments"));
        assert!(rust_doc.contains("`amount`"));
        assert!(rust_doc.contains("/// # Errors"));

        let ts_doc = generate_doc_comment(
            "export function formatPrice(cents: number, currency: string): string {",
            "ts",
            "formatPrice",
        );
        assert!(ts_doc.contains("@param cents"));
        assert!(ts_doc.contains("@returns Value of type `string`"));

        let js_doc = generate_doc_comment("function sum(a, b) {", "js", "sum");
        assert!(js_doc.contains("@param {*} a"));
        assert!(js_doc.contains("@returns"));
    }

    #[test]
    fn terminal_ai_classifies_destructive_commands_and_always_requires_confirmation() {
        for destructive_goal in [
            "run rm -rf on build output",
            "git reset --hard last commit",
            "git push --force to origin",
            "DROP TABLE users",
        ] {
            let suggestion = suggest_terminal_command(destructive_goal, "zsh", "macos");
            assert_eq!(
                suggestion.risk,
                CommandRiskLevel::Destructive,
                "goal '{destructive_goal}' must be Destructive (got {:?} for '{}')",
                suggestion.risk,
                suggestion.command
            );
            assert!(
                suggestion.requires_confirmation,
                "Destructive command must ALWAYS require confirmation"
            );
        }

        let pwsh_find =
            suggest_terminal_command("find all large files over 10 MB", "pwsh", "windows");
        assert_eq!(pwsh_find.risk, CommandRiskLevel::ReadOnly);
        assert!(pwsh_find.command.contains("Get-ChildItem"));
        assert!(pwsh_find.requires_confirmation);

        let mac_find = suggest_terminal_command("find all large files over 10 MB", "zsh", "macos");
        assert_eq!(mac_find.risk, CommandRiskLevel::ReadOnly);
        assert!(mac_find.command.contains("find ."));
    }

    #[test]
    fn codebase_qa_returns_verified_citations_and_honors_ignore_and_budget() {
        let ws = TempDir::new().expect("ws temp dir");
        fs::write(ws.path().join(DCAIIGNORE_FILE_NAME), "secret.env\n").expect("write ignore");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(
            ws.path().join("src/keymap.rs"),
            "// Keymap conflict resolver\npub fn detect_keymap_conflicts() {}\n",
        )
        .expect("write keymap.rs");
        fs::write(
            ws.path().join("secret.env"),
            "detect_keymap_conflicts=sk-proj-ShouldNeverBeCited",
        )
        .expect("write secret.env");

        let answer = answer_codebase_question_mock(
            ws.path(),
            "Where are keymap conflicts detected?",
            16_000,
        )
        .expect("answer codebase qa");

        assert!(!answer.citations.is_empty());
        assert_eq!(answer.citations[0].file_path, "src/keymap.rs");
        assert!(answer.citations[0].line >= 1);
        assert_eq!(answer.budget.excluded_by_ignore, 1);
        assert!(answer.budget.used_tokens > 0);
        assert_eq!(answer.budget.max_tokens, 16_000);
        assert!(!answer.answer.contains("secret.env"));

        let items = vec![
            ContextItem::new(
                "1",
                crate::models::ContextItemKind::OpenFile,
                "a.rs",
                Some("src/keymap.rs".to_string()),
                "token=ghp_abc1234567890",
                true,
            ),
            ContextItem::new(
                "2",
                crate::models::ContextItemKind::OpenFile,
                "secret.env",
                Some("secret.env".to_string()),
                "ignored",
                true,
            ),
        ];
        let rules = AiIgnoreRules::parse("secret.env\n");
        let budget = estimate_token_budget(&items, &rules, 8_192);
        assert_eq!(budget.excluded_by_ignore, 1);
        assert_eq!(budget.redacted_secrets, 1);
        assert!(budget.used_tokens > 0);
    }

    #[test]
    fn selective_hunk_accept_and_reject_materializes_exact_partial_edit() {
        let original = "line1\nkeep1\nkeep2\nline4\n";
        let proposed = "line1_updated\nkeep1\nkeep2\nline4_updated\n";
        let mut patch = AiFilePatch::from_contents("src/sample.txt", original, proposed);

        assert_eq!(patch.hunks.len(), 2);
        let h1 = patch.hunks[0].id.clone();
        let h2 = patch.hunks[1].id.clone();

        assert!(patch.set_hunk_status(&h1, PatchReviewStatus::Accepted));
        assert!(patch.set_hunk_status(&h2, PatchReviewStatus::Rejected));
        assert_eq!(patch.status, PatchReviewStatus::Edited);

        let materialized = patch.materialize_accepted_content();
        assert_eq!(materialized, "line1_updated\nkeep1\nkeep2\nline4\n");
    }

    #[test]
    fn approval_policies_and_path_traversal_guards_enforce_boundaries() {
        let ws = TempDir::new().expect("ws temp dir");
        let hist = TempDir::new().expect("hist temp dir");

        let strict =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
                .expect("strict engine");
        assert_eq!(AgentApprovalPolicy::default(), AgentApprovalPolicy::Ask);
        assert!(
            strict
                .authorize_tool(AgentToolKind::ReadFile, false)
                .is_ok()
        );
        assert!(
            strict
                .authorize_tool(AgentToolKind::ProposeEdit, false)
                .is_err()
        );
        assert!(
            strict
                .authorize_tool(AgentToolKind::ProposeEdit, true)
                .is_ok()
        );
        assert!(
            strict
                .authorize_tool(AgentToolKind::RunShellCommand, false)
                .is_err()
        );
        assert!(
            strict
                .authorize_tool(AgentToolKind::RunShellCommand, true)
                .is_ok()
        );

        let sandbox_ok = SandboxStatus {
            available: true,
            backend: crate::sandbox::SandboxBackendKind::MacOsSeatbelt,
            label: "Test Sandbox".to_string(),
            isolates_filesystem: true,
            isolates_network: true,
            detail: "active".to_string(),
        };
        let sandbox_off = SandboxStatus::unavailable("no sandbox");

        let allowlist_active =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Allowlist)
                .expect("allowlist engine")
                .with_sandbox_status(sandbox_ok.clone());
        assert!(
            allowlist_active
                .authorize_tool(AgentToolKind::ProposeEdit, false)
                .is_ok()
        );
        assert!(
            allowlist_active
                .authorize_tool(AgentToolKind::RunShellCommand, false)
                .is_err()
        );
        // Allowlisted non-shell prefix succeeds ONLY with active sandbox
        assert!(
            allowlist_active
                .authorize_command("cargo", &["test".to_string()], false)
                .is_ok()
        );
        // Path-qualified executables (e.g. ./git or /tmp/evil/git) MUST NEVER match bare allowlist names
        assert!(
            allowlist_active
                .authorize_command("./git", &["status".to_string()], false)
                .is_err()
        );
        assert!(
            allowlist_active
                .authorize_command(r"..\cargo", &["test".to_string()], false)
                .is_err()
        );
        // Shell interpreters and metacharacters are NEVER allowlisted
        assert!(
            allowlist_active
                .authorize_command("sh", &["-c".to_string(), "cargo test".to_string()], false)
                .is_err()
        );
        assert!(
            allowlist_active
                .authorize_command("cargo", &["test; rm -rf /".to_string()], false)
                .is_err()
        );

        // Without active sandbox, NEITHER allowlist NOR auto may auto-approve shell commands!
        let allowlist_no_sb =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Allowlist)
                .expect("allowlist no sandbox")
                .with_sandbox_status(sandbox_off.clone());
        assert!(
            allowlist_no_sb
                .authorize_command("cargo", &["test".to_string()], false)
                .is_err()
        );

        let auto_no_sb =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
                .expect("auto no sandbox")
                .with_sandbox_status(sandbox_off);
        assert_eq!(
            auto_no_sb.effective_approval_policy(),
            AgentApprovalPolicy::Ask
        );
        assert!(
            auto_no_sb
                .authorize_tool(AgentToolKind::RunShellCommand, false)
                .is_err()
        );
        assert!(
            auto_no_sb
                .authorize_command("cargo", &["test".to_string()], false)
                .is_err()
        );

        let auto_active =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
                .expect("auto active sandbox")
                .with_sandbox_status(sandbox_ok);
        assert_eq!(
            auto_active.effective_approval_policy(),
            AgentApprovalPolicy::Auto
        );
        assert!(
            auto_active
                .authorize_command("cargo", &["test".to_string()], false)
                .is_ok()
        );

        let escape_err = strict
            .read_workspace_file_sanitized("../outside.txt")
            .expect_err("path traversal must fail");
        assert_eq!(escape_err.code, DcErrorCode::PermissionDenied);

        // ReDoS regression: pathological nested `**` glob must finish in milliseconds.
        let started = std::time::Instant::now();
        let pathological = "**/**/**/**/**/**/**/needle.txt";
        let haystack = format!("{}/nope.rs", "a/".repeat(40));
        assert!(!glob_match(pathological, &haystack));
        assert!(
            started.elapsed().as_millis() < 200,
            "glob_match took too long: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn atomic_multi_file_apply_rolls_back_all_prior_writes_on_partial_failure() {
        let ws = TempDir::new().expect("ws temp dir");
        let hist = TempDir::new().expect("hist temp dir");
        let src_dir = ws.path().join("src");
        fs::create_dir_all(&src_dir).expect("mkdir src");
        let file1 = src_dir.join("first.rs");
        fs::write(&file1, "pub const V: u32 = 1;\n").expect("write first");
        // Make target #3 a directory so writing a file at that path fails deterministically on all OSes!
        let colliding_dir = src_dir.join("third_is_dir");
        fs::create_dir_all(&colliding_dir).expect("mkdir colliding_dir");

        let engine =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
                .expect("init engine");

        let mut cs = AiChangeSet::new(
            "Atomic batch",
            "Should roll back file 1 and remove file 2 when file 3 fails",
            vec![
                AiFilePatch::from_contents(
                    "src/first.rs",
                    "pub const V: u32 = 1;\n",
                    "pub const V: u32 = 99;\n",
                ),
                AiFilePatch::from_contents("src/second_new.rs", "", "pub fn created() {}\n"),
                AiFilePatch::from_contents("src/third_is_dir", "", "cannot overwrite directory\n"),
            ],
        );
        cs.accept_all();

        let err = engine
            .apply_change_set(&mut cs, Some("Before atomic batch"))
            .expect_err("write to directory target must fail");
        assert!(
            err.message.contains("rolled back"),
            "error should report rollback: {}",
            err.message
        );
        // File #1 MUST have its original content restored!
        assert_eq!(
            fs::read_to_string(&file1).expect("read first after rollback"),
            "pub const V: u32 = 1;\n"
        );
        // Newly created file #2 MUST have been removed during rollback!
        assert!(
            !src_dir.join("second_new.rs").exists(),
            "newly created second file must be removed on rollback"
        );
    }

    #[test]
    fn pre_applied_acp_patch_reject_reverts_disk_partial_hunk_merges_and_checkpoint_restores_pre_write_state()
     {
        let ws = TempDir::new().expect("ws");
        let hist = TempDir::new().expect("hist");
        let src_dir = ws.path().join("src");
        fs::create_dir_all(&src_dir).expect("mkdir");

        // Multi-hunk file where an ACP agent already wrote both hunks to disk
        let original = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8\nline9\nline10\n";
        let acp_written =
            "line1_EDITED\nline2\nline3\nline4\nline5\nline6\nline7\nline8\nline9\nline10_EDITED\n";
        let existing_file = src_dir.join("multi.txt");
        let new_file = src_dir.join("created_by_acp.txt");
        fs::write(&existing_file, acp_written).expect("write post-acp existing");
        fs::write(&new_file, "brand new content\n").expect("write post-acp new");

        let engine =
            AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
                .expect("engine");

        // 1. Partial hunk accept on pre_applied_on_disk file + reject newly created file
        let mut p1 = AiFilePatch::from_contents("src/multi.txt", original, acp_written);
        assert!(
            p1.hunks.len() >= 2,
            "expected at least 2 granular hunks, got {}",
            p1.hunks.len()
        );
        p1.pre_applied_on_disk = true;
        p1.existed_before = Some(true);
        let first_hunk_id = p1.hunks[0].id.clone();
        let second_hunk_id = p1.hunks[1].id.clone();
        p1.set_hunk_status(&first_hunk_id, PatchReviewStatus::Accepted);
        p1.set_hunk_status(&second_hunk_id, PatchReviewStatus::Rejected);

        let mut p2 =
            AiFilePatch::from_contents("src/created_by_acp.txt", "", "brand new content\n");
        p2.pre_applied_on_disk = true;
        p2.existed_before = Some(false);
        p2.set_all_status(PatchReviewStatus::Rejected);

        let mut cs = AiChangeSet::new("ACP Review", "ACP multi-hunk test", vec![p1, p2]);
        let cp = engine
            .apply_change_set(&mut cs, Some("ACP Partial Apply"))
            .expect("apply_change_set");

        // Disk reflects ONLY hunk 1 accepted (hunk 2 reverted), and rejected new file is deleted!
        let after_partial = fs::read_to_string(&existing_file).expect("read multi");
        assert!(after_partial.starts_with("line1_EDITED\n"));
        assert!(after_partial.ends_with("line10\n"));
        assert!(
            !new_file.exists(),
            "rejected newly created ACP file must be removed from disk"
        );

        // 2. Restoring the checkpoint MUST restore the PRE-ACP original content!
        let restored = engine
            .restore_checkpoint(&cp.id)
            .expect("restore_checkpoint");
        assert!(restored >= 1);
        assert_eq!(
            fs::read_to_string(&existing_file).expect("read after restore"),
            original
        );

        // 3. Full reject on a pre_applied_on_disk existing file restores original content on disk
        fs::write(&existing_file, acp_written).expect("rewrite post-acp");
        let mut p_rej = AiFilePatch::from_contents("src/multi.txt", original, acp_written);
        p_rej.pre_applied_on_disk = true;
        p_rej.existed_before = Some(true);
        p_rej.set_all_status(PatchReviewStatus::Rejected);
        let mut cs_rej = AiChangeSet::new("ACP Reject", "Revert all", vec![p_rej]);
        engine
            .apply_change_set(&mut cs_rej, Some("ACP Revert All"))
            .expect("apply reject");
        assert_eq!(
            fs::read_to_string(&existing_file).expect("read after full reject"),
            original
        );
    }
}
