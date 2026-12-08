use crate::error::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// A runnable task parsed from `.dev-commander/tasks.json` or `.vscode/tasks.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTask {
    pub id: String,
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub task_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub group: Option<String>,
    #[serde(default)]
    pub is_background: bool,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub problem_matcher: Vec<String>,
    pub source: String,
}

/// Information about a local TCP/UDP listening port detected on the host machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ListeningPortInfo {
    pub port: u16,
    pub protocol: String,
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pid: Option<u32>,
    pub process_name: String,
    pub url: String,
}

/// Loads workspace tasks from `.dev-commander/tasks.json` and `.vscode/tasks.json` (JSONC-safe).
///
/// Tasks defined in `.dev-commander/tasks.json` take precedence when labels collide.
pub fn load_workspace_tasks(root: &Path) -> DcResult<Vec<WorkspaceTask>> {
    if !root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            root,
        ));
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }

    let sources = [
        (
            root.join(".dev-commander").join("tasks.json"),
            ".dev-commander/tasks.json",
        ),
        (
            root.join(".vscode").join("tasks.json"),
            ".vscode/tasks.json",
        ),
    ];

    let mut tasks: Vec<WorkspaceTask> = Vec::new();
    let mut seen_labels: std::collections::HashSet<String> = std::collections::HashSet::new();

    for (path, source_label) in sources {
        if !path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
        let parsed = parse_tasks_jsonc(&raw, root, source_label).map_err(|err| {
            DcError::with_path(
                err.code,
                format!("Failed to parse {source_label}: {}", err.message),
                &path,
            )
        })?;

        for task in parsed {
            let key = task.label.to_ascii_lowercase();
            if seen_labels.insert(key) {
                tasks.push(task);
            }
        }
    }

    Ok(tasks)
}

/// Parses a JSONC tasks document (`.dev-commander/tasks.json` or `.vscode/tasks.json`).
pub fn parse_tasks_jsonc(
    raw_jsonc: &str,
    workspace_root: &Path,
    source_label: &str,
) -> DcResult<Vec<WorkspaceTask>> {
    let clean = strip_jsonc(raw_jsonc);
    let root_value: serde_json::Value = serde_json::from_str(&clean).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid JSONC syntax: {err}"),
        )
    })?;

    let Some(task_array) = root_value
        .get("tasks")
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(Vec::new());
    };

    let root_str = workspace_root.to_string_lossy().replace('\\', "/");
    let mut tasks = Vec::with_capacity(task_array.len());

    for (idx, item) in task_array.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };

        let task_type = obj
            .get("type")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("shell")
            .to_string();

        let command = obj
            .get("command")
            .and_then(serde_json::Value::as_str)
            .map(|s| substitute_workspace_vars(s, &root_str))
            .or_else(|| {
                // VS Code `npm` tasks may specify `script` instead of `command`.
                obj.get("script")
                    .and_then(serde_json::Value::as_str)
                    .map(|script| format!("npm run {script}"))
            })
            .unwrap_or_default();

        let label = obj
            .get("label")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if !command.is_empty() {
                    command.clone()
                } else {
                    format!("task-{}", idx + 1)
                }
            });

        let args = extract_args(obj.get("args"), &root_str);
        let cwd = obj
            .get("options")
            .and_then(serde_json::Value::as_object)
            .and_then(|opts| opts.get("cwd"))
            .and_then(serde_json::Value::as_str)
            .or_else(|| obj.get("cwd").and_then(serde_json::Value::as_str))
            .map(|c| substitute_workspace_vars(c, &root_str));

        let group = extract_group(obj.get("group"));
        let is_background = obj
            .get("isBackground")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let depends_on = extract_string_or_array(obj.get("dependsOn"));
        let problem_matcher = extract_problem_matchers(obj.get("problemMatcher"));

        let slug = slugify_id(&label, idx);
        tasks.push(WorkspaceTask {
            id: format!("{}:{slug}", slugify_source(source_label)),
            label,
            command,
            args,
            cwd,
            task_type,
            group,
            is_background,
            depends_on,
            problem_matcher,
            source: source_label.to_string(),
        });
    }

    Ok(tasks)
}

