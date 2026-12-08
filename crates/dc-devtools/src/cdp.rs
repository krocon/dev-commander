#[cfg(test)]
use crate::models::CdpCommand;
use crate::models::{
    CdpEvent, CdpResponse, ConsoleEntryLevel, ConsoleLogEntry, ConsoleStackFrame, CssBoxEdges,
    CssBoxModel, CssComputedStyleEntry, CssMatchedRule, CssNodeInspection, CssPropertyEntry,
    DevToolsSnapshot, DomNodeSnapshot, NetworkRequestEntry, NetworkTiming,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// Simple per-script source-map hint mapping generated lines to workspace source lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMapHint {
    pub original_file: String,
    pub line_offset: i32,
}

/// Decoded Source Map v3 segment on a single generated line (0-based positions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SourceMapSegment {
    generated_col: u32,
    source_idx: usize,
    original_line: u32,
    original_col: u32,
}

/// Parsed subset of a standard Source Map v3 document for stack-frame resolution.
#[derive(Debug, Clone)]
struct ParsedSourceMap {
    sources: Vec<String>,
    lines: Vec<Vec<SourceMapSegment>>,
}

impl ParsedSourceMap {
    fn parse_json(raw: &str) -> DcResult<Self> {
        let value: Value = serde_json::from_str(raw).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid source map JSON: {err}"),
            )
        })?;
        let source_root = value
            .get("sourceRoot")
            .and_then(Value::as_str)
            .unwrap_or("");
        let sources = value
            .get("sources")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|src| {
                        if source_root.is_empty() {
                            src.to_owned()
                        } else {
                            format!(
                                "{}/{}",
                                source_root.trim_end_matches('/'),
                                src.trim_start_matches('/')
                            )
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mappings = value.get("mappings").and_then(Value::as_str).unwrap_or("");
        let lines = decode_vlq_mappings(mappings)?;
        Ok(Self { sources, lines })
    }

    /// Resolves a 1-based generated `(line, column)` to `(original_file, 1-based line, 1-based col)`.
    fn resolve(&self, line_1based: u32, col_1based: u32) -> Option<(String, u32, u32)> {
        let line_idx = line_1based.checked_sub(1)? as usize;
        let target_col = col_1based.saturating_sub(1);
        let segments = self.lines.get(line_idx)?;
        if segments.is_empty() {
            return None;
        }
        let mut best = segments[0];
        for seg in segments {
            if seg.generated_col <= target_col {
                best = *seg;
            } else {
                break;
            }
        }
        let file = self.sources.get(best.source_idx)?.clone();
        Some((file, best.original_line + 1, best.original_col + 1))
    }
}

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

    fn handle_console_api_called(&mut self, params: &Value) -> DcResult<()> {
        let level_str = params.get("type").and_then(Value::as_str).unwrap_or("log");
        let level = ConsoleEntryLevel::from_cdp_type(level_str);
        let timestamp_ms = normalize_cdp_timestamp_ms(
            params
                .get("timestamp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );

        let args = params
            .get("args")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(format_remote_object).collect::<Vec<_>>())
            .unwrap_or_default();
        let text = args.join(" ");

        let stack_trace = parse_stack_trace(params.get("stackTrace"))
            .into_iter()
            .map(|frame| self.resolve_frame_hint(frame))
            .collect::<Vec<_>>();

        let (source_url, line_number) = stack_trace
            .first()
            .map(|top| {
                (
                    Some(top.source_file.clone().unwrap_or_else(|| top.url.clone())),
                    Some(top.source_line.unwrap_or(top.line_number)),
                )
            })
            .unwrap_or((None, None));

        self.next_log_seq += 1;
        self.console_logs.push(ConsoleLogEntry {
            id: format!("log-{}", self.next_log_seq),
            level,
            text,
            args,
            timestamp_ms,
            stack_trace,
            source_url,
            line_number,
        });
        Ok(())
    }

    fn handle_exception_thrown(&mut self, params: &Value) -> DcResult<()> {
        let timestamp_ms = normalize_cdp_timestamp_ms(
            params
                .get("timestamp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );
        let details = params.get("exceptionDetails").unwrap_or(&Value::Null);
        let base_text = details
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("Uncaught exception");
        let exception_desc = details
            .get("exception")
            .and_then(|exc| exc.get("description").and_then(Value::as_str))
            .unwrap_or("");
        let text = if exception_desc.is_empty() {
            base_text.to_owned()
        } else {
            format!("{base_text}: {exception_desc}")
        };

        let mut stack_trace = parse_stack_trace(details.get("stackTrace"))
            .into_iter()
            .map(|frame| self.resolve_frame_hint(frame))
            .collect::<Vec<_>>();
        if stack_trace.is_empty()
            && let Some(url) = details.get("url").and_then(Value::as_str)
        {
            let line = details
                .get("lineNumber")
                .and_then(Value::as_u64)
                .map_or(1, |n| (n + 1) as u32);
            let col = details
                .get("columnNumber")
                .and_then(Value::as_u64)
                .map_or(1, |n| (n + 1) as u32);
            stack_trace.push(self.resolve_frame_hint(ConsoleStackFrame {
                function_name: "(anonymous)".to_owned(),
                url: url.to_owned(),
                line_number: line,
                column_number: col,
                source_file: None,
                source_line: None,
                source_column: None,
            }));
        }

        let (source_url, line_number) = stack_trace
            .first()
            .map(|top| {
                (
                    Some(top.source_file.clone().unwrap_or_else(|| top.url.clone())),
                    Some(top.source_line.unwrap_or(top.line_number)),
                )
            })
            .unwrap_or((None, None));

        self.next_log_seq += 1;
        self.console_logs.push(ConsoleLogEntry {
            id: format!("log-{}", self.next_log_seq),
            level: ConsoleEntryLevel::Error,
            text: text.clone(),
            args: vec![text],
            timestamp_ms,
            stack_trace,
            source_url,
            line_number,
        });
        Ok(())
    }

    fn resolve_frame_hint(&self, mut frame: ConsoleStackFrame) -> ConsoleStackFrame {
        if let Some(smap) = self.source_maps.get(&frame.url)
            && let Some((file, line, col)) = smap.resolve(frame.line_number, frame.column_number)
        {
            frame.source_file = Some(file);
            frame.source_line = Some(line);
            frame.source_column = Some(col);
            return frame;
        }

        if let Some(hint) = self.source_hints.get(&frame.url) {
            let shifted = i64::from(frame.line_number) + i64::from(hint.line_offset);
            frame.source_file = Some(hint.original_file.clone());
            frame.source_line = Some(shifted.max(1) as u32);
            frame.source_column = Some(frame.column_number);
            return frame;
        }

        for (url_prefix, ws_prefix) in &self.url_prefix_mappings {
            if let Some(rest) = frame.url.strip_prefix(url_prefix) {
                let clean_rest = rest.split(['?', '#']).next().unwrap_or(rest);
                let resolved = if ws_prefix.is_empty() {
                    clean_rest.to_owned()
                } else {
                    format!(
                        "{}/{}",
                        ws_prefix.trim_end_matches('/'),
                        clean_rest.trim_start_matches('/')
                    )
                };
                frame.source_file = Some(resolved);
                frame.source_line = Some(frame.line_number);
                frame.source_column = Some(frame.column_number);
                return frame;
            }
        }

        frame
    }

    fn handle_network_request_will_be_sent(&mut self, params: &Value) -> DcResult<()> {
        let request_id = params
            .get("requestId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Network.requestWillBeSent missing requestId",
                )
            })?
            .to_owned();
        let req = params.get("request").unwrap_or(&Value::Null);
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_ascii_uppercase();
        let url = req
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let request_headers = extract_headers_map(req.get("headers"));
        let request_body = req
            .get("postData")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let resource_type = params
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("Other")
            .to_owned();
        let start_timestamp_ms = normalize_cdp_timestamp_ms(
            params
                .get("timestamp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );

        let entry = NetworkRequestEntry {
            request_id: request_id.clone(),
            method,
            url,
            status: 0,
            status_text: String::new(),
            mime_type: String::new(),
            resource_type,
            size_bytes: 0,
            duration_ms: 0.0,
            request_headers,
            response_headers: BTreeMap::new(),
            request_body,
            response_body: None,
            timing: NetworkTiming::default(),
            start_timestamp_ms,
            completed: false,
        };

        if let Some(&idx) = self.network_index.get(&request_id) {
            if let Some(existing) = self.network_requests.get_mut(idx) {
                *existing = entry;
            }
        } else {
            let idx = self.network_requests.len();
            self.network_requests.push(entry);
            self.network_index.insert(request_id, idx);
        }
        Ok(())
    }

    fn handle_network_response_received(&mut self, params: &Value) -> DcResult<()> {
        let request_id = params
            .get("requestId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Network.responseReceived missing requestId",
                )
            })?;
        let resp = params.get("response").unwrap_or(&Value::Null);
        let status = resp.get("status").and_then(Value::as_u64).unwrap_or(0) as u16;
        let status_text = resp
            .get("statusText")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mime_type = resp
            .get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let response_headers = extract_headers_map(resp.get("headers"));
        let encoded_len = resp
            .get("encodedDataLength")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let resp_ts_ms = normalize_cdp_timestamp_ms(
            params
                .get("timestamp")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );
        let parsed_timing = parse_cdp_timing(resp.get("timing"));

        let idx = if let Some(&idx) = self.network_index.get(request_id) {
            idx
        } else {
            let url = resp
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let resource_type = params
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("Other")
                .to_owned();
            let new_idx = self.network_requests.len();
            self.network_requests.push(NetworkRequestEntry {
                request_id: request_id.to_owned(),
                method: "GET".to_owned(),
                url,
                status: 0,
                status_text: String::new(),
                mime_type: String::new(),
                resource_type,
                size_bytes: 0,
                duration_ms: 0.0,
                request_headers: BTreeMap::new(),
                response_headers: BTreeMap::new(),
                request_body: None,
                response_body: None,
                timing: NetworkTiming::default(),
                start_timestamp_ms: resp_ts_ms,
                completed: false,
            });
            self.network_index.insert(request_id.to_owned(), new_idx);
            new_idx
        };

        if let Some(entry) = self.network_requests.get_mut(idx) {
            entry.status = status;
            entry.status_text = status_text;
            entry.mime_type = mime_type;
            entry.response_headers = response_headers;
            if encoded_len > 0 {
                entry.size_bytes = encoded_len;
            }
            if let Some(timing) = parsed_timing {
                entry.timing = timing;
                if entry.timing.total_ms > 0.0 {
                    entry.duration_ms = entry.timing.total_ms;
                }
            }
            if resp_ts_ms > entry.start_timestamp_ms {
                let elapsed = resp_ts_ms - entry.start_timestamp_ms;
                if elapsed > entry.duration_ms {
                    entry.duration_ms = elapsed;
                    entry.timing.total_ms = elapsed;
                }
            }
        }
        Ok(())
    }

    fn handle_network_loading_finished(&mut self, params: &Value) -> DcResult<()> {
        let Some(request_id) = params.get("requestId").and_then(Value::as_str) else {
            return Ok(());
        };
        let Some(&idx) = self.network_index.get(request_id) else {
            return Ok(());
        };
        if let Some(entry) = self.network_requests.get_mut(idx) {
            if let Some(len) = params.get("encodedDataLength").and_then(Value::as_u64) {
                entry.size_bytes = len;
            }
            if let Some(ts) = params.get("timestamp").and_then(Value::as_f64) {
                let end_ms = normalize_cdp_timestamp_ms(ts);
                if end_ms >= entry.start_timestamp_ms {
                    let total_ms = end_ms - entry.start_timestamp_ms;
                    if total_ms > entry.duration_ms {
                        let extra_download = (total_ms - entry.duration_ms).max(0.0);
                        entry.timing.download_ms += extra_download;
                        entry.duration_ms = total_ms;
                        entry.timing.total_ms = total_ms;
                    }
                }
            }
            entry.completed = true;
        }
        Ok(())
    }

    fn handle_network_loading_failed(&mut self, params: &Value) -> DcResult<()> {
        let Some(request_id) = params.get("requestId").and_then(Value::as_str) else {
            return Ok(());
        };
        let Some(&idx) = self.network_index.get(request_id) else {
            return Ok(());
        };
        if let Some(entry) = self.network_requests.get_mut(idx) {
            let error_text = params
                .get("errorText")
                .and_then(Value::as_str)
                .unwrap_or("net::ERR_FAILED");
            entry.status_text = error_text.to_owned();
            entry.completed = true;
        }
        Ok(())
    }

    fn handle_network_response_body(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let request_id = command_params
            .and_then(|p| p.get("requestId"))
            .and_then(Value::as_str)
            .or_else(|| result.get("requestId").and_then(Value::as_str));
        let Some(request_id) = request_id else {
            return Ok(());
        };
        let Some(&idx) = self.network_index.get(request_id) else {
            return Ok(());
        };
        if let Some(body) = result.get("body").and_then(Value::as_str)
            && let Some(entry) = self.network_requests.get_mut(idx)
        {
            entry.response_body = Some(body.to_owned());
            if entry.size_bytes == 0 {
                entry.size_bytes = body.len() as u64;
            }
        }
        Ok(())
    }

    fn handle_dom_get_document(&mut self, result: &Value) -> DcResult<()> {
        let root_val = result.get("root").ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "DOM.getDocument result missing root node",
            )
        })?;
        let root = parse_dom_node(root_val, 0)?;
        self.dom_document = Some(root);
        Ok(())
    }

    fn handle_css_matched_styles(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let node_id = command_params
            .and_then(|p| p.get("nodeId"))
            .and_then(Value::as_u64)
            .or_else(|| result.get("nodeId").and_then(Value::as_u64))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "CSS.getMatchedStylesForNode missing nodeId",
                )
            })?;

        let mut rules: Vec<CssMatchedRule> = Vec::new();

        if let Some(inline_style) = result.get("inlineStyle") {
            let props = parse_css_properties(inline_style);
            if !props.is_empty() {
                rules.push(CssMatchedRule {
                    selector: "element.style".to_owned(),
                    origin: "inline".to_owned(),
                    specificity: [u32::MAX, 0, 0],
                    source_url: None,
                    line_number: None,
                    properties: props,
                });
            }
        }

        if let Some(matched) = result.get("matchedCSSRules").and_then(Value::as_array) {
            for item in matched {
                let Some(rule) = item.get("rule") else {
                    continue;
                };
                let selector = rule
                    .get("selectorList")
                    .and_then(|sl| sl.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("*")
                    .to_owned();
                let origin = rule
                    .get("origin")
                    .and_then(Value::as_str)
                    .unwrap_or("regular")
                    .to_owned();
                let source_url = rule
                    .get("sourceURL")
                    .or_else(|| rule.get("styleSheetId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let line_number = rule
                    .get("style")
                    .and_then(|st| st.get("range"))
                    .and_then(|r| r.get("startLine"))
                    .and_then(Value::as_u64)
                    .map(|l| (l + 1) as u32);
                let properties = rule
                    .get("style")
                    .map(parse_css_properties)
                    .unwrap_or_default();
                let specificity = compute_css_specificity(&selector);
                rules.push(CssMatchedRule {
                    selector,
                    origin,
                    specificity,
                    source_url,
                    line_number,
                    properties,
                });
            }
        }

        // Order matched rules from highest cascade priority to lowest (inline -> specificity desc -> later rule first).
        let mut with_order: Vec<(usize, CssMatchedRule)> = rules.into_iter().enumerate().collect();
        with_order.sort_by(|(idx_a, a), (idx_b, b)| {
            let rank_a = rule_origin_rank(&a.origin);
            let rank_b = rule_origin_rank(&b.origin);
            rank_b
                .cmp(&rank_a)
                .then_with(|| b.specificity.cmp(&a.specificity))
                .then_with(|| idx_b.cmp(idx_a))
        });
        let mut sorted_rules: Vec<CssMatchedRule> =
            with_order.into_iter().map(|(_, r)| r).collect();
        mark_overridden_properties(&mut sorted_rules);

        let selector_summary = self
            .find_dom_node(node_id)
            .map(format_dom_selector_summary)
            .unwrap_or_else(|| format!("node#{node_id}"));

        let entry = self
            .css_inspections
            .entry(node_id)
            .or_insert_with(|| CssNodeInspection {
                node_id,
                selector_summary: selector_summary.clone(),
                matched_rules: Vec::new(),
                computed_styles: Vec::new(),
                box_model: CssBoxModel::default(),
            });
        entry.selector_summary = selector_summary;
        entry.matched_rules = sorted_rules;
        Ok(())
    }

    fn handle_css_computed_styles(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let node_id = command_params
            .and_then(|p| p.get("nodeId"))
            .and_then(Value::as_u64)
            .or_else(|| result.get("nodeId").and_then(Value::as_u64))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "CSS.getComputedStyleForNode missing nodeId",
                )
            })?;

        let mut computed_styles = result
            .get("computedStyle")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let name = item.get("name").and_then(Value::as_str)?.to_owned();
                        let value = item.get("value").and_then(Value::as_str)?.to_owned();
                        Some(CssComputedStyleEntry { name, value })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        computed_styles.sort_by(|a, b| a.name.cmp(&b.name));

        let derived_box = derive_box_model_from_computed(&computed_styles);
        let selector_summary = self
            .find_dom_node(node_id)
            .map(format_dom_selector_summary)
            .unwrap_or_else(|| format!("node#{node_id}"));

        let entry = self
            .css_inspections
            .entry(node_id)
            .or_insert_with(|| CssNodeInspection {
                node_id,
                selector_summary: selector_summary.clone(),
                matched_rules: Vec::new(),
                computed_styles: Vec::new(),
                box_model: CssBoxModel::default(),
            });
        entry.selector_summary = selector_summary;
        entry.computed_styles = computed_styles;
        if entry.box_model.content_width == 0.0 && entry.box_model.content_height == 0.0 {
            entry.box_model = derived_box;
        }
        Ok(())
    }

    fn handle_dom_box_model(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let node_id = command_params
            .and_then(|p| p.get("nodeId"))
            .and_then(Value::as_u64)
            .or_else(|| result.get("nodeId").and_then(Value::as_u64))
            .ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "DOM.getBoxModel missing nodeId")
            })?;
        let Some(model) = result.get("model") else {
            return Ok(());
        };
        let content = parse_quad(model.get("content"));
        let padding = parse_quad(model.get("padding"));
        let border = parse_quad(model.get("border"));
        let margin = parse_quad(model.get("margin"));

        let box_model = CssBoxModel {
            content_width: (content.right - content.left).max(0.0),
            content_height: (content.bottom - content.top).max(0.0),
            padding: quad_diff(padding, content),
            border: quad_diff(border, padding),
            margin: quad_diff(margin, border),
        };

        let selector_summary = self
            .find_dom_node(node_id)
            .map(format_dom_selector_summary)
            .unwrap_or_else(|| format!("node#{node_id}"));

        let entry = self
            .css_inspections
            .entry(node_id)
            .or_insert_with(|| CssNodeInspection {
                node_id,
                selector_summary: selector_summary.clone(),
                matched_rules: Vec::new(),
                computed_styles: Vec::new(),
                box_model,
            });
        entry.selector_summary = selector_summary;
        entry.box_model = box_model;
        Ok(())
    }
}

