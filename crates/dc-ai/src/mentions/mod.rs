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

mod helpers;
mod remote_media;
#[cfg(test)]
mod tests;
mod vcs_ide;
mod workspace;

pub use helpers::{build_sanitized_text_item, filter_unified_diff_by_ignore};
pub use remote_media::{is_public_routable_ip, validate_safe_https_url};

use crate::agent::AiIgnoreRules;
use crate::models::ContextItem;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::GitRepo;
use dc_index::WorkspaceIndexStore;
use helpers::{fuzzy_matches, to_workspace_rel, walk_workspace_rel_entries};
use remote_media::{resolve_image_mention, resolve_mcp_mention, resolve_url_mention};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use vcs_ide::{
    resolve_commit_mention, resolve_git_diff_mention, resolve_problems_mention,
    resolve_terminal_mention, resolve_test_failures_mention,
};
use workspace::{
    resolve_file_mention, resolve_folder_mention, resolve_open_tabs_mention,
    resolve_selection_mention, resolve_symbol_mention,
};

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

pub(super) fn next_mention_id(prefix: &str) -> String {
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
