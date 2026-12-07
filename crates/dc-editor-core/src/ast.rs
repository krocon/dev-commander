//! Pure-Rust incremental structural AST engine for Dev Commander Super-Editor.
//!
//! Supports all 9 Stage-1 languages (`JavaScript`, `TypeScript`, `Rust`, `Sql`, `Html`, `Css`,
//! `Json`, `Xml`, `Markdown`) with zero C FFI dependencies so builds remain fast and deterministic
//! across macOS, Linux, and Windows.

use crate::highlight::LanguageId;
use crate::treesitter::{
    build_ast_children_from_ts, incremental_reparse_text, parse_with_tree_sitter,
    ts_selection_ancestors,
};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Structural AST node categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AstNodeKind {
    Document,
    Module,
    Class,
    Interface,
    Struct,
    Enum,
    Trait,
    Impl,
    Function,
    Method,
    Property,
    Variable,
    Constant,
    ImportGroup,
    Block,
    Statement,
    RuleSet,
    AtRule,
    SqlStatement,
    JsonObject,
    JsonArray,
    JsonPair,
    Tag,
    Heading,
    CodeFence,
    Comment,
}

/// Hierarchical structural AST node with 1-based lines, 0-based columns, and byte offsets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AstNode {
    pub id: usize,
    pub kind: AstNodeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// 1-based inclusive start line.
    pub start_line: usize,
    /// 1-based inclusive end line.
    pub end_line: usize,
    /// 0-based start column on `start_line`.
    pub start_col: usize,
    /// 0-based exclusive end column on `end_line`.
    pub end_col: usize,
    /// UTF-8 byte offset of the node start in the source text.
    pub start_byte: usize,
    /// UTF-8 byte offset of the node end (exclusive) in the source text.
    pub end_byte: usize,
    pub children: Vec<AstNode>,
}

/// Versioned syntax tree backed by incremental Tree-sitter (with structural fallback).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyntaxTree {
    pub language: LanguageId,
    pub version: u64,
    pub line_count: usize,
    pub root: AstNode,
    #[serde(skip)]
    pub(crate) line_hashes: Vec<u64>,
    #[serde(skip)]
    pub(crate) lines: Vec<String>,
    #[serde(skip)]
    pub(crate) ts_tree: Option<Arc<tree_sitter::Tree>>,
}

impl PartialEq for SyntaxTree {
    fn eq(&self, other: &Self) -> bool {
        self.language == other.language
            && self.version == other.version
            && self.line_count == other.line_count
            && self.root == other.root
    }
}

impl Eq for SyntaxTree {}

impl SyntaxTree {
    /// Returns the text of 1-based `line_number` without trailing line endings.
    pub fn line_text(&self, line_number: usize) -> Option<&str> {
        line_number
            .checked_sub(1)
            .and_then(|idx| self.lines.get(idx))
            .map(String::as_str)
    }

    /// Returns the deepest AST node containing 1-based `line_number`.
    pub fn deepest_node_at_line(&self, line_number: usize) -> &AstNode {
        find_deepest_node_at_line(&self.root, line_number)
    }
}

/// Semantic symbol kinds for the Structure / Outline tool window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SymbolKind {
    Module,
    Class,
    Interface,
    Struct,
    Enum,
    Trait,
    Impl,
    Function,
    Method,
    Property,
    Field,
    Constant,
    Variable,
    Selector,
    Table,
    Query,
    Tag,
    Key,
    Heading,
}

/// Hierarchical outline node displayed in the Structure tool window and breadcrumbs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolNode {
    pub kind: SymbolKind,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// 1-based start line.
    pub start_line: usize,
    /// 1-based end line.
    pub end_line: usize,
    pub children: Vec<SymbolNode>,
}

/// Nesting span for HTML/XML tag tree highlighting (up to 6 configurable depth levels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDepthSpan {
    pub tag_name: String,
    /// 1-based nesting depth clamped to `1..=max_depth` (max 6).
    pub depth: usize,
    /// 1-based start line.
    pub start_line: usize,
    /// 1-based end line.
    pub end_line: usize,
    /// 0-based start column on `start_line`.
    pub start_col: usize,
    /// 0-based end column on `end_line`.
    pub end_col: usize,
}

/// Inclusive-line, 1-based selection span used by `extend_selection` and `shrink_selection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionRange {
    /// 1-based start line.
    pub start_line: usize,
    /// 0-based start column (Unicode scalar count).
    pub start_col: usize,
    /// 1-based end line.
    pub end_line: usize,
    /// 0-based exclusive end column (Unicode scalar count).
    pub end_col: usize,
}

impl SelectionRange {
    pub fn new(start_line: usize, start_col: usize, end_line: usize, end_col: usize) -> Self {
        if (start_line, start_col) <= (end_line, end_col) {
            Self {
                start_line,
                start_col,
                end_line,
                end_col,
            }
        } else {
            Self {
                start_line: end_line,
                start_col: end_col,
                end_line: start_line,
                end_col: start_col,
            }
        }
    }

    fn contains(self, other: Self) -> bool {
        (self.start_line, self.start_col) <= (other.start_line, other.start_col)
            && (self.end_line, self.end_col) >= (other.end_line, other.end_col)
    }

    fn strictly_larger_than(self, other: Self) -> bool {
        self.contains(other) && self != other
    }
}

/// Same-symbol occurrence span returned by `highlight_occurrences`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceSpan {
    /// 1-based line number.
    pub line: usize,
    /// 0-based start column.
    pub start_col: usize,
    /// 0-based exclusive end column.
    pub end_col: usize,
    pub text: String,
}

/// Wrapper templates for `surround_with`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SurroundKind {
    TryCatch,
    IfBlock,
    Block,
    HtmlTag(String),
}

#[derive(Debug, Clone, Copy)]
struct LineSlice<'a> {
    line_number: usize,
    text: &'a str,
    start_byte: usize,
    end_byte: usize,
}

/// Parses `text` for `lang` into a version-1 structural `SyntaxTree`.
pub fn parse_syntax_tree(text: &str, lang: LanguageId) -> SyntaxTree {
    parse_syntax_tree_with_version(text, lang, 1)
}

fn parse_syntax_tree_with_version(text: &str, lang: LanguageId, version: u64) -> SyntaxTree {
    parse_syntax_tree_with_ts(text, lang, version, None)
}

fn parse_syntax_tree_with_ts(
    text: &str,
    lang: LanguageId,
    version: u64,
    preparsed_ts: Option<tree_sitter::Tree>,
) -> SyntaxTree {
    let slices = split_line_slices(text);
    let line_count = slices.len().max(1);
    let line_hashes: Vec<u64> = slices.iter().map(|s| hash_line(s.text)).collect();
    let lines: Vec<String> = slices.iter().map(|s| s.text.to_owned()).collect();

    let ts_tree = preparsed_ts.or_else(|| parse_with_tree_sitter(text, lang, None));

    let mut children = if let Some(ref ts) = ts_tree {
        build_ast_children_from_ts(ts, text, &lines, lang)
    } else {
        match lang {
            LanguageId::JavaScript | LanguageId::TypeScript | LanguageId::Java => {
                parse_js_ts(&slices, text)
            }
            LanguageId::Rust => parse_rust(&slices, text),
            LanguageId::Sql => parse_sql(&slices, text),
            LanguageId::Css => parse_css(&slices, text),
            LanguageId::Json => parse_json(&slices, text),
            LanguageId::Html | LanguageId::Svelte => parse_markup(&slices, text, true),
            LanguageId::Xml => parse_markup(&slices, text, false),
            LanguageId::Markdown => parse_markdown(&slices),
            _ => Vec::new(),
        }
    };

    let last_col = slices.last().map(|s| s.text.chars().count()).unwrap_or(0);
    let mut root = AstNode {
        id: 0,
        kind: AstNodeKind::Document,
        name: None,
        signature: None,
        start_line: 1,
        end_line: line_count,
        start_col: 0,
        end_col: last_col,
        start_byte: 0,
        end_byte: text.len(),
        children: std::mem::take(&mut children),
    };

    let mut next_id = 0_usize;
    assign_node_ids(&mut root, &mut next_id);

    SyntaxTree {
        language: lang,
        version,
        line_count,
        root,
        line_hashes,
        lines,
        ts_tree: ts_tree.map(Arc::new),
    }
}

