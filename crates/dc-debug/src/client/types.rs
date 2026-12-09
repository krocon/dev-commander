use super::*;

/// Response from DAP `dataBreakpointInfo` describing whether a variable can be watched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBreakpointInfoResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_id: Option<String>,
    pub description: String,
    #[serde(default)]
    pub access_types: Vec<DataBreakpointAccess>,
    #[serde(default)]
    pub can_persist: bool,
}

/// Source entry returned by DAP `loadedSources`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedSourceInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_reference: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[derive(Debug)]
pub struct StartDebuggingRequest {
    pub parent_session_id: String,
    pub request_kind: LaunchRequestKind,
    pub configuration: Value,
    pub reply_tx: oneshot::Sender<Result<(), String>>,
}

/// Incoming DAP `runInTerminal` reverse request forwarded to the integrated terminal runner (`dc-shell`).
#[derive(Debug)]
pub struct RunInTerminalRequest {
    pub session_id: String,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, Option<String>>,
    pub args_can_be_interpreted_by_shell: bool,
    pub reply_tx: oneshot::Sender<Result<RunInTerminalResponse, String>>,
}

/// Successful DAP `runInTerminal` response payload (`processId` / `shellProcessId`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunInTerminalResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_process_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_session_id: Option<String>,
}

/// Optional async reverse-request dispatch channels attached to a [`DapClient`].
#[derive(Clone, Default)]
pub struct ReverseRequestHooks {
    pub start_debugging: Option<mpsc::UnboundedSender<StartDebuggingRequest>>,
    pub run_in_terminal: Option<mpsc::UnboundedSender<RunInTerminalRequest>>,
}

/// Parameters for the universal deadlock-free DAP 1.60 startup handshake.
pub struct DapHandshakeParams<'a> {
    pub adapter_id: &'a str,
    pub request_kind: LaunchRequestKind,
    pub launch_arguments: Value,
    pub breakpoints_by_file: &'a BTreeMap<String, Vec<BreakpointSpec>>,
    pub exception_filters: &'a [String],
}

/// Handle for an in-flight DAP request that has already been framed and queued for sending.
pub struct PendingDapRequest {
    pub(super) seq: u64,
    pub(super) command: String,
    pub(super) rx: oneshot::Receiver<DcResult<DapResponse>>,
    pub(super) pending: PendingMap,
}

impl PendingDapRequest {
    /// Awaits the response up to `timeout`, cleaning up the pending map entry on timeout.
    pub async fn wait(self, timeout: Duration) -> DcResult<DapResponse> {
        match tokio::time::timeout(timeout, self.rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "DAP transport terminated before '{}' response arrived",
                    self.command
                ),
            )),
            Err(_) => {
                let mut map = self.pending.lock().await;
                map.remove(&self.seq);
                Err(DcError::new(
                    DcErrorCode::Cancelled,
                    format!("DAP request '{}' timed out", self.command),
                ))
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct SessionRuntimeState {
    pub(super) parent_session_id: Option<String>,
    pub(super) child_session_ids: Vec<String>,
    pub(super) state: DebugSessionState,
    pub(super) state_epoch: u64,
    pub(super) active_thread_id: Option<u64>,
    pub(super) active_frame_id: Option<u64>,
    pub(super) stop_reason: Option<String>,
    pub(super) active_file: Option<String>,
    pub(super) active_line: Option<u32>,
    pub(super) threads: Vec<DebugThread>,
    pub(super) stack_frames: Vec<DebugStackFrame>,
    pub(super) scopes: Vec<DebugScope>,
    pub(super) breakpoints_by_file: BTreeMap<String, Vec<BreakpointSpec>>,
    pub(super) exception_filters: Vec<ExceptionBreakpointFilter>,
    pub(super) previous_vars: BTreeMap<String, String>,
    pub(super) current_vars: BTreeMap<String, String>,
}
