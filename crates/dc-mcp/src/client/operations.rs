//! MCP client capability RPC operations (`tools/*`, `resources/*`, `prompts/*`).

use super::protocol::{parse_prompts_list, parse_resources_list, parse_tools_list};
use super::{ActiveMcpSession, McpClientManager};
use crate::models::{
    McpPromptGetResult, McpPromptInfo, McpPromptMessage, McpResourceContent, McpResourceInfo,
    McpServerHealth, McpToolCallResult, McpToolInfo,
};
use crate::security::redact_secrets_in_text;
use dc_core::DcResult;
use serde_json::{Value, json};
use std::sync::Arc;

impl McpClientManager {
    /// Calls `tools/list` on an active MCP server and updates its cached tool catalog.
    pub async fn list_tools(&self, server_id: &str) -> DcResult<Vec<McpToolInfo>> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "tools/list", json!({}))
            .await?;
        let tools = parse_tools_list(server_id, &val);
        session.meta.write().await.cached_tools = tools.clone();
        Ok(tools)
    }

    /// Returns cached tools across all running MCP servers (used by the autonomous agent loop).
    pub async fn list_all_cached_tools(&self) -> Vec<McpToolInfo> {
        let handles: Vec<Arc<ActiveMcpSession>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::new();
        for h in handles {
            let meta = h.meta.read().await;
            if meta.health == McpServerHealth::Running {
                out.extend(meta.cached_tools.clone());
            }
        }
        out
    }

    /// Calls `tools/call` on an active MCP server and returns secret-redacted text + raw JSON.
    pub async fn call_tool(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> DcResult<McpToolCallResult> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(
                &session,
                "tools/call",
                json!({
                    "name": tool_name,
                    "arguments": arguments,
                }),
            )
            .await?;

        let is_error = val.get("isError").and_then(Value::as_bool).unwrap_or(false);
        let raw_content = val.get("content").cloned().unwrap_or_else(|| val.clone());
        let mut text_parts = Vec::new();
        if let Some(arr) = raw_content.as_array() {
            for item in arr {
                if let Some(t) = item.get("text").and_then(Value::as_str) {
                    text_parts.push(t.to_string());
                } else {
                    text_parts.push(item.to_string());
                }
            }
        } else if let Some(s) = raw_content.as_str() {
            text_parts.push(s.to_string());
        } else {
            text_parts.push(raw_content.to_string());
        }
        let clean_text = redact_secrets_in_text(&text_parts.join("\n"));

        Ok(McpToolCallResult {
            server_id: server_id.to_string(),
            tool_name: tool_name.to_string(),
            is_error,
            content_text: clean_text,
            raw_content,
        })
    }

    /// Calls `resources/list` on an active MCP server.
    pub async fn list_resources(&self, server_id: &str) -> DcResult<Vec<McpResourceInfo>> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "resources/list", json!({}))
            .await?;
        let resources = parse_resources_list(server_id, &val);
        session.meta.write().await.cached_resources = resources.clone();
        Ok(resources)
    }

    /// Calls `resources/read` on an active MCP server and redacts any embedded secrets.
    pub async fn read_resource(&self, server_id: &str, uri: &str) -> DcResult<McpResourceContent> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "resources/read", json!({ "uri": uri }))
            .await?;

        let first = val
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first());
        let mime_type = first
            .and_then(|c| c.get("mimeType"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let raw_text = first
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let clean_text = redact_secrets_in_text(&raw_text);

        Ok(McpResourceContent {
            server_id: server_id.to_string(),
            uri: uri.to_string(),
            mime_type,
            text: clean_text,
        })
    }

    /// Calls `prompts/list` on an active MCP server and updates its cached prompt catalog.
    pub async fn list_prompts(&self, server_id: &str) -> DcResult<Vec<McpPromptInfo>> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(&session, "prompts/list", json!({}))
            .await?;
        let prompts = parse_prompts_list(server_id, &val);
        session.meta.write().await.cached_prompts = prompts.clone();
        Ok(prompts)
    }

    /// Returns cached prompts across all running MCP servers (powers chat `/` slash commands).
    pub async fn list_all_cached_prompts(&self) -> Vec<McpPromptInfo> {
        let handles: Vec<Arc<ActiveMcpSession>> =
            self.sessions.lock().await.values().cloned().collect();
        let mut out = Vec::new();
        for h in handles {
            let meta = h.meta.read().await;
            if meta.health == McpServerHealth::Running {
                out.extend(meta.cached_prompts.clone());
            }
        }
        out
    }

    /// Calls `prompts/get` on an active MCP server and redacts any embedded secrets.
    pub async fn get_prompt(
        &self,
        server_id: &str,
        name: &str,
        arguments: Value,
    ) -> DcResult<McpPromptGetResult> {
        let session = self.require_session(server_id).await?;
        let val = self
            .send_request_on(
                &session,
                "prompts/get",
                json!({
                    "name": name,
                    "arguments": arguments,
                }),
            )
            .await?;
        let description = val
            .get("description")
            .and_then(Value::as_str)
            .map(redact_secrets_in_text);
        let mut messages = Vec::new();
        if let Some(arr) = val.get("messages").and_then(Value::as_array) {
            for item in arr {
                let role = item
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("user")
                    .to_string();
                let raw_text = if let Some(content) = item.get("content") {
                    if let Some(t) = content.get("text").and_then(Value::as_str) {
                        t.to_string()
                    } else if let Some(s) = content.as_str() {
                        s.to_string()
                    } else {
                        content.to_string()
                    }
                } else {
                    String::new()
                };
                messages.push(McpPromptMessage {
                    role,
                    text: redact_secrets_in_text(&raw_text),
                });
            }
        }
        Ok(McpPromptGetResult {
            server_id: server_id.to_string(),
            name: name.to_string(),
            description,
            messages,
        })
    }
}
