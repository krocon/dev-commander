//! Transparent Project Memory stored as Markdown files inside `<workspace>/.dc/memory/`.
//!
//! Security & honesty guarantees:
//! - Every read/write/delete is strictly confined inside `<workspace>/.dc/memory/` via
//!   `dc_core::resolve_confined_relative_path` (no path traversal or symlink escape).
//! - `.dcaiignore` / `.aiignore` rules are respected on reads and prompt injection.
//! - Secrets are redacted before saving or injecting into prompts.
//! - Agents NEVER write to `.dc/memory/` silently: they only emit a [`MemoryProposal`]
//!   that the user must explicitly confirm in the UI before [`save_project_memory`] writes to disk.

use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::{ContextItem, ContextItemKind, estimate_context_tokens};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, read_text_preview,
    resolve_confined_relative_path,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Workspace-relative directory holding user-confirmed Markdown project memories.
pub const PROJECT_MEMORY_REL_DIR: &str = ".dc/memory";

const MAX_MEMORY_FILE_BYTES: usize = 32 * 1024;
const MAX_MEMORY_NOTES: usize = 100;

/// Single persisted Markdown note stored under `<workspace>/.dc/memory/<slug>.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMemoryNote {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub rel_path: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// `"user"` or `"agent-confirmed"`.
    pub source: String,
    pub updated_at_ms: u64,
    pub byte_len: usize,
    pub token_estimate: usize,
}

/// Request to create or update a user-confirmed Markdown memory note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SaveProjectMemoryRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub slug: Option<String>,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// `"user"` or `"agent-confirmed"`.
    #[serde(default = "default_user_source")]
    pub source: String,
}

fn default_user_source() -> String {
    "user".to_string()
}

/// Pending memory suggestion emitted by an AI agent — NEVER written to disk until confirmed by user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MemoryProposal {
    pub id: String,
    pub suggested_slug: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub rationale: String,
}

/// Validates an explicit user-supplied slug/id, rejecting path traversal or separator characters.
pub fn validate_memory_slug(raw: &str) -> DcResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Memory slug must not be empty",
        ));
    }
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid memory slug '{trimmed}': path separators and '..' are forbidden"),
        ));
    }
    let clean = sanitize_memory_slug(trimmed);
    if clean != trimmed.to_ascii_lowercase() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid memory slug '{trimmed}': only [a-z0-9-_] are permitted"),
        ));
    }
    Ok(clean)
}

/// Sanitizes an arbitrary title or slug into a safe `[a-z0-9-_]+` filename stem (without `.md`).
pub fn sanitize_memory_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || lower == '_' {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    let trimmed = out.trim_matches(['-', '_']).to_string();
    if trimmed.is_empty() {
        "note".to_string()
    } else {
        trimmed
    }
}

/// Lists all confirmed Markdown notes inside `<workspace>/.dc/memory/`.
pub fn list_project_memories(
    workspace_root: &Path,
    ignore_rules: Option<&AiIgnoreRules>,
) -> DcResult<Vec<ProjectMemoryNote>> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let rel_dir = Path::new(PROJECT_MEMORY_REL_DIR);
    let Ok(dir_abs) = resolve_confined_relative_path(workspace_root, rel_dir) else {
        return Ok(Vec::new());
    };
    if !dir_abs.is_dir() {
        return Ok(Vec::new());
    }

    let Ok(rd) = fs::read_dir(&dir_abs) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    files.sort();

    let mut notes = Vec::new();
    for entry in files {
        if notes.len() >= MAX_MEMORY_NOTES {
            break;
        }
        let Some(fname) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.ends_with(".md") {
            continue;
        }
        let rel_path = format!("{PROJECT_MEMORY_REL_DIR}/{fname}");
        if ignore_rules.is_some_and(|r| r.is_ignored(&rel_path)) {
            continue;
        }
        let Ok(confined) = resolve_confined_relative_path(workspace_root, Path::new(&rel_path))
        else {
            continue;
        };
        if !confined.is_file() {
            continue;
        }
        let Ok(preview) = read_text_preview(&confined, Some(MAX_MEMORY_FILE_BYTES)) else {
            continue;
        };
        if preview.is_binary {
            continue;
        }
        let updated_at_ms = fs::metadata(&confined)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        let slug = fname.trim_end_matches(".md").to_string();
        let (title, tags, source, body) = parse_memory_markdown(&slug, &preview.content);
        let (clean_body, _) = redact_agent_secrets(&body);
        let byte_len = clean_body.len();
        let token_estimate = estimate_context_tokens(&clean_body);

        notes.push(ProjectMemoryNote {
            id: format!("memory:{slug}"),
            slug,
            title,
            rel_path,
            content: clean_body,
            tags,
            source,
            updated_at_ms,
            byte_len,
            token_estimate,
        });
    }

    notes.sort_by(|a, b| {
        b.updated_at_ms
            .cmp(&a.updated_at_ms)
            .then_with(|| a.slug.cmp(&b.slug))
    });
    Ok(notes)
}