/// Strips `//` line comments, `/* ... */` block comments, and trailing commas from JSONC text
/// while preserving string literals intact.
pub fn strip_jsonc(input: &str) -> String {
    let stripped_bom = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let chars: Vec<char> = stripped_bom.chars().collect();
    let mut without_comments = String::with_capacity(stripped_bom.len());

    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            without_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            without_comments.push(ch);
            i += 1;
            continue;
        }

        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    without_comments.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }

        without_comments.push(ch);
        i += 1;
    }

    // Second pass: remove trailing commas immediately preceding `}` or `]`.
    let clean_chars: Vec<char> = without_comments.chars().collect();
    let mut out = String::with_capacity(clean_chars.len());
    let mut idx = 0;
    in_string = false;
    escaped = false;

    while idx < clean_chars.len() {
        let ch = clean_chars[idx];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            idx += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            idx += 1;
            continue;
        }

        if ch == ',' {
            let mut lookahead = idx + 1;
            while lookahead < clean_chars.len() && clean_chars[lookahead].is_whitespace() {
                lookahead += 1;
            }
            if lookahead < clean_chars.len()
                && (clean_chars[lookahead] == '}' || clean_chars[lookahead] == ']')
            {
                idx += 1;
                continue;
            }
        }

        out.push(ch);
        idx += 1;
    }

    out
}

/// Detects locally listening TCP ports on the current OS using platform-native tools
/// cleanly separated behind `#[cfg(unix)]` and `#[cfg(windows)]`.
pub fn detect_listening_ports() -> DcResult<Vec<ListeningPortInfo>> {
    platform_detect_listening_ports()
}

/// Deterministic mock listening ports for unit tests only.
#[cfg(test)]
pub fn mock_listening_ports() -> Vec<ListeningPortInfo> {
    vec![
        ListeningPortInfo {
            port: 1460,
            protocol: "tcp".to_string(),
            address: "127.0.0.1".to_string(),
            pid: Some(4102),
            process_name: "ng-serve".to_string(),
            url: "http://localhost:1460".to_string(),
        },
        ListeningPortInfo {
            port: 5432,
            protocol: "tcp".to_string(),
            address: "127.0.0.1".to_string(),
            pid: Some(2810),
            process_name: "postgres".to_string(),
            url: "http://localhost:5432".to_string(),
        },
        ListeningPortInfo {
            port: 8080,
            protocol: "tcp".to_string(),
            address: "0.0.0.0".to_string(),
            pid: Some(9214),
            process_name: "dc-api".to_string(),
            url: "http://localhost:8080".to_string(),
        },
    ]
}

#[cfg(unix)]
fn platform_detect_listening_ports() -> DcResult<Vec<ListeningPortInfo>> {
    use std::process::Command;

    if let Ok(output) = Command::new("lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN"])
        .output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Ok(parse_lsof_listening_ports(&stdout));
    }

    if let Ok(output) = Command::new("ss").args(["-tlnp"]).output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Ok(parse_ss_listening_ports(&stdout));
    }

    Ok(Vec::new())
}

#[cfg(windows)]
fn platform_detect_listening_ports() -> DcResult<Vec<ListeningPortInfo>> {
    use std::process::Command;

    // Prefer locale-independent PowerShell Get-NetTCPConnection (works on German/French/CJK Windows!).
    if let Ok(output) = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-NetTCPConnection -State Listen | Select-Object LocalAddress,LocalPort,OwningProcess | ConvertTo-Json -Compress",
        ])
        .output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = parse_powershell_listening_ports(&stdout);
        if !parsed.is_empty() {
            return Ok(parsed);
        }
    }

    if let Ok(output) = Command::new("netstat").args(["-ano", "-p", "TCP"]).output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Ok(parse_netstat_listening_ports(&stdout));
    }

    Ok(Vec::new())
}

#[cfg(not(any(unix, windows)))]
fn platform_detect_listening_ports() -> DcResult<Vec<ListeningPortInfo>> {
    Ok(Vec::new())
}

