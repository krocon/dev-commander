use super::{CdpSessionState, normalize_cdp_timestamp_ms};
use crate::models::{ConsoleEntryLevel, ConsoleLogEntry, ConsoleStackFrame};
use dc_core::DcResult;
use serde_json::Value;

impl CdpSessionState {
    pub(super) fn handle_console_api_called(&mut self, params: &Value) -> DcResult<()> {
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

    pub(super) fn handle_exception_thrown(&mut self, params: &Value) -> DcResult<()> {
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
