//! Real Rust `@`-mention resolver for AI Chat and Agent panels (`crates/dc-ai`).
//!
//! Resolves every mention kind with real content from IDE subsystems (`dc-editor-core`,
//! `dc-git`, `dc-index`, `dc-lsp`, `dc-test`, `dc-shell`, `dc-mcp`, hardened HTTPS `@url`,
//! and `@image`) — zero placeholder comments!
//!
//! Security & honesty invariants:
//! - `.dcaiignore` / `.aiignore` and `redact_agent_secrets` are enforced on EVERY attachment.
//! - Large attachments are truncated cleanly at a UTF-8 boundary with explicit `truncated = true`,
//!   `original_bytes`, `truncation_notice`, and a visible truncation trailer — never silently.
//! - `@url` is strictly HTTPS-only (including every redirect hop), blocks loopback/private/
//!   link-local/CGNAT/multicast/unspecified IPv4 & IPv6 targets (DNS-checked before connect),
//!   and enforces a chunk-streamed 512 KiB byte limit.

use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::{ContextItem, ContextItemKind, estimate_context_tokens};
use dc_core::{
    DcError, DcErrorCode, DcResult, resolve_confined_path, resolve_confined_relative_path,
};
use dc_git::GitRepo;
use dc_index::WorkspaceIndexStore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Default maximum UTF-8 bytes per resolved text mention before explicit truncation.
pub const DEFAULT_MAX_MENTION_BYTES: usize = 24 * 1024;
/// Maximum allowed `max_bytes` override per text mention.
pub const MAX_MENTION_BYTES_CAP: usize = 64 * 1024;
/// Maximum streamed download bytes for `@url` (512 KiB).
pub const MAX_URL_FETCH_BYTES: usize = 512 * 1024;
/// Maximum redirect hops followed for `@url`.
pub const MAX_URL_REDIRECT_HOPS: usize = 5;
/// Maximum image attachment size in raw bytes (8 MiB).
pub const MAX_IMAGE_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;

static MENTION_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_mention_id(prefix: &str) -> String {
    let seq = MENTION_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("mention-{prefix}-{seq}")
}

/// Supported `@`-mention kinds across Chat and Agent inputs (EN & DE picker aliases map here).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum MentionKind {
    File,
    Folder,
    Symbol,
    Selection,
    OpenTabs,
    GitDiff,
    Commit,
    Problems,
    Terminal,
    TestFailures,
    Url,
    Image,
    McpResource,
}

impl MentionKind {
    /// Returns `true` for mention kinds that perform network, Git subprocess, or MCP I/O
    /// and therefore MUST be blocked in Restricted Mode.
    pub const fn requires_trusted_workspace(self) -> bool {
        matches!(
            self,
            Self::GitDiff | Self::Commit | Self::Url | Self::McpResource
        )
    }
}

/// Typed IPC request to resolve a single `@`-mention into a real inspectable [`ContextItem`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ResolveMentionRequest {
    pub kind: Option<MentionKind>,
    /// Target identifier depending on `kind`:
    /// - `File`/`Folder`/`Image`: workspace-relative or confined path
    /// - `Symbol`: symbol query or `path::symbol`
    /// - `GitDiff`: `"workingTree"` (default), `"staged"`, or `"branch:<name>"`
    /// - `Commit`: commit hash or `"HEAD"`
    /// - `Problems`: optional workspace-relative file filter
    /// - `Terminal`: optional shell session id
    /// - `Url`: `https://...` URL
    /// - `McpResource`: `"<serverId>::<uri>"`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target: Option<String>,
    /// Optional explicit label override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label: Option<String>,
    /// Optional pasted/dropped inline payload (e.g. `data:image/png;base64,...` for `@image`
    /// or active editor selection fallback when buffer is browser-only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub inline_payload: Option<String>,
    /// Optional MIME type for pasted/dropped `@image`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mime_type: Option<String>,
    /// Optional byte budget override (clamped to `1024..=MAX_MENTION_BYTES_CAP`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub max_bytes: Option<usize>,
}

/// Candidate item returned for the keyboard-driven fuzzy `@`-mention picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MentionCandidate {
    pub kind: MentionKind,
    pub target: String,
    pub label: String,
    pub detail: String,
}

/// Live IDE runtime snapshot supplied by the host (`apps/ide/src-tauri` or test doubles)
/// so `crates/dc-ai` remains 100% Tauri-free.
#[derive(Debug, Clone, Default)]
pub struct MentionHostSnapshot {
    pub open_tabs: Vec<OpenTabSnapshot>,
    pub active_selection: Option<ActiveSelectionSnapshot>,
    pub problems: Vec<ProblemSnapshot>,
    pub terminal_output: Option<TerminalOutputSnapshot>,
    pub test_failures: Vec<TestFailureSnapshot>,
    pub mcp_resource_content: Option<(String, String, String)>,
}

