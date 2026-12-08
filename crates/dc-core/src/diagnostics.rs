use crate::app_info::current_app_info;
use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_bytes;
use crate::security::{redact_secrets_in_text, scan_text_for_secrets};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const LOGS_DIR_NAME: &str = "logs";
const LOG_FILE_NAME: &str = "dev-commander.log";
const MAX_COLLECTED_PROCESSES: usize = 64;

/// Resource utilization snapshot for an IDE subsystem or child process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProcessResourceSnapshot {
    pub pid: u32,
    pub name: String,
    pub subsystem: String,
    pub cpu_percent: f32,
    pub rss_kb: u64,
    pub uptime_secs: u64,
    pub command: String,
}

/// Collects live process resource snapshots using OS-native tooling gated behind `#[cfg]`.
pub fn collect_process_snapshots() -> Vec<ProcessResourceSnapshot> {
    let list = platform_collect_process_snapshots();
    if list.is_empty() {
        return vec![current_process_fallback_snapshot()];
    }
    list
}

#[cfg(unix)]
fn platform_collect_process_snapshots() -> Vec<ProcessResourceSnapshot> {
    use std::process::Command;

    // Include `ppid=` so IDE telemetry is scoped to Dev Commander and its child process tree
    // (WebView helpers, LSP servers, PTY shells, build tasks) rather than unrelated OS apps.
    let Ok(output) = Command::new("ps")
        .args(["-eo", "pid=,ppid=,pcpu=,rss=,etime=,args="])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let self_pid = std::process::id();
    #[allow(unused_mut)]
    let mut rows = parse_ps_process_tree_snapshots(&stdout, self_pid);
    #[cfg(target_os = "linux")]
    {
        for row in &mut rows {
            if let Ok(raw_bytes) = std::fs::read(format!("/proc/{}/cmdline", row.pid))
                && !raw_bytes.is_empty()
            {
                let full_cmd = String::from_utf8_lossy(&raw_bytes)
                    .replace('\0', " ")
                    .trim()
                    .to_string();
                if !full_cmd.is_empty() {
                    let safe = redact_secrets_in_text(&full_cmd);
                    row.subsystem = if row.pid == self_pid {
                        "ide-shell".to_string()
                    } else {
                        classify_subsystem(&row.name, &safe)
                    };
                    row.command = safe;
                }
            }
        }
    }
    rows
}

#[cfg(windows)]
fn platform_collect_process_snapshots() -> Vec<ProcessResourceSnapshot> {
    use std::process::Command;

    if let Ok(output) = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Process | Select-Object Id,ProcessName,CPU,WorkingSet64,StartTime | ConvertTo-Json -Compress",
        ])
        .output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = parse_powershell_process_snapshots(&stdout);
        if !parsed.is_empty() {
            return parsed;
        }
    }

    let Ok(output) = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_tasklist_process_snapshots(&stdout)
}

#[cfg(not(any(unix, windows)))]
fn platform_collect_process_snapshots() -> Vec<ProcessResourceSnapshot> {
    Vec::new()
}

fn current_process_fallback_snapshot() -> ProcessResourceSnapshot {
    ProcessResourceSnapshot {
        pid: std::process::id(),
        name: "dev-commander".to_string(),
        subsystem: "ide-shell".to_string(),
        cpu_percent: 0.0,
        rss_kb: 0,
        uptime_secs: 0,
        command: "dev-commander".to_string(),
    }
}

