//! Shared domain models and `ts-rs` IPC DTOs for Jupyter Notebooks (`.ipynb`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::TS;

/// Supported Jupyter nbformat v4 cell kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NotebookCellType {
    Code,
    Markdown,
    Raw,
}

/// Output payload kind conforming to nbformat v4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NotebookOutputKind {
    Stream,
    ExecuteResult,
    DisplayData,
    Error,
}

/// A single structured cell output (stdout/stderr stream, rich MIME bundle, or traceback).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookOutput {
    pub kind: NotebookOutputKind,
    /// For `Stream` outputs: `"stdout"` or `"stderr"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub name: Option<String>,
    /// Joined text content for `Stream` outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub text: Option<String>,
    /// MIME-keyed data bundle for `ExecuteResult` / `DisplayData` (values are strings or JSON).
    #[serde(default)]
    pub data: BTreeMap<String, Value>,
    /// Optional per-MIME metadata preserved across roundtrips.
    #[serde(default)]
    pub metadata: BTreeMap<String, Value>,
    /// Execution count for `ExecuteResult` outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub execution_count: Option<u32>,
    /// Error class name for `Error` outputs (e.g. `"ZeroDivisionError"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub ename: Option<String>,
    /// Error message value for `Error` outputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub evalue: Option<String>,
    /// Traceback lines for `Error` outputs.
    #[serde(default)]
    pub traceback: Vec<String>,
}

/// A single nbformat v4 cell, preserving unknown metadata/attachments losslessly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookCell {
    pub id: String,
    pub cell_type: NotebookCellType,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub execution_count: Option<u32>,
    #[serde(default)]
    pub outputs: Vec<NotebookOutput>,
    #[serde(default)]
    pub metadata: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub attachments: Option<BTreeMap<String, Value>>,
    /// Any non-standard cell-level fields preserved losslessly on roundtrip.
    #[serde(default)]
    pub extra: BTreeMap<String, Value>,
}

/// Lossless representation of an `.ipynb` nbformat v4 document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookDocument {
    pub path: String,
    pub nbformat: u32,
    pub nbformat_minor: u32,
    pub revision: String,
    pub cells: Vec<NotebookCell>,
    #[serde(default)]
    pub metadata: BTreeMap<String, Value>,
    /// Any non-standard top-level fields preserved losslessly on roundtrip.
    #[serde(default)]
    pub extra: BTreeMap<String, Value>,
    /// Suggested default kernel name from `metadata.kernelspec.name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kernelspec_name: Option<String>,
    /// Suggested language from `metadata.language_info.name` or `metadata.kernelspec.language`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub language: Option<String>,
}

/// Result returned by atomic `notebook_save`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookSaveResult {
    pub path: String,
    pub revision: String,
    pub bytes_written: u64,
}

/// Origin of a discovered Jupyter kernel specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NotebookKernelSource {
    JupyterKernelspec,
    WorkspaceVenv,
    SystemPython,
    CustomExtraDir,
}

/// Metadata describing an executable Jupyter kernel specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookKernelSpec {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub language: String,
    pub argv: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub spec_dir: String,
    pub source: NotebookKernelSource,
    pub workspace_local: bool,
}

/// Live execution state of a managed Jupyter kernel session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NotebookExecutionState {
    Starting,
    Idle,
    Busy,
    Disconnected,
    Error,
}

/// Summary of a running Jupyter kernel session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookSessionInfo {
    pub session_id: String,
    pub kernel_id: String,
    pub kernel_name: String,
    pub display_name: String,
    pub language: String,
    pub notebook_path: String,
    pub workspace_root: String,
    pub state: NotebookExecutionState,
    pub execution_count: u32,
}

/// Final summary returned when a cell execution completes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotebookExecutionResult {
    pub session_id: String,
    pub cell_id: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub execution_count: Option<u32>,
    pub outputs: Vec<NotebookOutput>,
    pub duration_ms: u64,
}

/// Streaming event emitted over `tauri::ipc::Channel` while a notebook cell executes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NotebookStreamEvent {
    #[serde(rename_all = "camelCase")]
    StatusChanged {
        session_id: String,
        cell_id: String,
        state: NotebookExecutionState,
    },
    #[serde(rename_all = "camelCase")]
    OutputAppended {
        session_id: String,
        cell_id: String,
        output: NotebookOutput,
    },
    #[serde(rename_all = "camelCase")]
    ClearOutput {
        session_id: String,
        cell_id: String,
        wait: bool,
    },
    #[serde(rename_all = "camelCase")]
    ExecutionFinished {
        session_id: String,
        cell_id: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        execution_count: Option<u32>,
        duration_ms: u64,
    },
    #[serde(rename_all = "camelCase")]
    KernelError {
        session_id: String,
        cell_id: String,
        message: String,
    },
}
