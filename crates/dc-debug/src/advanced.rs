//! Advanced debugging primitives for Dev Commander (Prompt 040):
//! - Cross-platform OS Process Picker (`#[cfg(unix)]` / `#[cfg(windows)]`) + deterministic mock
//! - Bidirectional Remote & Container Source Path Mapping (`localRoot <-> remoteRoot`)
//! - Function Breakpoints and Data Breakpoints (Watchpoints) registry
//! - Disassembly listing and Hex Memory Inspector with changed-byte diff highlighting
//! - Compound Multi-Session coordinator plus Step-In Targets and Goto Targets

use crate::models::{DebugAdapterKind, DebugSessionState};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// 1. OS Process Picker
// ---------------------------------------------------------------------------

/// Running OS process discovered for `Attach to Process...` debugging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OsProcessInfo {
    pub pid: u32,
    pub name: String,
    pub command_line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_port: Option<u16>,
    pub runtime: String,
}

/// Detects an exposed debug port (`--inspect`, `--remote-debugging-port`, etc.) and runtime kind.
pub fn detect_debug_port_and_runtime(name: &str, command_line: &str) -> (Option<u16>, String) {
    let name_lower = name.trim().to_ascii_lowercase();
    let cmd_lower = command_line.trim().to_ascii_lowercase();

    let runtime = if name_lower.contains("deno") || cmd_lower.contains("deno ") {
        "deno"
    } else if name_lower.contains("node")
        || cmd_lower.contains("node ")
        || cmd_lower.contains("vitest")
        || cmd_lower.contains("ts-node")
    {
        "node"
    } else if name_lower.contains("chrom")
        || name_lower.contains("edge")
        || cmd_lower.contains("--remote-debugging-port")
    {
        "chromium"
    } else if name_lower.contains("python") || cmd_lower.contains("debugpy") {
        "python"
    } else if cmd_lower.contains("target/debug/")
        || cmd_lower.contains("target\\debug\\")
        || name_lower.contains("cargo")
        || name_lower.contains("rustc")
        || name_lower.contains("dev-commander")
    {
        "rust"
    } else {
        "native"
    };

    let port = extract_debug_port(command_line);
    (port, runtime.to_string())
}

fn extract_debug_port(command_line: &str) -> Option<u16> {
    let tokens: Vec<&str> = command_line.split_whitespace().collect();
    for (idx, token) in tokens.iter().enumerate() {
        let lower = token.to_ascii_lowercase();
        for flag in [
            "--inspect-brk=",
            "--inspect-wait=",
            "--inspect=",
            "--remote-debugging-port=",
            "--debug-port=",
            "--listen=",
        ] {
            if let Some(raw_val) = lower.strip_prefix(flag)
                && let Some(port) = parse_port_from_host_or_num(raw_val)
            {
                return Some(port);
            }
        }
        if matches!(
            lower.as_str(),
            "--inspect" | "--inspect-brk" | "--inspect-wait"
        ) {
            if let Some(next_tok) = tokens.get(idx + 1)
                && !next_tok.starts_with('-')
                && let Some(port) = parse_port_from_host_or_num(next_tok)
            {
                return Some(port);
            }
            return Some(9229);
        }
        if lower == "--remote-debugging-port"
            && let Some(next_tok) = tokens.get(idx + 1)
            && let Some(port) = parse_port_from_host_or_num(next_tok)
        {
            return Some(port);
        }
    }
    None
}

fn parse_port_from_host_or_num(raw: &str) -> Option<u16> {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'');
    let port_part = trimmed.rsplit(':').next().unwrap_or(trimmed);
    port_part.parse::<u16>().ok().filter(|&p| p > 0)
}

/// Parses Unix `ps -eo pid=,comm=,args=` output into structured [`OsProcessInfo`] records.
pub fn parse_unix_ps_output(output: &str) -> Vec<OsProcessInfo> {
    let mut processes = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(pid_str) = parts.next() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let Some(comm_raw) = parts.next() else {
            continue;
        };
        let comm = comm_raw.rsplit('/').next().unwrap_or(comm_raw).to_string();
        let args_rest: Vec<&str> = parts.collect();
        let command_line = if args_rest.is_empty() {
            comm.clone()
        } else {
            args_rest.join(" ")
        };
        let (debug_port, runtime) = detect_debug_port_and_runtime(&comm, &command_line);
        processes.push(OsProcessInfo {
            pid,
            name: comm,
            command_line,
            debug_port,
            runtime,
        });
    }
    sort_attachable_processes(&mut processes);
    processes
}

