//! AST-based, region, import, comment, and indentation code folding for Dev Commander Super-Editor.

use crate::ast::{AstNode, AstNodeKind, parse_syntax_tree};
use crate::highlight::LanguageId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Category of a foldable code region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum FoldKind {
    Block,
    Class,
    Function,
    Imports,
    Comment,
    Region,
    JsonContainer,
    MarkupTag,
    MarkdownHeading,
}

/// Foldable 1-based inclusive line range (`end_line > start_line`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FoldRange {
    /// 1-based start line (remains visible when collapsed).
    pub start_line: usize,
    /// 1-based end line (lines `(start_line + 1)..=end_line` are hidden when collapsed).
    pub end_line: usize,
    pub kind: FoldKind,
    pub label: String,
    pub collapsed: bool,
}

/// Computes foldable regions strictly within a bounded Rope line window around `first_line_1based`
/// so large files (20k..500k+ lines) keep folding active in O(window) time without full-file copies.
pub fn compute_fold_ranges_windowed(
    rope: &ropey::Rope,
    lang: LanguageId,
    first_line_1based: usize,
    visible_rows: usize,
) -> Vec<FoldRange> {
    let total_lines = rope.len_lines().max(1);
    if total_lines < 2 {
        return Vec::new();
    }
    let context = 256_usize;
    let start_idx = first_line_1based
        .saturating_sub(1)
        .saturating_sub(context)
        .min(total_lines - 1);
    let end_idx = first_line_1based
        .saturating_sub(1)
        .saturating_add(visible_rows.max(60))
        .saturating_add(context * 2)
        .min(total_lines);
    if end_idx <= start_idx + 1 {
        return Vec::new();
    }

    // Cap per-line length inside the window so ultra-long lines never explode memory.
    let mut window_text = String::with_capacity((end_idx - start_idx) * 64);
    for idx in start_idx..end_idx {
        let slice = rope.line(idx);
        let len = slice.len_chars();
        let take = len.min(2048);
        for ch in slice.slice(..take).chars() {
            if ch != '\n' && ch != '\r' {
                window_text.push(ch);
            }
        }
        if idx + 1 < end_idx {
            window_text.push('\n');
        }
    }

    let mut ranges = compute_fold_ranges(&window_text, lang);
    for r in &mut ranges {
        r.start_line = r.start_line.saturating_add(start_idx);
        r.end_line = r.end_line.saturating_add(start_idx);
    }
    ranges
}

/// Computes all foldable regions for `text` and `lang` combining AST scopes, `#region` pairs,
/// consecutive import/use blocks, comment blocks, and indentation fallbacks.
pub fn compute_fold_ranges(text: &str, lang: LanguageId) -> Vec<FoldRange> {
    if let Some(pack_id) = crate::language_pack::pack_id_for_language_id(lang)
        && let Ok(Some((pack, tree))) =
            crate::language_pack::parse_str_with_wasm_pack(pack_id, text, None)
        && pack.folds.is_some()
    {
        let mut ranges = crate::language_pack::extract_folds_with_pack_query(&pack, &tree, text);
        let lines: Vec<&str> = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        collect_region_folds(&lines, &mut ranges);
        return dedup_and_sort_folds(ranges);
    }
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.len() < 2 {
        return Vec::new();
    }

    let mut ranges = Vec::new();

    // 1. AST-derived folds
    let tree = parse_syntax_tree(text, lang);
    collect_ast_folds(&tree.root.children, &mut ranges);

    // 2. `#region` / `#endregion` folds across all languages
    collect_region_folds(&lines, &mut ranges);

    // 3. Consecutive import / use block folds
    collect_import_folds(&lines, lang, &mut ranges);

    // 4. Multi-line block comments and consecutive line comment runs
    collect_comment_folds(&lines, lang, &mut ranges);

    // 5. Indentation-based fallback for lines not already starting a fold
    if matches!(
        lang,
        LanguageId::PlainText | LanguageId::Yaml | LanguageId::Toml | LanguageId::Python
    ) {
        collect_indent_folds(&lines, &mut ranges);
    }

    dedup_and_sort_folds(ranges)
}

