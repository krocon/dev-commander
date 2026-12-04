use crate::error::{DcError, DcErrorCode, DcResult};
use ignore::{WalkBuilder, WalkState};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

pub const DEFAULT_TODO_TAGS: &[&str] = &["TODO", "FIXME", "HACK", "BUG", "NOTE"];
const MAX_TODO_FILE_BYTES: u64 = 8 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8_192;

/// A single TODO/FIXME/HACK/BUG/NOTE comment item discovered in the workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoEntry {
    pub file_path: String,
    pub line: usize,
    pub column: usize,
    pub tag: String,
    pub text: String,
}

/// Scans `root` in parallel for TODO-style markers matching `tags` (defaulting to
/// `TODO`, `FIXME`, `HACK`, `BUG`, `NOTE` when `tags` is empty) while respecting `.gitignore`.
pub fn scan_workspace_todos(root: &Path, tags: &[String]) -> DcResult<Vec<TodoEntry>> {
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

    let effective_tags: Vec<String> = {
        let custom: Vec<String> = tags
            .iter()
            .map(|t| t.trim().to_ascii_uppercase())
            .filter(|t| !t.is_empty())
            .collect();
        if custom.is_empty() {
            DEFAULT_TODO_TAGS.iter().map(|t| (*t).to_string()).collect()
        } else {
            custom
        }
    };

    let matcher = TodoMatcher::compile(&effective_tags)?;
    let results: Mutex<Vec<TodoEntry>> = Mutex::new(Vec::new());

    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .require_git(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .ignore(true)
        .parents(true)
        .filter_entry(|entry| {
            let name = entry.file_name();
            name != ".git" && name != "node_modules" && name != "target"
        });

    builder.build_parallel().run(|| {
        let matcher = &matcher;
        let results = &results;
        Box::new(move |entry_result| {
            let Ok(entry) = entry_result else {
                return WalkState::Continue;
            };
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                return WalkState::Continue;
            }
            let path = entry.path();
            if let Some(file_hits) = scan_file_todos(path, matcher)
                && !file_hits.is_empty()
                && let Ok(mut guard) = results.lock()
            {
                guard.extend(file_hits);
            }
            WalkState::Continue
        })
    });

    let mut entries = results.into_inner().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "TODO scanner result lock was poisoned",
        )
    })?;

    entries.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.column.cmp(&b.column))
    });

    Ok(entries)
}

struct TodoMatcher {
    /// Inside comments: matches `TAG:` / `TAG(scope):` case-insensitively OR exact uppercase `TAG` + space/end.
    comment_colon_re: Regex,
    comment_upper_re: Regex,
    /// Outside comments (e.g. Markdown/plaintext): requires exact uppercase `TAG:` or `TAG(scope):`.
    plain_colon_re: Regex,
}

impl TodoMatcher {
    fn compile(tags: &[String]) -> DcResult<Self> {
        let alternation = tags
            .iter()
            .map(|t| regex::escape(t))
            .collect::<Vec<_>>()
            .join("|");

        let comment_colon_pat = format!(r"\b({alternation})\b(?:\([^)]*\))?\s*:\s*(.*)$");
        let comment_upper_pat = format!(r"\b({alternation})\b(?:\([^)]*\))?(?:\s+(.*)|\s*)$");
        let plain_colon_pat = format!(r"\b({alternation})\b(?:\([^)]*\))?\s*:\s*(.*)$");

        let comment_colon_re = RegexBuilder::new(&comment_colon_pat)
            .case_insensitive(true)
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid tag regex: {err}"),
                )
            })?;

        let comment_upper_re = RegexBuilder::new(&comment_upper_pat)
            .case_insensitive(false)
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid tag regex: {err}"),
                )
            })?;

        let plain_colon_re = RegexBuilder::new(&plain_colon_pat)
            .case_insensitive(false)
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid tag regex: {err}"),
                )
            })?;

        Ok(Self {
            comment_colon_re,
            comment_upper_re,
            plain_colon_re,
        })
    }

    fn match_line(&self, line: &str) -> Option<(usize, String, String)> {
        if let Some(comment_offset) = find_comment_offset(line) {
            let tail = &line[comment_offset..];
            if let Some(caps) = self.comment_colon_re.captures(tail)
                && let Some(tag_match) = caps.get(1)
            {
                let col = line[..comment_offset + tag_match.start()].chars().count() + 1;
                let tag = tag_match.as_str().to_ascii_uppercase();
                let text = clean_todo_text(caps.get(2).map_or("", |m| m.as_str()));
                return Some((col, tag, text));
            }
            if let Some(caps) = self.comment_upper_re.captures(tail)
                && let Some(tag_match) = caps.get(1)
            {
                let col = line[..comment_offset + tag_match.start()].chars().count() + 1;
                let tag = tag_match.as_str().to_ascii_uppercase();
                let text = clean_todo_text(caps.get(2).map_or("", |m| m.as_str()));
                return Some((col, tag, text));
            }
            return None;
        }

        if let Some(caps) = self.plain_colon_re.captures(line)
            && let Some(tag_match) = caps.get(1)
        {
            let col = line[..tag_match.start()].chars().count() + 1;
            let tag = tag_match.as_str().to_ascii_uppercase();
            let text = clean_todo_text(caps.get(2).map_or("", |m| m.as_str()));
            return Some((col, tag, text));
        }

        None
    }
}