/// Saves a user-confirmed Markdown note atomically under `<workspace>/.dc/memory/<slug>.md`.
pub fn save_project_memory(
    workspace_root: &Path,
    req: &SaveProjectMemoryRequest,
) -> DcResult<ProjectMemoryNote> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }
    let title_clean: String = req
        .title
        .chars()
        .filter(|&c| c != '\r' && c != '\n')
        .collect();
    let title = title_clean.trim();
    if title.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Memory title must not be empty",
        ));
    }
    let raw_content = req.content.trim();
    if raw_content.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Memory content must not be empty",
        ));
    }

    let slug = match req.slug.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => validate_memory_slug(explicit)?,
        None => sanitize_memory_slug(title),
    };
    let rel_dir = Path::new(PROJECT_MEMORY_REL_DIR);
    let rel_path_str = format!("{PROJECT_MEMORY_REL_DIR}/{slug}.md");
    if let Ok(ignore) = AiIgnoreRules::load_from_workspace(workspace_root)
        && ignore.is_ignored(&rel_path_str)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Memory path '{rel_path_str}' is blocked by .dcaiignore/.aiignore"),
        ));
    }
    let rel_file = PathBuf::from(&rel_path_str);

    // Verify both `.dc/memory` and target file stay strictly confined inside `workspace_root`.
    let abs_dir = resolve_confined_relative_path(workspace_root, rel_dir)?;
    fs::create_dir_all(&abs_dir).map_err(|err| DcError::from_io(err, &abs_dir))?;
    let abs_file = resolve_confined_relative_path(workspace_root, &rel_file)?;

    let (clean_content, _) = redact_agent_secrets(raw_content);
    let source = if req.source.trim() == "agent-confirmed" {
        "agent-confirmed".to_string()
    } else {
        "user".to_string()
    };
    let clean_tags: Vec<String> = req
        .tags
        .iter()
        .map(|t| {
            t.chars()
                .filter(|&c| c != '\r' && c != '\n')
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|t| !t.is_empty())
        .collect();
    let updated_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let markdown =
        render_memory_markdown(title, &clean_tags, &source, updated_at_ms, &clean_content);
    atomic_write_bytes(&abs_file, markdown.as_bytes())?;

    let rel_path = format!("{PROJECT_MEMORY_REL_DIR}/{slug}.md");
    let byte_len = clean_content.len();
    let token_estimate = estimate_context_tokens(&clean_content);

    Ok(ProjectMemoryNote {
        id: format!("memory:{slug}"),
        slug,
        title: title.to_string(),
        rel_path,
        content: clean_content,
        tags: clean_tags,
        source,
        updated_at_ms,
        byte_len,
        token_estimate,
    })
}

/// Deletes a confirmed Markdown note from `<workspace>/.dc/memory/<slug>.md`.
pub fn delete_project_memory(workspace_root: &Path, slug: &str) -> DcResult<bool> {
    let clean_slug = validate_memory_slug(slug)?;
    let rel_file = PathBuf::from(format!("{PROJECT_MEMORY_REL_DIR}/{clean_slug}.md"));
    let abs_file = resolve_confined_relative_path(workspace_root, &rel_file)?;
    if !abs_file.is_file() {
        return Ok(false);
    }
    fs::remove_file(&abs_file).map_err(|err| DcError::from_io(err, &abs_file))?;
    Ok(true)
}

/// Converts confirmed project memory notes into transparent prompt [`ContextItem`]s.
pub fn memories_to_context_items(notes: &[ProjectMemoryNote]) -> Vec<ContextItem> {
    notes
        .iter()
        .map(|n| {
            let body = format!("# {}\n\n{}", n.title, n.content);
            ContextItem::new(
                n.id.clone(),
                ContextItemKind::ProjectMemory,
                format!("@memory:{}", n.title),
                Some(n.rel_path.clone()),
                body,
                true,
            )
        })
        .collect()
}

fn render_memory_markdown(
    title: &str,
    tags: &[String],
    source: &str,
    updated_at_ms: u64,
    body: &str,
) -> String {
    let escaped_title = title.replace(['\r', '\n'], " ").replace('"', "'");
    let tags_line = if tags.is_empty() {
        String::new()
    } else {
        let safe_tags: Vec<String> = tags
            .iter()
            .map(|t| {
                t.replace(['\r', '\n', ',', '[', ']'], " ")
                    .trim()
                    .to_string()
            })
            .filter(|t| !t.is_empty())
            .collect();
        if safe_tags.is_empty() {
            String::new()
        } else {
            format!("tags: [{}]\n", safe_tags.join(", "))
        }
    };
    format!(
        "---\ntitle: \"{escaped_title}\"\n{tags_line}source: {source}\nupdatedAtMs: {updated_at_ms}\n---\n\n{body}\n"
    )
}

