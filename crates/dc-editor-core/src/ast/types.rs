use super::*;

/// Structural AST node categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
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

    pub(super) fn contains(self, other: Self) -> bool {
        (self.start_line, self.start_col) <= (other.start_line, other.start_col)
            && (self.end_line, self.end_col) >= (other.end_line, other.end_col)
    }

    pub(super) fn strictly_larger_than(self, other: Self) -> bool {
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
pub(super) struct LineSlice<'a> {
    pub(super) line_number: usize,
    pub(super) text: &'a str,
    pub(super) start_byte: usize,
    pub(super) end_byte: usize,
}

/// Parses `text` for `lang` into a version-1 structural `SyntaxTree`.
pub fn parse_syntax_tree(text: &str, lang: LanguageId) -> SyntaxTree {
    parse_syntax_tree_with_version(text, lang, 1)
}

pub(super) fn parse_syntax_tree_with_version(
    text: &str,
    lang: LanguageId,
    version: u64,
) -> SyntaxTree {
    parse_syntax_tree_with_ts(text, lang, version, None)
}

pub(super) fn parse_syntax_tree_with_ts(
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