/// Parses Unix `ps -eo pid=,ppid=,pcpu=,rss=,etime=,args=` output and returns only
/// `root_pid` and its descendant processes so IDE telemetry excludes unrelated OS apps.
pub fn parse_ps_process_tree_snapshots(
    output: &str,
    root_pid: u32,
) -> Vec<ProcessResourceSnapshot> {
    let mut parsed: Vec<(u32, ProcessResourceSnapshot)> = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(pid_str) = parts.next() else {
            continue;
        };
        let Some(ppid_str) = parts.next() else {
            continue;
        };
        let Some(cpu_str) = parts.next() else {
            continue;
        };
        let Some(rss_str) = parts.next() else {
            continue;
        };
        let Some(etime_str) = parts.next() else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }

        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let Ok(ppid) = ppid_str.parse::<u32>() else {
            continue;
        };
        let cpu_percent = cpu_str.replace(',', ".").parse::<f32>().unwrap_or(0.0);
        let rss_kb = rss_str.parse::<u64>().unwrap_or(0);
        let uptime_secs = parse_etime_seconds(etime_str);
        let raw_cmd = rest.join(" ");
        let command = redact_secrets_in_text(&raw_cmd);
        let first_arg = rest.first().copied().unwrap_or(&command);
        let name = Path::new(first_arg)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(first_arg)
            .to_string();
        let subsystem = if pid == root_pid {
            "ide-shell".to_string()
        } else {
            classify_subsystem(&name, &command)
        };

        parsed.push((
            ppid,
            ProcessResourceSnapshot {
                pid,
                name,
                subsystem,
                cpu_percent,
                rss_kb,
                uptime_secs,
                command,
            },
        ));
    }

    let mut included: HashSet<u32> = HashSet::new();
    included.insert(root_pid);
    loop {
        let mut added = false;
        for (ppid, row) in &parsed {
            if included.contains(ppid) && included.insert(row.pid) {
                added = true;
            }
        }
        if !added {
            break;
        }
    }

    let mut rows: Vec<ProcessResourceSnapshot> = parsed
        .into_iter()
        .filter_map(|(_, row)| included.contains(&row.pid).then_some(row))
        .collect();

    rows.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb).then_with(|| a.pid.cmp(&b.pid)));
    rows.truncate(MAX_COLLECTED_PROCESSES);
    rows
}

/// Parses Unix `ps -eo pid=,pcpu=,rss=,etime=,comm=` output into `ProcessResourceSnapshot` rows.
pub fn parse_ps_process_snapshots(output: &str) -> Vec<ProcessResourceSnapshot> {
    let mut rows = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(pid_str) = parts.next() else {
            continue;
        };
        let Some(cpu_str) = parts.next() else {
            continue;
        };
        let Some(rss_str) = parts.next() else {
            continue;
        };
        let Some(etime_str) = parts.next() else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }

        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let cpu_percent = cpu_str.replace(',', ".").parse::<f32>().unwrap_or(0.0);
        let rss_kb = rss_str.parse::<u64>().unwrap_or(0);
        let uptime_secs = parse_etime_seconds(etime_str);
        let raw_cmd = rest.join(" ");
        let command = redact_secrets_in_text(&raw_cmd);
        let first_arg = rest.first().copied().unwrap_or(&command);
        let name = Path::new(first_arg)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(first_arg)
            .to_string();
        let subsystem = classify_subsystem(&name, &command);

        rows.push(ProcessResourceSnapshot {
            pid,
            name,
            subsystem,
            cpu_percent,
            rss_kb,
            uptime_secs,
            command,
        });
    }

    rows.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb).then_with(|| a.pid.cmp(&b.pid)));
    rows.truncate(MAX_COLLECTED_PROCESSES);
    rows
}

/// Parses PowerShell `Get-Process | Select-Object Id,ProcessName,CPU,WorkingSet64,StartTime | ConvertTo-Json`
/// output into `ProcessResourceSnapshot` rows with real CPU and RSS metrics on Windows.
pub fn parse_powershell_process_snapshots(output: &str) -> Vec<ProcessResourceSnapshot> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return Vec::new();
    };
    let items: Vec<&serde_json::Value> = match &val {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        serde_json::Value::Object(_) => vec![&val],
        _ => return Vec::new(),
    };
    let mut rows = Vec::new();
    for item in items {
        let Some(pid) = item
            .get("Id")
            .and_then(serde_json::Value::as_u64)
            .and_then(|p| u32::try_from(p).ok())
        else {
            continue;
        };
        let name = item
            .get("ProcessName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let cpu_percent = item
            .get("CPU")
            .and_then(serde_json::Value::as_f64)
            .map(|c| c as f32)
            .unwrap_or(0.0);
        let rss_kb = item
            .get("WorkingSet64")
            .and_then(serde_json::Value::as_u64)
            .map(|b| b / 1024)
            .unwrap_or(0);
        let uptime_secs = item
            .get("UptimeSecs")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let subsystem = classify_subsystem(&name, &name);
        rows.push(ProcessResourceSnapshot {
            pid,
            name: name.clone(),
            subsystem,
            cpu_percent,
            rss_kb,
            uptime_secs,
            command: name,
        });
    }
    rows.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb).then_with(|| a.pid.cmp(&b.pid)));
    rows.truncate(MAX_COLLECTED_PROCESSES);
    rows
}

