use serde::{Deserialize, Serialize};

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