fn parse_memory_markdown(slug: &str, raw: &str) -> (String, Vec<String>, String, String) {
    let mut title = slug.replace(['-', '_'], " ");
    let mut tags = Vec::new();
    let mut source = "user".to_string();

    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let body = if let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    {
        let mut cursor = 0usize;
        let mut found = None;
        for line in rest.split_inclusive('\n') {
            if line.trim() == "---" {
                found = Some((cursor, cursor + line.len()));
                break;
            }
            cursor += line.len();
        }
        if let Some((fm_end, body_start)) = found {
            for fm_line in rest[..fm_end].lines() {
                if let Some((k, v)) = fm_line.split_once(':') {
                    let val = v.trim().trim_matches(['"', '\'']);
                    match k.trim() {
                        "title" if !val.is_empty() => title = val.to_string(),
                        "source" if !val.is_empty() => source = val.to_string(),
                        "tags" => {
                            let inner = val.trim_start_matches('[').trim_end_matches(']');
                            tags = inner
                                .split(',')
                                .map(|s| s.trim().trim_matches(['"', '\'']).to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                        _ => {}
                    }
                }
            }
            rest[body_start..].trim().to_string()
        } else {
            trimmed.trim().to_string()
        }
    } else {
        trimmed.trim().to_string()
    };

    (title, tags, source, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn saves_lists_edits_and_deletes_markdown_memories_with_redaction_and_ignore() {
        let ws = TempDir::new().expect("ws");
        let saved = save_project_memory(
            ws.path(),
            &SaveProjectMemoryRequest {
                slug: None,
                title: "Build Architecture".to_string(),
                content: "Always use pnpm check. Never leak sk-ant-secret1234567890.".to_string(),
                tags: vec!["architecture".to_string(), "ci".to_string()],
                source: "agent-confirmed".to_string(),
            },
        )
        .expect("save memory");

        assert_eq!(saved.slug, "build-architecture");
        assert_eq!(saved.rel_path, ".dc/memory/build-architecture.md");
        assert!(ws.path().join(".dc/memory/build-architecture.md").is_file());
        assert!(!saved.content.contains("sk-ant-secret1234567890"));
        assert!(saved.content.contains("[REDACTED]"));

        // List & verify round-trip
        let listed = list_project_memories(ws.path(), None).expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "Build Architecture");
        assert_eq!(listed[0].source, "agent-confirmed");
        assert_eq!(listed[0].tags, vec!["architecture", "ci"]);

        // Verify .dcaiignore hides ignored memory files
        fs::write(ws.path().join(".dcaiignore"), ".dc/memory/\n").expect("write ignore");
        let ignore = AiIgnoreRules::load_from_workspace(ws.path()).unwrap_or_default();
        let ignored_list = list_project_memories(ws.path(), Some(&ignore)).expect("list ignored");
        assert!(ignored_list.is_empty());

        // Delete
        let deleted = delete_project_memory(ws.path(), "build-architecture").expect("delete");
        assert!(deleted);
        assert!(!ws.path().join(".dc/memory/build-architecture.md").exists());
    }

    #[test]
    fn memory_rejects_traversal_slugs_sanitizes_frontmatter_newlines_and_enforces_dcaiignore_on_save()
     {
        let ws = TempDir::new().expect("ws");
        save_project_memory(
            ws.path(),
            &SaveProjectMemoryRequest {
                slug: Some("note".to_string()),
                title: "Safe\nInjected: true".to_string(),
                content: "Body text".to_string(),
                tags: vec!["ok\r\nevil: 1".to_string()],
                source: "user".to_string(),
            },
        )
        .expect("save note");

        // Traversal slugs must be explicitly rejected (NOT stripped to delete `note.md`)!
        for bad in ["../../note", "../note", "sub/note", "sub\\note", "note..md"] {
            let del_err =
                delete_project_memory(ws.path(), bad).expect_err("traversal slug delete must fail");
            assert_eq!(del_err.code, DcErrorCode::InvalidInput);
            let save_err = save_project_memory(
                ws.path(),
                &SaveProjectMemoryRequest {
                    slug: Some(bad.to_string()),
                    title: "Bad".to_string(),
                    content: "Bad".to_string(),
                    tags: vec![],
                    source: "user".to_string(),
                },
            )
            .expect_err("traversal slug save must fail");
            assert_eq!(save_err.code, DcErrorCode::InvalidInput);
        }
        assert!(
            ws.path().join(".dc/memory/note.md").is_file(),
            "note.md must survive rejected traversal delete"
        );

        // Frontmatter must contain zero raw injected newlines in title/tags
        let raw_md = fs::read_to_string(ws.path().join(".dc/memory/note.md")).expect("read md");
        assert!(!raw_md.contains("\nInjected: true"));
        assert!(!raw_md.contains("\nevil: 1"));

        // .dcaiignore blocks saving into ignored memory paths
        fs::write(ws.path().join(".dcaiignore"), ".dc/memory/secret-note.md\n").expect("ignore");
        let ignore_err = save_project_memory(
            ws.path(),
            &SaveProjectMemoryRequest {
                slug: Some("secret-note".to_string()),
                title: "Secret Note".to_string(),
                content: "Sensitive".to_string(),
                tags: vec![],
                source: "user".to_string(),
            },
        )
        .expect_err(".dcaiignore must block save_project_memory");
        assert_eq!(ignore_err.code, DcErrorCode::PermissionDenied);
    }
}