#[derive(Debug, Clone)]
pub struct OpenTabSnapshot {
    pub path: String,
    pub title: String,
    pub dirty: bool,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct ActiveSelectionSnapshot {
    pub path: Option<String>,
    pub start_line: u32,
    pub end_line: u32,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ProblemSnapshot {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub severity: String,
    pub source: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct TerminalOutputSnapshot {
    pub session_id: String,
    pub cwd: Option<String>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TestFailureSnapshot {
    pub suite: String,
    pub test_name: String,
    pub file_path: Option<String>,
    pub line: Option<u32>,
    pub message: String,
    pub stack: Option<String>,
}

/// Resolves any `@`-mention into a real, secret-redacted, `.dcaiignore`-enforced, explicitly
/// bounded [`ContextItem`].
pub async fn resolve_mention(
    workspace_root: Option<&Path>,
    index_db_path: Option<&Path>,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
) -> DcResult<ContextItem> {
    let kind = req.kind.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Mention request requires a valid 'kind'",
        )
    })?;
    let max_bytes = req
        .max_bytes
        .unwrap_or(DEFAULT_MAX_MENTION_BYTES)
        .clamp(1024, MAX_MENTION_BYTES_CAP);
    let ignore = workspace_root
        .filter(|ws| ws.is_dir())
        .and_then(|ws| AiIgnoreRules::load_from_workspace(ws).ok())
        .unwrap_or_default();

    match kind {
        MentionKind::File => resolve_file_mention(workspace_root, &ignore, req, host, max_bytes),
        MentionKind::Folder => resolve_folder_mention(workspace_root, &ignore, req, max_bytes),
        MentionKind::Symbol => {
            resolve_symbol_mention(workspace_root, index_db_path, &ignore, req, host, max_bytes)
        }
        MentionKind::Selection => {
            resolve_selection_mention(workspace_root, &ignore, req, host, max_bytes)
        }
        MentionKind::OpenTabs => {
            resolve_open_tabs_mention(workspace_root, &ignore, host, max_bytes)
        }
        MentionKind::GitDiff => resolve_git_diff_mention(workspace_root, &ignore, req, max_bytes),
        MentionKind::Commit => resolve_commit_mention(workspace_root, &ignore, req, max_bytes),
        MentionKind::Problems => {
            resolve_problems_mention(workspace_root, &ignore, req, host, max_bytes)
        }
        MentionKind::Terminal => resolve_terminal_mention(req, host, max_bytes),
        MentionKind::TestFailures => {
            resolve_test_failures_mention(workspace_root, &ignore, host, max_bytes)
        }
        MentionKind::Url => resolve_url_mention(req, max_bytes).await,
        MentionKind::Image => resolve_image_mention(workspace_root, &ignore, req),
        MentionKind::McpResource => {
            resolve_mcp_mention(workspace_root, &ignore, req, host, max_bytes)
        }
    }
}

/// Builds fuzzy-filtered picker candidates for `@file`, `@folder`, `@symbol`, `@open-tabs`, etc.
pub fn list_mention_candidates(
    workspace_root: Option<&Path>,
    index_db_path: Option<&Path>,
    kind: MentionKind,
    query: &str,
    open_tabs: &[OpenTabSnapshot],
    trusted: bool,
    limit: usize,
) -> DcResult<Vec<MentionCandidate>> {
    let cap = limit.clamp(1, 50);
    let q_lower = query.trim().to_ascii_lowercase();
    let ignore = workspace_root
        .filter(|ws| ws.is_dir())
        .and_then(|ws| AiIgnoreRules::load_from_workspace(ws).ok())
        .unwrap_or_default();

    match kind {
        MentionKind::File => {
            let Some(ws) = workspace_root.filter(|p| p.is_dir()) else {
                return Ok(Vec::new());
            };
            let mut candidates = Vec::new();
            if let Some(db) = index_db_path
                && db.is_file()
                && let Ok(store) = WorkspaceIndexStore::open(db)
                && let Ok(files) = if q_lower.is_empty() {
                    store.list_files()
                } else {
                    store.search_files(query, cap * 2)
                }
            {
                for f in files {
                    if ignore.is_ignored(&f.rel_path) {
                        continue;
                    }
                    candidates.push(MentionCandidate {
                        kind: MentionKind::File,
                        label: f
                            .rel_path
                            .rsplit('/')
                            .next()
                            .unwrap_or(&f.rel_path)
                            .to_string(),
                        detail: f.rel_path.clone(),
                        target: f.rel_path,
                    });
                    if candidates.len() >= cap {
                        break;
                    }
                }
            }
            if candidates.is_empty() {
                for rel in walk_workspace_rel_entries(ws, &ignore, false, 600) {
                    if !q_lower.is_empty() && !fuzzy_matches(&rel, &q_lower) {
                        continue;
                    }
                    candidates.push(MentionCandidate {
                        kind: MentionKind::File,
                        label: rel.rsplit('/').next().unwrap_or(&rel).to_string(),
                        detail: rel.clone(),
                        target: rel,
                    });
                    if candidates.len() >= cap {
                        break;
                    }
                }
            }
            Ok(candidates)
        }
        MentionKind::Folder => {
            let Some(ws) = workspace_root.filter(|p| p.is_dir()) else {
                return Ok(Vec::new());
            };
            let mut candidates = Vec::new();
            for rel in walk_workspace_rel_entries(ws, &ignore, true, 400) {
                if !q_lower.is_empty() && !fuzzy_matches(&rel, &q_lower) {
                    continue;
                }
                candidates.push(MentionCandidate {
                    kind: MentionKind::Folder,
                    label: format!("{rel}/"),
                    detail: "Workspace folder".to_string(),
                    target: rel,
                });
                if candidates.len() >= cap {
                    break;
                }
            }
            Ok(candidates)
        }
        MentionKind::Symbol => {
            let mut candidates = Vec::new();
            if let Some(db) = index_db_path
                && db.is_file()
                && let Ok(store) = WorkspaceIndexStore::open(db)
            {
                let effective_q = if query.trim().is_empty() { "a" } else { query };
                if let Ok(hits) = store.search_symbols(effective_q, cap * 2) {
                    for sym in hits {
                        if ignore.is_ignored(&sym.rel_path) {
                            continue;
                        }
                        candidates.push(MentionCandidate {
                            kind: MentionKind::Symbol,
                            target: format!("{}::{}::{}", sym.rel_path, sym.name, sym.line),
                            label: sym.name,
                            detail: format!("{} ({}:{})", sym.kind, sym.rel_path, sym.line),
                        });
                        if candidates.len() >= cap {
                            break;
                        }
                    }
                }
            }
            Ok(candidates)
        }
        MentionKind::OpenTabs => Ok(open_tabs
            .iter()
            .filter(|t| {
                let rel = to_workspace_rel(workspace_root, &t.path);
                !ignore.is_ignored(&rel)
                    && (q_lower.is_empty()
                        || fuzzy_matches(&t.title, &q_lower)
                        || fuzzy_matches(&rel, &q_lower))
            })
            .take(cap)
            .map(|t| MentionCandidate {
                kind: MentionKind::File,
                target: to_workspace_rel(workspace_root, &t.path),
                label: t.title.clone(),
                detail: if t.dirty {
                    format!("{} (unsaved)", to_workspace_rel(workspace_root, &t.path))
                } else {
                    to_workspace_rel(workspace_root, &t.path)
                },
            })
            .collect()),
        MentionKind::GitDiff => {
            let mut out = vec![
                MentionCandidate {
                    kind: MentionKind::GitDiff,
                    target: "workingTree".to_string(),
                    label: "@git-diff (working tree)".to_string(),
                    detail: "Unstaged working tree changes".to_string(),
                },
                MentionCandidate {
                    kind: MentionKind::GitDiff,
                    target: "staged".to_string(),
                    label: "@git-diff (staged)".to_string(),
                    detail: "Staged index changes".to_string(),
                },
            ];
            if trusted && let Some(ws) = workspace_root.filter(|p| p.is_dir()) {
                let repo = GitRepo::new(ws);
                if let Ok(branches) = repo.list_branches_and_tags() {
                    for br in branches
                        .into_iter()
                        .filter(|b| b.kind != dc_git::BranchKind::Tag)
                        .take(cap.saturating_sub(2))
                    {
                        let target = format!("branch:{}", br.name);
                        if !q_lower.is_empty() && !fuzzy_matches(&br.name, &q_lower) {
                            continue;
                        }
                        out.push(MentionCandidate {
                            kind: MentionKind::GitDiff,
                            target,
                            label: format!("@git-diff (vs {})", br.name),
                            detail: format!("Diff against branch '{}'", br.name),
                        });
                    }
                }
            }
            Ok(out)
        }
        MentionKind::Commit => {
            if !trusted {
                return Ok(Vec::new());
            }
            let Some(ws) = workspace_root.filter(|p| p.is_dir()) else {
                return Ok(Vec::new());
            };
            let repo = GitRepo::new(ws);
            let commits = repo
                .log_commits(&dc_git::CommitFilter {
                    limit: Some(cap),
                    ..Default::default()
                })
                .unwrap_or_default();
            Ok(commits
                .into_iter()
                .filter(|c| {
                    q_lower.is_empty()
                        || fuzzy_matches(&c.commit.short_hash, &q_lower)
                        || fuzzy_matches(&c.commit.subject, &q_lower)
                })
                .map(|c| MentionCandidate {
                    kind: MentionKind::Commit,
                    target: c.commit.hash,
                    label: format!("@commit:{}", c.commit.short_hash),
                    detail: format!("{} - {}", c.commit.author, c.commit.subject),
                })
                .collect())
        }
        _ => Ok(Vec::new()),
    }
}

fn resolve_file_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let raw_target = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@file requires a file path"))?;