/// Exports a captured [`NetworkRequestEntry`] as a Dev Commander `.http` file request block.
#[must_use]
pub fn export_network_entry_as_http(entry: &NetworkRequestEntry) -> String {
    let mut out = String::new();
    let method = if entry.method.trim().is_empty() {
        "GET"
    } else {
        entry.method.trim()
    };
    let _ = writeln!(out, "### {method} {}", entry.url);
    let _ = writeln!(out, "{method} {}", entry.url);

    for (name, value) in &entry.request_headers {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let _ = writeln!(out, "{trimmed}: {value}");
    }

    if let Some(body) = entry.request_body.as_deref()
        && !body.is_empty()
    {
        out.push('\n');
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
    }

    out
}

/// Exports a captured [`NetworkRequestEntry`] as a POSIX `curl` command with safe single-quoting.
#[must_use]
pub fn export_network_entry_as_curl(entry: &NetworkRequestEntry) -> String {
    let method = if entry.method.trim().is_empty() {
        "GET"
    } else {
        entry.method.trim()
    };
    let mut parts = vec![format!(
        "curl -X {method} {}",
        shell_single_quote(&entry.url)
    )];

    for (name, value) in &entry.request_headers {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let combined = format!("{trimmed}: {value}");
        parts.push(format!("-H {}", shell_single_quote(&combined)));
    }

    if let Some(body) = entry.request_body.as_deref()
        && !body.is_empty()
    {
        parts.push(format!("--data-raw {}", shell_single_quote(body)));
    }

    parts.join(" \\\n  ")
}

