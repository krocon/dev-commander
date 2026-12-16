//! Angular HTML template and inline `@Component` (`template:` / `styles:`) syntax highlighting.

#[cfg(test)]
mod tests;
mod tokenizer;

pub use tokenizer::{AngularTemplateState, tokenize_angular_template_line};

use crate::document::Document;
use crate::highlight::{
    HighlightSpan, Highlighter, LanguageId, LexState, TokenKind, tokenize_line,
};
use crate::postfix::detect_injected_languages;
use crate::read_only_encoding::SYNC_TREESITTER_MAX_BYTES;
use crate::treesitter::ts_highlight_line;
use tree_sitter::{Node, Point, Tree};

const MAX_LOOKBACK_LINES: usize = 512;

/// Kind of embedded language region inside an Angular component file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedRegionKind {
    AngularTemplate,
    Css,
}

/// Embedded string/template literal range inside a host TS/JS document (0-based rows & char cols).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedRegion {
    pub kind: EmbeddedRegionKind,
    /// Opening delimiter position (inclusive).
    pub start_row: usize,
    pub start_col: usize,
    /// First character inside the delimiter.
    pub content_start_row: usize,
    pub content_start_col: usize,
    /// Exclusive end of inner content (before closing delimiter).
    pub content_end_row: usize,
    pub content_end_col: usize,
    /// Exclusive end after closing delimiter.
    pub end_row: usize,
    pub end_col: usize,
}

/// Stateful per-viewport highlighter for inline Angular `@Component` regions and Angular HTML files.
pub struct AngularViewportHighlighter {
    regions: Vec<ActiveRegionState>,
    standalone_angular_html: Option<AngularTemplateState>,
}

struct ActiveRegionState {
    region: EmbeddedRegion,
    template_state: AngularTemplateState,
    css_state: LexState,
}

impl AngularViewportHighlighter {
    /// Initializes embedded Angular region states at `start_row` (0-based) for `visible_rows`.
    #[must_use]
    pub fn new(
        language: LanguageId,
        ts_tree: Option<&Tree>,
        doc: &Document,
        start_row: usize,
        visible_rows: usize,
    ) -> Self {
        let total_lines = doc.line_count();
        if total_lines == 0 || visible_rows == 0 {
            return Self {
                regions: Vec::new(),
                standalone_angular_html: None,
            };
        }
        let last_row = start_row
            .saturating_add(visible_rows.saturating_sub(1))
            .min(total_lines.saturating_sub(1));

        if language == LanguageId::Html {
            if is_angular_html_document(doc, start_row, last_row) {
                let lookback_start = start_row.saturating_sub(MAX_LOOKBACK_LINES);
                let mut state = AngularTemplateState::Text;
                for row in lookback_start..start_row {
                    let line = doc.line_text(row);
                    let (_, next) = tokenize_angular_template_line(&line, state, 0);
                    state = next;
                }
                return Self {
                    regions: Vec::new(),
                    standalone_angular_html: Some(state),
                };
            }
            return Self {
                regions: Vec::new(),
                standalone_angular_html: None,
            };
        }

        if !matches!(language, LanguageId::TypeScript | LanguageId::JavaScript) {
            return Self {
                regions: Vec::new(),
                standalone_angular_html: None,
            };
        }

        let found = if let Some(tree) = ts_tree {
            find_angular_regions_from_tree(tree, doc, start_row, last_row)
        } else if doc.len_bytes() <= SYNC_TREESITTER_MAX_BYTES {
            find_angular_regions_lexical(doc, language, start_row, last_row)
        } else {
            Vec::new()
        };

        let mut regions = Vec::with_capacity(found.len());
        for region in found {
            let mut template_state = AngularTemplateState::Text;
            let mut css_state = LexState::Normal;
            if start_row > region.content_start_row {
                let scan_from = region
                    .content_start_row
                    .max(start_row.saturating_sub(MAX_LOOKBACK_LINES));
                for row in scan_from..start_row {
                    let line = doc.line_text(row);
                    if let Some((slice, _)) = content_slice_for_row(&line, row, &region) {
                        match region.kind {
                            EmbeddedRegionKind::AngularTemplate => {
                                let (_, next) =
                                    tokenize_angular_template_line(slice, template_state, 0);
                                template_state = next;
                            }
                            EmbeddedRegionKind::Css => {
                                let (_, next) = tokenize_line(LanguageId::Css, slice, css_state);
                                css_state = next;
                            }
                        }
                    }
                }
            }
            regions.push(ActiveRegionState {
                region,
                template_state,
                css_state,
            });
        }

        Self {
            regions,
            standalone_angular_html: None,
        }
    }