    let confined = resolve_confined_path(ws, Path::new(raw_target))?;
    let rel = to_workspace_rel(Some(ws), &confined.to_string_lossy());
    if ignore.is_ignored(&rel) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("File '{rel}' is excluded by .dcaiignore/.aiignore and cannot be attached."),
            &confined,
        ));
    }

    // Prefer live (potentially unsaved) editor buffer when open; otherwise read from disk.
    let (raw_text, from_buffer) = if let Some(tab) = host
        .open_tabs
        .iter()
        .find(|t| to_workspace_rel(Some(ws), &t.path) == rel)
    {
        (tab.content.clone(), true)
    } else {
        if !confined.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                format!("File not found: {rel}"),
                &confined,
            ));
        }
        let bytes = fs::read(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        if bytes.iter().take(2048).any(|&b| b == 0) {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Cannot attach binary file '{rel}' as text; use @image for images."),
                &confined,
            ));
        }
        let text = String::from_utf8(bytes).map_err(|_| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("File '{rel}' is not valid UTF-8 text"),
                &confined,
            )
        })?;
        (text, false)
    };

    let file_name = rel.rsplit('/').next().unwrap_or(&rel);
    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@file:{file_name}"));
    let header = if from_buffer {
        format!("// File: {rel} (live editor buffer)\n")
    } else {
        format!("// File: {rel}\n")
    };
    let payload = format!("{header}{raw_text}");
    Ok(build_sanitized_text_item(
        next_mention_id("file"),
        ContextItemKind::OpenFile,
        label,
        Some(rel),
        &payload,
        max_bytes,
    ))
}

fn resolve_folder_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let raw_target = req.target.as_deref().map(str::trim).unwrap_or(".");
    let confined = if raw_target.is_empty() || raw_target == "." {
        ws.to_path_buf()
    } else {
        resolve_confined_path(ws, Path::new(raw_target))?
    };
    if !confined.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!("Folder does not exist: {raw_target}"),
            &confined,
        ));
    }
    let rel_dir = to_workspace_rel(Some(ws), &confined.to_string_lossy());
    if !rel_dir.is_empty() && ignore.is_ignored(&rel_dir) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("Folder '{rel_dir}' is excluded by .dcaiignore/.aiignore."),
            &confined,
        ));
    }

    let mut listed = Vec::new();
    let mut ignored_count = 0usize;
    let mut stack = vec![confined.clone()];
    while let Some(dir) = stack.pop() {
        if listed.len() >= 200 {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        let mut subdirs = Vec::new();
        for child in children {
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = to_workspace_rel(Some(ws), &child.to_string_lossy());
            if ignore.is_ignored(&rel) {
                ignored_count += 1;
                continue;
            }
            if meta.is_dir() {
                subdirs.push(child);
            } else if meta.is_file() {
                listed.push((rel, child, meta.len()));
                if listed.len() >= 200 {
                    break;
                }
            }
        }
        for sub in subdirs.into_iter().rev() {
            stack.push(sub);
        }
    }

    let display_dir = if rel_dir.is_empty() { "." } else { &rel_dir };
    let mut out = format!(
        "Folder: {display_dir}\nFiles ({}, {} excluded by .dcaiignore):\n",
        listed.len(),
        ignored_count
    );
    for (rel, _, size) in &listed {
        out.push_str(&format!("- {rel} ({size} B)\n"));
    }
    // Include bounded snippets of the first few small text files for real folder context.
    let mut previewed = 0usize;
    for (rel, abs, size) in &listed {
        if previewed >= 8 || out.len() >= max_bytes {
            break;
        }
        if *size > 64 * 1024 {
            continue;
        }
        if let Ok(bytes) = fs::read(abs)
            && !bytes.iter().take(1024).any(|&b| b == 0)
            && let Ok(text) = String::from_utf8(bytes)
        {
            let head: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
            out.push_str(&format!("\n--- {rel} ---\n{head}\n"));
            previewed += 1;
        }
    }

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@folder:{display_dir}"));
    Ok(build_sanitized_text_item(
        next_mention_id("folder"),
        ContextItemKind::Folder,
        label,
        Some(display_dir.to_string()),
        &out,
        max_bytes,
    ))
}

fn resolve_symbol_mention(
    workspace_root: Option<&Path>,
    index_db_path: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let raw = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@symbol requires a symbol name"))?;

    // Accept either `rel_path::symbol_name::line` (from picker) or plain symbol name query.
    let (rel_path, sym_name, line_no) = if raw.contains("::") {
        let parts: Vec<&str> = raw.split("::").collect();
        let p = parts.first().copied().unwrap_or("");
        let n = parts.get(1).copied().unwrap_or(raw);
        let l = parts
            .get(2)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        (p.to_string(), n.to_string(), l)
    } else if let Some(db) = index_db_path
        && db.is_file()
    {
        let store = WorkspaceIndexStore::open(db)?;
        let hits = store.search_symbols(raw, 20)?;
        let hit = hits
            .into_iter()
            .find(|h| !ignore.is_ignored(&h.rel_path))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("No non-ignored symbol matching '{raw}' found in workspace index"),
                )
            })?;
        (hit.rel_path, hit.name, hit.line)
    } else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("Workspace index not initialized; cannot resolve symbol '{raw}'"),
        ));
    };

    if ignore.is_ignored(&rel_path) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Symbol '{sym_name}' resides in .dcaiignore-excluded file '{rel_path}'"),
        ));
    }

    let confined = resolve_confined_relative_path(ws, Path::new(&rel_path))?;
    let source = if let Some(tab) = host
        .open_tabs
        .iter()
        .find(|t| to_workspace_rel(Some(ws), &t.path) == rel_path)
    {
        tab.content.clone()
    } else {
        fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?
    };

    let lines: Vec<&str> = source.lines().collect();
    let start_idx = (line_no as usize).saturating_sub(3);
    let end_idx = ((line_no as usize) + 60).min(lines.len());
    let slice = if start_idx < end_idx {
        lines[start_idx..end_idx]
            .iter()
            .enumerate()
            .map(|(off, l)| format!("{:>4} | {l}", start_idx + off + 1))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };

    let payload = format!("// Symbol: {sym_name} ({rel_path}:{line_no})\n{slice}");
    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@symbol:{sym_name}"));
    Ok(build_sanitized_text_item(
        next_mention_id("symbol"),
        ContextItemKind::Symbol,
        label,
        Some(format!("{rel_path}:{line_no}")),
        &payload,
        max_bytes,
    ))
}

fn resolve_selection_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let (sel_path, range_label, text) = if let Some(sel) = &host.active_selection
        && !sel.text.trim().is_empty()
    {
        let rel = sel
            .path
            .as_deref()
            .map(|p| to_workspace_rel(workspace_root, p));
        (
            rel,
            format!("L{}-L{}", sel.start_line, sel.end_line),
            sel.text.clone(),
        )
    } else if let Some(inline) = req
        .inline_payload
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let rel = req
            .target
            .as_deref()
            .map(|p| to_workspace_rel(workspace_root, p));
        (rel, "selection".to_string(), inline.to_string())
    } else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No active editor selection found to attach for @selection",
        ));
    };

    if let Some(ref rel) = sel_path
        && ignore.is_ignored(rel)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Selection is in .dcaiignore-excluded file '{rel}'"),
        ));
    }

    let label = req.label.clone().unwrap_or_else(|| {
        match sel_path.as_deref().and_then(|p| p.rsplit('/').next()) {
            Some(fname) => format!("@selection:{fname}:{range_label}"),
            None => format!("@selection:{range_label}"),
        }
    });
    let header = match &sel_path {
        Some(p) => format!("// Selection in {p} ({range_label})\n"),
        None => format!("// Active Selection ({range_label})\n"),
    };
    Ok(build_sanitized_text_item(
        next_mention_id("selection"),
        ContextItemKind::Selection,
        label,
        sel_path,
        &format!("{header}{text}"),
        max_bytes,
    ))
}

