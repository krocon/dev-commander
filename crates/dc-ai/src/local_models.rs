//! Local AI model runtime discovery (Ollama, LM Studio) for onboarding and setup (`crates/dc-ai`).

use crate::transport::AiHttpTransport;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const LOCAL_PROBE_TIMEOUT: Duration = Duration::from_millis(350);
const MAX_LOCAL_MODELS_PER_RUNTIME: usize = 12;
const MAX_LOCAL_PROBE_RESPONSE_BYTES: usize = 1024 * 1024; // 1 MiB hard cap

/// A locally running AI model discovered on loopback (Ollama or LM Studio).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LocalAiModelInfo {
    pub runtime: String,
    pub endpoint: String,
    pub model_id: String,
}

async fn read_bounded_response_json(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Option<Value> {
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return None;
    }
    let mut buf = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<Value>(&buf).ok()
}

/// Probes local loopback runtimes (Ollama `127.0.0.1:11434` and LM Studio `127.0.0.1:1234`)
/// with a tight 350 ms timeout and a 1 MiB response cap. Returns an honest empty list if neither
/// runtime is listening.
pub async fn probe_local_ai_runtimes(transport: &AiHttpTransport) -> Vec<LocalAiModelInfo> {
    let mut found = Vec::new();
    let client = transport.client();

    // 1. Ollama (`http://127.0.0.1:11434/api/tags`)
    if let Ok(resp) = client
        .get("http://127.0.0.1:11434/api/tags")
        .timeout(LOCAL_PROBE_TIMEOUT)
        .send()
        .await
        && resp.status().is_success()
        && let Some(val) = read_bounded_response_json(resp, MAX_LOCAL_PROBE_RESPONSE_BYTES).await
        && let Some(models) = val.get("models").and_then(Value::as_array)
    {
        for entry in models.iter().take(MAX_LOCAL_MODELS_PER_RUNTIME) {
            if let Some(name) = entry.get("name").and_then(Value::as_str) {
                found.push(LocalAiModelInfo {
                    runtime: "Ollama".to_string(),
                    endpoint: "http://127.0.0.1:11434".to_string(),
                    model_id: name.to_string(),
                });
            }
        }
    }

    // 2. LM Studio (`http://127.0.0.1:1234/v1/models`)
    if let Ok(resp) = client
        .get("http://127.0.0.1:1234/v1/models")
        .timeout(LOCAL_PROBE_TIMEOUT)
        .send()
        .await
        && resp.status().is_success()
        && let Some(val) = read_bounded_response_json(resp, MAX_LOCAL_PROBE_RESPONSE_BYTES).await
        && let Some(models) = val.get("data").and_then(Value::as_array)
    {
        for entry in models.iter().take(MAX_LOCAL_MODELS_PER_RUNTIME) {
            if let Some(id) = entry.get("id").and_then(Value::as_str) {
                found.push(LocalAiModelInfo {
                    runtime: "LM Studio".to_string(),
                    endpoint: "http://127.0.0.1:1234/v1".to_string(),
                    model_id: id.to_string(),
                });
            }
        }
    }

    found
}
