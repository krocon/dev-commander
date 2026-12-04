//! SSH config parser, tunnel command builder, and deterministic mock SFTP backend.
//!
//! Security invariant: plaintext SSH passwords and passphrases are never stored,
//! serialized, or emitted in command arguments.

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Transport mode of the active IDE workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceTransport {
    #[default]
    Local,
    SshRemote,
    DevContainer,
}

/// Direction and mode of an SSH port-forwarding tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SshTunnelKind {
    /// Local port forward (`-L [bind:]local_port:remote_host:remote_port`).
    Local,
    /// Remote port forward (`-R [bind:]remote_port:local_host:local_port`).
    Remote,
    /// Dynamic SOCKS5 proxy (`-D [bind:]local_port`).
    DynamicSocks,
}

/// Specification for an SSH tunnel managed by Dev Commander.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTunnelSpec {
    pub id: String,
    pub kind: SshTunnelKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind_address: Option<String>,
    pub local_port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Parsed SSH host entry from `~/.ssh/config` or managed SSH profiles.
///
/// Plaintext passwords are intentionally excluded; authentication delegates to
/// SSH keys, `ssh-agent`, or interactive terminal prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshHostConfig {
    pub alias: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_jump: Option<String>,
    #[serde(default)]
    pub forward_agent: bool,
    #[serde(default)]
    pub local_forwards: Vec<String>,
    #[serde(default)]
    pub remote_forwards: Vec<String>,
}

/// Directory or file entry returned by the SFTP browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub permissions: String,
    pub modified_ms: u64,
}

#[derive(Debug, Clone, Default)]
struct RawHostBlock {
    patterns: Vec<String>,
    host_name: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<String>,
    proxy_jump: Option<String>,
    forward_agent: Option<bool>,
    local_forwards: Vec<String>,
    remote_forwards: Vec<String>,
}

/// Returns the default user SSH config file path (`~/.ssh/config`) for the active OS.
pub fn default_ssh_config_path() -> Option<PathBuf> {
    home_dir().map(|home| home.join(".ssh").join("config"))
}

#[cfg(unix)]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(windows)]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

#[cfg(not(any(unix, windows)))]
fn home_dir() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn ssh_executable() -> &'static str {
    "ssh.exe"
}

#[cfg(not(windows))]
fn ssh_executable() -> &'static str {
    "ssh"
}

/// Loads and parses an OpenSSH config file from disk.
pub fn load_ssh_config_file(path: &Path) -> DcResult<Vec<SshHostConfig>> {
    if !path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "SSH config file does not exist",
            path,
        ));
    }
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    Ok(parse_ssh_config(&raw))
}

