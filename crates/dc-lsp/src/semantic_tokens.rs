//! LSP 3.17 Semantic Tokens (`full`, `full/delta`, `range`) decoding & delta caching
//! and Workspace-Trust-aware Web Language Server discovery (Prompts 037 & 039).

use crate::discovery::ServerDiscoverySource;
use crate::position::{PositionEncoding, wire_semantic_span_to_scalar};
use ropey::Rope;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// 1. LSP Semantic Tokens Models, Wire Parsers, Decoder & Delta Applier
// ---------------------------------------------------------------------------

/// Legend advertised by an LSP server inside `capabilities.semanticTokensProvider.legend`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspSemanticTokenLegend {
    #[serde(default)]
    pub token_types: Vec<String>,
    #[serde(default)]
    pub token_modifiers: Vec<String>,
}

/// Decoded semantic token with absolute 0-based line and Unicode scalar coordinates
/// (after Rope conversion via [`decode_lsp_semantic_tokens_with_rope`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspDecodedSemanticToken {
    pub line: u32,
    pub start_char: u32,
    pub length: u32,
    pub token_type: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<String>,
}

/// Single splice edit from `textDocument/semanticTokens/full/delta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspSemanticTokensEdit {
    pub start: u32,
    pub delete_count: u32,
    #[serde(default)]
    pub data: Vec<u32>,
}

/// Unified response payload for `textDocument/semanticTokens/full`, `full/delta`, and `range`.
///
/// When `data` is `Some(_)`, it represents a full replacement token array.
/// Otherwise `edits` contains incremental splices against the previously cached `result_id`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspSemanticTokensDeltaResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Vec<u32>>,
    #[serde(default)]
    pub edits: Vec<LspSemanticTokensEdit>,
}

/// Extracts `semanticTokensProvider.legend` from an LSP `initialize` capabilities object.
#[must_use]
pub fn parse_semantic_token_legend(capabilities: &Value) -> Option<LspSemanticTokenLegend> {
    let legend = capabilities.get("semanticTokensProvider")?.get("legend")?;

    let token_types = legend
        .get("tokenTypes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let token_modifiers = legend
        .get("tokenModifiers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();

    Some(LspSemanticTokenLegend {
        token_types,
        token_modifiers,
    })
}

fn parse_u32_array(value: &Value) -> Option<Vec<u32>> {
    let arr = value.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let num = item.as_u64().and_then(|v| u32::try_from(v).ok())?;
        out.push(num);
    }
    Some(out)
}

/// Parses a wire JSON result from `textDocument/semanticTokens/full`, `full/delta`, or `range`.
#[must_use]
pub fn parse_semantic_tokens_response(result: &Value) -> Option<LspSemanticTokensDeltaResponse> {
    if result.is_null() {
        return None;
    }

    let result_id = result
        .get("resultId")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let data = result.get("data").and_then(parse_u32_array);

    let edits: Vec<LspSemanticTokensEdit> = result
        .get("edits")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|edit| {
                    let start = edit
                        .get("start")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())?;
                    let delete_count = edit
                        .get("deleteCount")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())?;
                    let edit_data = edit
                        .get("data")
                        .and_then(parse_u32_array)
                        .unwrap_or_default();
                    Some(LspSemanticTokensEdit {
                        start,
                        delete_count,
                        data: edit_data,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if data.is_none() && edits.is_empty() && result_id.is_none() {
        return None;
    }

    Some(LspSemanticTokensDeltaResponse {
        result_id,
        data,
        edits,
    })
}

/// Decodes LSP 5-tuple semantic tokens `data` using `legend`.
#[must_use]
pub fn decode_lsp_semantic_tokens(
    data: &[u32],
    legend: &LspSemanticTokenLegend,
) -> Vec<LspDecodedSemanticToken> {
    decode_lsp_semantic_tokens_with_rope(data, legend, None, PositionEncoding::Utf16)
}

/// Decodes LSP 5-tuple semantic tokens `data` using `legend` and converts every token's wire
/// `(line, start, length)` in `encoding` into exact 0-based Unicode scalar offsets against `rope`.
#[must_use]
pub fn decode_lsp_semantic_tokens_with_rope(
    data: &[u32],
    legend: &LspSemanticTokenLegend,
    rope: Option<&Rope>,
    encoding: PositionEncoding,
) -> Vec<LspDecodedSemanticToken> {
    let mut decoded = Vec::with_capacity(data.len() / 5);
    let mut line = 0_u32;
    let mut start_char = 0_u32;

    for chunk in data.as_chunks::<5>().0 {
        let delta_line = chunk[0];
        let delta_start = chunk[1];
        let length = chunk[2];
        let type_idx = chunk[3] as usize;
        let mod_bits = chunk[4];

        line = line.saturating_add(delta_line);
        if delta_line == 0 {
            start_char = start_char.saturating_add(delta_start);
        } else {
            start_char = delta_start;
        }

        if length == 0 {
            continue;
        }

        let (out_line, out_start, out_len) = if let Some(doc_rope) = rope {
            wire_semantic_span_to_scalar(doc_rope, line, start_char, length, encoding)
        } else {
            (line, start_char, length)
        };
        if out_len == 0 {
            continue;
        }

        let token_type = legend
            .token_types
            .get(type_idx)
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned());

        let mut modifiers = Vec::new();
        let mut bits = mod_bits;
        while bits != 0 {
            let bit_idx = bits.trailing_zeros() as usize;
            if let Some(mod_name) = legend.token_modifiers.get(bit_idx) {
                modifiers.push(mod_name.clone());
            }
            bits &= bits - 1;
        }

        decoded.push(LspDecodedSemanticToken {
            line: out_line,
            start_char: out_start,
            length: out_len,
            token_type,
            modifiers,
        });
    }

    decoded
}

/// Applies an [`LspSemanticTokensDeltaResponse`] onto the cached `previous` token array.
///
/// If `response.data` is present, returns the full replacement array; otherwise applies all
/// `response.edits` in a single bounds-safe `O(N)` pass.
#[must_use]
pub fn apply_lsp_semantic_delta(
    previous: &[u32],
    response: &LspSemanticTokensDeltaResponse,
) -> Vec<u32> {
    if let Some(full) = &response.data {
        return full.clone();
    }
    if response.edits.is_empty() {
        return previous.to_vec();
    }

    let mut sorted_edits: Vec<&LspSemanticTokensEdit> = response.edits.iter().collect();
    sorted_edits.sort_by_key(|e| e.start);

    let mut out = Vec::with_capacity(previous.len());
    let mut cursor = 0_usize;

    for edit in sorted_edits {
        let start = (edit.start as usize).min(previous.len());
        if start > cursor {
            out.extend_from_slice(&previous[cursor..start]);
        }
        out.extend_from_slice(&edit.data);
        let next_cursor = start
            .saturating_add(edit.delete_count as usize)
            .min(previous.len());
        cursor = cursor.max(next_cursor);
    }

    if cursor < previous.len() {
        out.extend_from_slice(&previous[cursor..]);
    }

    out
}

// ---------------------------------------------------------------------------
// 2. Web Language Server Discovery (Workspace-Trust-Enforced)
// ---------------------------------------------------------------------------

/// Web & Frontend Studio language server categories (Prompt 039).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WebLspServerKind {
    Css,
    Html,
    Json,
    Tailwind,
    Svelte,
}