/// Parses Windows `tasklist /FO CSV /NH` output into `ProcessResourceSnapshot` rows.
pub fn parse_tasklist_process_snapshots(output: &str) -> Vec<ProcessResourceSnapshot> {
    let mut rows = Vec::new();

    for line in output.lines() {
        let fields = split_csv_quoted(line);
        if fields.len() < 5 {
            continue;
        }
        let name = fields[0].trim().to_string();
        let Ok(pid) = fields[1].trim().parse::<u32>() else {
            continue;
        };
        let mem_digits: String = fields[4].chars().filter(char::is_ascii_digit).collect();
        let rss_kb = mem_digits.parse::<u64>().unwrap_or(0);
        let subsystem = classify_subsystem(&name, &name);

        rows.push(ProcessResourceSnapshot {
            pid,
            name: name.clone(),
            subsystem,
            cpu_percent: 0.0,
            rss_kb,
            uptime_secs: 0,
            command: name,
        });
    }

    rows.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb).then_with(|| a.pid.cmp(&b.pid)));
    rows.truncate(MAX_COLLECTED_PROCESSES);
    rows
}

/// Deterministic mock process snapshots for unit tests only.
#[cfg(test)]
pub fn mock_process_snapshots() -> Vec<ProcessResourceSnapshot> {
    vec![
        ProcessResourceSnapshot {
            pid: 1001,
            name: "dev-commander".to_string(),
            subsystem: "ide-shell".to_string(),
            cpu_percent: 2.4,
            rss_kb: 184_320,
            uptime_secs: 1_845,
            command: "dev-commander --workspace /repo".to_string(),
        },
        ProcessResourceSnapshot {
            pid: 1024,
            name: "vtsls".to_string(),
            subsystem: "lsp".to_string(),
            cpu_percent: 1.8,
            rss_kb: 245_760,
            uptime_secs: 1_820,
            command: "node vtsls --stdio".to_string(),
        },
        ProcessResourceSnapshot {
            pid: 1031,
            name: "rust-analyzer".to_string(),
            subsystem: "lsp".to_string(),
            cpu_percent: 3.1,
            rss_kb: 412_672,
            uptime_secs: 1_810,
            command: "rust-analyzer".to_string(),
        },
        ProcessResourceSnapshot {
            pid: 1058,
            name: "zsh".to_string(),
            subsystem: "terminal".to_string(),
            cpu_percent: 0.1,
            rss_kb: 12_288,
            uptime_secs: 920,
            command: "/bin/zsh -l".to_string(),
        },
    ]
}

fn classify_subsystem(name: &str, command: &str) -> String {
    let lower = format!(
        "{} {}",
        name.to_ascii_lowercase(),
        command.to_ascii_lowercase()
    );
    if lower.contains("dev-commander") || lower.contains("dev commander") {
        "ide-shell".to_string()
    } else if lower.contains("rust-analyzer")
        || lower.contains("vtsls")
        || lower.contains("tsserver")
        || lower.contains("language-server")
    {
        "lsp".to_string()
    } else if lower.contains("zsh")
        || lower.contains("bash")
        || lower.contains("pwsh")
        || lower.contains("fish")
    {
        "terminal".to_string()
    } else if lower.contains("node") || lower.contains("cargo") || lower.contains("pnpm") {
        "task".to_string()
    } else {
        "system".to_string()
    }
}

