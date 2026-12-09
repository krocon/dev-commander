use super::*;

impl AgentSessionEngine {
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
            let abs_path = resolve_workspace_path(self.workspace_root(), &normalized)?;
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
pub(super) fn build_deterministic_agent_comment(path: &str, goal: &str) -> String {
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
