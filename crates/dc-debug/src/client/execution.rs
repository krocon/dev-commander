use super::*;

impl DapClient {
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
}