impl WebLspServerKind {
    /// Human-readable server label for status bar and LSP settings.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Css => "CSS Language Server",
            Self::Html => "HTML Language Server",
            Self::Json => "JSON Language Server",
            Self::Tailwind => "Tailwind CSS Language Server",
            Self::Svelte => "Svelte Language Server",
        }
    }
}

/// Discovered web language server binary and stdio launch configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedWebLspServer {
    pub kind: WebLspServerKind,
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub source: ServerDiscoverySource,
}

struct WebServerCandidate {
    kind: WebLspServerKind,
    binaries: &'static [&'static str],
    display_name: &'static str,
    args: &'static [&'static str],
}

const WEB_SERVER_CANDIDATES: &[WebServerCandidate] = &[
    WebServerCandidate {
        kind: WebLspServerKind::Css,
        binaries: &["vscode-css-language-server", "vscode-css-languageserver"],
        display_name: "vscode-css-language-server",
        args: &["--stdio"],
    },
    WebServerCandidate {
        kind: WebLspServerKind::Html,
        binaries: &["vscode-html-language-server", "vscode-html-languageserver"],
        display_name: "vscode-html-language-server",
        args: &["--stdio"],
    },
    WebServerCandidate {
        kind: WebLspServerKind::Json,
        binaries: &["vscode-json-language-server", "vscode-json-languageserver"],
        display_name: "vscode-json-language-server",
        args: &["--stdio"],
    },
    WebServerCandidate {
        kind: WebLspServerKind::Tailwind,
        binaries: &["tailwindcss-language-server"],
        display_name: "tailwindcss-language-server",
        args: &["--stdio"],
    },
    WebServerCandidate {
        kind: WebLspServerKind::Svelte,
        binaries: &["svelteserver", "svelte-language-server"],
        display_name: "svelte-language-server",
        args: &["--stdio"],
    },
];