/// Incrementally updates `tree` after an edit affecting lines `edit_start_line..=edit_end_line`.
///
/// Uses genuine Tree-sitter `Tree::edit` + incremental `Parser::parse` when a Tree-sitter grammar
/// is active, guaranteeing exact equivalence with `parse_syntax_tree(new_text, tree.language)`.
pub fn reparse_after_edit(
    tree: &SyntaxTree,
    new_text: &str,
    edit_start_line: usize,
    edit_end_line: usize,
) -> SyntaxTree {
    let next_version = tree.version.saturating_add(1);
    if let Some(ref old_ts) = tree.ts_tree
        && let Some(updated_ts) = incremental_reparse_text(
            old_ts,
            &tree.lines,
            tree.root.end_byte,
            new_text,
            edit_start_line,
            edit_end_line,
            tree.language,
        )
    {
        return parse_syntax_tree_with_ts(new_text, tree.language, next_version, Some(updated_ts));
    }

    let new_slices = split_line_slices(new_text);
    let new_line_count = new_slices.len().max(1);
    let new_hashes: Vec<u64> = new_slices.iter().map(|s| hash_line(s.text)).collect();

    let can_try_incremental = matches!(
        tree.language,
        LanguageId::JavaScript
            | LanguageId::TypeScript
            | LanguageId::Java
            | LanguageId::Rust
            | LanguageId::Css
    );

    if can_try_incremental && !tree.root.children.is_empty() && edit_start_line >= 1 {
        let line_delta = new_line_count as isize - tree.line_count as isize;
        let old_edit_end = edit_end_line.max(edit_start_line);

        let prefix_nodes: Vec<AstNode> = tree
            .root
            .children
            .iter()
            .take_while(|node| {
                node.end_line < edit_start_line
                    && lines_hashes_match(
                        &tree.line_hashes,
                        &new_hashes,
                        node.start_line,
                        node.end_line,
                        0,
                    )
            })
            .cloned()
            .collect();

        let suffix_raw: Vec<AstNode> = tree
            .root
            .children
            .iter()
            .rev()
            .take_while(|node| {
                node.start_line > old_edit_end
                    && lines_hashes_match(
                        &tree.line_hashes,
                        &new_hashes,
                        node.start_line,
                        node.end_line,
                        line_delta,
                    )
            })
            .cloned()
            .collect();

        if !prefix_nodes.is_empty() || !suffix_raw.is_empty() {
            let dirty_start = prefix_nodes.last().map(|n| n.end_line + 1).unwrap_or(1);
            let dirty_end = suffix_raw
                .last()
                .and_then(|n| shift_usize(n.start_line, line_delta))
                .map(|s| s.saturating_sub(1))
                .unwrap_or(new_line_count);

            if dirty_start <= dirty_end.saturating_add(1)
                && slice_is_brace_balanced(&new_slices, dirty_start, dirty_end)
            {
                let byte_offset_start = new_slices
                    .get(dirty_start.saturating_sub(1))
                    .map(|s| s.start_byte)
                    .unwrap_or(new_text.len());
                let byte_offset_end = if dirty_end >= dirty_start {
                    new_slices
                        .get(dirty_end.saturating_sub(1))
                        .map(|s| s.end_byte)
                        .unwrap_or(new_text.len())
                } else {
                    byte_offset_start
                };

                let middle_nodes = if dirty_start <= dirty_end
                    && byte_offset_start <= byte_offset_end
                {
                    let middle_text = &new_text[byte_offset_start..byte_offset_end];
                    let middle_tree = parse_syntax_tree_with_version(middle_text, tree.language, 1);
                    let line_shift = (dirty_start.saturating_sub(1)) as isize;
                    let byte_shift = byte_offset_start as isize;
                    middle_tree
                        .root
                        .children
                        .into_iter()
                        .map(|mut node| {
                            shift_node(&mut node, line_shift, byte_shift);
                            node
                        })
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };

                let mut suffix_nodes = Vec::with_capacity(suffix_raw.len());
                let old_bytes = tree.root.end_byte;
                let byte_delta = new_text.len() as isize - old_bytes as isize;
                for mut node in suffix_raw.into_iter().rev() {
                    shift_node(&mut node, line_delta, byte_delta);
                    suffix_nodes.push(node);
                }

                let mut combined = Vec::with_capacity(
                    prefix_nodes.len() + middle_nodes.len() + suffix_nodes.len(),
                );
                combined.extend(prefix_nodes);
                combined.extend(middle_nodes);
                combined.extend(suffix_nodes);

                let last_col = new_slices
                    .last()
                    .map(|s| s.text.chars().count())
                    .unwrap_or(0);
                let mut root = AstNode {
                    id: 0,
                    kind: AstNodeKind::Document,
                    name: None,
                    signature: None,
                    start_line: 1,
                    end_line: new_line_count,
                    start_col: 0,
                    end_col: last_col,
                    start_byte: 0,
                    end_byte: new_text.len(),
                    children: combined,
                };
                let mut next_id = 0_usize;
                assign_node_ids(&mut root, &mut next_id);

                return SyntaxTree {
                    language: tree.language,
                    version: next_version,
                    line_count: new_line_count,
                    root,
                    line_hashes: new_hashes,
                    lines: new_slices.iter().map(|s| s.text.to_owned()).collect(),
                    ts_tree: None,
                };
            }
        }
    }

    parse_syntax_tree_with_version(new_text, tree.language, next_version)
}

/// Extracts the hierarchical Structure / Outline symbol tree for `text` and `lang`.
pub fn extract_structure_outline(text: &str, lang: LanguageId) -> Vec<SymbolNode> {
    let tree = parse_syntax_tree(text, lang);
    extract_structure_from_tree(&tree)
}

/// Converts a parsed `SyntaxTree` into a hierarchical `Vec<SymbolNode>`.
pub fn extract_structure_from_tree(tree: &SyntaxTree) -> Vec<SymbolNode> {
    collect_symbols_from_nodes(&tree.root.children)
}

fn collect_symbols_from_nodes(nodes: &[AstNode]) -> Vec<SymbolNode> {
    let mut out = Vec::new();
    for node in nodes {
        let child_symbols = collect_symbols_from_nodes(&node.children);
        if let Some((kind, name)) = ast_node_to_symbol(node) {
            out.push(SymbolNode {
                kind,
                name,
                signature: node.signature.clone(),
                start_line: node.start_line,
                end_line: node.end_line,
                children: child_symbols,
            });
        } else {
            out.extend(child_symbols);
        }
    }
    out
}

fn ast_node_to_symbol(node: &AstNode) -> Option<(SymbolKind, String)> {
    let kind = match node.kind {
        AstNodeKind::Module => SymbolKind::Module,
        AstNodeKind::Class => SymbolKind::Class,
        AstNodeKind::Interface => SymbolKind::Interface,
        AstNodeKind::Struct => SymbolKind::Struct,
        AstNodeKind::Enum => SymbolKind::Enum,
        AstNodeKind::Trait => SymbolKind::Trait,
        AstNodeKind::Impl => SymbolKind::Impl,
        AstNodeKind::Function => SymbolKind::Function,
        AstNodeKind::Method => SymbolKind::Method,
        AstNodeKind::Property => SymbolKind::Property,
        AstNodeKind::Constant => SymbolKind::Constant,
        AstNodeKind::Variable => SymbolKind::Variable,
        AstNodeKind::RuleSet | AstNodeKind::AtRule => SymbolKind::Selector,
        AstNodeKind::SqlStatement => {
            let is_ddl = node
                .signature
                .as_deref()
                .is_some_and(|sig| sig.starts_with("CREATE") || sig.starts_with("ALTER"));
            if is_ddl {
                SymbolKind::Table
            } else {
                SymbolKind::Query
            }
        }
        AstNodeKind::Tag => SymbolKind::Tag,
        AstNodeKind::JsonPair => SymbolKind::Key,
        AstNodeKind::Heading => SymbolKind::Heading,
        AstNodeKind::Document
        | AstNodeKind::ImportGroup
        | AstNodeKind::Block
        | AstNodeKind::Statement
        | AstNodeKind::JsonObject
        | AstNodeKind::JsonArray
        | AstNodeKind::CodeFence
        | AstNodeKind::Comment => return None,
    };
    let name = node.name.clone()?;
    Some((kind, name))
}

/// Expands `selection` outward to the next enclosing AST scope (word -> line -> node -> parent -> document).
pub fn extend_selection(tree: &SyntaxTree, selection: SelectionRange) -> SelectionRange {
    let mut candidates = Vec::new();

    // Candidate 1: identifier word under cursor if selection is collapsed or inside a word.
    if selection.start_line == selection.end_line
        && let Some(line_text) = tree.line_text(selection.start_line)
        && let Some((word_start, word_end)) = word_bounds_at_col(line_text, selection.start_col)
    {
        let word_sel = SelectionRange::new(
            selection.start_line,
            word_start,
            selection.start_line,
            word_end,
        );
        if word_sel.strictly_larger_than(selection) {
            candidates.push(word_sel);
        }
    }

    // Candidate 2: trimmed non-whitespace content of the current line (plus full line when no TS tree).
    if selection.start_line == selection.end_line
        && let Some(line_text) = tree.line_text(selection.start_line)
    {
        let trimmed_start = line_text.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed_end = line_text.trim_end().chars().count();
        if trimmed_start < trimmed_end {
            let line_inner = SelectionRange::new(
                selection.start_line,
                trimmed_start,
                selection.start_line,
                trimmed_end,
            );
            if line_inner.strictly_larger_than(selection) {
                candidates.push(line_inner);
            }
        }
        if tree.ts_tree.is_none() {
            let full_line = SelectionRange::new(
                selection.start_line,
                0,
                selection.start_line,
                line_text.chars().count(),
            );
            if full_line.strictly_larger_than(selection) {
                candidates.push(full_line);
            }
        }
    }

    // Candidate 3..N: genuine Tree-sitter AST ancestors + structural AST nodes strictly containing `selection`.
    if let Some(ref ts) = tree.ts_tree {
        for range in ts_selection_ancestors(ts, &tree.lines, selection) {
            if range.strictly_larger_than(selection) {
                candidates.push(range);
            }
        }
    }
    collect_enclosing_ranges(&tree.root, selection, &mut candidates);

    candidates
        .into_iter()
        .min_by_key(|r| selection_span_score(*r))
        .unwrap_or(selection)
}

/// Shrinks `selection` inward to the largest child AST scope strictly contained within `selection`.
pub fn shrink_selection(tree: &SyntaxTree, selection: SelectionRange) -> SelectionRange {
    let mut candidates = Vec::new();
    collect_contained_ranges(&tree.root, selection, &mut candidates);

    if let Some(best) = candidates
        .into_iter()
        .max_by_key(|r| selection_span_score(*r))
    {
        return best;
    }

    // If no smaller AST node exists, shrink from full line to trimmed line or word.
    if selection.start_line == selection.end_line
        && let Some(line_text) = tree.line_text(selection.start_line)
    {
        let trimmed_start = line_text.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed_end = line_text.trim_end().chars().count();
        if trimmed_start < trimmed_end {
            let trimmed = SelectionRange::new(
                selection.start_line,
                trimmed_start,
                selection.start_line,
                trimmed_end,
            );
            if selection.strictly_larger_than(trimmed) {
                return trimmed;
            }
        }
        if let Some((ws, we)) = word_bounds_at_col(line_text, trimmed_start) {
            let word = SelectionRange::new(selection.start_line, ws, selection.start_line, we);
            if selection.strictly_larger_than(word) {
                return word;
            }
        }
    }

    // Collapse to caret at start of selection as final shrink step.
    SelectionRange::new(
        selection.start_line,
        selection.start_col,
        selection.start_line,
        selection.start_col,
    )
}

fn collect_enclosing_ranges(
    node: &AstNode,
    selection: SelectionRange,
    out: &mut Vec<SelectionRange>,
) {
    let range = SelectionRange::new(node.start_line, node.start_col, node.end_line, node.end_col);
    if range.strictly_larger_than(selection) {
        out.push(range);
    }
    if range.contains(selection) {
        for child in &node.children {
            collect_enclosing_ranges(child, selection, out);
        }
    }
}

fn collect_contained_ranges(
    node: &AstNode,
    selection: SelectionRange,
    out: &mut Vec<SelectionRange>,
) {
    let range = SelectionRange::new(node.start_line, node.start_col, node.end_line, node.end_col);
    if selection.strictly_larger_than(range) {
        out.push(range);
    }
    for child in &node.children {
        collect_contained_ranges(child, selection, out);
    }
}

fn selection_span_score(range: SelectionRange) -> (usize, usize) {
    let line_span = range.end_line.saturating_sub(range.start_line);
    let col_span = if line_span == 0 {
        range.end_col.saturating_sub(range.start_col)
    } else {
        range.end_col + 10_000
    };
    (line_span, col_span)
}

/// Moves the AST statement/block at 1-based `line` up past its previous sibling.
/// Returns `Some((updated_text, new_start_line))` or `None` if already at the top of its scope.
pub fn move_statement_up(text: &str, lang: LanguageId, line: usize) -> Option<(String, usize)> {
    move_statement(text, lang, line, true)
}

/// Moves the AST statement/block at 1-based `line` down past its next sibling.
/// Returns `Some((updated_text, new_start_line))` or `None` if already at the bottom of its scope.
pub fn move_statement_down(text: &str, lang: LanguageId, line: usize) -> Option<(String, usize)> {
    move_statement(text, lang, line, false)
}