/// Parses tab- or pipe-delimited Windows process output (`PID|Name|CommandLine`).
pub fn parse_windows_process_output(output: &str) -> Vec<OsProcessInfo> {
    let mut processes = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.splitn(3, '|');
        let Some(pid_str) = cols.next().map(str::trim) else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let name = cols.next().map(str::trim).unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let command_line = cols
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_string();
        let (debug_port, runtime) = detect_debug_port_and_runtime(&name, &command_line);
        processes.push(OsProcessInfo {
            pid,
            name,
            command_line,
            debug_port,
            runtime,
        });
    }
    sort_attachable_processes(&mut processes);
    processes
}

fn sort_attachable_processes(processes: &mut [OsProcessInfo]) {
    // Prioritize processes exposing a live debug port, then by name and PID.
    processes.sort_by(|a, b| {
        b.debug_port
            .is_some()
            .cmp(&a.debug_port.is_some())
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.pid.cmp(&b.pid))
    });
}

/// Lists attachable OS processes on Unix (`macOS` / `Linux`).
#[cfg(unix)]
pub fn list_attachable_processes() -> Vec<OsProcessInfo> {
    let output = std::process::Command::new("ps")
        .args(["-eo", "pid=,comm=,args="])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            parse_unix_ps_output(&stdout)
        }
        _ => Vec::new(),
    }
}

/// Lists attachable OS processes on Windows.
#[cfg(windows)]
pub fn list_attachable_processes() -> Vec<OsProcessInfo> {
    let script = "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId)|$($_.Name)|$($_.CommandLine)\" }";
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            parse_windows_process_output(&stdout)
        }
        _ => Vec::new(),
    }
}

/// Fallback for unsupported non-Unix / non-Windows targets.
#[cfg(not(any(unix, windows)))]
pub fn list_attachable_processes() -> Vec<OsProcessInfo> {
    Vec::new()
}

/// Filters discovered processes by PID, name, command line, runtime, or debug port.
pub fn filter_attachable_processes(processes: &[OsProcessInfo], query: &str) -> Vec<OsProcessInfo> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return processes.to_vec();
    }
    processes
        .iter()
        .filter(|proc_info| {
            proc_info.pid.to_string().contains(&needle)
                || proc_info.name.to_ascii_lowercase().contains(&needle)
                || proc_info
                    .command_line
                    .to_ascii_lowercase()
                    .contains(&needle)
                || proc_info.runtime.to_ascii_lowercase().contains(&needle)
                || proc_info
                    .debug_port
                    .is_some_and(|p| p.to_string().contains(&needle))
        })
        .cloned()
        .collect()
}

/// Returns deterministic mock attachable processes for unit tests only.
#[cfg(test)]
pub fn mock_attachable_processes() -> Vec<OsProcessInfo> {
    vec![
        OsProcessInfo {
            pid: 4120,
            name: "node".to_string(),
            command_line: "node --inspect=9229 apps/api/dist/server.js".to_string(),
            debug_port: Some(9229),
            runtime: "node".to_string(),
        },
        OsProcessInfo {
            pid: 4188,
            name: "deno".to_string(),
            command_line: "deno run --inspect=127.0.0.1:9230 scripts/worker.ts".to_string(),
            debug_port: Some(9230),
            runtime: "deno".to_string(),
        },
        OsProcessInfo {
            pid: 4312,
            name: "chromium".to_string(),
            command_line: "chromium --remote-debugging-port=9222 http://localhost:1460".to_string(),
            debug_port: Some(9222),
            runtime: "chromium".to_string(),
        },
        OsProcessInfo {
            pid: 5094,
            name: "dev-commander-ide".to_string(),
            command_line: "./target/debug/dev-commander-ide --workspace /workspace".to_string(),
            debug_port: None,
            runtime: "rust".to_string(),
        },
    ]
}

// ---------------------------------------------------------------------------
// 2. Remote & Container Source Path Mapping
// ---------------------------------------------------------------------------

/// Bidirectional path translation pair (`localRoot <-> remoteRoot`) for remote/container DAP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePathMapping {
    pub local_root: String,
    pub remote_root: String,
}

/// Maps a local IDE source path to its remote/container path using the longest matching `local_root`.
pub fn map_local_to_remote(path: &str, mappings: &[SourcePathMapping]) -> String {
    map_path_with_direction(path, mappings, true)
}

/// Maps a remote/container stack-frame path back to its local IDE path using the longest matching `remote_root`.
pub fn map_remote_to_local(path: &str, mappings: &[SourcePathMapping]) -> String {
    map_path_with_direction(path, mappings, false)
}

