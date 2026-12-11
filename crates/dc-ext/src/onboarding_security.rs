//! Security, symlink confinement, secret stripping, and MCP validation helpers for the
//! onboarding editor importer (`crates/dc-ext`).

use crate::importer::strip_jsonc;
use crate::onboarding_importer::{
    OnboardingMcpServerPreview, OnboardingRulePreview, OnboardingSkippedItem,
};
use dc_core::{
    is_safe_https_or_loopback_url, is_secret_key_name, looks_like_secret_value,
    read_regular_file_bounded, redact_secrets_in_text, scan_text_for_secrets,
};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

const MAX_READ_BYTES: usize = 4 * 1024 * 1024;

/// Reads a regular, non-symlink file strictly confined inside `root`, bounded to `MAX_READ_BYTES`.
/// Rejects symlinks on the target file, any intermediate directory inside `root`, and any escape
/// outside `canonicalize(root)`.
pub(crate) fn read_text_confined(root: &Path, path: &Path) -> Option<String> {
    let canon_root = dc_core::canonicalize(root).ok()?;
    let rel = path.strip_prefix(root).ok()?;
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                let meta = std::fs::symlink_metadata(&cur).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    let canon_target = dc_core::canonicalize(path).ok()?;
    if !canon_target.starts_with(&canon_root) {
        return None;
    }
    read_regular_file_bounded(path, MAX_READ_BYTES).ok()
}

/// Strips complete AND truncated multi-line PEM private key blocks BEFORE `redact_secrets_in_text`
/// replaces standalone headers (which would otherwise leave truncated Base64 body lines behind).
fn strip_pem_private_key_blocks(raw: &str, secrets_stripped: &mut usize) -> String {
    let mut out_lines = Vec::new();
    let mut in_pem = false;
    let mut saw_pem_header_meta = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        let upper = trimmed.to_ascii_uppercase();
        if upper.contains("-----BEGIN ") && upper.contains("PRIVATE KEY-----") {
            *secrets_stripped += 1;
            if upper.contains("-----END ") && upper.contains("PRIVATE KEY-----") {
                // Single-line complete PEM block
                out_lines.push("[REDACTED:PRIVATE_KEY]".to_string());
                in_pem = false;
                saw_pem_header_meta = false;
            } else {
                in_pem = true;
                saw_pem_header_meta = false;
                out_lines.push("[REDACTED:PRIVATE_KEY]".to_string());
            }
            continue;
        }
        if in_pem {
            if upper.contains("-----END ") && upper.contains("PRIVATE KEY-----") {
                in_pem = false;
                saw_pem_header_meta = false;
                continue;
            }
            if trimmed.starts_with("Proc-Type:") || trimmed.starts_with("DEK-Info:") {
                saw_pem_header_meta = true;
                continue;
            }
            if saw_pem_header_meta && trimmed.is_empty() {
                saw_pem_header_meta = false;
                continue;
            }
            // Strip Base64 PEM body lines (including short final padding lines like `AwEAAQ==`)
            let is_base64_body = !trimmed.is_empty()
                && trimmed.len() >= 4
                && trimmed
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
            if is_base64_body {
                continue;
            }
            // Non-PEM content reached in a truncated key block: close block and process this line.
            in_pem = false;
            saw_pem_header_meta = false;
        }
        out_lines.push(line.to_string());
    }
    out_lines.join("\n")
}