/// Deterministic in-memory mock CDP server for unit tests only.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct MockCdpServer {
    target_url: String,
    dom_root: Value,
    response_bodies: BTreeMap<String, String>,
}

#[cfg(test)]
impl Default for MockCdpServer {
    fn default() -> Self {
        Self::new("http://127.0.0.1:1460")
    }
}

#[cfg(test)]
impl MockCdpServer {
    #[must_use]
    pub fn new(target_url: impl Into<String>) -> Self {
        let target_url = target_url.into();
        let title_text = json!({
            "nodeId": 8,
            "nodeType": 3,
            "nodeName": "#text",
            "localName": "",
            "nodeValue": "Dev Commander Web Studio"
        });
        let title_node = json!({
            "nodeId": 7,
            "nodeType": 1,
            "nodeName": "H1",
            "localName": "h1",
            "attributes": ["class", "card-title"],
            "children": [title_text]
        });
        let card_node = json!({
            "nodeId": 6,
            "nodeType": 1,
            "nodeName": "SECTION",
            "localName": "section",
            "attributes": ["id", "hero-card", "class", "card active"],
            "children": [title_node]
        });
        let main_node = json!({
            "nodeId": 5,
            "nodeType": 1,
            "nodeName": "MAIN",
            "localName": "main",
            "attributes": ["id", "app-root", "class", "shell"],
            "children": [card_node]
        });
        let head_node = json!({
            "nodeId": 3,
            "nodeType": 1,
            "nodeName": "HEAD",
            "localName": "head",
            "attributes": [],
            "children": []
        });
        let body_node = json!({
            "nodeId": 4,
            "nodeType": 1,
            "nodeName": "BODY",
            "localName": "body",
            "attributes": ["data-theme", "dark"],
            "children": [main_node]
        });
        let html_node = json!({
            "nodeId": 2,
            "nodeType": 1,
            "nodeName": "HTML",
            "localName": "html",
            "attributes": ["lang", "en"],
            "children": [head_node, body_node]
        });
        let dom_root = json!({
            "nodeId": 1,
            "nodeType": 9,
            "nodeName": "#document",
            "localName": "",
            "nodeValue": "",
            "children": [html_node]
        });

        let mut response_bodies = BTreeMap::new();
        response_bodies.insert(
            "req-doc-1".to_owned(),
            "<!doctype html><html><body><main id=\"app-root\"></main></body></html>".to_owned(),
        );
        response_bodies.insert(
            "req-css-2".to_owned(),
            ".card { color: #888888; padding: 8px; }\n#hero-card.card.active { color: var(--dc-text-primary); padding: 16px; }".to_owned(),
        );
        response_bodies.insert(
            "req-api-3".to_owned(),
            r#"{"status":"ok","items":[{"id":1,"name":"Super Editor"}]}"#.to_owned(),
        );
        response_bodies.insert(
            "req-api-4".to_owned(),
            r#"{"created":true,"id":42}"#.to_owned(),
        );

        Self {
            target_url,
            dom_root,
            response_bodies,
        }
    }

