use crate::models::NetworkRequestEntry;
use std::fmt::Write as _;

/// Exports a captured [`NetworkRequestEntry`] as a Dev Commander `.http` file request block.
#[must_use]
pub fn export_network_entry_as_http(entry: &NetworkRequestEntry) -> String {
    let mut out = String::new();
    let method = if entry.method.trim().is_empty() {
        "GET"
    } else {
        entry.method.trim()
    };
    let _ = writeln!(out, "### {method} {}", entry.url);
    let _ = writeln!(out, "{method} {}", entry.url);

    for (name, value) in &entry.request_headers {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let _ = writeln!(out, "{trimmed}: {value}");
    }

    if let Some(body) = entry.request_body.as_deref()
        && !body.is_empty()
    {
        out.push('\n');
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
    }

    out
}

/// Exports a captured [`NetworkRequestEntry`] as a POSIX `curl` command with safe single-quoting.
#[must_use]
pub fn export_network_entry_as_curl(entry: &NetworkRequestEntry) -> String {
    let method = if entry.method.trim().is_empty() {
        "GET"
    } else {
        entry.method.trim()
    };
    let mut parts = vec![format!(
        "curl -X {method} {}",
        shell_single_quote(&entry.url)
    )];

    for (name, value) in &entry.request_headers {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let combined = format!("{trimmed}: {value}");
        parts.push(format!("-H {}", shell_single_quote(&combined)));
    }

    if let Some(body) = entry.request_body.as_deref()
        && !body.is_empty()
    {
        parts.push(format!("--data-raw {}", shell_single_quote(body)));
    }

    parts.join(" \\\n  ")
}

fn shell_single_quote(value: &str) -> String {
    let escaped = value.replace('\'', "'\\''");
    format!("'{escaped}'")
}