/// Manages active fold ranges and collapsed state for an editor buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoldingState {
    ranges: Vec<FoldRange>,
}

impl FoldingState {
    /// Creates a `FoldingState` from precomputed `ranges`.
    pub fn new(ranges: Vec<FoldRange>) -> Self {
        Self {
            ranges: dedup_and_sort_folds(ranges),
        }
    }

    /// Computes fold ranges from `text` and `lang` and initializes a `FoldingState`.
    pub fn compute_fold_ranges(text: &str, lang: LanguageId) -> Self {
        Self::new(compute_fold_ranges(text, lang))
    }

    /// Returns all tracked fold ranges.
    pub fn ranges(&self) -> &[FoldRange] {
        &self.ranges
    }

    /// Collapses the fold range starting at 1-based `line` (or the innermost enclosing range).
    pub fn collapse(&mut self, line: usize) -> bool {
        if let Some(range) = self.ranges.iter_mut().find(|r| r.start_line == line) {
            if !range.collapsed {
                range.collapsed = true;
                return true;
            }
            return false;
        }
        // Fallback: collapse innermost enclosing range containing `line`.
        if let Some(idx) = self
            .ranges
            .iter()
            .enumerate()
            .filter(|(_, r)| line >= r.start_line && line <= r.end_line && !r.collapsed)
            .min_by_key(|(_, r)| r.end_line.saturating_sub(r.start_line))
            .map(|(i, _)| i)
        {
            self.ranges[idx].collapsed = true;
            return true;
        }
        false
    }

    /// Expands the fold range starting at 1-based `line` (or any collapsed range hiding `line`).
    pub fn expand(&mut self, line: usize) -> bool {
        if let Some(range) = self.ranges.iter_mut().find(|r| r.start_line == line) {
            if range.collapsed {
                range.collapsed = false;
                return true;
            }
            return false;
        }
        let mut changed = false;
        for range in &mut self.ranges {
            if range.collapsed && line > range.start_line && line <= range.end_line {
                range.collapsed = false;
                changed = true;
            }
        }
        changed
    }

    /// Toggles the fold starting at 1-based `line`.
    pub fn toggle(&mut self, line: usize) -> bool {
        if let Some(range) = self.ranges.iter_mut().find(|r| r.start_line == line) {
            range.collapsed = !range.collapsed;
            return true;
        }
        false
    }

    /// Collapses every fold range.
    pub fn collapse_all(&mut self) {
        for range in &mut self.ranges {
            range.collapsed = true;
        }
    }

    /// Expands every fold range.
    pub fn expand_all(&mut self) {
        for range in &mut self.ranges {
            range.collapsed = false;
        }
    }

    /// Creates and collapses a custom fold over 1-based lines `start..=end`.
    pub fn fold_selection(&mut self, start: usize, end: usize) -> bool {
        if start == 0 || end <= start {
            return false;
        }
        if let Some(existing) = self
            .ranges
            .iter_mut()
            .find(|r| r.start_line == start && r.end_line == end)
        {
            existing.collapsed = true;
            return true;
        }
        self.ranges.push(FoldRange {
            start_line: start,
            end_line: end,
            kind: FoldKind::Block,
            label: format!("Lines {start}..{end}"),
            collapsed: true,
        });
        self.ranges = dedup_and_sort_folds(std::mem::take(&mut self.ranges));
        true
    }

    /// Returns `true` if 1-based `line` is hidden inside any collapsed fold range.
    pub fn is_line_hidden(&self, line: usize) -> bool {
        self.ranges
            .iter()
            .any(|r| r.collapsed && line > r.start_line && line <= r.end_line)
    }

    /// Returns all visible 1-based line numbers within `1..=total_lines`.
    pub fn visible_lines(&self, total_lines: usize) -> Vec<usize> {
        (1..=total_lines)
            .filter(|&line| !self.is_line_hidden(line))
            .collect()
    }
}