fn move_statement(text: &str, lang: LanguageId, line: usize, up: bool) -> Option<(String, usize)> {
    let tree = parse_syntax_tree(text, lang);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if line == 0 || line > lines.len() {
        return None;
    }

    let (curr_range, swap_range) =
        find_sibling_swap_ranges(&tree.root, line, up).or_else(|| {
            let idx = line - 1;
            if up && idx > 0 {
                Some(((line, line), (line - 1, line - 1)))
            } else if !up && idx + 1 < lines.len() {
                Some(((line, line), (line + 1, line + 1)))
            } else {
                None
            }
        })?;

    let (first, second) = if up {
        (swap_range, curr_range)
    } else {
        (curr_range, swap_range)
    };

    if first.0 == 0 || second.1 > lines.len() || first.1 >= second.0 {
        return None;
    }

    let first_start = first.0 - 1;
    let first_end = first.1; // exclusive
    let second_start = second.0 - 1;
    let second_end = second.1; // exclusive

    let first_block: Vec<&str> = lines[first_start..first_end].to_vec();
    let between_block: Vec<&str> = lines[first_end..second_start].to_vec();
    let second_block: Vec<&str> = lines[second_start..second_end].to_vec();

    let mut rebuilt = Vec::with_capacity(lines.len());
    rebuilt.extend_from_slice(&lines[..first_start]);
    rebuilt.extend_from_slice(&second_block);
    rebuilt.extend_from_slice(&between_block);
    rebuilt.extend_from_slice(&first_block);
    rebuilt.extend_from_slice(&lines[second_end..]);
    lines = rebuilt;

    let new_line = if up {
        first.0
    } else {
        first.0 + second_block.len() + between_block.len()
    };

    Some((lines.join("\n"), new_line))
}

fn find_sibling_swap_ranges(
    parent: &AstNode,
    line: usize,
    up: bool,
) -> Option<((usize, usize), (usize, usize))> {
    for (idx, child) in parent.children.iter().enumerate() {
        if line >= child.start_line && line <= child.end_line {
            // Try deeper sibling container first if the cursor is strictly inside a child's body.
            if let Some(inner) = find_sibling_swap_ranges(child, line, up) {
                return Some(inner);
            }
            if up && idx > 0 {
                let prev = &parent.children[idx - 1];
                return Some((
                    (child.start_line, child.end_line),
                    (prev.start_line, prev.end_line),
                ));
            }
            if !up && idx + 1 < parent.children.len() {
                let next = &parent.children[idx + 1];
                return Some((
                    (child.start_line, child.end_line),
                    (next.start_line, next.end_line),
                ));
            }
            return None;
        }
    }
    None
}

/// Surrounds 1-based lines `start_line..=end_line` with a `SurroundKind` template.
pub fn surround_with(
    text: &str,
    start_line: usize,
    end_line: usize,
    kind: SurroundKind,
    indent_unit: &str,
) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() || start_line == 0 || start_line > lines.len() {
        return text.to_owned();
    }
    let s_idx = start_line.saturating_sub(1);
    let e_idx = end_line.max(start_line).min(lines.len()) - 1;

    let base_indent = lines[s_idx..=e_idx]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| leading_whitespace(l))
        .min_by_key(|ws| ws.len())
        .unwrap_or("");

    let mut out = Vec::with_capacity(lines.len() + 3);
    for line in &lines[..s_idx] {
        out.push((*line).to_owned());
    }

    let (open_line, close_line) = match kind {
        SurroundKind::TryCatch => (
            format!("{base_indent}try {{"),
            format!(
                "{base_indent}}} catch (err) {{\n{base_indent}{indent_unit}// handle error\n{base_indent}}}"
            ),
        ),
        SurroundKind::IfBlock => (
            format!("{base_indent}if (condition) {{"),
            format!("{base_indent}}}"),
        ),
        SurroundKind::Block => (format!("{base_indent}{{"), format!("{base_indent}}}")),
        SurroundKind::HtmlTag(ref tag) => {
            let safe_tag = tag.trim();
            let tag_name = if safe_tag.is_empty() { "div" } else { safe_tag };
            (
                format!("{base_indent}<{tag_name}>"),
                format!("{base_indent}</{tag_name}>"),
            )
        }
    };

    out.push(open_line);
    for line in &lines[s_idx..=e_idx] {
        if line.trim().is_empty() {
            out.push(String::new());
        } else {
            let stripped = line.strip_prefix(base_indent).unwrap_or(line);
            out.push(format!("{base_indent}{indent_unit}{stripped}"));
        }
    }
    out.push(close_line);

    for line in &lines[e_idx + 1..] {
        out.push((*line).to_owned());
    }

    out.join("\n")
}

/// Auto-indents 1-based lines `start_line..=end_line` according to structural nesting depth.
pub fn auto_indent_lines(
    text: &str,
    lang: LanguageId,
    start_line: usize,
    end_line: usize,
    indent_unit: &str,
) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() {
        return String::new();
    }
    let s_idx = start_line
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));
    let e_idx = end_line
        .max(start_line)
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));

    let is_markup = matches!(
        lang,
        LanguageId::Html | LanguageId::Xml | LanguageId::Svelte
    );
    let mut depth = 0_usize;
    let mut result = Vec::with_capacity(lines.len());

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let leading_close = if is_markup {
            usize::from(trimmed.starts_with("</"))
        } else {
            count_leading_closers(trimmed)
        };
        let effective_depth = depth.saturating_sub(leading_close);

        if idx >= s_idx && idx <= e_idx {
            if trimmed.is_empty() {
                result.push(String::new());
            } else {
                result.push(format!("{}{trimmed}", indent_unit.repeat(effective_depth)));
            }
        } else {
            result.push((*line).to_owned());
        }

        if is_markup {
            depth = next_markup_depth(
                depth,
                trimmed,
                matches!(lang, LanguageId::Html | LanguageId::Svelte),
            );
        } else {
            depth = next_brace_depth(depth, trimmed);
        }
    }

    result.join("\n")
}

/// Finds all whole-word occurrences of the symbol at 1-based `line`, 0-based `col`,
/// ignoring occurrences inside strings and comments.
pub fn highlight_occurrences(
    text: &str,
    lang: LanguageId,
    line: usize,
    col: usize,
) -> Vec<OccurrenceSpan> {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(target_line) = line.checked_sub(1).and_then(|idx| lines.get(idx)) else {
        return Vec::new();
    };
    let clean_target = target_line.trim_end_matches('\r');
    let Some((ws, we)) = word_bounds_at_col(clean_target, col) else {
        return Vec::new();
    };
    let target: String = clean_target.chars().skip(ws).take(we - ws).collect();
    if target.is_empty() {
        return Vec::new();
    }

    let target_chars: Vec<char> = target.chars().collect();
    let target_len = target_chars.len();
    let mut occurrences = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in lines.iter().enumerate() {
        let clean = raw_line.trim_end_matches('\r');
        let chars: Vec<char> = clean.chars().collect();
        let len = chars.len();
        let mut i = 0;

        while i < len {
            if in_block_comment {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }

            if chars[i] == '/' && i + 1 < len && chars[i + 1] == '/' {
                break;
            }
            if lang == LanguageId::Sql && chars[i] == '-' && i + 1 < len && chars[i + 1] == '-' {
                break;
            }
            if chars[i] == '/' && i + 1 < len && chars[i + 1] == '*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
            if chars[i] == '"'
                || (chars[i] == '`'
                    && matches!(lang, LanguageId::JavaScript | LanguageId::TypeScript))
                || (chars[i] == '\'' && lang != LanguageId::Rust)
            {
                let quote = chars[i];
                i += 1;
                while i < len {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if chars[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }

            if is_ident_char(chars[i]) {
                let start = i;
                while i < len && is_ident_char(chars[i]) {
                    i += 1;
                }
                if i - start == target_len && chars[start..i] == target_chars[..] {
                    occurrences.push(OccurrenceSpan {
                        line: idx + 1,
                        start_col: start,
                        end_col: i,
                        text: target.clone(),
                    });
                }
                continue;
            }
            i += 1;
        }
    }

    occurrences
}

/// Extracts HTML/XML tag nesting depth spans up to `max_depth` (clamped to `1..=6`).
pub fn extract_tag_tree_spans(text: &str, lang: LanguageId, max_depth: usize) -> Vec<TagDepthSpan> {
    if !matches!(
        lang,
        LanguageId::Html
            | LanguageId::Xml
            | LanguageId::Svelte
            | LanguageId::TypeScript
            | LanguageId::JavaScript
    ) {
        return Vec::new();
    }
    let clamped_max = max_depth.clamp(1, 6);
    let slices = split_line_slices(text);
    let html_voids = lang != LanguageId::Xml;
    let nodes = parse_markup(&slices, text, html_voids);
    let mut out = Vec::new();
    collect_tag_depth_spans(&nodes, 1, clamped_max, &mut out);
    out
}

fn collect_tag_depth_spans(
    nodes: &[AstNode],
    depth: usize,
    max_depth: usize,
    out: &mut Vec<TagDepthSpan>,
) {
    for node in nodes {
        if node.kind == AstNodeKind::Tag
            && let Some(tag_name) = &node.name
        {
            out.push(TagDepthSpan {
                tag_name: tag_name.clone(),
                depth: depth.min(max_depth),
                start_line: node.start_line,
                end_line: node.end_line,
                start_col: node.start_col,
                end_col: node.end_col,
            });
            collect_tag_depth_spans(&node.children, depth + 1, max_depth, out);
        }
    }
}

// ---------------------------------------------------------------------------
// Language Parsers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct BraceSpan {
    open_line: usize,
    open_col: usize,
    open_byte: usize,
    close_line: usize,
    close_col: usize,
    close_byte: usize,
}

/// Scans `{ ... }` pairs ignoring strings and comments.
fn scan_brace_pairs(text: &str, lang: LanguageId) -> Vec<BraceSpan> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut stack: Vec<(usize, usize, usize)> = Vec::new();
    let mut pairs = Vec::new();
    let mut line = 1_usize;
    let mut col = 0_usize;
    let mut i = 0_usize;

    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut string_quote: Option<u8> = None;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            col = 0;
            in_line_comment = false;
            i += 1;
            continue;
        }

        if in_line_comment {
            i += 1;
            col += 1;
            continue;
        }

        if in_block_comment {
            if b == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                col += 2;
            } else {
                i += 1;
                col += 1;
            }
            continue;
        }

        if let Some(q) = string_quote {
            if b == b'\\' && i + 1 < len {
                let next = bytes[i + 1];
                if next == b'\n' {
                    line += 1;
                    col = 0;
                } else {
                    col += 2;
                }
                i += 2;
                continue;
            }
            if b == q {
                string_quote = None;
            }
            i += 1;
            col += 1;
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            col += 2;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            col += 2;
            continue;
        }

        if b == b'"'
            || (b == b'`' && matches!(lang, LanguageId::JavaScript | LanguageId::TypeScript))
            || (b == b'\'' && (lang != LanguageId::Rust || is_rust_char_literal_bytes(bytes, i)))
        {
            string_quote = Some(b);
            i += 1;
            col += 1;
            continue;
        }

        if b == b'{' {
            stack.push((line, col, i));
        } else if b == b'}'
            && let Some((open_line, open_col, open_byte)) = stack.pop()
        {
            pairs.push(BraceSpan {
                open_line,
                open_col,
                open_byte,
                close_line: line,
                close_col: col + 1,
                close_byte: i + 1,
            });
        }

        i += 1;
        col += 1;
    }

    pairs.sort_by_key(|p| (p.open_byte, std::cmp::Reverse(p.close_byte)));
    pairs
}

