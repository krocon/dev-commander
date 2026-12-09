use super::*;

impl DapClient {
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
}