    /// Advances internal state across a folded/skipped line so subsequent visible lines stay synced.
    pub fn skip_line(&mut self, line: &str, row: usize) {
        if let Some(state) = self.standalone_angular_html.as_mut() {
            let (_, next) = tokenize_angular_template_line(line, *state, 0);
            *state = next;
            return;
        }
        for active in &mut self.regions {
            if row < active.region.start_row || row > active.region.end_row {
                continue;
            }
            if let Some((slice, _)) = content_slice_for_row(line, row, &active.region) {
                match active.region.kind {
                    EmbeddedRegionKind::AngularTemplate => {
                        let (_, next) =
                            tokenize_angular_template_line(slice, active.template_state, 0);
                        active.template_state = next;
                    }
                    EmbeddedRegionKind::Css => {
                        let (_, next) = tokenize_line(LanguageId::Css, slice, active.css_state);
                        active.css_state = next;
                    }
                }
            }
        }
    }

    /// Highlights `line` at 0-based `row` using Tree-sitter baseline spans overlaid with embedded
    /// Angular template / CSS spans where applicable.
    pub fn highlight_ts_line(
        &mut self,
        ts_tree: &Tree,
        line: &str,
        row: usize,
        language: LanguageId,
    ) -> Vec<HighlightSpan> {
        if let Some(state) = self.standalone_angular_html.as_mut() {
            let (spans, next) = tokenize_angular_template_line(line, *state, 0);
            *state = next;
            return spans;
        }
        if !self
            .regions
            .iter()
            .any(|r| row >= r.region.start_row && row <= r.region.end_row)
        {
            return ts_highlight_line(ts_tree, line, row, language);
        }
        let base_spans = ts_highlight_line(ts_tree, line, row, language);
        self.overlay_regions_on_line(&base_spans, line, row)
    }

    /// Highlights `line` via the checkpoint lexer and overlays embedded Angular regions if active.
    pub fn highlight_lex_line(
        &mut self,
        highlighter: &Highlighter,
        line: &str,
        lex_state: LexState,
        row: usize,
    ) -> (Vec<HighlightSpan>, LexState) {
        let (raw_lex_spans, next_lex) =
            highlighter.highlight_line_clipped(line, lex_state, 0, usize::MAX);
        if let Some(state) = self.standalone_angular_html.as_mut() {
            let (spans, next) = tokenize_angular_template_line(line, *state, 0);
            *state = next;
            return (spans, next_lex);
        }
        if !self
            .regions
            .iter()
            .any(|r| row >= r.region.start_row && row <= r.region.end_row)
        {
            return (raw_lex_spans, next_lex);
        }
        (
            self.overlay_regions_on_line(&raw_lex_spans, line, row),
            next_lex,
        )
    }