/// Parses OpenSSH config text (`~/.ssh/config`) into concrete host configurations.
///
/// Supports multi-line `Host` blocks, `#` comments, quoted arguments, `Key=Value`
/// syntax, `Host *` and wildcard fallback blocks, `LocalForward`, and `RemoteForward`.
/// Any non-standard password directives are deliberately ignored.
pub fn parse_ssh_config(content: &str) -> Vec<SshHostConfig> {
    let mut blocks: Vec<RawHostBlock> = Vec::new();
    let mut current: Option<RawHostBlock> = None;
    let mut in_match_block = false;

    for raw_line in content.lines() {
        let line = strip_ssh_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        let Some((key, value)) = split_ssh_directive(line) else {
            continue;
        };
        let key_lower = key.to_ascii_lowercase();

        if key_lower == "match" {
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            in_match_block = true;
            continue;
        }

        if key_lower == "host" {
            in_match_block = false;
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            let patterns = split_ssh_tokens(value);
            if !patterns.is_empty() {
                current = Some(RawHostBlock {
                    patterns,
                    ..RawHostBlock::default()
                });
            }
            continue;
        }

        if in_match_block {
            continue;
        }

        let Some(block) = current.as_mut() else {
            continue;
        };

        let unquoted = unquote_ssh_value(value);
        match key_lower.as_str() {
            "hostname" => {
                if block.host_name.is_none() && !unquoted.is_empty() {
                    block.host_name = Some(unquoted);
                }
            }
            "user" => {
                if block.user.is_none() && !unquoted.is_empty() {
                    block.user = Some(unquoted);
                }
            }
            "port" => {
                if block.port.is_none()
                    && let Ok(parsed_port) = unquoted.parse::<u16>()
                    && parsed_port > 0
                {
                    block.port = Some(parsed_port);
                }
            }
            "identityfile" => {
                if block.identity_file.is_none() && !unquoted.is_empty() {
                    block.identity_file = Some(unquoted);
                }
            }
            "proxyjump" => {
                if block.proxy_jump.is_none()
                    && !unquoted.is_empty()
                    && !unquoted.eq_ignore_ascii_case("none")
                {
                    block.proxy_jump = Some(unquoted);
                }
            }
            "forwardagent" => {
                if block.forward_agent.is_none() {
                    block.forward_agent = parse_ssh_bool(&unquoted);
                }
            }
            "localforward" => {
                if let Some(normalized) = normalize_forward_directive(value) {
                    block.local_forwards.push(normalized);
                }
            }
            "remoteforward" => {
                if let Some(normalized) = normalize_forward_directive(value) {
                    block.remote_forwards.push(normalized);
                }
            }
            // Explicitly ignore any non-standard plaintext password directives.
            "password" | "passphrase" => {}
            _ => {}
        }
    }

    if let Some(block) = current {
        blocks.push(block);
    }

    // Collect distinct concrete host aliases in order of first appearance.
    let mut concrete_aliases: Vec<String> = Vec::new();
    for block in &blocks {
        for pat in &block.patterns {
            if is_concrete_host_alias(pat)
                && !concrete_aliases.iter().any(|existing| existing == pat)
            {
                concrete_aliases.push(pat.clone());
            }
        }
    }

    let mut hosts = Vec::with_capacity(concrete_aliases.len());
    for alias in concrete_aliases {
        let mut merged = SshHostConfig {
            alias: alias.clone(),
            host_name: None,
            user: None,
            port: None,
            identity_file: None,
            proxy_jump: None,
            forward_agent: false,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
        };
        let mut forward_agent_set = false;

        // Pass 1: apply concrete blocks that explicitly list this alias.
        for block in &blocks {
            if block.patterns.iter().any(|p| p == &alias) {
                apply_block_into(&mut merged, &mut forward_agent_set, block);
            }
        }

        // Pass 2: apply matching wildcard blocks (such as `Host *` or `Host *.corp`) as defaults.
        for block in &blocks {
            if block_matches_wildcard(block, &alias) {
                apply_block_into(&mut merged, &mut forward_agent_set, block);
            }
        }

        hosts.push(merged);
    }

    hosts
}

fn apply_block_into(
    target: &mut SshHostConfig,
    forward_agent_set: &mut bool,
    block: &RawHostBlock,
) {
    if target.host_name.is_none() {
        target.host_name.clone_from(&block.host_name);
    }
    if target.user.is_none() {
        target.user.clone_from(&block.user);
    }
    if target.port.is_none() {
        target.port = block.port;
    }
    if target.identity_file.is_none() {
        target.identity_file.clone_from(&block.identity_file);
    }
    if target.proxy_jump.is_none() {
        target.proxy_jump.clone_from(&block.proxy_jump);
    }
    if !*forward_agent_set && let Some(flag) = block.forward_agent {
        target.forward_agent = flag;
        *forward_agent_set = true;
    }
    for fwd in &block.local_forwards {
        if !target.local_forwards.iter().any(|existing| existing == fwd) {
            target.local_forwards.push(fwd.clone());
        }
    }
    for fwd in &block.remote_forwards {
        if !target
            .remote_forwards
            .iter()
            .any(|existing| existing == fwd)
        {
            target.remote_forwards.push(fwd.clone());
        }
    }
}

fn is_concrete_host_alias(pattern: &str) -> bool {
    !pattern.is_empty()
        && !pattern.starts_with('!')
        && !pattern.contains('*')
        && !pattern.contains('?')
}

fn block_matches_wildcard(block: &RawHostBlock, alias: &str) -> bool {
    let mut matched_wildcard = false;
    for pat in &block.patterns {
        if let Some(neg) = pat.strip_prefix('!') {
            if ssh_pattern_matches(neg, alias) {
                return false;
            }
        } else if (pat.contains('*') || pat.contains('?')) && ssh_pattern_matches(pat, alias) {
            matched_wildcard = true;
        }
    }
    matched_wildcard
}

