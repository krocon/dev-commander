//! Deterministic in-process Mock DAP server and session over `tokio::io::duplex` streams.
//!
//! Used for fast, 100% deterministic Rust integration tests and browser/desktop preview mode.

use crate::breakpoints::{interpolate_logpoint, matches_hit_condition};
use crate::client::DapClient;
use crate::models::DebugAdapterKind;
use crate::protocol::{DapMessage, DapRequest, read_dap_message, write_dap_message};
use dc_core::DcResult;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::task::JoinHandle;

/// Default source path simulated by [`MockDapServer`] when no `program` is provided in `launch`.
pub const MOCK_DEFAULT_PROGRAM: &str = "/workspace/src/checkout.ts";

/// Default source code corresponding 1:1 with the simulated line numbers in [`MockDapServer`].
pub const MOCK_DEFAULT_SOURCE_LINES: &[&str] = &[
    "export function applyDiscount(amount: number, rate: number): number {",
    "  const saved = amount * rate;",
    "  return amount - saved;",
    "}",
    "",
    "export function calculateTotal(items: number[], user: User): number {",
    "  let subtotal = 0;",
    "  for (const price of items) { subtotal += price; }",
    "  const discounted = applyDiscount(subtotal, 0.1);",
    "  const tax = discounted * 0.2;",
    "  const total = discounted + tax;",
    "  return total;",
    "}",
];

#[derive(Debug, Clone)]
struct MockVarEntry {
    name: String,
    value: String,
    var_type: String,
    variables_reference: u64,
    evaluate_name: String,
}

#[derive(Debug, Clone)]
struct MockTraceStep {
    line: u32,
    depth: usize,
    function_name: String,
    caller_line: Option<u32>,
    locals: Vec<MockVarEntry>,
}

#[derive(Debug, Clone)]
struct RegisteredBreakpoint {
    adapter_id: u64,
    line: u32,
    condition: Option<String>,
    hit_condition: Option<String>,
    log_message: Option<String>,
    hit_count: u64,
}

/// Deterministic in-process DAP 1.60+ adapter speaking `Content-Length` framed JSON over async I/O.
pub struct MockDapServer {
    seq: u64,
    program_path: String,
    stop_on_entry: bool,
    steps: Vec<MockTraceStep>,
    current_step: usize,
    started: bool,
    terminated: bool,
    next_bp_id: u64,
    breakpoints: BTreeMap<String, Vec<RegisteredBreakpoint>>,
    exception_filters: Vec<String>,
    /// Expandable child variables keyed by `variablesReference` (e.g. `user` = 201, `items` = 202).
    children: BTreeMap<u64, Vec<MockVarEntry>>,
    /// Closure and global scope variables.
    closure_vars: Vec<MockVarEntry>,
    global_vars: Vec<MockVarEntry>,
}

impl Default for MockDapServer {
    fn default() -> Self {
        Self::new()
    }
}

