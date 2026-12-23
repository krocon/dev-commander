mod console;
mod css;
mod dom;
mod export;
#[cfg(test)]
mod mock;
mod network;
mod source_map;
#[cfg(test)]
mod tests;

pub use css::compute_css_specificity;
pub use export::{export_network_entry_as_curl, export_network_entry_as_http};
#[cfg(test)]
pub use mock::MockCdpServer;
pub use source_map::SourceMapHint;

use crate::models::{
    CdpEvent, CdpResponse, ConsoleEntryLevel, ConsoleLogEntry, CssNodeInspection, DevToolsSnapshot,
    DomNodeSnapshot, NetworkRequestEntry,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dom::{find_dom_node_recursive, search_dom_nodes_recursive};
use serde_json::Value;
use source_map::ParsedSourceMap;
use std::collections::{BTreeMap, HashMap};

/// Stateful Chrome DevTools Protocol (CDP) session ingesting wire events and command responses.
#[derive(Debug, Default)]
pub struct CdpSessionState {
    console_logs: Vec<ConsoleLogEntry>,
    network_requests: Vec<NetworkRequestEntry>,
    network_index: HashMap<String, usize>,
    dom_document: Option<DomNodeSnapshot>,
    css_inspections: BTreeMap<u64, CssNodeInspection>,
    source_maps: BTreeMap<String, ParsedSourceMap>,
    source_hints: BTreeMap<String, SourceMapHint>,
    url_prefix_mappings: Vec<(String, String)>,
    next_log_seq: u64,
}

impl CdpSessionState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a standard Source Map v3 JSON payload for a script URL.
    pub fn register_source_map_json(
        &mut self,
        script_url: impl Into<String>,
        source_map_json: &str,
    ) -> DcResult<()> {
        let parsed = ParsedSourceMap::parse_json(source_map_json)?;
        self.source_maps.insert(script_url.into(), parsed);
        Ok(())
    }

    /// Registers a lightweight source-map hint for a bundled script URL.
    pub fn register_source_map_hint(&mut self, script_url: impl Into<String>, hint: SourceMapHint) {
        self.source_hints.insert(script_url.into(), hint);
    }

    /// Registers a URL prefix -> local workspace path prefix mapping (e.g. `http://127.0.0.1:1460/` -> `src/`).
    pub fn add_url_prefix_mapping(
        &mut self,
        url_prefix: impl Into<String>,
        workspace_prefix: impl Into<String>,
    ) {
        self.url_prefix_mappings
            .push((url_prefix.into(), workspace_prefix.into()));
    }

    /// Parses and ingests a raw CDP event JSON string.
    pub fn ingest_event_json(&mut self, json: &str) -> DcResult<()> {
        let event: CdpEvent = serde_json::from_str(json).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid CDP event JSON: {err}"),
            )
        })?;
        self.ingest_event(&event)
    }

    /// Ingests a typed [`CdpEvent`] into session state.
    pub fn ingest_event(&mut self, event: &CdpEvent) -> DcResult<()> {
        let params = event.params.as_ref().unwrap_or(&Value::Null);
        match event.method.as_str() {
            "Runtime.consoleAPICalled" => self.handle_console_api_called(params),
            "Runtime.exceptionThrown" => self.handle_exception_thrown(params),
            "Network.requestWillBeSent" => self.handle_network_request_will_be_sent(params),
            "Network.responseReceived" => self.handle_network_response_received(params),
            "Network.loadingFinished" => self.handle_network_loading_finished(params),
            "Network.loadingFailed" => self.handle_network_loading_failed(params),
            _ => Ok(()),
        }
    }

    /// Parses and ingests a raw CDP command response JSON string for a given CDP method.
    pub fn ingest_response_json(&mut self, method: &str, json: &str) -> DcResult<()> {
        let response: CdpResponse = serde_json::from_str(json).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid CDP response JSON: {err}"),
            )
        })?;
        self.ingest_response(method, &response, None)
    }

    /// Ingests a typed [`CdpResponse`] for a given CDP method and optional command params (e.g. `nodeId` or `requestId`).
    pub fn ingest_response(
        &mut self,
        method: &str,
        response: &CdpResponse,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        if let Some(err) = &response.error {
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!("CDP error ({}): {}", err.code, err.message),
            ));
        }
        let result = response.result.as_ref().unwrap_or(&Value::Null);
        match method {
            "DOM.getDocument" => self.handle_dom_get_document(result),
            "CSS.getMatchedStylesForNode" => self.handle_css_matched_styles(result, command_params),
            "CSS.getComputedStyleForNode" => {
                self.handle_css_computed_styles(result, command_params)
            }
            "DOM.getBoxModel" => self.handle_dom_box_model(result, command_params),
            "Network.getResponseBody" => self.handle_network_response_body(result, command_params),
            _ => Ok(()),
        }
    }

    #[must_use]
    pub fn console_logs(&self) -> &[ConsoleLogEntry] {
        &self.console_logs
    }

    /// Filters console logs by optional level and case-insensitive substring query.
    #[must_use]
    pub fn filter_console_logs(
        &self,
        level: Option<ConsoleEntryLevel>,
        query: &str,
    ) -> Vec<&ConsoleLogEntry> {
        let needle = query.trim().to_ascii_lowercase();
        self.console_logs
            .iter()
            .filter(|entry| level.is_none_or(|lvl| entry.level == lvl))
            .filter(|entry| {
                needle.is_empty()
                    || entry.text.to_ascii_lowercase().contains(&needle)
                    || entry
                        .source_url
                        .as_deref()
                        .is_some_and(|u| u.to_ascii_lowercase().contains(&needle))
            })
            .collect()
    }

    #[must_use]
    pub fn network_requests(&self) -> &[NetworkRequestEntry] {
        &self.network_requests
    }

    #[must_use]
    pub fn network_request(&self, request_id: &str) -> Option<&NetworkRequestEntry> {
        self.network_index
            .get(request_id)
            .and_then(|&idx| self.network_requests.get(idx))
    }

    #[must_use]
    pub fn dom_document(&self) -> Option<&DomNodeSnapshot> {
        self.dom_document.as_ref()
    }

    #[must_use]
    pub fn find_dom_node(&self, node_id: u64) -> Option<&DomNodeSnapshot> {
        self.dom_document
            .as_ref()
            .and_then(|root| find_dom_node_recursive(root, node_id))
    }

    /// Searches the current DOM snapshot by CSS-like `#id`, `.class`, tag name, or text substring.
    #[must_use]
    pub fn search_dom_nodes(&self, query: &str) -> Vec<&DomNodeSnapshot> {
        let trimmed = query.trim();
        let Some(root) = self.dom_document.as_ref() else {
            return Vec::new();
        };
        if trimmed.is_empty() {
            return Vec::new();
        }
        let mut matches = Vec::new();
        search_dom_nodes_recursive(root, trimmed, &mut matches);
        matches
    }

    #[must_use]
    pub fn css_inspection(&self, node_id: u64) -> Option<&CssNodeInspection> {
        self.css_inspections.get(&node_id)
    }

    #[must_use]
    pub fn snapshot(&self) -> DevToolsSnapshot {
        DevToolsSnapshot {
            console_logs: self.console_logs.clone(),
            network_requests: self.network_requests.clone(),
            dom_document: self.dom_document.clone(),
            css_inspections: self.css_inspections.clone(),
        }
    }

    pub fn clear_console(&mut self) {
        self.console_logs.clear();
    }

    pub fn clear_network(&mut self) {
        self.network_requests.clear();
        self.network_index.clear();
    }
}

fn normalize_cdp_timestamp_ms(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 0.0;
    }
    // CDP timestamps are typically seconds (monotonic or epoch seconds); convert to ms if below 1e11.
    if raw < 100_000_000_000.0 {
        raw * 1_000.0
    } else {
        raw
    }
}
