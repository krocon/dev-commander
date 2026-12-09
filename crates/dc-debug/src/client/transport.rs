use super::*;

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

    pub(super) async fn send_checked_request(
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
}

impl DapClient {
    pub(super) fn state_epoch(&self) -> u64 {
        let rt = self
            .runtime
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        rt.state_epoch
    }

    pub(super) fn set_state(&self, state: DebugSessionState, message: Option<String>) {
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

    pub(super) fn set_state_if_epoch(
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
