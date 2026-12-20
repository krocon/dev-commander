use super::{SshHostConfig, home_dir};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockMatchKind {
    HostPatterns,
    MatchAll,
    MatchHosts,
}

#[derive(Debug, Clone)]
struct RawHostBlock {
    kind: BlockMatchKind,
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

impl Default for RawHostBlock {
    fn default() -> Self {
        Self {
            kind: BlockMatchKind::HostPatterns,
            patterns: Vec::new(),
            host_name: None,
            user: None,
            port: None,
            identity_file: None,
            proxy_jump: None,
            forward_agent: None,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
        }
    }
}

const MAX_SSH_INCLUDE_DEPTH: usize = 8;

/// Returns the default user SSH config file path (`~/.ssh/config`) for the active OS.
pub fn default_ssh_config_path() -> Option<PathBuf> {
    home_dir().map(|home| home.join(".ssh").join("config"))
}

/// Loads real SSH hosts from `~/.ssh/config` (following `Include` directives).
///
/// Returns an empty list if `~/.ssh/config` does not exist (never injects mock hosts).
pub fn load_default_ssh_hosts() -> DcResult<Vec<SshHostConfig>> {
    let Some(path) = default_ssh_config_path() else {
        return Ok(Vec::new());
    };
    if !path.exists() {
        return Ok(Vec::new());
    }
    load_ssh_config_file(&path)
}

/// Loads and parses an OpenSSH config file from disk, resolving `Include` directives
/// relative to the config file's parent directory (or `~/.ssh`) with cycle protection.
pub fn load_ssh_config_file(path: &Path) -> DcResult<Vec<SshHostConfig>> {
    if !path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "SSH config file does not exist",
            path,
        ));
    }
    let mut visited = BTreeSet::new();
    let expanded = read_ssh_config_with_includes(path, 0, &mut visited)?;
    Ok(parse_ssh_config(&expanded))
}

fn read_ssh_config_with_includes(
    path: &Path,
    depth: usize,
    visited: &mut BTreeSet<PathBuf>,
) -> DcResult<String> {
    if depth > MAX_SSH_INCLUDE_DEPTH {
        return Ok(String::new());
    }
    let canonical = dc_core::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical) {
        return Ok(String::new());
    }
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

    let mut out = String::with_capacity(raw.len());
    for raw_line in raw.lines() {
        let stripped = strip_ssh_comment(raw_line).trim();
        if let Some((key, value)) = split_ssh_directive(stripped)
            && key.eq_ignore_ascii_case("include")
        {
            for pattern in split_ssh_tokens(value) {
                for inc_path in resolve_ssh_include_paths(base_dir, &pattern) {
                    if let Ok(nested) = read_ssh_config_with_includes(&inc_path, depth + 1, visited)
                    {
                        out.push_str(&nested);
                        out.push('\n');
                    }
                }
            }
            continue;
        }
        out.push_str(raw_line);
        out.push('\n');
    }
    Ok(out)
}

fn resolve_ssh_include_paths(base_dir: &Path, raw_pattern: &str) -> Vec<PathBuf> {
    let expanded = if let Some(rest) = raw_pattern.strip_prefix("~/") {
        home_dir().map_or_else(|| base_dir.join(rest), |h| h.join(rest))
    } else {
        let p = PathBuf::from(raw_pattern);
        if p.is_absolute() { p } else { base_dir.join(p) }
    };

    let Some(file_name) = expanded.file_name().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    if !file_name.contains('*') && !file_name.contains('?') {
        return if expanded.is_file() {
            vec![expanded]
        } else {
            Vec::new()
        };
    }

    let Some(dir) = expanded.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut matches: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| ssh_pattern_matches(file_name, name))
        })
        .collect();
    matches.sort();
    matches
}

/// Parses OpenSSH config text (`~/.ssh/config`) into concrete host configurations using
/// true OpenSSH **first-match-wins** precedence in file order.
///
/// Supports multi-line `Host` blocks, `Match all` / `Match host <pattern>`, `#` comments,
/// quoted arguments, `Key=Value` syntax, `Host *` and wildcard/negated patterns,
/// `LocalForward`, and `RemoteForward`.
/// Any non-standard password directives are deliberately ignored.
pub fn parse_ssh_config(content: &str) -> Vec<SshHostConfig> {
    let mut blocks: Vec<RawHostBlock> = Vec::new();
    let mut current: Option<RawHostBlock> = None;
    let mut skip_unsupported_match = false;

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
            if let Some(match_block) = parse_match_block_header(value) {
                skip_unsupported_match = false;
                current = Some(match_block);
            } else {
                skip_unsupported_match = true;
            }
            continue;
        }

        if key_lower == "host" {
            skip_unsupported_match = false;
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            let patterns = split_ssh_tokens(value);
            if !patterns.is_empty() {
                current = Some(RawHostBlock {
                    kind: BlockMatchKind::HostPatterns,
                    patterns,
                    ..RawHostBlock::default()
                });
            }
            continue;
        }

        if skip_unsupported_match {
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
        if block.kind != BlockMatchKind::HostPatterns {
            continue;
        }
        for pat in &block.patterns {
            if is_concrete_host_alias(pat)
                && !concrete_aliases.iter().any(|existing| existing == pat)
            {
                concrete_aliases.push(pat.clone());
            }
        }
    }

    // OpenSSH strict first-match-wins precedence: evaluate matching blocks in exact file order!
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

        for block in &blocks {
            if block_matches_alias(block, &alias) {
                apply_block_into(&mut merged, &mut forward_agent_set, block);
            }
        }

        hosts.push(merged);
    }

    hosts
}

fn parse_match_block_header(value: &str) -> Option<RawHostBlock> {
    let tokens = split_ssh_tokens(value);
    if tokens.is_empty() {
        return None;
    }
    let first = tokens[0].to_ascii_lowercase();
    if first == "all" {
        return Some(RawHostBlock {
            kind: BlockMatchKind::MatchAll,
            ..RawHostBlock::default()
        });
    }
    if first == "host" && tokens.len() >= 2 {
        let mut patterns = Vec::new();
        for tok in &tokens[1..] {
            for pat in tok.split(',') {
                let p = pat.trim();
                if !p.is_empty() {
                    patterns.push(p.to_string());
                }
            }
        }
        if !patterns.is_empty() {
            return Some(RawHostBlock {
                kind: BlockMatchKind::MatchHosts,
                patterns,
                ..RawHostBlock::default()
            });
        }
    }
    None
}

fn block_matches_alias(block: &RawHostBlock, alias: &str) -> bool {
    match block.kind {
        BlockMatchKind::MatchAll => true,
        BlockMatchKind::HostPatterns | BlockMatchKind::MatchHosts => {
            let mut matched = false;
            for pat in &block.patterns {
                if let Some(neg) = pat.strip_prefix('!') {
                    if ssh_pattern_matches(neg, alias) {
                        return false;
                    }
                } else if ssh_pattern_matches(pat, alias) {
                    matched = true;
                }
            }
            matched
        }
    }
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

pub(super) fn normalize_forward_directive(value: &str) -> Option<String> {
    let tokens = split_ssh_tokens(value);
    if tokens.len() >= 2 {
        Some(format!("{}:{}", tokens[0], tokens[1]))
    } else if tokens.len() == 1 && tokens[0].contains(':') {
        Some(tokens[0].clone())
    } else {
        None
    }
}