fn collect_ast_folds(nodes: &[AstNode], out: &mut Vec<FoldRange>) {
    for node in nodes {
        if node.end_line > node.start_line
            && let Some(kind) = ast_kind_to_fold_kind(node.kind)
        {
            let label = node
                .name
                .clone()
                .unwrap_or_else(|| default_fold_label(kind));
            out.push(FoldRange {
                start_line: node.start_line,
                end_line: node.end_line,
                kind,
                label,
                collapsed: false,
            });
        }
        collect_ast_folds(&node.children, out);
    }
}

fn ast_kind_to_fold_kind(kind: AstNodeKind) -> Option<FoldKind> {
    match kind {
        AstNodeKind::Class
        | AstNodeKind::Interface
        | AstNodeKind::Struct
        | AstNodeKind::Enum
        | AstNodeKind::Trait
        | AstNodeKind::Impl
        | AstNodeKind::Module => Some(FoldKind::Class),
        AstNodeKind::Function | AstNodeKind::Method => Some(FoldKind::Function),
        AstNodeKind::Block
        | AstNodeKind::RuleSet
        | AstNodeKind::AtRule
        | AstNodeKind::SqlStatement
        | AstNodeKind::CodeFence => Some(FoldKind::Block),
        AstNodeKind::JsonObject | AstNodeKind::JsonArray | AstNodeKind::JsonPair => {
            Some(FoldKind::JsonContainer)
        }
        AstNodeKind::Tag => Some(FoldKind::MarkupTag),
        AstNodeKind::Heading => Some(FoldKind::MarkdownHeading),
        _ => None,
    }
}

fn default_fold_label(kind: FoldKind) -> String {
    match kind {
        FoldKind::Block => "{...}".to_owned(),
        FoldKind::Class => "class".to_owned(),
        FoldKind::Function => "fn".to_owned(),
        FoldKind::Imports => "imports".to_owned(),
        FoldKind::Comment => "/* ... */".to_owned(),
        FoldKind::Region => "#region".to_owned(),
        FoldKind::JsonContainer => "{...}".to_owned(),
        FoldKind::MarkupTag => "<...>".to_owned(),
        FoldKind::MarkdownHeading => "section".to_owned(),
    }
}

fn collect_region_folds(lines: &[&str], out: &mut Vec<FoldRange>) {
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(label) = extract_region_start(trimmed, &lower) {
            stack.push((idx + 1, label));
        } else if is_region_end(&lower)
            && let Some((start_line, label)) = stack.pop()
            && idx + 1 > start_line
        {
            out.push(FoldRange {
                start_line,
                end_line: idx + 1,
                kind: FoldKind::Region,
                label,
                collapsed: false,
            });
        }
    }
}

fn extract_region_start(trimmed: &str, lower: &str) -> Option<String> {
    for marker in [
        "//#region",
        "// #region",
        "// region",
        "/* #region",
        "<!-- #region",
        "-- #region",
        "#region",
    ] {
        if let Some(pos) = lower.find(marker) {
            let after = trimmed[pos + marker.len()..]
                .trim()
                .trim_end_matches("*/")
                .trim_end_matches("-->")
                .trim();
            let label = if after.is_empty() {
                "region".to_owned()
            } else {
                after.to_owned()
            };
            return Some(label);
        }
    }
    None
}