impl MockDapServer {
    /// Creates a new [`MockDapServer`] preloaded with the default multi-frame checkout trace.
    pub fn new() -> Self {
        let user_var = MockVarEntry {
            name: "user".to_owned(),
            value: "{ id: 42, name: \"Ada\", role: \"admin\" }".to_owned(),
            var_type: "User".to_owned(),
            variables_reference: 201,
            evaluate_name: "user".to_owned(),
        };
        let items_var = MockVarEntry {
            name: "items".to_owned(),
            value: "[10, 20, 30]".to_owned(),
            var_type: "Array(3)".to_owned(),
            variables_reference: 202,
            evaluate_name: "items".to_owned(),
        };

        let make_num = |name: &str, value: &str| MockVarEntry {
            name: name.to_owned(),
            value: value.to_owned(),
            var_type: "number".to_owned(),
            variables_reference: 0,
            evaluate_name: name.to_owned(),
        };

        let steps = vec![
            MockTraceStep {
                line: 7,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "0"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 8,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 9,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 2,
                depth: 1,
                function_name: "applyDiscount".to_owned(),
                caller_line: Some(9),
                locals: vec![
                    make_num("amount", "60"),
                    make_num("rate", "0.1"),
                    make_num("saved", "6"),
                ],
            },
            MockTraceStep {
                line: 3,
                depth: 1,
                function_name: "applyDiscount".to_owned(),
                caller_line: Some(9),
                locals: vec![
                    make_num("amount", "60"),
                    make_num("rate", "0.1"),
                    make_num("saved", "6"),
                ],
            },
            MockTraceStep {
                line: 10,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    make_num("discounted", "54"),
                    make_num("tax", "10.8"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 11,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    make_num("discounted", "54"),
                    make_num("tax", "10.8"),
                    make_num("total", "64.8"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 12,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    make_num("discounted", "54"),
                    make_num("tax", "10.8"),
                    make_num("total", "64.8"),
                    user_var,
                    items_var,
                ],
            },
        ];

        let mut children = BTreeMap::new();
        children.insert(
            201,
            vec![
                MockVarEntry {
                    name: "id".to_owned(),
                    value: "42".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "user.id".to_owned(),
                },
                MockVarEntry {
                    name: "name".to_owned(),
                    value: "Ada".to_owned(),
                    var_type: "string".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "user.name".to_owned(),
                },
                MockVarEntry {
                    name: "role".to_owned(),
                    value: "admin".to_owned(),
                    var_type: "string".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "user.role".to_owned(),
                },
            ],
        );
        children.insert(
            202,
            vec![
                MockVarEntry {
                    name: "0".to_owned(),
                    value: "10".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "items[0]".to_owned(),
                },
                MockVarEntry {
                    name: "1".to_owned(),
                    value: "20".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "items[1]".to_owned(),
                },
                MockVarEntry {
                    name: "2".to_owned(),
                    value: "30".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "items[2]".to_owned(),
                },
            ],
        );

        let closure_vars = vec![MockVarEntry {
            name: "currency".to_owned(),
            value: "EUR".to_owned(),
            var_type: "string".to_owned(),
            variables_reference: 0,
            evaluate_name: "currency".to_owned(),
        }];
        let global_vars = vec![MockVarEntry {
            name: "NODE_ENV".to_owned(),
            value: "development".to_owned(),
            var_type: "string".to_owned(),
            variables_reference: 0,
            evaluate_name: "NODE_ENV".to_owned(),
        }];

        Self {
            seq: 1,
            program_path: MOCK_DEFAULT_PROGRAM.to_owned(),
            stop_on_entry: false,
            steps,
            current_step: 0,
            started: false,
            terminated: false,
            next_bp_id: 1,
            breakpoints: BTreeMap::new(),
            exception_filters: Vec::new(),
            children,
            closure_vars,
            global_vars,
        }
    }

    fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    /// Runs the DAP message loop over any async `reader` and `writer` until disconnect or EOF.
    pub async fn run<R, W>(mut self, reader: R, mut writer: W) -> DcResult<()>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut buf_reader = BufReader::new(reader);
        while let Some(msg) = read_dap_message(&mut buf_reader).await? {
            if let DapMessage::Request(req) = msg {
                let outgoing = self.handle_request(&req);
                for out_msg in outgoing {
                    write_dap_message(&mut writer, &out_msg).await?;
                }
                if self.terminated && req.command == "disconnect" {
                    break;
                }
            }
        }
        Ok(())
    }

