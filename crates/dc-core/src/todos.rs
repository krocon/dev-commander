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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TodoEntry {
    pub file_path: String,
    pub line: usize,
    #[serde(default)]
    pub end_line: usize,
    pub column: usize,
    pub tag: String,
    pub text: String,
    #[serde(default)]
    pub continuation_lines: Vec<String>,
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

    Some(scan_text_todos(&file_path, &content, matcher))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TodoCommentStyle {
    BlockOpen,
    Line(&'static str),
    Plain,
}

fn classify_comment_style(line: &str, in_block_comment: bool) -> (TodoCommentStyle, bool) {
    let opens_block = line.contains("/*");
    let closes_block = line.contains("*/");
    if opens_block {
        let open_idx = line.find("/*").unwrap_or(0);
        let closed_after_open = line[open_idx + 2..].contains("*/");
        if !closed_after_open {
            return (TodoCommentStyle::BlockOpen, true);
        }
        return (TodoCommentStyle::Plain, false);
    }
    if in_block_comment {
        return (
            if closes_block {
                TodoCommentStyle::Plain
            } else {
                TodoCommentStyle::BlockOpen
            },
            !closes_block,
        );
    }
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return (TodoCommentStyle::Line("//"), false);
    }
    if trimmed.starts_with("--") {
        return (TodoCommentStyle::Line("--"), false);
    }
    if trimmed.starts_with('#') {
        return (TodoCommentStyle::Line("#"), false);
    }
    (TodoCommentStyle::Plain, false)
}

fn leading_spaces_after_prefix<'a>(line: &'a str, prefix: &str) -> Option<(usize, &'a str)> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix(prefix)?;
    let body = rest.trim_start_matches([' ', '\t']);
    let indent = rest.len().saturating_sub(body.len());
    Some((indent, body))
}

fn scan_text_todos(file_path: &str, content: &str, matcher: &TodoMatcher) -> Vec<TodoEntry> {
    let lines: Vec<&str> = content.lines().collect();
    let mut entries = Vec::new();
    let mut in_block_comment = false;
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let (style, next_in_block) = classify_comment_style(line, in_block_comment);
        if let Some((column, tag, text)) = matcher.match_line(line) {
            let start_line = i + 1;
            let mut end_line = start_line;
            let mut continuation_lines = Vec::new();
            let mut cursor = i + 1;
            let mut block_open = next_in_block;

            match style {
                TodoCommentStyle::BlockOpen => {
                    while cursor < lines.len() && block_open {
                        let next_line = lines[cursor];
                        if matcher.match_line(next_line).is_some() {
                            break;
                        }
                        let closes_here = next_line.contains("*/");
                        let raw_segment = if let Some(pos) = next_line.find("*/") {
                            &next_line[..pos]
                        } else {
                            next_line
                        };
                        let trimmed = raw_segment.trim();
                        let stripped = trimmed.strip_prefix('*').map(str::trim).unwrap_or(trimmed);
                        if stripped.is_empty() {
                            if closes_here {
                                block_open = false;
                                cursor += 1;
                            }
                            break;
                        }
                        continuation_lines.push(stripped.to_string());
                        end_line = cursor + 1;
                        cursor += 1;
                        if closes_here {
                            block_open = false;
                            break;
                        }
                    }
                    in_block_comment = block_open;
                    i = cursor;
                }
                TodoCommentStyle::Line(prefix) => {
                    let base_indent = leading_spaces_after_prefix(line, prefix)
                        .map(|(ind, _)| ind)
                        .unwrap_or(0);
                    while cursor < lines.len() {
                        let next_line = lines[cursor];
                        if matcher.match_line(next_line).is_some() {
                            break;
                        }
                        let Some((ind, body)) = leading_spaces_after_prefix(next_line, prefix)
                        else {
                            break;
                        };
                        let clean = body.trim();
                        if clean.is_empty() || ind <= base_indent {
                            break;
                        }
                        continuation_lines.push(clean.to_string());
                        end_line = cursor + 1;
                        cursor += 1;
                    }
                    in_block_comment = false;
                    i = cursor;
                }
                TodoCommentStyle::Plain => {
                    in_block_comment = next_in_block;
                    i += 1;
                }
            }

            entries.push(TodoEntry {
                file_path: file_path.to_string(),
                line: start_line,
                end_line,
                column,
                tag,
                text,
                continuation_lines,
            });
            continue;
        }

        in_block_comment = next_in_block;
        i += 1;
    }

    entries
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

    #[test]
    fn scans_multiline_block_and_line_todo_comments() {
        let ws = TempDir::new().expect("workspace temp dir");
        fs::write(
            ws.path().join("descendant.ts"),
            concat!(
                "export class Descendant extends Parent {\n",
                "    /*TODO Add some useful code here*/\n",
                "\n",
                "    /*FIXME Add more classes:\n",
                "       - Child\n",
                "       - Pet\n",
                "     */\n",
                "    /*Please be careful!*/\n",
                "    // TODO: clean up helpers\n",
                "    //   - remove deprecated bridge\n",
                "    //   - add docs\n",
                "    // normal trailing comment\n",
                "}\n",
            ),
        )
        .expect("write descendant.ts");

        let entries = scan_workspace_todos(ws.path(), &[]).expect("scan multiline");
        assert_eq!(entries.len(), 3);

        assert_eq!(entries[0].tag, "TODO");
        assert_eq!(entries[0].line, 2);
        assert_eq!(entries[0].end_line, 2);
        assert_eq!(entries[0].text, "Add some useful code here");
        assert!(entries[0].continuation_lines.is_empty());

        assert_eq!(entries[1].tag, "FIXME");
        assert_eq!(entries[1].line, 4);
        assert_eq!(entries[1].end_line, 6);
        assert_eq!(entries[1].text, "Add more classes:");
        assert_eq!(entries[1].continuation_lines, vec!["- Child", "- Pet"]);

        assert_eq!(entries[2].tag, "TODO");
        assert_eq!(entries[2].line, 9);
        assert_eq!(entries[2].end_line, 11);
        assert_eq!(entries[2].text, "clean up helpers");
        assert_eq!(
            entries[2].continuation_lines,
            vec!["- remove deprecated bridge", "- add docs"]
        );
    }
}