fn map_path_with_direction(
    path: &str,
    mappings: &[SourcePathMapping],
    local_to_remote: bool,
) -> String {
    let input_norm = normalize_mapping_path(path);
    let mut best_match: Option<(usize, &str, String)> = None;

    for mapping in mappings {
        let (src_raw, dst_raw) = if local_to_remote {
            (&mapping.local_root, &mapping.remote_root)
        } else {
            (&mapping.remote_root, &mapping.local_root)
        };
        let src_norm = normalize_mapping_path(src_raw);
        if src_norm.is_empty() {
            continue;
        }
        if let Some(remainder) = strip_path_prefix(&input_norm, &src_norm) {
            let score = src_norm.len();
            let is_better = best_match
                .as_ref()
                .is_none_or(|(best_len, _, _)| score > *best_len);
            if is_better {
                best_match = Some((score, dst_raw.as_str(), remainder.to_string()));
            }
        }
    }

    let Some((_, dst_raw, remainder)) = best_match else {
        return path.to_string();
    };

    let use_windows_sep = dst_raw.contains('\\') && !dst_raw.contains('/');
    let dst_clean = dst_raw.trim().trim_end_matches(['/', '\\']);

    if remainder.is_empty() {
        return dst_clean.to_string();
    }

    if use_windows_sep {
        let win_rem = remainder.replace('/', "\\");
        format!("{dst_clean}\\{win_rem}")
    } else {
        let posix_base = dst_clean.replace('\\', "/");
        let posix_rem = remainder.replace('\\', "/");
        if posix_base.is_empty() {
            format!("/{posix_rem}")
        } else {
            format!("{posix_base}/{posix_rem}")
        }
    }
}

fn normalize_mapping_path(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed == "/" {
        return "/".to_string();
    }
    trimmed.trim_end_matches('/').to_string()
}

fn strip_path_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    if prefix == "/" {
        return path.strip_prefix('/');
    }
    let case_insensitive = has_windows_drive(prefix) || has_windows_drive(path);
    let matches_prefix = if case_insensitive {
        path.len() >= prefix.len()
            && path
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    } else {
        path.starts_with(prefix)
    };

    if !matches_prefix {
        return None;
    }

    let rest = &path[prefix.len()..];
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix('/')
    }
}

fn has_windows_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

// ---------------------------------------------------------------------------
// 3. Function Breakpoints & Data Breakpoints (Watchpoints)
// ---------------------------------------------------------------------------

/// Function breakpoint triggered whenever execution enters `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionBreakpoint {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    pub enabled: bool,
    pub verified: bool,
}

/// Memory access kind that triggers a DAP data breakpoint (watchpoint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataBreakpointAccess {
    Read,
    Write,
    ReadWrite,
}

impl DataBreakpointAccess {
    /// Canonical DAP wire value for `DataBreakpoint.accessType`.
    pub fn dap_wire_value(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::ReadWrite => "readWrite",
        }
    }
}

/// Data breakpoint (watchpoint) triggered when a variable or memory address is read/written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBreakpoint {
    pub id: String,
    pub data_id: String,
    pub label: String,
    pub access_type: DataBreakpointAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    pub enabled: bool,
    pub verified: bool,
}

/// Registry managing DAP function breakpoints and data breakpoints (watchpoints).
#[derive(Debug, Clone, Default)]
pub struct WatchpointRegistry {
    function_breakpoints: BTreeMap<String, FunctionBreakpoint>,
    data_breakpoints: BTreeMap<String, DataBreakpoint>,
    next_id: u64,
}

impl WatchpointRegistry {
    pub fn new() -> Self {
        Self {
            function_breakpoints: BTreeMap::new(),
            data_breakpoints: BTreeMap::new(),
            next_id: 1,
        }
    }