fn parse_etime_seconds(raw: &str) -> u64 {
    let trimmed = raw.trim();
    let (days, rest) = match trimmed.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().unwrap_or(0), r),
        None => (0, trimmed),
    };
    let nums: Vec<u64> = rest
        .split(':')
        .filter_map(|p| p.parse::<u64>().ok())
        .collect();
    let hms = match nums.as_slice() {
        [m, s] => m.saturating_mul(60).saturating_add(*s),
        [h, m, s] => h
            .saturating_mul(3600)
            .saturating_add(m.saturating_mul(60))
            .saturating_add(*s),
        [s] => *s,
        _ => 0,
    };
    days.saturating_mul(86_400).saturating_add(hms)
}

fn split_csv_quoted(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    let _ = chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

// ---------------------------------------------------------------------------
// Structured Rotating Logger (with Automatic Secret Redaction)
// ---------------------------------------------------------------------------

/// Severity level for structured IDE log entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

/// Single structured log record serialized as JSONL in `logs/dev-commander.log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp_ms: u64,
    pub level: LogLevel,
    pub subsystem: String,
    pub message: String,
}

/// Thread-safe size-rotating structured logger that automatically redacts secrets before writing.
pub struct RotatingLogger {
    logs_dir: PathBuf,
    max_bytes: u64,
    max_files: usize,
    lock: Mutex<()>,
}

impl RotatingLogger {
    /// Creates a rotating logger writing to `config_dir/logs/dev-commander.log`.
    pub fn new(config_dir: &Path, max_bytes: u64, max_files: usize) -> Self {
        Self {
            logs_dir: config_dir.join(LOGS_DIR_NAME),
            max_bytes: max_bytes.max(128),
            max_files: max_files.max(1),
            lock: Mutex::new(()),
        }
    }

    pub fn log_path(&self) -> PathBuf {
        self.logs_dir.join(LOG_FILE_NAME)
    }

    /// Writes a redacted structured log entry, rotating log files when `max_bytes` would be exceeded.
    pub fn log(&self, level: LogLevel, subsystem: &str, message: &str) -> DcResult<LogEntry> {
        let redacted_message = redact_secrets_in_text(message);
        let clean_subsystem = if subsystem.trim().is_empty() {
            "core".to_string()
        } else {
            subsystem.trim().to_ascii_lowercase()
        };

        let entry = LogEntry {
            timestamp_ms: current_epoch_ms(),
            level,
            subsystem: clean_subsystem,
            message: redacted_message,
        };

        let mut line = serde_json::to_string(&entry).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize log entry: {err}"),
            )
        })?;
        line.push('\n');

        let _guard = self.lock.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "RotatingLogger mutex was poisoned")
        })?;

        std::fs::create_dir_all(&self.logs_dir)
            .map_err(|err| DcError::from_io(err, &self.logs_dir))?;

        let log_path = self.log_path();
        let current_size = std::fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
        if current_size > 0 && current_size.saturating_add(line.len() as u64) > self.max_bytes {
            self.rotate_locked()?;
        }

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|err| DcError::from_io(err, &log_path))?;
        file.write_all(line.as_bytes())
            .map_err(|err| DcError::from_io(err, &log_path))?;
        file.flush()
            .map_err(|err| DcError::from_io(err, &log_path))?;

        Ok(entry)
    }

    fn rotate_locked(&self) -> DcResult<()> {
        if self.max_files <= 1 {
            let log_path = self.log_path();
            if log_path.is_file() {
                std::fs::remove_file(&log_path).map_err(|err| DcError::from_io(err, &log_path))?;
            }
            return Ok(());
        }

        let oldest = self.rotated_path(self.max_files - 1);
        if oldest.is_file() {
            let _ = std::fs::remove_file(&oldest);
        }

        for idx in (1..self.max_files - 1).rev() {
            let src = self.rotated_path(idx);
            let dst = self.rotated_path(idx + 1);
            if src.is_file() {
                std::fs::rename(&src, &dst).map_err(|err| DcError::from_io(err, &dst))?;
            }
        }

        let active = self.log_path();
        if active.is_file() {
            let first_rotated = self.rotated_path(1);
            std::fs::rename(&active, &first_rotated)
                .map_err(|err| DcError::from_io(err, &first_rotated))?;
        }
        Ok(())
    }

    fn rotated_path(&self, index: usize) -> PathBuf {
        self.logs_dir.join(format!("{LOG_FILE_NAME}.{index}"))
    }
}

