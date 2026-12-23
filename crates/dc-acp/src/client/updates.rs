//! Handling of inbound `session/update` notifications and tool-call diff/location mapping.

use super::SessionSharedState;
use super::mapping::{
    extract_content_block_text, map_config_options, map_usage_update, plan_priority_label,
    plan_status_label, tool_kind_label, tool_status_label,
};
use crate::host::{AcpHost, build_acp_diff_item, validate_acp_file_access};
use crate::models::{
    AcpAvailableCommand, AcpEvent, AcpPlanStepDto, AcpToolCallDto, AcpToolLocationDto,
};
use agent_client_protocol::v1::schema::{
    AvailableCommandInput, PlanUpdateContent, SessionUpdate, ToolCall, ToolCallContent,
};
use std::path::Path;

pub(super) fn handle_session_update(
    shared: &SessionSharedState,
    host: &dyn AcpHost,
    workspace_root: &Path,
    update: SessionUpdate,
) {
    let session_id = shared.snapshot_info().session_id;
    match update {
        SessionUpdate::AgentMessageChunk(chunk) => {
            if let Some(text) = extract_content_block_text(&chunk.content) {
                shared.emit(AcpEvent::MessageDelta { session_id, text });
            }
        }
        SessionUpdate::AgentThoughtChunk(chunk) => {
            if let Some(text) = extract_content_block_text(&chunk.content) {
                shared.emit(AcpEvent::ThoughtDelta { session_id, text });
            }
        }
        SessionUpdate::Plan(plan) => {
            let steps: Vec<AcpPlanStepDto> = plan
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| AcpPlanStepDto {
                    id: format!("acp-plan-{}", i + 1),
                    content: e.content.clone(),
                    priority: plan_priority_label(&e.priority).to_string(),
                    status: plan_status_label(&e.status).to_string(),
                })
                .collect();
            shared.emit(AcpEvent::PlanUpdated { session_id, steps });
        }
        SessionUpdate::PlanUpdate(plan_upd) => {
            let steps = match plan_upd.plan {
                PlanUpdateContent::Items(items) => items
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| AcpPlanStepDto {
                        id: format!("{}-{}", items.plan_id, i + 1),
                        content: e.content.clone(),
                        priority: plan_priority_label(&e.priority).to_string(),
                        status: plan_status_label(&e.status).to_string(),
                    })
                    .collect(),
                PlanUpdateContent::Markdown(md) => vec![AcpPlanStepDto {
                    id: md.plan_id.to_string(),
                    content: md.content,
                    priority: "medium".to_string(),
                    status: "in_progress".to_string(),
                }],
                _ => Vec::new(),
            };
            shared.emit(AcpEvent::PlanUpdated { session_id, steps });
        }
        SessionUpdate::PlanRemoved(_) => {
            shared.emit(AcpEvent::PlanUpdated {
                session_id,
                steps: Vec::new(),
            });
        }
        SessionUpdate::ToolCall(tc) => {
            let dto = map_tool_call(&tc, host, workspace_root);
            {
                let mut calls = shared.tool_calls.lock().unwrap_or_else(|e| e.into_inner());
                calls.insert(tc.tool_call_id.to_string(), tc);
            }
            emit_tool_call_side_effects(shared, &session_id, &dto);
            shared.emit(AcpEvent::ToolCall {
                session_id,
                call: dto,
            });
        }
        SessionUpdate::ToolCallUpdate(upd) => {
            let dto = {
                let mut calls = shared.tool_calls.lock().unwrap_or_else(|e| e.into_inner());
                let key = upd.tool_call_id.to_string();
                if let Some(existing) = calls.get_mut(&key) {
                    existing.update(upd.fields);
                    map_tool_call(existing, host, workspace_root)
                } else {
                    let synthesized = ToolCall::try_from(upd)
                        .unwrap_or_else(|_| ToolCall::new(key.clone(), "Tool Call"));
                    let mapped = map_tool_call(&synthesized, host, workspace_root);
                    calls.insert(key, synthesized);
                    mapped
                }
            };
            emit_tool_call_side_effects(shared, &session_id, &dto);
            shared.emit(AcpEvent::ToolCallUpdate {
                session_id,
                call: dto,
            });
        }
        SessionUpdate::AvailableCommandsUpdate(cmd_upd) => {
            let commands: Vec<AcpAvailableCommand> = cmd_upd
                .available_commands
                .into_iter()
                .map(|c| AcpAvailableCommand {
                    name: c.name,
                    description: c.description,
                    input_hint: c.input.map(|inp| match inp {
                        AvailableCommandInput::Unstructured(u) => u.hint,
                        _ => String::new(),
                    }),
                })
                .collect();
            {
                let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.available_commands = commands.clone();
            }
            shared.emit(AcpEvent::AvailableCommandsUpdated {
                session_id,
                commands,
            });
        }
        SessionUpdate::CurrentModeUpdate(mode_upd) => {
            let mode_id = mode_upd.current_mode_id.to_string();
            let modes = {
                let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.current_mode_id = Some(mode_id.clone());
                info.modes.clone()
            };
            shared.emit(AcpEvent::ModesUpdated {
                session_id,
                modes,
                current_mode_id: Some(mode_id),
            });
        }
        SessionUpdate::ConfigOptionUpdate(cfg_upd) => {
            let mapped = map_config_options(&cfg_upd.config_options);
            {
                let mut info = shared.info.lock().unwrap_or_else(|e| e.into_inner());
                info.config_options = mapped.clone();
            }
            shared.emit(AcpEvent::ConfigOptionsUpdated {
                session_id,
                config_options: mapped,
            });
        }
        SessionUpdate::UsageUpdate(usage) => {
            let snap = map_usage_update(&usage);
            shared.emit(AcpEvent::UsageUpdated {
                session_id,
                usage: snap,
            });
        }
        _ => {}
    }
}