    fn alloc_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Registers a new function breakpoint by function/symbol name.
    pub fn add_function_breakpoint(
        &mut self,
        name: impl Into<String>,
        condition: Option<String>,
        hit_condition: Option<String>,
    ) -> DcResult<FunctionBreakpoint> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Function breakpoint name must not be empty",
            ));
        }
        let bp = FunctionBreakpoint {
            id: self.alloc_id("fbp"),
            name,
            condition: clean_opt(condition),
            hit_condition: clean_opt(hit_condition),
            enabled: true,
            verified: false,
        };
        self.function_breakpoints.insert(bp.id.clone(), bp.clone());
        Ok(bp)
    }

    pub fn remove_function_breakpoint(&mut self, id: &str) -> bool {
        self.function_breakpoints.remove(id).is_some()
    }

    pub fn set_function_breakpoint_enabled(&mut self, id: &str, enabled: bool) -> bool {
        let Some(bp) = self.function_breakpoints.get_mut(id) else {
            return false;
        };
        bp.enabled = enabled;
        true
    }

    pub fn mark_function_verified(&mut self, id: &str, verified: bool) -> bool {
        let Some(bp) = self.function_breakpoints.get_mut(id) else {
            return false;
        };
        bp.verified = verified;
        true
    }

    pub fn list_function_breakpoints(&self) -> Vec<FunctionBreakpoint> {
        self.function_breakpoints.values().cloned().collect()
    }

    /// Registers a new data breakpoint (watchpoint) for `data_id`.
    pub fn add_data_breakpoint(
        &mut self,
        data_id: impl Into<String>,
        label: impl Into<String>,
        access_type: DataBreakpointAccess,
        condition: Option<String>,
        hit_condition: Option<String>,
    ) -> DcResult<DataBreakpoint> {
        let data_id = data_id.into().trim().to_string();
        if data_id.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Data breakpoint dataId must not be empty",
            ));
        }
        let label_raw = label.into();
        let label = if label_raw.trim().is_empty() {
            data_id.clone()
        } else {
            label_raw.trim().to_string()
        };
        let bp = DataBreakpoint {
            id: self.alloc_id("dbp"),
            data_id,
            label,
            access_type,
            condition: clean_opt(condition),
            hit_condition: clean_opt(hit_condition),
            enabled: true,
            verified: false,
        };
        self.data_breakpoints.insert(bp.id.clone(), bp.clone());
        Ok(bp)
    }

    pub fn remove_data_breakpoint(&mut self, id: &str) -> bool {
        self.data_breakpoints.remove(id).is_some()
    }

    pub fn set_data_breakpoint_enabled(&mut self, id: &str, enabled: bool) -> bool {
        let Some(bp) = self.data_breakpoints.get_mut(id) else {
            return false;
        };
        bp.enabled = enabled;
        true
    }

    pub fn mark_data_verified(&mut self, id: &str, verified: bool) -> bool {
        let Some(bp) = self.data_breakpoints.get_mut(id) else {
            return false;
        };
        bp.verified = verified;
        true
    }

    pub fn list_data_breakpoints(&self) -> Vec<DataBreakpoint> {
        self.data_breakpoints.values().cloned().collect()
    }

    /// Builds DAP `setFunctionBreakpoints` request arguments containing only enabled entries.
    pub fn to_dap_function_breakpoints_args(&self) -> Value {
        let bps: Vec<Value> = self
            .function_breakpoints
            .values()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("name".to_string(), Value::String(bp.name.clone()));
                if let Some(cond) = &bp.condition {
                    obj.insert("condition".to_string(), Value::String(cond.clone()));
                }
                if let Some(hit) = &bp.hit_condition {
                    obj.insert("hitCondition".to_string(), Value::String(hit.clone()));
                }
                Value::Object(obj)
            })
            .collect();
        json!({ "breakpoints": bps })
    }

    /// Builds DAP `setDataBreakpoints` request arguments containing only enabled entries.
    pub fn to_dap_data_breakpoints_args(&self) -> Value {
        let bps: Vec<Value> = self
            .data_breakpoints
            .values()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("dataId".to_string(), Value::String(bp.data_id.clone()));
                obj.insert(
                    "accessType".to_string(),
                    Value::String(bp.access_type.dap_wire_value().to_string()),
                );
                if let Some(cond) = &bp.condition {
                    obj.insert("condition".to_string(), Value::String(cond.clone()));
                }
                if let Some(hit) = &bp.hit_condition {
                    obj.insert("hitCondition".to_string(), Value::String(hit.clone()));
                }
                Value::Object(obj)
            })
            .collect();
        json!({ "breakpoints": bps })
    }
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// 4. Disassembly View & Hex Memory Inspector
// ---------------------------------------------------------------------------

/// Single disassembled machine instruction returned by DAP `disassemble`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisassemblyInstruction {
    pub address: String,
    pub opcodes: String,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// Single row in the Hex Memory Inspector table (`GuiExpert Table`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRow {
    pub address: String,
    pub hex_bytes: Vec<String>,
    pub ascii: String,
    pub changed_indices: Vec<usize>,
}

/// Complete memory inspector snapshot with formatted hex/ASCII rows and diff highlights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexMemorySnapshot {
    pub memory_reference: String,
    pub base_address: u64,
    pub bytes_per_row: usize,
    pub total_bytes: usize,
    pub rows: Vec<MemoryRow>,
}