/// Strips multi-line PEM private keys, inline secrets, and secret key-value assignments from
/// free-form text (rules, snippets) before persisting to disk. Increments `secrets_stripped` for
/// every redacted match.
pub(crate) fn strip_secrets_from_text(raw: &str, secrets_stripped: &mut usize) -> String {
    // 1. Strip complete and truncated multi-line PEM private key blocks first.
    let pem_stripped = strip_pem_private_key_blocks(raw, secrets_stripped);

    // 2. Run whole-document multiline scan & redaction so multi-line secrets / Basic-Auth URLs /
    // high-entropy tokens are caught before line-by-line processing.
    let whole_findings = scan_text_for_secrets("onboarding-text", &pem_stripped);
    let pre_redacted = if !whole_findings.is_empty() {
        *secrets_stripped += whole_findings.len();
        redact_secrets_in_text(&pem_stripped)
    } else {
        let candidate = redact_secrets_in_text(&pem_stripped);
        if candidate != pem_stripped {
            *secrets_stripped += 1;
        }
        candidate
    };

    // 3. Line-by-line redaction for KEY=VALUE / KEY: VALUE secrets and residual token values.
    let mut out_lines = Vec::new();
    for line in pre_redacted.lines() {
        let mut current = line.to_string();
        for sep in ['=', ':'] {
            if let Some((lhs, rhs)) = current.split_once(sep) {
                let key_candidate = lhs
                    .trim()
                    .trim_start_matches("export ")
                    .trim_start_matches('-')
                    .trim_matches(['"', '\'', '`', ' ']);
                let val_candidate = rhs.trim().trim_matches(['"', '\'', '`', ';', ',']);
                if !key_candidate.is_empty()
                    && !val_candidate.is_empty()
                    && !val_candidate.eq_ignore_ascii_case("[redacted]")
                    && !val_candidate.eq_ignore_ascii_case("[redacted:private_key]")
                    && (is_secret_key_name(key_candidate) || looks_like_secret_value(val_candidate))
                    && key_candidate
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                {
                    current = format!("{lhs}{sep} [REDACTED]");
                    *secrets_stripped += 1;
                    break;
                }
            }
        }
        let findings = scan_text_for_secrets("onboarding-text", &current);
        if !findings.is_empty() {
            *secrets_stripped += findings.len();
            current = redact_secrets_in_text(&current);
        } else if looks_like_secret_value(&current) {
            *secrets_stripped += 1;
            current = "[REDACTED]".to_string();
        }
        out_lines.push(current);
    }
    out_lines.join("\n")
}

/// Validates an MCP stdio command binary against shell interpreters, metacharacters, and traversal.
pub(crate) fn is_safe_mcp_command(raw_command: &str) -> bool {
    let trimmed = raw_command.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return false;
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                ';' | '|' | '&' | '`' | '$' | '(' | ')' | '<' | '>' | '*' | '?' | '"' | '\''
            )
    }) {
        return false;
    }
    if trimmed.contains("..") {
        return false;
    }
    let base = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    let forbidden_shells = [
        "sh",
        "bash",
        "zsh",
        "dash",
        "fish",
        "ksh",
        "csh",
        "tcsh",
        "cmd",
        "cmd.exe",
        "powershell",
        "powershell.exe",
        "pwsh",
        "pwsh.exe",
        "wscript",
        "wscript.exe",
        "cscript",
        "cscript.exe",
        "mshta",
        "mshta.exe",
        "eval",
        "env",
    ];
    !forbidden_shells.contains(&base.as_str())
}

fn is_secret_cli_flag(flag: &str) -> bool {
    let lower = flag.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "--token"
            | "-t"
            | "--api-key"
            | "--apikey"
            | "--key"
            | "--secret"
            | "--password"
            | "--passwd"
            | "--pwd"
            | "--auth"
            | "--auth-token"
            | "--access-token"
            | "--bearer"
            | "--header"
            | "-h"
            | "--authorization"
            | "--cookie"
    ) || (lower.starts_with('-') && is_secret_key_name(lower.trim_start_matches('-')))
}

fn sanitize_mcp_args(
    raw_args: &[String],
    stripped_here: &mut usize,
    secrets_stripped: &mut usize,
) -> Vec<String> {
    let mut clean = Vec::new();
    let mut idx = 0usize;
    while idx < raw_args.len() {
        let arg = &raw_args[idx];
        if let Some((flag_part, val_part)) = arg.split_once('=')
            && (is_secret_cli_flag(flag_part)
                || is_secret_key_name(flag_part.trim_start_matches('-'))
                || looks_like_secret_value(val_part)
                || !scan_text_for_secrets("mcp-args", val_part).is_empty())
        {
            *stripped_here += 1;
            *secrets_stripped += 1;
            idx += 1;
            continue;
        }
        if is_secret_cli_flag(arg) && idx + 1 < raw_args.len() {
            *stripped_here += 1;
            *secrets_stripped += 1;
            idx += 2;
            continue;
        }
        if looks_like_secret_value(arg)
            || !scan_text_for_secrets("mcp-args", arg).is_empty()
            || arg.to_ascii_lowercase().contains("bearer ")
        {
            *stripped_here += 1;
            *secrets_stripped += 1;
            idx += 1;
            continue;
        }
        clean.push(arg.clone());
        idx += 1;
    }
    clean
}