    fn overlay_regions_on_line(
        &mut self,
        base_spans: &[HighlightSpan],
        line: &str,
        row: usize,
    ) -> Vec<HighlightSpan> {
        let line_len = line.chars().count();
        let mut exclusions: Vec<(usize, usize)> = Vec::new();
        let mut injected: Vec<HighlightSpan> = Vec::new();

        for active in &mut self.regions {
            let reg = active.region;
            if row < reg.start_row || row > reg.end_row {
                continue;
            }
            let excl_start = if row == reg.start_row {
                reg.start_col.min(line_len)
            } else {
                0
            };
            let excl_end = if row == reg.end_row {
                reg.end_col.min(line_len)
            } else {
                line_len
            };
            if excl_start < excl_end {
                exclusions.push((excl_start, excl_end));
            }

            if row == reg.start_row && reg.start_col < reg.content_start_col {
                let end = reg.content_start_col.min(line_len);
                if reg.start_col < end {
                    tokenizer::push_span(&mut injected, reg.start_col, end, TokenKind::String);
                }
            }

            if let Some((slice, start_col)) = content_slice_for_row(line, row, &reg) {
                match reg.kind {
                    EmbeddedRegionKind::AngularTemplate => {
                        let (spans, next) =
                            tokenize_angular_template_line(slice, active.template_state, start_col);
                        active.template_state = next;
                        injected.extend(spans);
                    }
                    EmbeddedRegionKind::Css => {
                        let (spans, next) = tokenize_line(LanguageId::Css, slice, active.css_state);
                        active.css_state = next;
                        for span in spans {
                            injected.push(HighlightSpan {
                                start_col: span.start_col.saturating_add(start_col),
                                end_col: span.end_col.saturating_add(start_col),
                                token_kind: span.token_kind,
                            });
                        }
                    }
                }
            }

            if row == reg.end_row && reg.content_end_col < reg.end_col {
                let start = reg.content_end_col.min(line_len);
                let end = reg.end_col.min(line_len);
                if start < end {
                    tokenizer::push_span(&mut injected, start, end, TokenKind::String);
                }
            }
        }

        exclusions.sort_by_key(|&(s, e)| (s, e));
        let mut out = Vec::with_capacity(base_spans.len() + injected.len());
        for span in base_spans {
            let mut cursor = span.start_col;
            for &(ex_s, ex_e) in &exclusions {
                if ex_e <= cursor {
                    continue;
                }
                if ex_s >= span.end_col {
                    break;
                }
                if ex_s > cursor {
                    out.push(HighlightSpan {
                        start_col: cursor,
                        end_col: ex_s,
                        token_kind: span.token_kind,
                    });
                }
                cursor = ex_e.min(span.end_col);
                if cursor >= span.end_col {
                    break;
                }
            }
            if cursor < span.end_col {
                out.push(HighlightSpan {
                    start_col: cursor,
                    end_col: span.end_col,
                    token_kind: span.token_kind,
                });
            }
        }
        out.extend(injected);
        out.sort_by_key(|s| (s.start_col, s.end_col));
        merge_adjacent_spans(out)
    }
}

fn merge_adjacent_spans(spans: Vec<HighlightSpan>) -> Vec<HighlightSpan> {
    let mut out: Vec<HighlightSpan> = Vec::with_capacity(spans.len());
    for span in spans {
        if span.start_col >= span.end_col || span.token_kind == TokenKind::Plain {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if last.end_col > span.start_col {
                continue;
            }
            if last.token_kind == span.token_kind && last.end_col == span.start_col {
                last.end_col = span.end_col;
                continue;
            }
        }
        out.push(span);
    }
    out
}

fn content_slice_for_row<'a>(
    line: &'a str,
    row: usize,
    region: &EmbeddedRegion,
) -> Option<(&'a str, usize)> {
    if row < region.content_start_row || row > region.content_end_row {
        return None;
    }
    let char_len = line.chars().count();
    let start_col = if row == region.content_start_row {
        region.content_start_col.min(char_len)
    } else {
        0
    };
    let end_col = if row == region.content_end_row {
        region.content_end_col.min(char_len)
    } else {
        char_len
    };
    if start_col >= end_col {
        return None;
    }
    let start_byte = char_col_to_byte(line, start_col);
    let end_byte = char_col_to_byte(line, end_col);
    Some((&line[start_byte..end_byte], start_col))
}

fn char_col_to_byte(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map_or(line.len(), |(byte_idx, _)| byte_idx)
}

