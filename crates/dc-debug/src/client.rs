//! Asynchronous Debug Adapter Protocol (DAP 1.60+) client over stdio, TCP, or in-memory streams.

use crate::models::{
    BreakpointSpec, DebugAdapterKind, DebugEvaluateContext, DebugEvent, DebugScope,
    DebugSessionSnapshot, DebugSessionState, DebugStackFrame, DebugThread, DebugVariable,
    ExceptionBreakpointFilter, OutputCategory, ThreadState, WatchEvaluationResult,
};
use crate::protocol::{
    DapCapabilities, DapEventMessage, DapInitializeArgs, DapMessage, DapRequest, DapResponse,
    encode_dap_message, read_dap_message,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_CHANNEL_CAPACITY: usize = 256;

type PendingMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<DcResult<DapResponse>>>>>;

#[derive(Debug, Default)]
struct SessionRuntimeState {
    state: DebugSessionState,
    state_epoch: u64,
    active_thread_id: Option<u64>,
    active_frame_id: Option<u64>,
    stop_reason: Option<String>,
    active_file: Option<String>,
    active_line: Option<u32>,
    threads: Vec<DebugThread>,
    stack_frames: Vec<DebugStackFrame>,
    scopes: Vec<DebugScope>,
    breakpoints_by_file: BTreeMap<String, Vec<BreakpointSpec>>,
    exception_filters: Vec<ExceptionBreakpointFilter>,
    previous_vars: BTreeMap<String, String>,
    current_vars: BTreeMap<String, String>,
}

/// Asynchronous DAP 1.60+ client supporting child-process stdio, TCP sockets, and `tokio::io::duplex`.
pub struct DapClient {
    session_id: String,
    name: String,
    adapter_kind: DebugAdapterKind,
    next_seq: Arc<AtomicU64>,
    write_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    capabilities: Arc<RwLock<DapCapabilities>>,
    runtime: Arc<RwLock<SessionRuntimeState>>,
    events: broadcast::Sender<DebugEvent>,
    request_timeout: Duration,
    child: AsyncMutex<Option<Child>>,
    tasks: AsyncMutex<Vec<JoinHandle<()>>>,
}

impl DapClient {
    /// Attaches a [`DapClient`] to any async `reader` and `writer` pair.
    ///
    /// Used by child-process stdio transports, TCP transports, and deterministic
    /// in-memory `tokio::io::duplex` mock sessions.
    pub fn from_io<R, W>(
        session_id: impl Into<String>,
        name: impl Into<String>,
        adapter_kind: DebugAdapterKind,
        reader: R,
        mut writer: W,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let session_id = session_id.into();
        let name = name.into();
        let next_seq = Arc::new(AtomicU64::new(1));
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let pending: PendingMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let capabilities = Arc::new(RwLock::new(DapCapabilities::default()));
        let runtime = Arc::new(RwLock::new(SessionRuntimeState {
            state: DebugSessionState::Initializing,
            ..SessionRuntimeState::default()
        }));

        // Dedicated writer task: drains framed messages sequentially without holding locks across .await.
        let writer_handle = tokio::spawn(async move {
            while let Some(frame) = write_rx.recv().await {
                if writer.write_all(&frame).await.is_err() {
                    break;
                }
                if writer.flush().await.is_err() {
                    break;
                }
            }
            let _ = writer.shutdown().await;
        });

        // Dedicated reader task: correlates responses, processes events, and replies to reverse requests.
        let reader_session_id = session_id.clone();
        let reader_pending = Arc::clone(&pending);
        let reader_runtime = Arc::clone(&runtime);
        let reader_events = events.clone();
        let reader_write_tx = write_tx.clone();
        let reader_seq = Arc::clone(&next_seq);

        let reader_handle = tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            loop {
                match read_dap_message(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(
                            &reader_session_id,
                            msg,
                            &reader_pending,
                            &reader_runtime,
                            &reader_events,
                            &reader_write_tx,
                            &reader_seq,
                        )
                        .await;
                    }
                    Ok(None) => {
                        mark_transport_closed(
                            &reader_session_id,
                            &reader_pending,
                            &reader_runtime,
                            &reader_events,
                            None,
                        )
                        .await;
                        break;
                    }
                    Err(err) => {
                        mark_transport_closed(
                            &reader_session_id,
                            &reader_pending,
                            &reader_runtime,
                            &reader_events,
                            Some(err.message),
                        )
                        .await;
                        break;
                    }
                }
            }
        });

        Self {
            session_id,
            name,
            adapter_kind,
            next_seq,
            write_tx,
            pending,
            capabilities,
            runtime,
            events,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            child: AsyncMutex::new(None),
            tasks: AsyncMutex::new(vec![writer_handle, reader_handle]),
        }
    }

    /// Spawns a debug adapter binary communicating over DAP stdio (`stdin`/`stdout`).
    pub fn spawn_stdio(
        session_id: impl Into<String>,
        name: impl Into<String>,
        adapter_kind: DebugAdapterKind,
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        env: &BTreeMap<String, String>,
    ) -> DcResult<Self> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        if !env.is_empty() {
            cmd.envs(env);
        }

        let mut child = cmd.spawn().map_err(|err| DcError::from_io(err, program))?;
        let stdin = child.stdin.take().ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                "debug adapter child process missing stdin handle",
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                "debug adapter child process missing stdout handle",
            )
        })?;

        let client = Self::from_io(session_id, name, adapter_kind, stdout, stdin);
        if let Ok(mut guard) = client.child.try_lock() {
            *guard = Some(child);
        }
        Ok(client)
    }

    /// Connects a [`DapClient`] to a TCP DAP server (e.g. `codelldb --port` or `vscode-js-debug`).
    pub async fn connect_tcp(
        session_id: impl Into<String>,
        name: impl Into<String>,
        adapter_kind: DebugAdapterKind,
        addr: &str,
    ) -> DcResult<Self> {
        let stream = TcpStream::connect(addr).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to connect to DAP server at {addr}: {err}"),
            )
        })?;
        let (reader, writer) = stream.into_split();
        Ok(Self::from_io(
            session_id,
            name,
            adapter_kind,
            reader,
            writer,
        ))
    }

    /// Overrides the per-request timeout (defaults to 15 seconds).
    pub fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Returns the unique session identifier.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Returns the display name of this debug session.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the adapter kind associated with this session.
    pub fn adapter_kind(&self) -> DebugAdapterKind {
        self.adapter_kind
    }

    /// Returns the current lifecycle state of this session.
    pub fn state(&self) -> DebugSessionState {
        let guard = self
            .runtime
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.state
    }

    /// Returns the latest adapter capabilities parsed from `initialize`.
    pub fn capabilities(&self) -> DapCapabilities {
        let guard = self
            .capabilities
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.clone()
    }

    /// Subscribes to live [`DebugEvent`] notifications emitted by this client.
    pub fn subscribe(&self) -> broadcast::Receiver<DebugEvent> {
        self.events.subscribe()
    }

    /// Returns a serializable point-in-time [`DebugSessionSnapshot`] of this session.
    pub fn snapshot(&self) -> DebugSessionSnapshot {
        let guard = self
            .runtime
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let breakpoints = guard
            .breakpoints_by_file
            .values()
            .flat_map(|list| list.iter().cloned())
            .collect();
        DebugSessionSnapshot {
            session_id: self.session_id.clone(),
            name: self.name.clone(),
            adapter_kind: self.adapter_kind,
            state: guard.state,
            active_thread_id: guard.active_thread_id,
            active_frame_id: guard.active_frame_id,
            stop_reason: guard.stop_reason.clone(),
            active_file: guard.active_file.clone(),
            active_line: guard.active_line,
            threads: guard.threads.clone(),
            stack_frames: guard.stack_frames.clone(),
            scopes: guard.scopes.clone(),
            breakpoints,
            breakpoints_muted: false,
            exception_filters: guard.exception_filters.clone(),
            inline_values: Vec::new(),
        }
    }

    /// Sends a raw DAP request and awaits its correlated [`DapResponse`].
    pub async fn send_request(
        &self,
        command: &str,
        arguments: Option<Value>,
    ) -> DcResult<DapResponse> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let message = DapMessage::request(seq, command, arguments);
        let framed = encode_dap_message(&message)?;

        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().await;
            pending.insert(seq, tx);
        }

        if self.write_tx.send(framed).is_err() {
            let mut pending = self.pending.lock().await;
            pending.remove(&seq);
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("DAP transport closed while sending '{command}'"),
            ));
        }

        match tokio::time::timeout(self.request_timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(DcError::new(
                DcErrorCode::IoError,
                format!("DAP transport terminated before '{command}' response arrived"),
            )),
            Err(_) => {
                let mut pending = self.pending.lock().await;
                pending.remove(&seq);
                Err(DcError::new(
                    DcErrorCode::Cancelled,
                    format!("DAP request '{command}' timed out"),
                ))
            }
        }
    }

    async fn send_checked_request(
        &self,
        command: &str,
        arguments: Option<Value>,
    ) -> DcResult<Option<Value>> {
        let resp = self.send_request(command, arguments).await?;
        if resp.success {
            Ok(resp.body)
        } else {
            let detail = resp
                .message
                .unwrap_or_else(|| format!("DAP command '{command}' failed"));
            Err(DcError::new(DcErrorCode::Internal, detail))
        }
    }

    /// Sends DAP `initialize` and caches the returned [`DapCapabilities`].
    pub async fn initialize(&self, adapter_id: &str) -> DcResult<DapCapabilities> {
        let args =
            serde_json::to_value(DapInitializeArgs::for_adapter(adapter_id)).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("failed to serialize initialize args: {err}"),
                )
            })?;
        let body = self.send_checked_request("initialize", Some(args)).await?;
        let caps = match body {
            Some(val) => serde_json::from_value::<DapCapabilities>(val).unwrap_or_default(),
            None => DapCapabilities::default(),
        };

        {
            let mut cap_guard = self
                .capabilities
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *cap_guard = caps.clone();
        }
        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            rt.exception_filters = caps.exception_breakpoint_filters.clone();
        }

        Ok(caps)
    }

    /// Sends DAP `launch` with the provided [`crate::models::LaunchConfiguration`].
    pub async fn launch(&self, config: &crate::models::LaunchConfiguration) -> DcResult<()> {
        let epoch_before = self.state_epoch();
        let args = config.to_dap_arguments();
        let _ = self.send_checked_request("launch", Some(args)).await?;
        self.set_state_if_epoch(epoch_before, DebugSessionState::Running, None);
        Ok(())
    }

    /// Sends DAP `attach` with the provided [`crate::models::LaunchConfiguration`].
    pub async fn attach(&self, config: &crate::models::LaunchConfiguration) -> DcResult<()> {
        let epoch_before = self.state_epoch();
        let args = config.to_dap_arguments();
        let _ = self.send_checked_request("attach", Some(args)).await?;
        self.set_state_if_epoch(epoch_before, DebugSessionState::Running, None);
        Ok(())
    }

    /// Sends DAP `setBreakpoints` for `file_path` and returns verified [`BreakpointSpec`] results.
    pub async fn set_breakpoints(
        &self,
        file_path: &str,
        breakpoints: &[BreakpointSpec],
    ) -> DcResult<Vec<BreakpointSpec>> {
        let source_name = Path::new(file_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file_path.to_owned());

        let wire_bps: Vec<Value> = breakpoints
            .iter()
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("line".to_owned(), json!(bp.line));
                if let Some(col) = bp.column {
                    obj.insert("column".to_owned(), json!(col));
                }
                if let Some(ref cond) = bp.condition {
                    obj.insert("condition".to_owned(), json!(cond));
                }
                if let Some(ref hit) = bp.hit_condition {
                    obj.insert("hitCondition".to_owned(), json!(hit));
                }
                if let Some(ref log) = bp.log_message {
                    obj.insert("logMessage".to_owned(), json!(log));
                }
                Value::Object(obj)
            })
            .collect();

        let args = json!({
            "source": {
                "name": source_name,
                "path": file_path,
            },
            "breakpoints": wire_bps,
            "sourceModified": false,
        });

        let body = self
            .send_checked_request("setBreakpoints", Some(args))
            .await?;

        let wire_results = body
            .as_ref()
            .and_then(|v| v.get("breakpoints"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut merged = Vec::with_capacity(breakpoints.len());
        for (idx, requested) in breakpoints.iter().enumerate() {
            let mut updated = requested.clone();
            if let Some(resp_bp) = wire_results.get(idx) {
                updated.verified = resp_bp
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if let Some(actual_line) = resp_bp.get("line").and_then(Value::as_u64) {
                    updated.line = actual_line as u32;
                }
                if let Some(adapter_id) = resp_bp.get("id").and_then(Value::as_u64) {
                    updated.adapter_id = Some(adapter_id);
                }
                updated.message = resp_bp
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            merged.push(updated);
        }

        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if merged.is_empty() {
                rt.breakpoints_by_file.remove(file_path);
            } else {
                rt.breakpoints_by_file
                    .insert(file_path.to_owned(), merged.clone());
            }
        }

        Ok(merged)
    }

    /// Sends DAP `setExceptionBreakpoints` with the active exception filter IDs.
    pub async fn set_exception_breakpoints(&self, filters: &[String]) -> DcResult<()> {
        let args = json!({ "filters": filters });
        let _ = self
            .send_checked_request("setExceptionBreakpoints", Some(args))
            .await?;
        Ok(())
    }

    /// Sends DAP `configurationDone` to signal that initial breakpoints are configured.
    pub async fn configuration_done(&self) -> DcResult<()> {
        let _ = self
            .send_checked_request("configurationDone", Some(json!({})))
            .await?;
        Ok(())
    }

    /// Sends DAP `continue` for `thread_id`, returning `allThreadsContinued`.
    pub async fn continue_execution(&self, thread_id: u64) -> DcResult<bool> {
        let epoch_before = self.state_epoch();
        let body = self
            .send_checked_request("continue", Some(json!({ "threadId": thread_id })))
            .await?;
        let all_continued = body
            .as_ref()
            .and_then(|v| v.get("allThreadsContinued"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        self.set_state_if_epoch(epoch_before, DebugSessionState::Running, None);
        Ok(all_continued)
    }

    /// Sends DAP `next` (Step Over) for `thread_id`.
    pub async fn next(&self, thread_id: u64) -> DcResult<()> {
        let _ = self
            .send_checked_request("next", Some(json!({ "threadId": thread_id })))
            .await?;
        Ok(())
    }

    /// Sends DAP `stepIn` (Step Into) for `thread_id`.
    pub async fn step_in(&self, thread_id: u64) -> DcResult<()> {
        let _ = self
            .send_checked_request("stepIn", Some(json!({ "threadId": thread_id })))
            .await?;
        Ok(())
    }

    /// Sends DAP `stepOut` (Step Out) for `thread_id`.
    pub async fn step_out(&self, thread_id: u64) -> DcResult<()> {
        let _ = self
            .send_checked_request("stepOut", Some(json!({ "threadId": thread_id })))
            .await?;
        Ok(())
    }

    /// Sends DAP `pause` for `thread_id`.
    pub async fn pause(&self, thread_id: u64) -> DcResult<()> {
        let _ = self
            .send_checked_request("pause", Some(json!({ "threadId": thread_id })))
            .await?;
        Ok(())
    }

    /// Queries DAP `threads` and updates the cached thread list.
    pub async fn threads(&self) -> DcResult<Vec<DebugThread>> {
        let body = self.send_checked_request("threads", None).await?;
        let active_thread = {
            let rt = self
                .runtime
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (rt.state, rt.active_thread_id)
        };

        let threads: Vec<DebugThread> = body
            .as_ref()
            .and_then(|v| v.get("threads"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let id = item.get("id").and_then(Value::as_u64)?;
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("Thread")
                            .to_owned();
                        let state = if active_thread.0 == DebugSessionState::Paused
                            && active_thread.1 == Some(id)
                        {
                            ThreadState::Stopped
                        } else {
                            ThreadState::Running
                        };
                        Some(DebugThread { id, name, state })
                    })
                    .collect()
            })
            .unwrap_or_default();

        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            rt.threads = threads.clone();
        }
        Ok(threads)
    }

    /// Queries DAP `stackTrace` for `thread_id`.
    pub async fn stack_trace(
        &self,
        thread_id: u64,
        start_frame: Option<u32>,
        levels: Option<u32>,
    ) -> DcResult<Vec<DebugStackFrame>> {
        let mut args = serde_json::Map::new();
        args.insert("threadId".to_owned(), json!(thread_id));
        if let Some(start) = start_frame {
            args.insert("startFrame".to_owned(), json!(start));
        }
        if let Some(lvl) = levels {
            args.insert("levels".to_owned(), json!(lvl));
        }

        let body = self
            .send_checked_request("stackTrace", Some(Value::Object(args)))
            .await?;

        let frames: Vec<DebugStackFrame> = body
            .as_ref()
            .and_then(|v| v.get("stackFrames"))
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(parse_stack_frame).collect())
            .unwrap_or_default();

        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(top) = frames.first() {
                rt.active_frame_id = Some(top.id);
                rt.active_file = top.file_path.clone();
                rt.active_line = Some(top.line);
            }
            rt.stack_frames = frames.clone();
        }
        Ok(frames)
    }

    /// Queries DAP `scopes` for a stack frame.
    pub async fn scopes(&self, frame_id: u64) -> DcResult<Vec<DebugScope>> {
        let body = self
            .send_checked_request("scopes", Some(json!({ "frameId": frame_id })))
            .await?;

        let scopes: Vec<DebugScope> = body
            .as_ref()
            .and_then(|v| v.get("scopes"))
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(parse_scope).collect())
            .unwrap_or_default();

        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            rt.active_frame_id = Some(frame_id);
            rt.scopes = scopes.clone();
        }
        Ok(scopes)
    }

    /// Queries DAP `variables` for a scope or expandable variable reference.
    ///
    /// Automatically computes `changed = true` when a variable's value differs from the
    /// value observed at the previous paused stop.
    pub async fn variables(&self, variables_reference: u64) -> DcResult<Vec<DebugVariable>> {
        let body = self
            .send_checked_request(
                "variables",
                Some(json!({ "variablesReference": variables_reference })),
            )
            .await?;

        let mut vars: Vec<DebugVariable> = body
            .as_ref()
            .and_then(|v| v.get("variables"))
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(parse_variable).collect())
            .unwrap_or_default();

        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for var in &mut vars {
                let key = format!("{variables_reference}:{}", var.name);
                if let Some(prev) = rt.previous_vars.get(&key)
                    && prev != &var.value
                {
                    var.changed = true;
                }
                rt.current_vars.insert(key, var.value.clone());
            }
        }

        Ok(vars)
    }

    /// Modifies a variable value in place via DAP `setVariable`.
    pub async fn set_variable(
        &self,
        variables_reference: u64,
        name: &str,
        value: &str,
    ) -> DcResult<DebugVariable> {
        let body = self
            .send_checked_request(
                "setVariable",
                Some(json!({
                    "variablesReference": variables_reference,
                    "name": name,
                    "value": value,
                })),
            )
            .await?;

        let updated_value = body
            .as_ref()
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .unwrap_or(value)
            .to_owned();
        let var_type = body
            .as_ref()
            .and_then(|v| v.get("type"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let next_ref = body
            .as_ref()
            .and_then(|v| v.get("variablesReference"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let named_variables = body
            .as_ref()
            .and_then(|v| v.get("namedVariables"))
            .and_then(Value::as_u64)
            .map(|v| v as u32);
        let indexed_variables = body
            .as_ref()
            .and_then(|v| v.get("indexedVariables"))
            .and_then(Value::as_u64)
            .map(|v| v as u32);

        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let key = format!("{variables_reference}:{name}");
            rt.current_vars.insert(key, updated_value.clone());
        }

        Ok(DebugVariable {
            name: name.to_owned(),
            value: updated_value,
            var_type,
            variables_reference: next_ref,
            evaluate_name: Some(name.to_owned()),
            named_variables,
            indexed_variables,
            changed: true,
            pinned: false,
        })
    }

    /// Evaluates an expression via DAP `evaluate` (for Watch, Debug Console REPL, or Hover DataTips).
    ///
    /// Adapter-level evaluation errors (such as unknown identifiers) are returned as
    /// `Ok(WatchEvaluationResult { is_error: true, error_message: Some(...), .. })`
    /// while transport or timeout failures return `Err(DcError)`.
    pub async fn evaluate(
        &self,
        expression: &str,
        frame_id: Option<u64>,
        context: DebugEvaluateContext,
    ) -> DcResult<WatchEvaluationResult> {
        let mut args = serde_json::Map::new();
        args.insert("expression".to_owned(), json!(expression));
        args.insert("context".to_owned(), json!(context.as_dap_str()));
        if let Some(fid) = frame_id {
            args.insert("frameId".to_owned(), json!(fid));
        }

        let resp = self
            .send_request("evaluate", Some(Value::Object(args)))
            .await?;

        if !resp.success {
            let err_msg = resp
                .message
                .unwrap_or_else(|| "Expression evaluation failed".to_owned());
            return Ok(WatchEvaluationResult {
                expression: expression.to_owned(),
                result: err_msg.clone(),
                var_type: None,
                variables_reference: 0,
                is_error: true,
                error_message: Some(err_msg),
            });
        }

        let body = resp.body.unwrap_or(Value::Null);
        let result = body
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let var_type = body.get("type").and_then(Value::as_str).map(str::to_owned);
        let variables_reference = body
            .get("variablesReference")
            .and_then(Value::as_u64)
            .unwrap_or(0);

        Ok(WatchEvaluationResult {
            expression: expression.to_owned(),
            result,
            var_type,
            variables_reference,
            is_error: false,
            error_message: None,
        })
    }

    /// Requests graceful termination of the debuggee via DAP `terminate`.
    pub async fn terminate(&self, restart: bool) -> DcResult<()> {
        let _ = self
            .send_checked_request("terminate", Some(json!({ "restart": restart })))
            .await?;
        if !restart {
            self.set_state(DebugSessionState::Terminated, None);
        }
        Ok(())
    }

    /// Sends DAP `disconnect` to end the debug adapter session.
    pub async fn disconnect(&self, terminate_debuggee: bool) -> DcResult<()> {
        let _ = self
            .send_checked_request(
                "disconnect",
                Some(json!({
                    "restart": false,
                    "terminateDebuggee": terminate_debuggee,
                })),
            )
            .await?;
        self.set_state(DebugSessionState::Terminated, None);
        Ok(())
    }

    /// Cancels background I/O tasks and terminates any spawned adapter child process.
    pub async fn shutdown(&self) -> DcResult<()> {
        {
            let mut tasks = self.tasks.lock().await;
            for handle in tasks.drain(..) {
                handle.abort();
            }
        }
        {
            let mut child_guard = self.child.lock().await;
            if let Some(mut child) = child_guard.take() {
                let _ = child.kill().await;
            }
        }
        self.set_state(DebugSessionState::Terminated, None);
        Ok(())
    }

    fn state_epoch(&self) -> u64 {
        let rt = self
            .runtime
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        rt.state_epoch
    }

    fn set_state(&self, state: DebugSessionState, message: Option<String>) {
        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            rt.state = state;
            rt.state_epoch += 1;
        }
        let _ = self.events.send(DebugEvent::StateChanged {
            session_id: self.session_id.clone(),
            state,
            message,
        });
    }

    fn set_state_if_epoch(
        &self,
        expected_epoch: u64,
        state: DebugSessionState,
        message: Option<String>,
    ) {
        let updated = {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if rt.state_epoch == expected_epoch {
                rt.state = state;
                rt.state_epoch += 1;
                true
            } else {
                false
            }
        };
        if updated {
            let _ = self.events.send(DebugEvent::StateChanged {
                session_id: self.session_id.clone(),
                state,
                message,
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Incoming DAP message dispatch and wire-to-DTO parsers
// ---------------------------------------------------------------------------

async fn dispatch_incoming_message(
    session_id: &str,
    msg: DapMessage,
    pending: &PendingMap,
    runtime: &Arc<RwLock<SessionRuntimeState>>,
    events: &broadcast::Sender<DebugEvent>,
    write_tx: &mpsc::UnboundedSender<Vec<u8>>,
    next_seq: &Arc<AtomicU64>,
) {
    match msg {
        DapMessage::Response(response) => {
            let sender = {
                let mut map = pending.lock().await;
                map.remove(&response.request_seq)
            };
            if let Some(tx) = sender {
                let _ = tx.send(Ok(response));
            }
        }
        DapMessage::Event(event_msg) => {
            handle_dap_event(session_id, &event_msg, runtime, events);
        }
        DapMessage::Request(reverse_req) => {
            handle_reverse_request(reverse_req, write_tx, next_seq);
        }
    }
}

fn handle_reverse_request(
    req: DapRequest,
    write_tx: &mpsc::UnboundedSender<Vec<u8>>,
    next_seq: &Arc<AtomicU64>,
) {
    let seq = next_seq.fetch_add(1, Ordering::Relaxed);
    let reply = DapMessage::response_err(
        seq,
        req.seq,
        req.command.clone(),
        format!(
            "reverse request '{}' is not supported by client",
            req.command
        ),
    );
    if let Ok(framed) = encode_dap_message(&reply) {
        let _ = write_tx.send(framed);
    }
}

fn handle_dap_event(
    session_id: &str,
    event_msg: &DapEventMessage,
    runtime: &Arc<RwLock<SessionRuntimeState>>,
    events: &broadcast::Sender<DebugEvent>,
) {
    let body = event_msg.body.as_ref();
    match event_msg.event.as_str() {
        "initialized" => {
            let _ = events.send(DebugEvent::Initialized {
                session_id: session_id.to_owned(),
            });
        }
        "stopped" => {
            let reason = body
                .and_then(|v| v.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("pause")
                .to_owned();
            let description = body
                .and_then(|v| v.get("description"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let thread_id = body.and_then(|v| v.get("threadId")).and_then(Value::as_u64);
            let all_threads_stopped = body
                .and_then(|v| v.get("allThreadsStopped"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let hit_breakpoint_ids = body
                .and_then(|v| v.get("hitBreakpointIds"))
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
                .unwrap_or_default();

            {
                let mut rt = runtime
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                rt.state = DebugSessionState::Paused;
                rt.state_epoch += 1;
                rt.active_thread_id = thread_id;
                rt.stop_reason = Some(reason.clone());
                if !rt.current_vars.is_empty() {
                    let prev = std::mem::take(&mut rt.current_vars);
                    rt.previous_vars = prev;
                }
            }

            let _ = events.send(DebugEvent::Stopped {
                session_id: session_id.to_owned(),
                reason,
                description,
                thread_id,
                all_threads_stopped,
                hit_breakpoint_ids,
            });
        }
        "continued" => {
            let thread_id = body
                .and_then(|v| v.get("threadId"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            let all_threads_continued = body
                .and_then(|v| v.get("allThreadsContinued"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            {
                let mut rt = runtime
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                rt.state = DebugSessionState::Running;
                rt.state_epoch += 1;
                rt.stop_reason = None;
            }
            let _ = events.send(DebugEvent::Continued {
                session_id: session_id.to_owned(),
                thread_id,
                all_threads_continued,
            });
        }
        "output" => {
            let category = OutputCategory::from_dap_str(
                body.and_then(|v| v.get("category")).and_then(Value::as_str),
            );
            let output = body
                .and_then(|v| v.get("output"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let source = body
                .and_then(|v| v.get("source"))
                .and_then(|s| s.get("path").or_else(|| s.get("name")))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let line = body
                .and_then(|v| v.get("line"))
                .and_then(Value::as_u64)
                .map(|l| l as u32);
            let _ = events.send(DebugEvent::Output {
                session_id: session_id.to_owned(),
                category,
                output,
                source,
                line,
            });
        }
        "breakpoint" => {
            let reason = body
                .and_then(|v| v.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("changed")
                .to_owned();
            if let Some(bp_val) = body.and_then(|v| v.get("breakpoint")) {
                let id = bp_val
                    .get("id")
                    .and_then(Value::as_u64)
                    .map(|id| format!("adapter-{id}"))
                    .unwrap_or_else(|| "adapter-bp".to_owned());
                let file_path = bp_val
                    .get("source")
                    .and_then(|s| s.get("path").or_else(|| s.get("name")))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let line = bp_val.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
                let mut bp = BreakpointSpec::new(id, file_path, line);
                bp.verified = bp_val
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                bp.adapter_id = bp_val.get("id").and_then(Value::as_u64);
                bp.message = bp_val
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let _ = events.send(DebugEvent::Breakpoint {
                    session_id: session_id.to_owned(),
                    reason,
                    breakpoint: bp,
                });
            }
        }
        "thread" => {
            let reason = body
                .and_then(|v| v.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("started")
                .to_owned();
            let thread_id = body
                .and_then(|v| v.get("threadId"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            let _ = events.send(DebugEvent::Thread {
                session_id: session_id.to_owned(),
                reason,
                thread_id,
            });
        }
        "exited" => {
            let exit_code = body
                .and_then(|v| v.get("exitCode"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let _ = events.send(DebugEvent::Exited {
                session_id: session_id.to_owned(),
                exit_code,
            });
        }
        "terminated" => {
            let restart = body
                .and_then(|v| v.get("restart"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            {
                let mut rt = runtime
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                rt.state = DebugSessionState::Terminated;
                rt.state_epoch += 1;
            }
            let _ = events.send(DebugEvent::Terminated {
                session_id: session_id.to_owned(),
                restart,
            });
        }
        _ => {}
    }
}

async fn mark_transport_closed(
    session_id: &str,
    pending: &PendingMap,
    runtime: &Arc<RwLock<SessionRuntimeState>>,
    events: &broadcast::Sender<DebugEvent>,
    error_message: Option<String>,
) {
    {
        let mut map = pending.lock().await;
        for (_, tx) in map.drain() {
            let _ = tx.send(Err(DcError::new(
                DcErrorCode::IoError,
                error_message
                    .clone()
                    .unwrap_or_else(|| "DAP connection closed".to_owned()),
            )));
        }
    }

    let next_state = if error_message.is_some() {
        DebugSessionState::Error
    } else {
        DebugSessionState::Terminated
    };

    {
        let mut rt = runtime
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if rt.state != DebugSessionState::Terminated {
            rt.state = next_state;
            rt.state_epoch += 1;
        }
    }

    let _ = events.send(DebugEvent::StateChanged {
        session_id: session_id.to_owned(),
        state: next_state,
        message: error_message,
    });
}

fn parse_stack_frame(item: &Value) -> Option<DebugStackFrame> {
    let id = item.get("id").and_then(Value::as_u64)?;
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("<anonymous>")
        .to_owned();
    let source = item.get("source");
    let file_path = source
        .and_then(|s| s.get("path"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let source_name = source
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let line = item.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
    let column = item.get("column").and_then(Value::as_u64).unwrap_or(0) as u32;
    let end_line = item
        .get("endLine")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let end_column = item
        .get("endColumn")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let presentation_hint = item
        .get("presentationHint")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let source_hint = source
        .and_then(|s| s.get("presentationHint"))
        .and_then(Value::as_str);

    let is_async_boundary = presentation_hint.as_deref() == Some("label");
    let is_library = presentation_hint.as_deref() == Some("subtle")
        || source_hint == Some("deemphasize")
        || file_path
            .as_deref()
            .is_some_and(|p| p.contains("node_modules") || p.starts_with("<node_internals>"));

    Some(DebugStackFrame {
        id,
        name,
        file_path,
        source_name,
        line,
        column,
        end_line,
        end_column,
        is_library,
        is_async_boundary,
        presentation_hint,
    })
}

fn parse_scope(item: &Value) -> Option<DebugScope> {
    let name = item.get("name").and_then(Value::as_str)?.to_owned();
    let variables_reference = item
        .get("variablesReference")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let expensive = item
        .get("expensive")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let named_variables = item
        .get("namedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let indexed_variables = item
        .get("indexedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let presentation_hint = item
        .get("presentationHint")
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(DebugScope {
        name,
        variables_reference,
        expensive,
        named_variables,
        indexed_variables,
        presentation_hint,
    })
}

fn parse_variable(item: &Value) -> Option<DebugVariable> {
    let name = item.get("name").and_then(Value::as_str)?.to_owned();
    let value = item
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let var_type = item.get("type").and_then(Value::as_str).map(str::to_owned);
    let variables_reference = item
        .get("variablesReference")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let evaluate_name = item
        .get("evaluateName")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let named_variables = item
        .get("namedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let indexed_variables = item
        .get("indexedVariables")
        .and_then(Value::as_u64)
        .map(|v| v as u32);

    Some(DebugVariable {
        name,
        value,
        var_type,
        variables_reference,
        evaluate_name,
        named_variables,
        indexed_variables,
        changed: false,
        pinned: false,
    })
}