pub(crate) fn parse_mcp_servers_from_json(
    raw_json: &str,
    root_key: &str,
    source_prefix: &str,
    out_servers: &mut Vec<(OnboardingMcpServerPreview, Value)>,
    will_not_import: &mut Vec<OnboardingSkippedItem>,
    secrets_stripped: &mut usize,
) {
    let cleaned = strip_jsonc(raw_json);
    let Ok(root) = serde_json::from_str::<Value>(&cleaned) else {
        return;
    };
    let Some(servers_obj) = root
        .get(root_key)
        .or_else(|| root.get("mcpServers"))
        .or_else(|| root.get("servers"))
        .and_then(Value::as_object)
    else {
        return;
    };
    let mut rejected_names = Vec::new();
    for (name, val) in servers_obj {
        let Some(obj) = val.as_object() else {
            continue;
        };
        let command = obj
            .get("command")
            .and_then(|v| {
                v.as_str()
                    .map(ToOwned::to_owned)
                    .or_else(|| v.get("path").and_then(Value::as_str).map(ToOwned::to_owned))
            })
            .unwrap_or_default()
            .trim()
            .to_string();
        let raw_args: Vec<String> = obj
            .get("args")
            .or_else(|| obj.get("command").and_then(|c| c.get("args")))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let raw_url = obj
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(ToOwned::to_owned);
        if command.is_empty() && raw_url.is_none() {
            continue;
        }

        if let Some(ref u) = raw_url
            && !is_safe_https_or_loopback_url(u)
        {
            rejected_names.push(format!("{name} (unsafe url)"));
            continue;
        }
        if !command.is_empty() && !is_safe_mcp_command(&command) {
            rejected_names.push(format!("{name} (unsafe command)"));
            continue;
        }

        let mut clean_env = Map::new();
        let mut stripped_here = 0usize;
        if let Some(env_obj) = obj
            .get("env")
            .or_else(|| obj.get("command").and_then(|c| c.get("env")))
            .and_then(Value::as_object)
        {
            for (k, v) in env_obj {
                let val_str = v.as_str().unwrap_or("");
                if is_secret_key_name(k) || looks_like_secret_value(val_str) {
                    stripped_here += 1;
                    *secrets_stripped += 1;
                } else if !val_str.is_empty() {
                    clean_env.insert(k.clone(), Value::String(val_str.to_string()));
                }
            }
        }
        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "command" | "args" | "url" | "env" | "name" | "transport" | "type"
            ) && is_secret_key_name(key)
            {
                stripped_here += 1;
                *secrets_stripped += 1;
            }
        }

        let args = sanitize_mcp_args(&raw_args, &mut stripped_here, secrets_stripped);

        let id = format!(
            "imported-{source_prefix}-{}",
            name.chars()
                .map(|c| if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                })
                .collect::<String>()
        );
        let transport = if raw_url.is_some() {
            "streamableHttp"
        } else {
            "stdio"
        };
        // Security invariant: imported MCP servers ALWAYS start disabled (`enabled: false`)
        // until the user explicitly reviews and enables them!
        let cfg_val = serde_json::json!({
            "id": id,
            "name": name,
            "command": command,
            "args": args,
            "enabled": false,
            "exposeIdeContextOptIn": false,
            "transport": transport,
            "url": raw_url,
            "env": clean_env
        });
        out_servers.push((
            OnboardingMcpServerPreview {
                id: cfg_val["id"].as_str().unwrap_or("").to_string(),
                name: name.clone(),
                command,
                args,
                url: raw_url,
                stripped_secret_env_count: stripped_here,
            },
            cfg_val,
        ));
    }

    if !rejected_names.is_empty() {
        will_not_import.push(OnboardingSkippedItem {
            category: "mcp".to_string(),
            reason_key: "onboarding.skip.unsafeMcpServer".to_string(),
            detail: rejected_names.join(", "),
            item_count: rejected_names.len(),
        });
    }
}