fn byte_col_to_char(line: &str, byte_col: usize) -> usize {
    let mut safe = byte_col.min(line.len());
    while safe > 0 && !line.is_char_boundary(safe) {
        safe -= 1;
    }
    line[..safe].chars().count()
}

fn rope_node_text(node: Node<'_>, doc: &Document) -> String {
    let rope = doc.rope();
    let total = rope.len_bytes();
    let start = node.start_byte().min(total);
    let end = node.end_byte().clamp(start, total);
    if start >= end || end - start > 128 {
        return String::new();
    }
    rope.byte_slice(start..end).to_string()
}

fn is_component_decorator(decorator: Node<'_>, doc: &Document) -> bool {
    let mut cursor = decorator.walk();
    for child in decorator.named_children(&mut cursor) {
        if child.kind() == "call_expression"
            && let Some(func) = child.child_by_field_name("function")
        {
            let name = rope_node_text(func, doc);
            let trimmed = name.trim();
            return trimmed == "Component" || trimmed.ends_with(".Component");
        }
    }
    false
}

fn build_region_from_literal(
    node: Node<'_>,
    doc: &Document,
    kind: EmbeddedRegionKind,
) -> Option<EmbeddedRegion> {
    let start_pt = node.start_position();
    let end_pt = node.end_position();
    if start_pt.row >= doc.line_count() || end_pt.row >= doc.line_count() {
        return None;
    }
    let start_line = doc.line_text(start_pt.row);
    let end_line = doc.line_text(end_pt.row);
    let start_col = byte_col_to_char(&start_line, start_pt.column);
    let end_col = byte_col_to_char(&end_line, end_pt.column);
    let content_start_col = start_col.saturating_add(1);
    let content_end_col = end_col.saturating_sub(1);
    if start_pt.row == end_pt.row && content_start_col >= content_end_col {
        return None;
    }
    Some(EmbeddedRegion {
        kind,
        start_row: start_pt.row,
        start_col,
        content_start_row: start_pt.row,
        content_start_col,
        content_end_row: end_pt.row,
        content_end_col,
        end_row: end_pt.row,
        end_col,
    })
}