fn is_rust_char_literal_bytes(bytes: &[u8], idx: usize) -> bool {
    if idx + 2 < bytes.len() && bytes[idx + 1] != b'\\' && bytes[idx + 2] == b'\'' {
        return true;
    }
    if idx + 3 < bytes.len() && bytes[idx + 1] == b'\\' && bytes[idx + 3] == b'\'' {
        return true;
    }
    false
}

fn parse_js_ts(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let brace_pairs = scan_brace_pairs(text, LanguageId::TypeScript);
    let mut raw_nodes = Vec::new();
    let mut used_brace_indices = vec![false; brace_pairs.len()];

    for slice in slices {
        let trimmed = slice.text.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }

        if let Some((kind, name, signature, expects_block)) = classify_js_ts_decl(trimmed) {
            let brace_idx = if expects_block {
                find_brace_for_decl(&brace_pairs, &used_brace_indices, slice.line_number, slices)
            } else {
                None
            };

            let (end_line, end_col, end_byte) = if let Some(bi) = brace_idx {
                used_brace_indices[bi] = true;
                let pair = brace_pairs[bi];
                (pair.close_line, pair.close_col, pair.close_byte)
            } else {
                (
                    slice.line_number,
                    slice.text.chars().count(),
                    slice.end_byte,
                )
            };

            let start_col = leading_whitespace(slice.text).chars().count();
            raw_nodes.push(AstNode {
                id: 0,
                kind,
                name: Some(name),
                signature,
                start_line: slice.line_number,
                end_line,
                start_col,
                end_col,
                start_byte: slice.start_byte + leading_whitespace(slice.text).len(),
                end_byte,
                children: Vec::new(),
            });
        }
    }

    // Add remaining multi-line generic blocks (if / for / switch / try / etc.)
    for (idx, pair) in brace_pairs.iter().enumerate() {
        if used_brace_indices[idx] || pair.close_line <= pair.open_line {
            continue;
        }
        raw_nodes.push(AstNode {
            id: 0,
            kind: AstNodeKind::Block,
            name: None,
            signature: None,
            start_line: pair.open_line,
            end_line: pair.close_line,
            start_col: pair.open_col,
            end_col: pair.close_col,
            start_byte: pair.open_byte,
            end_byte: pair.close_byte,
            children: Vec::new(),
        });
    }

    let mut nested = nest_by_byte_span(raw_nodes);
    promote_methods_inside_types(&mut nested);
    nested
}

fn promote_methods_inside_types(nodes: &mut [AstNode]) {
    for node in nodes {
        let is_type_container = matches!(
            node.kind,
            AstNodeKind::Class | AstNodeKind::Interface | AstNodeKind::Impl | AstNodeKind::Trait
        );
        if is_type_container {
            for child in &mut node.children {
                if child.kind == AstNodeKind::Function {
                    child.kind = AstNodeKind::Method;
                }
            }
        }
        promote_methods_inside_types(&mut node.children);
    }
}

fn classify_js_ts_decl(trimmed: &str) -> Option<(AstNodeKind, String, Option<String>, bool)> {
    let rest = strip_js_ts_modifiers(trimmed);

    if let Some(after) = strip_keyword(rest, "class") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Class,
            name.to_owned(),
            Some("class".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "interface") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Interface,
            name.to_owned(),
            Some("interface".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "enum") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Enum,
            name.to_owned(),
            Some("enum".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "namespace") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Module,
            name.to_owned(),
            Some("namespace".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "type") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Interface,
            name.to_owned(),
            Some("type".to_owned()),
            trimmed.contains('{'),
        ));
    }
    if let Some(after) = strip_keyword(rest, "function") {
        let after_star = after
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(after)
            .trim_start();
        let name = take_ident(after_star)?;
        let sig = extract_paren_signature(after_star);
        return Some((AstNodeKind::Function, name.to_owned(), sig, true));
    }

    // Arrow function or const/let/var declaration
    for kw in ["const", "let", "var"] {
        if let Some(after) = strip_keyword(rest, kw) {
            let name = take_ident(after)?;
            let is_arrow = after.contains("=>");
            let has_brace = trimmed.contains('{');
            let kind = if is_arrow {
                AstNodeKind::Function
            } else if kw == "const" {
                AstNodeKind::Constant
            } else {
                AstNodeKind::Variable
            };
            let sig = if is_arrow {
                extract_paren_signature(after).or_else(|| Some("() =>".to_owned()))
            } else {
                Some(kw.to_owned())
            };
            return Some((kind, name.to_owned(), sig, has_brace));
        }
    }

    // Class / interface method: `name(args): Ret {` or `constructor(...) {`
    if !starts_with_control_keyword(rest)
        && let Some(name) = take_ident(rest)
    {
        let after_name = rest[name.len()..].trim_start();
        let after_generics = skip_angle_generics(after_name).trim_start();
        if after_generics.starts_with('(') && (trimmed.contains('{') || trimmed.ends_with(';')) {
            let sig = extract_paren_signature(after_generics);
            return Some((
                AstNodeKind::Method,
                name.to_owned(),
                sig,
                trimmed.contains('{'),
            ));
        }
    }

    None
}

fn parse_rust(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let brace_pairs = scan_brace_pairs(text, LanguageId::Rust);
    let mut raw_nodes = Vec::new();
    let mut used_brace_indices = vec![false; brace_pairs.len()];

    for slice in slices {
        let trimmed = slice.text.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with('*')
        {
            continue;
        }

        if let Some((kind, name, signature, expects_block)) = classify_rust_decl(trimmed) {
            let brace_idx = if expects_block {
                find_brace_for_decl(&brace_pairs, &used_brace_indices, slice.line_number, slices)
            } else {
                None
            };

            let (end_line, end_col, end_byte) = if let Some(bi) = brace_idx {
                used_brace_indices[bi] = true;
                let pair = brace_pairs[bi];
                (pair.close_line, pair.close_col, pair.close_byte)
            } else {
                (
                    slice.line_number,
                    slice.text.chars().count(),
                    slice.end_byte,
                )
            };

            let start_col = leading_whitespace(slice.text).chars().count();
            raw_nodes.push(AstNode {
                id: 0,
                kind,
                name: Some(name),
                signature,
                start_line: slice.line_number,
                end_line,
                start_col,
                end_col,
                start_byte: slice.start_byte + leading_whitespace(slice.text).len(),
                end_byte,
                children: Vec::new(),
            });
        }
    }

    for (idx, pair) in brace_pairs.iter().enumerate() {
        if used_brace_indices[idx] || pair.close_line <= pair.open_line {
            continue;
        }
        raw_nodes.push(AstNode {
            id: 0,
            kind: AstNodeKind::Block,
            name: None,
            signature: None,
            start_line: pair.open_line,
            end_line: pair.close_line,
            start_col: pair.open_col,
            end_col: pair.close_col,
            start_byte: pair.open_byte,
            end_byte: pair.close_byte,
            children: Vec::new(),
        });
    }

    let mut nested = nest_by_byte_span(raw_nodes);
    promote_methods_inside_types(&mut nested);
    nested
}

fn classify_rust_decl(trimmed: &str) -> Option<(AstNodeKind, String, Option<String>, bool)> {
    let rest = strip_rust_modifiers(trimmed);

    if let Some(after) = strip_keyword(rest, "mod") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Module,
            name.to_owned(),
            Some("mod".to_owned()),
            !trimmed.ends_with(';'),
        ));
    }
    if let Some(after) = strip_keyword(rest, "struct") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Struct,
            name.to_owned(),
            Some("struct".to_owned()),
            !trimmed.ends_with(';'),
        ));
    }
    if let Some(after) = strip_keyword(rest, "enum") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Enum,
            name.to_owned(),
            Some("enum".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "trait") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Trait,
            name.to_owned(),
            Some("trait".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "impl") {
        let header = after
            .split('{')
            .next()
            .unwrap_or(after)
            .split("where")
            .next()
            .unwrap_or(after)
            .trim();
        let cleaned = skip_angle_generics(header).trim();
        let name = if cleaned.is_empty() {
            "impl".to_owned()
        } else {
            cleaned.to_owned()
        };
        return Some((AstNodeKind::Impl, name, Some("impl".to_owned()), true));
    }
    if let Some(after) = strip_keyword(rest, "fn") {
        let name = take_ident(after)?;
        let after_name = &after[name.len()..];
        let sig = extract_paren_signature(skip_angle_generics(after_name));
        let expects_block = !trimmed.ends_with(';');
        return Some((AstNodeKind::Function, name.to_owned(), sig, expects_block));
    }
    if let Some(after) = strip_keyword(rest, "const") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Constant,
            name.to_owned(),
            Some("const".to_owned()),
            false,
        ));
    }
    if let Some(after) = strip_keyword(rest, "static") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Constant,
            name.to_owned(),
            Some("static".to_owned()),
            false,
        ));
    }
    if let Some(after) = strip_keyword(rest, "type") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Interface,
            name.to_owned(),
            Some("type".to_owned()),
            false,
        ));
    }

    None
}

fn parse_css(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let brace_pairs = scan_brace_pairs(text, LanguageId::Css);
    let mut raw_nodes = Vec::new();

    for pair in brace_pairs {
        let Some(open_slice) = slices.get(pair.open_line.saturating_sub(1)) else {
            continue;
        };
        let header = open_slice
            .text
            .split('{')
            .next()
            .unwrap_or(open_slice.text)
            .trim();
        let label = if header.is_empty() && pair.open_line > 1 {
            slices
                .get(pair.open_line - 2)
                .map(|s| s.text.trim())
                .unwrap_or("rule")
        } else if header.is_empty() {
            "rule"
        } else {
            header
        };

        let is_at_rule = label.starts_with('@');
        let start_col = leading_whitespace(open_slice.text).chars().count();
        raw_nodes.push(AstNode {
            id: 0,
            kind: if is_at_rule {
                AstNodeKind::AtRule
            } else {
                AstNodeKind::RuleSet
            },
            name: Some(label.to_owned()),
            signature: Some(if is_at_rule {
                "at-rule".to_owned()
            } else {
                "selector".to_owned()
            }),
            start_line: pair.open_line,
            end_line: pair.close_line,
            start_col,
            end_col: pair.close_col,
            start_byte: open_slice.start_byte + leading_whitespace(open_slice.text).len(),
            end_byte: pair.close_byte,
            children: Vec::new(),
        });
    }

    nest_by_byte_span(raw_nodes)
}