/// Formats raw memory bytes into [`MemoryRow`] entries with ASCII preview and changed-byte indices.
///
/// If `bytes_per_row == 0`, defaults to 16 bytes per row.
pub fn build_hex_memory_rows(
    base_addr: u64,
    bytes: &[u8],
    prev_bytes: Option<&[u8]>,
    bytes_per_row: usize,
) -> Vec<MemoryRow> {
    let width = if bytes_per_row == 0 {
        16
    } else {
        bytes_per_row
    };
    let mut rows = Vec::with_capacity(bytes.len().div_ceil(width));

    for (chunk_idx, chunk) in bytes.chunks(width).enumerate() {
        let offset = chunk_idx.saturating_mul(width);
        let row_addr = base_addr.saturating_add(offset as u64);
        let mut hex_bytes = Vec::with_capacity(chunk.len());
        let mut ascii = String::with_capacity(chunk.len());
        let mut changed_indices = Vec::new();

        for (col_idx, &byte) in chunk.iter().enumerate() {
            hex_bytes.push(format!("{byte:02x}"));
            let ch = if (0x20..=0x7e).contains(&byte) {
                byte as char
            } else {
                '.'
            };
            ascii.push(ch);

            if let Some(prev) = prev_bytes {
                let global_idx = offset.saturating_add(col_idx);
                if prev.get(global_idx).copied() != Some(byte) {
                    changed_indices.push(col_idx);
                }
            }
        }

        rows.push(MemoryRow {
            address: format!("0x{row_addr:016x}"),
            hex_bytes,
            ascii,
            changed_indices,
        });
    }

    rows
}

/// Returns a deterministic mock disassembly listing for tests and browser preview mode.
pub fn mock_disassembly_listing() -> Vec<DisassemblyInstruction> {
    vec![
        DisassemblyInstruction {
            address: "0x0000000100003f40".to_string(),
            opcodes: "55".to_string(),
            instruction: "push   rbp".to_string(),
            symbol: Some("dc_checkout::apply_discount".to_string()),
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(1),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f41".to_string(),
            opcodes: "48 89 e5".to_string(),
            instruction: "mov    rbp, rsp".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(1),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f44".to_string(),
            opcodes: "f2 0f 59 c1".to_string(),
            instruction: "mulsd  xmm0, xmm1".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(2),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f48".to_string(),
            opcodes: "f2 0f 5c d0".to_string(),
            instruction: "subsd  xmm2, xmm0".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(3),
        },
        DisassemblyInstruction {
            address: "0x0000000100003f4c".to_string(),
            opcodes: "5d c3".to_string(),
            instruction: "pop    rbp; ret".to_string(),
            symbol: None,
            source_file: Some("/workspace/src/checkout.rs".to_string()),
            line: Some(4),
        },
    ]
}

/// Returns a deterministic mock [`HexMemorySnapshot`] with changed bytes highlighted.
pub fn mock_memory_snapshot() -> HexMemorySnapshot {
    let base_address: u64 = 0x0000_7ff6_0010_4000;
    let prev = b"DevCommander\x00\x00\x01\x00state=init\x00\x00\x00\x00\x00\x00";
    let curr = b"DevCommander\x00\x00\x02\x00state=step\x00\x00\x00\x00\x00\x00";
    let bytes_per_row = 16;
    let rows = build_hex_memory_rows(base_address, curr, Some(prev), bytes_per_row);
    HexMemorySnapshot {
        memory_reference: format!("0x{base_address:016x}"),
        base_address,
        bytes_per_row,
        total_bytes: curr.len(),
        rows,
    }
}

// ---------------------------------------------------------------------------
// 5. Compound Multi-Session & Control Flow Targets
// ---------------------------------------------------------------------------

/// Entry representing one live debug session within a multi-session compound coordinator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompoundSessionEntry {
    pub session_id: String,
    pub name: String,
    pub adapter: DebugAdapterKind,
    pub state: DebugSessionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_thread_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compound_name: Option<String>,
    pub stop_all: bool,
}

/// Coordinates parallel debug sessions (e.g. Rust Backend + Angular Frontend) and compound lifecycle.
#[derive(Debug, Clone, Default)]
pub struct CompoundSessionCoordinator {
    sessions: BTreeMap<String, CompoundSessionEntry>,
    active_session_id: Option<String>,
}

