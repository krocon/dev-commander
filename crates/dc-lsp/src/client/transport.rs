use super::*;

impl LspClient {
    /// Creates an [`LspClient`] attached to any async `reader`/`writer` transport.
    pub fn from_io<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_ropes(
            kind,
            name,
            reader,
            writer,
            workspace_root,
            binary_path,
            restart_count,
            true,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Creates an [`LspClient`] with explicit Workspace Trust enforcement.
    #[allow(clippy::too_many_arguments)]
    pub fn from_io_with_trust<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
        workspace_trusted: bool,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_ropes(
            kind,
            name,
            reader,
            writer,
            workspace_root,
            binary_path,
            restart_count,
            workspace_trusted,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Creates an [`LspClient`] wired to a shared [`DocumentRopeStore`] for Rope-backed coordinate conversion.
    #[allow(clippy::too_many_arguments)]
    pub fn from_io_with_ropes<R, W>(
        kind: LspServerKind,
        name: impl Into<String>,
        reader: R,
        mut writer: W,
        workspace_root: Option<String>,
        binary_path: Option<String>,
        restart_count: u32,
        workspace_trusted: bool,
        ropes: Arc<DocumentRopeStore>,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let pending: PendingMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let pending_apply_edits: PendingApplyEditMap = Arc::new(AsyncMutex::new(HashMap::new()));
        let next_apply_edit_id = Arc::new(AtomicU64::new(1));
        let diagnostics = Arc::new(RwLock::new(BTreeMap::new()));
        let diagnostic_result_ids = Arc::new(RwLock::new(HashMap::new()));
        let semantic_cache = Arc::new(RwLock::new(HashMap::new()));
        let opened_docs = Arc::new(RwLock::new(HashMap::new()));
        let active_progress = Arc::new(RwLock::new(BTreeMap::new()));
        let position_encoding = Arc::new(RwLock::new(PositionEncoding::Utf16));
        let initial_status = LspServerStatus {
            kind,
            server_id: None,
            name: name.into(),
            version: None,
            state: LspServerState::Starting,
            binary_path,
            workspace_root,
            position_encoding: PositionEncoding::Utf16,
            progress: None,
            message: Some("Starting language server...".to_owned()),
            restart_count,
        };
        let status = Arc::new(RwLock::new(initial_status));
        let semantic_legend = Arc::new(RwLock::new(None));
        let capabilities_summary = Arc::new(RwLock::new(LspServerCapabilitiesSummary::default()));
        let active_completion_requests = Arc::new(AsyncMutex::new(HashMap::new()));
        let logs = Arc::new(RwLock::new(VecDeque::with_capacity(MAX_RECENT_LOGS)));
        let python_path = Arc::new(RwLock::new(None::<String>));
        let shutting_down = Arc::new(AtomicBool::new(false));

        // Writer pump: serializes framed messages sequentially without holding locks across .await.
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

        // Reader pump: dispatches responses, diagnostics, $/progress, and server-initiated requests.
        let reader_ctx = ReaderContext {
            kind,
            workspace_trusted,
            ropes: Arc::clone(&ropes),
            position_encoding: Arc::clone(&position_encoding),
            pending: Arc::clone(&pending),
            pending_apply_edits: Arc::clone(&pending_apply_edits),
            next_apply_edit_id,
            diagnostics: Arc::clone(&diagnostics),
            active_progress: Arc::clone(&active_progress),
            status: Arc::clone(&status),
            logs: Arc::clone(&logs),
            python_path: Arc::clone(&python_path),
            events: events.clone(),
            write_tx: write_tx.clone(),
        };

        let reader_handle = tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            loop {
                match read_rpc_message(&mut buf_reader).await {
                    Ok(Some(msg)) => {
                        dispatch_incoming_message(&reader_ctx, msg).await;
                    }
                    Ok(None) => {
                        mark_transport_closed(
                            &reader_ctx.pending,
                            &reader_ctx.status,
                            &reader_ctx.events,
                        )
                        .await;
                        break;
                    }
                    Err(err) => {
                        mark_transport_error(
                            &err.message,
                            &reader_ctx.pending,
                            &reader_ctx.status,
                            &reader_ctx.events,
                        )
                        .await;
                        break;
                    }
                }
            }
        });

        Self {
            kind,
            workspace_trusted,
            ropes,
            position_encoding,
            next_id: AtomicU64::new(1),
            write_tx,
            pending,
            pending_apply_edits,
            diagnostics,
            diagnostic_result_ids,
            semantic_cache,
            opened_docs,
            active_progress,
            status,
            semantic_legend,
            capabilities_summary,
            active_completion_requests,
            logs,
            python_path,
            java_bundles: Arc::new(RwLock::new(Vec::new())),
            initialization_options: Arc::new(RwLock::new(None)),
            shutting_down,
            events,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            child: AsyncMutex::new(None),
            tasks: AsyncMutex::new(vec![writer_handle, reader_handle]),
        }
    }