    fn handle_request(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let args = req.arguments.as_ref();
        match req.command.as_str() {
            "initialize" => self.handle_initialize(req),
            "launch" | "attach" => self.handle_launch_or_attach(req, args),
            "setBreakpoints" => self.handle_set_breakpoints(req, args),
            "setExceptionBreakpoints" => self.handle_set_exception_breakpoints(req, args),
            "configurationDone" => self.handle_configuration_done(req),
            "continue" => self.handle_continue(req),
            "next" => self.handle_next(req),
            "stepIn" => self.handle_step_in(req),
            "stepOut" => self.handle_step_out(req),
            "pause" => self.handle_pause(req),
            "threads" => self.handle_threads(req),
            "stackTrace" => self.handle_stack_trace(req),
            "scopes" => self.handle_scopes(req, args),
            "variables" => self.handle_variables(req, args),
            "setVariable" => self.handle_set_variable(req, args),
            "evaluate" => self.handle_evaluate(req, args),
            "restart" => self.handle_restart(req),
            "disassemble" => self.handle_disassemble(req, args),
            "readMemory" => self.handle_read_memory(req, args),
            "writeMemory" => self.handle_write_memory(req, args),
            "setFunctionBreakpoints" => self.handle_set_function_breakpoints(req, args),
            "dataBreakpointInfo" => self.handle_data_breakpoint_info(req, args),
            "setDataBreakpoints" => self.handle_set_data_breakpoints(req, args),
            "stepInTargets" => self.handle_step_in_targets(req),
            "gotoTargets" => self.handle_goto_targets(req, args),
            "goto" => self.handle_goto(req, args),
            "loadedSources" => self.handle_loaded_sources(req),
            "terminate" => self.handle_terminate(req),
            "disconnect" => self.handle_disconnect(req),
            other => vec![DapMessage::response_err(
                self.next_seq(),
                req.seq,
                other,
                format!("unsupported DAP command '{other}'"),
            )],
        }
    }