fn ssh_pattern_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }

    pi == p.len()
}

fn strip_ssh_comment(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn split_ssh_directive(line: &str) -> Option<(&str, &str)> {
    let mut eq_idx: Option<usize> = None;
    let mut ws_idx: Option<usize> = None;

    for (idx, ch) in line.char_indices() {
        if ch == '=' && eq_idx.is_none() {
            eq_idx = Some(idx);
            break;
        }
        if ch.is_whitespace() {
            ws_idx = Some(idx);
            break;
        }
    }

    if let Some(idx) = eq_idx {
        let key = line[..idx].trim();
        let val = line[idx + 1..].trim();
        if key.is_empty() || val.is_empty() {
            return None;
        }
        return Some((key, val));
    }

    let idx = ws_idx?;
    let key = line[..idx].trim();
    let rest = line[idx..].trim();
    let val = rest.strip_prefix('=').map_or(rest, str::trim);
    if key.is_empty() || val.is_empty() {
        return None;
    }
    Some((key, val))
}

fn split_ssh_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }

    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn unquote_ssh_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_ssh_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn normalize_forward_directive(value: &str) -> Option<String> {
    let tokens = split_ssh_tokens(value);
    if tokens.len() >= 2 {
        Some(format!("{}:{}", tokens[0], tokens[1]))
    } else if tokens.len() == 1 && tokens[0].contains(':') {
        Some(tokens[0].clone())
    } else {
        None
    }
}

/// Builds a safe `ssh` argv vector (no shell interpolation) with `-p`, `-i`, `-J`, `-A`,
/// and `-L` / `-R` / `-D` tunnel forwarding flags.
///
/// Any host/tunnel argument containing control characters or leading `-` option injection
/// is sanitized/skipped before assembling the argv vector.
pub fn build_ssh_terminal_command(host: &SshHostConfig, tunnels: &[SshTunnelSpec]) -> Vec<String> {
    let mut argv = vec![ssh_executable().to_string()];

    if let Some(port) = host.port
        && port > 0
    {
        argv.push("-p".to_string());
        argv.push(port.to_string());
    }

    if let Some(identity) = &host.identity_file
        && is_safe_ssh_arg(identity)
    {
        argv.push("-i".to_string());
        argv.push(identity.clone());
    }

    if let Some(jump) = &host.proxy_jump
        && is_safe_ssh_arg(jump)
    {
        argv.push("-J".to_string());
        argv.push(jump.clone());
    }

    if host.forward_agent {
        argv.push("-A".to_string());
    }

    for fwd in &host.local_forwards {
        if let Some(spec) = normalize_forward_directive(fwd)
            && is_safe_ssh_arg(&spec)
        {
            argv.push("-L".to_string());
            argv.push(spec);
        }
    }

    for fwd in &host.remote_forwards {
        if let Some(spec) = normalize_forward_directive(fwd)
            && is_safe_ssh_arg(&spec)
        {
            argv.push("-R".to_string());
            argv.push(spec);
        }
    }

    for tunnel in tunnels {
        let bind_prefix = tunnel
            .bind_address
            .as_deref()
            .filter(|addr| !addr.is_empty() && is_safe_ssh_arg(addr))
            .map_or_else(String::new, |addr| format!("{addr}:"));

        match tunnel.kind {
            SshTunnelKind::Local => {
                let remote_host = tunnel
                    .remote_host
                    .as_deref()
                    .filter(|h| !h.is_empty() && is_safe_ssh_arg(h))
                    .unwrap_or("127.0.0.1");
                let remote_port = tunnel.remote_port.unwrap_or(tunnel.local_port);
                argv.push("-L".to_string());
                argv.push(format!(
                    "{bind_prefix}{}:{remote_host}:{remote_port}",
                    tunnel.local_port
                ));
            }
            SshTunnelKind::Remote => {
                let target_host = tunnel
                    .remote_host
                    .as_deref()
                    .filter(|h| !h.is_empty() && is_safe_ssh_arg(h))
                    .unwrap_or("127.0.0.1");
                let remote_port = tunnel.remote_port.unwrap_or(tunnel.local_port);
                argv.push("-R".to_string());
                argv.push(format!(
                    "{bind_prefix}{remote_port}:{target_host}:{}",
                    tunnel.local_port
                ));
            }
            SshTunnelKind::DynamicSocks => {
                argv.push("-D".to_string());
                argv.push(format!("{bind_prefix}{}", tunnel.local_port));
            }
        }
    }

    let raw_host = host
        .host_name
        .as_deref()
        .filter(|h| !h.is_empty())
        .unwrap_or(&host.alias);
    let clean_host = raw_host.trim_start_matches('-');
    let destination = match host.user.as_deref().filter(|u| !u.is_empty()) {
        Some(user) if is_safe_ssh_arg(user) && !clean_host.contains('@') => {
            format!("{user}@{clean_host}")
        }
        _ => clean_host.to_string(),
    };

    argv.push(destination);
    argv
}

