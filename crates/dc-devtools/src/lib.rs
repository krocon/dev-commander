//! Tauri-free Chrome DevTools Protocol (CDP) engine and loopback Live Preview server.
//!
//! Provides:
//! - [`models`]: CamelCase serializable CDP wire envelopes, Console, Network, DOM, CSS Box Model,
//!   and Responsive Device Preset DTOs.
//! - [`cdp`]: [`CdpSessionState`] (ingesting CDP events & responses, Source Map v3 frame hints,
//!   `.http`/`cURL` exporters) and deterministic [`MockCdpServer`].
//! - [`static_server`]: Lightweight loopback (`127.0.0.1`) HTTP/1.1 [`StaticPreviewServer`] with
//!   path-traversal protection, MIME resolution, and optional live-reload hook injection.

pub mod cdp;
pub mod client;
pub mod models;
pub mod static_server;

pub use cdp::{
    CdpSessionState, MockCdpServer, SourceMapHint, compute_css_specificity,
    export_network_entry_as_curl, export_network_entry_as_http,
};
pub use client::{
    CdpClient, CdpEvalResult, CdpStreamMessage, CdpTargetInfo, discover_cdp_targets,
    validate_cdp_ws_url,
};
pub use models::{
    CdpCommand, CdpErrorDetail, CdpEvent, CdpResponse, ConsoleEntryLevel, ConsoleLogEntry,
    ConsoleStackFrame, CssBoxEdges, CssBoxModel, CssComputedStyleEntry, CssMatchedRule,
    CssNodeInspection, CssPropertyEntry, DevToolsSnapshot, DomNodeSnapshot, NetworkRequestEntry,
    NetworkTiming, PreviewDevicePreset, builtin_device_presets,
};
pub use static_server::{
    LIVE_RELOAD_COMMENT, LIVE_RELOAD_ENDPOINT, LiveReloadEvent, StaticPreviewServer,
    StaticServerConfig, inject_live_reload_html, resolve_mime_type,
};