    /// Produces realistic deterministic CDP events (console logs + network lifecycle).
    #[must_use]
    pub fn initial_events(&self) -> Vec<CdpEvent> {
        let base = self.target_url.trim_end_matches('/');
        vec![
            CdpEvent::new(
                "Runtime.consoleAPICalled",
                Some(json!({
                    "type": "info",
                    "args": [
                        { "type": "string", "value": "[WebStudio] Connected live preview" },
                        { "type": "string", "value": base }
                    ],
                    "timestamp": 1700000001.100,
                    "stackTrace": {
                        "callFrames": [
                            {
                                "functionName": "bootstrapPreview",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 11,
                                "columnNumber": 4
                            }
                        ]
                    }
                })),
            ),
            CdpEvent::new(
                "Runtime.consoleAPICalled",
                Some(json!({
                    "type": "warning",
                    "args": [
                        { "type": "string", "value": "CSS variable --dc-legacy-accent is deprecated" }
                    ],
                    "timestamp": 1700000001.250,
                    "stackTrace": {
                        "callFrames": [
                            {
                                "functionName": "applyThemeTokens",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 41,
                                "columnNumber": 12
                            }
                        ]
                    }
                })),
            ),
            CdpEvent::new(
                "Runtime.consoleAPICalled",
                Some(json!({
                    "type": "error",
                    "args": [
                        { "type": "string", "value": "TypeError: Cannot read properties of undefined (reading 'metrics')" }
                    ],
                    "timestamp": 1700000001.480,
                    "stackTrace": {
                        "callFrames": [
                            {
                                "functionName": "renderWidget",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 87,
                                "columnNumber": 19
                            },
                            {
                                "functionName": "onFrame",
                                "url": format!("{base}/main.js"),
                                "lineNumber": 102,
                                "columnNumber": 8
                            }
                        ]
                    }
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-doc-1",
                    "type": "Document",
                    "timestamp": 100.000,
                    "request": {
                        "method": "GET",
                        "url": format!("{base}/index.html"),
                        "headers": {
                            "Accept": "text/html,application/xhtml+xml"
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-doc-1",
                    "type": "Document",
                    "timestamp": 100.018,
                    "response": {
                        "url": format!("{base}/index.html"),
                        "status": 200,
                        "statusText": "OK",
                        "mimeType": "text/html",
                        "headers": {
                            "Content-Type": "text/html; charset=utf-8"
                        },
                        "encodedDataLength": 1420,
                        "timing": {
                            "dnsStart": 0.0,
                            "dnsEnd": 1.2,
                            "connectStart": 1.2,
                            "connectEnd": 3.5,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 4.0,
                            "receiveHeadersEnd": 14.5
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-doc-1",
                    "timestamp": 100.021,
                    "encodedDataLength": 1420
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-css-2",
                    "type": "Stylesheet",
                    "timestamp": 100.025,
                    "request": {
                        "method": "GET",
                        "url": format!("{base}/styles.css"),
                        "headers": {
                            "Accept": "text/css"
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-css-2",
                    "type": "Stylesheet",
                    "timestamp": 100.036,
                    "response": {
                        "url": format!("{base}/styles.css"),
                        "status": 200,
                        "statusText": "OK",
                        "mimeType": "text/css",
                        "headers": {
                            "Content-Type": "text/css; charset=utf-8"
                        },
                        "encodedDataLength": 890,
                        "timing": {
                            "dnsStart": -1.0,
                            "dnsEnd": -1.0,
                            "connectStart": -1.0,
                            "connectEnd": -1.0,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 1.0,
                            "receiveHeadersEnd": 9.0
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-css-2",
                    "timestamp": 100.038,
                    "encodedDataLength": 890
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-api-3",
                    "type": "Fetch",
                    "timestamp": 100.050,
                    "request": {
                        "method": "GET",
                        "url": format!("{base}/api/projects?limit=20"),
                        "headers": {
                            "Accept": "application/json",
                            "X-Client": "dev-commander-preview"
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-api-3",
                    "type": "Fetch",
                    "timestamp": 100.095,
                    "response": {
                        "url": format!("{base}/api/projects?limit=20"),
                        "status": 200,
                        "statusText": "OK",
                        "mimeType": "application/json",
                        "headers": {
                            "Content-Type": "application/json; charset=utf-8",
                            "Cache-Control": "no-store"
                        },
                        "encodedDataLength": 512,
                        "timing": {
                            "dnsStart": 0.0,
                            "dnsEnd": 0.5,
                            "connectStart": 0.5,
                            "connectEnd": 2.0,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 3.0,
                            "receiveHeadersEnd": 41.0
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-api-3",
                    "timestamp": 100.099,
                    "encodedDataLength": 512
                })),
            ),
            CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-api-4",
                    "type": "Fetch",
                    "timestamp": 100.120,
                    "request": {
                        "method": "POST",
                        "url": format!("{base}/api/tasks"),
                        "headers": {
                            "Accept": "application/json",
                            "Content-Type": "application/json",
                            "Authorization": "Bearer dev-token"
                        },
                        "postData": r#"{"title":"Verify DevTools","priority":"high"}"#
                    }
                })),
            ),
            CdpEvent::new(
                "Network.responseReceived",
                Some(json!({
                    "requestId": "req-api-4",
                    "type": "Fetch",
                    "timestamp": 100.172,
                    "response": {
                        "url": format!("{base}/api/tasks"),
                        "status": 201,
                        "statusText": "Created",
                        "mimeType": "application/json",
                        "headers": {
                            "Content-Type": "application/json; charset=utf-8"
                        },
                        "encodedDataLength": 128,
                        "timing": {
                            "dnsStart": -1.0,
                            "dnsEnd": -1.0,
                            "connectStart": -1.0,
                            "connectEnd": -1.0,
                            "sslStart": -1.0,
                            "sslEnd": -1.0,
                            "sendEnd": 2.0,
                            "receiveHeadersEnd": 49.0
                        }
                    }
                })),
            ),
            CdpEvent::new(
                "Network.loadingFinished",
                Some(json!({
                    "requestId": "req-api-4",
                    "timestamp": 100.175,
                    "encodedDataLength": 128
                })),
            ),
        ]
    }

    /// Handles a CDP command deterministically and returns a [`CdpResponse`].
    pub fn handle_command(&mut self, cmd: &CdpCommand) -> CdpResponse {
        let params = cmd.params.as_ref().unwrap_or(&Value::Null);
        match cmd.method.as_str() {
            "Runtime.enable" | "Network.enable" | "DOM.enable" | "CSS.enable" => {
                CdpResponse::ok(cmd.id, json!({}))
            }
            "Runtime.evaluate" => {
                let expr = params
                    .get("expression")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let result = match expr.trim() {
                    "document.title" => json!({
                        "result": { "type": "string", "value": "Dev Commander Web Studio" }
                    }),
                    "window.devicePixelRatio" => json!({
                        "result": { "type": "number", "value": 2, "description": "2" }
                    }),
                    other => json!({
                        "result": { "type": "string", "value": format!("mock_eval({other})") }
                    }),
                };
                CdpResponse::ok(cmd.id, result)
            }
            "DOM.getDocument" => CdpResponse::ok(cmd.id, json!({ "root": self.dom_root })),
            "CSS.getMatchedStylesForNode" => {
                let node_id = params.get("nodeId").and_then(Value::as_u64).unwrap_or(6);
                let base = self.target_url.trim_end_matches('/');
                let result = json!({
                    "nodeId": node_id,
                    "inlineStyle": {
                        "cssProperties": [
                            { "name": "border-radius", "value": "8px", "important": false }
                        ]
                    },
                    "matchedCSSRules": [
                        {
                            "rule": {
                                "origin": "user-agent",
                                "selectorList": { "text": "section" },
                                "style": {
                                    "cssProperties": [
                                        { "name": "display", "value": "block", "important": false },
                                        { "name": "color", "value": "rgb(0, 0, 0)", "important": false }
                                    ]
                                }
                            }
                        },
                        {
                            "rule": {
                                "origin": "regular",
                                "sourceURL": format!("{base}/styles.css"),
                                "selectorList": { "text": ".card" },
                                "style": {
                                    "range": { "startLine": 0 },
                                    "cssProperties": [
                                        { "name": "display", "value": "flex", "important": false },
                                        { "name": "color", "value": "#888888", "important": false },
                                        { "name": "padding", "value": "8px", "important": false },
                                        { "name": "background-color", "value": "var(--dc-surface-card)", "important": false }
                                    ]
                                }
                            }
                        },
                        {
                            "rule": {
                                "origin": "regular",
                                "sourceURL": format!("{base}/styles.css"),
                                "selectorList": { "text": "#hero-card.card.active" },
                                "style": {
                                    "range": { "startLine": 6 },
                                    "cssProperties": [
                                        { "name": "color", "value": "var(--dc-text-primary)", "important": false },
                                        { "name": "padding", "value": "16px", "important": false }
                                    ]
                                }
                            }
                        }
                    ]
                });
                CdpResponse::ok(cmd.id, result)
            }
            "CSS.getComputedStyleForNode" => {
                let node_id = params.get("nodeId").and_then(Value::as_u64).unwrap_or(6);
                let result = json!({
                    "nodeId": node_id,
                    "computedStyle": [
                        { "name": "display", "value": "flex" },
                        { "name": "color", "value": "rgb(230, 237, 243)" },
                        { "name": "background-color", "value": "rgb(22, 27, 34)" },
                        { "name": "border-radius", "value": "8px" },
                        { "name": "width", "value": "640px" },
                        { "name": "height", "value": "240px" },
                        { "name": "padding-top", "value": "16px" },
                        { "name": "padding-right", "value": "16px" },
                        { "name": "padding-bottom", "value": "16px" },
                        { "name": "padding-left", "value": "16px" },
                        { "name": "border-top-width", "value": "1px" },
                        { "name": "border-right-width", "value": "1px" },
                        { "name": "border-bottom-width", "value": "1px" },
                        { "name": "border-left-width", "value": "1px" },
                        { "name": "margin-top", "value": "12px" },
                        { "name": "margin-right", "value": "0px" },
                        { "name": "margin-bottom", "value": "12px" },
                        { "name": "margin-left", "value": "0px" }
                    ]
                });
                CdpResponse::ok(cmd.id, result)
            }
            "DOM.getBoxModel" => {
                let node_id = params.get("nodeId").and_then(Value::as_u64).unwrap_or(6);
                let result = json!({
                    "nodeId": node_id,
                    "model": {
                        "content": [100.0, 100.0, 740.0, 100.0, 740.0, 340.0, 100.0, 340.0],
                        "padding": [84.0, 84.0, 756.0, 84.0, 756.0, 356.0, 84.0, 356.0],
                        "border":  [83.0, 83.0, 757.0, 83.0, 757.0, 357.0, 83.0, 357.0],
                        "margin":  [83.0, 71.0, 757.0, 71.0, 757.0, 369.0, 83.0, 369.0],
                        "width": 674,
                        "height": 274
                    }
                });
                CdpResponse::ok(cmd.id, result)
            }
            "Network.getResponseBody" => {
                let req_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if let Some(body) = self.response_bodies.get(req_id) {
                    CdpResponse::ok(
                        cmd.id,
                        json!({
                            "requestId": req_id,
                            "body": body,
                            "base64Encoded": false
                        }),
                    )
                } else {
                    CdpResponse::err(cmd.id, -32000, format!("No response body for {req_id}"))
                }
            }
            other => CdpResponse::err(cmd.id, -32601, format!("Method not found: {other}")),
        }
    }

    /// Populates a [`CdpSessionState`] with initial events, DOM document, CSS inspection, and response bodies.
    pub fn populate_session(&mut self, state: &mut CdpSessionState) -> DcResult<()> {
        let base = self.target_url.trim_end_matches('/');
        state.register_source_map_hint(
            format!("{base}/main.js"),
            SourceMapHint {
                original_file: "src/app/web-studio.ts".to_owned(),
                line_offset: 0,
            },
        );

        for event in self.initial_events() {
            state.ingest_event(&event)?;
        }

        let doc_cmd = CdpCommand::new(1, "DOM.getDocument", Some(json!({ "depth": -1 })));
        let doc_resp = self.handle_command(&doc_cmd);
        state.ingest_response("DOM.getDocument", &doc_resp, doc_cmd.params.as_ref())?;

        let matched_cmd = CdpCommand::new(
            2,
            "CSS.getMatchedStylesForNode",
            Some(json!({ "nodeId": 6 })),
        );
        let matched_resp = self.handle_command(&matched_cmd);
        state.ingest_response(
            "CSS.getMatchedStylesForNode",
            &matched_resp,
            matched_cmd.params.as_ref(),
        )?;

        let computed_cmd = CdpCommand::new(
            3,
            "CSS.getComputedStyleForNode",
            Some(json!({ "nodeId": 6 })),
        );
        let computed_resp = self.handle_command(&computed_cmd);
        state.ingest_response(
            "CSS.getComputedStyleForNode",
            &computed_resp,
            computed_cmd.params.as_ref(),
        )?;

        let box_cmd = CdpCommand::new(4, "DOM.getBoxModel", Some(json!({ "nodeId": 6 })));
        let box_resp = self.handle_command(&box_cmd);
        state.ingest_response("DOM.getBoxModel", &box_resp, box_cmd.params.as_ref())?;

        let req_ids: Vec<String> = self.response_bodies.keys().cloned().collect();
        for (idx, req_id) in req_ids.into_iter().enumerate() {
            let body_cmd = CdpCommand::new(
                10 + idx as u64,
                "Network.getResponseBody",
                Some(json!({ "requestId": req_id })),
            );
            let body_resp = self.handle_command(&body_cmd);
            state.ingest_response(
                "Network.getResponseBody",
                &body_resp,
                body_cmd.params.as_ref(),
            )?;
        }

        Ok(())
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

fn format_remote_object(obj: &Value) -> String {
    if let Some(val) = obj.get("value") {
        return match val {
            Value::String(s) => s.clone(),
            Value::Null => "null".to_owned(),
            other => other.to_string(),
        };
    }
    if let Some(desc) = obj.get("description").and_then(Value::as_str) {
        return desc.to_owned();
    }
    if let Some(unser) = obj.get("unserializableValue").and_then(Value::as_str) {
        return unser.to_owned();
    }
    obj.get("type")
        .and_then(Value::as_str)
        .unwrap_or("undefined")
        .to_owned()
}

fn parse_stack_trace(stack_trace: Option<&Value>) -> Vec<ConsoleStackFrame> {
    let Some(frames) = stack_trace
        .and_then(|st| st.get("callFrames"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    frames
        .iter()
        .map(|frame| {
            let raw_fn = frame
                .get("functionName")
                .and_then(Value::as_str)
                .unwrap_or("");
            let function_name = if raw_fn.is_empty() {
                "(anonymous)".to_owned()
            } else {
                raw_fn.to_owned()
            };
            let url = frame
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            // CDP lineNumber & columnNumber are 0-based; normalize to 1-based for IDE jump links.
            let line_number = frame
                .get("lineNumber")
                .and_then(Value::as_u64)
                .map_or(1, |n| (n + 1) as u32);
            let column_number = frame
                .get("columnNumber")
                .and_then(Value::as_u64)
                .map_or(1, |n| (n + 1) as u32);
            ConsoleStackFrame {
                function_name,
                url,
                line_number,
                column_number,
                source_file: None,
                source_line: None,
                source_column: None,
            }
        })
        .collect()
}

fn extract_headers_map(val: Option<&Value>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(obj) = val.and_then(Value::as_object) else {
        return map;
    };
    for (k, v) in obj {
        let rendered = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        map.insert(k.clone(), rendered);
    }
    map
}

fn parse_cdp_timing(val: Option<&Value>) -> Option<NetworkTiming> {
    let obj = val?.as_object()?;
    let get = |key: &str| obj.get(key).and_then(Value::as_f64).unwrap_or(-1.0);
    let span = |start: f64, end: f64| {
        if start >= 0.0 && end >= start {
            end - start
        } else {
            0.0
        }
    };

    let dns_ms = span(get("dnsStart"), get("dnsEnd"));
    let connect_ms = span(get("connectStart"), get("connectEnd"));
    let tls_ms = span(get("sslStart"), get("sslEnd"));
    let send_end = get("sendEnd").max(0.0);
    let recv_headers = get("receiveHeadersEnd").max(0.0);
    let wait_ms = if recv_headers >= send_end {
        recv_headers - send_end
    } else {
        0.0
    };
    let total_ms = recv_headers.max(dns_ms + connect_ms + wait_ms);

    Some(NetworkTiming {
        dns_ms,
        connect_ms,
        tls_ms,
        wait_ms,
        download_ms: 0.0,
        total_ms,
    })
}

const MAX_DOM_DEPTH: usize = 128;

fn parse_dom_node(val: &Value, depth: usize) -> DcResult<DomNodeSnapshot> {
    if depth > MAX_DOM_DEPTH {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "DOM snapshot exceeded maximum nesting depth",
        ));
    }
    let node_id = val.get("nodeId").and_then(Value::as_u64).unwrap_or(0);
    let node_type = val.get("nodeType").and_then(Value::as_u64).unwrap_or(1) as u16;
    let node_name = val
        .get("nodeName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let local_name = val
        .get("localName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let node_value = val
        .get("nodeValue")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let mut attributes = BTreeMap::new();
    if let Some(attr_arr) = val.get("attributes").and_then(Value::as_array) {
        for pair in attr_arr.as_chunks::<2>().0 {
            if let (Some(k), Some(v)) = (pair[0].as_str(), pair[1].as_str()) {
                attributes.insert(k.to_owned(), v.to_owned());
            }
        }
    }

    let mut children = Vec::new();
    if let Some(child_arr) = val.get("children").and_then(Value::as_array) {
        children.reserve(child_arr.len());
        for child in child_arr {
            children.push(parse_dom_node(child, depth + 1)?);
        }
    }

    Ok(DomNodeSnapshot {
        node_id,
        node_type,
        node_name,
        local_name,
        node_value,
        attributes,
        children,
    })
}

fn find_dom_node_recursive(node: &DomNodeSnapshot, target_id: u64) -> Option<&DomNodeSnapshot> {
    if node.node_id == target_id {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_dom_node_recursive(child, target_id) {
            return Some(found);
        }
    }
    None
}

fn search_dom_nodes_recursive<'a>(
    node: &'a DomNodeSnapshot,
    query: &str,
    out: &mut Vec<&'a DomNodeSnapshot>,
) {
    let matched = if let Some(id_query) = query.strip_prefix('#') {
        node.attributes
            .get("id")
            .is_some_and(|v| v.eq_ignore_ascii_case(id_query))
    } else if let Some(class_query) = query.strip_prefix('.') {
        node.attributes.get("class").is_some_and(|cls| {
            cls.split_whitespace()
                .any(|c| c.eq_ignore_ascii_case(class_query))
        })
    } else {
        let lower = query.to_ascii_lowercase();
        node.local_name.to_ascii_lowercase().contains(&lower)
            || node.node_name.to_ascii_lowercase().contains(&lower)
            || node.node_value.to_ascii_lowercase().contains(&lower)
    };
    if matched {
        out.push(node);
    }
    for child in &node.children {
        search_dom_nodes_recursive(child, query, out);
    }
}

fn format_dom_selector_summary(node: &DomNodeSnapshot) -> String {
    let mut out = if node.local_name.is_empty() {
        node.node_name.to_ascii_lowercase()
    } else {
        node.local_name.clone()
    };
    if let Some(id) = node.attributes.get("id")
        && !id.is_empty()
    {
        out.push('#');
        out.push_str(id);
    }
    if let Some(classes) = node.attributes.get("class") {
        for cls in classes.split_whitespace() {
            out.push('.');
            out.push_str(cls);
        }
    }
    out
}

fn parse_css_properties(style_obj: &Value) -> Vec<CssPropertyEntry> {
    let Some(props) = style_obj.get("cssProperties").and_then(Value::as_array) else {
        return Vec::new();
    };
    props
        .iter()
        .filter_map(|prop| {
            let name = prop.get("name").and_then(Value::as_str)?.trim().to_owned();
            if name.is_empty() {
                return None;
            }
            let value = prop.get("value").and_then(Value::as_str)?.trim().to_owned();
            let important = prop
                .get("important")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || value.to_ascii_lowercase().contains("!important");
            let variable_ref = extract_css_var_ref(&value);
            Some(CssPropertyEntry {
                name,
                value,
                important,
                overridden: false,
                variable_ref,
            })
        })
        .collect()
}

fn extract_css_var_ref(value: &str) -> Option<String> {
    let start = value.find("var(")? + 4;
    let rest = &value[start..];
    let end = rest.find([',', ')'])?;
    let name = rest[..end].trim();
    if name.starts_with("--") {
        Some(name.to_owned())
    } else {
        None
    }
}

fn rule_origin_rank(origin: &str) -> u8 {
    match origin {
        "inline" => 4,
        "inspector" => 3,
        "regular" => 2,
        "injected" => 1,
        _ => 0,
    }
}

/// Computes CSS selector specificity `[id, class_or_attr_or_pseudoclass, element]`
/// taking the highest-specificity selector in a comma-separated selector list.
#[must_use]
pub fn compute_css_specificity(selector_list: &str) -> [u32; 3] {
    selector_list
        .split(',')
        .map(compute_single_selector_specificity)
        .max()
        .unwrap_or([0, 0, 0])
}

fn compute_single_selector_specificity(selector: &str) -> [u32; 3] {
    let bytes = selector.as_bytes();
    let mut ids = 0u32;
    let mut classes = 0u32;
    let mut elements = 0u32;
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                ids += 1;
                i = advance_ident(bytes, i + 1);
            }
            b'.' => {
                classes += 1;
                i = advance_ident(bytes, i + 1);
            }
            b'[' => {
                classes += 1;
                i += 1;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
            b':' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b':' {
                    elements += 1;
                    i = advance_ident(bytes, i + 2);
                } else {
                    classes += 1;
                    i = advance_ident(bytes, i + 1);
                }
            }
            b'*' | b'>' | b'+' | b'~' | b' ' | b'\t' | b'\n' | b'\r' | b'(' | b')' => {
                i += 1;
            }
            b if b.is_ascii_alphabetic() || b == b'_' || b == b'-' => {
                elements += 1;
                i = advance_ident(bytes, i + 1);
            }
            _ => {
                i += 1;
            }
        }
    }

    [ids, classes, elements]
}

fn advance_ident(bytes: &[u8], mut idx: usize) -> usize {
    while idx < bytes.len()
        && (bytes[idx].is_ascii_alphanumeric() || bytes[idx] == b'-' || bytes[idx] == b'_')
    {
        idx += 1;
    }
    idx
}

/// Marks declarations in lower-priority rules as `overridden = true` when a higher-priority
/// declaration already sets the same property name (honoring `!important` overrides).
fn mark_overridden_properties(rules: &mut [CssMatchedRule]) {
    let mut winners: HashMap<String, (bool, usize, usize)> = HashMap::new();

    for (rule_idx, rule) in rules.iter().enumerate() {
        // Within a single rule, later declarations override earlier ones with equal importance.
        for (prop_idx, prop) in rule.properties.iter().enumerate() {
            let key = prop.name.to_ascii_lowercase();
            let replace = match winners.get(&key) {
                None => true,
                Some(&(win_imp, win_rule, _)) => {
                    if prop.important && !win_imp {
                        true
                    } else if !prop.important && win_imp {
                        false
                    } else {
                        // Same importance: rules are ordered highest cascade priority first,
                        // but within the SAME rule, later declaration wins.
                        rule_idx == win_rule
                    }
                }
            };
            if replace {
                winners.insert(key, (prop.important, rule_idx, prop_idx));
            }
        }
    }

    for (rule_idx, rule) in rules.iter_mut().enumerate() {
        for (prop_idx, prop) in rule.properties.iter_mut().enumerate() {
            let key = prop.name.to_ascii_lowercase();
            if let Some(&(_, win_rule, win_prop)) = winners.get(&key) {
                prop.overridden = !(win_rule == rule_idx && win_prop == prop_idx);
            }
        }
    }
}

fn derive_box_model_from_computed(computed: &[CssComputedStyleEntry]) -> CssBoxModel {
    let px = |name: &str| -> f64 {
        computed
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .and_then(|e| {
                e.value
                    .strip_suffix("px")
                    .unwrap_or(&e.value)
                    .parse::<f64>()
                    .ok()
            })
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    };
    CssBoxModel {
        content_width: px("width").max(0.0),
        content_height: px("height").max(0.0),
        padding: CssBoxEdges {
            top: px("padding-top"),
            right: px("padding-right"),
            bottom: px("padding-bottom"),
            left: px("padding-left"),
        },
        border: CssBoxEdges {
            top: px("border-top-width"),
            right: px("border-right-width"),
            bottom: px("border-bottom-width"),
            left: px("border-left-width"),
        },
        margin: CssBoxEdges {
            top: px("margin-top"),
            right: px("margin-right"),
            bottom: px("margin-bottom"),
            left: px("margin-left"),
        },
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct RectBounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

fn parse_quad(val: Option<&Value>) -> RectBounds {
    let Some(arr) = val.and_then(Value::as_array) else {
        return RectBounds::default();
    };
    if arr.len() < 8 {
        return RectBounds::default();
    }
    let coords: Vec<f64> = arr.iter().take(8).filter_map(Value::as_f64).collect();
    if coords.len() < 8 {
        return RectBounds::default();
    }
    let xs = [coords[0], coords[2], coords[4], coords[6]];
    let ys = [coords[1], coords[3], coords[5], coords[7]];
    let left = xs.into_iter().fold(f64::INFINITY, f64::min);
    let right = xs.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let top = ys.into_iter().fold(f64::INFINITY, f64::min);
    let bottom = ys.into_iter().fold(f64::NEG_INFINITY, f64::max);
    RectBounds {
        left,
        top,
        right,
        bottom,
    }
}

fn quad_diff(outer: RectBounds, inner: RectBounds) -> CssBoxEdges {
    CssBoxEdges {
        top: (inner.top - outer.top).max(0.0),
        right: (outer.right - inner.right).max(0.0),
        bottom: (outer.bottom - inner.bottom).max(0.0),
        left: (inner.left - outer.left).max(0.0),
    }
}

fn shell_single_quote(value: &str) -> String {
    let escaped = value.replace('\'', "'\\''");
    format!("'{escaped}'")
}

/// Decodes Source Map v3 Base64-VLQ `mappings` string into per-line segments.
fn decode_vlq_mappings(mappings: &str) -> DcResult<Vec<Vec<SourceMapSegment>>> {
    let mut lines = Vec::new();
    let mut prev_source: i64 = 0;
    let mut prev_orig_line: i64 = 0;
    let mut prev_orig_col: i64 = 0;

    for raw_line in mappings.split(';') {
        let mut prev_gen_col: i64 = 0;
        let mut line_segments = Vec::new();
        for segment_str in raw_line.split(',') {
            if segment_str.is_empty() {
                continue;
            }
            let fields = decode_vlq_segment(segment_str)?;
            if fields.is_empty() {
                continue;
            }
            prev_gen_col += fields[0];
            if fields.len() >= 4 {
                prev_source += fields[1];
                prev_orig_line += fields[2];
                prev_orig_col += fields[3];
                if prev_gen_col >= 0
                    && prev_source >= 0
                    && prev_orig_line >= 0
                    && prev_orig_col >= 0
                {
                    line_segments.push(SourceMapSegment {
                        generated_col: prev_gen_col as u32,
                        source_idx: prev_source as usize,
                        original_line: prev_orig_line as u32,
                        original_col: prev_orig_col as u32,
                    });
                }
            }
        }
        lines.push(line_segments);
    }

    Ok(lines)
}

fn decode_vlq_segment(input: &str) -> DcResult<Vec<i64>> {
    let mut out = Vec::with_capacity(5);
    let mut shift = 0u32;
    let mut result = 0u64;

    for byte in input.bytes() {
        let digit = base64_vlq_value(byte).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Invalid Base64 VLQ character in source map: {}",
                    byte as char
                ),
            )
        })?;
        let continuation = (digit & 32) != 0;
        let payload = u64::from(digit & 31);
        result |= payload.checked_shl(shift).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "VLQ shift overflow in source map",
            )
        })?;
        shift += 5;

        if !continuation {
            let is_neg = (result & 1) == 1;
            let magnitude = (result >> 1) as i64;
            out.push(if is_neg { -magnitude } else { magnitude });
            result = 0;
            shift = 0;
        }
    }

    Ok(out)
}

fn base64_vlq_value(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_cdp_server_populates_console_network_dom_and_css_with_overrides() {
        let mut server = MockCdpServer::new("http://127.0.0.1:1460");
        let mut session = CdpSessionState::new();
        server
            .populate_session(&mut session)
            .expect("populate mock session");

        // Console logs with source-map resolved frame hints
        assert_eq!(session.console_logs().len(), 3);
        let errors = session.filter_console_logs(Some(ConsoleEntryLevel::Error), "metrics");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].stack_trace.len(), 2);
        assert_eq!(
            errors[0].stack_trace[0].source_file.as_deref(),
            Some("src/app/web-studio.ts")
        );
        assert_eq!(errors[0].stack_trace[0].source_line, Some(88));

        // Network lifecycle & response bodies
        assert_eq!(session.network_requests().len(), 4);
        let post_req = session
            .network_request("req-api-4")
            .expect("POST request present");
        assert_eq!(post_req.method, "POST");
        assert_eq!(post_req.status, 201);
        assert_eq!(post_req.mime_type, "application/json");
        assert!(post_req.completed);
        assert_eq!(
            post_req.response_body.as_deref(),
            Some(r#"{"created":true,"id":42}"#)
        );
        assert!(post_req.duration_ms > 0.0);

        // DOM snapshot & selector search
        let doc = session.dom_document().expect("DOM document loaded");
        assert_eq!(doc.node_name, "#document");
        let card_nodes = session.search_dom_nodes("#hero-card");
        assert_eq!(card_nodes.len(), 1);
        assert_eq!(card_nodes[0].node_id, 6);
        assert_eq!(session.search_dom_nodes(".active").len(), 1);

        // CSS matched rules with overridden properties, computed styles & box model
        let css = session
            .css_inspection(6)
            .expect("CSS inspection for node 6");
        assert_eq!(css.selector_summary, "section#hero-card.card.active");
        assert_eq!(css.matched_rules.len(), 4);
        let hero_rule = css
            .matched_rules
            .iter()
            .find(|r| r.selector == "#hero-card.card.active")
            .expect("hero rule");
        let card_rule = css
            .matched_rules
            .iter()
            .find(|r| r.selector == ".card")
            .expect("card rule");

        let hero_color = hero_rule
            .properties
            .iter()
            .find(|p| p.name == "color")
            .expect("hero color");
        assert!(!hero_color.overridden);
        assert_eq!(
            hero_color.variable_ref.as_deref(),
            Some("--dc-text-primary")
        );

        let card_color = card_rule
            .properties
            .iter()
            .find(|p| p.name == "color")
            .expect("card color");
        assert!(
            card_color.overridden,
            ".card color must be overridden by #hero-card.card.active"
        );

        let card_padding = card_rule
            .properties
            .iter()
            .find(|p| p.name == "padding")
            .expect("card padding");
        assert!(card_padding.overridden, ".card padding must be overridden");

        assert!(!css.computed_styles.is_empty());
        assert_eq!(css.box_model.content_width, 640.0);
        assert_eq!(css.box_model.content_height, 240.0);
        assert_eq!(css.box_model.padding.top, 16.0);
        assert_eq!(css.box_model.border.left, 1.0);
        assert_eq!(css.box_model.margin.top, 12.0);
    }

    #[test]
    fn resolves_real_source_map_v3_vlq_mappings() {
        let mut session = CdpSessionState::new();
        // Mapping line 0: gen_col=0 -> source 0, orig_line=4 (1-based 5), orig_col=2 (1-based 3)
        // VLQ for [0, 0, 4, 2] = A (0), A (0), I (4 -> 8 -> 'I'), E (2 -> 4 -> 'E') => "AAIE"
        let smap = r#"{
            "version": 3,
            "sourceRoot": "packages/ide-workbench",
            "sources": ["src/preview.ts"],
            "mappings": "AAIE"
        }"#;
        session
            .register_source_map_json("http://localhost:1460/bundle.js", smap)
            .expect("register source map");

        let raw_event = r#"{
            "method": "Runtime.consoleAPICalled",
            "params": {
                "type": "log",
                "args": [{"type": "string", "value": "rendered"}],
                "timestamp": 1700000000.5,
                "stackTrace": {
                    "callFrames": [{
                        "functionName": "render",
                        "url": "http://localhost:1460/bundle.js",
                        "lineNumber": 0,
                        "columnNumber": 0
                    }]
                }
            }
        }"#;
        session
            .ingest_event_json(raw_event)
            .expect("ingest console event");

        let frame = &session.console_logs()[0].stack_trace[0];
        assert_eq!(
            frame.source_file.as_deref(),
            Some("packages/ide-workbench/src/preview.ts")
        );
        assert_eq!(frame.source_line, Some(5));
        assert_eq!(frame.source_column, Some(3));
    }