fn resolve_open_tabs_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    if host.open_tabs.is_empty() {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "No open editor tabs available to attach for @open-tabs",
        ));
    }
    let mut parts = Vec::new();
    let mut ignored_count = 0usize;
    for tab in &host.open_tabs {
        let rel = to_workspace_rel(workspace_root, &tab.path);
        if ignore.is_ignored(&rel) {
            ignored_count += 1;
            continue;
        }
        let dirty_tag = if tab.dirty { " [unsaved]" } else { "" };
        parts.push(format!("=== {rel}{dirty_tag} ===\n{}", tab.content));
    }
    if parts.is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("All open tabs ({ignored_count}) are excluded by .dcaiignore/.aiignore."),
        ));
    }
    let header = if ignored_count > 0 {
        format!(
            "Open Tabs ({} included, {} excluded by .dcaiignore):\n\n",
            parts.len(),
            ignored_count
        )
    } else {
        format!("Open Tabs ({}):\n\n", parts.len())
    };
    let payload = format!("{header}{}", parts.join("\n\n"));
    Ok(build_sanitized_text_item(
        next_mention_id("open-tabs"),
        ContextItemKind::OpenTabs,
        format!("@open-tabs ({})", parts.len()),
        None,
        &payload,
        max_bytes,
    ))
}

fn resolve_git_diff_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let repo = GitRepo::new(ws);
    let mode = req
        .target
        .as_deref()
        .map(str::trim)
        .unwrap_or("workingTree");

    let (raw_diff, label) = if mode.eq_ignore_ascii_case("staged") {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(ws)
            .args(["diff", "--cached", "--no-ext-diff", "--no-color"])
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|err| DcError::from_io(err, ws))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("git diff --cached failed: {stderr}"),
            ));
        }
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            "@git-diff (staged)".to_string(),
        )
    } else if let Some(branch) = mode
        .strip_prefix("branch:")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if branch.starts_with('-') {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Invalid branch name for @git-diff",
            ));
        }
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(ws)
            .args([
                "diff",
                "--no-ext-diff",
                "--no-color",
                &format!("{branch}...HEAD"),
            ])
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|err| DcError::from_io(err, ws))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("git diff against '{branch}' failed: {stderr}"),
            ));
        }
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            format!("@git-diff (vs {branch})"),
        )
    } else {
        let diff = repo.create_patch(None)?;
        (diff, "@git-diff (working tree)".to_string())
    };

    let (filtered_diff, skipped_files) = filter_unified_diff_by_ignore(&raw_diff, ignore);
    let body = if filtered_diff.trim().is_empty() {
        if skipped_files > 0 {
            format!(
                "No attachable git diff hunks ({skipped_files} modified file(s) excluded by .dcaiignore/.aiignore)."
            )
        } else {
            "Working tree has no diff changes.".to_string()
        }
    } else if skipped_files > 0 {
        format!(
            "# Note: {skipped_files} file diff section(s) omitted due to .dcaiignore/.aiignore\n{filtered_diff}"
        )
    } else {
        filtered_diff
    };

    Ok(build_sanitized_text_item(
        next_mention_id("git-diff"),
        ContextItemKind::GitDiff,
        req.label.clone().unwrap_or(label),
        Some(ws.to_string_lossy().into_owned()),
        &body,
        max_bytes,
    ))
}

fn resolve_commit_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let repo = GitRepo::new(ws);
    let raw_hash = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HEAD");
    if raw_hash.starts_with('-') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Invalid commit reference for @commit",
        ));
    }
    let detail = repo.commit_detail(raw_hash)?;
    let raw_patch = repo
        .create_patch(Some(&detail.commit.hash))
        .unwrap_or_default();
    let (filtered_patch, skipped_files) = filter_unified_diff_by_ignore(&raw_patch, ignore);
    let allowed_files: Vec<String> = detail
        .changed_files
        .iter()
        .filter(|f| !ignore.is_ignored(&f.path))
        .map(|f| {
            format!(
                "  {:?} {} (+{} -{})",
                f.status, f.path, f.additions, f.deletions
            )
        })
        .collect();

    let mut payload = format!(
        "Commit: {} ({})\nAuthor: {} <{}>\nDate: {}\nSubject: {}\n",
        detail.commit.hash,
        detail.commit.short_hash,
        detail.commit.author,
        detail.author_email,
        detail.commit.timestamp,
        detail.commit.subject
    );
    if !detail.body.trim().is_empty() {
        payload.push_str(&format!("\n{}\n", detail.body.trim()));
    }
    if !allowed_files.is_empty() {
        payload.push_str("\nChanged files:\n");
        payload.push_str(&allowed_files.join("\n"));
        payload.push('\n');
    }
    if skipped_files > 0 {
        payload.push_str(&format!(
            "\n# Note: {skipped_files} file diff section(s) omitted due to .dcaiignore/.aiignore\n"
        ));
    }
    if !filtered_patch.trim().is_empty() {
        payload.push_str("\nDiff:\n");
        payload.push_str(&filtered_patch);
    }

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@commit:{}", detail.commit.short_hash));
    Ok(build_sanitized_text_item(
        next_mention_id("commit"),
        ContextItemKind::Commit,
        label,
        Some(detail.commit.hash),
        &payload,
        max_bytes,
    ))
}

fn resolve_problems_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let filter_path = req
        .target
        .as_deref()
        .map(|p| to_workspace_rel(workspace_root, p))
        .filter(|s| !s.is_empty());

    let mut lines = Vec::new();
    let mut ignored_count = 0usize;
    for prob in &host.problems {
        let rel = to_workspace_rel(workspace_root, &prob.path);
        if ignore.is_ignored(&rel) {
            ignored_count += 1;
            continue;
        }
        if let Some(ref fp) = filter_path
            && rel != *fp
        {
            continue;
        }
        let src = prob.source.as_deref().unwrap_or("lsp");
        lines.push(format!(
            "[{}] {}:{}:{} ({src}): {}",
            prob.severity, rel, prob.line, prob.column, prob.message
        ));
    }

    let payload = if lines.is_empty() {
        if ignored_count > 0 {
            format!("No attachable diagnostics ({ignored_count} skipped by .dcaiignore).")
        } else {
            "No active LSP diagnostics / problems reported.".to_string()
        }
    } else {
        format!(
            "Workspace Problems ({}):\n{}",
            lines.len(),
            lines.join("\n")
        )
    };

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@problems ({})", lines.len()));
    Ok(build_sanitized_text_item(
        next_mention_id("problems"),
        ContextItemKind::Diagnostics,
        label,
        filter_path,
        &payload,
        max_bytes,
    ))
}

