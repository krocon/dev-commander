use super::runtime::{
    SessionHubRuntime, SessionRunSlotGuard, append_transcript, now_epoch_ms,
    persist_and_emit_async, refresh_session_diff_stats_async,
};
use crate::acp_commands::reload_open_buffers_for_path;
use crate::ai_commands::{
    ActiveAgentControl, IdeAgentToolHost, agent_sessions_dir, history_dir_for_workspace,
    resolve_provider_and_key,
};
use crate::commands::BackendState;
use dc_ai::{
    AgentBudgetDecision, AgentEvent, AgentLoopV2Context, AgentLoopV2Request, AgentPlanDecision,
    AgentSessionEngine, AgentSessionHubEvent, AgentSessionKind, AgentSessionStore,
    AgentTranscriptKind, AiWorkflow, AsyncBudgetApprover, AsyncPlanApprover, AsyncToolApprover,
    CancellationHandle, ManagedAgentSession, ManagedSessionStatus, MultiSessionStore,
    PendingSessionApproval, SessionIsolationMode, run_agent_loop_v2,
};
use dc_core::{DcError, DcErrorCode};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::{Mutex as AsyncMutex, oneshot};

#[allow(clippy::too_many_arguments)]
pub(super) async fn spawn_builtin_background_task(
    state: &BackendState,
    store: MultiSessionStore,
    hub: Arc<SessionHubRuntime>,
    mut session: ManagedAgentSession,
    prompt_text: String,
    is_resume: bool,
    cancel: CancellationHandle,
    slot_guard: SessionRunSlotGuard,
    config_dir: PathBuf,
) {
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let transport = state.ai_registry.transport.clone();
    let mcp_manager = Arc::clone(&state.ai_registry.mcp_manager);
    let tool_host = IdeAgentToolHost::from_state(state);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    let pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let pending_plan: Arc<AsyncMutex<Option<oneshot::Sender<AgentPlanDecision>>>> =
        Arc::new(AsyncMutex::new(None));
    let pending_budget: Arc<AsyncMutex<Option<oneshot::Sender<AgentBudgetDecision>>>> =
        Arc::new(AsyncMutex::new(None));

    let active_agents = Arc::clone(&state.ai_registry.active_agents);
    active_agents.lock().await.insert(
        session.id.clone(),
        ActiveAgentControl {
            cancel: cancel.clone(),
            pending_approvals: Arc::clone(&pending_approvals),
            pending_plan: Arc::clone(&pending_plan),
            pending_budget: Arc::clone(&pending_budget),
        },
    );

    let session_id = session.id.clone();

    tokio::spawn(async move {
        // Owns the concurrency slot for the entire lifetime of this background turn.
        let _slot_guard = slot_guard;
        let eff_path = PathBuf::from(&session.effective_root);
        let hist_dir = history_dir_for_workspace(&config_dir);
        let v2_sessions_dir = agent_sessions_dir(&config_dir);
        let pid_clone = session.provider_id.clone();
        let policy = session.approval_policy;
        let eff_setup = eff_path.clone();
        let cfg_setup = config_dir.clone();
        let v2_dir_setup = v2_sessions_dir.clone();
        let sid_setup = session_id.clone();

        let setup_res = tokio::task::spawn_blocking(move || {
            let (provider_cfg, api_key) = resolve_provider_and_key(
                &cfg_setup,
                pid_clone.as_deref(),
                AiWorkflow::AgentLoop,
                secret_store.as_ref(),
            )?;
            let engine = AgentSessionEngine::new(&eff_setup, &hist_dir, true, policy)?;
            let resume_session = if is_resume {
                AgentSessionStore::new(&v2_dir_setup)
                    .load_session(&eff_setup, &sid_setup)
                    .ok()
            } else {
                None
            };
            let index_db =
                crate::indexer_arch_commands::workspace_index_db_path(&cfg_setup, &eff_setup);
            let user_rules = dc_ai::load_user_rules(&cfg_setup).unwrap_or_default();
            let (embed_cfg, embed_api_key) =
                crate::context_commands::load_effective_embedding_runtime_sync(
                    &cfg_setup,
                    true,
                    secret_store.as_ref(),
                );
            Ok::<_, DcError>((
                provider_cfg,
                api_key,
                engine,
                resume_session,
                index_db,
                user_rules,
                embed_cfg,
                embed_api_key,
            ))
        })
        .await;

        let (
            mut provider_cfg,
            api_key,
            engine,
            resume_session,
            index_db,
            user_rules,
            embed_cfg,
            embed_api_key,
        ) = match setup_res {
            Ok(Ok(tuple)) => tuple,
            Ok(Err(err)) => {
                session.status = ManagedSessionStatus::Error;
                session.status_detail = Some(err.message);
                session.pending_approval = None;
                session.finished_at_ms = Some(now_epoch_ms());
                persist_and_emit_async(&store, &hub, &mut session).await;
                active_agents.lock().await.remove(&session_id);
                return;
            }
            Err(err) => {
                session.status = ManagedSessionStatus::Error;
                session.status_detail = Some(err.to_string());
                session.pending_approval = None;
                session.finished_at_ms = Some(now_epoch_ms());
                persist_and_emit_async(&store, &hub, &mut session).await;
                active_agents.lock().await.remove(&session_id);
                return;
            }
        };

        if let Some(m) = session.model.as_deref().filter(|s| !s.trim().is_empty()) {
            provider_cfg.model = m.to_string();
        }

        // Serialized async persister channel so the sync `AgentEvent` callback NEVER performs
        // blocking Disk or Git I/O on a Tokio worker thread.
        let (persist_tx, mut persist_rx) =
            tokio::sync::mpsc::unbounded_channel::<(ManagedAgentSession, bool)>();
        let store_bg = store.clone();
        let hub_bg = Arc::clone(&hub);
        let persister_handle = tokio::spawn(async move {
            while let Some((mut snap, refresh_diff)) = persist_rx.recv().await {
                if refresh_diff {
                    refresh_session_diff_stats_async(&mut snap).await;
                }
                persist_and_emit_async(&store_bg, &hub_bg, &mut snap).await;
            }
        });

        let session_shared = Arc::new(StdMutex::new(session));

        let approvals_cb = Arc::clone(&pending_approvals);
        let cancel_cb = cancel.clone();
        let sess_after_tool = Arc::clone(&session_shared);
        let tx_after_tool = persist_tx.clone();
        let approver: AsyncToolApprover = Box::new(move |call| {
            let map = Arc::clone(&approvals_cb);
            let ch = cancel_cb.clone();
            let sess_ref = Arc::clone(&sess_after_tool);
            let tx_ref = tx_after_tool.clone();
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                map.lock().await.insert(call.id.clone(), tx);
                let approved = tokio::select! {
                    _ = ch.cancelled() => false,
                    res = rx => res.unwrap_or(false),
                };
                map.lock().await.remove(&call.id);
                if let Ok(mut s) = sess_ref.lock() {
                    s.pending_approval = None;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                    }
                    let _ = tx_ref.send((s.clone(), false));
                }
                approved
            })
        });

        let plan_cb = Arc::clone(&pending_plan);
        let cancel_plan = cancel.clone();
        let sess_after_plan = Arc::clone(&session_shared);
        let tx_after_plan = persist_tx.clone();
        let plan_approver: AsyncPlanApprover = Box::new(move |_summary, _steps| {
            let slot = Arc::clone(&plan_cb);
            let ch = cancel_plan.clone();
            let sess_ref = Arc::clone(&sess_after_plan);
            let tx_ref = tx_after_plan.clone();
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                *slot.lock().await = Some(tx);
                let decision = tokio::select! {
                    _ = ch.cancelled() => AgentPlanDecision::Reject,
                    res = rx => res.unwrap_or(AgentPlanDecision::Reject),
                };
                *slot.lock().await = None;
                if let Ok(mut s) = sess_ref.lock() {
                    s.pending_approval = None;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                    }
                    let _ = tx_ref.send((s.clone(), false));
                }
                decision
            })
        });

        let budget_cb = Arc::clone(&pending_budget);
        let cancel_budget = cancel.clone();
        let sess_after_budget = Arc::clone(&session_shared);
        let tx_after_budget = persist_tx.clone();
        let budget_approver: AsyncBudgetApprover = Box::new(move |_reason, _status| {
            let slot = Arc::clone(&budget_cb);
            let ch = cancel_budget.clone();
            let sess_ref = Arc::clone(&sess_after_budget);
            let tx_ref = tx_after_budget.clone();
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                *slot.lock().await = Some(tx);
                let decision = tokio::select! {
                    _ = ch.cancelled() => AgentBudgetDecision::Abort,
                    res = rx => res.unwrap_or(AgentBudgetDecision::Abort),
                };
                *slot.lock().await = None;
                if let Ok(mut s) = sess_ref.lock() {
                    s.pending_approval = None;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                    }
                    let _ = tx_ref.send((s.clone(), false));
                }
                decision
            })
        });

        let v2_store = AgentSessionStore::new(&v2_sessions_dir);
        let (mode, budget_config) = {
            let guard = session_shared.lock().unwrap_or_else(|e| e.into_inner());
            (guard.mode, guard.budget_config.clone())
        };
        let req = AgentLoopV2Request {
            session_id: session_id.clone(),
            goal: prompt_text,
            mode,
            resume_session,
            budget: budget_config,
            thinking: None,
            subagent_depth: 0,
            read_only_subagent: false,
            user_rules,
            extra_context: dc_ai::ContextBundle::default(),
            embed_config: Some(embed_cfg),
            embed_api_key,
        };
        let ctx = AgentLoopV2Context {
            engine: &engine,
            provider_config: &provider_cfg,
            api_key: api_key.as_deref(),
            transport: &transport,
            mcp_manager: Some(&mcp_manager),
            index_db_path: Some(&index_db),
            session_store: Some(&v2_store),
            tool_host: Some(&tool_host),
            cancel: &cancel,
            tool_approver: Some(&approver),
            plan_approver: Some(&plan_approver),
            budget_approver: Some(&budget_approver),
        };

        let hub_ev = Arc::clone(&hub);
        let tx_ev = persist_tx.clone();
        let session_for_cb = Arc::clone(&session_shared);

        let res = run_agent_loop_v2(req, ctx, move |ev| {
            let Ok(mut s) = session_for_cb.lock() else {
                return;
            };
            match ev {
                AgentEvent::MessageDelta { text } => {
                    hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                        session_id: s.id.clone(),
                        channel: "assistant".to_string(),
                        text,
                    });
                }
                AgentEvent::ThinkingDelta { text } => {
                    hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                        session_id: s.id.clone(),
                        channel: "thinking".to_string(),
                        text,
                    });
                }
                AgentEvent::ToolCallRequested { call } => {
                    let tool_name = format!("{:?}", call.tool);
                    let approval = PendingSessionApproval {
                        session_id: s.id.clone(),
                        approval_id: call.id.clone(),
                        approval_kind: "tool".to_string(),
                        agent_kind: AgentSessionKind::BuiltIn,
                        title: format!("Approve {tool_name}"),
                        tool_name: Some(tool_name.clone()),
                        command_or_diff_preview: call
                            .approval_preview
                            .clone()
                            .or_else(|| serde_json::to_string(&call.arguments).ok()),
                        plan_markdown: None,
                        budget_spent_usd: None,
                        budget_limit_usd: None,
                        acp_session_id: None,
                        acp_options: Vec::new(),
                    };
                    s.status = ManagedSessionStatus::AwaitingApproval;
                    s.status_detail = Some(format!("Approval needed: {tool_name}"));
                    s.pending_approval = Some(approval.clone());
                    hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                        session_id: s.id.clone(),
                        approval: Box::new(approval),
                    });
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::PlanApprovalRequested { summary, steps } => {
                    let mut md = format!("{summary}\n");
                    for (i, step) in steps.iter().enumerate() {
                        md.push_str(&format!("{}. {}\n", i + 1, step.title));
                    }
                    let approval = PendingSessionApproval {
                        session_id: s.id.clone(),
                        approval_id: "plan".to_string(),
                        approval_kind: "plan".to_string(),
                        agent_kind: AgentSessionKind::BuiltIn,
                        title: "Approve execution plan".to_string(),
                        tool_name: None,
                        command_or_diff_preview: Some(summary.clone()),
                        plan_markdown: Some(md),
                        budget_spent_usd: None,
                        budget_limit_usd: None,
                        acp_session_id: None,
                        acp_options: Vec::new(),
                    };
                    s.status = ManagedSessionStatus::AwaitingApproval;
                    s.status_detail = Some(format!("Plan awaiting approval: {summary}"));
                    s.pending_approval = Some(approval.clone());
                    hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                        session_id: s.id.clone(),
                        approval: Box::new(approval),
                    });
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::BudgetExceeded { reason, status } => {
                    let approval = PendingSessionApproval {
                        session_id: s.id.clone(),
                        approval_id: "budget".to_string(),
                        approval_kind: "budget".to_string(),
                        agent_kind: AgentSessionKind::BuiltIn,
                        title: "Budget limit reached".to_string(),
                        tool_name: None,
                        command_or_diff_preview: Some(reason.clone()),
                        plan_markdown: None,
                        budget_spent_usd: Some(status.used_cost_usd),
                        budget_limit_usd: status.max_cost_usd,
                        acp_session_id: None,
                        acp_options: Vec::new(),
                    };
                    s.status = ManagedSessionStatus::AwaitingApproval;
                    s.status_detail = Some(reason);
                    s.pending_approval = Some(approval.clone());
                    hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                        session_id: s.id.clone(),
                        approval: Box::new(approval),
                    });
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::BudgetUpdated { status } => {
                    s.used_tokens = status.used_tokens;
                    s.used_cost_usd = status.used_cost_usd;
                    s.cost_known = status.cost_known;
                    if s.status == ManagedSessionStatus::AwaitingApproval {
                        s.status = ManagedSessionStatus::Running;
                        s.status_detail = None;
                        s.pending_approval = None;
                    }
                    let _ = tx_ev.send((s.clone(), false));
                }
                AgentEvent::ChangeSetProposed { change_set } => {
                    s.change_set = Some(change_set);
                    let _ = tx_ev.send((s.clone(), true));
                }
                _ => {}
            }
        })
        .await;

        drop((approver, plan_approver, budget_approver, persist_tx));
        let _ = persister_handle.await;

        let mut final_session = match session_shared.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        final_session.pending_approval = None;

        match res {
            Ok(result) => {
                // Auto-apply staged edits inside an isolated worktree so the worktree working
                // tree reflects the agent's edits for git diff review & pre-integration gates!
                if final_session.isolation == SessionIsolationMode::Worktree
                    && let Some(mut cs) = result.change_set.clone()
                {
                    cs.accept_all();
                    let eff_apply = eff_path.clone();
                    let hist_apply = history_dir_for_workspace(&config_dir);
                    let applied_res = tokio::task::spawn_blocking(move || {
                        let eng = AgentSessionEngine::new(
                            &eff_apply,
                            &hist_apply,
                            true,
                            final_session.approval_policy,
                        )?;
                        eng.apply_change_set(&mut cs, Some("Agent session auto-apply in worktree"))
                    })
                    .await;
                    if let Ok(Ok(cp)) = applied_res {
                        for f in &cp.files {
                            let abs = eff_path.join(&f.relative_path);
                            reload_open_buffers_for_path(&editors, &lsp, &abs, None);
                        }
                    }
                } else if let Some(cs) = result.change_set {
                    final_session.change_set = Some(cs);
                }

                if !result.assistant_summary.trim().is_empty() {
                    append_transcript(
                        &mut final_session,
                        &hub,
                        AgentTranscriptKind::Assistant,
                        result.assistant_summary,
                        None,
                        None,
                        None,
                    );
                }
                final_session.used_tokens = result.budget_status.used_tokens;
                final_session.used_cost_usd = result.budget_status.used_cost_usd;
                final_session.cost_known = result.budget_status.cost_known;
                final_session.status = if cancel.is_cancelled() {
                    ManagedSessionStatus::Cancelled
                } else {
                    ManagedSessionStatus::Completed
                };
                final_session.status_detail = None;
                final_session.finished_at_ms = Some(now_epoch_ms());
                refresh_session_diff_stats_async(&mut final_session).await;
            }
            Err(err) => {
                final_session.status =
                    if cancel.is_cancelled() || err.code == DcErrorCode::Cancelled {
                        ManagedSessionStatus::Cancelled
                    } else {
                        ManagedSessionStatus::Error
                    };
                final_session.status_detail = Some(err.message.clone());
                final_session.finished_at_ms = Some(now_epoch_ms());
                append_transcript(
                    &mut final_session,
                    &hub,
                    AgentTranscriptKind::System,
                    format!("Error: {}", err.message),
                    None,
                    None,
                    Some("error".to_string()),
                );
            }
        }

        persist_and_emit_async(&store, &hub, &mut final_session).await;
        active_agents.lock().await.remove(&session_id);
    });
}