fn is_region_end(lower: &str) -> bool {
    [
        "//#endregion",
        "// #endregion",
        "// endregion",
        "/* #endregion",
        "<!-- #endregion",
        "-- #endregion",
        "#endregion",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn collect_import_folds(lines: &[&str], lang: LanguageId, out: &mut Vec<FoldRange>) {
    if !matches!(
        lang,
        LanguageId::JavaScript
            | LanguageId::TypeScript
            | LanguageId::Rust
            | LanguageId::Python
            | LanguageId::Java
            | LanguageId::Css
    ) {
        return;
    }

    let mut run_start: Option<usize> = None;
    let mut last_import_line: usize = 0;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let is_import = match lang {
            LanguageId::JavaScript | LanguageId::TypeScript => {
                trimmed.starts_with("import ") || trimmed.starts_with("import{")
            }
            LanguageId::Java => trimmed.starts_with("import "),
            LanguageId::Rust => trimmed.starts_with("use ") || trimmed.starts_with("pub use "),
            LanguageId::Python => trimmed.starts_with("import ") || trimmed.starts_with("from "),
            LanguageId::Css => trimmed.starts_with("@import "),
            _ => false,
        };

        if is_import {
            if run_start.is_none() {
                run_start = Some(idx + 1);
            }
            last_import_line = idx + 1;
        } else if !trimmed.is_empty()
            && let Some(start) = run_start.take()
            && last_import_line > start
        {
            out.push(FoldRange {
                start_line: start,
                end_line: last_import_line,
                kind: FoldKind::Imports,
                label: "imports".to_owned(),
                collapsed: false,
            });
        }
    }

    if let Some(start) = run_start
        && last_import_line > start
    {
        out.push(FoldRange {
            start_line: start,
            end_line: last_import_line,
            kind: FoldKind::Imports,
            label: "imports".to_owned(),
            collapsed: false,
        });
    }
}

fn collect_comment_folds(lines: &[&str], lang: LanguageId, out: &mut Vec<FoldRange>) {
    // 1. Block comments (`/* ... */` or `<!-- ... -->`)
    let (block_open, block_close) = match lang {
        LanguageId::Html | LanguageId::Xml | LanguageId::Markdown | LanguageId::Svelte => {
            ("<!--", "-->")
        }
        _ => ("/*", "*/"),
    };

    let mut block_start: Option<usize> = None;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(start) = block_start {
            if trimmed.contains(block_close) {
                if idx + 1 > start {
                    out.push(FoldRange {
                        start_line: start,
                        end_line: idx + 1,
                        kind: FoldKind::Comment,
                        label: format!("{block_open} ... {block_close}"),
                        collapsed: false,
                    });
                }
                block_start = None;
            }
        } else if let Some(open_pos) = trimmed.find(block_open) {
            let after = &trimmed[open_pos + block_open.len()..];
            if !after.contains(block_close) {
                block_start = Some(idx + 1);
            }
        }
    }

    // 1b. Python multi-line triple-quoted docstrings (`"""` / `'''`)
    if lang == LanguageId::Python {
        let mut triple_start: Option<(usize, &'static str)> = None;
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if let Some((start, delim)) = triple_start {
                if trimmed.contains(delim) {
                    if idx + 1 > start {
                        out.push(FoldRange {
                            start_line: start,
                            end_line: idx + 1,
                            kind: FoldKind::Comment,
                            label: format!("{delim} ... {delim}"),
                            collapsed: false,
                        });
                    }
                    triple_start = None;
                }
            } else {
                for delim in ["\"\"\"", "'''"] {
                    if let Some(pos) = trimmed.find(delim) {
                        let rest = &trimmed[pos + 3..];
                        if !rest.contains(delim) {
                            triple_start = Some((idx + 1, delim));
                            break;
                        }
                    }
                }
            }
        }
    }

    // 2. Consecutive single-line comments (`//`, `--`, or `#`)
    let line_prefix = match lang {
        LanguageId::Sql => Some("--"),
        LanguageId::Python => Some("#"),
        LanguageId::JavaScript
        | LanguageId::TypeScript
        | LanguageId::Java
        | LanguageId::Rust
        | LanguageId::Json => Some("//"),
        _ => None,
    };

    if let Some(prefix) = line_prefix {
        let mut run_start: Option<usize> = None;
        let mut run_end: usize = 0;
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            let lower = trimmed.to_ascii_lowercase();
            let is_region_directive = lower.contains("#region") || lower.contains("#endregion");
            if trimmed.starts_with(prefix) && !is_region_directive {
                if run_start.is_none() {
                    run_start = Some(idx + 1);
                }
                run_end = idx + 1;
            } else if let Some(start) = run_start.take()
                && run_end > start
            {
                out.push(FoldRange {
                    start_line: start,
                    end_line: run_end,
                    kind: FoldKind::Comment,
                    label: format!("{prefix} ..."),
                    collapsed: false,
                });
            }
        }
        if let Some(start) = run_start
            && run_end > start
        {
            out.push(FoldRange {
                start_line: start,
                end_line: run_end,
                kind: FoldKind::Comment,
                label: format!("{prefix} ..."),
                collapsed: false,
            });
        }
    }
}