fn scan_file_todos(path: &Path, matcher: &TodoMatcher) -> Option<Vec<TodoEntry>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TODO_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(BINARY_SNIFF_BYTES).any(|&b| b == 0) {
        return None;
    }
    let content = String::from_utf8(bytes).ok()?;
    let file_path = path.to_string_lossy().replace('\\', "/");

    let mut entries = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        if let Some((column, tag, text)) = matcher.match_line(line) {
            entries.push(TodoEntry {
                file_path: file_path.clone(),
                line: idx + 1,
                column,
                tag,
                text,
            });
        }
    }
    Some(entries)
}

fn find_comment_offset(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    let leading_ws = line.len().saturating_sub(trimmed.len());

    // Block comment continuation line (`* TODO: ...`) or INI/Lisp comment (`; TODO: ...`).
    if trimmed.starts_with("* ") || trimmed.starts_with(";\t") || trimmed.starts_with("; ") {
        return Some(leading_ws + 1);
    }

    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            // Skip `http://` / `https://` URLs.
            if i == 0 || bytes[i - 1] != b':' {
                return Some(i + 2);
            }
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            return Some(i + 2);
        }
        if i + 1 < bytes.len() && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            return Some(i + 2);
        }
        if i + 3 < bytes.len() && &bytes[i..i + 4] == b"<!--" {
            return Some(i + 4);
        }
        if bytes[i] == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn clean_todo_text(raw: &str) -> String {
    let mut text = raw.trim();
    if let Some(stripped) = text.strip_suffix("*/") {
        text = stripped.trim();
    }
    if let Some(stripped) = text.strip_suffix("-->") {
        text = stripped.trim();
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn scans_todos_across_languages_and_respects_gitignore() {
        let ws = TempDir::new().expect("workspace temp dir");
        fs::write(ws.path().join(".gitignore"), "ignored/\n*.gen.ts\n").expect("write gitignore");

        let src = ws.path().join("src");
        let ignored = ws.path().join("ignored");
        fs::create_dir_all(&src).expect("create src");
        fs::create_dir_all(&ignored).expect("create ignored");

        fs::write(
            src.join("app.ts"),
            concat!(
                "const url = 'https://example.com';\n",
                "// TODO: wire up virtual scroll\n",
                "/* FIXME(marc): handle empty viewport */\n",
                "const note = 'plain code variable';\n",
            ),
        )
        .expect("write app.ts");

        fs::write(
            src.join("query.sql"),
            "-- HACK temporary full table scan\nSELECT 1;\n",
        )
        .expect("write query.sql");

        fs::write(
            src.join("view.html"),
            "<!-- BUG: misaligned header -->\n<div>hi</div>\n",
        )
        .expect("write view.html");

        // Ignored files must not be scanned.
        fs::write(ignored.join("secret.rs"), "// TODO: must not appear\n").expect("write ignored");
        fs::write(src.join("types.gen.ts"), "// FIXME: generated file\n").expect("write generated");
        // Binary file must be skipped.
        fs::write(src.join("blob.bin"), b"\0// TODO: binary\n").expect("write binary");

        let entries = scan_workspace_todos(ws.path(), &[]).expect("scan todos");
        assert_eq!(entries.len(), 4);

        assert!(
            entries
                .iter()
                .any(|e| e.tag == "TODO" && e.text == "wire up virtual scroll" && e.line == 2)
        );
        assert!(
            entries
                .iter()
                .any(|e| e.tag == "FIXME" && e.text == "handle empty viewport" && e.line == 3)
        );
        assert!(
            entries
                .iter()
                .any(|e| e.tag == "HACK" && e.text == "temporary full table scan" && e.line == 1)
        );
        assert!(
            entries
                .iter()
                .any(|e| e.tag == "BUG" && e.text == "misaligned header" && e.line == 1)
        );
    }

    #[test]
    fn supports_custom_todo_tags() {
        let ws = TempDir::new().expect("workspace temp dir");
        fs::write(
            ws.path().join("notes.rs"),
            "// PERF: optimize hot loop\n// TODO: ignored when filtered\n",
        )
        .expect("write notes.rs");

        let custom = vec!["PERF".to_string()];
        let entries = scan_workspace_todos(ws.path(), &custom).expect("scan custom");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].tag, "PERF");
        assert_eq!(entries[0].text, "optimize hot loop");
    }
}