fn is_safe_ssh_arg(value: &str) -> bool {
    !value.is_empty() && !value.starts_with('-') && !value.chars().any(|ch| ch.is_control())
}

/// Returns deterministic mock SSH host entries for Browser Dev Mode and tests.
pub fn mock_ssh_hosts() -> Vec<SshHostConfig> {
    vec![
        SshHostConfig {
            alias: "staging-dev".to_string(),
            host_name: Some("10.24.0.18".to_string()),
            user: Some("deploy".to_string()),
            port: Some(22),
            identity_file: Some("~/.ssh/id_ed25519".to_string()),
            proxy_jump: Some("bastion.internal".to_string()),
            forward_agent: true,
            local_forwards: vec!["5432:127.0.0.1:5432".to_string()],
            remote_forwards: Vec::new(),
        },
        SshHostConfig {
            alias: "prod-bastion".to_string(),
            host_name: Some("bastion.acme.internal".to_string()),
            user: Some("ops".to_string()),
            port: Some(2222),
            identity_file: Some("~/.ssh/id_ed25519_prod".to_string()),
            proxy_jump: None,
            forward_agent: false,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
        },
        SshHostConfig {
            alias: "rust-build-arm64".to_string(),
            host_name: Some("192.168.50.42".to_string()),
            user: Some("builder".to_string()),
            port: Some(22),
            identity_file: Some("~/.ssh/id_ed25519".to_string()),
            proxy_jump: None,
            forward_agent: true,
            local_forwards: vec!["127.0.0.1:8080:127.0.0.1:8080".to_string()],
            remote_forwards: vec!["9000:127.0.0.1:9000".to_string()],
        },
    ]
}

/// Returns a deterministic mock SFTP directory tree for Browser Dev Mode and tests.
pub fn mock_sftp_tree(path: &str) -> Vec<SftpEntry> {
    let normalized = normalize_remote_path(path);
    match normalized.as_str() {
        "/" => vec![
            SftpEntry {
                name: "etc".to_string(),
                path: "/etc".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_000_000_000,
            },
            SftpEntry {
                name: "home".to_string(),
                path: "/home".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_100_000_000,
            },
            SftpEntry {
                name: "srv".to_string(),
                path: "/srv".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_200_000_000,
            },
        ],
        "/srv" => vec![SftpEntry {
            name: "app".to_string(),
            path: "/srv/app".to_string(),
            is_dir: true,
            size_bytes: 4096,
            permissions: "drwxr-xr-x".to_string(),
            modified_ms: 1_733_250_000_000,
        }],
        "/srv/app" => vec![
            SftpEntry {
                name: "src".to_string(),
                path: "/srv/app/src".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_260_000_000,
            },
            SftpEntry {
                name: "Cargo.toml".to_string(),
                path: "/srv/app/Cargo.toml".to_string(),
                is_dir: false,
                size_bytes: 1_420,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_261_000_000,
            },
            SftpEntry {
                name: "docker-compose.yml".to_string(),
                path: "/srv/app/docker-compose.yml".to_string(),
                is_dir: false,
                size_bytes: 2_380,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_262_000_000,
            },
            SftpEntry {
                name: "README.md".to_string(),
                path: "/srv/app/README.md".to_string(),
                is_dir: false,
                size_bytes: 3_110,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_263_000_000,
            },
        ],
        "/srv/app/src" => vec![
            SftpEntry {
                name: "main.rs".to_string(),
                path: "/srv/app/src/main.rs".to_string(),
                is_dir: false,
                size_bytes: 4_812,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_270_000_000,
            },
            SftpEntry {
                name: "server.rs".to_string(),
                path: "/srv/app/src/server.rs".to_string(),
                is_dir: false,
                size_bytes: 7_240,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_271_000_000,
            },
        ],
        "/home" => vec![SftpEntry {
            name: "deploy".to_string(),
            path: "/home/deploy".to_string(),
            is_dir: true,
            size_bytes: 4096,
            permissions: "drwxr-x---".to_string(),
            modified_ms: 1_733_200_000_000,
        }],
        "/home/deploy" => vec![
            SftpEntry {
                name: "workspace".to_string(),
                path: "/home/deploy/workspace".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_280_000_000,
            },
            SftpEntry {
                name: ".bashrc".to_string(),
                path: "/home/deploy/.bashrc".to_string(),
                is_dir: false,
                size_bytes: 1_850,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_210_000_000,
            },
        ],
        "/etc" => vec![SftpEntry {
            name: "hosts".to_string(),
            path: "/etc/hosts".to_string(),
            is_dir: false,
            size_bytes: 412,
            permissions: "-rw-r--r--".to_string(),
            modified_ms: 1_733_050_000_000,
        }],
        _ => Vec::new(),
    }
}