fn collect_indent_folds(lines: &[&str], out: &mut Vec<FoldRange>) {
    let existing_starts: HashSet<usize> = out.iter().map(|r| r.start_line).collect();
    for i in 0..lines.len() {
        let line_num = i + 1;
        if existing_starts.contains(&line_num) || lines[i].trim().is_empty() {
            continue;
        }
        let base_indent = indent_width(lines[i]);
        let mut end = i;
        for (j, candidate) in lines.iter().enumerate().skip(i + 1) {
            if candidate.trim().is_empty() {
                continue;
            }
            if indent_width(candidate) > base_indent {
                end = j;
            } else {
                break;
            }
        }
        if end > i {
            out.push(FoldRange {
                start_line: line_num,
                end_line: end + 1,
                kind: FoldKind::Block,
                label: lines[i].trim().to_owned(),
                collapsed: false,
            });
        }
    }
}

fn indent_width(line: &str) -> usize {
    let mut width = 0_usize;
    for ch in line.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width += 4,
            _ => break,
        }
    }
    width
}

fn dedup_and_sort_folds(mut ranges: Vec<FoldRange>) -> Vec<FoldRange> {
    ranges.retain(|r| r.start_line >= 1 && r.end_line > r.start_line);
    ranges.sort_by_key(|r| (r.start_line, std::cmp::Reverse(r.end_line)));
    let mut seen = HashSet::new();
    ranges.retain(|r| seen.insert((r.start_line, r.end_line)));
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_typescript_imports_regions_comments_classes_and_methods() {
        let src = r#"import { a } from './a';
import { b } from './b';

// #region Helpers
/*
 * Multi-line comment
 */
export class Demo {
  run() {
    return a + b;
  }
}
// #endregion"#;

        let ranges = compute_fold_ranges(src, LanguageId::TypeScript);
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Imports && r.start_line == 1 && r.end_line == 2)
        );
        assert!(ranges.iter().any(|r| r.kind == FoldKind::Region
            && r.start_line == 4
            && r.end_line == 13
            && r.label == "Helpers"));
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Comment && r.start_line == 5 && r.end_line == 7)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Class && r.start_line == 8 && r.end_line == 12)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Function && r.start_line == 9 && r.end_line == 11)
        );
    }

    #[test]
    fn folds_javascript_blocks_and_functions() {
        let src = "function main() {\n  if (true) {\n    return 1;\n  }\n}";
        let ranges = compute_fold_ranges(src, LanguageId::JavaScript);
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Function && r.start_line == 1 && r.end_line == 5)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Block && r.start_line == 2 && r.end_line == 4)
        );
    }

    #[test]
    fn folds_rust_use_imports_and_impl_blocks() {
        let src = "use std::fmt;\nuse std::io;\n\nimpl App {\n    pub fn run(&self) {\n        println!(\"ok\");\n    }\n}";
        let ranges = compute_fold_ranges(src, LanguageId::Rust);
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Imports && r.start_line == 1 && r.end_line == 2)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Class && r.start_line == 4 && r.end_line == 8)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Function && r.start_line == 5 && r.end_line == 7)
        );
    }

    #[test]
    fn folds_sql_multiline_statements_and_comments() {
        let src = "-- line 1\n-- line 2\nCREATE TABLE items (\n  id INT,\n  name TEXT\n);";
        let ranges = compute_fold_ranges(src, LanguageId::Sql);
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Comment && r.start_line == 1 && r.end_line == 2)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Block && r.start_line == 3 && r.end_line == 6)
        );
    }

    #[test]
    fn folds_json_objects_and_arrays() {
        let src =
            "{\n  \"scripts\": {\n    \"dev\": \"vite\"\n  },\n  \"tags\": [\n    \"ide\"\n  ]\n}";
        let ranges = compute_fold_ranges(src, LanguageId::Json);
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::JsonContainer && r.start_line == 1 && r.end_line == 8)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::JsonContainer && r.start_line == 2 && r.end_line == 4)
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::JsonContainer && r.start_line == 5 && r.end_line == 7)
        );
    }

    #[test]
    fn folds_html_xml_css_and_markdown() {
        let html = "<div>\n  <p>\n    hi\n  </p>\n</div>";
        assert!(
            compute_fold_ranges(html, LanguageId::Html)
                .iter()
                .any(|r| r.kind == FoldKind::MarkupTag && r.start_line == 1 && r.end_line == 5)
        );

        let xml = "<root>\n  <item>\n    1\n  </item>\n</root>";
        assert!(
            compute_fold_ranges(xml, LanguageId::Xml)
                .iter()
                .any(|r| r.kind == FoldKind::MarkupTag && r.start_line == 1 && r.end_line == 5)
        );

        let css = "@import './a.css';\n@import './b.css';\n.card {\n  padding: 8px;\n}";
        let css_ranges = compute_fold_ranges(css, LanguageId::Css);
        assert!(css_ranges.iter().any(|r| r.kind == FoldKind::Imports));
        assert!(
            css_ranges
                .iter()
                .any(|r| r.kind == FoldKind::Block && r.start_line == 3 && r.end_line == 5)
        );

        let md = "# Title\n\nIntro\n\n## Section\n\nBody";
        let md_ranges = compute_fold_ranges(md, LanguageId::Markdown);
        assert!(
            md_ranges.iter().any(|r| r.kind == FoldKind::MarkdownHeading
                && r.start_line == 1
                && r.end_line == 7)
        );
        assert!(
            md_ranges.iter().any(|r| r.kind == FoldKind::MarkdownHeading
                && r.start_line == 5
                && r.end_line == 7)
        );
    }

    #[test]
    fn folding_state_collapse_expand_selection_and_visibility() {
        let src = "class Svc {\n  a() {\n    return 1;\n  }\n  b() {\n    return 2;\n  }\n}";
        let mut state = FoldingState::compute_fold_ranges(src, LanguageId::TypeScript);
        assert!(!state.is_line_hidden(3));

        assert!(state.collapse(2));
        assert!(!state.is_line_hidden(2));
        assert!(state.is_line_hidden(3));
        assert!(state.is_line_hidden(4));
        assert!(!state.is_line_hidden(5));

        assert!(state.expand(2));
        assert!(!state.is_line_hidden(3));

        state.collapse_all();
        assert!(state.is_line_hidden(2));
        assert!(state.is_line_hidden(8));

        state.expand_all();
        assert!(!state.is_line_hidden(2));

        assert!(state.fold_selection(5, 7));
        assert!(state.is_line_hidden(6));
        assert!(state.is_line_hidden(7));
        assert!(!state.is_line_hidden(5));
    }

    #[test]
    fn folds_python_classes_functions_control_blocks_imports_and_docstrings() {
        let src = r#"import os
from pathlib import Path

# First comment line
# Second comment line

class Pipeline:
    """Line 1
    Line 2
    """

    def run(self, items):
        if items:
            for item in items:
                print(item)
        while False:
            break
        try:
            with open("a.txt") as f:
                data = f.read()
        except OSError:
            data = ""
        match data:
            case "":
                return 0
            case _:
                return 1
"#;
        let ranges = compute_fold_ranges(src, LanguageId::Python);
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Imports && r.start_line == 1 && r.end_line == 2),
            "expected import fold: {ranges:?}"
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Comment && r.start_line == 4 && r.end_line == 5),
            "expected # comment fold: {ranges:?}"
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Class && r.start_line == 7),
            "expected class fold: {ranges:?}"
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Comment && r.start_line == 8 && r.end_line == 10),
            "expected triple-quote docstring fold: {ranges:?}"
        );
        assert!(
            ranges
                .iter()
                .any(|r| r.kind == FoldKind::Function && r.start_line == 12),
            "expected def fold: {ranges:?}"
        );
        // Compound statements: if (13), for (14), while (16), try (18), with (19), match (23)
        for line in [13, 14, 16, 18, 19, 23] {
            assert!(
                ranges
                    .iter()
                    .any(|r| r.start_line == line && r.end_line > line),
                "expected fold starting at Python compound block line {line}: {ranges:?}"
            );
        }
    }
}
