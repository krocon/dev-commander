use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Outgoing Chrome DevTools Protocol (CDP) JSON-RPC command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpCommand {
    pub id: u64,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl CdpCommand {
    #[must_use]
    pub fn new(id: u64, method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            id,
            method: method.into(),
            params,
            session_id: None,
        }
    }
}

/// Structured CDP JSON-RPC error payload returned inside [`CdpResponse`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpErrorDetail {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Incoming CDP JSON-RPC response correlated by `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpResponse {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CdpErrorDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl CdpResponse {
    #[must_use]
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            id,
            result: Some(result),
            error: None,
            session_id: None,
        }
    }

    #[must_use]
    pub fn err(id: u64, code: i64, message: impl Into<String>) -> Self {
        Self {
            id,
            result: None,
            error: Some(CdpErrorDetail {
                code,
                message: message.into(),
                data: None,
            }),
            session_id: None,
        }
    }
}

/// Incoming CDP unsolicited event notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpEvent {
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl CdpEvent {
    #[must_use]
    pub fn new(method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            method: method.into(),
            params,
            session_id: None,
        }
    }
}

/// Console log severity level mapped from CDP `Runtime.consoleAPICalled`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ConsoleEntryLevel {
    Log,
    Info,
    Warn,
    Error,
    Debug,
}

impl ConsoleEntryLevel {
    #[must_use]
    pub fn from_cdp_type(kind: &str) -> Self {
        match kind.to_ascii_lowercase().as_str() {
            "info" => Self::Info,
            "warning" | "warn" => Self::Warn,
            "error" | "assert" => Self::Error,
            "debug" | "trace" | "dir" | "dirxml" => Self::Debug,
            _ => Self::Log,
        }
    }
}

/// Single stack frame in a browser console entry with optional source-map resolution hints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleStackFrame {
    pub function_name: String,
    pub url: String,
    /// 1-based line number in the executed script.
    pub line_number: u32,
    /// 1-based column number in the executed script.
    pub column_number: u32,
    /// Source-map or workspace-resolved original source path (if available).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_file: Option<String>,
    /// 1-based line number in the resolved original source file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_line: Option<u32>,
    /// 1-based column number in the resolved original source file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_column: Option<u32>,
}

/// Normalized browser console log entry rendered in Dev Commander's DevTools Console tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleLogEntry {
    pub id: String,
    pub level: ConsoleEntryLevel,
    pub text: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub timestamp_ms: f64,
    #[serde(default)]
    pub stack_trace: Vec<ConsoleStackFrame>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line_number: Option<u32>,
}

/// Phase-level network timing breakdown (in milliseconds) for waterfall rendering.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NetworkTiming {
    pub dns_ms: f64,
    pub connect_ms: f64,
    pub tls_ms: f64,
    pub wait_ms: f64,
    pub download_ms: f64,
    pub total_ms: f64,
}

/// Captured browser HTTP/Fetch/XHR network request for DevTools Network table and HTTP export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NetworkRequestEntry {
    pub request_id: String,
    pub method: String,
    pub url: String,
    pub status: u16,
    #[serde(default)]
    pub status_text: String,
    pub mime_type: String,
    #[serde(default)]
    pub resource_type: String,
    pub size_bytes: u64,
    pub duration_ms: f64,
    #[serde(default)]
    pub request_headers: BTreeMap<String, String>,
    #[serde(default)]
    pub response_headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub request_body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub response_body: Option<String>,
    pub timing: NetworkTiming,
    #[serde(default)]
    pub start_timestamp_ms: f64,
    #[serde(default)]
    pub completed: bool,
}

/// Hierarchical DOM node snapshot parsed from CDP `DOM.getDocument`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DomNodeSnapshot {
    pub node_id: u64,
    pub node_type: u16,
    pub node_name: String,
    pub local_name: String,
    #[serde(default)]
    pub node_value: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub children: Vec<DomNodeSnapshot>,
}

/// Individual CSS declaration inside a matched rule, including override status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CssPropertyEntry {
    pub name: String,
    pub value: String,
    pub important: bool,
    pub overridden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub variable_ref: Option<String>,
}

/// Matched CSS style rule returned by CDP `CSS.getMatchedStylesForNode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CssMatchedRule {
    pub selector: String,
    pub origin: String,
    pub specificity: [u32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line_number: Option<u32>,
    #[serde(default)]
    pub properties: Vec<CssPropertyEntry>,
}