fn resolve_terminal_mention(
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let payload = if let Some(term) = &host.terminal_output
        && !term.lines.is_empty()
    {
        let cwd_line = term
            .cwd
            .as_deref()
            .map(|c| format!("Working directory: {c}\n"))
            .unwrap_or_default();
        format!(
            "Terminal Session: {}\n{cwd_line}Recent output:\n{}",
            term.session_id,
            term.lines.join("\n")
        )
    } else if let Some(inline) = req
        .inline_payload
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        inline.to_string()
    } else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "No recent terminal output available for @terminal",
        ));
    };

    let label = req.label.clone().unwrap_or_else(|| "@terminal".to_string());
    Ok(build_sanitized_text_item(
        next_mention_id("terminal"),
        ContextItemKind::TerminalError,
        label,
        host.terminal_output.as_ref().and_then(|t| t.cwd.clone()),
        &payload,
        max_bytes,
    ))
}

fn resolve_test_failures_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let mut blocks = Vec::new();
    for f in &host.test_failures {
        if let Some(ref fp) = f.file_path {
            let rel = to_workspace_rel(workspace_root, fp);
            if ignore.is_ignored(&rel) {
                continue;
            }
        }
        let loc = match (&f.file_path, f.line) {
            (Some(fp), Some(l)) => format!(" ({}:{l})", to_workspace_rel(workspace_root, fp)),
            (Some(fp), None) => format!(" ({})", to_workspace_rel(workspace_root, fp)),
            _ => String::new(),
        };
        let mut entry = format!("FAIL {} :: {}{loc}\n  {}", f.suite, f.test_name, f.message);
        if let Some(stack) = f.stack.as_deref().filter(|s| !s.trim().is_empty()) {
            entry.push_str(&format!("\n  Stack:\n{stack}"));
        }
        blocks.push(entry);
    }

    let payload = if blocks.is_empty() {
        "No recent test failures recorded.".to_string()
    } else {
        format!(
            "Failed Tests ({}):\n\n{}",
            blocks.len(),
            blocks.join("\n\n")
        )
    };

    Ok(build_sanitized_text_item(
        next_mention_id("test-failures"),
        ContextItemKind::TestFailures,
        format!("@test-failures ({})", blocks.len()),
        None,
        &payload,
        max_bytes,
    ))
}

/// Validates a URL for `@url`: HTTPS-only, no userinfo, no loopback/private/link-local/CGNAT IPs.
pub async fn validate_safe_https_url(
    raw_url: &str,
) -> DcResult<(reqwest::Url, Vec<std::net::SocketAddr>)> {
    let parsed = reqwest::Url::parse(raw_url.trim()).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid URL for @url mention: {err}"),
        )
    })?;
    if parsed.scheme() != "https" {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "@url only permits https:// URLs (rejected scheme '{}://')",
                parsed.scheme()
            ),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "@url rejects URLs containing embedded credentials",
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@url requires a valid hostname"))?;
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".local")
        || host_lower.ends_with(".internal")
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("@url blocked local/internal host '{host}' (SSRF protection)"),
        ));
    }

    // If host is an IP literal, validate immediately.
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>()
        && !is_public_routable_ip(ip)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("@url blocked non-public IP address '{ip}' (SSRF protection)"),
        ));
    }

    let port = parsed.port_or_known_default().unwrap_or(443);
    let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("DNS resolution failed for '{host}': {err}"),
            )
        })?
        .collect();
    if resolved.is_empty() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("DNS returned no addresses for '{host}'"),
        ));
    }
    for addr in &resolved {
        if !is_public_routable_ip(addr.ip()) {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "@url blocked '{host}' because it resolved to non-public IP {} (SSRF protection)",
                    addr.ip()
                ),
            ));
        }
    }

    Ok((parsed, resolved))
}

/// Returns `true` ONLY for globally routable unicast IPv4/IPv6 addresses.
pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            is_public_ipv6(v6)
        }
    }
}

fn is_public_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    let is_cgnat = a == 100 && (64..=127).contains(&b);
    let is_benchmark = a == 198 && (b == 18 || b == 19);
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        || is_cgnat
        || is_benchmark
        || a >= 240)
}

fn is_public_ipv6(v6: Ipv6Addr) -> bool {
    let segs = v6.segments();
    let is_ula = (segs[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
    let is_site_local = (segs[0] & 0xffc0) == 0xfec0;
    let is_nat64 = segs[0] == 0x0064 && segs[1] == 0xff9b;
    let is_ipv4_compat = segs[0..6] == [0, 0, 0, 0, 0, 0];
    let is_documentation = segs[0] == 0x2001 && segs[1] == 0x0db8;
    let is_discard = segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0;
    !(v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || is_ula
        || is_link_local
        || is_site_local
        || is_nat64
        || is_ipv4_compat
        || is_documentation
        || is_discard)
}

async fn resolve_url_mention(
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let initial_url = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@url requires an https:// URL"))?;

    let mut current_url = initial_url.to_string();
    let mut final_response = None;
    let mut final_parsed_url = None;

    for hop in 0..=MAX_URL_REDIRECT_HOPS {
        let (parsed, resolved_addrs) = validate_safe_https_url(&current_url).await?;
        let host = parsed.host_str().unwrap_or("").to_string();

        // Pin DNS resolution to the exact validated public IPs to prevent DNS rebinding!
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .resolve_to_addrs(&host, &resolved_addrs)
            .user_agent("DevCommander-ContextEngine/1.0")
            .build()
            .map_err(|err| {
                DcError::new(DcErrorCode::IoError, format!("HTTP client error: {err}"))
            })?;

        let resp = client.get(parsed.clone()).send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to fetch @url '{current_url}': {err}"),
            )
        })?;

        if resp.status().is_redirection() {
            if hop == MAX_URL_REDIRECT_HOPS {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("@url exceeded maximum redirect limit ({MAX_URL_REDIRECT_HOPS})"),
                ));
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::IoError,
                        "@url redirect missing Location header",
                    )
                })?;
            let next = parsed.join(loc).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid redirect URL: {err}"),
                )
            })?;
            current_url = next.to_string();
            continue;
        }

        if !resp.status().is_success() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("@url '{current_url}' returned HTTP {}", resp.status()),
            ));
        }

        final_parsed_url = Some(parsed);
        final_response = Some(resp);
        break;
    }

    let mut resp = final_response
        .ok_or_else(|| DcError::new(DcErrorCode::IoError, "No response received for @url"))?;
    let final_url = final_parsed_url
        .map(|u| u.to_string())
        .unwrap_or(current_url);

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/plain")
        .to_ascii_lowercase();

    // Stream response chunk-by-chunk up to MAX_URL_FETCH_BYTES before decoding.
    let mut downloaded: Vec<u8> = Vec::new();
    let mut download_capped = false;
    while let Some(chunk) = resp.chunk().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Error reading @url body: {err}"),
        )
    })? {
        let remaining = MAX_URL_FETCH_BYTES.saturating_sub(downloaded.len());
        if chunk.len() > remaining {
            downloaded.extend_from_slice(&chunk[..remaining]);
            download_capped = true;
            break;
        }
        downloaded.extend_from_slice(&chunk);
    }

    let raw_text = String::from_utf8_lossy(&downloaded).into_owned();
    let extracted = if content_type.contains("text/html") {
        strip_html_to_text(&raw_text)
    } else {
        raw_text
    };
    let mut payload = format!("URL: {final_url}\nContent-Type: {content_type}\n\n{extracted}");
    if download_capped {
        payload.push_str(&format!(
            "\n... [download stream capped at {} KiB]",
            MAX_URL_FETCH_BYTES / 1024
        ));
    }

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@url:{final_url}"));
    let mut item = build_sanitized_text_item(
        next_mention_id("url"),
        ContextItemKind::Url,
        label,
        Some(final_url),
        &payload,
        max_bytes,
    );
    if download_capped && !item.truncated {
        item.truncated = true;
        item.truncation_notice = Some(format!(
            "Response stream capped at {} KiB",
            MAX_URL_FETCH_BYTES / 1024
        ));
    }
    Ok(item)
}