fn parse_sql(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut statements = Vec::new();
    let mut stmt_start: Option<usize> = None;
    let mut i = 0;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut quote: Option<u8> = None;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            in_line_comment = false;
            i += 1;
            continue;
        }
        if in_line_comment {
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                if i + 1 < len && bytes[i + 1] == q {
                    i += 2;
                    continue;
                }
                quote = None;
            }
            i += 1;
            continue;
        }

        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'\'' || b == b'"' {
            if stmt_start.is_none() {
                stmt_start = Some(i);
            }
            quote = Some(b);
            i += 1;
            continue;
        }

        if stmt_start.is_none() && !b.is_ascii_whitespace() && b != b';' {
            stmt_start = Some(i);
        }

        if b == b';'
            && let Some(start) = stmt_start.take()
        {
            statements.push((start, i + 1));
        }
        i += 1;
    }
    if let Some(start) = stmt_start {
        let trimmed_end = text[start..].trim_end().len() + start;
        if trimmed_end > start {
            statements.push((start, trimmed_end));
        }
    }

    let mut nodes = Vec::new();
    for (start_byte, end_byte) in statements {
        let snippet = text[start_byte..end_byte].trim();
        if snippet.is_empty() {
            continue;
        }
        let (start_line, start_col) = byte_to_line_col(slices, start_byte);
        let (end_line, end_col) = byte_to_line_col(slices, end_byte.saturating_sub(1));
        let (name, signature) = summarize_sql_statement(snippet);
        nodes.push(AstNode {
            id: 0,
            kind: AstNodeKind::SqlStatement,
            name: Some(name),
            signature: Some(signature),
            start_line,
            end_line,
            start_col,
            end_col: end_col + 1,
            start_byte,
            end_byte,
            children: Vec::new(),
        });
    }
    nodes
}

fn summarize_sql_statement(snippet: &str) -> (String, String) {
    let tokens: Vec<&str> = snippet
        .split(|c: char| c.is_whitespace() || c == '(' || c == ';' || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return ("SQL".to_owned(), "SQL".to_owned());
    }
    let upper: Vec<String> = tokens.iter().map(|t| t.to_ascii_uppercase()).collect();
    let first = upper[0].as_str();

    if first == "CREATE" || first == "ALTER" || first == "DROP" {
        let mut idx = 1;
        if upper.get(idx).map(String::as_str) == Some("OR")
            && upper.get(idx + 1).map(String::as_str) == Some("REPLACE")
        {
            idx += 2;
        }
        if matches!(
            upper.get(idx).map(String::as_str),
            Some("TEMP" | "TEMPORARY" | "UNIQUE" | "MATERIALIZED")
        ) {
            idx += 1;
        }
        let object_kind = upper.get(idx).map(String::as_str).unwrap_or("OBJECT");
        idx += 1;
        if upper.get(idx).map(String::as_str) == Some("IF") {
            while idx < upper.len() && matches!(upper[idx].as_str(), "IF" | "NOT" | "EXISTS") {
                idx += 1;
            }
        }
        let obj_name = tokens
            .get(idx)
            .copied()
            .unwrap_or("unnamed")
            .trim_matches(['"', '`', '[', ']']);
        return (obj_name.to_owned(), format!("{first} {object_kind}"));
    }

    if first == "INSERT" {
        let table = tokens
            .iter()
            .position(|t| t.eq_ignore_ascii_case("INTO"))
            .and_then(|pos| tokens.get(pos + 1))
            .copied()
            .unwrap_or("table");
        return (format!("INSERT {table}"), "INSERT".to_owned());
    }
    if first == "UPDATE" {
        let table = tokens.get(1).copied().unwrap_or("table");
        return (format!("UPDATE {table}"), "UPDATE".to_owned());
    }
    if first == "DELETE" {
        let table = tokens
            .iter()
            .position(|t| t.eq_ignore_ascii_case("FROM"))
            .and_then(|pos| tokens.get(pos + 1))
            .copied()
            .unwrap_or("table");
        return (format!("DELETE {table}"), "DELETE".to_owned());
    }
    if first == "WITH" {
        let cte = tokens.get(1).copied().unwrap_or("cte");
        return (format!("WITH {cte}"), "CTE".to_owned());
    }
    if first == "SELECT" {
        let table = tokens
            .iter()
            .position(|t| t.eq_ignore_ascii_case("FROM"))
            .and_then(|pos| tokens.get(pos + 1))
            .copied();
        let name = match table {
            Some(t) => format!("SELECT FROM {t}"),
            None => "SELECT".to_owned(),
        };
        return (name, "SELECT".to_owned());
    }

    (first.to_owned(), first.to_owned())
}

fn parse_json(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    struct JsonContainer {
        kind: AstNodeKind,
        start_line: usize,
        start_col: usize,
        start_byte: usize,
        pending_key: Option<(String, usize, usize, usize)>,
        children: Vec<AstNode>,
    }

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut stack: Vec<JsonContainer> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    let mut i = 0;

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // JSONC comments
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        if b == b'{' || b == b'[' {
            let (line, col) = byte_to_line_col(slices, i);
            stack.push(JsonContainer {
                kind: if b == b'{' {
                    AstNodeKind::JsonObject
                } else {
                    AstNodeKind::JsonArray
                },
                start_line: line,
                start_col: col,
                start_byte: i,
                pending_key: None,
                children: Vec::new(),
            });
            i += 1;
            continue;
        }

        if b == b'}' || b == b']' {
            if let Some(container) = stack.pop() {
                let (end_line, end_col) = byte_to_line_col(slices, i);
                let container_sig = if container.kind == AstNodeKind::JsonObject {
                    format!("{{{}}}", container.children.len())
                } else {
                    format!("[{}]", container.children.len())
                };
                if let Some(parent) = stack.last_mut() {
                    if let Some((key, k_line, k_col, k_byte)) = parent.pending_key.take() {
                        parent.children.push(AstNode {
                            id: 0,
                            kind: AstNodeKind::JsonPair,
                            name: Some(key),
                            signature: Some(container_sig),
                            start_line: k_line,
                            end_line,
                            start_col: k_col,
                            end_col: end_col + 1,
                            start_byte: k_byte,
                            end_byte: i + 1,
                            children: container.children,
                        });
                    } else {
                        parent.children.push(AstNode {
                            id: 0,
                            kind: container.kind,
                            name: None,
                            signature: Some(container_sig),
                            start_line: container.start_line,
                            end_line,
                            start_col: container.start_col,
                            end_col: end_col + 1,
                            start_byte: container.start_byte,
                            end_byte: i + 1,
                            children: container.children,
                        });
                    }
                } else {
                    roots.push(AstNode {
                        id: 0,
                        kind: container.kind,
                        name: None,
                        signature: Some(container_sig),
                        start_line: container.start_line,
                        end_line,
                        start_col: container.start_col,
                        end_col: end_col + 1,
                        start_byte: container.start_byte,
                        end_byte: i + 1,
                        children: container.children,
                    });
                }
            }
            i += 1;
            continue;
        }

        if b == b'"' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            let content_end = if closed {
                i.saturating_sub(1).max(start + 1)
            } else {
                i
            };
            let raw_str = &text[start + 1..content_end];
            let mut look = i;
            while look < len && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            if look < len && bytes[look] == b':' {
                let (line, col) = byte_to_line_col(slices, start);
                if let Some(parent) = stack.last_mut()
                    && parent.kind == AstNodeKind::JsonObject
                {
                    parent.pending_key = Some((raw_str.to_owned(), line, col, start));
                }
                i = look + 1;
            } else if let Some(parent) = stack.last_mut()
                && let Some((key, k_line, k_col, k_byte)) = parent.pending_key.take()
            {
                let (end_line, end_col) = byte_to_line_col(slices, i.saturating_sub(1));
                parent.children.push(AstNode {
                    id: 0,
                    kind: AstNodeKind::JsonPair,
                    name: Some(key),
                    signature: Some("string".to_owned()),
                    start_line: k_line,
                    end_line,
                    start_col: k_col,
                    end_col: end_col + 1,
                    start_byte: k_byte,
                    end_byte: i,
                    children: Vec::new(),
                });
            }
            continue;
        }

        // Primitive value after a pending object key (number, boolean, null)
        if b != b',' && b != b':' {
            let start = i;
            while i < len && !matches!(bytes[i], b',' | b'}' | b']' | b'\n' | b'\r') {
                i += 1;
            }
            let val = text[start..i].trim();
            if !val.is_empty()
                && let Some(parent) = stack.last_mut()
                && let Some((key, k_line, k_col, k_byte)) = parent.pending_key.take()
            {
                let (end_line, end_col) = byte_to_line_col(slices, i.saturating_sub(1));
                parent.children.push(AstNode {
                    id: 0,
                    kind: AstNodeKind::JsonPair,
                    name: Some(key),
                    signature: Some(val.to_owned()),
                    start_line: k_line,
                    end_line,
                    start_col: k_col,
                    end_col: end_col + 1,
                    start_byte: k_byte,
                    end_byte: i,
                    children: Vec::new(),
                });
            }
            continue;
        }

        i += 1;
    }

    roots
}