/// Parses `lsof -nP -iTCP -sTCP:LISTEN` output into deduplicated, port-sorted `ListeningPortInfo` rows.
pub fn parse_lsof_listening_ports(output: &str) -> Vec<ListeningPortInfo> {
    let mut by_port: BTreeMap<(u16, String), ListeningPortInfo> = BTreeMap::new();

    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let process_name = cols[0].replace("\\x20", " ");
        let pid = cols[1].parse::<u32>().ok();

        // Find the `HOST:PORT` token right before `(LISTEN)` or at the end.
        let addr_token = cols
            .iter()
            .rev()
            .find(|tok| tok.contains(':') && !tok.starts_with('('))
            .copied();
        let Some(token) = addr_token else {
            continue;
        };
        let Some((address, port)) = split_host_port(token) else {
            continue;
        };

        by_port
            .entry((port, "tcp".to_string()))
            .or_insert_with(|| ListeningPortInfo {
                port,
                protocol: "tcp".to_string(),
                address: normalize_bind_address(address),
                pid,
                process_name,
                url: format!("http://localhost:{port}"),
            });
    }

    by_port.into_values().collect()
}

/// Parses Linux `ss -tlnp` output into deduplicated, port-sorted `ListeningPortInfo` rows.
pub fn parse_ss_listening_ports(output: &str) -> Vec<ListeningPortInfo> {
    let mut by_port: BTreeMap<(u16, String), ListeningPortInfo> = BTreeMap::new();

    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 || !cols[0].eq_ignore_ascii_case("LISTEN") {
            continue;
        }
        let Some((address, port)) = split_host_port(cols[3]) else {
            continue;
        };
        let rest = if cols.len() > 5 {
            cols[5..].join(" ")
        } else {
            String::new()
        };
        let (process_name, pid) = parse_ss_users_column(&rest);

        by_port
            .entry((port, "tcp".to_string()))
            .or_insert_with(|| ListeningPortInfo {
                port,
                protocol: "tcp".to_string(),
                address: normalize_bind_address(address),
                pid,
                process_name,
                url: format!("http://localhost:{port}"),
            });
    }

    by_port.into_values().collect()
}