fn resolve_image_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
) -> DcResult<ContextItem> {
    let (raw_bytes, mime, display_path, label) = if let Some(inline) = req
        .inline_payload
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (detected_mime, b64_part) = if let Some(rest) = inline.strip_prefix("data:") {
            let Some((meta, data)) = rest.split_once(";base64,") else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "@image data URL must be base64-encoded",
                ));
            };
            (meta.trim().to_ascii_lowercase(), data.trim())
        } else {
            let m = req
                .mime_type
                .as_deref()
                .unwrap_or("image/png")
                .trim()
                .to_ascii_lowercase();
            (m, inline)
        };
        let bytes = decode_base64_standard(b64_part).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invalid base64 payload for @image",
            )
        })?;
        if bytes.len() > MAX_IMAGE_ATTACHMENT_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "@image exceeds {} MiB size cap",
                    MAX_IMAGE_ATTACHMENT_BYTES / (1024 * 1024)
                ),
            ));
        }
        let sniffed = sniff_image_mime(&bytes).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported or invalid image format (claimed '{detected_mime}'; allowed: PNG, JPEG, WEBP, GIF)"),
            )
        })?;
        let lbl = req
            .label
            .clone()
            .unwrap_or_else(|| "@image:pasted".to_string());
        (bytes, sniffed, req.target.clone(), lbl)
    } else {
        let ws = require_workspace(workspace_root)?;
        let raw_target = req
            .target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "@image requires a workspace image path or pasted base64 image",
                )
            })?;
        let confined = resolve_confined_path(ws, Path::new(raw_target))?;
        let rel = to_workspace_rel(Some(ws), &confined.to_string_lossy());
        if ignore.is_ignored(&rel) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                format!("Image '{rel}' is excluded by .dcaiignore/.aiignore"),
                &confined,
            ));
        }
        let meta = fs::metadata(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        if meta.len() as usize > MAX_IMAGE_ATTACHMENT_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "Image '{rel}' exceeds {} MiB size cap",
                    MAX_IMAGE_ATTACHMENT_BYTES / (1024 * 1024)
                ),
                &confined,
            ));
        }
        let bytes = fs::read(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        let sniffed = sniff_image_mime(&bytes).ok_or_else(|| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("File '{rel}' is not a valid PNG, JPEG, WEBP, or GIF image"),
                &confined,
            )
        })?;
        let fname = rel.rsplit('/').next().unwrap_or(&rel);
        let lbl = req
            .label
            .clone()
            .unwrap_or_else(|| format!("@image:{fname}"));
        (bytes, sniffed, Some(rel), lbl)
    };

    let b64 = encode_base64_standard(&raw_bytes);
    let desc = format!(
        "[Attached image: {} ({}, {} bytes)]",
        display_path.as_deref().unwrap_or("clipboard"),
        mime,
        raw_bytes.len()
    );
    // Vision models typically charge ~256-1600 tokens per image; estimate proportionally.
    let vision_tokens = ((raw_bytes.len() / 1024).clamp(1, 2048) * 2).clamp(256, 1600);

    Ok(ContextItem {
        id: next_mention_id("image"),
        kind: ContextItemKind::Image,
        label,
        path: display_path,
        content: desc,
        byte_len: raw_bytes.len(),
        token_estimate: vision_tokens,
        truncated: false,
        original_bytes: None,
        truncation_notice: None,
        redacted_secrets: 0,
        mime_type: Some(mime.to_string()),
        image_base64: Some(b64),
        included: true,
    })
}

fn resolve_mcp_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let (server_id, uri, text) = host.mcp_resource_content.as_ref().ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            "MCP resource content was not resolved; ensure the target MCP server is running",
        )
    })?;
    if let Some(ws) = workspace_root
        && uri.starts_with("file://")
        && let Ok(parsed) = reqwest::Url::parse(uri)
        && let Ok(file_path) = parsed.to_file_path()
    {
        let ws_canon = dc_core::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());
        let file_canon = dc_core::canonicalize(&file_path).unwrap_or(file_path);
        if let Ok(rel) = file_canon.strip_prefix(&ws_canon) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ignore.is_ignored(&rel_str) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("MCP resource '{uri}' points to ignored path '{rel_str}'"),
                ));
            }
        }
    }
    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@mcp:{server_id}:{uri}"));
    let payload = format!("MCP Resource: {server_id} / {uri}\n\n{text}");
    Ok(build_sanitized_text_item(
        next_mention_id("mcp"),
        ContextItemKind::McpResource,
        label,
        Some(uri.clone()),
        &payload,
        max_bytes,
    ))
}

/// Applies secret redaction AND explicit, non-silent UTF-8 truncation with token estimation.
pub fn build_sanitized_text_item(
    id: String,
    kind: ContextItemKind,
    label: String,
    path: Option<String>,
    raw_content: &str,
    max_bytes: usize,
) -> ContextItem {
    let (redacted, redacted_secrets) = redact_agent_secrets(raw_content);
    let orig_bytes = redacted.len();

    let (final_content, truncated, original_bytes, truncation_notice) = if orig_bytes > max_bytes {
        let mut cut = max_bytes;
        while cut > 0 && !redacted.is_char_boundary(cut) {
            cut -= 1;
        }
        let orig_toks = estimate_context_tokens(&redacted);
        let kept = &redacted[..cut];
        let kept_toks = estimate_context_tokens(kept);
        let notice = format!(
            "Truncated from {} bytes (~{} tokens) to {} bytes (~{} tokens)",
            orig_bytes, orig_toks, cut, kept_toks
        );
        let content_with_notice = format!("{kept}\n\n... [{notice}]");
        (content_with_notice, true, Some(orig_bytes), Some(notice))
    } else {
        (redacted, false, None, None)
    };

    let byte_len = final_content.len();
    let token_estimate = estimate_context_tokens(&final_content);

    ContextItem {
        id,
        kind,
        label,
        path,
        content: final_content,
        byte_len,
        token_estimate,
        truncated,
        original_bytes,
        truncation_notice,
        redacted_secrets,
        mime_type: None,
        image_base64: None,
        included: true,
    }
}