fn collect_component_regions(
    decorator: Node<'_>,
    doc: &Document,
    first_row: usize,
    last_row: usize,
    out: &mut Vec<EmbeddedRegion>,
) {
    if !is_component_decorator(decorator, doc) {
        return;
    }
    let mut dec_cursor = decorator.walk();
    let Some(call) = decorator
        .named_children(&mut dec_cursor)
        .find(|n| n.kind() == "call_expression")
    else {
        return;
    };
    let Some(args) = call.child_by_field_name("arguments") else {
        return;
    };
    let mut arg_cursor = args.walk();
    let Some(obj) = args
        .named_children(&mut arg_cursor)
        .find(|n| n.kind() == "object")
    else {
        return;
    };
    let mut pair_cursor = obj.walk();
    for child in obj.named_children(&mut pair_cursor) {
        if child.kind() != "pair"
            || child.end_position().row < first_row
            || child.start_position().row > last_row
        {
            continue;
        }
        let (Some(key), Some(value)) = (
            child.child_by_field_name("key"),
            child.child_by_field_name("value"),
        ) else {
            continue;
        };
        let raw_key = rope_node_text(key, doc);
        let key_name = raw_key
            .trim()
            .trim_matches(|c| c == '\'' || c == '"' || c == '`');
        match key_name {
            "template" => {
                if matches!(value.kind(), "template_string" | "string")
                    && let Some(region) =
                        build_region_from_literal(value, doc, EmbeddedRegionKind::AngularTemplate)
                {
                    out.push(region);
                }
            }
            "styles" => {
                if matches!(value.kind(), "template_string" | "string") {
                    if let Some(region) =
                        build_region_from_literal(value, doc, EmbeddedRegionKind::Css)
                    {
                        out.push(region);
                    }
                } else if value.kind() == "array" {
                    let mut arr_cursor = value.walk();
                    for item in value.named_children(&mut arr_cursor) {
                        if item.end_position().row < first_row
                            || item.start_position().row > last_row
                        {
                            continue;
                        }
                        if matches!(item.kind(), "template_string" | "string")
                            && let Some(region) =
                                build_region_from_literal(item, doc, EmbeddedRegionKind::Css)
                        {
                            out.push(region);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Finds all `@Component({ template, styles })` embedded regions overlapping `[first_row, last_row]`
/// in `O(log N + visible decorators)` using Tree-sitter range pruning.
#[must_use]
pub fn find_angular_regions_from_tree(
    ts_tree: &Tree,
    doc: &Document,
    first_row: usize,
    last_row: usize,
) -> Vec<EmbeddedRegion> {
    let mut regions = Vec::new();
    let mut cursor = ts_tree.root_node().walk();
    let target_start = Point::new(first_row, 0);
    let mut visit_children = true;

    loop {
        let node = cursor.node();
        let start = node.start_position();
        let end = node.end_position();

        if start.row > last_row {
            if cursor.goto_parent() {
                visit_children = false;
                continue;
            }
            break;
        }

        let overlaps = start.row <= last_row && end.row >= first_row;
        if visit_children && overlaps {
            if node.kind() == "decorator" {
                collect_component_regions(node, doc, first_row, last_row, &mut regions);
            } else if matches!(
                node.kind(),
                "program"
                    | "export_statement"
                    | "class_declaration"
                    | "abstract_class_declaration"
                    | "ambient_declaration"
                    | "statement_block"
                    | "module"
                    | "internal_module"
            ) && cursor.goto_first_child_for_point(target_start).is_some()
            {
                continue;
            }
        }

        if cursor.goto_next_sibling() {
            visit_children = true;
        } else if cursor.goto_parent() {
            visit_children = false;
        } else {
            break;
        }
    }

    regions.sort_by_key(|r| (r.start_row, r.start_col));
    regions
}

fn find_angular_regions_lexical(
    doc: &Document,
    language: LanguageId,
    first_row: usize,
    last_row: usize,
) -> Vec<EmbeddedRegion> {
    let text = doc.text();
    let injected = detect_injected_languages(&text, language);
    let mut regions = Vec::new();
    for span in injected {
        let kind = match span.language {
            LanguageId::Html => EmbeddedRegionKind::AngularTemplate,
            LanguageId::Css => EmbeddedRegionKind::Css,
            _ => continue,
        };
        let start_row = span.start_line.saturating_sub(1);
        let end_row = span.end_line.saturating_sub(1);
        if end_row < first_row || start_row > last_row {
            continue;
        }
        regions.push(EmbeddedRegion {
            kind,
            start_row,
            start_col: span.start_col.saturating_sub(1),
            content_start_row: start_row,
            content_start_col: span.start_col,
            content_end_row: end_row,
            content_end_col: span.end_col,
            end_row,
            end_col: span.end_col.saturating_add(1),
        });
    }
    regions
}

fn is_angular_html_document(doc: &Document, start_row: usize, last_row: usize) -> bool {
    if let Some(name) = doc
        .path()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
    {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".component.html")
            || lower.ends_with(".page.html")
            || lower.ends_with(".dialog.html")
            || lower.ends_with(".modal.html")
        {
            return true;
        }
    }
    let sample_start = start_row.saturating_sub(32);
    let sample_end = last_row
        .saturating_add(32)
        .min(doc.line_count().saturating_sub(1));
    for row in sample_start..=sample_end {
        let line = doc.line_text(row);
        if line.contains("{{")
            || line.contains("@if")
            || line.contains("@for")
            || line.contains("@switch")
            || line.contains("@defer")
            || line.contains("@let ")
            || line.contains("[attr.")
            || line.contains("[class.")
            || line.contains("[style.")
            || line.contains("]=")
            || line.contains(")=")
            || line.contains("*ng")
        {
            return true;
        }
    }
    false
}