fn emit_tool_call_side_effects(
    shared: &SessionSharedState,
    session_id: &str,
    dto: &AcpToolCallDto,
) {
    for loc in &dto.locations {
        shared.emit(AcpEvent::FileLocationTouched {
            session_id: session_id.to_string(),
            path: loc.path.clone(),
            rel_path: loc.rel_path.clone(),
            line: loc.line,
        });
    }
    for diff in &dto.diffs {
        let already_emitted = {
            let guard = shared
                .recent_written_diffs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard
                .get(&diff.rel_path)
                .is_some_and(|prev_text| prev_text == &diff.new_text)
        };
        if already_emitted {
            continue;
        }
        shared.emit(AcpEvent::FileLocationTouched {
            session_id: session_id.to_string(),
            path: diff.path.clone(),
            rel_path: diff.rel_path.clone(),
            line: Some(1),
        });
        shared.emit(AcpEvent::DiffReported {
            session_id: session_id.to_string(),
            diff: diff.clone(),
        });
    }
}

pub(super) fn map_tool_call(
    tc: &ToolCall,
    host: &dyn AcpHost,
    workspace_root: &Path,
) -> AcpToolCallDto {
    let mut diffs = Vec::new();
    let mut terminal_ids = Vec::new();
    let mut text_parts = Vec::new();

    for item in &tc.content {
        match item {
            ToolCallContent::Diff(diff) => {
                // Enforce strict Workspace Trust, confinement, and `.dcaiignore` before
                // surfacing any agent-reported diff to the UI or Follow Agent.
                let Ok((confined, rel_path)) =
                    validate_acp_file_access(host, workspace_root, &diff.path)
                else {
                    continue;
                };
                let existed_before = diff.old_text.is_some() || confined.is_file();
                let old_text = diff.old_text.clone().unwrap_or_default();
                diffs.push(build_acp_diff_item(
                    &confined,
                    rel_path,
                    old_text,
                    diff.new_text.clone(),
                    existed_before,
                    false,
                    Some(tc.tool_call_id.to_string()),
                ));
            }
            ToolCallContent::Terminal(term) => {
                terminal_ids.push(term.terminal_id.to_string());
            }
            ToolCallContent::Content(c) => {
                if let Some(txt) = extract_content_block_text(&c.content) {
                    text_parts.push(txt);
                }
            }
            _ => {}
        }
    }

    let locations = tc
        .locations
        .iter()
        .filter_map(|loc| {
            let (confined, rel_path) =
                validate_acp_file_access(host, workspace_root, &loc.path).ok()?;
            Some(AcpToolLocationDto {
                path: confined.to_string_lossy().into_owned(),
                rel_path,
                line: loc.line,
            })
        })
        .collect();

    AcpToolCallDto {
        tool_call_id: tc.tool_call_id.to_string(),
        title: tc.title.clone(),
        name: tc.name.clone(),
        kind: tool_kind_label(tc.kind),
        status: tool_status_label(tc.status).to_string(),
        locations,
        diffs,
        terminal_ids,
        text_preview: (!text_parts.is_empty()).then(|| text_parts.join("\n")),
        raw_input_preview: tc
            .raw_input
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok()),
        raw_output_preview: tc
            .raw_output
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok()),
    }
}