    fn handle_initialize(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_launch_or_attach(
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

    fn handle_set_breakpoints(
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

    fn handle_set_exception_breakpoints(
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

    fn handle_configuration_done(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_continue(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_next(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_step_in(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_step_out(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_pause(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_threads(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_stack_trace(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_scopes(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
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

    fn handle_variables(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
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

    fn handle_set_variable(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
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

    fn handle_evaluate(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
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

    fn handle_terminate(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_restart(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    fn handle_disassemble(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
        let count = args
            .and_then(|v| v.get("instructionCount"))
            .and_then(Value::as_u64)
            .unwrap_or(4)
            .min(64) as usize;
        let base_list = crate::advanced::mock_disassembly_listing();
        let instructions: Vec<Value> = base_list
            .into_iter()
            .take(count)
            .map(|ins| {
                json!({
                    "address": ins.address,
                    "instructionBytes": ins.opcodes,
                    "instruction": ins.instruction,
                    "symbol": ins.symbol,
                    "location": { "path": ins.source_file.unwrap_or_else(|| self.program_path.clone()) },
                    "line": ins.line,
                })
            })
            .collect();
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "disassemble",
            Some(json!({ "instructions": instructions })),
        )]
    }

    fn handle_read_memory(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
        let mem_ref = args
            .and_then(|v| v.get("memoryReference"))
            .and_then(Value::as_str)
            .unwrap_or("0x00007ff600104000");
        // Base64 of "DevCommander\0\0\x02\0" (16 bytes -> 24 base64 chars)
        let encoded = "RGV2Q29tbWFuZGVyAAACAA==";
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "readMemory",
            Some(json!({
                "address": mem_ref,
                "unreadableBytes": 0,
                "data": encoded,
            })),
        )]
    }

    fn handle_write_memory(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
        let len = args
            .and_then(|v| v.get("data"))
            .and_then(Value::as_str)
            .map(|s| (s.len() / 4) * 3)
            .unwrap_or(0);
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "writeMemory",
            Some(json!({ "bytesWritten": len })),
        )]
    }

    fn handle_set_function_breakpoints(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let count = args
            .and_then(|v| v.get("breakpoints"))
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let bps: Vec<Value> = (0..count)
            .map(|idx| json!({ "id": idx + 1, "verified": true }))
            .collect();
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "setFunctionBreakpoints",
            Some(json!({ "breakpoints": bps })),
        )]
    }

    fn handle_data_breakpoint_info(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let name = args
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("var");
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "dataBreakpointInfo",
            Some(json!({
                "dataId": format!("mem:{name}"),
                "description": format!("Watch '{name}'"),
                "accessTypes": ["read", "write", "readWrite"],
                "canPersist": false,
            })),
        )]
    }

    fn handle_set_data_breakpoints(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
        let count = args
            .and_then(|v| v.get("breakpoints"))
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let bps: Vec<Value> = (0..count)
            .map(|idx| json!({ "id": idx + 100, "verified": true }))
            .collect();
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "setDataBreakpoints",
            Some(json!({ "breakpoints": bps })),
        )]
    }

    fn handle_step_in_targets(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        let targets: Vec<Value> = crate::advanced::mock_step_in_targets()
            .into_iter()
            .map(|t| json!({ "id": t.id, "label": t.label, "line": t.line, "column": t.column }))
            .collect();
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "stepInTargets",
            Some(json!({ "targets": targets })),
        )]
    }

    fn handle_goto_targets(&mut self, req: &DapRequest, _args: Option<&Value>) -> Vec<DapMessage> {
        let targets: Vec<Value> = crate::advanced::mock_goto_targets()
            .into_iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "label": t.label,
                    "line": t.line,
                    "column": t.column,
                    "instructionPointerReference": t.instruction_pointer_reference,
                })
            })
            .collect();
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "gotoTargets",
            Some(json!({ "targets": targets })),
        )]
    }

    fn handle_goto(&mut self, req: &DapRequest, args: Option<&Value>) -> Vec<DapMessage> {
        if let Some(target_id) = args.and_then(|v| v.get("targetId")).and_then(Value::as_u64) {
            let idx = (target_id as usize)
                .saturating_sub(1)
                .min(self.steps.len().saturating_sub(1));
            self.current_step = idx;
        }
        vec![
            DapMessage::response_ok(self.next_seq(), req.seq, "goto", Some(json!({}))),
            DapMessage::event(
                self.next_seq(),
                "stopped",
                Some(json!({ "reason": "goto", "threadId": 1, "allThreadsStopped": true })),
            ),
        ]
    }

    fn handle_loaded_sources(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "loadedSources",
            Some(json!({
                "sources": [
                    { "name": "checkout.ts", "path": self.program_path.clone(), "origin": "workspace" }
                ]
            })),
        )]
    }

    fn handle_disconnect(&mut self, req: &DapRequest) -> Vec<DapMessage> {
        self.terminated = true;
        vec![DapMessage::response_ok(
            self.next_seq(),
            req.seq,
            "disconnect",
            None,
        )]
    }

    fn emit_program_exit(&mut self) -> Vec<DapMessage> {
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

    fn run_until_stop(&mut self, start_idx: usize) -> Vec<DapMessage> {
        let mut events = Vec::new();
        let program_path = self.program_path.clone();

        for idx in start_idx..self.steps.len() {
            let line = self.steps[idx].line;
            let flat_vars = self.build_flat_var_map(idx);

            // Inspect matching breakpoints for this file and line.
            let bp_count = self
                .breakpoints
                .get(&program_path)
                .map(Vec::len)
                .unwrap_or(0);

            for bp_idx in 0..bp_count {
                let (bp_line, bp_id, cond, hit_cond, log_msg) = {
                    let Some(list) = self.breakpoints.get(&program_path) else {
                        continue;
                    };
                    let bp = &list[bp_idx];
                    (
                        bp.line,
                        bp.adapter_id,
                        bp.condition.clone(),
                        bp.hit_condition.clone(),
                        bp.log_message.clone(),
                    )
                };

                if bp_line != line {
                    continue;
                }

                // Evaluate conditional expression if configured.
                if let Some(ref expr) = cond
                    && !self.evaluate_condition(expr, idx)
                {
                    continue;
                }

                // Increment hit count and check hitCondition.
                let hit_count = {
                    let Some(list) = self.breakpoints.get_mut(&program_path) else {
                        continue;
                    };
                    list[bp_idx].hit_count += 1;
                    list[bp_idx].hit_count
                };

                if let Some(ref hc) = hit_cond
                    && !matches_hit_condition(hc, hit_count)
                {
                    continue;
                }

                // Logpoint: emit interpolated output event and do NOT stop execution.
                if let Some(ref template) = log_msg {
                    let rendered = interpolate_logpoint(template, &flat_vars);
                    events.push(DapMessage::event(
                        self.next_seq(),
                        "output",
                        Some(json!({
                            "category": "logpoint",
                            "output": rendered,
                            "source": { "path": program_path },
                            "line": line,
                        })),
                    ));
                    continue;
                }

                // Normal / conditional / hit-count breakpoint matched: pause execution here.
                self.current_step = idx;
                events.push(DapMessage::event(
                    self.next_seq(),
                    "stopped",
                    Some(json!({
                        "reason": "breakpoint",
                        "description": format!("Paused on breakpoint at line {line}"),
                        "threadId": 1,
                        "allThreadsStopped": true,
                        "hitBreakpointIds": [bp_id],
                    })),
                ));
                return events;
            }
        }

        events.extend(self.emit_program_exit());
        events
    }

    fn build_flat_var_map(&self, step_idx: usize) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for v in &self.global_vars {
            map.insert(v.name.clone(), v.value.clone());
        }
        for v in &self.closure_vars {
            map.insert(v.name.clone(), v.value.clone());
        }
        if let Some(step) = self.steps.get(step_idx) {
            for v in &step.locals {
                map.insert(v.name.clone(), v.value.clone());
                if v.variables_reference > 0
                    && let Some(kids) = self.children.get(&v.variables_reference)
                {
                    for kid in kids {
                        map.insert(format!("{}.{}", v.name, kid.name), kid.value.clone());
                        map.insert(kid.evaluate_name.clone(), kid.value.clone());
                    }
                }
            }
        }
        map
    }

    fn lookup_var_entry(&self, expr: &str, step_idx: usize) -> Option<MockVarEntry> {
        let trimmed = expr.trim();
        if let Some(step) = self.steps.get(step_idx) {
            if let Some(found) = step.locals.iter().find(|v| v.name == trimmed) {
                return Some(found.clone());
            }
            if let Some((root, field)) = trimmed.split_once('.')
                && let Some(parent) = step.locals.iter().find(|v| v.name == root)
                && parent.variables_reference > 0
                && let Some(kids) = self.children.get(&parent.variables_reference)
                && let Some(kid) = kids.iter().find(|k| k.name == field)
            {
                return Some(kid.clone());
            }
        }
        if let Some(found) = self.closure_vars.iter().find(|v| v.name == trimmed) {
            return Some(found.clone());
        }
        if let Some(found) = self.global_vars.iter().find(|v| v.name == trimmed) {
            return Some(found.clone());
        }
        None
    }

    fn evaluate_condition(&self, expr: &str, step_idx: usize) -> bool {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return true;
        }
        match self.evaluate_expression(trimmed, step_idx) {
            Some((val, _, _)) => matches!(val.trim().to_ascii_lowercase().as_str(), "true" | "1"),
            None => false,
        }
    }

    fn evaluate_expression(&self, expr: &str, step_idx: usize) -> Option<(String, String, u64)> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return None;
        }

        // 1. Direct variable or dotted property lookup
        if let Some(entry) = self.lookup_var_entry(trimmed, step_idx) {
            return Some((entry.value, entry.var_type, entry.variables_reference));
        }

        // 2. Boolean and numeric/string literals
        if trimmed == "true" || trimmed == "false" {
            return Some((trimmed.to_owned(), "boolean".to_owned(), 0));
        }
        if trimmed.parse::<f64>().is_ok() {
            return Some((trimmed.to_owned(), "number".to_owned(), 0));
        }
        if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
        {
            return Some((
                trimmed[1..trimmed.len() - 1].to_owned(),
                "string".to_owned(),
                0,
            ));
        }

        // 3. Binary comparison operators
        for op in ["===", "!==", ">=", "<=", "==", "!=", ">", "<"] {
            if let Some((lhs, rhs)) = trimmed.split_once(op) {
                let (lval, _, _) = self.evaluate_expression(lhs, step_idx)?;
                let (rval, _, _) = self.evaluate_expression(rhs, step_idx)?;
                let result = compare_values(&lval, &rval, op)?;
                return Some((result.to_string(), "boolean".to_owned(), 0));
            }
        }

        // 4. Simple binary arithmetic operators (+, -, *, /)
        for op in ['+', '-', '*', '/'] {
            if let Some((lhs, rhs)) = trimmed.split_once(op)
                && !lhs.trim().is_empty()
                && !rhs.trim().is_empty()
            {
                let (lval, _, _) = self.evaluate_expression(lhs, step_idx)?;
                let (rval, _, _) = self.evaluate_expression(rhs, step_idx)?;
                let lnum = lval.parse::<f64>().ok()?;
                let rnum = rval.parse::<f64>().ok()?;
                let computed = match op {
                    '+' => lnum + rnum,
                    '-' => lnum - rnum,
                    '*' => lnum * rnum,
                    '/' => {
                        if rnum == 0.0 {
                            return None;
                        }
                        lnum / rnum
                    }
                    _ => return None,
                };
                return Some((format_number(computed), "number".to_owned(), 0));
            }
        }

        None
    }
}