/// Computed CSS style key-value pair returned by CDP `CSS.getComputedStyleForNode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CssComputedStyleEntry {
    pub name: String,
    pub value: String,
}

/// Four-edge dimensions (in CSS pixels) for margin, border, or padding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CssBoxEdges {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// CSS Box Model metrics for a DOM element.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CssBoxModel {
    pub content_width: f64,
    pub content_height: f64,
    pub padding: CssBoxEdges,
    pub border: CssBoxEdges,
    pub margin: CssBoxEdges,
}

/// Combined CSS inspection snapshot for a selected DOM node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CssNodeInspection {
    pub node_id: u64,
    pub selector_summary: String,
    #[serde(default)]
    pub matched_rules: Vec<CssMatchedRule>,
    #[serde(default)]
    pub computed_styles: Vec<CssComputedStyleEntry>,
    pub box_model: CssBoxModel,
}

/// Responsive viewport device preset for the embedded Live Preview pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDevicePreset {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub device_scale_factor: f64,
    pub mobile: bool,
    pub user_agent: String,
}

/// Aggregate snapshot of the active DevTools session for IPC transfer to Angular.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DevToolsSnapshot {
    pub console_logs: Vec<ConsoleLogEntry>,
    pub network_requests: Vec<NetworkRequestEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub dom_document: Option<DomNodeSnapshot>,
    pub css_inspections: BTreeMap<u64, CssNodeInspection>,
}

/// Returns the built-in responsive viewport device presets for Live Preview.
#[must_use]
pub fn builtin_device_presets() -> Vec<PreviewDevicePreset> {
    vec![
        PreviewDevicePreset {
            id: "iphone-15-pro".to_owned(),
            name: "iPhone 15 Pro".to_owned(),
            width: 393,
            height: 852,
            device_scale_factor: 3.0,
            mobile: true,
            user_agent: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1".to_owned(),
        },
        PreviewDevicePreset {
            id: "pixel-8".to_owned(),
            name: "Pixel 8".to_owned(),
            width: 412,
            height: 915,
            device_scale_factor: 2.625,
            mobile: true,
            user_agent: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36".to_owned(),
        },
        PreviewDevicePreset {
            id: "ipad-air".to_owned(),
            name: "iPad Air".to_owned(),
            width: 820,
            height: 1180,
            device_scale_factor: 2.0,
            mobile: true,
            user_agent: "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1".to_owned(),
        },
        PreviewDevicePreset {
            id: "desktop-1280".to_owned(),
            name: "Desktop 1280".to_owned(),
            width: 1280,
            height: 800,
            device_scale_factor: 1.0,
            mobile: false,
            user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36".to_owned(),
        },
        PreviewDevicePreset {
            id: "desktop-1440".to_owned(),
            name: "Desktop 1440".to_owned(),
            width: 1440,
            height: 900,
            device_scale_factor: 2.0,
            mobile: false,
            user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36".to_owned(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_cdp_and_devtools_dtos_as_camel_case() {
        let cmd = CdpCommand::new(1, "DOM.getDocument", Some(serde_json::json!({"depth": -1})));
        let json = serde_json::to_string(&cmd).expect("serialize CdpCommand");
        assert!(json.contains("\"method\":\"DOM.getDocument\""));
        assert!(!json.contains("session_id"));

        let presets = builtin_device_presets();
        assert!(presets.len() >= 5);
        let preset_json = serde_json::to_string(&presets[0]).expect("serialize preset");
        assert!(preset_json.contains("\"deviceScaleFactor\""));
        assert!(preset_json.contains("\"userAgent\""));
    }

    #[test]
    fn maps_cdp_console_levels() {
        assert_eq!(
            ConsoleEntryLevel::from_cdp_type("log"),
            ConsoleEntryLevel::Log
        );
        assert_eq!(
            ConsoleEntryLevel::from_cdp_type("info"),
            ConsoleEntryLevel::Info
        );
        assert_eq!(
            ConsoleEntryLevel::from_cdp_type("warning"),
            ConsoleEntryLevel::Warn
        );
        assert_eq!(
            ConsoleEntryLevel::from_cdp_type("error"),
            ConsoleEntryLevel::Error
        );
        assert_eq!(
            ConsoleEntryLevel::from_cdp_type("debug"),
            ConsoleEntryLevel::Debug
        );
        assert_eq!(
            ConsoleEntryLevel::from_cdp_type("assert"),
            ConsoleEntryLevel::Error
        );
    }
}