    /// Spawns a discovered language server child process wired via stdio pipes (capturing stderr).
    pub fn spawn(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
    ) -> DcResult<Self> {
        Self::spawn_with_ropes(
            server,
            workspace_root,
            restart_count,
            true,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Spawns a discovered language server child process with explicit Workspace Trust status.
    pub fn spawn_with_trust(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
        workspace_trusted: bool,
    ) -> DcResult<Self> {
        Self::spawn_with_ropes(
            server,
            workspace_root,
            restart_count,
            workspace_trusted,
            Arc::new(DocumentRopeStore::new()),
        )
    }

    /// Spawns a discovered language server child process connected to a shared [`DocumentRopeStore`].
    pub fn spawn_with_ropes(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
        workspace_trusted: bool,
        ropes: Arc<DocumentRopeStore>,
    ) -> DcResult<Self> {
        crate::preflight::verify_server_preflight(server, Some(workspace_root))?;
        Self::spawn_with_ropes_verified(
            server,
            workspace_root,
            restart_count,
            workspace_trusted,
            ropes,
        )
    }

    pub(super) fn spawn_with_ropes_verified(
        server: &DetectedServer,
        workspace_root: &Path,
        restart_count: u32,
        workspace_trusted: bool,
        ropes: Arc<DocumentRopeStore>,
    ) -> DcResult<Self> {
        let launch_args = crate::angular_launch::prepare_server_launch_args(
            server,
            workspace_root,
            workspace_trusted,
        );
        let mut cmd = Command::new(&server.command);
        cmd.args(&launch_args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if !server.env.is_empty() {
            cmd.envs(&server.env);
        }
        if !crate::discovery::env_has_path_key(&server.env) {
            let base_path = std::env::var_os("PATH");
            let home = crate::discovery::user_home_dir();
            let child_path = crate::discovery::build_child_path_env(
                base_path.as_deref(),
                server.command.parent(),
                home.as_deref(),
            );
            cmd.env("PATH", child_path);
        }

        if server.kind == LspServerKind::Java
            && std::env::var_os("JAVA_HOME").is_none_or(|v| v.is_empty())
        {
            let env = crate::java_env::detect_java_environment(workspace_root, workspace_trusted);
            if let Some(jdk) = env.jdk
                && jdk.supported
            {
                cmd.env("JAVA_HOME", &jdk.java_home);
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|err| DcError::from_io(err, &server.command))?;
        let stdin = child.stdin.take().ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "failed to capture stdin for language server '{}'",
                    server.name
                ),
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "failed to capture stdout for language server '{}'",
                    server.name
                ),
            )
        })?;
        let stderr = child.stderr.take();

        let client = Self::from_io_with_ropes(
            server.kind,
            server.name.clone(),
            stdout,
            stdin,
            Some(workspace_root.to_string_lossy().into_owned()),
            Some(server.command.to_string_lossy().into_owned()),
            restart_count,
            workspace_trusted,
            ropes,
        );
        client.set_server_id(server.server_id.clone());
        client.set_initialization_options(server.initialization_options.clone());