#[cfg(unix)]
fn resolve_web_exec_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let metadata = std::fs::metadata(&candidate).ok()?;
    if metadata.is_file() && (metadata.permissions().mode() & 0o111 != 0) {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(windows)]
fn resolve_web_exec_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    const EXTENSIONS: &[&str] = &[".cmd", ".exe", ".bat", ""];
    for ext in EXTENSIONS {
        let candidate = dir.join(format!("{binary}{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(any(unix, windows)))]
fn resolve_web_exec_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    let candidate = dir.join(binary);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn find_web_binary_in_dir(dir: &Path, binaries: &[&str]) -> Option<PathBuf> {
    for bin in binaries {
        if let Some(found) = resolve_web_exec_in_dir(dir, bin) {
            return Some(found);
        }
    }
    None
}

fn find_web_binary_in_path(path_env: &OsStr, binaries: &[&str]) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_env) {
        if let Some(found) = find_web_binary_in_dir(&dir, binaries) {
            return Some(found);
        }
    }
    None
}

/// Detects CSS, HTML, JSON, Tailwind CSS, and Svelte language servers for `workspace_root`.
///
/// **Workspace Trust Security Boundary:** When `workspace_trusted == false` (Restricted Mode),
/// workspace-local `node_modules/.bin` executables are strictly skipped so untrusted
/// repositories can never execute arbitrary local binaries. Only globally installed `PATH`
/// language servers are returned.
#[must_use]
pub fn detect_web_language_servers(
    workspace_root: &Path,
    workspace_trusted: bool,
) -> Vec<DetectedWebLspServer> {
    let path_env = std::env::var_os("PATH");
    detect_web_language_servers_with_env(workspace_root, workspace_trusted, path_env.as_deref())
}

/// Deterministic variant of [`detect_web_language_servers`] accepting an explicit `PATH` for tests.
#[must_use]
pub fn detect_web_language_servers_with_env(
    workspace_root: &Path,
    workspace_trusted: bool,
    path_env: Option<&OsStr>,
) -> Vec<DetectedWebLspServer> {
    let mut detected = Vec::new();
    let mut resolved_kinds: HashSet<WebLspServerKind> = HashSet::new();

    // Pass 1: Workspace-local `node_modules/.bin` ONLY when workspace is trusted!
    if workspace_trusted {
        let local_bin = workspace_root.join("node_modules").join(".bin");
        if local_bin.is_dir() {
            for candidate in WEB_SERVER_CANDIDATES {
                if resolved_kinds.contains(&candidate.kind) {
                    continue;
                }
                if let Some(cmd) = find_web_binary_in_dir(&local_bin, candidate.binaries) {
                    resolved_kinds.insert(candidate.kind);
                    detected.push(DetectedWebLspServer {
                        kind: candidate.kind,
                        name: candidate.display_name.to_owned(),
                        command: cmd,
                        args: candidate.args.iter().map(|s| (*s).to_owned()).collect(),
                        source: ServerDiscoverySource::WorkspaceNodeModules,
                    });
                }
            }
        }
    }

    // Pass 2: Globally installed PATH servers (safe in both Trusted and Restricted modes).
    if let Some(paths) = path_env {
        for candidate in WEB_SERVER_CANDIDATES {
            if resolved_kinds.contains(&candidate.kind) {
                continue;
            }
            if let Some(cmd) = find_web_binary_in_path(paths, candidate.binaries) {
                resolved_kinds.insert(candidate.kind);
                detected.push(DetectedWebLspServer {
                    kind: candidate.kind,
                    name: candidate.display_name.to_owned(),
                    command: cmd,
                    args: candidate.args.iter().map(|s| (*s).to_owned()).collect(),
                    source: ServerDiscoverySource::SystemPath,
                });
            }
        }
    }

    detected
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[cfg(unix)]
    fn make_exec(dir: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        std::fs::create_dir_all(dir).expect("create dir");
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").expect("write exec");
        let mut perms = std::fs::metadata(&path).expect("meta").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[cfg(windows)]
    fn make_exec(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).expect("create dir");
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, "@echo off\r\n").expect("write exec");
        path
    }

    #[test]
    fn parses_legend_decodes_tokens_and_applies_full_and_delta_responses() {
        let caps = json!({
            "semanticTokensProvider": {
                "legend": {
                    "tokenTypes": ["namespace", "function", "parameter", "property"],
                    "tokenModifiers": ["declaration", "readonly", "deprecated"]
                }
            }
        });
        let legend = parse_semantic_token_legend(&caps).expect("legend");
        assert_eq!(legend.token_types.len(), 4);
        assert_eq!(legend.token_modifiers.len(), 3);

        let full_wire = json!({
            "resultId": "rev-1",
            "data": [0, 4, 8, 1, 1, 0, 9, 3, 2, 2, 1, 2, 5, 3, 4]
        });
        let full_resp = parse_semantic_tokens_response(&full_wire).expect("full response");
        assert_eq!(full_resp.result_id.as_deref(), Some("rev-1"));

        let data_v1 = apply_lsp_semantic_delta(&[], &full_resp);
        let tokens_v1 = decode_lsp_semantic_tokens(&data_v1, &legend);
        assert_eq!(tokens_v1.len(), 3);
        assert_eq!(tokens_v1[0].token_type, "function");
        assert_eq!(tokens_v1[0].modifiers, vec!["declaration"]);
        assert_eq!(tokens_v1[1].line, 0);
        assert_eq!(tokens_v1[1].start_char, 13);
        assert_eq!(tokens_v1[1].token_type, "parameter");
        assert_eq!(tokens_v1[2].line, 1);
        assert_eq!(tokens_v1[2].start_char, 2);
        assert_eq!(tokens_v1[2].modifiers, vec!["deprecated"]);

        // Delta response updating the 2nd token
        let delta_wire = json!({
            "resultId": "rev-2",
            "edits": [
                { "start": 5, "deleteCount": 5, "data": [0, 10, 6, 3, 6] }
            ]
        });
        let delta_resp = parse_semantic_tokens_response(&delta_wire).expect("delta response");
        let data_v2 = apply_lsp_semantic_delta(&data_v1, &delta_resp);
        let tokens_v2 = decode_lsp_semantic_tokens(&data_v2, &legend);
        assert_eq!(tokens_v2.len(), 3);
        assert_eq!(tokens_v2[1].start_char, 14);
        assert_eq!(tokens_v2[1].length, 6);
        assert_eq!(tokens_v2[1].token_type, "property");
        assert_eq!(tokens_v2[1].modifiers, vec!["readonly", "deprecated"]);
    }

    #[test]
    fn web_lsp_detection_blocks_local_node_modules_when_workspace_untrusted() {
        let tmp = TempDir::new().expect("tempdir");
        let workspace = tmp.path().join("untrusted-repo");
        let local_bin = workspace.join("node_modules").join(".bin");
        let global_bin = tmp.path().join("global-bin");

        let local_css = make_exec(&local_bin, "vscode-css-language-server");
        let local_tw = make_exec(&local_bin, "tailwindcss-language-server");
        let local_svelte = make_exec(&local_bin, "svelte-language-server");

        let global_css = make_exec(&global_bin, "vscode-css-language-server");
        let global_html = make_exec(&global_bin, "vscode-html-language-server");
        let global_json = make_exec(&global_bin, "vscode-json-language-server");

        let path_env = std::env::join_paths([global_bin.as_path()]).expect("join PATH");

        // 1. Untrusted workspace -> MUST block all workspace node_modules/.bin servers!
        let restricted =
            detect_web_language_servers_with_env(&workspace, false, Some(path_env.as_os_str()));
        assert_eq!(restricted.len(), 3);
        assert!(
            restricted
                .iter()
                .all(|s| s.source == ServerDiscoverySource::SystemPath)
        );
        assert!(restricted.iter().all(|s| s.command != local_css));
        assert!(
            restricted
                .iter()
                .all(|s| s.kind != WebLspServerKind::Tailwind)
        );
        assert!(
            restricted
                .iter()
                .all(|s| s.kind != WebLspServerKind::Svelte)
        );

        let css_restricted = restricted
            .iter()
            .find(|s| s.kind == WebLspServerKind::Css)
            .expect("global css");
        assert_eq!(css_restricted.command, global_css);
        assert!(restricted.iter().any(|s| s.command == global_html));
        assert!(restricted.iter().any(|s| s.command == global_json));

        // 2. Trusted workspace -> prefers workspace node_modules/.bin and includes Tailwind + Svelte!
        let trusted =
            detect_web_language_servers_with_env(&workspace, true, Some(path_env.as_os_str()));
        assert_eq!(trusted.len(), 5);
        let css_trusted = trusted
            .iter()
            .find(|s| s.kind == WebLspServerKind::Css)
            .expect("local css");
        assert_eq!(css_trusted.command, local_css);
        assert_eq!(
            css_trusted.source,
            ServerDiscoverySource::WorkspaceNodeModules
        );
        assert!(trusted.iter().any(|s| s.command == local_tw));
        assert!(trusted.iter().any(|s| s.command == local_svelte));
    }
}
