use super::*;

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

// ---------------------------------------------------------------------------
// Path & Diff Helpers
// ---------------------------------------------------------------------------

pub(super) fn normalize_rel_path_str(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

pub(super) fn resolve_workspace_path(
    workspace_root: &Path,
    relative_path: &str,
) -> DcResult<PathBuf> {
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

pub(super) fn split_preserving_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n').collect()
}

pub(super) fn compute_patch_hunks(original: &str, proposed: &str) -> Vec<AiPatchHunk> {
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