/// Removes any unified diff `diff --git a/... b/...` section whose file path matches `.dcaiignore`.
pub fn filter_unified_diff_by_ignore(diff: &str, ignore: &AiIgnoreRules) -> (String, usize) {
    if diff.is_empty() {
        return (String::new(), 0);
    }
    let mut kept = String::new();
    let mut current_section = String::new();
    let mut current_ignored = false;
    let mut skipped_files = 0usize;

    let flush = |section: &mut String, ignored: bool, kept: &mut String, skipped: &mut usize| {
        if section.is_empty() {
            return;
        }
        if ignored {
            *skipped += 1;
        } else {
            kept.push_str(section);
        }
        section.clear();
    };

    for line in diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush(
                &mut current_section,
                current_ignored,
                &mut kept,
                &mut skipped_files,
            );
            let mut paths = Vec::new();
            if let Some((a_part, b_part)) = rest.trim().split_once(" b/") {
                paths.push(a_part.trim_start_matches("a/").trim_matches('"'));
                paths.push(b_part.trim_matches('"'));
            }
            current_ignored = paths.iter().any(|p| ignore.is_ignored(p));
        }
        current_section.push_str(line);
    }
    flush(
        &mut current_section,
        current_ignored,
        &mut kept,
        &mut skipped_files,
    );
    (kept, skipped_files)
}

fn require_workspace(workspace_root: Option<&Path>) -> DcResult<&Path> {
    let ws = workspace_root.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidPath,
            "An open workspace is required to resolve this @-mention",
        )
    })?;
    if !ws.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            ws,
        ));
    }
    Ok(ws)
}

fn to_workspace_rel(workspace_root: Option<&Path>, raw: &str) -> String {
    let p = Path::new(raw);
    if let Some(ws) = workspace_root {
        if let Ok(stripped) = p.strip_prefix(ws) {
            return stripped.to_string_lossy().replace('\\', "/");
        }
        if let (Ok(cws), Ok(cp)) = (dc_core::canonicalize(ws), dc_core::canonicalize(p))
            && let Ok(stripped) = cp.strip_prefix(&cws)
        {
            return stripped.to_string_lossy().replace('\\', "/");
        }
    }
    raw.replace('\\', "/").trim_start_matches("./").to_string()
}