fn compare_values(lhs: &str, rhs: &str, op: &str) -> Option<bool> {
    if let (Ok(l), Ok(r)) = (lhs.parse::<f64>(), rhs.parse::<f64>()) {
        return Some(match op {
            "===" | "==" => (l - r).abs() < f64::EPSILON,
            "!==" | "!=" => (l - r).abs() >= f64::EPSILON,
            ">" => l > r,
            ">=" => l >= r,
            "<" => l < r,
            "<=" => l <= r,
            _ => return None,
        });
    }
    match op {
        "===" | "==" => Some(lhs == rhs),
        "!==" | "!=" => Some(lhs != rhs),
        _ => None,
    }
}

fn format_number(value: f64) -> String {
    if (value.fract()).abs() < 1e-9 {
        format!("{}", value.round() as i64)
    } else {
        let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
        format!("{rounded}")
    }
}

/// Ready-to-use in-process debug session pairing a [`DapClient`] with a [`MockDapServer`]
/// connected over bidirectional `tokio::io::duplex` streams.
pub struct MockDapSession {
    client: DapClient,
    server_handle: JoinHandle<DcResult<()>>,
}

impl MockDapSession {
    /// Spawns a [`MockDapServer`] on the Tokio runtime and connects a [`DapClient`] over duplex streams.
    pub fn spawn(session_id: impl Into<String>) -> Self {
        Self::spawn_with_server(session_id, MockDapServer::new())
    }

