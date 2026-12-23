//! Deterministic in-process Mock DAP server and session over `tokio::io::duplex` streams.
//!
//! Used for fast, 100% deterministic Rust integration tests and browser/desktop preview mode.

mod advanced_handlers;
mod eval;
mod fixtures;
mod handlers;
mod session;

pub use session::MockDapSession;

use crate::protocol::{DapMessage, DapRequest, read_dap_message, write_dap_message};
use dc_core::DcResult;
use std::collections::BTreeMap;
use tokio::io::{AsyncRead, AsyncWrite, BufReader};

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
}
