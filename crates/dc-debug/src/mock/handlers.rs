use super::{MockDapServer, MockVarEntry, RegisteredBreakpoint};
use crate::protocol::{DapMessage, DapRequest};
use serde_json::{Value, json};

impl MockDapServer {
    pub(super) fn handle_initialize(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let body = json!({
            "supportsConfigurationDoneRequest": true,
            "supportsFunctionBreakpoints": true,
            "supportsConditionalBreakpoints": true,
            "supportsHitConditionalBreakpoints": true,
            "supportsEvaluateForHovers": true,
            "supportsSetVariable": true,
            "supportsLogPoints": true,
            "supportsTerminateRequest": true,
            "supportsRestartRequest": true,
            "supportsExceptionOptions": true,
            "supportsDisassembleRequest": true,
            "supportsReadMemoryRequest": true,
            "supportsWriteMemoryRequest": true,
            "supportsDataBreakpoints": true,
            "supportsStepInTargetsRequest": true,
            "supportsGotoTargetsRequest": true,
            "supportsLoadedSourcesRequest": true,
            "exceptionBreakpointFilters": [
                {
                    "filter": "uncaught",
                    "label": "Uncaught Exceptions",
                    "default": true
                },
                {
                    "filter": "all",
                    "label": "All Exceptions",
                    "default": false
                }
            ]
        });

        vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "initialize", Some(body)),
            DapMessage::event(self.next_seq(), "initialized", None),
        ]
    }

    pub(super) fn handle_launch_or_attach(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        if let Some(program) = args
            .and_then(|v| v.get("program"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            self.program_path = program.to_owned();
        }
        self.stop_on_entry = args
            .and_then(|v| v.get("stopOnEntry"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.current_step = 0;
        self.started = false;
        self.terminated = false;

        vec![
            DapMessage::response_ok(self.next_seq(), req.seq, req.command.clone(), None),
            DapMessage::event(
                self.next_seq(),
                "thread",
                Some(json!({ "reason": "started", "threadId": 1 })),
            ),
        ]
    }

    pub(super) fn handle_set_breakpoints(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let path = args
            .and_then(|v| v.get("source"))
            .and_then(|s| s.get("path").or_else(|| s.get("name")))
            .and_then(Value::as_str)
            .unwrap_or(&self.program_path)
            .to_owned();

        let requested = args
            .and_then(|v| v.get("breakpoints"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut registered = Vec::with_capacity(requested.len());
        let mut wire_bps = Vec::with_capacity(requested.len());

        for item in requested {
            let line = item.get("line").and_then(Value::as_u64).unwrap_or(0) as u32;
            let condition = item
                .get("condition")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let hit_condition = item
                .get("hitCondition")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let log_message = item
                .get("logMessage")
                .and_then(Value::as_str)
                .map(str::to_owned);

            let adapter_id = self.next_bp_id;
            self.next_bp_id += 1;
            let verified = line > 0;

            registered.push(RegisteredBreakpoint {
                adapter_id,
                line,
                condition,
                hit_condition,
                log_message,
                hit_count: 0,
            });

            wire_bps.push(json!({
                "id": adapter_id,
                "verified": verified,
                "line": line,
                "source": { "path": path },
                "message": if verified { Value::Null } else { json!("Invalid breakpoint line 0") },
            }));
        }

        self.breakpoints.insert(path, registered);

        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "setBreakpoints",
            Some(json!({ "breakpoints": wire_bps })),
        )]
    }

    pub(super) fn handle_set_exception_breakpoints(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        self.exception_filters = args
            .and_then(|v| v.get("filters"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "setExceptionBreakpoints",
            None,
        )]
    }

    pub(super) fn handle_configuration_done(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let mut out = vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "configurationDone",
            None,
        )];
        self.started = true;

        if self.stop_on_entry {
            out.push(DapMessage::event(
                self.next_seq(),
                "stopped",
                Some(json!({
                    "reason": "entry",
                    "description": "Paused on entry",
                    "threadId": 1,
                    "allThreadsStopped": true,
                })),
            ));
            return out;
        }

        out.extend(self.run_until_stop(0));
        out
    }

    pub(super) fn handle_continue(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let mut out = vec![
            DapMessage::response_ok(
                self.next_seq(),
                req.seq,
                "continue",
                Some(json!({ "allThreadsContinued": true })),
            ),
            DapMessage::event(
                self.next_seq(),
                "continued",
                Some(json!({ "threadId": 1, "allThreadsContinued": true })),
            ),
        ];
        out.extend(self.run_until_stop(self.current_step + 1));
        out
    }

    pub(super) fn handle_next(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let mut out = vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "next", None),
            DapMessage::event(
                self.next_seq(),
                "continued",
                Some(json!({ "threadId": 1, "allThreadsContinued": true })),
            ),
        ];

        let cur_depth = self
            .steps
            .get(self.current_step)
            .map(|s| s.depth)
            .unwrap_or(0);

        let next_idx = ((self.current_step + 1)..self.steps.len())
            .find(|&idx| self.steps[idx].depth <= cur_depth);

        if let Some(idx) = next_idx {
            self.current_step = idx;
            out.push(DapMessage::event(
                self.next_seq(),
                "stopped",
                Some(json!({
                    "reason": "step",
                    "description": "Paused after step over",
                    "threadId": 1,
                    "allThreadsStopped": true,
                })),
            ));
        } else {
            out.extend(self.emit_program_exit());
        }
        out
    }

    pub(super) fn handle_step_in(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let mut out = vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "stepIn", None),
            DapMessage::event(
                self.next_seq(),
                "continued",
                Some(json!({ "threadId": 1, "allThreadsContinued": true })),
            ),
        ];

        if self.current_step + 1 < self.steps.len() {
            self.current_step += 1;
            out.push(DapMessage::event(
                self.next_seq(),
                "stopped",
                Some(json!({
                    "reason": "step",
                    "description": "Paused after step into",
                    "threadId": 1,
                    "allThreadsStopped": true,
                })),
            ));
        } else {
            out.extend(self.emit_program_exit());
        }
        out
    }

    pub(super) fn handle_step_out(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let mut out = vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "stepOut", None),
            DapMessage::event(
                self.next_seq(),
                "continued",
                Some(json!({ "threadId": 1, "allThreadsContinued": true })),
            ),
        ];

        let cur_depth = self
            .steps
            .get(self.current_step)
            .map(|s| s.depth)
            .unwrap_or(0);

        let target_idx = if cur_depth > 0 {
            ((self.current_step + 1)..self.steps.len())
                .find(|&idx| self.steps[idx].depth < cur_depth)
        } else if self.current_step + 1 < self.steps.len() {
            Some(self.current_step + 1)
        } else {
            None
        };

        if let Some(idx) = target_idx {
            self.current_step = idx;
            out.push(DapMessage::event(
                self.next_seq(),
                "stopped",
                Some(json!({
                    "reason": "step",
                    "description": "Paused after step out",
                    "threadId": 1,
                    "allThreadsStopped": true,
                })),
            ));
        } else {
            out.extend(self.emit_program_exit());
        }
        out
    }

    pub(super) fn handle_pause(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "pause", None),
            DapMessage::event(
                self.next_seq(),
                "stopped",
                Some(json!({
                    "reason": "pause",
                    "description": "Paused on user request",
                    "threadId": 1,
                    "allThreadsStopped": true,
                })),
            ),
        ]
    }

    pub(super) fn handle_threads(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "threads",
            Some(json!({
                "threads": [
                    { "id": 1, "name": "main" },
                    { "id": 2, "name": "worker-1" }
                ]
            })),
        )]
    }

    pub(super) fn handle_stack_trace(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let Some(step) = self.steps.get(self.current_step) else {
            return vec![DapMessage::response_ok(
                self.next_seq(),
                req.seq,
                "stackTrace",
                Some(json!({ "stackFrames": [], "totalFrames": 0 })),
            )];
        };

        let source_name = std::path::Path::new(&self.program_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.program_path.clone());

        let mut frames = Vec::new();
        frames.push(json!({
            "id": 1,
            "name": step.function_name,
            "source": { "name": source_name, "path": self.program_path },
            "line": step.line,
            "column": 3,
            "presentationHint": "normal",
        }));

        if let Some(caller_line) = step.caller_line {
            frames.push(json!({
                "id": 2,
                "name": "calculateTotal",
                "source": { "name": source_name, "path": self.program_path },
                "line": caller_line,
                "column": 3,
                "presentationHint": "normal",
            }));
        }

        frames.push(json!({
            "id": 3,
            "name": "processOrder",
            "source": { "name": source_name, "path": self.program_path },
            "line": 20,
            "column": 5,
            "presentationHint": "normal",
        }));

        frames.push(json!({
            "id": 4,
            "name": "runMain",
            "source": {
                "name": "run_main.js",
                "path": "<node_internals>/internal/modules/run_main.js",
                "presentationHint": "deemphasize",
            },
            "line": 174,
            "column": 1,
            "presentationHint": "subtle",
        }));

        let total = frames.len();
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "stackTrace",
            Some(json!({
                "stackFrames": frames,
                "totalFrames": total,
            })),
        )]
    }

    pub(super) fn handle_scopes(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let frame_id = args
            .and_then(|v| v.get("frameId"))
            .and_then(Value::as_u64)
            .unwrap_or(1);
        let locals_ref = 100 + frame_id;
        let locals_count = self
            .steps
            .get(self.current_step)
            .map(|s| s.locals.len())
            .unwrap_or(0);

        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "scopes",
            Some(json!({
                "scopes": [
                    {
                        "name": "Locals",
                        "presentationHint": "locals",
                        "variablesReference": locals_ref,
                        "namedVariables": locals_count,
                        "expensive": false,
                    },
                    {
                        "name": "Closure",
                        "variablesReference": 150,
                        "namedVariables": self.closure_vars.len(),
                        "expensive": false,
                    },
                    {
                        "name": "Globals",
                        "variablesReference": 160,
                        "namedVariables": self.global_vars.len(),
                        "expensive": true,
                    }
                ]
            })),
        )]
    }

    pub(super) fn handle_variables(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let var_ref = args
            .and_then(|v| v.get("variablesReference"))
            .and_then(Value::as_u64)
            .unwrap_or(0);

        let entries: Vec<MockVarEntry> = if (101..150).contains(&var_ref) {
            self.steps
                .get(self.current_step)
                .map(|s| s.locals.clone())
                .unwrap_or_default()
        } else if var_ref == 150 {
            self.closure_vars.clone()
        } else if var_ref == 160 {
            self.global_vars.clone()
        } else {
            self.children.get(&var_ref).cloned().unwrap_or_default()
        };

        let wire_vars: Vec<Value> = entries
            .iter()
            .map(|v| {
                json!({
                    "name": v.name,
                    "value": v.value,
                    "type": v.var_type,
                    "variablesReference": v.variables_reference,
                    "evaluateName": v.evaluate_name,
                })
            })
            .collect();

        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "variables",
            Some(json!({ "variables": wire_vars })),
        )]
    }

    pub(super) fn handle_set_variable(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let var_ref = args
            .and_then(|v| v.get("variablesReference"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let name = args
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let new_value = args
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .unwrap_or("");

        let target_list: Option<&mut Vec<MockVarEntry>> = if (101..150).contains(&var_ref) {
            self.steps.get_mut(self.current_step).map(|s| &mut s.locals)
        } else if var_ref == 150 {
            Some(&mut self.closure_vars)
        } else if var_ref == 160 {
            Some(&mut self.global_vars)
        } else {
            self.children.get_mut(&var_ref)
        };

        if let Some(list) = target_list
            && let Some(entry) = list.iter_mut().find(|v| v.name == name)
        {
            entry.value = new_value.to_owned();
            let body = json!({
                "value": entry.value,
                "type": entry.var_type,
                "variablesReference": entry.variables_reference,
            });
            return vec![DapMessage::response_ok(
                self.next_seq(),
                req.seq,
                "setVariable",
                Some(body),
            )];
        }

        vec![DapMessage::response_err(
            self.next_seq(),
            req.seq,
            "setVariable",
            format!("variable '{name}' not found in reference {var_ref}"),
        )]
    }

    pub(super) fn handle_evaluate(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let expr = args
            .and_then(|v| v.get("expression"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();

        match self.evaluate_expression(expr, self.current_step) {
            Some((result, var_type, var_ref)) => vec![DapMessage::response_ok(
                self.next_seq(),
                req.seq,
                "evaluate",
                Some(json!({
                    "result": result,
                    "type": var_type,
                    "variablesReference": var_ref,
                })),
            )],
            None => vec![DapMessage::response_err(
                self.next_seq(),
                req.seq,
                "evaluate",
                format!("ReferenceError: cannot evaluate '{expr}'"),
            )],
        }
    }

    pub(super) fn handle_terminate(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        self.terminated = true;
        vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "terminate", None),
            DapMessage::event(
                self.next_seq(),
                "terminated",
                Some(json!({ "restart": false })),
            ),
        ]
    }

    pub(super) fn handle_restart(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        self.current_step = 0;
        self.started = true;
        self.terminated = false;
        let mut out = vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "restart",
            Some(json!({})),
        )];
        out.push(DapMessage::event(
            self.next_seq(),
            "stopped",
            Some(json!({ "reason": "entry", "threadId": 1, "allThreadsStopped": true })),
        ));
        out
    }

    pub(super) fn handle_disconnect(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        self.terminated = true;
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "disconnect",
            None,
        )]
    }

    pub(super) fn emit_program_exit(&mut self) -> Vec<DapMessage> {
        self.terminated = true;
        vec![
            DapMessage::event(self.next_seq(), "exited", Some(json!({ "exitCode": 0 }))),
            DapMessage::event(
                self.next_seq(),
                "terminated",
                Some(json!({ "restart": false })),
            ),
        ]
    }
}