impl CompoundSessionCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a standalone or compound debug session.
    pub fn register_session(&mut self, entry: CompoundSessionEntry) -> DcResult<()> {
        if entry.session_id.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Debug session_id must not be empty",
            ));
        }
        if self.active_session_id.is_none() {
            self.active_session_id = Some(entry.session_id.clone());
        }
        self.sessions.insert(entry.session_id.clone(), entry);
        Ok(())
    }

    /// Registers a bundle of sessions belonging to a named `launch.json` compound configuration.
    pub fn start_compound(
        &mut self,
        compound_name: impl Into<String>,
        entries: Vec<CompoundSessionEntry>,
        stop_all: bool,
    ) -> DcResult<Vec<String>> {
        let compound_name = compound_name.into();
        if compound_name.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Compound name must not be empty",
            ));
        }
        let mut ids = Vec::with_capacity(entries.len());
        for mut entry in entries {
            entry.compound_name = Some(compound_name.clone());
            entry.stop_all = stop_all;
            let id = entry.session_id.clone();
            self.register_session(entry)?;
            ids.push(id);
        }
        Ok(ids)
    }

    /// Switches the focused session in the Call Stack / Variables UI.
    pub fn set_active_session(&mut self, session_id: &str) -> DcResult<()> {
        if !self.sessions.contains_key(session_id) {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Debug session not found: {session_id}"),
            ));
        }
        self.active_session_id = Some(session_id.to_string());
        Ok(())
    }

    pub fn active_session(&self) -> Option<&CompoundSessionEntry> {
        self.active_session_id
            .as_deref()
            .and_then(|id| self.sessions.get(id))
    }

    /// Updates a session's state. If `state == Terminated` and `stop_all == true`, cascades
    /// termination to all sibling sessions in the same compound and returns affected sibling IDs.
    pub fn update_session_state(
        &mut self,
        session_id: &str,
        state: DebugSessionState,
    ) -> DcResult<Vec<String>> {
        let (compound_to_stop, should_stop_all) = {
            let entry = self.sessions.get_mut(session_id).ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Debug session not found: {session_id}"),
                )
            })?;
            entry.state = state;
            (entry.compound_name.clone(), entry.stop_all)
        };

        let mut cascaded = Vec::new();
        if state == DebugSessionState::Terminated
            && should_stop_all
            && let Some(compound) = compound_to_stop
        {
            for (id, sibling) in &mut self.sessions {
                if id != session_id
                    && sibling.compound_name.as_deref() == Some(compound.as_str())
                    && sibling.state != DebugSessionState::Terminated
                {
                    sibling.state = DebugSessionState::Terminated;
                    cascaded.push(id.clone());
                }
            }
        }
        Ok(cascaded)
    }

    /// Stops all sessions belonging to `compound_name` and returns their session IDs.
    pub fn stop_compound(&mut self, compound_name: &str) -> Vec<String> {
        let mut stopped = Vec::new();
        for (id, entry) in &mut self.sessions {
            if entry.compound_name.as_deref() == Some(compound_name)
                && entry.state != DebugSessionState::Terminated
            {
                entry.state = DebugSessionState::Terminated;
                stopped.push(id.clone());
            }
        }
        stopped
    }

    /// Stops every active session across all compounds and standalone sessions.
    pub fn stop_all_sessions(&mut self) -> Vec<String> {
        let mut stopped = Vec::new();
        for (id, entry) in &mut self.sessions {
            if entry.state != DebugSessionState::Terminated {
                entry.state = DebugSessionState::Terminated;
                stopped.push(id.clone());
            }
        }
        stopped
    }

    pub fn remove_session(&mut self, session_id: &str) -> bool {
        let removed = self.sessions.remove(session_id).is_some();
        if removed && self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = self.sessions.keys().next().cloned();
        }
        removed
    }

    pub fn sessions(&self) -> Vec<CompoundSessionEntry> {
        self.sessions.values().cloned().collect()
    }
}

/// Target callable returned by DAP `stepInTargets` for a multi-call line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepInTarget {
    pub id: u64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

/// Target execution location returned by DAP `gotoTargets` (`Jump to Cursor / Set Next Statement`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GotoTarget {
    pub id: u64,
    pub label: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction_pointer_reference: Option<String>,
}

/// Deterministic mock `stepInTargets` entries for a chained function call line.
pub fn mock_step_in_targets() -> Vec<StepInTarget> {
    vec![
        StepInTarget {
            id: 1,
            label: "applyDiscount(subtotal, 0.1)".to_string(),
            line: Some(9),
            column: Some(22),
        },
        StepInTarget {
            id: 2,
            label: "roundCurrency(...)".to_string(),
            line: Some(9),
            column: Some(50),
        },
    ]
}