fn normalize_remote_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_string();
    }
    let with_leading = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    with_leading.trim_end_matches('/').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_multi_host_ssh_config_with_comments_and_wildcard_defaults() {
        let raw = r#"
# Global defaults applied to hosts without overrides
Host *
    User default-user
    Port 2200
    IdentityFile "~/.ssh/id_ed25519"
    ForwardAgent yes

Host staging staging-alt
    HostName 10.0.1.50
    User deploy
    ProxyJump bastion.internal
    LocalForward 5432 127.0.0.1:5432
    RemoteForward 9000 localhost:9000
    Password should-never-be-stored # non-standard ignored directive

Host db-node
    HostName=10.0.2.20
    Port=54322
    ForwardAgent no

Host *.internal
    User internal-ops
    LocalForward 127.0.0.1:6379 127.0.0.1:6379
"#;

        let hosts = parse_ssh_config(raw);
        assert_eq!(hosts.len(), 3);

        let staging = &hosts[0];
        assert_eq!(staging.alias, "staging");
        assert_eq!(staging.host_name.as_deref(), Some("10.0.1.50"));
        assert_eq!(staging.user.as_deref(), Some("deploy"));
        assert_eq!(staging.port, Some(2200));
        assert_eq!(staging.identity_file.as_deref(), Some("~/.ssh/id_ed25519"));
        assert_eq!(staging.proxy_jump.as_deref(), Some("bastion.internal"));
        assert!(staging.forward_agent);
        assert_eq!(staging.local_forwards, vec!["5432:127.0.0.1:5432"]);
        assert_eq!(staging.remote_forwards, vec!["9000:localhost:9000"]);

        let staging_alt = &hosts[1];
        assert_eq!(staging_alt.alias, "staging-alt");
        assert_eq!(staging_alt.host_name.as_deref(), Some("10.0.1.50"));

        let db = &hosts[2];
        assert_eq!(db.alias, "db-node");
        assert_eq!(db.host_name.as_deref(), Some("10.0.2.20"));
        assert_eq!(db.user.as_deref(), Some("default-user"));
        assert_eq!(db.port, Some(54322));
        assert!(!db.forward_agent);

        let serialized = serde_json::to_string(&hosts).expect("serialize ssh hosts");
        assert!(!serialized.contains("should-never-be-stored"));
        assert!(serialized.contains("\"hostName\""));
    }

    #[test]
    fn inherits_bottom_of_file_host_star_defaults() {
        let raw = r#"
Host app-eu
    HostName eu.example.com

Host *
    User ubuntu
    IdentityFile ~/.ssh/shared_key
    ForwardAgent yes
"#;
        let hosts = parse_ssh_config(raw);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].user.as_deref(), Some("ubuntu"));
        assert_eq!(hosts[0].identity_file.as_deref(), Some("~/.ssh/shared_key"));
        assert!(hosts[0].forward_agent);
    }

    #[test]
    fn builds_safe_ssh_terminal_command_with_all_tunnel_kinds() {
        let host = SshHostConfig {
            alias: "staging-dev".to_string(),
            host_name: Some("10.24.0.18".to_string()),
            user: Some("deploy".to_string()),
            port: Some(2222),
            identity_file: Some("~/.ssh/id_ed25519".to_string()),
            proxy_jump: Some("bastion.internal".to_string()),
            forward_agent: true,
            local_forwards: vec!["5432 127.0.0.1:5432".to_string()],
            remote_forwards: vec!["8080 127.0.0.1:3000".to_string()],
        };
        let tunnels = vec![
            SshTunnelSpec {
                id: "t-local".to_string(),
                kind: SshTunnelKind::Local,
                bind_address: Some("127.0.0.1".to_string()),
                local_port: 15432,
                remote_host: Some("db.internal".to_string()),
                remote_port: Some(5432),
                label: Some("Postgres".to_string()),
            },
            SshTunnelSpec {
                id: "t-remote".to_string(),
                kind: SshTunnelKind::Remote,
                bind_address: None,
                local_port: 4200,
                remote_host: Some("127.0.0.1".to_string()),
                remote_port: Some(14200),
                label: Some("Dev UI".to_string()),
            },
            SshTunnelSpec {
                id: "t-socks".to_string(),
                kind: SshTunnelKind::DynamicSocks,
                bind_address: Some("127.0.0.1".to_string()),
                local_port: 1080,
                remote_host: None,
                remote_port: None,
                label: Some("SOCKS".to_string()),
            },
        ];

        let cmd = build_ssh_terminal_command(&host, &tunnels);
        assert!(cmd[0].starts_with("ssh"));
        assert!(cmd.windows(2).any(|w| w == ["-p", "2222"]));
        assert!(cmd.windows(2).any(|w| w == ["-i", "~/.ssh/id_ed25519"]));
        assert!(cmd.windows(2).any(|w| w == ["-J", "bastion.internal"]));
        assert!(cmd.contains(&"-A".to_string()));
        assert!(cmd.windows(2).any(|w| w == ["-L", "5432:127.0.0.1:5432"]));
        assert!(cmd.windows(2).any(|w| w == ["-R", "8080:127.0.0.1:3000"]));
        assert!(
            cmd.windows(2)
                .any(|w| w == ["-L", "127.0.0.1:15432:db.internal:5432"])
        );
        assert!(cmd.windows(2).any(|w| w == ["-R", "14200:127.0.0.1:4200"]));
        assert!(cmd.windows(2).any(|w| w == ["-D", "127.0.0.1:1080"]));
        assert_eq!(cmd.last().map(String::as_str), Some("deploy@10.24.0.18"));
    }

    #[test]
    fn loads_ssh_config_from_tempdir_and_mocks_sftp_tree() {
        let dir = TempDir::new().expect("create tempdir");
        let cfg_path = dir.path().join("config");
        std::fs::write(&cfg_path, "Host demo\n  HostName 127.0.0.1\n  User dev\n")
            .expect("write ssh config");

        let parsed = load_ssh_config_file(&cfg_path).expect("load ssh config");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].alias, "demo");

        assert!(!mock_ssh_hosts().is_empty());
        let root_entries = mock_sftp_tree("/");
        assert!(root_entries.iter().any(|e| e.name == "srv" && e.is_dir));
        let app_entries = mock_sftp_tree("/srv/app/");
        assert!(
            app_entries
                .iter()
                .any(|e| e.name == "Cargo.toml" && !e.is_dir)
        );
    }

    #[test]
    fn sanitizes_option_injection_in_ssh_command_and_serializes_transport() {
        let malicious = SshHostConfig {
            alias: "-oProxyCommand=evil".to_string(),
            host_name: Some("--evil.example.com".to_string()),
            user: Some("-oUser=bad".to_string()),
            port: Some(22),
            identity_file: Some("-oIdentityFile=/tmp/x".to_string()),
            proxy_jump: Some("-oJump=x".to_string()),
            forward_agent: false,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
        };
        let cmd = build_ssh_terminal_command(&malicious, &[]);
        assert!(!cmd.iter().any(|arg| arg.contains("ProxyCommand")));
        assert!(!cmd.iter().any(|arg| arg.starts_with("-o")));
        assert_eq!(cmd.last().map(String::as_str), Some("evil.example.com"));

        let json = serde_json::to_string(&WorkspaceTransport::DevContainer)
            .expect("serialize WorkspaceTransport");
        assert_eq!(json, "\"devContainer\"");
    }
}
