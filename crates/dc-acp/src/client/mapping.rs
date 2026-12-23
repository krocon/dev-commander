//! Mapping between ACP v1 schema types and Dev Commander DTOs / error codes.

use crate::models::{AcpConfigChoice, AcpConfigOption, AcpUsageSnapshot};
use agent_client_protocol::v1::schema::{
    ContentBlock, EmbeddedResourceResource, PermissionOptionKind, PlanEntryPriority,
    PlanEntryStatus, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigSelectOptions, StopReason, ToolCallStatus, ToolKind, UsageUpdate,
};
use dc_core::{DcError, DcErrorCode};

pub(super) fn map_config_options(opts: &[SessionConfigOption]) -> Vec<AcpConfigOption> {
    opts.iter()
        .map(|opt| {
            let category = opt.category.as_ref().map(|c| match c {
                SessionConfigOptionCategory::Mode => "mode".to_string(),
                SessionConfigOptionCategory::Model => "model".to_string(),
                SessionConfigOptionCategory::ModelConfig => "model_config".to_string(),
                SessionConfigOptionCategory::Speed => "speed".to_string(),
                SessionConfigOptionCategory::ThoughtLevel => "thought_level".to_string(),
                SessionConfigOptionCategory::Other(s) => s.clone(),
                _ => "other".to_string(),
            });
            match &opt.kind {
                SessionConfigKind::Select(sel) => {
                    let mut choices = Vec::new();
                    match &sel.options {
                        SessionConfigSelectOptions::Ungrouped(items) => {
                            for item in items {
                                choices.push(AcpConfigChoice {
                                    value: item.value.to_string(),
                                    name: item.name.clone(),
                                    description: item.description.clone(),
                                    group: None,
                                });
                            }
                        }
                        SessionConfigSelectOptions::Grouped(groups) => {
                            for grp in groups {
                                for item in &grp.options {
                                    choices.push(AcpConfigChoice {
                                        value: item.value.to_string(),
                                        name: item.name.clone(),
                                        description: item.description.clone(),
                                        group: Some(grp.name.clone()),
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                    AcpConfigOption {
                        id: opt.id.to_string(),
                        name: opt.name.clone(),
                        description: opt.description.clone(),
                        category,
                        kind: "select".to_string(),
                        current_value: sel.current_value.to_string(),
                        choices,
                    }
                }
                SessionConfigKind::Boolean(b) => AcpConfigOption {
                    id: opt.id.to_string(),
                    name: opt.name.clone(),
                    description: opt.description.clone(),
                    category,
                    kind: "boolean".to_string(),
                    current_value: b.current_value.to_string(),
                    choices: Vec::new(),
                },
                _ => AcpConfigOption {
                    id: opt.id.to_string(),
                    name: opt.name.clone(),
                    description: opt.description.clone(),
                    category,
                    kind: "unknown".to_string(),
                    current_value: String::new(),
                    choices: Vec::new(),
                },
            }
        })
        .collect()
}

pub(super) fn map_usage_update(usage: &UsageUpdate) -> AcpUsageSnapshot {
    AcpUsageSnapshot {
        used_tokens: usage.used,
        context_window: usage.size,
        input_tokens: None,
        output_tokens: None,
        cached_read_tokens: None,
        thought_tokens: None,
        cost_amount: usage.cost.as_ref().map(|c| c.amount),
        cost_currency: usage.cost.as_ref().map(|c| c.currency.clone()),
    }
}

pub(super) fn extract_content_block_text(block: &ContentBlock) -> Option<String> {
    match block {
        ContentBlock::Text(t) => Some(t.text.clone()),
        ContentBlock::ResourceLink(link) => {
            Some(format!("[resource: {} ({})]", link.name, link.uri))
        }
        ContentBlock::Resource(res) => match &res.resource {
            EmbeddedResourceResource::TextResourceContents(t) => Some(t.text.clone()),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn dc_err_to_acp_err(err: &DcError) -> agent_client_protocol::Error {
    match err.code {
        DcErrorCode::InvalidInput | DcErrorCode::InvalidPath => {
            agent_client_protocol::Error::invalid_params().data(err.message.clone())
        }
        DcErrorCode::NotFound => agent_client_protocol::Error::new(-32002, err.message.clone()),
        DcErrorCode::PermissionDenied => {
            agent_client_protocol::Error::invalid_request().data(err.message.clone())
        }
        _ => agent_client_protocol::Error::internal_error().data(err.message.clone()),
    }
}

pub(super) fn tool_kind_label(kind: ToolKind) -> String {
    match kind {
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Delete => "delete",
        ToolKind::Move => "move",
        ToolKind::Search => "search",
        ToolKind::Execute => "execute",
        ToolKind::Think => "think",
        ToolKind::Fetch => "fetch",
        ToolKind::SwitchMode => "switch_mode",
        ToolKind::Other | _ => "other",
    }
    .to_string()
}

pub(super) fn tool_status_label(status: ToolCallStatus) -> &'static str {
    match status {
        ToolCallStatus::Pending => "pending",
        ToolCallStatus::InProgress => "in_progress",
        ToolCallStatus::Completed => "completed",
        ToolCallStatus::Failed => "failed",
        _ => "pending",
    }
}

pub(super) fn permission_kind_label(kind: PermissionOptionKind) -> &'static str {
    match kind {
        PermissionOptionKind::AllowOnce => "allow_once",
        PermissionOptionKind::AllowAlways => "allow_always",
        PermissionOptionKind::RejectOnce => "reject_once",
        PermissionOptionKind::RejectAlways => "reject_always",
        _ => "allow_once",
    }
}

pub(super) fn plan_priority_label(priority: &PlanEntryPriority) -> &'static str {
    match priority {
        PlanEntryPriority::High => "high",
        PlanEntryPriority::Medium => "medium",
        PlanEntryPriority::Low => "low",
        _ => "medium",
    }
}

pub(super) fn plan_status_label(status: &PlanEntryStatus) -> &'static str {
    match status {
        PlanEntryStatus::Pending => "pending",
        PlanEntryStatus::InProgress => "in_progress",
        PlanEntryStatus::Completed => "completed",
        _ => "pending",
    }
}

pub(super) fn stop_reason_label(reason: StopReason) -> &'static str {
    match reason {
        StopReason::EndTurn => "end_turn",
        StopReason::MaxTurnRequests => "max_turn_requests",
        StopReason::Refusal => "refusal",
        StopReason::Cancelled => "cancelled",
        _ => "end_turn",
    }
}