fn walk_workspace_rel_entries(
    ws: &Path,
    ignore: &AiIgnoreRules,
    dirs_only: bool,
    limit: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![ws.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if out.len() >= limit {
                break;
            }
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = to_workspace_rel(Some(ws), &child.to_string_lossy());
            if ignore.is_ignored(&rel) {
                continue;
            }
            if meta.is_dir() {
                if dirs_only {
                    out.push(rel);
                }
                stack.push(child);
            } else if !dirs_only && meta.is_file() {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

fn fuzzy_matches(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.to_ascii_lowercase();
    if h.contains(needle_lower) {
        return true;
    }
    let mut chars = h.chars();
    for nc in needle_lower.chars() {
        if !chars.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

fn strip_html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut in_script_or_style = false;
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !in_tag && bytes[i] == b'<' {
            if lower[i..].starts_with("<script") || lower[i..].starts_with("<style") {
                in_script_or_style = true;
            } else if lower[i..].starts_with("</script") || lower[i..].starts_with("</style") {
                in_script_or_style = false;
            }
            in_tag = true;
            i += 1;
            continue;
        }
        if in_tag {
            if bytes[i] == b'>' {
                in_tag = false;
                if !in_script_or_style && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            i += 1;
            continue;
        }
        if let Some(ch) = html[i..].chars().next() {
            if !in_script_or_style {
                out.push(ch);
            }
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn encode_base64_standard(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_base64_standard(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    for chunk in cleaned.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let pad1 = chunk[2] == b'=';
        let pad2 = chunk[3] == b'=';
        let c = if pad1 { 0 } else { val(chunk[2])? };
        let d = if pad2 { 0 } else { val(chunk[3])? };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !pad1 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !pad2 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use tempfile::TempDir;

    fn init_temp_git_repo() -> TempDir {
        let ws = TempDir::new().expect("ws");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(ws.path().join(".dcaiignore"), "secrets/**\n.env\n").expect("write ignore");
        fs::create_dir_all(ws.path().join("secrets")).expect("mkdir secrets");
        fs::write(
            ws.path().join("secrets/creds.txt"),
            "TOP_SECRET_CREDENTIAL_DO_NOT_LEAK",
        )
        .expect("write secret file");
        fs::write(
            ws.path().join("src/math.ts"),
            "export function addNumbers(a: number, b: number): number {\n  // key=sk-ant-secretvalue12345\n  return a + b;\n}\n",
        )
        .expect("write math.ts");

        let run_git = |args: &[&str]| {
            let st = Command::new("git")
                .current_dir(ws.path())
                .args(args)
                .env("GIT_AUTHOR_NAME", "Tester")
                .env("GIT_AUTHOR_EMAIL", "tester@example.com")
                .env("GIT_COMMITTER_NAME", "Tester")
                .env("GIT_COMMITTER_EMAIL", "tester@example.com")
                .status()
                .expect("git");
            assert!(st.success(), "git {args:?} failed");
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "initial commit"]);

        // Create unstaged change in both allowed and ignored files
        fs::write(
            ws.path().join("src/math.ts"),
            "export function addNumbers(a: number, b: number): number {\n  // key=sk-ant-secretvalue12345\n  return a + b + 1;\n}\n",
        )
        .expect("edit math.ts");
        fs::write(
            ws.path().join("secrets/creds.txt"),
            "MODIFIED_TOP_SECRET_CREDENTIAL",
        )
        .expect("edit secret");
        ws
    }

    #[tokio::test]
    async fn resolves_all_mention_kinds_with_real_content_ignore_redaction_and_truncation() {
        let ws = init_temp_git_repo();
        let cache = TempDir::new().expect("cache");
        let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), ws.path());
        {
            let mut store = WorkspaceIndexStore::open(&db_path).expect("open idx");
            store.index_workspace(ws.path(), None).expect("index");
        }

        // Write a tiny valid 1x1 PNG file for @image
        let png_bytes: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0,
            0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53, 0xDE,
        ];
        fs::write(ws.path().join("src/logo.png"), png_bytes).expect("write png");

        let host = MentionHostSnapshot {
            open_tabs: vec![
                OpenTabSnapshot {
                    path: ws.path().join("src/math.ts").to_string_lossy().into_owned(),
                    title: "math.ts".to_string(),
                    dirty: true,
                    content: "export function addNumbers(a: number, b: number) { return a + b + 2; // sk-proj-secret999 }".to_string(),
                },
                OpenTabSnapshot {
                    path: ws.path().join("secrets/creds.txt").to_string_lossy().into_owned(),
                    title: "creds.txt".to_string(),
                    dirty: false,
                    content: "TOP_SECRET_TAB_CONTENT".to_string(),
                },
            ],
            active_selection: Some(ActiveSelectionSnapshot {
                path: Some("src/math.ts".to_string()),
                start_line: 1,
                end_line: 3,
                text: "return a + b + 2; // Bearer live-secret-token-xyz".to_string(),
            }),
            problems: vec![
                ProblemSnapshot {
                    path: "src/math.ts".to_string(),
                    line: 2,
                    column: 5,
                    severity: "error".to_string(),
                    source: Some("ts".to_string()),
                    message: "Type mismatch with Bearer tok123456".to_string(),
                },
                ProblemSnapshot {
                    path: "secrets/creds.txt".to_string(),
                    line: 1,
                    column: 1,
                    severity: "error".to_string(),
                    source: Some("ts".to_string()),
                    message: "SECRET_DIAGNOSTIC".to_string(),
                },
            ],
            terminal_output: Some(TerminalOutputSnapshot {
                session_id: "term-1".to_string(),
                cwd: Some(ws.path().to_string_lossy().into_owned()),
                lines: vec!["error TS2322: bad type".to_string(), "token=sk-ant-abc123456".to_string()],
            }),
            test_failures: vec![TestFailureSnapshot {
                suite: "math.spec.ts".to_string(),
                test_name: "adds two numbers".to_string(),
                file_path: Some("src/math.ts".to_string()),
                line: Some(3),
                message: "Expected 3 got 5".to_string(),
                stack: Some("at math.spec.ts:3:1".to_string()),
            }],
            mcp_resource_content: Some((
                "docs-mcp".to_string(),
                "docs://guide".to_string(),
                "Official API guide with sk-ant-mcpleak123".to_string(),
            )),
        };

        // 1. @file (real live buffer content + secret redacted)
        let file_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::File),
                target: Some("src/math.ts".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@file");
        assert!(file_item.content.contains("return a + b + 2;"));
        assert!(!file_item.content.contains("sk-proj-secret999"));
        assert!(file_item.token_estimate > 0);

        // 1b. Ignored file MUST be denied!
        let ignored_err = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::File),
                target: Some("secrets/creds.txt".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect_err("ignored file must be blocked");
        assert_eq!(ignored_err.code, DcErrorCode::PermissionDenied);

        // 2. @folder (skips secrets/creds.txt!)
        let folder_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Folder),
                target: Some(".".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@folder");
        assert!(folder_item.content.contains("src/math.ts"));
        assert!(!folder_item.content.contains("TOP_SECRET_CREDENTIAL"));

        // 3. @symbol
        let sym_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Symbol),
                target: Some("addNumbers".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@symbol");
        assert!(sym_item.content.contains("addNumbers"));
        assert!(!sym_item.content.contains("sk-proj-secret999"));

        // 4. @selection
        let sel_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Selection),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@selection");
        assert!(sel_item.content.contains("return a + b + 2;"));
        assert!(!sel_item.content.contains("live-secret-token-xyz"));

        // 5. @open-tabs (skips ignored secret tab!)
        let tabs_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::OpenTabs),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@open-tabs");
        assert!(tabs_item.content.contains("src/math.ts"));
        assert!(!tabs_item.content.contains("TOP_SECRET_TAB_CONTENT"));

        // 6. @git-diff (real unified diff, ignores secrets/creds.txt and redacts secrets)
        let diff_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::GitDiff),
                target: Some("workingTree".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@git-diff");
        assert!(diff_item.content.contains("+  return a + b + 1;"));
        assert!(!diff_item.content.contains("MODIFIED_TOP_SECRET_CREDENTIAL"));
        assert!(!diff_item.content.contains("sk-ant-secretvalue12345"));

        // 7. @commit
        let commit_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Commit),
                target: Some("HEAD".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@commit");
        assert!(commit_item.content.contains("initial commit"));
        assert!(
            !commit_item
                .content
                .contains("TOP_SECRET_CREDENTIAL_DO_NOT_LEAK")
        );

        // 8. @problems
        let prob_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Problems),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@problems");
        assert!(prob_item.content.contains("Type mismatch"));
        assert!(!prob_item.content.contains("SECRET_DIAGNOSTIC"));
        assert!(!prob_item.content.contains("tok123456"));

        // 9. @terminal
        let term_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Terminal),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@terminal");
        assert!(term_item.content.contains("TS2322"));
        assert!(!term_item.content.contains("sk-ant-abc123456"));

        // 10. @test-failures
        let test_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::TestFailures),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@test-failures");
        assert!(test_item.content.contains("Expected 3 got 5"));

        // 11. @image (workspace file & base64 data URL)
        let img_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::Image),
                target: Some("src/logo.png".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@image");
        assert_eq!(img_item.mime_type.as_deref(), Some("image/png"));
        assert!(img_item.image_base64.is_some());

        // 12. @mcp
        let mcp_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::McpResource),
                target: Some("docs-mcp::docs://guide".to_string()),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("@mcp");
        assert!(mcp_item.content.contains("Official API guide"));
        assert!(!mcp_item.content.contains("sk-ant-mcpleak123"));

        // 13. Explicit truncation notice (never silent!)
        let big = "a".repeat(5_000);
        fs::write(ws.path().join("src/big.txt"), &big).expect("write big");
        let trunc_item = resolve_mention(
            Some(ws.path()),
            Some(&db_path),
            &ResolveMentionRequest {
                kind: Some(MentionKind::File),
                target: Some("src/big.txt".to_string()),
                max_bytes: Some(1024),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect("truncated file");
        assert!(trunc_item.truncated);
        assert!(trunc_item.original_bytes.unwrap_or(0) >= 5_000);
        assert!(trunc_item.truncation_notice.is_some());
        assert!(trunc_item.content.contains("Truncated from"));
    }

    #[tokio::test]
    async fn url_mention_blocks_http_loopback_and_private_ips() {
        for blocked in [
            "http://example.com/docs",
            "file:///etc/passwd",
            "https://localhost/secret",
            "https://127.0.0.1/admin",
            "https://10.0.0.1/internal",
            "https://169.254.169.254/latest/meta-data",
            "https://192.168.1.1/router",
            "https://[::1]/loopback",
            "https://user:pass@example.com/auth",
        ] {
            let err = validate_safe_https_url(blocked)
                .await
                .expect_err(&format!("URL must be blocked: {blocked}"));
            assert_eq!(err.code, DcErrorCode::PermissionDenied, "url={blocked}");
        }
        assert!(is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(
            93, 184, 216, 34
        ))));
        assert!(!is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(
            100, 64, 0, 1
        ))));
        // IPv6 NAT64, IPv4-compatible, site-local, documentation, discard must all be blocked
        for blocked_v6 in [
            "64:ff9b::127.0.0.1",
            "::127.0.0.1",
            "fec0::1",
            "2001:db8::1",
            "100::1",
        ] {
            let ip: IpAddr = blocked_v6.parse().expect("parse v6");
            assert!(
                !is_public_routable_ip(ip),
                "expected IPv6 {blocked_v6} to be blocked"
            );
        }
        assert!(is_public_routable_ip(
            "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()
        ));
    }

    #[tokio::test]
    async fn mcp_mention_blocks_file_uri_matched_by_dcaiignore() {
        let ws = TempDir::new().expect("ws");
        fs::create_dir_all(ws.path().join("secrets")).expect("mkdir");
        let secret_file = ws.path().join("secrets/api.key");
        fs::write(&secret_file, "TOP_SECRET_MCP").expect("write");
        fs::write(ws.path().join(".dcaiignore"), "secrets/\n").expect("write ignore");
        let file_uri = reqwest::Url::from_file_path(&secret_file)
            .expect("file url")
            .to_string();

        let host = MentionHostSnapshot {
            mcp_resource_content: Some((
                "srv-1".to_string(),
                file_uri,
                "TOP_SECRET_MCP".to_string(),
            )),
            ..Default::default()
        };
        let err = resolve_mention(
            Some(ws.path()),
            None,
            &ResolveMentionRequest {
                kind: Some(MentionKind::McpResource),
                ..Default::default()
            },
            &host,
        )
        .await
        .expect_err("ignored file:// MCP resource must be blocked");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
}