    /// Spawns a custom [`MockDapServer`] instance connected to a [`DapClient`] over duplex streams.
    pub fn spawn_with_server(session_id: impl Into<String>, server: MockDapServer) -> Self {
        let (client_to_server_w, client_to_server_r) = tokio::io::duplex(64 * 1024);
        let (server_to_client_w, server_to_client_r) = tokio::io::duplex(64 * 1024);

        let server_handle =
            tokio::spawn(async move { server.run(client_to_server_r, server_to_client_w).await });

        let client = DapClient::from_io(
            session_id,
            "Mock DAP Session",
            DebugAdapterKind::Mock,
            server_to_client_r,
            client_to_server_w,
        );

        Self {
            client,
            server_handle,
        }
    }

    /// Borrows the connected [`DapClient`].
    pub fn client(&self) -> &DapClient {
        &self.client
    }

    /// Consumes the session and returns its underlying [`DapClient`] and server task handle.
    pub fn into_parts(self) -> (DapClient, JoinHandle<DcResult<()>>) {
        (self.client, self.server_handle)
    }

    /// Gracefully shuts down the client and aborts/joins the mock server task.
    pub async fn shutdown(self) -> DcResult<()> {
        let _ = self.client.shutdown().await;
        self.server_handle.abort();
        Ok(())
    }
}
