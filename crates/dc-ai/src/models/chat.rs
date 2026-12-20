use super::AiUsageMetrics;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Kind of transparent context item attached to an AI request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ContextItemKind {
    Selection,
    OpenFile,
    Folder,
    Symbol,
    OpenTabs,
    Diagnostics,
    GitDiff,
    Commit,
    TerminalError,
    TestFailures,
    Url,
    Image,
    McpResource,
    ProjectRules,
    ProjectMemory,
}

/// Individual inspectable and toggleable context item sent with a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ContextItem {
    pub id: String,
    pub kind: ContextItemKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    pub content: String,
    pub byte_len: usize,
    #[serde(default)]
    pub token_estimate: usize,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub original_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub truncation_notice: Option<String>,
    #[serde(default)]
    pub redacted_secrets: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub image_base64: Option<String>,
    pub included: bool,
}

/// Estimates token count for a text payload (~4 chars/token heuristic, min 1 when non-empty).
pub fn estimate_context_tokens(content: &str) -> usize {
    let chars = content.chars().count();
    if chars == 0 { 0 } else { chars.div_ceil(4) }
}

impl ContextItem {
    pub fn new(
        id: impl Into<String>,
        kind: ContextItemKind,
        label: impl Into<String>,
        path: Option<String>,
        content: impl Into<String>,
        included: bool,
    ) -> Self {
        let content = content.into();
        let byte_len = content.len();
        let token_estimate = estimate_context_tokens(&content);
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            path,
            content,
            byte_len,
            token_estimate,
            truncated: false,
            original_bytes: None,
            truncation_notice: None,
            redacted_secrets: 0,
            mime_type: None,
            image_base64: None,
            included,
        }
    }
}

/// Transparent bundle of context items attached to an AI prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ContextBundle {
    pub items: Vec<ContextItem>,
    pub total_bytes: usize,
}

impl ContextBundle {
    pub fn new(items: Vec<ContextItem>) -> Self {
        let mut bundle = Self {
            items,
            total_bytes: 0,
        };
        bundle.recalculate_total_bytes();
        bundle
    }

    pub fn add_item(&mut self, item: ContextItem) {
        if item.included {
            self.total_bytes = self.total_bytes.saturating_add(item.byte_len);
        }
        self.items.push(item);
    }

    pub fn set_included(&mut self, id: &str, included: bool) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            if item.id == id {
                item.included = included;
                changed = true;
            }
        }
        if changed {
            self.recalculate_total_bytes();
        }
        changed
    }

    pub fn recalculate_total_bytes(&mut self) {
        self.total_bytes = self
            .items
            .iter()
            .filter(|item| item.included)
            .map(|item| item.byte_len)
            .fold(0usize, usize::saturating_add);
    }

    pub fn included_items(&self) -> impl Iterator<Item = &ContextItem> {
        self.items.iter().filter(|item| item.included)
    }

    /// Returns all included multimodal image attachments `(mime_type, base64_data, label)`.
    pub fn included_image_attachments(&self) -> Vec<(&str, &str, &str)> {
        self.included_items()
            .filter_map(|item| {
                let b64 = item
                    .image_base64
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())?;
                let mime = item
                    .mime_type
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("image/png");
                Some((mime, b64, item.label.as_str()))
            })
            .collect()
    }

    /// Renders all included context items into a deterministic prompt section.
    pub fn render_prompt_section(&self) -> String {
        let mut out = String::new();
        for item in self.included_items() {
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
            out.push_str(&item.content);
        }
        out
    }
}

/// Role of a chat message in an AI session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

/// Thinking / reasoning effort level configurable per request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ThinkingEffort {
    Off,
    Minimal,
    Low,
    #[default]
    Medium,
    High,
    #[serde(rename = "xhigh", alias = "xHigh")]
    XHigh,
    Max,
}

/// Provider-agnostic extended / adaptive thinking configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub effort: ThinkingEffort,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub budget_tokens: Option<u32>,
}

/// Structured content block inside a [`ChatMessage`] enabling verbatim round-tripping
/// of thinking blocks, cryptographic signatures, redacted thinking, and tool calls/results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChatContentBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        signature: Option<String>,
    },
    RedactedThinking {
        data: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        thought_signature: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        tool_name: Option<String>,
        content: String,
        #[serde(default)]
        is_error: bool,
    },
}

/// Single chat turn exchanged with an AI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<ChatContentBlock>,
}

impl ChatMessage {
    pub fn text(
        id: impl Into<String>,
        role: ChatRole,
        content: impl Into<String>,
        timestamp: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            role,
            content: content.into(),
            timestamp: timestamp.into(),
            blocks: Vec::new(),
        }
    }
}

/// Incremental tool-call delta surfaced while streaming tool-calling responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolCallStreamDelta {
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments_delta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_arguments: Option<Value>,
}

/// Status of a read-only workspace tool executed during an AI Chat turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatToolEventStatus {
    Running,
    Completed,
    Error,
}

/// Live notification emitted when AI Chat invokes a read-only workspace inspection tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolEvent {
    pub call_id: String,
    pub tool_name: String,
    pub status: ChatToolEventStatus,
    pub summary: String,
}

/// Incremental SSE stream chunk delivered over IPC channels to the frontend.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamChunk {
    pub delta_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redacted_thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_delta: Option<AiToolCallStreamDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_execution_event: Option<ChatToolEvent>,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_known: Option<bool>,
}

/// Structured result of an inline code generation request (`Cmd+#`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineCodeResult {
    pub original_code: String,
    pub proposed_code: String,
    pub summary: String,
    pub provider_label: String,
    pub model: String,
    pub usage: AiUsageMetrics,
}

/// Built-in IDE Quick AI workflow actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickAiActionKind {
    ExplainCode,
    FixDiagnostic,
    GenerateUnitTests,
    GenerateCommitMessage,
    GenerateInlineCode,
}

/// Provider-agnostic tool schema passed to an LLM during chat or agent turns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Structured tool invocation emitted by an LLM provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
}
