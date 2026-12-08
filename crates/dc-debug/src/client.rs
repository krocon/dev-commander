//! Asynchronous Debug Adapter Protocol (DAP 1.60+) client over stdio, TCP, or in-memory streams.

use crate::advanced::{
    DataBreakpoint, DataBreakpointAccess, DisassemblyInstruction, FunctionBreakpoint, GotoTarget,
    HexMemorySnapshot, StepInTarget, build_hex_memory_rows,
};
use crate::models::{
    BreakpointSpec, DebugAdapterKind, DebugEvaluateContext, DebugEvent, DebugScope,
    DebugSessionSnapshot, DebugSessionState, DebugStackFrame, DebugThread, DebugVariable,
    ExceptionBreakpointFilter, LaunchRequestKind, OutputCategory, ThreadState,
    WatchEvaluationResult,
};
use crate::protocol::{
    DapCapabilities, DapEventMessage, DapInitializeArgs, DapMessage, DapRequest, DapResponse,
    encode_dap_message, read_dap_message,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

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

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_CHANNEL_CAPACITY: usize = 512;

type PendingMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<DcResult<DapResponse>>>>>;

/// Incoming DAP `startDebugging` reverse request forwarded to the session tree manager.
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
    seq: u64,
    command: String,
    rx: oneshot::Receiver<DcResult<DapResponse>>,
    pending: PendingMap,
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
struct SessionRuntimeState {
    parent_session_id: Option<String>,
    child_session_ids: Vec<String>,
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
        writer: W,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_hooks(
            session_id,
            None,
            name,
            adapter_kind,
            reader,
            writer,
            ReverseRequestHooks::default(),
        )
    }

    /// Attaches a [`DapClient`] to any async `reader`/`writer` pair with optional parent session ID
    /// and reverse-request dispatch hooks (`startDebugging`, `runInTerminal`).
    pub fn from_io_with_hooks<R, W>(
        session_id: impl Into<String>,
        parent_session_id: Option<String>,
        name: impl Into<String>,
        adapter_kind: DebugAdapterKind,
        reader: R,
        mut writer: W,
        reverse_hooks: ReverseRequestHooks,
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
            parent_session_id,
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

        // Dedicated reader task: correlates responses, processes events, and dispatches reverse requests.
        let reader_session_id = session_id.clone();
        let reader_pending = Arc::clone(&pending);
        let reader_runtime = Arc::clone(&runtime);
        let reader_events = events.clone();
        let reader_write_tx = write_tx.clone();
        let reader_seq = Arc::clone(&next_seq);

        let reader_handle = tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            let ctx = DispatchContext {
                session_id: &reader_session_id,
                pending: &reader_pending,
                runtime: &reader_runtime,
                events: &reader_events,
                write_tx: &reader_write_tx,
                next_seq: &reader_seq,
                reverse_hooks: &reverse_hooks,
            };
            loop {
                match read_dap_message(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(&ctx, msg).await;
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
        Self::spawn_stdio_with_hooks(
            session_id,
            None,
            name,
            adapter_kind,
            program,
            args,
            cwd,
            env,
            ReverseRequestHooks::default(),
        )
    }

    /// Spawns a stdio debug adapter with optional parent linkage and reverse-request hooks.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_stdio_with_hooks(
        session_id: impl Into<String>,
        parent_session_id: Option<String>,
        name: impl Into<String>,
        adapter_kind: DebugAdapterKind,
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        env: &BTreeMap<String, String>,
        reverse_hooks: ReverseRequestHooks,
    ) -> DcResult<Self> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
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
        let stderr = child.stderr.take();

        let client = Self::from_io_with_hooks(
            session_id,
            parent_session_id,
            name,
            adapter_kind,
            stdout,
            stdin,
            reverse_hooks,
        );
        if let Some(stderr_pipe) = stderr {
            let sid = client.session_id.clone();
            let ev_tx = client.events.clone();
            let stderr_handle = tokio::spawn(async move {
                let mut lines = BufReader::new(stderr_pipe).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let _ = ev_tx.send(DebugEvent::Output {
                        session_id: sid.clone(),
                        category: OutputCategory::Stderr,
                        output: format!("{line}\n"),
                        source: None,
                        line: None,
                    });
                }
            });
            if let Ok(mut tasks) = client.tasks.try_lock() {
                tasks.push(stderr_handle);
            }
        }
        if let Ok(mut guard) = client.child.try_lock() {
            *guard = Some(child);
        }
        Ok(client)
    }

    /// Attaches a [`DapClient`] to an already-connected [`TcpStream`].
    pub fn from_tcp_stream(
        session_id: impl Into<String>,
        parent_session_id: Option<String>,
        name: impl Into<String>,
        adapter_kind: DebugAdapterKind,
        stream: TcpStream,
        reverse_hooks: ReverseRequestHooks,
    ) -> Self {
        let _ = stream.set_nodelay(true);
        let (reader, writer) = stream.into_split();
        Self::from_io_with_hooks(
            session_id,
            parent_session_id,
            name,
            adapter_kind,
            reader,
            writer,
            reverse_hooks,
        )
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
        Ok(Self::from_tcp_stream(
            session_id,
            None,
            name,
            adapter_kind,
            stream,
            ReverseRequestHooks::default(),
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

    /// Returns the optional parent session identifier for child sessions created via `startDebugging`.
    pub fn parent_session_id(&self) -> Option<String> {
        let guard = self
            .runtime
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.parent_session_id.clone()
    }

    /// Records a child session ID under this parent session.
    pub fn add_child_session_id(&self, child_id: &str) {
        let mut guard = self
            .runtime
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !guard.child_session_ids.iter().any(|id| id == child_id) {
            guard.child_session_ids.push(child_id.to_owned());
        }
    }

    /// Removes a child session ID from this parent session.
    pub fn remove_child_session_id(&self, child_id: &str) {
        let mut guard = self
            .runtime
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.child_session_ids.retain(|id| id != child_id);
    }

    /// Selects the active thread ID for subsequent snapshot/stack inspections.
    pub fn set_active_thread_id(&self, thread_id: u64) {
        let mut guard = self
            .runtime
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.active_thread_id = Some(thread_id);
    }

    /// Returns a serializable point-in-time [`DebugSessionSnapshot`] of this session.
    pub fn snapshot(&self) -> DebugSessionSnapshot {
        let caps = self.capabilities();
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
            parent_session_id: guard.parent_session_id.clone(),
            child_session_ids: guard.child_session_ids.clone(),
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
            capabilities: caps,
        }
    }

    /// Queues a raw DAP request on the wire and returns a [`PendingDapRequest`] handle without
    /// blocking for the response (required by DAP 1.60 `launch`/`attach` + `configurationDone`).
    pub async fn send_request_handle(
        &self,
        command: &str,
        arguments: Option<Value>,
    ) -> DcResult<PendingDapRequest> {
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

        Ok(PendingDapRequest {
            seq,
            command: command.to_owned(),
            rx,
            pending: Arc::clone(&self.pending),
        })
    }

    /// Sends a raw DAP request and awaits its correlated [`DapResponse`].
    pub async fn send_request(
        &self,
        command: &str,
        arguments: Option<Value>,
    ) -> DcResult<DapResponse> {
        let handle = self.send_request_handle(command, arguments).await?;
        handle.wait(self.request_timeout).await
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
            rt.exception_filters = caps
                .exception_breakpoint_filters
                .iter()
                .map(|f| {
                    let mut cloned = f.clone();
                    cloned.enabled = f.default_enabled;
                    cloned
                })
                .collect();
        }
        let _ = self.events.send(DebugEvent::CapabilitiesChanged {
            session_id: self.session_id.clone(),
            capabilities: Box::new(caps.clone()),
        });

        Ok(caps)
    }

    /// Executes the universal deadlock-free DAP 1.60 initialization sequence:
    ///
    /// 1. Subscribe to `initialized` event before `initialize`.
    /// 2. Send `initialize` and cache adapter [`DapCapabilities`].
    /// 3. Queue `launch` or `attach` on the wire without blocking yet.
    /// 4. Wait for the `initialized` event (racing against an early `launch`/`attach` error).
    /// 5. Sync initial source breakpoints (`setBreakpoints`) and exception filters
    ///    (`setExceptionBreakpoints`), then send `configurationDone` when supported.
    /// 6. Await the in-flight `launch`/`attach` response and transition to `Running`
    ///    (preserving `Paused` if a `stopped` event already arrived).
    ///
    /// Works identically across `vscode-js-debug` (which blocks `launch` until `configurationDone`),
    /// `debugpy` (which emits `initialized` after `launch` and waits on `configurationDone`),
    /// `lldb-dap`, `codelldb`, `dlv dap`, `java-debug`, and `MockDapServer`.
    pub async fn perform_handshake(
        &self,
        params: DapHandshakeParams<'_>,
    ) -> DcResult<DapCapabilities> {
        let mut init_rx = self.subscribe();
        let caps = self.initialize(params.adapter_id).await?;

        let epoch_before = self.state_epoch();
        let cmd = match params.request_kind {
            LaunchRequestKind::Launch => "launch",
            LaunchRequestKind::Attach => "attach",
        };
        let mut launch_handle = Some(
            self.send_request_handle(cmd, Some(params.launch_arguments))
                .await?,
        );
        let mut launch_result: Option<DcResult<DapResponse>> = None;

        // Wait for the `initialized` event while also detecting early launch/attach failures.
        let init_deadline = tokio::time::Instant::now() + self.request_timeout;
        let mut saw_initialized = false;
        while !saw_initialized {
            let remaining = init_deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            if let Some(handle) = launch_handle.as_mut() {
                tokio::select! {
                    ev = init_rx.recv() => {
                        match ev {
                            Ok(DebugEvent::Initialized { .. }) => {
                                saw_initialized = true;
                            }
                            Ok(DebugEvent::Terminated { .. })
                            | Err(broadcast::error::RecvError::Closed) => {
                                break;
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            _ => {}
                        }
                    }
                    resp = &mut handle.rx => {
                        let _ = launch_handle.take();
                        let resolved = match resp {
                            Ok(r) => r,
                            Err(_) => Err(DcError::new(
                                DcErrorCode::IoError,
                                format!("DAP transport terminated during '{cmd}'"),
                            )),
                        };
                        if let Ok(ref dap_resp) = resolved
                            && !dap_resp.success
                        {
                            let detail = dap_resp
                                .message
                                .clone()
                                .unwrap_or_else(|| format!("DAP command '{cmd}' failed"));
                            return Err(DcError::new(DcErrorCode::Internal, detail));
                        }
                        if let Err(err) = resolved {
                            return Err(err);
                        }
                        launch_result = Some(resolved);
                        // Some adapters reply to launch/attach immediately and emit `initialized`
                        // right afterwards; wait briefly for it before configuring breakpoints.
                        let grace = tokio::time::Instant::now() + Duration::from_millis(120);
                        while tokio::time::Instant::now() < grace {
                            if let Ok(Ok(DebugEvent::Initialized { .. })) =
                                tokio::time::timeout(Duration::from_millis(25), init_rx.recv()).await
                            {
                                break;
                            }
                        }
                        break;
                    }
                    _ = tokio::time::sleep(remaining) => {
                        break;
                    }
                }
            } else {
                break;
            }
        }

        // Configuration phase: sync enabled breakpoints & exception filters, then configurationDone.
        for (file, list) in params.breakpoints_by_file {
            let enabled: Vec<BreakpointSpec> =
                list.iter().filter(|bp| bp.enabled).cloned().collect();
            if !enabled.is_empty() {
                let _ = self.set_breakpoints(file, &enabled).await;
            }
        }

        let effective_filters: Vec<String> = if caps.exception_breakpoint_filters.is_empty() {
            params.exception_filters.to_vec()
        } else {
            params
                .exception_filters
                .iter()
                .filter(|flt| {
                    caps.exception_breakpoint_filters
                        .iter()
                        .any(|cap_flt| cap_flt.filter == **flt)
                })
                .cloned()
                .collect()
        };
        if !effective_filters.is_empty() || !caps.exception_breakpoint_filters.is_empty() {
            let _ = self.set_exception_breakpoints(&effective_filters).await;
        }

        if caps.supports_configuration_done_request {
            self.configuration_done().await?;
        }

        // Now await the in-flight launch/attach response if not already resolved.
        let final_resp = if let Some(handle) = launch_handle {
            handle.wait(self.request_timeout).await?
        } else if let Some(res) = launch_result {
            res?
        } else {
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!("Missing DAP response for '{cmd}'"),
            ));
        };

        if !final_resp.success {
            let detail = final_resp
                .message
                .unwrap_or_else(|| format!("DAP command '{cmd}' failed"));
            return Err(DcError::new(DcErrorCode::Internal, detail));
        }

        self.set_state_if_epoch(epoch_before, DebugSessionState::Running, None);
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
        {
            let mut rt = self
                .runtime
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for item in &mut rt.exception_filters {
                item.enabled = filters.iter().any(|f| f == &item.filter);
            }
        }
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
            memory_reference: body
                .as_ref()
                .and_then(|v| v.get("memoryReference"))
                .and_then(Value::as_str)
                .map(str::to_owned),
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

    /// Requests a live debuggee restart via DAP `restart`.
    pub async fn restart(&self, arguments: Option<Value>) -> DcResult<()> {
        let epoch_before = self.state_epoch();
        let _ = self
            .send_checked_request("restart", arguments.or_else(|| Some(json!({}))))
            .await?;
        self.set_state_if_epoch(epoch_before, DebugSessionState::Running, None);
        Ok(())
    }

    /// Disassembles instructions starting at `memory_reference` via DAP `disassemble`.
    pub async fn disassemble(
        &self,
        memory_reference: &str,
        offset: i64,
        instruction_offset: i64,
        instruction_count: u32,
        resolve_symbols: bool,
    ) -> DcResult<Vec<DisassemblyInstruction>> {
        let args = json!({
            "memoryReference": memory_reference,
            "offset": offset,
            "instructionOffset": instruction_offset,
            "instructionCount": instruction_count.max(1),
            "resolveSymbols": resolve_symbols,
        });
        let body = self.send_checked_request("disassemble", Some(args)).await?;
        let items = body
            .as_ref()
            .and_then(|v| v.get("instructions"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        Ok(items
            .iter()
            .filter_map(|item| {
                let address = item.get("address").and_then(Value::as_str)?.to_owned();
                let instruction = item
                    .get("instruction")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let opcodes = item
                    .get("instructionBytes")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let symbol = item
                    .get("symbol")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let source_file = item
                    .get("location")
                    .and_then(|l| l.get("path").or_else(|| l.get("name")))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let line = item.get("line").and_then(Value::as_u64).map(|n| n as u32);
                Some(DisassemblyInstruction {
                    address,
                    opcodes,
                    instruction,
                    symbol,
                    source_file,
                    line,
                })
            })
            .collect())
    }

    /// Reads raw memory via DAP `readMemory` and formats a [`HexMemorySnapshot`] alongside raw bytes.
    pub async fn read_memory(
        &self,
        memory_reference: &str,
        offset: i64,
        count: usize,
        prev_bytes: Option<&[u8]>,
    ) -> DcResult<(HexMemorySnapshot, Vec<u8>)> {
        let args = json!({
            "memoryReference": memory_reference,
            "offset": offset,
            "count": count.max(1),
        });
        let body = self.send_checked_request("readMemory", Some(args)).await?;
        let address_str = body
            .as_ref()
            .and_then(|v| v.get("address"))
            .and_then(Value::as_str)
            .unwrap_or(memory_reference)
            .to_owned();
        let data_b64 = body
            .as_ref()
            .and_then(|v| v.get("data"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let raw_bytes = decode_base64_standard(data_b64)?;
        let base_address = parse_hex_or_dec_address(&address_str);
        let bytes_per_row = 16;
        let rows = build_hex_memory_rows(base_address, &raw_bytes, prev_bytes, bytes_per_row);
        let snapshot = HexMemorySnapshot {
            memory_reference: address_str,
            base_address,
            bytes_per_row,
            total_bytes: raw_bytes.len(),
            rows,
        };
        Ok((snapshot, raw_bytes))
    }

    /// Writes raw bytes to target memory via DAP `writeMemory`, returning bytes written.
    pub async fn write_memory(
        &self,
        memory_reference: &str,
        offset: i64,
        data: &[u8],
        allow_partial: bool,
    ) -> DcResult<usize> {
        let args = json!({
            "memoryReference": memory_reference,
            "offset": offset,
            "allowPartial": allow_partial,
            "data": encode_base64_standard(data),
        });
        let body = self.send_checked_request("writeMemory", Some(args)).await?;
        let written = body
            .as_ref()
            .and_then(|v| v.get("bytesWritten"))
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(data.len());
        Ok(written)
    }

    /// Syncs function breakpoints via DAP `setFunctionBreakpoints`.
    pub async fn set_function_breakpoints(
        &self,
        breakpoints: &[FunctionBreakpoint],
    ) -> DcResult<Vec<FunctionBreakpoint>> {
        let wire_bps: Vec<Value> = breakpoints
            .iter()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("name".to_owned(), json!(bp.name));
                if let Some(ref cond) = bp.condition {
                    obj.insert("condition".to_owned(), json!(cond));
                }
                if let Some(ref hit) = bp.hit_condition {
                    obj.insert("hitCondition".to_owned(), json!(hit));
                }
                Value::Object(obj)
            })
            .collect();
        let body = self
            .send_checked_request(
                "setFunctionBreakpoints",
                Some(json!({ "breakpoints": wire_bps })),
            )
            .await?;
        let results = body
            .as_ref()
            .and_then(|v| v.get("breakpoints"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut merged = Vec::with_capacity(breakpoints.len());
        let mut enabled_idx = 0usize;
        for bp in breakpoints {
            let mut next = bp.clone();
            if bp.enabled {
                if let Some(wire) = results.get(enabled_idx) {
                    next.verified = wire
                        .get("verified")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
                enabled_idx += 1;
            } else {
                next.verified = false;
            }
            merged.push(next);
        }
        Ok(merged)
    }

    /// Queries DAP `dataBreakpointInfo` for a variable or expression to obtain a watchpoint `dataId`.
    pub async fn data_breakpoint_info(
        &self,
        variables_reference: Option<u64>,
        name: &str,
        frame_id: Option<u64>,
    ) -> DcResult<DataBreakpointInfoResponse> {
        let mut args = serde_json::Map::new();
        if let Some(vref) = variables_reference {
            args.insert("variablesReference".to_owned(), json!(vref));
        }
        args.insert("name".to_owned(), json!(name));
        if let Some(fid) = frame_id {
            args.insert("frameId".to_owned(), json!(fid));
        }
        let body = self
            .send_checked_request("dataBreakpointInfo", Some(Value::Object(args)))
            .await?
            .unwrap_or(Value::Null);
        let data_id = body
            .get("dataId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let description = body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let access_types = body
            .get("accessTypes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|s| match s {
                        "read" => Some(DataBreakpointAccess::Read),
                        "write" => Some(DataBreakpointAccess::Write),
                        "readWrite" => Some(DataBreakpointAccess::ReadWrite),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let can_persist = body
            .get("canPersist")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(DataBreakpointInfoResponse {
            data_id,
            description,
            access_types,
            can_persist,
        })
    }

    /// Syncs data breakpoints (watchpoints) via DAP `setDataBreakpoints`.
    pub async fn set_data_breakpoints(
        &self,
        breakpoints: &[DataBreakpoint],
    ) -> DcResult<Vec<DataBreakpoint>> {
        let wire_bps: Vec<Value> = breakpoints
            .iter()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("dataId".to_owned(), json!(bp.data_id));
                obj.insert(
                    "accessType".to_owned(),
                    json!(bp.access_type.dap_wire_value()),
                );
                if let Some(ref cond) = bp.condition {
                    obj.insert("condition".to_owned(), json!(cond));
                }
                if let Some(ref hit) = bp.hit_condition {
                    obj.insert("hitCondition".to_owned(), json!(hit));
                }
                Value::Object(obj)
            })
            .collect();
        let body = self
            .send_checked_request(
                "setDataBreakpoints",
                Some(json!({ "breakpoints": wire_bps })),
            )
            .await?;
        let results = body
            .as_ref()
            .and_then(|v| v.get("breakpoints"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut merged = Vec::with_capacity(breakpoints.len());
        let mut enabled_idx = 0usize;
        for bp in breakpoints {
            let mut next = bp.clone();
            if bp.enabled {
                if let Some(wire) = results.get(enabled_idx) {
                    next.verified = wire
                        .get("verified")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
                enabled_idx += 1;
            } else {
                next.verified = false;
            }
            merged.push(next);
        }
        Ok(merged)
    }

    /// Queries callable targets on the active line via DAP `stepInTargets`.
    pub async fn step_in_targets(&self, frame_id: u64) -> DcResult<Vec<StepInTarget>> {
        let body = self
            .send_checked_request("stepInTargets", Some(json!({ "frameId": frame_id })))
            .await?;
        let targets = body
            .as_ref()
            .and_then(|v| v.get("targets"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(targets
            .iter()
            .filter_map(|t| {
                Some(StepInTarget {
                    id: t.get("id").and_then(Value::as_u64)?,
                    label: t.get("label").and_then(Value::as_str)?.to_owned(),
                    line: t.get("line").and_then(Value::as_u64).map(|n| n as u32),
                    column: t.get("column").and_then(Value::as_u64).map(|n| n as u32),
                })
            })
            .collect())
    }

    /// Queries valid jump locations via DAP `gotoTargets`.
    pub async fn goto_targets(
        &self,
        source_path: &str,
        line: u32,
        column: Option<u32>,
    ) -> DcResult<Vec<GotoTarget>> {
        let mut args = serde_json::Map::new();
        args.insert("source".to_owned(), json!({ "path": source_path }));
        args.insert("line".to_owned(), json!(line));
        if let Some(col) = column {
            args.insert("column".to_owned(), json!(col));
        }
        let body = self
            .send_checked_request("gotoTargets", Some(Value::Object(args)))
            .await?;
        let targets = body
            .as_ref()
            .and_then(|v| v.get("targets"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(targets
            .iter()
            .filter_map(|t| {
                Some(GotoTarget {
                    id: t.get("id").and_then(Value::as_u64)?,
                    label: t.get("label").and_then(Value::as_str)?.to_owned(),
                    line: t.get("line").and_then(Value::as_u64)? as u32,
                    column: t.get("column").and_then(Value::as_u64).map(|n| n as u32),
                    instruction_pointer_reference: t
                        .get("instructionPointerReference")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                })
            })
            .collect())
    }

    /// Jumps execution to `target_id` on `thread_id` via DAP `goto`.
    pub async fn goto(&self, thread_id: u64, target_id: u64) -> DcResult<()> {
        let _ = self
            .send_checked_request(
                "goto",
                Some(json!({ "threadId": thread_id, "targetId": target_id })),
            )
            .await?;
        Ok(())
    }

    /// Queries all currently loaded sources via DAP `loadedSources`.
    pub async fn loaded_sources(&self) -> DcResult<Vec<LoadedSourceInfo>> {
        let body = self
            .send_checked_request("loadedSources", Some(json!({})))
            .await?;
        let sources = body
            .as_ref()
            .and_then(|v| v.get("sources"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(sources
            .iter()
            .filter_map(|s| {
                let path = s.get("path").and_then(Value::as_str).map(str::to_owned);
                let name = s
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| path.clone())?;
                Some(LoadedSourceInfo {
                    name,
                    path,
                    source_reference: s.get("sourceReference").and_then(Value::as_u64),
                    origin: s.get("origin").and_then(Value::as_str).map(str::to_owned),
                })
            })
            .collect())
    }

    /// Returns a snapshot of previously captured variable display values for inline-diff detection.
    pub fn previous_variables_map(&self) -> BTreeMap<String, String> {
        let rt = self
            .runtime
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        rt.previous_vars.clone()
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

struct DispatchContext<'a> {
    session_id: &'a str,
    pending: &'a PendingMap,
    runtime: &'a Arc<RwLock<SessionRuntimeState>>,
    events: &'a broadcast::Sender<DebugEvent>,
    write_tx: &'a mpsc::UnboundedSender<Vec<u8>>,
    next_seq: &'a Arc<AtomicU64>,
    reverse_hooks: &'a ReverseRequestHooks,
}

async fn dispatch_incoming_message(ctx: &DispatchContext<'_>, msg: DapMessage) {
    match msg {
        DapMessage::Response(response) => {
            let sender = {
                let mut map = ctx.pending.lock().await;
                map.remove(&response.request_seq)
            };
            if let Some(tx) = sender {
                let _ = tx.send(Ok(response));
            }
        }
        DapMessage::Event(event_msg) => {
            handle_dap_event(ctx.session_id, &event_msg, ctx.runtime, ctx.events);
        }
        DapMessage::Request(reverse_req) => {
            handle_reverse_request(
                ctx.session_id,
                reverse_req,
                ctx.write_tx,
                ctx.next_seq,
                ctx.events,
                ctx.reverse_hooks,
            );
        }
    }
}

fn handle_reverse_request(
    session_id: &str,
    req: DapRequest,
    write_tx: &mpsc::UnboundedSender<Vec<u8>>,
    next_seq: &Arc<AtomicU64>,
    events: &broadcast::Sender<DebugEvent>,
    reverse_hooks: &ReverseRequestHooks,
) {
    let sid = session_id.to_owned();
    let tx = write_tx.clone();
    let seq_gen = Arc::clone(next_seq);
    let ev_tx = events.clone();

    match req.command.as_str() {
        "runInTerminal" => {
            let hook = reverse_hooks.run_in_terminal.clone();
            tokio::spawn(async move {
                let seq = seq_gen.fetch_add(1, Ordering::Relaxed);
                let reply = handle_run_in_terminal_async(&sid, seq, &req, &ev_tx, hook).await;
                if let Ok(framed) = encode_dap_message(&reply) {
                    let _ = tx.send(framed);
                }
            });
        }
        "startDebugging" => {
            let hook = reverse_hooks.start_debugging.clone();
            tokio::spawn(async move {
                let seq = seq_gen.fetch_add(1, Ordering::Relaxed);
                let reply = handle_start_debugging_async(&sid, seq, &req, &ev_tx, hook).await;
                if let Ok(framed) = encode_dap_message(&reply) {
                    let _ = tx.send(framed);
                }
            });
        }
        _ => {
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
    }
}

async fn handle_start_debugging_async(
    session_id: &str,
    reply_seq: u64,
    req: &DapRequest,
    events: &broadcast::Sender<DebugEvent>,
    hook: Option<mpsc::UnboundedSender<StartDebuggingRequest>>,
) -> DapMessage {
    let request_kind = match req
        .arguments
        .as_ref()
        .and_then(|v| v.get("request"))
        .and_then(Value::as_str)
    {
        Some("attach") => LaunchRequestKind::Attach,
        _ => LaunchRequestKind::Launch,
    };
    let configuration = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("configuration"))
        .cloned()
        .unwrap_or_else(|| json!({}));

    let Some(sender) = hook else {
        let child_name = configuration
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("child target");
        let _ = events.send(DebugEvent::Output {
            session_id: session_id.to_owned(),
            category: OutputCategory::Console,
            output: format!("[DAP] Accepted child debug target request: {child_name}\n"),
            source: None,
            line: None,
        });
        return DapMessage::response_ok(reply_seq, req.seq, "startDebugging", None);
    };

    let (reply_tx, reply_rx) = oneshot::channel();
    if sender
        .send(StartDebuggingRequest {
            parent_session_id: session_id.to_owned(),
            request_kind,
            configuration,
            reply_tx,
        })
        .is_err()
    {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "startDebugging",
            "session manager unavailable to start child debug session",
        );
    }

    match tokio::time::timeout(Duration::from_secs(15), reply_rx).await {
        Ok(Ok(Ok(()))) => DapMessage::response_ok(reply_seq, req.seq, "startDebugging", None),
        Ok(Ok(Err(err))) => DapMessage::response_err(reply_seq, req.seq, "startDebugging", err),
        Ok(Err(_)) => DapMessage::response_err(
            reply_seq,
            req.seq,
            "startDebugging",
            "child debug session starter dropped response channel",
        ),
        Err(_) => DapMessage::response_err(
            reply_seq,
            req.seq,
            "startDebugging",
            "timed out starting child debug session",
        ),
    }
}

async fn handle_run_in_terminal_async(
    session_id: &str,
    reply_seq: u64,
    req: &DapRequest,
    events: &broadcast::Sender<DebugEvent>,
    hook: Option<mpsc::UnboundedSender<RunInTerminalRequest>>,
) -> DapMessage {
    let Some(args_arr) = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("args"))
        .and_then(Value::as_array)
    else {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            "runInTerminal reverse request missing 'args' array",
        );
    };
    let argv: Vec<String> = args_arr
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if argv.is_empty() {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            "runInTerminal reverse request 'args' array is empty",
        );
    }

    let kind = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("kind"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let title = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("title"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let cwd = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("cwd"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned);
    let args_can_be_interpreted_by_shell = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("argsCanBeInterpretedByShell"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut env = BTreeMap::new();
    if let Some(env_map) = req
        .arguments
        .as_ref()
        .and_then(|v| v.get("env"))
        .and_then(Value::as_object)
    {
        for (k, v) in env_map {
            if let Some(val_str) = v.as_str() {
                env.insert(k.clone(), Some(val_str.to_owned()));
            } else if v.is_null() {
                env.insert(k.clone(), None);
            }
        }
    }

    if let Some(sender) = hook {
        let (reply_tx, reply_rx) = oneshot::channel();
        let command_display = argv.join(" ");
        if sender
            .send(RunInTerminalRequest {
                session_id: session_id.to_owned(),
                kind,
                title: title.clone(),
                cwd: cwd.clone(),
                args: argv,
                env,
                args_can_be_interpreted_by_shell,
                reply_tx,
            })
            .is_err()
        {
            return DapMessage::response_err(
                reply_seq,
                req.seq,
                "runInTerminal",
                "integrated terminal runner unavailable",
            );
        }

        return match tokio::time::timeout(Duration::from_secs(15), reply_rx).await {
            Ok(Ok(Ok(resp))) => {
                let mut body = serde_json::Map::new();
                if let Some(pid) = resp.process_id
                    && pid <= i32::MAX as u32
                {
                    body.insert("processId".to_owned(), json!(pid));
                }
                if let Some(shell_pid) = resp.shell_process_id
                    && shell_pid <= i32::MAX as u32
                {
                    body.insert("shellProcessId".to_owned(), json!(shell_pid));
                }
                if let Some(term_id) = resp.terminal_session_id {
                    let _ = events.send(DebugEvent::RunInTerminal {
                        session_id: session_id.to_owned(),
                        terminal_session_id: term_id,
                        title,
                        command: command_display,
                        cwd,
                        pid: resp.process_id.or(resp.shell_process_id),
                    });
                }
                DapMessage::response_ok(
                    reply_seq,
                    req.seq,
                    "runInTerminal",
                    Some(Value::Object(body)),
                )
            }
            Ok(Ok(Err(err))) => DapMessage::response_err(reply_seq, req.seq, "runInTerminal", err),
            Ok(Err(_)) => DapMessage::response_err(
                reply_seq,
                req.seq,
                "runInTerminal",
                "integrated terminal runner dropped response channel",
            ),
            Err(_) => DapMessage::response_err(
                reply_seq,
                req.seq,
                "runInTerminal",
                "timed out spawning command in integrated terminal",
            ),
        };
    }

    // Fallback for standalone unit tests without a registered TerminalRunner.
    let Some((program, rest)) = argv.split_first() else {
        return DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            "runInTerminal reverse request 'args' array is empty",
        );
    };
    let mut cmd = std::process::Command::new(program);
    cmd.args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(ref dir) = cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in &env {
        match v {
            Some(val_str) => {
                cmd.env(k, val_str);
            }
            None => {
                cmd.env_remove(k);
            }
        }
    }
    match cmd.spawn() {
        Ok(child) => {
            let pid = child.id();
            let _ = events.send(DebugEvent::Output {
                session_id: session_id.to_owned(),
                category: OutputCategory::Console,
                output: format!(
                    "[DAP runInTerminal] Spawned '{}' (pid={pid})\n",
                    argv.join(" ")
                ),
                source: None,
                line: None,
            });
            DapMessage::response_ok(
                reply_seq,
                req.seq,
                "runInTerminal",
                Some(json!({ "processId": pid })),
            )
        }
        Err(err) => DapMessage::response_err(
            reply_seq,
            req.seq,
            "runInTerminal",
            format!("failed to spawn runInTerminal command '{program}': {err}"),
        ),
    }
}

fn parse_hex_or_dec_address(raw: &str) -> u64 {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        trimmed.parse::<u64>().unwrap_or(0)
    }
}

fn encode_base64_standard(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_base64_standard(input: &str) -> DcResult<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "invalid base64 memory payload length",
        ));
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0])
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "invalid base64 character"))?;
        let b = val(chunk[1])
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "invalid base64 character"))?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "invalid base64 character")
            })?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| {
                    DcError::new(DcErrorCode::InvalidInput, "invalid base64 character")
                })?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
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

    let instruction_pointer_reference = item
        .get("instructionPointerReference")
        .and_then(Value::as_str)
        .map(str::to_owned);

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
        instruction_pointer_reference,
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

    let memory_reference = item
        .get("memoryReference")
        .and_then(Value::as_str)
        .map(str::to_owned);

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
        memory_reference,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockDapSession;
    use crate::protocol::encode_dap_bytes;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn speaks_strict_dap_wire_protocol_and_handles_reverse_requests() {
        let (client_io, mut server_io) = tokio::io::duplex(16 * 1024);
        let (client_r, client_w) = tokio::io::split(client_io);

        let server_task = tokio::spawn(async move {
            let mut reader = BufReader::new(&mut server_io);
            let req = read_dap_message(&mut reader)
                .await
                .expect("read initialize")
                .expect("request");
            let req_seq = match req {
                DapMessage::Request(r) => {
                    assert_eq!(r.command, "initialize");
                    let args = r.arguments.expect("initialize args");
                    assert_eq!(
                        args.get("supportsRunInTerminalRequest")
                            .and_then(Value::as_bool),
                        Some(true)
                    );
                    assert_eq!(
                        args.get("supportsMemoryReferences")
                            .and_then(Value::as_bool),
                        Some(true)
                    );
                    r.seq
                }
                other => panic!("expected initialize request, got {other:?}"),
            };

            // Send an authentic raw wire JSON response using DAP-spec `"request_seq"` (NOT camelCase).
            let raw_resp = format!(
                r#"{{"seq":1,"type":"response","request_seq":{req_seq},"success":true,"command":"initialize","body":{{"supportsConfigurationDoneRequest":true,"supportsDisassembleRequest":true,"supportsReadMemoryRequest":true}}}}"#
            );
            let framed = encode_dap_bytes(raw_resp.as_bytes());
            reader
                .get_mut()
                .write_all(&framed)
                .await
                .expect("write init resp");
            reader.get_mut().flush().await.expect("flush init resp");

            // Send a reverse `startDebugging` request from adapter -> client and verify `"request_seq"` in reply.
            let rev = r#"{"seq":2,"type":"request","command":"startDebugging","arguments":{"request":"launch","configuration":{"name":"Child Node"}}}"#;
            reader
                .get_mut()
                .write_all(&encode_dap_bytes(rev.as_bytes()))
                .await
                .expect("write reverse req");
            reader.get_mut().flush().await.expect("flush reverse req");

            // Read raw bytes of reverse-request reply to confirm exact wire format `"request_seq":2`.
            let mut header_line = String::new();
            reader
                .read_line(&mut header_line)
                .await
                .expect("read header");
            let content_len: usize = header_line
                .trim()
                .strip_prefix("Content-Length:")
                .expect("content-length")
                .trim()
                .parse()
                .expect("len");
            let mut sep = String::new();
            reader.read_line(&mut sep).await.expect("read sep");
            let mut body_bytes = vec![0u8; content_len];
            reader.read_exact(&mut body_bytes).await.expect("read body");
            let reply_json = String::from_utf8(body_bytes).expect("utf8");
            assert!(
                reply_json.contains("\"request_seq\":2"),
                "reverse reply must use snake_case request_seq: {reply_json}"
            );
            assert!(reply_json.contains("\"success\":true"));
        });

        let client = DapClient::from_io(
            "strict-1",
            "Strict",
            DebugAdapterKind::CodeLldb,
            client_r,
            client_w,
        );
        let caps = client.initialize("codelldb").await.expect("initialize");
        assert!(caps.supports_disassemble_request);
        assert!(caps.supports_read_memory_request);

        server_task
            .await
            .expect("server verified strict wire format");
        client.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn executes_full_advanced_dap_commands_against_mock_adapter() {
        let session = MockDapSession::spawn("adv-1");
        let client = session.client();
        let caps = client.initialize("mock").await.expect("initialize");
        assert!(caps.supports_disassemble_request);
        assert!(caps.supports_read_memory_request);
        assert!(caps.supports_data_breakpoints);
        assert!(caps.supports_loaded_sources_request);

        let insns = client
            .disassemble("0x100003f40", 0, 0, 4, true)
            .await
            .expect("disassemble");
        assert!(!insns.is_empty());

        let (mem, raw) = client
            .read_memory("0x00007ff600104000", 0, 16, None)
            .await
            .expect("read_memory");
        assert_eq!(mem.total_bytes, raw.len());
        assert!(!mem.rows.is_empty());

        let written = client
            .write_memory("0x00007ff600104000", 0, b"TEST", false)
            .await
            .expect("write_memory");
        assert!(written >= 3);

        let fbps = client
            .set_function_breakpoints(&[FunctionBreakpoint {
                id: "f1".into(),
                name: "calculateTotal".into(),
                condition: None,
                hit_condition: None,
                enabled: true,
                verified: false,
            }])
            .await
            .expect("set_function_breakpoints");
        assert_eq!(fbps.len(), 1);
        assert!(fbps[0].verified);

        let info = client
            .data_breakpoint_info(Some(101), "total", Some(1))
            .await
            .expect("data_breakpoint_info");
        assert_eq!(info.data_id.as_deref(), Some("mem:total"));

        let dbps = client
            .set_data_breakpoints(&[DataBreakpoint {
                id: "d1".into(),
                data_id: "mem:total".into(),
                label: "total".into(),
                access_type: DataBreakpointAccess::Write,
                condition: None,
                hit_condition: None,
                enabled: true,
                verified: false,
            }])
            .await
            .expect("set_data_breakpoints");
        assert!(dbps[0].verified);

        let step_targets = client.step_in_targets(1).await.expect("step_in_targets");
        assert!(!step_targets.is_empty());

        let goto_targets = client
            .goto_targets("/workspace/src/checkout.ts", 8, None)
            .await
            .expect("goto_targets");
        assert!(!goto_targets.is_empty());
        client.goto(1, goto_targets[0].id).await.expect("goto");

        let sources = client.loaded_sources().await.expect("loaded_sources");
        assert!(!sources.is_empty());

        client.restart(None).await.expect("restart");
        client.shutdown().await.expect("shutdown");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_adapter_stderr_into_output_events() {
        let client = DapClient::spawn_stdio(
            "stderr-1",
            "Stderr Test",
            DebugAdapterKind::LldbDap,
            Path::new("/bin/sh"),
            &[
                "-c".to_owned(),
                "echo 'adapter diag error' >&2; sleep 0.05".to_owned(),
            ],
            None,
            &BTreeMap::new(),
        )
        .expect("spawn sh");

        let mut rx = client.subscribe();
        let mut saw_stderr = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
                && let DebugEvent::Output {
                    category: OutputCategory::Stderr,
                    output,
                    ..
                } = ev
                && output.contains("adapter diag error")
            {
                saw_stderr = true;
                break;
            }
        }
        assert!(
            saw_stderr,
            "expected adapter stderr to be emitted as Output event"
        );
        client.shutdown().await.expect("shutdown");
    }
}
