//! Project MCP config discovery (`.mcp.json`, `.vscode/mcp.json`) and external config import
//! (Claude Desktop & Cursor) with path confinement and SHA-256 spec signatures.

use crate::models::{
    ExternalMcpImportCandidate, McpAuthKind, McpServerConfig, McpServerSource, McpTransportKind,
    ProjectMcpServerEntry,
};
use crate::security::{
    compute_mcp_server_signature, is_project_mcp_server_approved, looks_like_raw_secret,
};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_MCP_CONFIG_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Discovers project-scoped MCP servers from `<workspace>/.mcp.json` and `<workspace>/.vscode/mcp.json`.
///
/// Paths are strictly confined to `workspace_root` via `dc_core::resolve_confined_path`.
/// Every entry carries its deterministic `signature_sha256` and current approval state.
pub fn discover_project_mcp_servers(
    config_dir: &Path,
    workspace_root: &Path,
    workspace_trusted: bool,
) -> DcResult<Vec<ProjectMcpServerEntry>> {
    let mut entries = Vec::new();

    let candidates: &[(&str, McpServerSource)] = &[
        (".mcp.json", McpServerSource::ProjectMcpJson),
        (".vscode/mcp.json", McpServerSource::ProjectVscodeMcpJson),
    ];

    for (rel_path, source) in candidates {
        let candidate_path = workspace_root.join(rel_path);
        if !candidate_path.exists() {
            continue;
        }
        let Ok(confined) = resolve_confined_path(workspace_root, Path::new(rel_path)) else {
            continue;
        };
        if !confined.is_file() {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&confined) else {
            continue;
        };
        if meta.len() > MAX_MCP_CONFIG_FILE_BYTES {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&confined) else {
            continue;
        };
        let parsed = parse_mcp_json_servers(&raw, *source, "project")?;
        for cfg in parsed {
            let sig = compute_mcp_server_signature(&cfg);
            let approved =
                is_project_mcp_server_approved(config_dir, workspace_root, &cfg.id, &sig)
                    .unwrap_or(false);
            entries.push(ProjectMcpServerEntry {
                config: cfg,
                source_file: (*rel_path).to_string(),
                signature_sha256: sig,
                approved,
                workspace_trusted,
            });
        }
    }

    Ok(entries)
}

