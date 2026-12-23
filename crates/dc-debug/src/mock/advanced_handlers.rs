use super::MockDapServer;
use crate::protocol::{DapMessage, DapRequest};
use serde_json::{Value, json};

impl MockDapServer {
    pub(super) fn handle_disassemble(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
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

    pub(super) fn handle_read_memory(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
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

    pub(super) fn handle_write_memory(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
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

    pub(super) fn handle_set_function_breakpoints(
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

    pub(super) fn handle_data_breakpoint_info(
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

    pub(super) fn handle_set_data_breakpoints(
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

    pub(super) fn handle_step_in_targets(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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

    pub(super) fn handle_goto_targets(
        &mut self,
        req: &DapRequest,
        _args: Option<&Value>,
    ) -> Vec<DapMessage> {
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

    pub(super) fn handle_goto(
        &mut self,
        req: &DapRequest,
        args: Option<&Value>,
    ) -> Vec<DapMessage> {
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

    pub(super) fn handle_loaded_sources(&mut self, req: &DapRequest) -> Vec<DapMessage> {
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
}