/// Parses PowerShell `Get-NetTCPConnection -State Listen | ConvertTo-Json` output (locale-independent).
pub fn parse_powershell_listening_ports(output: &str) -> Vec<ListeningPortInfo> {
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
    let mut by_port: BTreeMap<(u16, String), ListeningPortInfo> = BTreeMap::new();
    for item in items {
        let Some(port) = item
            .get("LocalPort")
            .and_then(serde_json::Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
        else {
            continue;
        };
        let address = item
            .get("LocalAddress")
            .and_then(serde_json::Value::as_str)
            .map(normalize_bind_address)
            .unwrap_or_else(|| "0.0.0.0".to_string());
        let pid = item
            .get("OwningProcess")
            .and_then(serde_json::Value::as_u64)
            .and_then(|p| u32::try_from(p).ok());
        by_port
            .entry((port, "tcp".to_string()))
            .or_insert_with(|| ListeningPortInfo {
                port,
                protocol: "tcp".to_string(),
                address,
                pid,
                process_name: pid
                    .map(|p| format!("pid:{p}"))
                    .unwrap_or_else(|| "unknown".to_string()),
                url: format!("http://localhost:{port}"),
            });
    }
    by_port.into_values().collect()
}

/// Parses Windows `netstat -ano -p TCP` output into deduplicated, port-sorted `ListeningPortInfo` rows.
///
/// Locale-independent: detects listening sockets by foreign endpoint `0.0.0.0:0` / `[::]:0` / `*:0`
/// rather than hardcoding English `"LISTENING"` (so German `"ABHÖREN"`, French `"ÉCOUTE"`, etc. work!).
pub fn parse_netstat_listening_ports(output: &str) -> Vec<ListeningPortInfo> {
    let mut by_port: BTreeMap<(u16, String), ListeningPortInfo> = BTreeMap::new();

    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        if !cols[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        let foreign = cols[2];
        let is_listening_foreign =
            foreign == "0.0.0.0:0" || foreign == "[::]:0" || foreign == "*:0";
        let is_english_listen = cols[3].eq_ignore_ascii_case("LISTENING");
        if !is_listening_foreign && !is_english_listen {
            continue;
        }
        let Some((address, port)) = split_host_port(cols[1]) else {
            continue;
        };
        let pid = cols[4].parse::<u32>().ok();

        by_port
            .entry((port, "tcp".to_string()))
            .or_insert_with(|| ListeningPortInfo {
                port,
                protocol: "tcp".to_string(),
                address: normalize_bind_address(address),
                pid,
                process_name: pid
                    .map(|p| format!("pid:{p}"))
                    .unwrap_or_else(|| "unknown".to_string()),
                url: format!("http://localhost:{port}"),
            });
    }

    by_port.into_values().collect()
}

fn split_host_port(token: &str) -> Option<(&str, u16)> {
    let colon = token.rfind(':')?;
    let host = &token[..colon];
    let port_str = &token[colon + 1..];
    let port = port_str.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    Some((host, port))
}

fn normalize_bind_address(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.is_empty() || trimmed == "*" {
        "0.0.0.0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_ss_users_column(raw: &str) -> (String, Option<u32>) {
    let name = raw
        .split('"')
        .nth(1)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown")
        .to_string();

    let pid = raw.find("pid=").and_then(|start| {
        let digits: String = raw[start + 4..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<u32>().ok()
    });

    (name, pid)
}

fn substitute_workspace_vars(raw: &str, workspace_root: &str) -> String {
    raw.replace("${workspaceFolder}", workspace_root)
        .replace("${workspaceRoot}", workspace_root)
}

fn extract_args(value: Option<&serde_json::Value>, workspace_root: &str) -> Vec<String> {
    let Some(arr) = value.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            if let Some(s) = item.as_str() {
                Some(substitute_workspace_vars(s, workspace_root))
            } else {
                item.get("value")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| substitute_workspace_vars(s, workspace_root))
            }
        })
        .collect()
}

fn extract_group(value: Option<&serde_json::Value>) -> Option<String> {
    let val = value?;
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    val.get("kind")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_string_or_array(value: Option<&serde_json::Value>) -> Vec<String> {
    let Some(val) = value else {
        return Vec::new();
    };
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        return if trimmed.is_empty() {
            Vec::new()
        } else {
            vec![trimmed.to_string()]
        };
    }
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
    }
    Vec::new()
}

fn extract_problem_matchers(value: Option<&serde_json::Value>) -> Vec<String> {
    let Some(val) = value else {
        return Vec::new();
    };
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        return if trimmed.is_empty() {
            Vec::new()
        } else {
            vec![trimmed.to_string()]
        };
    }
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|entry| {
                entry
                    .as_str()
                    .or_else(|| entry.get("base").and_then(serde_json::Value::as_str))
                    .or_else(|| entry.get("owner").and_then(serde_json::Value::as_str))
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
    }
    Vec::new()
}

fn slugify_id(label: &str, idx: usize) -> String {
    let slug: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("task-{idx}")
    } else {
        trimmed.to_string()
    }
}