/// Streams and filters structured log entries across rotated files (`dev-commander.log.N` -> `.1` -> active)
/// using a bounded ring buffer so large log histories never load entirely into RAM.
pub fn read_log_entries(
    config_dir: &Path,
    level_filter: Option<LogLevel>,
    subsystem_filter: Option<&str>,
    text_filter: Option<&str>,
    limit: Option<usize>,
) -> DcResult<Vec<LogEntry>> {
    use std::collections::VecDeque;
    use std::io::{BufRead, BufReader};

    let logs_dir = config_dir.join(LOGS_DIR_NAME);
    let active_path = logs_dir.join(LOG_FILE_NAME);

    // Collect rotated logs oldest-first (`.16` .. `.1`) followed by the active log file.
    let mut candidate_paths: Vec<PathBuf> = Vec::new();
    for idx in (1..=16usize).rev() {
        let rotated = logs_dir.join(format!("{LOG_FILE_NAME}.{idx}"));
        if rotated.is_file() {
            candidate_paths.push(rotated);
        }
    }
    if active_path.is_file() {
        candidate_paths.push(active_path);
    }
    if candidate_paths.is_empty() {
        return Ok(Vec::new());
    }

    let subsystem_needle = subsystem_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let text_needle = text_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let max_items = limit.unwrap_or(usize::MAX);
    let mut ring: VecDeque<LogEntry> = VecDeque::new();

    for path in candidate_paths {
        let file = std::fs::File::open(&path).map_err(|err| DcError::from_io(err, &path))?;
        let reader = BufReader::new(file);
        for line_res in reader.lines() {
            let Ok(line) = line_res else {
                continue;
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<LogEntry>(trimmed) else {
                continue;
            };
            if let Some(level) = level_filter
                && entry.level != level
            {
                continue;
            }
            if let Some(sub) = &subsystem_needle
                && entry.subsystem.to_ascii_lowercase() != *sub
            {
                continue;
            }
            if let Some(text) = &text_needle
                && !entry.message.to_ascii_lowercase().contains(text)
            {
                continue;
            }
            if max_items == 0 {
                continue;
            }
            if ring.len() >= max_items {
                ring.pop_front();
            }
            ring.push_back(entry);
        }
    }

    Ok(ring.into_iter().collect())
}

// ---------------------------------------------------------------------------
// Sanitized Diagnostics Bundle Export
// ---------------------------------------------------------------------------

/// Summary report returned after exporting a sanitized diagnostics bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsBundleReport {
    pub output_path: String,
    pub created_at_ms: u64,
    pub os: String,
    pub arch: String,
    pub log_entry_count: usize,
    pub config_files_included: Vec<String>,
    pub secrets_redacted_count: usize,
    pub verified_zero_secrets: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SanitizedDiagnosticsBundle {
    created_at_ms: u64,
    app_info: crate::app_info::AppInfo,
    os: String,
    arch: String,
    logs: Vec<LogEntry>,
    sanitized_configs: BTreeMap<String, String>,
}

/// Exports a sanitized JSON diagnostics bundle containing app metadata, logs, and redacted config
/// snapshots, verifying zero secrets survive in the exported payload.
pub fn export_sanitized_diagnostics_bundle(
    config_dir: &Path,
    output_path: &Path,
) -> DcResult<DiagnosticsBundleReport> {
    let created_at_ms = current_epoch_ms();
    let mut secrets_redacted_count = 0usize;

    let raw_logs = read_log_entries(config_dir, None, None, None, Some(1_000))?;
    let mut sanitized_logs = Vec::with_capacity(raw_logs.len());
    for mut entry in raw_logs {
        let findings = scan_text_for_secrets("log", &entry.message);
        secrets_redacted_count = secrets_redacted_count.saturating_add(findings.len());
        entry.message = redact_secrets_in_text(&entry.message);
        sanitized_logs.push(entry);
    }

    let mut sanitized_configs = BTreeMap::new();
    let mut config_files_included = Vec::new();
    if config_dir.is_dir() {
        let iter =
            std::fs::read_dir(config_dir).map_err(|err| DcError::from_io(err, config_dir))?;
        for item in iter {
            let entry = item.map_err(|err| DcError::from_io(err, config_dir))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
            let findings = scan_text_for_secrets(name, &raw);
            secrets_redacted_count = secrets_redacted_count.saturating_add(findings.len());
            let clean = redact_secrets_in_text(&raw);
            sanitized_configs.insert(name.to_string(), clean);
            config_files_included.push(name.to_string());
        }
    }
    config_files_included.sort();

    let bundle = SanitizedDiagnosticsBundle {
        created_at_ms,
        app_info: current_app_info("core"),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        logs: sanitized_logs,
        sanitized_configs,
    };

    let mut serialized = serde_json::to_string_pretty(&bundle).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize diagnostics bundle: {err}"),
        )
    })?;

    // Defense-in-depth second pass + zero-secret verification before touching disk.
    let residual_findings = scan_text_for_secrets("diagnostics-bundle.json", &serialized);
    if !residual_findings.is_empty() {
        secrets_redacted_count = secrets_redacted_count.saturating_add(residual_findings.len());
        serialized = redact_secrets_in_text(&serialized);
    }
    let verified_zero_secrets =
        scan_text_for_secrets("diagnostics-bundle.json", &serialized).is_empty();

    atomic_write_bytes(output_path, serialized.as_bytes())?;

    Ok(DiagnosticsBundleReport {
        output_path: output_path.to_string_lossy().into_owned(),
        created_at_ms,
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        log_entry_count: bundle.logs.len(),
        config_files_included,
        secrets_redacted_count,
        verified_zero_secrets,
    })
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn parses_unix_ps_and_windows_tasklist_process_outputs() {
        let ps_out = concat!(
            "  1234  4.5 204800 01:12:05 /usr/local/bin/rust-analyzer\n",
            "  5678  0.2  16384    05:30 /bin/zsh\n",
        );
        let unix_rows = parse_ps_process_snapshots(ps_out);
        assert_eq!(unix_rows.len(), 2);
        assert_eq!(unix_rows[0].pid, 1234);
        assert_eq!(unix_rows[0].subsystem, "lsp");
        assert_eq!(unix_rows[0].uptime_secs, 3600 + 12 * 60 + 5);
        assert_eq!(unix_rows[1].subsystem, "terminal");

        let tasklist_out = concat!(
            "\"node.exe\",\"4200\",\"Console\",\"1\",\"128,450 K\"\n",
            "\"pwsh.exe\",\"4300\",\"Console\",\"1\",\"42,000 K\"\n",
        );
        let win_rows = parse_tasklist_process_snapshots(tasklist_out);
        assert_eq!(win_rows.len(), 2);
        assert_eq!(win_rows[0].pid, 4200);
        assert_eq!(win_rows[0].rss_kb, 128_450);
        assert_eq!(win_rows[1].subsystem, "terminal");

        assert!(!collect_process_snapshots().is_empty());
        assert_eq!(mock_process_snapshots().len(), 4);
    }

    #[test]
    fn process_tree_snapshots_exclude_unrelated_os_processes() {
        let ps_tree = concat!(
            "    1     0  0.1   12000 10-00:00:00 /sbin/launchd\n",
            "  200     1  2.4  184320    05:12 /Applications/Dev Commander.app/Contents/MacOS/Dev Commander\n",
            "  201   200  1.8  245760    04:50 /usr/local/bin/rust-analyzer\n",
            "  202   201  0.2   16384    01:20 /bin/zsh -l\n",
            "  900     1 95.0 8388608 02:00:00 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome\n",
            "  901     1 40.0 4194304 02:00:00 /System/Library/WindowServer\n",
        );

        let rows = parse_ps_process_tree_snapshots(ps_tree, 200);
        let pids: Vec<u32> = rows.iter().map(|r| r.pid).collect();
        assert_eq!(pids, vec![201, 200, 202]);
        assert_eq!(rows[0].subsystem, "lsp");
        assert_eq!(rows[1].subsystem, "ide-shell");
        assert_eq!(rows[2].subsystem, "terminal");
    }

    #[test]
    fn rotating_logger_redacts_secrets_and_rotates_files() {
        let config_dir = TempDir::new().expect("config dir");
        let logger = RotatingLogger::new(config_dir.path(), 220, 3);
        let secret = ["ghp_", "AbCdEfGhIjKlMnOpQrStUvWxYz123456"].concat();

        let e1 = logger
            .log(
                LogLevel::Error,
                "git",
                &format!("Auth failed with token {secret} during push"),
            )
            .expect("log 1");
        assert!(!e1.message.contains(&secret));
        assert!(e1.message.contains("[REDACTED]"));

        // Write enough lines to trigger rotation.
        for idx in 0..6 {
            logger
                .log(
                    LogLevel::Info,
                    "core",
                    &format!("Background indexing heartbeat cycle #{idx} completed"),
                )
                .expect("log rotation line");
        }

        assert!(logger.log_path().is_file());
        assert!(
            config_dir
                .path()
                .join("logs")
                .join("dev-commander.log.1")
                .is_file()
        );

        // Verify the secret NEVER hit any log file on disk.
        for entry in fs::read_dir(config_dir.path().join("logs")).expect("read logs dir") {
            let path = entry.expect("entry").path();
            let raw = fs::read_to_string(&path).expect("read log file");
            assert!(
                !raw.contains(&secret),
                "secret leaked to {}",
                path.display()
            );
        }

        let core_logs = read_log_entries(
            config_dir.path(),
            Some(LogLevel::Info),
            Some("core"),
            Some("heartbeat"),
            Some(2),
        )
        .expect("read filtered logs");
        assert!(!core_logs.is_empty());
        assert!(core_logs.len() <= 2);
    }

    #[test]
    fn exports_sanitized_diagnostics_bundle_with_zero_secrets() {
        let config_dir = TempDir::new().expect("config dir");
        let out_dir = TempDir::new().expect("out dir");
        let aws_secret = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
        let stripe_secret = ["sk_live_", "51AbCdEfGhIjKlMnOpQrStUv"].concat();

        fs::write(
            config_dir.path().join("settings.json"),
            format!(r#"{{"aws":"{aws_secret}","theme":"islands-dark"}}"#),
        )
        .expect("write settings");

        let logger = RotatingLogger::new(config_dir.path(), 64 * 1024, 3);
        logger
            .log(
                LogLevel::Warn,
                "ai",
                &format!("Provider check using {stripe_secret}"),
            )
            .expect("log warn");

        let bundle_path = out_dir.path().join("diagnostics.json");
        let report = export_sanitized_diagnostics_bundle(config_dir.path(), &bundle_path)
            .expect("export bundle");
        assert!(report.verified_zero_secrets);
        assert!(report.secrets_redacted_count >= 1);
        assert_eq!(report.log_entry_count, 1);
        assert_eq!(report.config_files_included, vec!["settings.json"]);

        let exported = fs::read_to_string(&bundle_path).expect("read exported bundle");
        assert!(!exported.contains(&aws_secret));
        assert!(!exported.contains(&stripe_secret));
        assert!(scan_text_for_secrets("diagnostics.json", &exported).is_empty());
    }
}