/// Inspects workspace-local MCP files (`.vscode/mcp.json`, `.cursor/mcp.json`) purely to report
/// them honestly in `will_not_import` — workspace MCP servers are NEVER escalated into global
/// `<config_dir>/mcp_servers.json`.
pub(crate) fn report_workspace_mcp_servers_as_skipped(
    workspace_root: &Path,
    will_not_import: &mut Vec<OnboardingSkippedItem>,
) {
    let mut names = Vec::new();
    for rel in [".vscode/mcp.json", ".cursor/mcp.json"] {
        let p = workspace_root.join(rel);
        if let Some(raw) = read_text_confined(workspace_root, &p)
            && let Ok(root) = serde_json::from_str::<Value>(&strip_jsonc(&raw))
            && let Some(servers_obj) = root
                .get("mcpServers")
                .or_else(|| root.get("servers"))
                .and_then(Value::as_object)
        {
            for k in servers_obj.keys() {
                if !names.contains(k) {
                    names.push(k.clone());
                }
            }
        }
    }
    if !names.is_empty() {
        will_not_import.push(OnboardingSkippedItem {
            category: "mcp".to_string(),
            reason_key: "onboarding.skip.workspaceMcpNeedsApproval".to_string(),
            detail: names.join(", "),
            item_count: names.len(),
        });
    }
}

pub(crate) fn collect_rules_from_dir(
    search_dirs: &[PathBuf],
    source_prefix: &str,
    out_rules: &mut Vec<(OnboardingRulePreview, String)>,
    secrets_stripped: &mut usize,
) {
    let mut seen_paths = BTreeSet::new();
    let named_files = [
        ".cursorrules",
        "AGENTS.md",
        "CLAUDE.md",
        "GEMINI.md",
        ".github/copilot-instructions.md",
    ];
    for dir in search_dirs {
        for rel in named_files {
            let p = dir.join(rel);
            if seen_paths.insert(p.clone())
                && let Some(raw_content) = read_text_confined(dir, &p)
                && !raw_content.trim().is_empty()
            {
                let content = strip_secrets_from_text(&raw_content, secrets_stripped);
                let slug = rel.replace(['/', '.'], "-").trim_matches('-').to_string();
                out_rules.push((
                    OnboardingRulePreview {
                        id: format!("imported-{source_prefix}-{slug}"),
                        title: format!("{rel} (imported)"),
                        source_file: p.to_string_lossy().into_owned(),
                        globs: Vec::new(),
                        content_chars: content.chars().count(),
                    },
                    content,
                ));
            }
        }
        let cursor_rules_dir = dir.join(".cursor/rules");
        if let Ok(meta) = std::fs::symlink_metadata(&cursor_rules_dir)
            && meta.file_type().is_dir()
            && !meta.file_type().is_symlink()
            && let Ok(entries) = std::fs::read_dir(&cursor_rules_dir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if seen_paths.insert(p.clone())
                    && let Some(raw_content) = read_text_confined(dir, &p)
                    && !raw_content.trim().is_empty()
                {
                    let content = strip_secrets_from_text(&raw_content, secrets_stripped);
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    let slug = fname.replace('.', "-");
                    out_rules.push((
                        OnboardingRulePreview {
                            id: format!("imported-{source_prefix}-rule-{slug}"),
                            title: format!(".cursor/rules/{fname}"),
                            source_file: p.to_string_lossy().into_owned(),
                            globs: Vec::new(),
                            content_chars: content.chars().count(),
                        },
                        content,
                    ));
                }
            }
        }
    }
}

pub(crate) fn sanitize_snippet_json(
    trigger: String,
    description: String,
    language: String,
    body_lines: &[String],
    secrets_stripped: &mut usize,
) -> Value {
    let clean_desc = strip_secrets_from_text(&description, secrets_stripped);
    let clean_body = strip_secrets_from_text(&body_lines.join("\n"), secrets_stripped);
    serde_json::json!({
        "trigger": trigger,
        "description": clean_desc,
        "languages": [language],
        "body": clean_body,
        "source": "imported",
        "enabled": true
    })
}