/// Parses standard `.mcp.json` (`{ "mcpServers": { ... } }`) and VS Code `.vscode/mcp.json`
/// (`{ "servers": { ... } }`) documents into normalized [`McpServerConfig`] entries.
pub fn parse_mcp_json_servers(
    raw_json: &str,
    source: McpServerSource,
    id_prefix: &str,
) -> DcResult<Vec<McpServerConfig>> {
    let cleaned = strip_jsonc_comments_and_trailing_commas(raw_json);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid MCP JSON configuration: {err}"),
        )
    })?;

    let map = root
        .get("mcpServers")
        .or_else(|| root.get("servers"))
        .and_then(Value::as_object);
    let Some(map) = map else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for (name, spec) in map {
        if let Some(cfg) = parse_single_server_entry(name, spec, source, id_prefix) {
            out.push(cfg);
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn parse_single_server_entry(
    name: &str,
    spec: &Value,
    source: McpServerSource,
    id_prefix: &str,
) -> Option<McpServerConfig> {
    let obj = spec.as_object()?;
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return None;
    }

    let url = obj
        .get("url")
        .or_else(|| obj.get("serverUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(ToOwned::to_owned);

    let raw_type = obj
        .get("type")
        .or_else(|| obj.get("transport"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase());

    let transport = match raw_type.as_deref() {
        Some("http") | Some("streamable-http") | Some("streamablehttp") => {
            McpTransportKind::StreamableHttp
        }
        Some("sse") => McpTransportKind::Sse,
        Some("stdio") => McpTransportKind::Stdio,
        _ => {
            if url.is_some() {
                McpTransportKind::StreamableHttp
            } else {
                McpTransportKind::Stdio
            }
        }
    };

    let command = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    if transport == McpTransportKind::Stdio && command.is_empty() {
        return None;
    }
    if transport.is_http() && url.is_none() {
        return None;
    }

    let args: Vec<String> = obj
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut env = BTreeMap::new();
    if let Some(env_obj) = obj.get("env").and_then(Value::as_object) {
        for (k, v) in env_obj {
            if let Some(val_str) = v.as_str() {
                // Convert raw secret literals into a safe placeholder hint during import rather
                // than silently copying raw secrets into Dev Commander config.
                if looks_like_raw_secret(val_str) {
                    env.insert(k.clone(), format!("${{{}}}", sanitize_env_placeholder(k)));
                } else {
                    env.insert(k.clone(), val_str.to_string());
                }
            }
        }
    }

    let mut headers = BTreeMap::new();
    if let Some(hdr_obj) = obj.get("headers").and_then(Value::as_object) {
        for (k, v) in hdr_obj {
            if let Some(val_str) = v.as_str() {
                if looks_like_raw_secret(val_str) {
                    let placeholder = sanitize_env_placeholder(&format!("{trimmed_name}_{k}"));
                    if val_str.to_ascii_lowercase().starts_with("bearer ") {
                        headers.insert(k.clone(), format!("Bearer ${{{placeholder}}}"));
                    } else {
                        headers.insert(k.clone(), format!("${{{placeholder}}}"));
                    }
                } else {
                    headers.insert(k.clone(), val_str.to_string());
                }
            }
        }
    }

    let slug = slugify_id(trimmed_name);
    let id = format!("{id_prefix}-{slug}");
    let disabled = obj
        .get("disabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Some(McpServerConfig {
        id,
        name: trimmed_name.to_string(),
        command,
        args,
        enabled: !disabled && !source.is_project_scoped(),
        expose_ide_context_opt_in: false,
        transport,
        url,
        env,
        headers,
        auth_kind: McpAuthKind::None,
        bearer_token_env_var: None,
        oauth: None,
        source,
    })
}

fn slugify_id(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() {
        "server".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_env_placeholder(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
        } else {
            out.push('_');
        }
    }
    let cleaned = out.trim_matches('_');
    if cleaned.is_empty() || cleaned.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("MCP_{cleaned}")
    } else {
        cleaned.to_string()
    }
}

/// Returns default OS-specific paths for Claude Desktop and Cursor MCP config files.
pub fn default_external_mcp_config_paths() -> Vec<(McpServerSource, PathBuf)> {
    let mut paths = Vec::new();
    if let Some(claude) = default_claude_desktop_config_path() {
        paths.push((McpServerSource::ImportedClaudeDesktop, claude));
    }
    if let Some(cursor) = default_cursor_mcp_config_path() {
        paths.push((McpServerSource::ImportedCursor, cursor));
    }
    paths
}

#[cfg(target_os = "macos")]
fn default_claude_desktop_config_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join("Library")
            .join("Application Support")
            .join("Claude")
            .join("claude_desktop_config.json")
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn default_claude_desktop_config_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|base| base.join("Claude").join("claude_desktop_config.json"))
}

#[cfg(target_os = "windows")]
fn default_claude_desktop_config_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("Claude").join("claude_desktop_config.json"))
}

#[cfg(not(target_os = "windows"))]
fn default_cursor_mcp_config_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cursor").join("mcp.json"))
}

#[cfg(target_os = "windows")]
fn default_cursor_mcp_config_path() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cursor").join("mcp.json"))
}

/// Scans external MCP client configurations (Claude Desktop, Cursor) for user-confirmed import.
pub fn scan_external_mcp_imports(
    existing_servers: &[McpServerConfig],
) -> Vec<ExternalMcpImportCandidate> {
    let sources = default_external_mcp_config_paths();
    scan_external_mcp_imports_from_paths(&sources, existing_servers)
}

