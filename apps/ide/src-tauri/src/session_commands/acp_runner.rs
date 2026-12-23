use super::runtime::{
    SessionHubRuntime, SessionRunSlotGuard, WorktreeAwareIdeAcpHost, append_transcript,
    now_epoch_ms, persist_and_emit_async, refresh_session_diff_stats_async,
};
use crate::acp_commands::{live_ide_mcp_endpoint, resolve_agent_descriptor};
use crate::commands::BackendState;
use crate::trust::is_workspace_trusted;
use dc_acp::{
    AcpEvent, AcpSessionLaunchConfig, discover_agents_with_trust, load_user_registry_settings,
};
use dc_ai::{
    AgentSessionHubEvent, AgentSessionKind, AgentTranscriptKind, CancellationHandle,
    ManagedAgentSession, ManagedSessionStatus, MultiSessionStore, PendingSessionApproval,
    SessionApprovalOption,
};
use dc_core::{DcError, DcErrorCode};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, broadcast};

/// Upper bound for relaying the events an ACP turn produced after its prompt response arrived.
const ACP_RELAY_DRAIN_TIMEOUT: Duration = Duration::from_secs(10);

#[allow(clippy::too_many_arguments)]
pub(super) async fn spawn_acp_background_task(
    state: &BackendState,
    store: MultiSessionStore,
    hub: Arc<SessionHubRuntime>,
    mut session: ManagedAgentSession,
    prompt_text: String,
    cancel: CancellationHandle,
    slot_guard: SessionRunSlotGuard,
    config_dir: PathBuf,
) {
    let acp_manager = Arc::clone(&state.acp_manager);
    let remote_cache = Arc::clone(&state.acp_remote_registry_cache);
    let ide_mcp_endpoint = live_ide_mcp_endpoint(state);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    let pty = Arc::clone(&state.pty);
    let session_id = session.id.clone();

    tokio::spawn(async move {
        // Owns the concurrency slot for the entire lifetime of this background turn.
        let _slot_guard = slot_guard;
        let source_ws = PathBuf::from(&session.workspace_root);
        let eff_root = PathBuf::from(&session.effective_root);

        // Ensure an ACP subprocess is running for this session (reuse & subscribe if already live!).
        let existing_session = acp_manager.get(&session_id).await.ok();
        let mut maybe_rx = existing_session.as_ref().map(|s| s.subscribe());

        if existing_session.is_none() {
            let cfg_clone = config_dir.clone();
            let ws_for_disc = source_ws.clone();
            let agent_id = session.agent_id.clone();
            let remote_cache_ref = Arc::clone(&remote_cache);

            let resolved = tokio::task::spawn_blocking(move || {
                let trusted = is_workspace_trusted(&ws_for_disc);
                let agents = discover_agents_with_trust(&cfg_clone, Some(&ws_for_disc), trusted)?;
                let user_settings = load_user_registry_settings(&cfg_clone)?;
                let mcp_servers =
                    dc_mcp::load_mcp_servers_with_trust(&cfg_clone, trusted).unwrap_or_default();
                let desc =
                    resolve_agent_descriptor(agents, &agent_id, &user_settings, &remote_cache_ref)?;
                if !desc.available {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!(
                            "ACP agent `{}` is not installed/available. {}",
                            desc.name, desc.install_hint
                        ),
                    ));
                }
                Ok::<_, DcError>((desc, user_settings, mcp_servers))
            })
            .await;

            let (agent_desc, user_settings, mcp_servers) = match resolved {
                Ok(Ok(t)) => t,
                Ok(Err(err)) => {
                    session.status = ManagedSessionStatus::Error;
                    session.status_detail = Some(err.message);
                    session.pending_approval = None;
                    session.finished_at_ms = Some(now_epoch_ms());
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    return;
                }
                Err(err) => {
                    session.status = ManagedSessionStatus::Error;
                    session.status_detail = Some(err.to_string());
                    session.pending_approval = None;
                    session.finished_at_ms = Some(now_epoch_ms());
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    return;
                }
            };

            let host = Arc::new(WorktreeAwareIdeAcpHost {
                source_workspace_root: source_ws.clone(),
                editors: Arc::clone(&editors),
                lsp: Arc::clone(&lsp),
                pty: Arc::clone(&pty),
            });

            let launch_cfg = AcpSessionLaunchConfig {
                session_id: session_id.clone(),
                agent: agent_desc,
                workspace_root: eff_root.clone(),
                resume_acp_session_id: session.acp_session_id.clone(),
                extra_env: BTreeMap::new(),
                mcp_servers,
                ide_mcp_endpoint,
                mcp_policy: user_settings.default_mcp_settings,
            };

            match acp_manager.start_session(launch_cfg, host).await {
                Ok((info, rx)) => {
                    session.acp_session_id = Some(info.acp_session_id);
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    maybe_rx = Some(rx);
                }
                Err(err) => {
                    session.status = ManagedSessionStatus::Error;
                    session.status_detail = Some(err.message);
                    session.pending_approval = None;
                    session.finished_at_ms = Some(now_epoch_ms());
                    persist_and_emit_async(&store, &hub, &mut session).await;
                    return;
                }
            }
        }

        // Relay ACP events into our Session Hub broadcast & persistent store (all Disk/Git via spawn_blocking).
        let session_shared = Arc::new(AsyncMutex::new(session));
        let assistant_buf = Arc::new(AsyncMutex::new(String::new()));
        let relay_handle = if let Some(mut rx) = maybe_rx {
            let hub_ev = Arc::clone(&hub);
            let store_ev = store.clone();
            let sess_ev = Arc::clone(&session_shared);
            let asst_ev = Arc::clone(&assistant_buf);
            let done_flag = Arc::new(AtomicBool::new(false));
            let done_flag_clone = Arc::clone(&done_flag);
            let done_signal = Arc::new(tokio::sync::Notify::new());
            let done_signal_clone = Arc::clone(&done_signal);
            let handle = tokio::spawn(async move {
                loop {
                    let ev = if done_flag_clone.load(Ordering::Relaxed) {
                        // The turn is over: relay what it already produced, then stop.
                        match rx.try_recv() {
                            Ok(ev) => ev,
                            Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    } else {
                        tokio::select! {
                            received = rx.recv() => match received {
                                Ok(ev) => ev,
                                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                                Err(broadcast::error::RecvError::Closed) => break,
                            },
                            () = done_signal_clone.notified() => continue,
                        }
                    };
                    match ev {
                        AcpEvent::MessageDelta { text, .. } => {
                            asst_ev.lock().await.push_str(&text);
                            let sid = sess_ev.lock().await.id.clone();
                            hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                                session_id: sid,
                                channel: "assistant".to_string(),
                                text,
                            });
                        }
                        AcpEvent::ThoughtDelta { text, .. } => {
                            let sid = sess_ev.lock().await.id.clone();
                            hub_ev.emit(AgentSessionHubEvent::StreamDelta {
                                session_id: sid,
                                channel: "thinking".to_string(),
                                text,
                            });
                        }
                        AcpEvent::PermissionRequested { request, .. } => {
                            let mut s = sess_ev.lock().await;
                            let approval = PendingSessionApproval {
                                session_id: s.id.clone(),
                                approval_id: request.request_id.clone(),
                                approval_kind: "acp_permission".to_string(),
                                agent_kind: AgentSessionKind::Acp,
                                title: request.title.clone(),
                                tool_name: request.tool_name.clone(),
                                command_or_diff_preview: request.preview.clone(),
                                plan_markdown: None,
                                budget_spent_usd: None,
                                budget_limit_usd: None,
                                acp_session_id: Some(s.id.clone()),
                                acp_options: request
                                    .options
                                    .iter()
                                    .map(|o| SessionApprovalOption {
                                        option_id: o.option_id.clone(),
                                        name: o.name.clone(),
                                        kind: o.kind.clone(),
                                    })
                                    .collect(),
                            };
                            s.status = ManagedSessionStatus::AwaitingApproval;
                            s.status_detail = Some(request.title.clone());
                            s.pending_approval = Some(approval.clone());
                            hub_ev.emit(AgentSessionHubEvent::ApprovalRequested {
                                session_id: s.id.clone(),
                                approval: Box::new(approval),
                            });
                            persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                        }
                        AcpEvent::UsageUpdated { usage, .. } => {
                            let mut s = sess_ev.lock().await;
                            if usage.used_tokens > 0 {
                                s.used_tokens = usage.used_tokens;
                            }
                            if let Some(cost) = usage.cost_amount {
                                s.used_cost_usd = cost;
                                s.cost_known = true;
                            }
                            persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                        }
                        AcpEvent::DiffReported { .. } => {
                            let mut s = sess_ev.lock().await;
                            if s.status == ManagedSessionStatus::AwaitingApproval
                                || s.pending_approval.is_some()
                            {
                                s.status = ManagedSessionStatus::Running;
                                s.status_detail = None;
                                s.pending_approval = None;
                            }
                            refresh_session_diff_stats_async(&mut s).await;
                            persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                        }
                        AcpEvent::ToolCallUpdate { call, .. } => {
                            let mut s = sess_ev.lock().await;
                            if (s.status == ManagedSessionStatus::AwaitingApproval
                                || s.pending_approval.is_some())
                                && call.status != "pending"
                            {
                                s.status = ManagedSessionStatus::Running;
                                s.status_detail = None;
                                s.pending_approval = None;
                                persist_and_emit_async(&store_ev, &hub_ev, &mut s).await;
                            }
                        }
                        _ => {}
                    }
                }
            });
            Some((handle, done_flag, done_signal))
        } else {
            None
        };

        // Run the ACP prompt turn while also listening for cancellation.
        let acp_mgr_cancel = Arc::clone(&acp_manager);
        let sid_cancel = session_id.clone();
        let prompt_res = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = acp_mgr_cancel.cancel_prompt(&sid_cancel).await;
                Err(DcError::new(DcErrorCode::Cancelled, "Session cancelled by user"))
            }
            res = acp_manager.send_prompt(&session_id, &prompt_text, &[]) => res,
        };

        // Brief yield so notifications still in flight behind the prompt response arrive.
        tokio::time::sleep(Duration::from_millis(60)).await;
        if let Some((mut handle, done_flag, done_signal)) = relay_handle {
            // Let the relay finish everything the turn produced before reading its results. An
            // event handler can be busy with Git or disk work for longer than the yield above
            // (process spawns are slow on Windows); aborting it there dropped the events queued
            // behind it, including the agent's final message.
            done_flag.store(true, Ordering::Relaxed);
            done_signal.notify_one();
            if tokio::time::timeout(ACP_RELAY_DRAIN_TIMEOUT, &mut handle)
                .await
                .is_err()
            {
                handle.abort();
            }
        }

        let mut final_session = session_shared.lock().await.clone();
        final_session.pending_approval = None;
        let collected_text = assistant_buf.lock().await.clone();
        if !collected_text.trim().is_empty() {
            append_transcript(
                &mut final_session,
                &hub,
                AgentTranscriptKind::Assistant,
                collected_text,
                None,
                None,
                None,
            );
        }

        match prompt_res {
            Ok(turn) => {
                if let Some(usage) = turn.usage {
                    if usage.used_tokens > 0 {
                        final_session.used_tokens = usage.used_tokens;
                    }
                    if let Some(cost) = usage.cost_amount {
                        final_session.used_cost_usd = cost;
                        final_session.cost_known = true;
                    }
                }
                final_session.status = if cancel.is_cancelled() || turn.stop_reason == "cancelled" {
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
    });
}