fn slugify_source(source: &str) -> &'static str {
    if source.contains(".dev-commander") {
        "dc"
    } else {
        "vscode"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn loads_jsonc_tasks_from_dev_commander_and_vscode_with_precedence() {
        let ws = TempDir::new().expect("workspace temp dir");
        fs::create_dir_all(ws.path().join(".dev-commander")).expect("create .dev-commander");
        fs::create_dir_all(ws.path().join(".vscode")).expect("create .vscode");

        fs::write(
            ws.path().join(".dev-commander").join("tasks.json"),
            r#"{
              // Dev Commander task override
              "version": "2.0.0",
              "tasks": [
                {
                  "label": "Dev Server",
                  "type": "shell",
                  "command": "pnpm",
                  "args": ["start", "--url=http://localhost:1460"],
                  "isBackground": true,
                  "options": { "cwd": "${workspaceFolder}/apps/ide" },
                  "group": { "kind": "build", "isDefault": true },
                  "problemMatcher": ["$tsc-watch"],
                },
              ]
            }"#,
        )
        .expect("write dc tasks");

        fs::write(
            ws.path().join(".vscode").join("tasks.json"),
            r#"{
              /* VS Code tasks with comments and trailing commas */
              "version": "2.0.0",
              "tasks": [
                {
                  "label": "Dev Server",
                  "command": "should-be-shadowed",
                },
                {
                  "label": "Full Check",
                  "type": "shell",
                  "command": "pnpm",
                  "args": [{ "value": "check", "quoting": "strong" }],
                  "dependsOn": ["Dev Server"],
                  "group": "test",
                  "problemMatcher": "$rustc",
                }
              ],
            }"#,
        )
        .expect("write vscode tasks");

        let tasks = load_workspace_tasks(ws.path()).expect("load workspace tasks");
        assert_eq!(tasks.len(), 2);

        let dev = &tasks[0];
        assert_eq!(dev.label, "Dev Server");
        assert_eq!(dev.source, ".dev-commander/tasks.json");
        assert_eq!(dev.command, "pnpm");
        assert_eq!(dev.args, vec!["start", "--url=http://localhost:1460"]);
        assert!(dev.is_background);
        assert_eq!(dev.group.as_deref(), Some("build"));
        assert!(dev.cwd.as_deref().is_some_and(|c| c.ends_with("/apps/ide")));
        assert_eq!(dev.problem_matcher, vec!["$tsc-watch"]);

        let check = &tasks[1];
        assert_eq!(check.label, "Full Check");
        assert_eq!(check.source, ".vscode/tasks.json");
        assert_eq!(check.args, vec!["check"]);
        assert_eq!(check.depends_on, vec!["Dev Server"]);
        assert_eq!(check.group.as_deref(), Some("test"));
        assert_eq!(check.problem_matcher, vec!["$rustc"]);
    }

    #[test]
    fn parses_lsof_ss_and_netstat_listening_ports_cleanly() {
        let lsof = concat!(
            "COMMAND   PID USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME\n",
            "node    12345 marc   22u  IPv4 0x1234567890abcdef      0t0  TCP 127.0.0.1:1460 (LISTEN)\n",
            "postgres 8812 marc    7u  IPv6 0xabcdef1234567890      0t0  TCP [::1]:5432 (LISTEN)\n",
            "node    12345 marc   23u  IPv4 0x1234567890abcdef      0t0  TCP *:1460 (LISTEN)\n",
        );
        let parsed_lsof = parse_lsof_listening_ports(lsof);
        assert_eq!(parsed_lsof.len(), 2);
        assert_eq!(parsed_lsof[0].port, 1460);
        assert_eq!(parsed_lsof[0].process_name, "node");
        assert_eq!(parsed_lsof[0].pid, Some(12345));
        assert_eq!(parsed_lsof[1].port, 5432);
        assert_eq!(parsed_lsof[1].address, "::1");

        let ss = concat!(
            "State  Recv-Q Send-Q Local Address:Port Peer Address:Port Process\n",
            "LISTEN 0      128    127.0.0.1:3000     0.0.0.0:*         users:((\"vite\",pid=4242,fd=19))\n",
        );
        let parsed_ss = parse_ss_listening_ports(ss);
        assert_eq!(parsed_ss.len(), 1);
        assert_eq!(parsed_ss[0].port, 3000);
        assert_eq!(parsed_ss[0].process_name, "vite");
        assert_eq!(parsed_ss[0].pid, Some(4242));

        let netstat = concat!(
            "Active Connections\n",
            "  Proto  Local Address          Foreign Address        State           PID\n",
            "  TCP    0.0.0.0:8080           0.0.0.0:0              LISTENING       7777\n",
            "  TCP    127.0.0.1:5000         127.0.0.1:54321        ESTABLISHED     8888\n",
        );
        let parsed_netstat = parse_netstat_listening_ports(netstat);
        assert_eq!(parsed_netstat.len(), 1);
        assert_eq!(parsed_netstat[0].port, 8080);
        assert_eq!(parsed_netstat[0].pid, Some(7777));
    }
}