fn parse_markup(slices: &[LineSlice<'_>], text: &str, html_void_elements: bool) -> Vec<AstNode> {
    struct OpenTag {
        name: String,
        signature: Option<String>,
        start_line: usize,
        start_col: usize,
        start_byte: usize,
        children: Vec<AstNode>,
    }

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut stack: Vec<OpenTag> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    let mut i = 0;

    while i < len {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }

        // HTML/XML comment <!-- ... -->
        if text[i..].starts_with("<!--") {
            let close = text[i + 4..]
                .find("-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(len);
            i = close;
            continue;
        }
        // CDATA <![CDATA[ ... ]]>
        if text[i..].starts_with("<![CDATA[") {
            let close = text[i + 9..]
                .find("]]>")
                .map(|p| i + 9 + p + 3)
                .unwrap_or(len);
            i = close;
            continue;
        }
        // Processing instruction <?...?> or doctype <!...>
        if i + 1 < len && (bytes[i + 1] == b'?' || bytes[i + 1] == b'!') {
            let close = find_tag_close(bytes, i + 2).unwrap_or(len);
            i = close;
            continue;
        }

        let Some(tag_end) = find_tag_close(bytes, i + 1) else {
            break;
        };
        let raw_tag = &text[i + 1..tag_end.saturating_sub(1)];
        let trimmed_tag = raw_tag.trim();
        if trimmed_tag.is_empty() {
            i = tag_end;
            continue;
        }

        if let Some(closing_rest) = trimmed_tag.strip_prefix('/') {
            let close_name = take_tag_name(closing_rest.trim_start());
            if !close_name.is_empty()
                && let Some(pos) = stack
                    .iter()
                    .rposition(|open| open.name.eq_ignore_ascii_case(close_name))
            {
                let (end_line, end_col) = byte_to_line_col(slices, tag_end.saturating_sub(1));
                while stack.len() > pos {
                    if let Some(popped) = stack.pop() {
                        let node = AstNode {
                            id: 0,
                            kind: AstNodeKind::Tag,
                            name: Some(popped.name),
                            signature: popped.signature,
                            start_line: popped.start_line,
                            end_line,
                            start_col: popped.start_col,
                            end_col: end_col + 1,
                            start_byte: popped.start_byte,
                            end_byte: tag_end,
                            children: popped.children,
                        };
                        if let Some(parent) = stack.last_mut() {
                            parent.children.push(node);
                        } else {
                            roots.push(node);
                        }
                    }
                }
            }
            i = tag_end;
            continue;
        }

        let tag_name = take_tag_name(trimmed_tag);
        if tag_name.is_empty() {
            i = tag_end;
            continue;
        }
        let self_closing =
            trimmed_tag.ends_with('/') || (html_void_elements && is_html_void_tag(tag_name));
        let attr_slice = &trimmed_tag[tag_name.len()..];
        let signature = extract_tag_signature(attr_slice);
        let (start_line, start_col) = byte_to_line_col(slices, i);

        if self_closing {
            let (end_line, end_col) = byte_to_line_col(slices, tag_end.saturating_sub(1));
            let node = AstNode {
                id: 0,
                kind: AstNodeKind::Tag,
                name: Some(tag_name.to_owned()),
                signature,
                start_line,
                end_line,
                start_col,
                end_col: end_col + 1,
                start_byte: i,
                end_byte: tag_end,
                children: Vec::new(),
            };
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else {
                roots.push(node);
            }
        } else {
            stack.push(OpenTag {
                name: tag_name.to_owned(),
                signature,
                start_line,
                start_col,
                start_byte: i,
                children: Vec::new(),
            });
        }

        i = tag_end;
    }

    // Close any unclosed tags cleanly at EOF.
    let eof_line = slices.len().max(1);
    let eof_col = slices.last().map(|s| s.text.chars().count()).unwrap_or(0);
    while let Some(popped) = stack.pop() {
        let node = AstNode {
            id: 0,
            kind: AstNodeKind::Tag,
            name: Some(popped.name),
            signature: popped.signature,
            start_line: popped.start_line,
            end_line: eof_line,
            start_col: popped.start_col,
            end_col: eof_col,
            start_byte: popped.start_byte,
            end_byte: len,
            children: popped.children,
        };
        if let Some(parent) = stack.last_mut() {
            parent.children.push(node);
        } else {
            roots.push(node);
        }
    }

    roots
}

fn parse_markdown(slices: &[LineSlice<'_>]) -> Vec<AstNode> {
    struct OpenHeading {
        level: usize,
        node: AstNode,
    }

    let mut stack: Vec<OpenHeading> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    let mut fence_start: Option<(usize, usize, usize, String)> = None;

    let close_heading = |item: OpenHeading,
                         end_line: usize,
                         end_col: usize,
                         end_byte: usize,
                         stack: &mut Vec<OpenHeading>,
                         roots: &mut Vec<AstNode>| {
        let mut node = item.node;
        node.end_line = end_line.max(node.start_line);
        node.end_col = end_col;
        node.end_byte = end_byte.max(node.start_byte);
        if let Some(parent) = stack.last_mut() {
            parent.node.children.push(node);
        } else {
            roots.push(node);
        }
    };

    for slice in slices {
        let trimmed = slice.text.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if let Some((f_line, f_col, f_byte, f_marker)) = &fence_start {
                if trimmed.starts_with(f_marker.as_str()) {
                    let fence_node = AstNode {
                        id: 0,
                        kind: AstNodeKind::CodeFence,
                        name: None,
                        signature: Some(f_marker.clone()),
                        start_line: *f_line,
                        end_line: slice.line_number,
                        start_col: *f_col,
                        end_col: slice.text.chars().count(),
                        start_byte: *f_byte,
                        end_byte: slice.end_byte,
                        children: Vec::new(),
                    };
                    if let Some(parent) = stack.last_mut() {
                        parent.node.children.push(fence_node);
                    } else {
                        roots.push(fence_node);
                    }
                    fence_start = None;
                }
            } else {
                let start_col = leading_whitespace(slice.text).chars().count();
                fence_start = Some((
                    slice.line_number,
                    start_col,
                    slice.start_byte,
                    marker.to_owned(),
                ));
            }
            continue;
        }

        if fence_start.is_some() {
            continue;
        }

        if let Some((level, title)) = parse_atx_heading(trimmed) {
            let prev_line = slice.line_number.saturating_sub(1);
            let prev_slice = prev_line.checked_sub(1).and_then(|idx| slices.get(idx));
            let prev_end_col = prev_slice.map(|s| s.text.chars().count()).unwrap_or(0);
            let prev_end_byte = prev_slice.map(|s| s.end_byte).unwrap_or(slice.start_byte);

            while let Some(top) = stack.last() {
                if top.level >= level {
                    if let Some(popped) = stack.pop() {
                        close_heading(
                            popped,
                            prev_line,
                            prev_end_col,
                            prev_end_byte,
                            &mut stack,
                            &mut roots,
                        );
                    }
                } else {
                    break;
                }
            }

            let start_col = leading_whitespace(slice.text).chars().count();
            stack.push(OpenHeading {
                level,
                node: AstNode {
                    id: 0,
                    kind: AstNodeKind::Heading,
                    name: Some(title.to_owned()),
                    signature: Some(format!("H{level}")),
                    start_line: slice.line_number,
                    end_line: slice.line_number,
                    start_col,
                    end_col: slice.text.chars().count(),
                    start_byte: slice.start_byte,
                    end_byte: slice.end_byte,
                    children: Vec::new(),
                },
            });
        }
    }

    let last_line = slices.len().max(1);
    let last_col = slices.last().map(|s| s.text.chars().count()).unwrap_or(0);
    let last_byte = slices.last().map(|s| s.end_byte).unwrap_or(0);

    while let Some(popped) = stack.pop() {
        close_heading(
            popped, last_line, last_col, last_byte, &mut stack, &mut roots,
        );
    }

    roots
}

fn parse_atx_heading(trimmed: &str) -> Option<(usize, &str)> {
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        None
    } else {
        Some((level, title))
    }
}

// ---------------------------------------------------------------------------
// Utility helpers
// ---------------------------------------------------------------------------

fn split_line_slices(text: &str) -> Vec<LineSlice<'_>> {
    if text.is_empty() {
        return vec![LineSlice {
            line_number: 1,
            text: "",
            start_byte: 0,
            end_byte: 0,
        }];
    }
    let mut slices = Vec::new();
    let mut offset = 0_usize;
    for (idx, raw) in text.split('\n').enumerate() {
        let stripped = raw.strip_suffix('\r').unwrap_or(raw);
        let end_byte = offset + stripped.len();
        slices.push(LineSlice {
            line_number: idx + 1,
            text: stripped,
            start_byte: offset,
            end_byte,
        });
        offset += raw.len() + 1;
    }
    slices
}

fn hash_line(line: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    line.hash(&mut hasher);
    hasher.finish()
}

fn lines_hashes_match(
    old_hashes: &[u64],
    new_hashes: &[u64],
    start_line: usize,
    end_line: usize,
    line_delta: isize,
) -> bool {
    for old_line in start_line..=end_line {
        let Some(new_line) = shift_usize(old_line, line_delta) else {
            return false;
        };
        let old_h = old_hashes.get(old_line.saturating_sub(1));
        let new_h = new_hashes.get(new_line.saturating_sub(1));
        if old_h.is_none() || old_h != new_h {
            return false;
        }
    }
    true
}

fn shift_usize(value: usize, delta: isize) -> Option<usize> {
    let shifted = value as isize + delta;
    if shifted < 1 {
        None
    } else {
        Some(shifted as usize)
    }
}

fn shift_node(node: &mut AstNode, line_delta: isize, byte_delta: isize) {
    node.start_line = (node.start_line as isize + line_delta).max(1) as usize;
    node.end_line = (node.end_line as isize + line_delta).max(node.start_line as isize) as usize;
    node.start_byte = (node.start_byte as isize + byte_delta).max(0) as usize;
    node.end_byte = (node.end_byte as isize + byte_delta).max(node.start_byte as isize) as usize;
    for child in &mut node.children {
        shift_node(child, line_delta, byte_delta);
    }
}