/// Deterministic mock `gotoTargets` entries for `Jump to Cursor / Set Next Statement`.
pub fn mock_goto_targets() -> Vec<GotoTarget> {
    vec![
        GotoTarget {
            id: 101,
            label: "line 9: const discounted = applyDiscount(...)".to_string(),
            line: 9,
            column: Some(3),
            instruction_pointer_reference: Some("0x0000000100003f44".to_string()),
        },
        GotoTarget {
            id: 102,
            label: "line 12: return total;".to_string(),
            line: 12,
            column: Some(3),
            instruction_pointer_reference: Some("0x0000000100003f4c".to_string()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unix_and_windows_processes_and_detects_debug_ports() {
        let unix_sample = "\
  101 /usr/local/bin/node node --inspect-brk=0.0.0.0:9229 server.js
  202 /usr/bin/deno deno run --inspect=9230 main.ts
  303 /opt/chrome/chromium chromium --remote-debugging-port=9222
  404 ./target/debug/dev-commander ./target/debug/dev-commander
";
        let unix_procs = parse_unix_ps_output(unix_sample);
        assert_eq!(unix_procs.len(), 4);
        // Processes with debug ports should be sorted first.
        assert!(unix_procs[0].debug_port.is_some());
        let node = unix_procs.iter().find(|p| p.pid == 101).expect("node proc");
        assert_eq!(node.debug_port, Some(9229));
        assert_eq!(node.runtime, "node");

        let chrome = unix_procs
            .iter()
            .find(|p| p.pid == 303)
            .expect("chrome proc");
        assert_eq!(chrome.debug_port, Some(9222));
        assert_eq!(chrome.runtime, "chromium");

        let rust_bin = unix_procs.iter().find(|p| p.pid == 404).expect("rust proc");
        assert_eq!(rust_bin.debug_port, None);
        assert_eq!(rust_bin.runtime, "rust");

        let win_sample = "5512|node.exe|node.exe --inspect=9231 C:\\app\\index.js\r\n6000|app.exe|C:\\repo\\target\\debug\\app.exe\r\n";
        let win_procs = parse_windows_process_output(win_sample);
        assert_eq!(win_procs.len(), 2);
        assert_eq!(win_procs[0].pid, 5512);
        assert_eq!(win_procs[0].debug_port, Some(9231));
        assert_eq!(win_procs[1].runtime, "rust");

        let mock = mock_attachable_processes();
        assert_eq!(filter_attachable_processes(&mock, "9229").len(), 1);
        assert_eq!(filter_attachable_processes(&mock, "deno").len(), 1);
    }

    #[test]
    fn bidirectional_remote_path_mapping_uses_longest_prefix_and_boundary_safety() {
        let mappings = vec![
            SourcePathMapping {
                local_root: "/Users/dev/project".to_string(),
                remote_root: "/app".to_string(),
            },
            SourcePathMapping {
                local_root: "/Users/dev/project/packages/api".to_string(),
                remote_root: "/srv/api".to_string(),
            },
        ];

        assert_eq!(
            map_local_to_remote("/Users/dev/project/src/main.ts", &mappings),
            "/app/src/main.ts"
        );
        // Most specific mapping must win over parent root.
        assert_eq!(
            map_local_to_remote("/Users/dev/project/packages/api/handler.ts", &mappings),
            "/srv/api/handler.ts"
        );
        assert_eq!(
            map_remote_to_local("/srv/api/handler.ts", &mappings),
            "/Users/dev/project/packages/api/handler.ts"
        );
        // Segment boundary safety: `/app-v2` must NOT match `/app`!
        assert_eq!(
            map_remote_to_local("/app-v2/index.ts", &mappings),
            "/app-v2/index.ts"
        );

        // Windows local <-> Linux container mapping
        let win_mappings = vec![SourcePathMapping {
            local_root: r"C:\Work\DevCommander".to_string(),
            remote_root: "/workspace".to_string(),
        }];
        assert_eq!(
            map_local_to_remote(r"c:\work\devcommander\src\lib.rs", &win_mappings),
            "/workspace/src/lib.rs"
        );
        assert_eq!(
            map_remote_to_local("/workspace/src/lib.rs", &win_mappings),
            r"C:\Work\DevCommander\src\lib.rs"
        );
    }

    #[test]
    fn watchpoint_registry_manages_function_and_data_breakpoints_for_dap() {
        let mut reg = WatchpointRegistry::new();
        let fbp1 = reg
            .add_function_breakpoint("calculateTotal", Some("items.length > 0".to_string()), None)
            .expect("add fbp1");
        let fbp2 = reg
            .add_function_breakpoint("applyDiscount", None, Some(">=3".to_string()))
            .expect("add fbp2");
        assert!(reg.set_function_breakpoint_enabled(&fbp2.id, false));
        assert!(reg.mark_function_verified(&fbp1.id, true));

        let fn_args = reg.to_dap_function_breakpoints_args();
        let fn_arr = fn_args["breakpoints"]
            .as_array()
            .expect("fn breakpoints array");
        assert_eq!(fn_arr.len(), 1);
        assert_eq!(fn_arr[0]["name"], "calculateTotal");

        let dbp = reg
            .add_data_breakpoint(
                "var:subtotal",
                "subtotal",
                DataBreakpointAccess::ReadWrite,
                Some("subtotal > 50".to_string()),
                None,
            )
            .expect("add dbp");
        assert!(reg.mark_data_verified(&dbp.id, true));

        let data_args = reg.to_dap_data_breakpoints_args();
        let data_arr = data_args["breakpoints"]
            .as_array()
            .expect("data breakpoints array");
        assert_eq!(data_arr.len(), 1);
        assert_eq!(data_arr[0]["dataId"], "var:subtotal");
        assert_eq!(data_arr[0]["accessType"], "readWrite");

        assert!(reg.add_function_breakpoint("   ", None, None).is_err());
        assert!(
            reg.add_data_breakpoint("", "x", DataBreakpointAccess::Write, None, None)
                .is_err()
        );
    }

    #[test]
    fn hex_memory_builder_formats_rows_ascii_and_highlights_changed_bytes() {
        let prev = [0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x00, 0x01, 0x02, 0x41, 0x42];
        let curr = [0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x00, 0x09, 0x02, 0x41, 0x5a];

        let rows = build_hex_memory_rows(0x1000, &curr, Some(&prev), 8);
        assert_eq!(rows.len(), 2);

        assert_eq!(rows[0].address, "0x0000000000001000");
        assert_eq!(rows[0].hex_bytes[0], "48");
        assert_eq!(rows[0].ascii, "Hello...");
        assert_eq!(rows[0].changed_indices, vec![6]);

        assert_eq!(rows[1].address, "0x0000000000001008");
        assert_eq!(rows[1].ascii, "AZ");
        assert_eq!(rows[1].changed_indices, vec![1]);

        let snap = mock_memory_snapshot();
        assert_eq!(snap.rows.len(), 2);
        assert!(!snap.rows[0].changed_indices.is_empty());
        assert!(!snap.rows[1].changed_indices.is_empty());
        assert!(!mock_disassembly_listing().is_empty());
    }

    #[test]
    fn compound_coordinator_switches_sessions_and_cascades_stop_all() {
        let mut coord = CompoundSessionCoordinator::new();
        let ids = coord
            .start_compound(
                "Fullstack",
                vec![
                    CompoundSessionEntry {
                        session_id: "sess-rust".to_string(),
                        name: "Rust Backend".to_string(),
                        adapter: DebugAdapterKind::CodeLldb,
                        state: DebugSessionState::Running,
                        active_thread_id: Some(1),
                        compound_name: None,
                        stop_all: false,
                    },
                    CompoundSessionEntry {
                        session_id: "sess-ng".to_string(),
                        name: "Angular UI".to_string(),
                        adapter: DebugAdapterKind::Browser,
                        state: DebugSessionState::Running,
                        active_thread_id: Some(2),
                        compound_name: None,
                        stop_all: false,
                    },
                ],
                true,
            )
            .expect("start compound");
        assert_eq!(ids.len(), 2);
        assert_eq!(
            coord.active_session().map(|s| s.session_id.as_str()),
            Some("sess-rust")
        );

        coord
            .set_active_session("sess-ng")
            .expect("switch to angular");
        assert_eq!(
            coord.active_session().map(|s| s.session_id.as_str()),
            Some("sess-ng")
        );

        let cascaded = coord
            .update_session_state("sess-rust", DebugSessionState::Terminated)
            .expect("terminate backend");
        assert_eq!(cascaded, vec!["sess-ng".to_string()]);
        assert!(
            coord
                .sessions()
                .iter()
                .all(|s| s.state == DebugSessionState::Terminated)
        );

        assert_eq!(mock_step_in_targets().len(), 2);
        assert_eq!(mock_goto_targets().len(), 2);
    }

    #[test]
    fn advanced_debug_dtos_serialize_with_camel_case_keys() {
        let proc_json = serde_json::to_string(&mock_attachable_processes()[0]).expect("proc json");
        assert!(proc_json.contains("\"commandLine\""));
        assert!(proc_json.contains("\"debugPort\""));

        let snap_json = serde_json::to_string(&mock_memory_snapshot()).expect("snap json");
        assert!(snap_json.contains("\"memoryReference\""));
        assert!(snap_json.contains("\"bytesPerRow\""));
        assert!(snap_json.contains("\"changedIndices\""));
    }
}