        if let Some(err_stream) = stderr {
            let log_buf = Arc::clone(&client.logs);
            let log_events = client.events.clone();
            let srv_kind = server.kind;
            let stderr_handle = tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream);
                let mut line = String::new();
                while let Ok(n) = reader.read_line(&mut line).await {
                    if n == 0 {
                        break;
                    }
                    let trimmed = line.trim_end().to_owned();
                    if !trimmed.is_empty() {
                        push_bounded_log(&log_buf, trimmed.clone());
                        let _ = log_events.send(LspEvent::LogMessage {
                            kind: srv_kind,
                            message: trimmed,
                        });
                    }
                    line.clear();
                }
            });
            if let Ok(mut guard) = client.tasks.try_lock() {
                guard.push(stderr_handle);
            }
        }

        if let Ok(mut guard) = client.child.try_lock() {
            *guard = Some(child);
        }
        Ok(client)
    }

    /// Configures the resolved Python interpreter path returned in `workspace/configuration`.
    pub fn set_python_path(&self, path: Option<String>) {
        let mut guard = match self.python_path.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = path;
    }

    /// Configures OSGi bundle JAR paths (e.g. `com.microsoft.java.debug.plugin-*.jar`) passed to
    /// Eclipse `jdtls` in `initializationOptions.bundles` when the workspace is trusted.
    pub fn set_java_bundles(&self, bundles: Vec<String>) {
        let mut guard = match self.java_bundles.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = bundles;
    }

    /// Configures the logical server identifier (from `lsp-registry.json` or custom `lsp.json`)
    /// surfaced in [`LspServerStatus::server_id`].
    pub fn set_server_id(&self, server_id: Option<String>) {
        let mut guard = match self.status.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.server_id = server_id;
    }

    /// Configures JSON `initializationOptions` from `lsp-registry.json` or `CustomLspServerSpec`
    /// to merge into the LSP `initialize` request.
    pub fn set_initialization_options(&self, options: Option<Value>) {
        let mut guard = match self.initialization_options.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = options;
    }

    /// Invokes LSP `workspace/executeCommand` on this language server.
    pub async fn execute_command(&self, command: &str, arguments: Vec<Value>) -> DcResult<Value> {
        self.send_request(
            "workspace/executeCommand",
            json!({
                "command": command,
                "arguments": arguments,
            }),
        )
        .await
    }

    /// Returns the negotiated LSP 3.17 [`PositionEncoding`] (`utf-8`, `utf-16`, or `utf-32`).
    #[must_use]
    pub fn position_encoding(&self) -> PositionEncoding {
        match self.position_encoding.read() {
            Ok(g) => *g,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    /// Returns a reference to the shared [`DocumentRopeStore`].
    #[must_use]
    pub fn ropes(&self) -> &Arc<DocumentRopeStore> {
        &self.ropes
    }

    /// Returns whether `uri` currently has an active `textDocument/didOpen` session on this server.
    #[must_use]
    pub fn is_document_open(&self, uri: &str) -> bool {
        let key = normalize_uri_key(uri);
        match self.opened_docs.read() {
            Ok(g) => g.contains_key(&key),
            Err(poisoned) => poisoned.into_inner().contains_key(&key),
        }
    }

    /// Returns recent stderr / window/logMessage lines captured from this server.
    pub fn recent_logs(&self) -> Vec<String> {
        match self.logs.read() {
            Ok(guard) => guard.iter().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().iter().cloned().collect(),
        }
    }

    /// Returns the semantic token legend advertised by the server during `initialize`.
    pub fn semantic_token_legend(&self) -> Option<LspSemanticTokenLegend> {
        match self.semantic_legend.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Returns the negotiated capabilities summary advertised by the server.
    pub fn capabilities_summary(&self) -> LspServerCapabilitiesSummary {
        match self.capabilities_summary.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Returns a new receiver for live LSP diagnostics, progress, status, and applyEdit events.
    pub fn subscribe(&self) -> broadcast::Receiver<LspEvent> {
        self.events.subscribe()
    }

    /// Returns the server kind managed by this client.
    pub const fn kind(&self) -> LspServerKind {
        self.kind
    }

    /// Returns a snapshot of the server's current lifecycle and indexing status.
    pub fn status(&self) -> LspServerStatus {
        match self.status.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Returns all currently active (in-flight) `$/progress` tokens on this server.
    pub fn active_progress(&self) -> Vec<LspProgressStatus> {
        match self.active_progress.read() {
            Ok(guard) => guard.values().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().values().cloned().collect(),
        }
    }

    /// Returns the latest diagnostics stored for a single document URI.
    pub fn diagnostics_for_uri(&self, uri: &str) -> Vec<LspDiagnostic> {
        let key = normalize_uri_key(uri);
        match self.diagnostics.read() {
            Ok(guard) => guard
                .get(&key)
                .or_else(|| guard.get(uri))
                .cloned()
                .unwrap_or_default(),
            Err(poisoned) => {
                let g = poisoned.into_inner();
                g.get(&key)
                    .or_else(|| g.get(uri))
                    .cloned()
                    .unwrap_or_default()
            }
        }
    }

    /// Returns all diagnostics currently tracked by this server across all documents.
    pub fn all_diagnostics(&self) -> Vec<LspDiagnostic> {
        let map = match self.diagnostics.read() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        map.values().flatten().cloned().collect()
    }

    /// Delivers the user's confirmation or rejection for a pending server-initiated
    /// `workspace/applyEdit` request identified by `edit_id`.
    pub async fn respond_apply_edit(
        &self,
        edit_id: &str,
        applied: bool,
        failure_reason: Option<String>,
    ) -> bool {
        let sender = {
            let mut guard = self.pending_apply_edits.lock().await;
            guard.remove(edit_id)
        };
        if let Some(tx) = sender {
            let _ = tx.send((applied, failure_reason));
            true
        } else {
            false
        }
    }

    /// Sends a raw JSON-RPC 2.0 request and awaits the correlated response.
    pub async fn send_request(&self, method: &str, params: Value) -> DcResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send_request_with_id(id, method, params).await
    }

    pub(super) async fn send_request_with_id(
        &self,
        id: u64,
        method: &str,
        params: Value,
    ) -> DcResult<Value> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let framed = encode_rpc_message(&payload)?;
        let (tx, rx) = oneshot::channel();

        {
            let mut pending = self.pending.lock().await;
            pending.insert(id, tx);
        }

        if self.write_tx.send(framed).is_err() {
            let mut pending = self.pending.lock().await;
            pending.remove(&id);
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("LSP transport closed while sending '{method}'"),
            ));
        }

        match tokio::time::timeout(self.request_timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(DcError::new(
                DcErrorCode::Cancelled,
                format!("LSP server closed before replying to '{method}'"),
            )),
            Err(_) => {
                let mut pending = self.pending.lock().await;
                pending.remove(&id);
                Err(DcError::new(
                    DcErrorCode::Cancelled,
                    format!("LSP request '{method}' timed out"),
                ))
            }
        }
    }

    /// Cancels an in-flight JSON-RPC request via LSP `$/cancelRequest`.
    pub fn cancel_request(&self, id: u64) -> DcResult<()> {
        if let Ok(mut pending) = self.pending.try_lock()
            && let Some(tx) = pending.remove(&id)
        {
            let _ = tx.send(Err(DcError::new(
                DcErrorCode::Cancelled,
                format!("LSP request {id} cancelled"),
            )));
        }
        self.send_notification("$/cancelRequest", json!({ "id": id }))
    }

    /// Sends a JSON-RPC 2.0 notification (no response expected).
    pub fn send_notification(&self, method: &str, params: Value) -> DcResult<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let framed = encode_rpc_message(&payload)?;
        self.write_tx.send(framed).map_err(|_| {
            DcError::new(
                DcErrorCode::IoError,
                format!("LSP transport closed while sending notification '{method}'"),
            )
        })
    }
}