fn slice_is_brace_balanced(slices: &[LineSlice<'_>], start_line: usize, end_line: usize) -> bool {
    if start_line > end_line {
        return true;
    }
    let mut depth = 0_isize;
    let mut in_block_comment = false;
    for line_num in start_line..=end_line {
        let Some(slice) = slices.get(line_num.saturating_sub(1)) else {
            break;
        };
        let bytes = slice.text.as_bytes();
        let mut i = 0;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if in_block_comment {
                if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if let Some(q) = quote {
                if b == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if b == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
            if b == b'"' || b == b'`' {
                quote = Some(b);
                i += 1;
                continue;
            }
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            i += 1;
        }
    }
    depth == 0 && !in_block_comment
}

fn assign_node_ids(node: &mut AstNode, next_id: &mut usize) {
    node.id = *next_id;
    *next_id += 1;
    for child in &mut node.children {
        assign_node_ids(child, next_id);
    }
}

fn find_deepest_node_at_line(node: &AstNode, line: usize) -> &AstNode {
    for child in &node.children {
        if line >= child.start_line && line <= child.end_line {
            return find_deepest_node_at_line(child, line);
        }
    }
    node
}

fn nest_by_byte_span(mut nodes: Vec<AstNode>) -> Vec<AstNode> {
    nodes.sort_by_key(|n| (n.start_byte, std::cmp::Reverse(n.end_byte)));
    let mut stack: Vec<AstNode> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();

    for node in nodes {
        while let Some(top) = stack.last() {
            if node.start_byte >= top.end_byte {
                if let Some(finished) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push(node);
    }

    while let Some(finished) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }

    roots
}

fn find_brace_for_decl(
    pairs: &[BraceSpan],
    used: &[bool],
    decl_line: usize,
    slices: &[LineSlice<'_>],
) -> Option<usize> {
    // Allow multiline signatures up to 4 lines below the declaration line.
    let max_open_line = (decl_line + 4).min(slices.len());
    for (idx, pair) in pairs.iter().enumerate() {
        if used[idx] {
            continue;
        }
        if pair.open_line >= decl_line && pair.open_line <= max_open_line {
            // Ensure no semicolon terminated the declaration on an earlier line.
            let terminated_early = (decl_line..pair.open_line).any(|ln| {
                slices
                    .get(ln.saturating_sub(1))
                    .is_some_and(|s| s.text.trim_end().ends_with(';'))
            });
            if !terminated_early {
                return Some(idx);
            }
        }
    }
    None
}

fn byte_to_line_col(slices: &[LineSlice<'_>], byte_offset: usize) -> (usize, usize) {
    let idx = slices
        .partition_point(|s| s.start_byte <= byte_offset)
        .saturating_sub(1);
    let Some(slice) = slices.get(idx) else {
        return (1, 0);
    };
    let mut rel = byte_offset
        .saturating_sub(slice.start_byte)
        .min(slice.text.len());
    while rel > 0 && !slice.text.is_char_boundary(rel) {
        rel -= 1;
    }
    let col = slice.text[..rel].chars().count();
    (slice.line_number, col)
}

fn leading_whitespace(line: &str) -> &str {
    let len = line
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    &line[..len]
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn word_bounds_at_col(line: &str, col: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    let pivot = if is_ident_char(chars[idx]) {
        idx
    } else if idx > 0 && is_ident_char(chars[idx - 1]) {
        idx - 1
    } else {
        return None;
    };
    let mut start = pivot;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pivot + 1;
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    Some((start, end))
}

fn strip_keyword<'a>(input: &'a str, kw: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(kw)?;
    if rest.is_empty() {
        return Some(rest);
    }
    let first = rest.chars().next()?;
    if first.is_whitespace() || first == '<' || first == '(' || first == '*' {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn strip_js_ts_modifiers(mut s: &str) -> &str {
    loop {
        let mut changed = false;
        for kw in [
            "export",
            "default",
            "declare",
            "abstract",
            "async",
            "public",
            "private",
            "protected",
            "static",
            "readonly",
            "override",
            "get",
            "set",
        ] {
            if let Some(rest) = strip_keyword(s, kw) {
                s = rest;
                changed = true;
                break;
            }
        }
        if !changed {
            return s;
        }
    }
}

fn strip_rust_modifiers(mut s: &str) -> &str {
    loop {
        let mut changed = false;
        if let Some(after_pub) = strip_keyword(s, "pub") {
            let trimmed = if let Some(inner) = after_pub.strip_prefix('(')
                && let Some(close) = inner.find(')')
            {
                inner[close + 1..].trim_start()
            } else {
                after_pub
            };
            s = trimmed;
            continue;
        }
        for kw in ["async", "unsafe", "const", "extern"] {
            if kw == "const" && strip_keyword(s, "const").is_some_and(|r| !r.starts_with("fn")) {
                continue;
            }
            if let Some(rest) = strip_keyword(s, kw) {
                // Skip ABI string after `extern`, e.g. `extern "C"`
                s = if kw == "extern" && rest.starts_with('"') {
                    rest[1..]
                        .find('"')
                        .map(|end| rest[end + 2..].trim_start())
                        .unwrap_or(rest)
                } else {
                    rest
                };
                changed = true;
                break;
            }
        }
        if !changed {
            return s;
        }
    }
}

fn take_ident(input: &str) -> Option<&str> {
    let trimmed = input.trim_start();
    let end = trimmed
        .char_indices()
        .take_while(|(idx, ch)| {
            if *idx == 0 {
                ch.is_ascii_alphabetic() || *ch == '_' || *ch == '$'
            } else {
                is_ident_char(*ch)
            }
        })
        .last()
        .map(|(idx, ch)| idx + ch.len_utf8())?;
    Some(&trimmed[..end])
}

fn starts_with_control_keyword(s: &str) -> bool {
    [
        "if", "else", "for", "while", "switch", "catch", "try", "return", "throw", "new", "await",
        "yield", "typeof", "delete",
    ]
    .iter()
    .any(|kw| strip_keyword(s, kw).is_some())
}

fn skip_angle_generics(s: &str) -> &str {
    if !s.starts_with('<') {
        return s;
    }
    let mut depth = 0_usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &s[idx + 1..];
                }
            }
            _ => {}
        }
    }
    s
}

fn extract_paren_signature(s: &str) -> Option<String> {
    let start = s.find('(')?;
    let mut depth = 0_usize;
    for (rel, ch) in s[start..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(s[start..=start + rel].to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

fn find_tag_close(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn take_tag_name(s: &str) -> &str {
    let end = s
        .char_indices()
        .take_while(|(idx, ch)| {
            if *idx == 0 {
                ch.is_ascii_alphabetic() || *ch == '_'
            } else {
                ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.')
            }
        })
        .last()
        .map(|(idx, ch)| idx + ch.len_utf8())
        .unwrap_or(0);
    &s[..end]
}

fn is_html_void_tag(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn extract_tag_signature(attr_slice: &str) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(id_val) = extract_attr_value(attr_slice, "id") {
        parts.push(format!("#{id_val}"));
    }
    if let Some(class_val) = extract_attr_value(attr_slice, "class")
        && let Some(first_cls) = class_val.split_whitespace().next()
    {
        parts.push(format!(".{first_cls}"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(""))
    }
}

fn extract_attr_value<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let idx = attrs.find(&needle)?;
    let rest = attrs[idx + needle.len()..].trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let after = &rest[1..];
    let end = after.find(quote)?;
    let val = &after[..end];
    if val.is_empty() { None } else { Some(val) }
}

fn count_leading_closers(trimmed: &str) -> usize {
    trimmed
        .chars()
        .take_while(|c| matches!(c, '}' | ']' | ')'))
        .count()
}

fn next_brace_depth(mut depth: usize, trimmed: &str) -> usize {
    let mut quote: Option<char> = None;
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            break;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if matches!(ch, '{' | '[') {
            depth += 1;
        } else if matches!(ch, '}' | ']') {
            depth = depth.saturating_sub(1);
        }
        i += 1;
    }
    depth
}

fn next_markup_depth(mut depth: usize, trimmed: &str, html_voids: bool) -> usize {
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if let Some(end) = find_tag_close(bytes, i + 1) {
            let inner = trimmed[i + 1..end - 1].trim();
            if inner.starts_with('/') {
                depth = depth.saturating_sub(1);
            } else if !inner.starts_with('!') && !inner.starts_with('?') && !inner.ends_with('/') {
                let tag = take_tag_name(inner);
                if !tag.is_empty() && !(html_voids && is_html_void_tag(tag)) {
                    depth += 1;
                }
            }
            i = end;
        } else {
            break;
        }
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_typescript_outline_and_hierarchy() {
        let src = r#"export interface User {
  id: string;
}

export class UserService {
  constructor(private readonly baseUrl: string) {
    this.baseUrl = baseUrl;
  }

  async fetchUser(id: string): Promise<User> {
    return { id };
  }
}

export const helper = (x: number) => {
  return x * 2;
};"#;

        let symbols = extract_structure_outline(src, LanguageId::TypeScript);
        assert_eq!(symbols.len(), 3);
        assert_eq!(symbols[0].kind, SymbolKind::Interface);
        assert_eq!(symbols[0].name, "User");
        assert_eq!(symbols[1].kind, SymbolKind::Class);
        assert_eq!(symbols[1].name, "UserService");
        assert_eq!(symbols[1].children.len(), 2);
        assert_eq!(symbols[1].children[0].kind, SymbolKind::Method);
        assert_eq!(symbols[1].children[0].name, "constructor");
        assert_eq!(symbols[1].children[1].kind, SymbolKind::Method);
        assert_eq!(symbols[1].children[1].name, "fetchUser");
        assert_eq!(symbols[2].kind, SymbolKind::Function);
        assert_eq!(symbols[2].name, "helper");
    }

    #[test]
    fn parses_javascript_outline() {
        let src = r#"function bootstrap() {
  return true;
}

class Counter {
  increment(step) {
    return step + 1;
  }
}"#;
        let symbols = extract_structure_outline(src, LanguageId::JavaScript);
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].name, "bootstrap");
        assert_eq!(symbols[0].kind, SymbolKind::Function);
        assert_eq!(symbols[1].name, "Counter");
        assert_eq!(symbols[1].children.len(), 1);
        assert_eq!(symbols[1].children[0].name, "increment");
    }

    #[test]
    fn parses_rust_outline_and_impl_methods() {
        let src = r#"pub struct Engine {
    version: u32,
}

pub enum Mode {
    Fast,
    Safe,
}

pub trait Runner {
    fn run(&self);
}

impl Engine {
    pub fn new() -> Self {
        Self { version: 1 }
    }

    pub async fn start(&mut self) {
        self.version += 1;
    }
}"#;
        let symbols = extract_structure_outline(src, LanguageId::Rust);
        assert_eq!(symbols.len(), 4);
        assert_eq!(symbols[0].kind, SymbolKind::Struct);
        assert_eq!(symbols[0].name, "Engine");
        assert_eq!(symbols[1].kind, SymbolKind::Enum);
        assert_eq!(symbols[1].name, "Mode");
        assert_eq!(symbols[2].kind, SymbolKind::Trait);
        assert_eq!(symbols[2].name, "Runner");
        assert_eq!(symbols[3].kind, SymbolKind::Impl);
        assert_eq!(symbols[3].name, "Engine");
        assert_eq!(symbols[3].children.len(), 2);
        assert_eq!(symbols[3].children[0].kind, SymbolKind::Method);
        assert_eq!(symbols[3].children[0].name, "new");
        assert_eq!(symbols[3].children[1].name, "start");
    }

    #[test]
    fn parses_sql_statements() {
        let src = r#"CREATE TABLE users (
  id INTEGER PRIMARY KEY,
  email TEXT NOT NULL
);

SELECT id, email
FROM users
WHERE id > 10;

UPDATE users SET email = 'a@b.com' WHERE id = 1;"#;

        let symbols = extract_structure_outline(src, LanguageId::Sql);
        assert_eq!(symbols.len(), 3);
        assert_eq!(symbols[0].kind, SymbolKind::Table);
        assert_eq!(symbols[0].name, "users");
        assert_eq!(symbols[0].start_line, 1);
        assert_eq!(symbols[0].end_line, 4);
        assert_eq!(symbols[1].kind, SymbolKind::Query);
        assert_eq!(symbols[1].name, "SELECT FROM users");
        assert_eq!(symbols[2].name, "UPDATE users");
    }

    #[test]
    fn parses_json_nested_keys() {
        let src = r#"{
  "name": "dev-commander",
  "scripts": {
    "build": "pnpm -r build",
    "test": "vitest run"
  },
  "private": true
}"#;
        let symbols = extract_structure_outline(src, LanguageId::Json);
        assert_eq!(symbols.len(), 3);
        assert_eq!(symbols[0].kind, SymbolKind::Key);
        assert_eq!(symbols[0].name, "name");
        assert_eq!(symbols[1].name, "scripts");
        assert_eq!(symbols[1].children.len(), 2);
        assert_eq!(symbols[1].children[0].name, "build");
        assert_eq!(symbols[1].children[1].name, "test");
        assert_eq!(symbols[2].name, "private");
    }

    #[test]
    fn parses_html_and_tag_tree_depth_up_to_six() {
        let src = r#"<html>
  <body id="root" class="dark">
    <main>
      <section>
        <article>
          <div>
            <span>Hello</span>
          </div>
        </article>
      </section>
    </main>
  </body>
</html>"#;
        let symbols = extract_structure_outline(src, LanguageId::Html);
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].name, "html");
        assert_eq!(symbols[0].children[0].name, "body");
        assert_eq!(
            symbols[0].children[0].signature.as_deref(),
            Some("#root.dark")
        );

        let spans = extract_tag_tree_spans(src, LanguageId::Html, 6);
        assert_eq!(spans.len(), 7);
        assert_eq!(spans[0].depth, 1);
        assert_eq!(spans[5].depth, 6);
        assert_eq!(spans[6].depth, 6); // clamped to 6
    }

    #[test]
    fn parses_xml_hierarchy() {
        let src = r#"<?xml version="1.0" encoding="UTF-8"?>
<project>
  <dependencies>
    <dependency id="core"/>
  </dependencies>
</project>"#;
        let symbols = extract_structure_outline(src, LanguageId::Xml);
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].kind, SymbolKind::Tag);
        assert_eq!(symbols[0].name, "project");
        assert_eq!(symbols[0].children[0].name, "dependencies");
        assert_eq!(symbols[0].children[0].children[0].name, "dependency");
        assert_eq!(
            symbols[0].children[0].children[0].signature.as_deref(),
            Some("#core")
        );
    }

    #[test]
    fn parses_css_at_rules_and_selectors() {
        let src = r#"@media (min-width: 768px) {
  .toolbar {
    display: flex;
  }
}

