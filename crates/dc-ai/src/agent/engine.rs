use super::*;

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
    remote_mode: bool,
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
            remote_mode: false,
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

    /// Creates a remote-workspace agent session engine without reading any local filesystem paths
    /// under `workspace_root` (preventing accidental reads of colliding untrusted local folders;
    /// `.dcaiignore` and file operations are enforced remotely on `dc-server`).
    pub fn new_remote(
        workspace_root: impl Into<PathBuf>,
        history_store_dir: impl Into<PathBuf>,
        workspace_trusted: bool,
        approval_policy: AgentApprovalPolicy,
    ) -> DcResult<Self> {
        let workspace_root = workspace_root.into();
        let history_dir = history_store_dir.into();
        let ws_hash = workspace_storage_hash(&workspace_root);
        let checkpoint_index_path = history_dir
            .join("agent-checkpoints")
            .join(format!("remote-{ws_hash}.json"));
        Ok(Self {
            workspace_root,
            workspace_trusted,
            remote_mode: true,
            approval_policy,
            sandbox_status: detect_sandbox_status(),
            command_allowlist: DEFAULT_COMMAND_ALLOWLIST_PREFIXES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            ignore_rules: AiIgnoreRules::default(),
            history_store: LocalHistoryStore::new(history_dir),
            checkpoint_index_path,
            cancelled: Arc::new(AtomicBool::new(false)),
            checkpoints: Mutex::new(BTreeMap::new()),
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

    /// Returns true when this engine backs a remote `dc-server` workspace and must never touch
    /// local filesystem paths under `workspace_root()`.
    pub fn is_remote_workspace(&self) -> bool {
        self.remote_mode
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

    /// Collects all unique workspace-relative file paths affected by `checkpoint_id` and any
    /// subsequent checkpoints for the same session so callers can reload open editor buffers.
    pub fn affected_paths_from_checkpoint(
        &self,
        checkpoint_id: &str,
        session_id: Option<&str>,
    ) -> Vec<String> {
        let Some(target) = self.get_checkpoint(checkpoint_id) else {
            return Vec::new();
        };
        let eff_sid = session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(target.session_id.as_deref());
        let mut paths = BTreeSet::new();
        for entry in &target.files {
            paths.insert(entry.relative_path.clone());
        }
        for cp in self.list_checkpoints() {
            if cp.created_at_ms >= target.created_at_ms
                && (cp.session_id.is_none() || cp.session_id.as_deref() == eff_sid)
            {
                for entry in &cp.files {
                    paths.insert(entry.relative_path.clone());
                }
            }
        }
        paths.into_iter().collect()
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
}