    #[test]
    fn exports_network_request_as_http_and_curl() {
        let mut headers = BTreeMap::new();
        headers.insert(":method".to_owned(), "POST".to_owned());
        headers.insert("Authorization".to_owned(), "Bearer tok-1".to_owned());
        headers.insert("Content-Type".to_owned(), "application/json".to_owned());

        let entry = NetworkRequestEntry {
            request_id: "req-1".to_owned(),
            method: "POST".to_owned(),
            url: "http://127.0.0.1:1460/api/items?tag=o'neil".to_owned(),
            status: 201,
            status_text: "Created".to_owned(),
            mime_type: "application/json".to_owned(),
            resource_type: "Fetch".to_owned(),
            size_bytes: 64,
            duration_ms: 14.5,
            request_headers: headers,
            response_headers: BTreeMap::new(),
            request_body: Some(r#"{"name":"O'Neil"}"#.to_owned()),
            response_body: Some(r#"{"id":1}"#.to_owned()),
            timing: NetworkTiming::default(),
            start_timestamp_ms: 100.0,
            completed: true,
        };

        let http_text = export_network_entry_as_http(&entry);
        assert!(http_text.starts_with("### POST http://127.0.0.1:1460/api/items?tag=o'neil\n"));
        assert!(http_text.contains("Authorization: Bearer tok-1\n"));
        assert!(http_text.contains("Content-Type: application/json\n"));
        assert!(!http_text.contains(":method"));
        assert!(http_text.ends_with("{\"name\":\"O'Neil\"}\n"));

        let curl = export_network_entry_as_curl(&entry);
        assert!(curl.contains("curl -X POST 'http://127.0.0.1:1460/api/items?tag=o'\\''neil'"));
        assert!(curl.contains("-H 'Authorization: Bearer tok-1'"));
        assert!(curl.contains("--data-raw '{\"name\":\"O'\\''Neil\"}'"));
        assert!(!curl.contains(":method"));
    }

    #[test]
    fn computes_css_specificity_and_honors_important_overrides() {
        assert_eq!(compute_css_specificity("div"), [0, 0, 1]);
        assert_eq!(compute_css_specificity(".card.active:hover"), [0, 3, 0]);
        assert_eq!(
            compute_css_specificity("#app-root .card > h1::before"),
            [1, 1, 2]
        );

        let mut session = CdpSessionState::new();
        let raw_response = json!({
            "id": 7,
            "result": {
                "nodeId": 42,
                "matchedCSSRules": [
                    {
                        "rule": {
                            "origin": "regular",
                            "selectorList": { "text": ".btn" },
                            "style": {
                                "cssProperties": [
                                    { "name": "color", "value": "red", "important": true }
                                ]
                            }
                        }
                    },
                    {
                        "rule": {
                            "origin": "regular",
                            "selectorList": { "text": "#primary-btn" },
                            "style": {
                                "cssProperties": [
                                    { "name": "color", "value": "blue", "important": false }
                                ]
                            }
                        }
                    }
                ]
            }
        });
        session
            .ingest_response_json("CSS.getMatchedStylesForNode", &raw_response.to_string())
            .expect("ingest matched styles");

        let css = session.css_inspection(42).expect("inspection 42");
        let id_rule = css
            .matched_rules
            .iter()
            .find(|r| r.selector == "#primary-btn")
            .expect("id rule");
        let class_rule = css
            .matched_rules
            .iter()
            .find(|r| r.selector == ".btn")
            .expect("class rule");
        assert!(
            id_rule.properties[0].overridden,
            "non-important #id must be overridden by !important .btn"
        );
        assert!(!class_rule.properties[0].overridden);
    }

    #[test]
    fn handles_exceptions_failed_requests_and_url_prefix_mappings() {
        let mut session = CdpSessionState::new();
        session.add_url_prefix_mapping("http://127.0.0.1:1460/", "apps/ide/src");

        session
            .ingest_event(&CdpEvent::new(
                "Runtime.exceptionThrown",
                Some(json!({
                    "timestamp": 1700000005.0,
                    "exceptionDetails": {
                        "text": "Uncaught",
                        "url": "http://127.0.0.1:1460/app/main.ts?t=99",
                        "lineNumber": 9,
                        "columnNumber": 3,
                        "exception": { "description": "ReferenceError: boom is not defined" }
                    }
                })),
            ))
            .expect("ingest exceptionThrown");

        assert_eq!(session.console_logs().len(), 1);
        let entry = &session.console_logs()[0];
        assert_eq!(entry.level, ConsoleEntryLevel::Error);
        assert!(entry.text.contains("ReferenceError: boom is not defined"));
        assert_eq!(
            entry.stack_trace[0].source_file.as_deref(),
            Some("apps/ide/src/app/main.ts")
        );
        assert_eq!(entry.stack_trace[0].source_line, Some(10));

        session
            .ingest_event(&CdpEvent::new(
                "Network.requestWillBeSent",
                Some(json!({
                    "requestId": "req-fail-1",
                    "type": "XHR",
                    "timestamp": 200.0,
                    "request": { "method": "GET", "url": "http://127.0.0.1:1460/api/fail" }
                })),
            ))
            .expect("ingest request");
        session
            .ingest_event(&CdpEvent::new(
                "Network.loadingFailed",
                Some(json!({
                    "requestId": "req-fail-1",
                    "errorText": "net::ERR_CONNECTION_REFUSED"
                })),
            ))
            .expect("ingest loadingFailed");

        let failed = session
            .network_request("req-fail-1")
            .expect("failed request");
        assert!(failed.completed);
        assert_eq!(failed.status_text, "net::ERR_CONNECTION_REFUSED");
    }

    #[test]
    fn rejects_invalid_json_and_unknown_mock_commands() {
        let mut session = CdpSessionState::new();
        assert!(session.ingest_event_json("{not json").is_err());
        assert!(
            session
                .ingest_response_json("DOM.getDocument", "{}")
                .is_err()
        );

        let mut server = MockCdpServer::default();
        let resp = server.handle_command(&CdpCommand::new(99, "Unknown.method", None));
        assert!(resp.error.is_some());
        assert!(
            session
                .ingest_response("Unknown.method", &resp, None)
                .is_err()
        );
    }
}