#editor {
  color: var(--ed-text);
}"#;
        let symbols = extract_structure_outline(src, LanguageId::Css);
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].kind, SymbolKind::Selector);
        assert_eq!(symbols[0].name, "@media (min-width: 768px)");
        assert_eq!(symbols[0].children.len(), 1);
        assert_eq!(symbols[0].children[0].name, ".toolbar");
        assert_eq!(symbols[1].name, "#editor");
    }

    #[test]
    fn parses_markdown_headings_and_ignores_code_fences() {
        let src = r#"# Architecture

Intro text.

## Core Engine

```rust
# not a heading
```

### Folding

## UI Layer"#;

        let symbols = extract_structure_outline(src, LanguageId::Markdown);
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].kind, SymbolKind::Heading);
        assert_eq!(symbols[0].name, "Architecture");
        assert_eq!(symbols[0].children.len(), 2);
        assert_eq!(symbols[0].children[0].name, "Core Engine");
        assert_eq!(symbols[0].children[0].children.len(), 1);
        assert_eq!(symbols[0].children[0].children[0].name, "Folding");
        assert_eq!(symbols[0].children[1].name, "UI Layer");
    }

    #[test]
    fn incremental_reparse_updates_version_and_matches_full_parse() {
        let original = "function a() {\n  return 1;\n}\n\nfunction b() {\n  return 2;\n}\n\nfunction c() {\n  return 3;\n}";
        let tree = parse_syntax_tree(original, LanguageId::TypeScript);
        assert_eq!(tree.version, 1);

        let edited = "function a() {\n  return 1;\n}\n\nfunction bRenamed() {\n  const x = 42;\n  return x;\n}\n\nfunction c() {\n  return 3;\n}";
        let updated = reparse_after_edit(&tree, edited, 5, 7);
        assert_eq!(updated.version, 2);

        let full = parse_syntax_tree(edited, LanguageId::TypeScript);
        assert_eq!(
            extract_structure_from_tree(&updated),
            extract_structure_from_tree(&full)
        );
    }

    #[test]
    fn extend_and_shrink_selection_along_ast_scopes() {
        let src = "class Box {\n  compute(val: number) {\n    return val + 1;\n  }\n}";
        let tree = parse_syntax_tree(src, LanguageId::TypeScript);
        let caret = SelectionRange::new(3, 12, 3, 12); // inside "val"
        let s1 = extend_selection(&tree, caret);
        assert_eq!(s1, SelectionRange::new(3, 11, 3, 14)); // "val"

        let s2 = extend_selection(&tree, s1);
        assert_eq!(s2.start_line, 3);
        assert_eq!(s2.end_line, 3);

        let s3 = extend_selection(&tree, s2);
        let s4 = extend_selection(&tree, s3);
        assert!(s4.start_line <= 2 && s4.end_line >= 4);

        let shrunk = shrink_selection(&tree, s4);
        assert!(s4.strictly_larger_than(shrunk));
    }

    #[test]
    fn moves_statements_up_and_down() {
        let src = "function alpha() {\n  return 1;\n}\n\nfunction beta() {\n  return 2;\n}";
        let (moved_up, new_line) =
            move_statement_up(src, LanguageId::TypeScript, 5).expect("should move beta up");
        assert_eq!(new_line, 1);
        assert!(moved_up.starts_with("function beta()"));

        let (moved_down, back_line) = move_statement_down(&moved_up, LanguageId::TypeScript, 1)
            .expect("should move beta back down");
        assert_eq!(moved_down, src);
        assert_eq!(back_line, 5);
    }

    #[test]
    fn surrounds_lines_and_auto_indents() {
        let src = "  const a = 1;\n  const b = 2;";
        let wrapped = surround_with(src, 1, 2, SurroundKind::TryCatch, "  ");
        assert!(wrapped.contains("  try {\n    const a = 1;\n    const b = 2;\n  } catch (err) {"));

        let html = surround_with(
            "  <span>Hi</span>",
            1,
            1,
            SurroundKind::HtmlTag("div".into()),
            "  ",
        );
        assert_eq!(html, "  <div>\n    <span>Hi</span>\n  </div>");

        let messy = "function f() {\nif (true) {\nreturn 1;\n}\n}";
        let indented = auto_indent_lines(messy, LanguageId::TypeScript, 1, 5, "  ");
        assert_eq!(
            indented,
            "function f() {\n  if (true) {\n    return 1;\n  }\n}"
        );
    }

    #[test]
    fn highlights_same_symbol_occurrences_skipping_strings_and_comments() {
        let src = "const count = 1;\n// count in comment\nconst label = \"count\";\nreturn count + count;";
        let hits = highlight_occurrences(src, LanguageId::TypeScript, 1, 7);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].line, 1);
        assert_eq!(hits[1].line, 4);
        assert_eq!(hits[2].line, 4);
    }

    #[test]
    fn parse_json_handles_unclosed_multibyte_string_and_crlf_reparse_without_panicking() {
        let tree = parse_syntax_tree("\"\u{00E4}", LanguageId::Json);
        assert_eq!(tree.line_count, 1);

        let crlf_before = "function alpha() {\r\n  return '\u{20AC}';\r\n}\r\n\r\nfunction beta() {\r\n  return '\u{00E4}';\r\n}\r\n";
        let initial = parse_syntax_tree(crlf_before, LanguageId::TypeScript);
        let crlf_after = "function alpha() {\r\n  return '\u{20AC}\u{20AC}';\r\n}\r\n\r\nfunction beta() {\r\n  return '\u{00E4}';\r\n}\r\n";
        let reparsed = reparse_after_edit(&initial, crlf_after, 2, 2);
        let full = parse_syntax_tree(crlf_after, LanguageId::TypeScript);
        assert_eq!(reparsed.root.children.len(), full.root.children.len());
        assert_eq!(reparsed.root.end_byte, full.root.end_byte);
        assert_eq!(
            reparsed.root.children.last().map(|n| n.start_byte),
            full.root.children.last().map(|n| n.start_byte)
        );
    }

    #[test]
    fn treesitter_ignores_block_comments_raw_strings_regexes_and_handles_rust_deref_and_utf8() {
        // 1. TypeScript: block comment symbol must NOT appear; JS regex /}/ & nested template literals must NOT break outline or brackets
        let ts_src = "/*\nexport function ghostInComment() {}\n*/\nexport function realTs() {\n  const rx = /}/;\n  const tpl = `prefix ${ { inner: '🚀' } } suffix`;\n  return rx.test(tpl);\n}\n";
        let ts_symbols = extract_structure_outline(ts_src, LanguageId::TypeScript);
        assert_eq!(ts_symbols.len(), 1);
        assert_eq!(ts_symbols[0].name, "realTs");
        assert_eq!(ts_symbols[0].start_line, 4);
        assert_eq!(ts_symbols[0].end_line, 8);

        let mut ts_session = crate::EditorSession::from_text(ts_src);
        ts_session.set_language(LanguageId::TypeScript);
        let ts_brackets = ts_session.viewport_bracket_colors(1, 10);
        // None of the brackets in realTs should be unmatched, and regex /}/ must NOT produce a bracket span on line 5
        assert!(ts_brackets.iter().all(|b| !b.unmatched));
        assert!(ts_brackets.iter().all(|b| b.line_number != 5));

        // 2. Rust: block comment ignored, raw string r#"}"# ignored, `*ptr = 1;` preserved, UTF-8 scalar columns accurate
        let rs_src = "/*\npub fn fake_commented() {}\n*/\npub fn update_ptr(ptr: &mut i32) {\n    *ptr = 1;\n    let raw = r#\"}\"#;\n    let euro = \"€\";\n}\n";
        let rs_symbols = extract_structure_outline(rs_src, LanguageId::Rust);
        assert_eq!(rs_symbols.len(), 1);
        assert_eq!(rs_symbols[0].name, "update_ptr");
        assert_eq!(rs_symbols[0].start_line, 4);
        assert_eq!(rs_symbols[0].end_line, 8);

        let mut rs_session = crate::EditorSession::from_text(rs_src);
        rs_session.set_language(LanguageId::Rust);
        let rs_brackets = rs_session.viewport_bracket_colors(1, 10);
        assert!(rs_brackets.iter().all(|b| !b.unmatched));
        assert!(rs_brackets.iter().all(|b| b.line_number != 6));

        // Tree-sitter highlighting on line 4 classifies `pub`/`fn` as Keyword and `update_ptr` as Function
        let frame = rs_session.viewport_frame(4, 5, 0, 120);
        assert!(
            frame.spans[0]
                .iter()
                .any(|s| s.token_kind == crate::TokenKind::Keyword)
        );
        assert!(
            frame.spans[0]
                .iter()
                .any(|s| s.token_kind == crate::TokenKind::Function)
        );

        // Incremental edit on session keeps Tree-sitter tree synchronized
        rs_session.set_caret(crate::EditorPosition::new(8, 2));
        rs_session.insert_text("\npub fn added_live() {}\n");
        let updated_outline = extract_structure_outline(&rs_session.text(), LanguageId::Rust);
        assert_eq!(updated_outline.len(), 2);
        assert_eq!(updated_outline[1].name, "added_live");
    }
}