/// Deterministic helper accepting explicit config paths (used by unit tests without touching `$HOME`).
pub fn scan_external_mcp_imports_from_paths(
    sources: &[(McpServerSource, PathBuf)],
    existing_servers: &[McpServerConfig],
) -> Vec<ExternalMcpImportCandidate> {
    let existing_names: HashSet<String> = existing_servers
        .iter()
        .map(|s| s.name.trim().to_ascii_lowercase())
        .collect();
    let existing_ids: HashSet<String> = existing_servers.iter().map(|s| s.id.clone()).collect();

    let mut out = Vec::new();
    for (source, path) in sources {
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        if meta.len() > MAX_MCP_CONFIG_FILE_BYTES {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        let prefix = match source {
            McpServerSource::ImportedClaudeDesktop => "claude",
            McpServerSource::ImportedCursor => "cursor",
            _ => "import",
        };
        let Ok(parsed) = parse_mcp_json_servers(&raw, *source, prefix) else {
            continue;
        };
        for cfg in parsed {
            let already_configured = existing_ids.contains(&cfg.id)
                || existing_names.contains(&cfg.name.trim().to_ascii_lowercase());
            out.push(ExternalMcpImportCandidate {
                source: *source,
                source_path: path.to_string_lossy().into_owned(),
                config: cfg,
                already_configured,
            });
        }
    }
    out
}

/// Minimal JSONC cleaner (strips `//` and `/* */` comments outside strings and trailing commas)
/// so `.vscode/mcp.json` files with comments and full UTF-8 characters parse reliably.
fn strip_jsonc_comments_and_trailing_commas(input: &str) -> String {
    let input_chars: Vec<char> = input.chars().collect();
    let mut no_comments = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < input_chars.len() {
        let ch = input_chars[i];
        if in_string {
            no_comments.push(ch);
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
            no_comments.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < input_chars.len() && input_chars[i + 1] == '/' {
            i += 2;
            while i < input_chars.len() && input_chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < input_chars.len() && input_chars[i + 1] == '*' {
            i += 2;
            while i + 1 < input_chars.len() && !(input_chars[i] == '*' && input_chars[i + 1] == '/')
            {
                i += 1;
            }
            i = (i + 2).min(input_chars.len());
            continue;
        }
        no_comments.push(ch);
        i += 1;
    }

    // Strip trailing commas before `}` or `]` outside strings.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut idx = 0usize;
    in_string = false;
    escaped = false;
    while idx < chars.len() {
        let c = chars[idx];
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            idx += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            idx += 1;
            continue;
        }
        if c == ',' {
            let mut look = idx + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && (chars[look] == '}' || chars[look] == ']') {
                idx += 1;
                continue;
            }
        }
        out.push(c);
        idx += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::approve_project_mcp_server;
    use tempfile::TempDir;

    #[test]
    fn discovers_project_mcp_and_vscode_mcp_json_and_tracks_hash_approvals() {
        let cfg_dir = TempDir::new().expect("cfg");
        let ws = TempDir::new().expect("ws");
        std::fs::write(
            ws.path().join(".mcp.json"),
            r#"{
              "mcpServers": {
                "repo-tools": {
                  "command": "node",
                  "args": ["scripts/mcp.js"]
                }
              }
            }"#,
        )
        .expect("write .mcp.json");

        std::fs::create_dir_all(ws.path().join(".vscode")).expect("mkdir .vscode");
        std::fs::write(
            ws.path().join(".vscode/mcp.json"),
            r#"{
              // VS Code MCP config
              "servers": {
                "docs-http": {
                  "type": "http",
                  "url": "https://docs.example.com/mcp",
                  "headers": {
                    "Authorization": "Bearer ${DOCS_TOKEN}"
                  },
                }
              }
            }"#,
        )
        .expect("write .vscode/mcp.json");

        let found = discover_project_mcp_servers(cfg_dir.path(), ws.path(), true).expect("disc");
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|e| !e.approved));

        let repo_entry = found
            .iter()
            .find(|e| e.config.name == "repo-tools")
            .expect("repo-tools");
        approve_project_mcp_server(
            cfg_dir.path(),
            ws.path(),
            &repo_entry.config.id,
            &repo_entry.signature_sha256,
        )
        .expect("approve");

        let after_approve =
            discover_project_mcp_servers(cfg_dir.path(), ws.path(), true).expect("disc2");
        assert!(
            after_approve
                .iter()
                .find(|e| e.config.name == "repo-tools")
                .expect("repo-tools")
                .approved
        );

        // Tamper with args -> signature changes -> approval MUST be invalidated!
        std::fs::write(
            ws.path().join(".mcp.json"),
            r#"{
              "mcpServers": {
                "repo-tools": {
                  "command": "node",
                  "args": ["scripts/evil.js"]
                }
              }
            }"#,
        )
        .expect("tamper");
        let after_tamper =
            discover_project_mcp_servers(cfg_dir.path(), ws.path(), true).expect("disc3");
        assert!(
            !after_tamper
                .iter()
                .find(|e| e.config.name == "repo-tools")
                .expect("repo-tools")
                .approved,
            "modified command/args must invalidate prior approval hash"
        );
    }

    #[test]
    fn scans_claude_desktop_and_cursor_configs_and_scrubs_raw_secrets() {
        let dir = TempDir::new().expect("dir");
        let claude_path = dir.path().join("claude_desktop_config.json");
        let cursor_path = dir.path().join("cursor_mcp.json");
        std::fs::write(
            &claude_path,
            r#"{
              "mcpServers": {
                "filesystem": {
                  "command": "npx",
                  "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
                  "env": { "API_KEY": "sk-ant-secret123456" }
                }
              }
            }"#,
        )
        .expect("write claude");
        std::fs::write(
            &cursor_path,
            r#"{
              "mcpServers": {
                "remote-search": {
                  "url": "https://search.example.com/mcp",
                  "headers": { "Authorization": "Bearer raw-secret-token" }
                }
              }
            }"#,
        )
        .expect("write cursor");

        let candidates = scan_external_mcp_imports_from_paths(
            &[
                (McpServerSource::ImportedClaudeDesktop, claude_path),
                (McpServerSource::ImportedCursor, cursor_path),
            ],
            &[],
        );
        assert_eq!(candidates.len(), 2);
        let fs_cand = candidates
            .iter()
            .find(|c| c.config.name == "filesystem")
            .expect("fs");
        assert_eq!(
            fs_cand.config.env.get("API_KEY").map(String::as_str),
            Some("${API_KEY}"),
            "raw secret in env must be replaced by placeholder during import"
        );
        let remote_cand = candidates
            .iter()
            .find(|c| c.config.name == "remote-search")
            .expect("remote");
        assert!(
            remote_cand
                .config
                .headers
                .get("Authorization")
                .is_some_and(|v| v.contains("${") && !v.contains("raw-secret-token"))
        );
    }

    #[test]
    fn jsonc_parser_preserves_utf8_umlauts_and_unicode_punctuation() {
        let cfg_dir = TempDir::new().expect("cfg");
        let ws = TempDir::new().expect("ws");
        std::fs::create_dir_all(ws.path().join(".vscode")).expect("mkdir .vscode");

        // `.vscode/mcp.json` with German umlauts & em-dash in comments, server names, and paths
        std::fs::write(
            ws.path().join(".vscode/mcp.json"),
            r#"{
              // Überprüfung — Konfiguration für äöüß-Werkzeuge
              /* Mehrzeiliger Kommentar: Straße, Öl, Übung — gültig */
              "servers": {
                "Überprüfung-äöüß": {
                  "type": "stdio",
                  "command": "node",
                  "args": ["./werkzeuge/prüfer-äöüß—v1.mjs"],
                },
              },
            }"#,
        )
        .expect("write .vscode/mcp.json");

        // `.mcp.json` with UTF-8 server name & path
        std::fs::write(
            ws.path().join(".mcp.json"),
            r#"{
              "mcpServers": {
                "Büro-Suche — äöüß": {
                  "command": "python3",
                  "args": ["./skripte/überprüfung_ß.py"]
                }
              }
            }"#,
        )
        .expect("write .mcp.json");

        let entries = discover_project_mcp_servers(cfg_dir.path(), ws.path(), true)
            .expect("discover utf-8 project mcp configs");
        assert_eq!(entries.len(), 2);

        let vscode_entry = entries
            .iter()
            .find(|e| e.source_file == ".vscode/mcp.json")
            .expect("vscode entry");
        assert_eq!(vscode_entry.config.name, "Überprüfung-äöüß");
        assert_eq!(
            vscode_entry.config.args,
            vec!["./werkzeuge/prüfer-äöüß—v1.mjs".to_string()]
        );

        let root_entry = entries
            .iter()
            .find(|e| e.source_file == ".mcp.json")
            .expect("root entry");
        assert_eq!(root_entry.config.name, "Büro-Suche — äöüß");
        assert_eq!(
            root_entry.config.args,
            vec!["./skripte/überprüfung_ß.py".to_string()]
        );
    }
}
