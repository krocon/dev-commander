//! Incremental Tree-sitter AST, syntax highlighting, smart selection, and bracket analysis
//! for `crates/dc-editor-core` (Prompt 051).
//!
//! Uses official MIT-licensed Tree-sitter grammars for TypeScript/TSX, JavaScript, Rust,
//! JSON, HTML, CSS, SQL, and Markdown with incremental `Tree::edit` updates.

use crate::ast::{AstNode, AstNodeKind, SelectionRange};
use crate::brackets::BracketColorSpan;
use crate::document::{Document, EditorPosition};
use crate::highlight::{HighlightSpan, LanguageId, TokenKind};
use crate::language_pack::{
    CompiledLanguagePack, extract_ast_nodes_with_pack_query, get_or_load_wasm_pack,
    pack_id_for_language_id, parse_rope_with_wasm_pack, parse_str_with_wasm_pack, with_wasm_parser,
};
use crate::read_only_encoding::{ASYNC_TREESITTER_MAX_BYTES, SYNC_TREESITTER_MAX_BYTES};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tree_sitter::{InputEdit, Language, Node, ParseOptions, Parser, Point, Tree};

/// Semantic Tree-sitter enclosing block anchored by exact Rope positions and byte offsets.
/// Used by Inline-Edit without selection to edit the enclosing function, class, or block node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EnclosingBlockRange {
    pub node_kind: String,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub text: String,
    pub buffer_version: u64,
}

/// Guardrail above which Tree-sitter parsing is skipped in favor of O(viewport) lexing
/// so huge multi-MB files stay within the `< 5 ms` viewport frame budget.
pub const MAX_TREESITTER_BYTES: usize = ASYNC_TREESITTER_MAX_BYTES;

/// Returns the compiled-in native Tree-sitter [`Language`] grammar for `lang`, if available.
///
/// WASM-backed languages (the 19 bundled packs + `dc-ext` extension packs) are resolved via
/// [`crate::language_pack::get_or_load_wasm_pack`].
#[must_use]
pub fn ts_language_for(lang: LanguageId) -> Option<Language> {
    match lang {
        LanguageId::TypeScript => Some(tree_sitter_typescript::LANGUAGE_TSX.into()),
        LanguageId::JavaScript => Some(tree_sitter_javascript::LANGUAGE.into()),
        LanguageId::Java => Some(tree_sitter_java::LANGUAGE.into()),
        LanguageId::Rust => Some(tree_sitter_rust::LANGUAGE.into()),
        LanguageId::Python => Some(tree_sitter_python::LANGUAGE.into()),
        LanguageId::Json => Some(tree_sitter_json::LANGUAGE.into()),
        LanguageId::Html => Some(tree_sitter_html::LANGUAGE.into()),
        LanguageId::Css => Some(tree_sitter_css::LANGUAGE.into()),
        LanguageId::Sql => Some(tree_sitter_sequel::LANGUAGE.into()),
        LanguageId::Markdown => Some(tree_sitter_md::LANGUAGE.into()),
        _ => None,
    }
}

/// Parses `text` with Tree-sitter (native or WASM language pack), optionally reusing `old_tree`.
#[must_use]
pub fn parse_with_tree_sitter(
    text: &str,
    lang: LanguageId,
    old_tree: Option<&Tree>,
) -> Option<Tree> {
    if text.len() > MAX_TREESITTER_BYTES {
        return None;
    }
    if let Some(language) = ts_language_for(lang) {
        let mut parser = Parser::new();
        parser.set_language(&language).ok()?;
        return parser.parse(text, old_tree);
    }
    let pack_id = pack_id_for_language_id(lang)?;
    parse_str_with_wasm_pack(pack_id, text, old_tree)
        .ok()
        .flatten()
        .map(|(_, tree)| tree)
}

/// Incrementally reparses `new_text` from `old_tree` using `Tree::edit` over the changed line span.
#[must_use]
pub fn incremental_reparse_text(
    old_tree: &Tree,
    old_lines: &[String],
    old_byte_len: usize,
    new_text: &str,
    edit_start_line: usize,
    edit_end_line: usize,
    lang: LanguageId,
) -> Option<Tree> {
    if new_text.len() > MAX_TREESITTER_BYTES {
        return None;
    }
    let mut edited = old_tree.clone();

    let start_row = edit_start_line.saturating_sub(1);
    let old_end_row = edit_end_line.max(edit_start_line);
    let start_byte = byte_offset_for_line_start(old_lines, start_row, old_byte_len);
    let old_end_byte = byte_offset_for_line_start(old_lines, old_end_row, old_byte_len);

    let new_line_count = new_text.bytes().filter(|&b| b == b'\n').count() + 1;
    let old_line_count = old_lines.len().max(1);
    let line_delta = new_line_count as isize - old_line_count as isize;
    let new_end_row = ((old_end_row as isize) + line_delta)
        .max(start_row as isize)
        .min(new_line_count as isize) as usize;
    let new_end_byte = byte_offset_in_str_for_row(new_text, new_end_row);

    let input_edit = InputEdit {
        start_byte: start_byte.min(old_byte_len),
        old_end_byte: old_end_byte.max(start_byte).min(old_byte_len),
        new_end_byte: new_end_byte.max(start_byte).min(new_text.len()),
        start_position: Point::new(start_row, 0),
        old_end_position: Point::new(old_end_row, 0),
        new_end_position: Point::new(new_end_row, 0),
    };
    edited.edit(&input_edit);

    if let Some(language) = ts_language_for(lang) {
        let mut parser = Parser::new();
        parser.set_language(&language).ok()?;
        return parser.parse(new_text, Some(&edited));
    }
    let pack_id = pack_id_for_language_id(lang)?;
    let pack = get_or_load_wasm_pack(pack_id).ok()??;
    with_wasm_parser(&pack.language, |parser| {
        parser.parse(new_text, Some(&edited))
    })
    .ok()
    .flatten()
}

/// Incremental Tree-sitter session cache attached to an [`crate::EditorSession`].
#[derive(Debug, Clone)]
pub struct IncrementalTsState {
    language: LanguageId,
    pack_id: Option<String>,
    compiled_pack: Option<Arc<CompiledLanguagePack>>,
    tree: Option<Arc<Tree>>,
    dirty: bool,
    parse_generation: Arc<AtomicU64>,
}

impl Default for IncrementalTsState {
    fn default() -> Self {
        Self {
            language: LanguageId::PlainText,
            pack_id: None,
            compiled_pack: None,
            tree: None,
            dirty: false,
            parse_generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

/// Snapshot needed to run a cancellable background Tree-sitter parse outside any session lock.
#[derive(Debug, Clone)]
pub struct BackgroundParseJob {
    pub rope: ropey::Rope,
    pub language: LanguageId,
    pub pack_id: Option<String>,
    pub old_tree: Option<Arc<Tree>>,
    pub generation_counter: Arc<AtomicU64>,
    pub expected_generation: u64,
    pub document_revision: u64,
}

impl IncrementalTsState {
    #[must_use]
    pub fn new(language: LanguageId) -> Self {
        let pack_id = pack_id_for_language_id(language).map(str::to_owned);
        Self {
            language,
            pack_id,
            compiled_pack: None,
            tree: None,
            dirty: true,
            parse_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    #[must_use]
    pub fn new_with_pack(language: LanguageId, pack_id: Option<String>) -> Self {
        let effective_pack =
            pack_id.or_else(|| pack_id_for_language_id(language).map(str::to_owned));
        Self {
            language,
            pack_id: effective_pack,
            compiled_pack: None,
            tree: None,
            dirty: true,
            parse_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn bump_generation(&self) -> u64 {
        self.parse_generation
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1)
    }

    #[must_use]
    pub fn current_generation(&self) -> u64 {
        self.parse_generation.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn generation_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.parse_generation)
    }

    pub fn set_language(&mut self, language: LanguageId) {
        let next_pack = pack_id_for_language_id(language).map(str::to_owned);
        if self.language != language || self.pack_id != next_pack {
            self.language = language;
            self.pack_id = next_pack;
            self.compiled_pack = None;
            self.tree = None;
            self.dirty = true;
            let _ = self.bump_generation();
        }
    }

    pub fn set_language_pack(&mut self, language: LanguageId, pack_id: Option<String>) {
        let next_pack = pack_id.or_else(|| pack_id_for_language_id(language).map(str::to_owned));
        if self.language != language || self.pack_id != next_pack {
            self.language = language;
            self.pack_id = next_pack;
            self.compiled_pack = None;
            self.tree = None;
            self.dirty = true;
            let _ = self.bump_generation();
        }
    }

    pub fn invalidate(&mut self) {
        self.compiled_pack = None;
        self.tree = None;
        self.dirty = true;
        let _ = self.bump_generation();
    }

    #[must_use]
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_deref()
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    #[must_use]
    pub fn pack_id(&self) -> Option<&str> {
        self.pack_id.as_deref()
    }

    #[must_use]
    pub fn compiled_pack(&self) -> Option<&CompiledLanguagePack> {
        self.compiled_pack.as_deref()
    }

    /// Returns `true` when `doc` should be parsed asynchronously in a background task rather than
    /// blocking the interactive open/edit IPC call.
    #[must_use]
    pub fn should_parse_async(&self, doc: &Document) -> bool {
        let bytes = doc.len_bytes();
        bytes > SYNC_TREESITTER_MAX_BYTES
            && bytes <= MAX_TREESITTER_BYTES
            && (ts_language_for(self.language).is_some() || self.pack_id.is_some())
    }

    /// Captures a lock-free background parse job when `self.dirty` is set for an async-tier buffer.
    #[must_use]
    pub fn prepare_background_parse(&self, doc: &Document) -> Option<BackgroundParseJob> {
        if !self.dirty || !self.should_parse_async(doc) {
            return None;
        }
        Some(BackgroundParseJob {
            rope: doc.rope().clone(),
            language: self.language,
            pack_id: self.pack_id.clone(),
            old_tree: self.tree.clone(),
            generation_counter: Arc::clone(&self.parse_generation),
            expected_generation: self.current_generation(),
            document_revision: doc.revision(),
        })
    }

    /// Installs a background-parsed tree ONLY if no newer edit has bumped `parse_generation`.
    pub fn install_background_tree(
        &mut self,
        expected_generation: u64,
        compiled_pack: Option<Arc<CompiledLanguagePack>>,
        tree: Arc<Tree>,
    ) -> bool {
        if self.current_generation() != expected_generation {
            return false;
        }
        self.compiled_pack = compiled_pack;
        self.tree = Some(tree);
        self.dirty = false;
        true
    }

    /// Snapshot `(start_byte, old_end_byte, start_point, old_end_point)` BEFORE applying edits
    /// covering `[min_start_char, max_old_end_char]` on `old_doc`.
    #[must_use]
    pub fn snapshot_pre_edit(
        &self,
        old_doc: &Document,
        min_start_char: usize,
        max_old_end_char: usize,
    ) -> Option<(usize, usize, Point, Point)> {
        if self.tree.is_none() || old_doc.len_bytes() > MAX_TREESITTER_BYTES {
            return None;
        }
        let rope = old_doc.rope();
        let max_ch = rope.len_chars();
        let s_ch = min_start_char.min(max_ch);
        let e_ch = max_old_end_char.clamp(s_ch, max_ch);
        let start_byte = rope.char_to_byte(s_ch);
        let old_end_byte = rope.char_to_byte(e_ch);
        let start_point = rope_char_to_point(rope, s_ch);
        let old_end_point = rope_char_to_point(rope, e_ch);
        Some((start_byte, old_end_byte, start_point, old_end_point))
    }

    /// Commits a Rope edit via `Tree::edit`.
    ///
    /// Small buffers (`<= SYNC_TREESITTER_MAX_BYTES`) reparse immediately (< 0.5 ms);
    /// medium/large buffers (`256 KiB .. 4 MiB`) bump `parse_generation` (cancelling any in-flight
    /// background parse) and defer the reparse to an async background task so typing stays `< 16 ms`.
    pub fn commit_rope_edit(
        &mut self,
        new_doc: &Document,
        pre: Option<(usize, usize, Point, Point)>,
        new_end_char: usize,
    ) {
        let _ = self.bump_generation();
        if new_doc.len_bytes() > MAX_TREESITTER_BYTES {
            self.tree = None;
            self.compiled_pack = None;
            self.dirty = false;
            return;
        }
        if let (Some(existing), Some((start_byte, old_end_byte, start_point, old_end_point))) =
            (self.tree.as_ref(), pre)
        {
            let rope = new_doc.rope();
            let clamped_end = new_end_char.min(rope.len_chars());
            let new_end_byte = rope.char_to_byte(clamped_end).max(start_byte);
            let new_end_point = rope_char_to_point(rope, clamped_end);
            let mut cloned = (**existing).clone();
            cloned.edit(&InputEdit {
                start_byte,
                old_end_byte,
                new_end_byte,
                start_position: start_point,
                old_end_position: old_end_point,
                new_end_position: new_end_point,
            });
            self.tree = Some(Arc::new(cloned));
        }
        self.dirty = true;
        if new_doc.len_bytes() <= SYNC_TREESITTER_MAX_BYTES {
            let _ = self.ensure_parsed(new_doc);
        }
    }

    /// Ensures the cached Tree-sitter [`Tree`] is up to date with `doc`, streaming directly
    /// from `ropey::Rope` slices without allocating a full-document copy.
    ///
    /// For files above `SYNC_TREESITTER_MAX_BYTES`, use `ensure_parsed_if_sync` on the interactive
    /// path and run [`parse_rope_snapshot_cancellable`] in the background.
    pub fn ensure_parsed_if_sync(&mut self, doc: &Document) -> Option<&Tree> {
        if doc.len_bytes() > SYNC_TREESITTER_MAX_BYTES {
            if doc.len_bytes() > MAX_TREESITTER_BYTES {
                self.tree = None;
                self.compiled_pack = None;
                self.dirty = false;
            }
            return self.tree.as_deref();
        }
        self.ensure_parsed(doc)
    }

    /// Synchronously ensures the cached Tree-sitter [`Tree`] is parsed (up to `MAX_TREESITTER_BYTES`).
    pub fn ensure_parsed(&mut self, doc: &Document) -> Option<&Tree> {
        if doc.len_bytes() > MAX_TREESITTER_BYTES {
            self.tree = None;
            self.compiled_pack = None;
            self.dirty = false;
            return None;
        }
        if !self.dirty && self.tree.is_some() {
            return self.tree.as_deref();
        }
        let rope = doc.rope();
        let old = self.tree.as_deref();

        // Check WASM language pack first if pack_id is an extension or bundled WASM pack.
        if let Some(pack_id) = self.pack_id.as_deref()
            && let Ok(Some((pack, parsed))) = parse_rope_with_wasm_pack(pack_id, rope, old)
        {
            self.compiled_pack = Some(pack);
            self.tree = Some(Arc::new(parsed));
            self.dirty = false;
            return self.tree.as_deref();
        }

        let language = ts_language_for(self.language)?;
        let mut parser = Parser::new();
        parser.set_language(&language).ok()?;
        let parsed = parser.parse_with_options(
            &mut |byte_offset, _pos| {
                if byte_offset >= rope.len_bytes() {
                    return &[][..];
                }
                let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_offset);
                let rel = byte_offset.saturating_sub(chunk_byte_idx);
                &chunk.as_bytes()[rel..]
            },
            old,
            None,
        )?;
        self.compiled_pack = None;
        self.tree = Some(Arc::new(parsed));
        self.dirty = false;
        self.tree.as_deref()
    }
}

/// Runs a cancellable Tree-sitter parse on an O(1)-cloned `Rope` snapshot outside any session lock.
///
/// Checks `job.generation_counter` via Tree-sitter's native `ParseOptions::progress_callback` so a
/// newer keystroke aborts an in-flight parse immediately and returns `None`.
pub fn parse_rope_snapshot_cancellable(
    job: &BackgroundParseJob,
) -> Option<(Option<Arc<CompiledLanguagePack>>, Arc<Tree>)> {
    if job.rope.len_bytes() > MAX_TREESITTER_BYTES
        || job.generation_counter.load(Ordering::Acquire) != job.expected_generation
    {
        return None;
    }
    let (rope, old) = (&job.rope, job.old_tree.as_deref());
    if let Some(pack_id) = job.pack_id.as_deref()
        && let Ok(Some((pack, parsed))) = parse_rope_with_wasm_pack(pack_id, rope, old)
    {
        return (job.generation_counter.load(Ordering::Acquire) == job.expected_generation)
            .then(|| (Some(pack), Arc::new(parsed)));
    }

    let language = ts_language_for(job.language)?;
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    let gen_ref = &job.generation_counter;
    let expected = job.expected_generation;
    let mut progress = |_state: &tree_sitter::ParseState| {
        if gen_ref.load(Ordering::Acquire) != expected {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    };
    let options = ParseOptions::new().progress_callback(&mut progress);
    let parsed = parser.parse_with_options(
        &mut |byte_offset, _pos| {
            if byte_offset >= rope.len_bytes() {
                return &[][..];
            }
            let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_offset);
            let rel = byte_offset.saturating_sub(chunk_byte_idx);
            &chunk.as_bytes()[rel..]
        },
        old,
        Some(options),
    )?;
    if gen_ref.load(Ordering::Acquire) != expected {
        return None;
    }
    Some((None, Arc::new(parsed)))
}

fn rope_char_to_point(rope: &ropey::Rope, char_idx: usize) -> Point {
    let clamped = char_idx.min(rope.len_chars());
    let row = rope.char_to_line(clamped);
    let line_start_byte = rope.line_to_byte(row);
    let target_byte = rope.char_to_byte(clamped);
    Point::new(row, target_byte.saturating_sub(line_start_byte))
}

fn byte_offset_for_line_start(lines: &[String], row: usize, total_bytes: usize) -> usize {
    if row == 0 {
        return 0;
    }
    let mut offset = 0_usize;
    for line in lines.iter().take(row) {
        offset = offset.saturating_add(line.len() + 1);
    }
    offset.min(total_bytes)
}

fn byte_offset_in_str_for_row(text: &str, target_row: usize) -> usize {
    if target_row == 0 {
        return 0;
    }
    let mut row = 0_usize;
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            row += 1;
            if row == target_row {
                return idx + 1;
            }
        }
    }
    text.len()
}

/// Converts a Tree-sitter `(row, byte_column)` point into `(1-based line, 0-based Unicode scalar col)`.
fn point_to_line_col(point: Point, lines: &[String]) -> (usize, usize) {
    let line_1 = point.row + 1;
    let col = lines
        .get(point.row)
        .map(|line| {
            let clamped = point.column.min(line.len());
            // Ensure valid UTF-8 boundary
            let mut safe = clamped;
            while safe > 0 && !line.is_char_boundary(safe) {
                safe -= 1;
            }
            line[..safe].chars().count()
        })
        .unwrap_or(0);
    (line_1, col)
}

fn node_text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    let start = node.start_byte().min(source.len());
    let end = node.end_byte().min(source.len()).max(start);
    if source.is_char_boundary(start) && source.is_char_boundary(end) {
        &source[start..end]
    } else {
        ""
    }
}

fn make_ast_node(
    node: Node<'_>,
    kind: AstNodeKind,
    name: Option<String>,
    signature: Option<String>,
    children: Vec<AstNode>,
    lines: &[String],
) -> AstNode {
    let (start_line, start_col) = point_to_line_col(node.start_position(), lines);
    let (end_line, end_col) = point_to_line_col(node.end_position(), lines);
    AstNode {
        id: 0,
        kind,
        name,
        signature,
        start_line,
        end_line: end_line.max(start_line),
        start_col,
        end_col,
        start_byte: node.start_byte(),
        end_byte: node.end_byte(),
        children,
    }
}

// ---------------------------------------------------------------------------
// 1. AST Projection from Tree-sitter CST to Dev Commander `AstNode`
// ---------------------------------------------------------------------------

/// Projects a parsed Tree-sitter [`Tree`] into Dev Commander's structured `AstNode` children.
#[must_use]
pub fn build_ast_children_from_ts(
    ts_tree: &Tree,
    text: &str,
    lines: &[String],
    lang: LanguageId,
) -> Vec<AstNode> {
    let root = ts_tree.root_node();
    match lang {
        LanguageId::TypeScript | LanguageId::JavaScript => {
            project_js_ts_children(root, text, lines, false)
        }
        LanguageId::Java => project_java_children(root, text, lines),
        LanguageId::Rust => project_rust_children(root, text, lines, false),
        LanguageId::Python => project_python_children(root, text, lines, false),
        LanguageId::Json => project_json_root(root, text, lines),
        LanguageId::Html => project_html_children(root, text, lines),
        LanguageId::Css => project_css_children(root, text, lines),
        LanguageId::Sql => project_sql_children(root, text, lines),
        LanguageId::Markdown => project_markdown_children(root, text, lines),
        other => {
            if let Some(pack_id) = pack_id_for_language_id(other)
                && let Ok(Some(pack)) = get_or_load_wasm_pack(pack_id)
            {
                return extract_ast_nodes_with_pack_query(&pack, ts_tree, text);
            }
            Vec::new()
        }
    }
}

fn project_js_ts_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if child.kind() == "import_statement" {
            let (sl, sc) = point_to_line_col(child.start_position(), lines);
            let (el, ec) = point_to_line_col(child.end_position(), lines);
            match import_group.as_mut() {
                Some(grp) if sl <= grp.end_line + 1 => {
                    grp.end_line = el.max(grp.end_line);
                    grp.end_col = ec;
                    grp.end_byte = child.end_byte();
                }
                _ => {
                    if let Some(prev) = import_group.take() {
                        out.push(prev);
                    }
                    import_group = Some(AstNode {
                        id: 0,
                        kind: AstNodeKind::ImportGroup,
                        name: Some("imports".to_owned()),
                        signature: None,
                        start_line: sl,
                        end_line: el,
                        start_col: sc,
                        end_col: ec,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    });
                }
            }
            continue;
        } else if let Some(prev) = import_group.take() {
            out.push(prev);
        }

        if child.kind() == "export_statement" {
            if let Some(decl) = child.child_by_field_name("declaration") {
                if let Some(mut projected) = project_js_ts_node(decl, source, lines, inside_class) {
                    // Expand outer node span to cover the `export` keyword so move/fold cover it.
                    let (sl, sc) = point_to_line_col(child.start_position(), lines);
                    let (el, ec) = point_to_line_col(child.end_position(), lines);
                    projected.start_line = sl;
                    projected.start_col = sc;
                    projected.end_line = el.max(projected.end_line);
                    projected.end_col = ec;
                    projected.start_byte = child.start_byte();
                    projected.end_byte = child.end_byte();
                    out.push(projected);
                }
            } else {
                let nested = project_js_ts_children(child, source, lines, inside_class);
                out.extend(nested);
            }
            continue;
        }

        if let Some(projected) = project_js_ts_node(child, source, lines, inside_class) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }

    out
}

fn project_js_ts_node(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Option<AstNode> {
    match node.kind() {
        "class_declaration" | "abstract_class_declaration" | "class" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_js_ts_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "interface_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_js_ts_interface_members(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "type_alias_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "enum_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Enum,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "function_declaration" | "generator_function_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let kind = if inside_class {
                AstNodeKind::Method
            } else {
                AstNodeKind::Function
            };
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_js_ts_nested_blocks(body, lines))
                .unwrap_or_default();
            Some(make_ast_node(node, kind, Some(name), sig, children, lines))
        }
        "method_definition" | "abstract_method_signature" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_js_ts_nested_blocks(body, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Method,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "public_field_definition" | "field_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let is_fn_val = node.child_by_field_name("value").is_some_and(|v| {
                matches!(
                    v.kind(),
                    "arrow_function" | "function_expression" | "function"
                )
            });
            let kind = if is_fn_val {
                AstNodeKind::Method
            } else {
                AstNodeKind::Property
            };
            Some(make_ast_node(
                node,
                kind,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "lexical_declaration" | "variable_declaration" => {
            let mut cursor = node.walk();
            for decl in node.children(&mut cursor) {
                if decl.kind() == "variable_declarator" {
                    let Some(name_node) = decl.child_by_field_name("name") else {
                        continue;
                    };
                    if name_node.kind() != "identifier" {
                        continue;
                    }
                    let name = node_text(name_node, source).to_owned();
                    let val = decl.child_by_field_name("value");
                    let (kind, sig, children) = match val.map(|v| v.kind()) {
                        Some("arrow_function" | "function_expression" | "function") => {
                            let params = val
                                .and_then(|v| v.child_by_field_name("parameters"))
                                .map(|p| node_text(p, source).to_owned());
                            let nested = val
                                .and_then(|v| v.child_by_field_name("body"))
                                .map(|body| collect_js_ts_nested_blocks(body, lines))
                                .unwrap_or_default();
                            (AstNodeKind::Function, params, nested)
                        }
                        _ => {
                            let is_const =
                                node_text(node, source).trim_start().starts_with("const");
                            (
                                if is_const {
                                    AstNodeKind::Constant
                                } else {
                                    AstNodeKind::Variable
                                },
                                None,
                                Vec::new(),
                            )
                        }
                    };
                    return Some(make_ast_node(node, kind, Some(name), sig, children, lines));
                }
            }
            None
        }
        "internal_module" | "module" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_js_ts_children(body, source, lines, false))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Module,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        _ => None,
    }
}

fn collect_js_ts_nested_blocks(parent: Node<'_>, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if matches!(
            child.kind(),
            "if_statement"
                | "for_statement"
                | "for_in_statement"
                | "while_statement"
                | "do_statement"
                | "switch_statement"
                | "try_statement"
        ) {
            let (sl, _) = point_to_line_col(child.start_position(), lines);
            let (el, _) = point_to_line_col(child.end_position(), lines);
            let nested = collect_js_ts_nested_blocks(child, lines);
            if el > sl {
                out.push(make_ast_node(
                    child,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ));
            } else {
                out.extend(nested);
            }
        } else if child.child_count() > 0 {
            out.extend(collect_js_ts_nested_blocks(child, lines));
        }
    }
    out
}

fn project_js_ts_interface_members(body: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if child.kind() == "method_signature"
            && let Some(name) = child.child_by_field_name("name")
        {
            let sig = child
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            out.push(make_ast_node(
                child,
                AstNodeKind::Method,
                Some(node_text(name, source).to_owned()),
                sig,
                Vec::new(),
                lines,
            ));
        }
    }
    out
}

fn project_java_children(parent: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if child.kind() == "import_declaration" {
            let (sl, sc) = point_to_line_col(child.start_position(), lines);
            let (el, ec) = point_to_line_col(child.end_position(), lines);
            match import_group.as_mut() {
                Some(grp) if sl <= grp.end_line + 1 => {
                    grp.end_line = el.max(grp.end_line);
                    grp.end_col = ec;
                    grp.end_byte = child.end_byte();
                }
                _ => {
                    if let Some(prev) = import_group.take() {
                        out.push(prev);
                    }
                    import_group = Some(AstNode {
                        id: 0,
                        kind: AstNodeKind::ImportGroup,
                        name: Some("imports".to_owned()),
                        signature: None,
                        start_line: sl,
                        end_line: el,
                        start_col: sc,
                        end_col: ec,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    });
                }
            }
            continue;
        } else if let Some(prev) = import_group.take() {
            out.push(prev);
        }

        if let Some(projected) = project_java_node(child, source, lines) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }

    out
}

fn project_java_node(node: Node<'_>, source: &str, lines: &[String]) -> Option<AstNode> {
    match node.kind() {
        "package_declaration" => {
            let mut pkg_name = None;
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if matches!(child.kind(), "scoped_identifier" | "identifier") {
                    pkg_name = Some(node_text(child, source).to_owned());
                    break;
                }
            }
            let name = pkg_name?;
            Some(make_ast_node(
                node,
                AstNodeKind::Module,
                Some(name),
                Some("package".to_owned()),
                Vec::new(),
                lines,
            ))
        }
        "class_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_children(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "interface_declaration" | "annotation_type_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_children(body, source, lines))
                .unwrap_or_default();
            let sig = if node.kind() == "annotation_type_declaration" {
                Some("@interface".to_owned())
            } else {
                None
            };
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "enum_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_enum_body(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Enum,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "record_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_children(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_java_nested_blocks(body, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Method,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "field_declaration" | "constant_declaration" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "variable_declarator"
                    && let Some(name_node) = child.child_by_field_name("name")
                {
                    let name = node_text(name_node, source).to_owned();
                    let raw = node_text(node, source);
                    let kind = if node.kind() == "constant_declaration"
                        || (raw.contains("static") && raw.contains("final"))
                    {
                        AstNodeKind::Constant
                    } else {
                        AstNodeKind::Property
                    };
                    return Some(make_ast_node(
                        node,
                        kind,
                        Some(name),
                        None,
                        Vec::new(),
                        lines,
                    ));
                }
            }
            None
        }
        "static_initializer" | "block" => {
            let (sl, _) = point_to_line_col(node.start_position(), lines);
            let (el, _) = point_to_line_col(node.end_position(), lines);
            if el > sl {
                let nested = collect_java_nested_blocks(node, lines);
                Some(make_ast_node(
                    node,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn project_java_enum_body(body: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if child.kind() == "enum_body_declarations" {
            out.extend(project_java_children(child, source, lines));
        } else if let Some(projected) = project_java_node(child, source, lines) {
            out.push(projected);
        }
    }
    out
}

fn collect_java_nested_blocks(parent: Node<'_>, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if matches!(
            child.kind(),
            "if_statement"
                | "for_statement"
                | "enhanced_for_statement"
                | "while_statement"
                | "do_statement"
                | "switch_expression"
                | "try_statement"
                | "try_with_resources_statement"
                | "synchronized_statement"
                | "block"
        ) {
            let (sl, _) = point_to_line_col(child.start_position(), lines);
            let (el, _) = point_to_line_col(child.end_position(), lines);
            let nested = collect_java_nested_blocks(child, lines);
            if el > sl {
                out.push(make_ast_node(
                    child,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ));
            } else {
                out.extend(nested);
            }
        } else if child.child_count() > 0 {
            out.extend(collect_java_nested_blocks(child, lines));
        }
    }
    out
}

fn project_rust_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
    inside_impl_or_trait: bool,
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if child.kind() == "use_declaration" {
            let (sl, sc) = point_to_line_col(child.start_position(), lines);
            let (el, ec) = point_to_line_col(child.end_position(), lines);
            match import_group.as_mut() {
                Some(grp) if sl <= grp.end_line + 1 => {
                    grp.end_line = el.max(grp.end_line);
                    grp.end_col = ec;
                    grp.end_byte = child.end_byte();
                }
                _ => {
                    if let Some(prev) = import_group.take() {
                        out.push(prev);
                    }
                    import_group = Some(AstNode {
                        id: 0,
                        kind: AstNodeKind::ImportGroup,
                        name: Some("use".to_owned()),
                        signature: None,
                        start_line: sl,
                        end_line: el,
                        start_col: sc,
                        end_col: ec,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    });
                }
            }
            continue;
        } else if let Some(prev) = import_group.take() {
            out.push(prev);
        }

        if let Some(projected) = project_rust_node(child, source, lines, inside_impl_or_trait) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }
    out
}

fn project_rust_node(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    inside_impl_or_trait: bool,
) -> Option<AstNode> {
    match node.kind() {
        "mod_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_rust_children(body, source, lines, false))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Module,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "struct_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Struct,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "enum_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Enum,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "trait_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_rust_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Trait,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "impl_item" => {
            let ty_name = node
                .child_by_field_name("type")
                .map(|n| clean_rust_type_name(node_text(n, source)))
                .unwrap_or_else(|| "impl".to_owned());
            let name = if let Some(trait_node) = node.child_by_field_name("trait") {
                format!(
                    "{} for {}",
                    clean_rust_type_name(node_text(trait_node, source)),
                    ty_name
                )
            } else {
                ty_name
            };
            let children = node
                .child_by_field_name("body")
                .map(|body| project_rust_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Impl,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "function_item" | "function_signature_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let kind = if inside_impl_or_trait {
                AstNodeKind::Method
            } else {
                AstNodeKind::Function
            };
            Some(make_ast_node(
                node,
                kind,
                Some(name),
                sig,
                Vec::new(),
                lines,
            ))
        }
        "const_item" | "static_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Constant,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "type_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        _ => None,
    }
}

fn clean_rust_type_name(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .split('<')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_owned()
}

fn project_python_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if matches!(child.kind(), "import_statement" | "import_from_statement") {
            let (sl, sc) = point_to_line_col(child.start_position(), lines);
            let (el, ec) = point_to_line_col(child.end_position(), lines);
            match import_group.as_mut() {
                Some(grp) if sl <= grp.end_line + 1 => {
                    grp.end_line = el.max(grp.end_line);
                    grp.end_col = ec;
                    grp.end_byte = child.end_byte();
                }
                _ => {
                    if let Some(prev) = import_group.take() {
                        out.push(prev);
                    }
                    import_group = Some(AstNode {
                        id: 0,
                        kind: AstNodeKind::ImportGroup,
                        name: Some("imports".to_owned()),
                        signature: None,
                        start_line: sl,
                        end_line: el,
                        start_col: sc,
                        end_col: ec,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    });
                }
            }
            continue;
        } else if let Some(prev) = import_group.take() {
            out.push(prev);
        }

        if let Some(projected) = project_python_node(child, source, lines, inside_class) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }
    out
}

fn project_python_node(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Option<AstNode> {
    match node.kind() {
        "decorated_definition" => {
            let mut decorators = Vec::new();
            let mut dc = node.walk();
            for ch in node.children(&mut dc) {
                if ch.kind() == "decorator" {
                    let dec_text = node_text(ch, source).trim();
                    if !dec_text.is_empty() {
                        decorators.push(dec_text.to_owned());
                    }
                }
            }
            let def = node.child_by_field_name("definition")?;
            let mut projected = project_python_node(def, source, lines, inside_class)?;
            let (sl, sc) = point_to_line_col(node.start_position(), lines);
            let (el, ec) = point_to_line_col(node.end_position(), lines);
            projected.start_line = sl;
            projected.start_col = sc;
            projected.end_line = el.max(projected.end_line);
            projected.end_col = ec;
            projected.start_byte = node.start_byte();
            projected.end_byte = node.end_byte();
            if !decorators.is_empty() {
                let dec_prefix = decorators.join(" ");
                projected.signature = Some(match projected.signature {
                    Some(existing) => format!("{dec_prefix} {existing}"),
                    None => dec_prefix,
                });
            }
            Some(projected)
        }
        "class_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let superclasses = node
                .child_by_field_name("superclasses")
                .map(|s| node_text(s, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| project_python_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                superclasses,
                children,
                lines,
            ))
        }
        "function_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let params = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let ret = node
                .child_by_field_name("return_type")
                .map(|r| node_text(r, source).to_owned());
            let sig = match (params, ret) {
                (Some(p), Some(r)) => Some(format!("{p} -> {r}")),
                (Some(p), None) => Some(p),
                _ => None,
            };
            let kind = if inside_class {
                AstNodeKind::Method
            } else {
                AstNodeKind::Function
            };
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_python_nested_blocks(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(node, kind, Some(name), sig, children, lines))
        }
        "type_alias_statement" => {
            let mut cursor = node.walk();
            let name = node
                .named_children(&mut cursor)
                .next()
                .map(|n| node_text(n, source).trim().to_owned())
                .filter(|s| !s.is_empty())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "expression_statement" if !inside_class => {
            let mut cursor = node.walk();
            for ch in node.named_children(&mut cursor) {
                if ch.kind() == "assignment"
                    && let Some(left) = ch.child_by_field_name("left")
                    && left.kind() == "identifier"
                {
                    let name = node_text(left, source).to_owned();
                    let is_const = name.len() >= 2
                        && name
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
                    let kind = if is_const {
                        AstNodeKind::Constant
                    } else {
                        AstNodeKind::Variable
                    };
                    return Some(make_ast_node(
                        node,
                        kind,
                        Some(name),
                        None,
                        Vec::new(),
                        lines,
                    ));
                }
            }
            None
        }
        "if_statement" | "for_statement" | "while_statement" | "try_statement"
        | "with_statement" | "match_statement" => {
            let (sl, _) = point_to_line_col(node.start_position(), lines);
            let (el, _) = point_to_line_col(node.end_position(), lines);
            if el > sl {
                let nested = collect_python_nested_blocks(node, source, lines);
                Some(make_ast_node(
                    node,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn collect_python_nested_blocks(parent: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        match child.kind() {
            "function_definition" | "class_definition" | "decorated_definition" => {
                if let Some(proj) = project_python_node(child, source, lines, false) {
                    out.push(proj);
                }
            }
            "if_statement" | "for_statement" | "while_statement" | "try_statement"
            | "with_statement" | "match_statement" => {
                let (sl, _) = point_to_line_col(child.start_position(), lines);
                let (el, _) = point_to_line_col(child.end_position(), lines);
                let nested = collect_python_nested_blocks(child, source, lines);
                if el > sl {
                    out.push(make_ast_node(
                        child,
                        AstNodeKind::Block,
                        None,
                        None,
                        nested,
                        lines,
                    ));
                } else {
                    out.extend(nested);
                }
            }
            _ if child.child_count() > 0 => {
                out.extend(collect_python_nested_blocks(child, source, lines));
            }
            _ => {}
        }
    }
    out
}

fn project_json_root(root: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "object" {
            let pairs = project_json_object_pairs(child, source, lines);
            return vec![make_ast_node(
                child,
                AstNodeKind::JsonObject,
                None,
                None,
                pairs,
                lines,
            )];
        }
        if child.kind() == "array" {
            return vec![project_json_array(child, source, lines)];
        }
    }
    Vec::new()
}

fn project_json_object_pairs(obj: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = obj.walk();
    for child in obj.children(&mut cursor) {
        if child.kind() == "pair" {
            let key_raw = child
                .child_by_field_name("key")
                .map(|k| node_text(k, source))
                .unwrap_or("");
            let key = unquote_json_key(key_raw);
            let value_node = child.child_by_field_name("value");
            let children = match value_node {
                Some(v) if v.kind() == "object" => project_json_object_pairs(v, source, lines),
                Some(v) if v.kind() == "array" => project_json_array_children(v, source, lines),
                _ => Vec::new(),
            };
            out.push(make_ast_node(
                child,
                AstNodeKind::JsonPair,
                Some(key),
                None,
                children,
                lines,
            ));
        }
    }
    out
}

fn project_json_array(arr: Node<'_>, source: &str, lines: &[String]) -> AstNode {
    let children = project_json_array_children(arr, source, lines);
    make_ast_node(arr, AstNodeKind::JsonArray, None, None, children, lines)
}

fn project_json_array_children(arr: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = arr.walk();
    for child in arr.children(&mut cursor) {
        if child.kind() == "object" {
            let nested = project_json_object_pairs(child, source, lines);
            out.push(make_ast_node(
                child,
                AstNodeKind::JsonObject,
                None,
                None,
                nested,
                lines,
            ));
        } else if child.kind() == "array" {
            out.push(project_json_array(child, source, lines));
        }
    }
    out
}

fn unquote_json_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn project_html_children(parent: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if matches!(child.kind(), "element" | "script_element" | "style_element") {
            let (tag_name, sig) = extract_html_element_meta(child, source);
            let nested = project_html_children(child, source, lines);
            if !tag_name.is_empty() {
                out.push(make_ast_node(
                    child,
                    AstNodeKind::Tag,
                    Some(tag_name),
                    sig,
                    nested,
                    lines,
                ));
            }
        }
    }
    out
}

fn extract_html_element_meta(elem: Node<'_>, source: &str) -> (String, Option<String>) {
    let mut tag_name = String::new();
    let mut id_attr: Option<String> = None;
    let mut class_attr: Option<String> = None;

    let mut cursor = elem.walk();
    for child in elem.children(&mut cursor) {
        if matches!(child.kind(), "start_tag" | "self_closing_tag") {
            let mut inner_cursor = child.walk();
            for part in child.children(&mut inner_cursor) {
                if part.kind() == "tag_name" && tag_name.is_empty() {
                    tag_name = node_text(part, source).to_owned();
                } else if part.kind() == "attribute" {
                    let mut attr_name = None;
                    let mut attr_val = None;
                    let mut attr_cursor = part.walk();
                    for ac in part.children(&mut attr_cursor) {
                        if ac.kind() == "attribute_name" {
                            attr_name = Some(node_text(ac, source));
                        } else if matches!(ac.kind(), "quoted_attribute_value" | "attribute_value")
                        {
                            let raw = node_text(ac, source).trim();
                            let unquoted = raw
                                .strip_prefix('"')
                                .and_then(|s| s.strip_suffix('"'))
                                .or_else(|| {
                                    raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
                                })
                                .unwrap_or(raw);
                            if !unquoted.is_empty() {
                                attr_val = Some(unquoted.to_owned());
                            }
                        }
                    }
                    if attr_name == Some("id") {
                        id_attr = attr_val;
                    } else if attr_name == Some("class") {
                        class_attr = attr_val
                            .and_then(|v| v.split_whitespace().next().map(ToOwned::to_owned));
                    }
                }
            }
            break;
        }
    }

    let mut parts = Vec::new();
    if let Some(id) = id_attr {
        parts.push(format!("#{id}"));
    }
    if let Some(cls) = class_attr {
        parts.push(format!(".{cls}"));
    }
    let sig = if parts.is_empty() {
        None
    } else {
        Some(parts.join(""))
    };
    (tag_name, sig)
}

fn project_css_children(parent: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        match child.kind() {
            "rule_set" => {
                let mut sel_text = None;
                let mut rc = child.walk();
                for part in child.children(&mut rc) {
                    if part.kind() == "selectors" {
                        sel_text = Some(
                            node_text(part, source)
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" "),
                        );
                        break;
                    }
                }
                if let Some(name) = sel_text {
                    out.push(make_ast_node(
                        child,
                        AstNodeKind::RuleSet,
                        Some(name),
                        None,
                        Vec::new(),
                        lines,
                    ));
                }
            }
            "media_statement"
            | "supports_statement"
            | "keyframes_statement"
            | "scope_statement"
            | "at_rule" => {
                let full = node_text(child, source);
                let header = full
                    .split('{')
                    .next()
                    .unwrap_or(full)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut nested = Vec::new();
                let mut ac = child.walk();
                for part in child.children(&mut ac) {
                    if matches!(part.kind(), "block" | "keyframe_block_list") {
                        nested.extend(project_css_children(part, source, lines));
                    }
                }
                if !header.is_empty() {
                    out.push(make_ast_node(
                        child,
                        AstNodeKind::AtRule,
                        Some(header),
                        None,
                        nested,
                        lines,
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

fn project_sql_children(parent: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if child.kind() == "statement" || child.kind() == "transaction" {
            let raw = node_text(child, source).trim();
            if raw.is_empty() {
                continue;
            }
            let (name, sig) = summarize_sql_statement(raw);
            out.push(make_ast_node(
                child,
                AstNodeKind::SqlStatement,
                Some(name),
                Some(sig),
                Vec::new(),
                lines,
            ));
        }
    }
    out
}

fn summarize_sql_statement(raw: &str) -> (String, String) {
    let tokens: Vec<&str> = raw
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';'))
        .filter(|t| !t.is_empty())
        .collect();
    let verb = tokens
        .first()
        .map(|t| t.to_ascii_uppercase())
        .unwrap_or_else(|| "SQL".to_owned());

    match verb.as_str() {
        "CREATE" | "ALTER" | "DROP" => {
            // Skip optional OR REPLACE / TEMPORARY / IF NOT EXISTS
            let mut idx = 1;
            while idx < tokens.len()
                && matches!(
                    tokens[idx].to_ascii_uppercase().as_str(),
                    "OR" | "REPLACE" | "TEMP" | "TEMPORARY" | "UNIQUE"
                )
            {
                idx += 1;
            }
            let obj_kind = tokens
                .get(idx)
                .map(|t| t.to_ascii_uppercase())
                .unwrap_or_default();
            idx += 1;
            while idx < tokens.len()
                && matches!(
                    tokens[idx].to_ascii_uppercase().as_str(),
                    "IF" | "NOT" | "EXISTS"
                )
            {
                idx += 1;
            }
            let target = tokens.get(idx).copied().unwrap_or(&obj_kind);
            let clean_name = target
                .trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'))
                .to_owned();
            let sig = if obj_kind.is_empty() {
                verb
            } else {
                format!("{verb} {obj_kind}")
            };
            (clean_name, sig)
        }
        "SELECT" | "WITH" => {
            let from_table = tokens
                .windows(2)
                .find(|w| w[0].eq_ignore_ascii_case("FROM"))
                .map(|w| w[1].trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')));
            let name = match from_table {
                Some(tbl) => format!("{verb} FROM {tbl}"),
                None => verb.clone(),
            };
            (name, verb)
        }
        "UPDATE" => {
            let tbl = tokens
                .get(1)
                .map(|t| t.trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')))
                .unwrap_or("");
            let name = if tbl.is_empty() {
                verb.clone()
            } else {
                format!("UPDATE {tbl}")
            };
            (name, verb)
        }
        "INSERT" => {
            let into_tbl = tokens
                .windows(2)
                .find(|w| w[0].eq_ignore_ascii_case("INTO"))
                .map(|w| w[1].trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')));
            let name = match into_tbl {
                Some(tbl) => format!("INSERT INTO {tbl}"),
                None => verb.clone(),
            };
            (name, verb)
        }
        "DELETE" => {
            let from_tbl = tokens
                .windows(2)
                .find(|w| w[0].eq_ignore_ascii_case("FROM"))
                .map(|w| w[1].trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')));
            let name = match from_tbl {
                Some(tbl) => format!("DELETE FROM {tbl}"),
                None => verb.clone(),
            };
            (name, verb)
        }
        _ => (verb.clone(), verb),
    }
}

fn project_markdown_children(root: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut headings: Vec<(usize, AstNode)> = Vec::new();
    let mut fences: Vec<AstNode> = Vec::new();
    collect_markdown_leaves(root, source, lines, &mut headings, &mut fences);

    let total_lines = lines.len().max(1);
    // Compute exact inclusive end_line for each heading (up to the line before the next heading
    // of equal or shallower depth, trimming trailing blank lines).
    for i in 0..headings.len() {
        let level = headings[i].0;
        let next_start = headings[i + 1..]
            .iter()
            .find(|(lvl, _)| *lvl <= level)
            .map(|(_, node)| node.start_line.saturating_sub(1))
            .unwrap_or(total_lines);
        let mut end_line = next_start.max(headings[i].1.start_line);
        while end_line > headings[i].1.start_line
            && lines.get(end_line - 1).is_some_and(|l| l.trim().is_empty())
        {
            end_line -= 1;
        }
        headings[i].1.end_line = end_line;
        headings[i].1.end_col = lines
            .get(end_line.saturating_sub(1))
            .map(|l| l.chars().count())
            .unwrap_or(0);
    }

    // Build nested H1 -> H2 -> H3 hierarchy.
    let mut stack: Vec<(usize, AstNode)> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    for (level, node) in headings {
        while let Some((top_level, _)) = stack.last() {
            if *top_level >= level {
                if let Some((_, finished)) = stack.pop() {
                    if let Some((_, parent)) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push((level, node));
    }
    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }

    // Include top-level fenced code blocks for folding (never affects outline symbols).
    roots.extend(fences);
    roots.sort_by_key(|n| (n.start_line, n.start_col));
    roots
}

fn collect_markdown_leaves(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    headings: &mut Vec<(usize, AstNode)>,
    fences: &mut Vec<AstNode>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "atx_heading" => {
                let raw = node_text(child, source).trim();
                let hashes = raw.bytes().take_while(|&b| b == b'#').count().clamp(1, 6);
                let title = raw[hashes..].trim().trim_end_matches('#').trim().to_owned();
                let (sl, sc) = point_to_line_col(child.start_position(), lines);
                let end_col = lines
                    .get(sl.saturating_sub(1))
                    .map(|l| l.chars().count())
                    .unwrap_or(0);
                headings.push((
                    hashes,
                    AstNode {
                        id: 0,
                        kind: AstNodeKind::Heading,
                        name: Some(title),
                        signature: Some(format!("H{hashes}")),
                        start_line: sl,
                        end_line: sl,
                        start_col: sc,
                        end_col,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    },
                ));
            }
            "fenced_code_block" => {
                let mut ast =
                    make_ast_node(child, AstNodeKind::CodeFence, None, None, Vec::new(), lines);
                // Tree-sitter fenced_code_block often ends at col 0 of the line AFTER the closing ```.
                if child.end_position().column == 0 && ast.end_line > ast.start_line {
                    ast.end_line -= 1;
                    ast.end_col = lines
                        .get(ast.end_line.saturating_sub(1))
                        .map(|l| l.chars().count())
                        .unwrap_or(0);
                }
                fences.push(ast);
            }
            _ => {
                if child.child_count() > 0 {
                    collect_markdown_leaves(child, source, lines, headings, fences);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2. AST-Parent Smart Selection (`extend_selection`)
// ---------------------------------------------------------------------------

/// Collects strictly nested AST node selection candidates walking upward from the deepest
/// Tree-sitter node covering `selection` up to the root node.
#[must_use]
pub fn ts_selection_ancestors(
    ts_tree: &Tree,
    lines: &[String],
    selection: SelectionRange,
) -> Vec<SelectionRange> {
    let start_point = line_col_to_point(selection.start_line, selection.start_col, lines);
    let end_point = line_col_to_point(selection.end_line, selection.end_col, lines);

    let root = ts_tree.root_node();
    let mut current = root.descendant_for_point_range(start_point, end_point);
    let mut out = Vec::new();

    while let Some(node) = current {
        let (sl, sc) = point_to_line_col(node.start_position(), lines);
        let (el, ec) = point_to_line_col(node.end_position(), lines);
        out.push(SelectionRange::new(sl, sc, el, ec));
        current = node.parent();
    }
    out
}

/// Returns `true` if a Tree-sitter node kind represents a meaningful editable semantic block
/// (function, method, class, struct, impl, control-flow block, or element) for Inline-Edit.
fn is_editable_enclosing_block_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "arrow_function"
            | "method_definition"
            | "class_declaration"
            | "interface_declaration"
            | "type_alias_declaration"
            | "enum_declaration"
            | "if_statement"
            | "for_statement"
            | "for_in_statement"
            | "while_statement"
            | "switch_statement"
            | "try_statement"
            | "function_item"
            | "impl_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "mod_item"
            | "match_expression"
            | "if_expression"
            | "loop_expression"
            | "for_expression"
            | "while_expression"
            | "function_definition"
            | "class_definition"
            | "method_declaration"
            | "constructor_declaration"
            | "jsx_element"
            | "jsx_self_closing_element"
            | "element"
            | "rule_set"
            | "object"
            | "statement_block"
            | "block"
    )
}

/// Resolves the tightest meaningful Tree-sitter AST block enclosing `caret`, anchored to exact
/// Rope 1-based `(line, column)` coordinates and UTF-8 byte offsets `[start_byte, end_byte)`.
#[must_use]
pub fn ts_enclosing_block(
    ts_tree: &Tree,
    doc: &Document,
    caret: EditorPosition,
) -> Option<EnclosingBlockRange> {
    let rope = doc.rope();
    if rope.len_bytes() == 0 {
        return None;
    }
    let char_idx = doc.pos_to_char(caret);
    let byte_idx = rope.char_to_byte(char_idx).min(rope.len_bytes());
    let row = caret
        .line
        .saturating_sub(1)
        .min(doc.line_count().saturating_sub(1));
    let line_start_byte = rope.line_to_byte(row);
    let col_byte = byte_idx.saturating_sub(line_start_byte);
    let point = Point::new(row, col_byte);

    let root = ts_tree.root_node();
    let mut current = root.descendant_for_point_range(point, point);
    let mut fallback_block: Option<Node<'_>> = None;

    while let Some(node) = current {
        let kind = node.kind();
        let is_root = node.parent().is_none();
        if !is_root && is_editable_enclosing_block_kind(kind) {
            if matches!(kind, "block" | "statement_block" | "object") {
                if fallback_block.is_none() {
                    fallback_block = Some(node);
                }
            } else {
                return build_enclosing_block_range(node, doc);
            }
        }
        current = node.parent();
    }

    fallback_block.and_then(|node| build_enclosing_block_range(node, doc))
}

fn build_enclosing_block_range(node: Node<'_>, doc: &Document) -> Option<EnclosingBlockRange> {
    let rope = doc.rope();
    let total_bytes = rope.len_bytes();
    let start_byte = node.start_byte().min(total_bytes);
    let end_byte = node.end_byte().clamp(start_byte, total_bytes);
    if start_byte >= end_byte {
        return None;
    }
    let start_char = rope.byte_to_char(start_byte);
    let end_char = rope.byte_to_char(end_byte);
    let start_pos = doc.char_to_pos(start_char);
    let end_pos = doc.char_to_pos(end_char);
    let text = doc.slice_chars(start_char, end_char);
    Some(EnclosingBlockRange {
        node_kind: node.kind().to_string(),
        start_line: start_pos.line,
        start_column: start_pos.column,
        end_line: end_pos.line,
        end_column: end_pos.column,
        start_byte,
        end_byte,
        text,
        buffer_version: doc.revision(),
    })
}

/// Tree-sitter semantic text-object category for Vim (`if`/`af`, `ic`/`ac`, `ia`/`aa`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TsTextObjectKind {
    Function,
    Class,
    Parameter,
}

fn is_ts_function_node(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "method_definition"
            | "arrow_function"
            | "function_item"
            | "closure_expression"
            | "function_definition"
            | "method_declaration"
            | "constructor_declaration"
            | "func_literal"
    )
}

fn is_ts_class_node(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "abstract_class_declaration"
            | "class_definition"
            | "interface_declaration"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "impl_item"
            | "record_declaration"
            | "enum_declaration"
            | "type_spec"
    )
}

fn is_ts_param_container(kind: &str) -> bool {
    matches!(
        kind,
        "formal_parameters"
            | "parameters"
            | "arguments"
            | "argument_list"
            | "parameter_list"
            | "type_parameters"
            | "type_arguments"
    )
}

fn find_inner_body_node<'a>(node: Node<'a>) -> Option<Node<'a>> {
    if let Some(body) = node.child_by_field_name("body") {
        return Some(body);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(
            child.kind(),
            "statement_block"
                | "block"
                | "class_body"
                | "declaration_list"
                | "field_declaration_list"
                | "enum_variant_list"
                | "interface_body"
                | "object_type"
                | "suite"
        ) {
            return Some(child);
        }
    }
    None
}

/// Resolves a Tree-sitter text-object char range `[start_char, end_char)` around `caret`
/// for Vim `if`/`af`, `ic`/`ac`, and `ia`/`aa`.
#[must_use]
pub fn ts_text_object_char_range(
    ts_tree: &Tree,
    doc: &Document,
    caret: EditorPosition,
    kind: TsTextObjectKind,
    around: bool,
) -> Option<(usize, usize)> {
    let rope = doc.rope();
    let total_bytes = rope.len_bytes();
    if total_bytes == 0 {
        return None;
    }
    let char_idx = doc.pos_to_char(caret);
    let byte_idx = rope.char_to_byte(char_idx).min(total_bytes);
    let row = caret
        .line
        .saturating_sub(1)
        .min(doc.line_count().saturating_sub(1));
    let line_start_byte = rope.line_to_byte(row);
    let col_byte = byte_idx.saturating_sub(line_start_byte);
    let point = Point::new(row, col_byte);

    let root = ts_tree.root_node();
    let mut current = root.descendant_for_point_range(point, point);

    if kind == TsTextObjectKind::Parameter {
        while let Some(node) = current {
            if let Some(parent) = node.parent()
                && is_ts_param_container(parent.kind())
                && node.is_named()
            {
                let mut start_byte = node.start_byte().min(total_bytes);
                let mut end_byte = node.end_byte().clamp(start_byte, total_bytes);
                if around {
                    // Expand to consume trailing `, ` or leading `, ` if last parameter.
                    let mut next = node.next_sibling();
                    while let Some(s) = next {
                        if s.kind() == "," {
                            end_byte = s.end_byte().clamp(start_byte, total_bytes);
                            let mut next_char = rope.byte_to_char(end_byte);
                            while next_char < rope.len_chars() && rope.char(next_char) == ' ' {
                                next_char += 1;
                            }
                            end_byte = rope.char_to_byte(next_char);
                            break;
                        }
                        if s.is_named() {
                            break;
                        }
                        next = s.next_sibling();
                    }
                    if end_byte == node.end_byte().clamp(start_byte, total_bytes) {
                        let mut prev = node.prev_sibling();
                        while let Some(s) = prev {
                            if s.kind() == "," {
                                start_byte = s.start_byte().min(total_bytes);
                                break;
                            }
                            if s.is_named() {
                                break;
                            }
                            prev = s.prev_sibling();
                        }
                    }
                }
                let sc = rope.byte_to_char(start_byte);
                let ec = rope.byte_to_char(end_byte);
                return (ec > sc).then_some((sc, ec));
            }
            current = node.parent();
        }
        return None;
    }

    while let Some(node) = current {
        let matches_kind = match kind {
            TsTextObjectKind::Function => is_ts_function_node(node.kind()),
            TsTextObjectKind::Class => is_ts_class_node(node.kind()),
            TsTextObjectKind::Parameter => false,
        };
        if matches_kind {
            if around {
                let sc = rope.byte_to_char(node.start_byte().min(total_bytes));
                let ec = rope.byte_to_char(node.end_byte().min(total_bytes));
                return (ec > sc).then_some((sc, ec));
            }
            if let Some(body) = find_inner_body_node(node) {
                let mut sc = rope.byte_to_char(body.start_byte().min(total_bytes));
                let mut ec = rope.byte_to_char(body.end_byte().min(total_bytes));
                if ec > sc + 1 && rope.char(sc) == '{' && rope.char(ec - 1) == '}' {
                    sc += 1;
                    ec -= 1;
                    if sc < ec && rope.char(sc) == '\n' {
                        sc += 1;
                    }
                }
                return (ec >= sc).then_some((sc, ec));
            }
            let sc = rope.byte_to_char(node.start_byte().min(total_bytes));
            let ec = rope.byte_to_char(node.end_byte().min(total_bytes));
            return (ec > sc).then_some((sc, ec));
        }
        current = node.parent();
    }
    None
}

fn line_col_to_point(line_1: usize, col_0: usize, lines: &[String]) -> Point {
    let row = line_1.saturating_sub(1);
    let byte_col = lines
        .get(row)
        .map(|line| {
            line.char_indices()
                .nth(col_0)
                .map(|(idx, _)| idx)
                .unwrap_or(line.len())
        })
        .unwrap_or(0);
    Point::new(row, byte_col)
}

// ---------------------------------------------------------------------------
// 3. Viewport-Bounded Tree-sitter Syntax Highlighting
// ---------------------------------------------------------------------------

/// Highlights a single 0-based `line_idx` from a parsed Tree-sitter [`Tree`] in
/// `O(log N + visible_tokens)` by pruning subtrees outside `line_idx`.
#[must_use]
pub fn ts_highlight_line(
    ts_tree: &Tree,
    line_text: &str,
    line_idx: usize,
    lang: LanguageId,
) -> Vec<HighlightSpan> {
    if line_text.is_empty() {
        return Vec::new();
    }
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut cursor = ts_tree.root_node().walk();
    let target_point = Point::new(line_idx, 0);

    // O(log N) DFS using Tree-sitter's binary-search `goto_first_child_for_point` and early exit
    // as soon as sibling nodes start past `line_idx` (avoids scanning thousands of top-level nodes).
    let mut visit_children = true;
    loop {
        let node = cursor.node();
        let start = node.start_position();
        let end = node.end_position();

        // Siblings are ordered by source position: once past `line_idx`, pop up to parent immediately.
        if start.row > line_idx {
            if cursor.goto_parent() {
                visit_children = false;
                continue;
            }
            break;
        }

        let overlaps = start.row <= line_idx && end.row >= line_idx;

        if visit_children && overlaps {
            if let Some(token_kind) = classify_ts_highlight_node(node, lang) {
                let s_byte = if start.row == line_idx {
                    start.column.min(line_text.len())
                } else {
                    0
                };
                let e_byte = if end.row == line_idx {
                    end.column.min(line_text.len())
                } else {
                    line_text.len()
                };
                if e_byte > s_byte {
                    let start_col = byte_to_char_col(line_text, s_byte);
                    let end_col = byte_to_char_col(line_text, e_byte);
                    push_ts_span(&mut spans, start_col, end_col, token_kind);
                }
                // Don't descend into comments/strings/regexes except template substitutions.
                let descend = matches!(
                    node.kind(),
                    "template_string" | "template_substitution" | "jsx_expression"
                );
                if descend && cursor.goto_first_child_for_point(target_point).is_some() {
                    continue;
                }
            } else if cursor.goto_first_child_for_point(target_point).is_some() {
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

    spans
}

fn byte_to_char_col(line: &str, byte_col: usize) -> usize {
    let mut safe = byte_col.min(line.len());
    while safe > 0 && !line.is_char_boundary(safe) {
        safe -= 1;
    }
    line[..safe].chars().count()
}

fn push_ts_span(spans: &mut Vec<HighlightSpan>, start_col: usize, end_col: usize, kind: TokenKind) {
    if start_col >= end_col || kind == TokenKind::Plain {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.end_col > start_col {
            return;
        }
        if last.token_kind == kind && last.end_col == start_col {
            last.end_col = end_col;
            return;
        }
    }
    spans.push(HighlightSpan {
        start_col,
        end_col,
        token_kind: kind,
    });
}

fn classify_ts_highlight_node(node: Node<'_>, lang: LanguageId) -> Option<TokenKind> {
    let kind = node.kind();

    // Comments across all grammars
    if kind.contains("comment") {
        return Some(TokenKind::Comment);
    }

    // Strings / chars / regexes
    if kind == "string" && lang == LanguageId::Python {
        // Let Python f-strings with `{expr}` interpolations descend so expressions highlight.
        let mut cursor = node.walk();
        let has_interpolation = node
            .named_children(&mut cursor)
            .any(|c| c.kind() == "interpolation");
        if has_interpolation {
            return None;
        }
        return Some(TokenKind::String);
    }

    if matches!(
        kind,
        "string"
            | "string_start"
            | "string_content"
            | "string_end"
            | "escape_sequence"
            | "string_literal"
            | "raw_string_literal"
            | "char_literal"
            | "character_literal"
            | "string_fragment"
            | "multiline_string_fragment"
            | "regex"
            | "regex_pattern"
            | "quoted_attribute_value"
            | "string_value"
            | "literal"
            | "code_fence_content"
    ) {
        if lang == LanguageId::Json
            && node
                .parent()
                .is_some_and(|p| p.kind() == "pair" && p.child_by_field_name("key") == Some(node))
        {
            return Some(TokenKind::Property);
        }
        return Some(TokenKind::String);
    }

    if kind == "template_string" {
        return None; // Let children highlight fragments vs `${...}` expressions
    }

    // Numbers & booleans
    if matches!(
        kind,
        "number"
            | "integer"
            | "float"
            | "integer_literal"
            | "float_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "integer_value"
            | "float_value"
            | "color_value"
            | "plain_value"
    ) {
        return Some(TokenKind::Number);
    }

    if matches!(
        kind,
        "true" | "false" | "null" | "null_literal" | "none" | "undefined" | "boolean_literal"
    ) {
        return Some(TokenKind::Keyword);
    }

    // Java annotations (`@Override`, `@Test`, etc.)
    if lang == LanguageId::Java
        && matches!(kind, "identifier" | "scoped_identifier")
        && node.parent().is_some_and(|p| {
            matches!(p.kind(), "marker_annotation" | "annotation")
                && p.child_by_field_name("name") == Some(node)
        })
    {
        return Some(TokenKind::Type);
    }

    // Types
    if matches!(
        kind,
        "type_identifier"
            | "predefined_type"
            | "primitive_type"
            | "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "void_type"
            | "metavariable"
            | "tag_name"
            | "class_name"
            | "id_name"
    ) {
        if lang == LanguageId::Java && kind == "type_identifier" && node.byte_range().len() == 3 {
            // Contextual `var` local variable type inference parses as `type_identifier` in some Java grammars.
            if node.parent().is_some_and(|p| {
                matches!(
                    p.kind(),
                    "local_variable_declaration" | "enhanced_for_statement" | "inferred_parameters"
                )
            }) {
                // Keep `type_identifier` as Type except exact `var` handled in keyword check below when unnamed.
            }
        }
        return Some(TokenKind::Type);
    }

    // Function & method identifiers (checked BEFORE properties so member calls
    // like `document.getElementById(...)`, `vec.push(...)`, and `items.append(...)` get Function tokens).
    if matches!(
        kind,
        "identifier" | "field_identifier" | "property_identifier"
    ) && let Some(parent) = node.parent()
    {
        let pk = parent.kind();
        if lang == LanguageId::Python {
            if pk == "class_definition" && parent.child_by_field_name("name") == Some(node) {
                return Some(TokenKind::Type);
            }
            if pk == "type"
                || parent
                    .parent()
                    .is_some_and(|gp| gp.kind() == "type" || gp.kind() == "generic_type")
            {
                return Some(TokenKind::Type);
            }
            if pk == "decorator" {
                return Some(TokenKind::Keyword);
            }
        }
        let is_decl_name = parent.child_by_field_name("name") == Some(node)
            && matches!(
                pk,
                "function_declaration"
                    | "generator_function_declaration"
                    | "function_definition"
                    | "function_item"
                    | "function_signature_item"
                    | "method_definition"
                    | "method_signature"
                    | "method_declaration"
                    | "constructor_declaration"
                    | "compact_constructor_declaration"
            );
        let is_call_fn = (parent.child_by_field_name("function") == Some(node)
            && matches!(pk, "call_expression" | "call" | "macro_invocation"))
            || (parent.child_by_field_name("name") == Some(node) && pk == "method_invocation")
            || (parent.child_by_field_name("constructor") == Some(node) && pk == "new_expression");
        let is_member_call = matches!(pk, "member_expression" | "field_expression" | "attribute")
            && (parent.child_by_field_name("property") == Some(node)
                || parent.child_by_field_name("field") == Some(node)
                || parent.child_by_field_name("attribute") == Some(node))
            && parent.parent().is_some_and(|gp| {
                matches!(gp.kind(), "call_expression" | "call")
                    && gp.child_by_field_name("function") == Some(parent)
            });
        if is_decl_name || is_call_fn || is_member_call {
            return Some(TokenKind::Function);
        }
        if lang == LanguageId::Python
            && pk == "attribute"
            && parent.child_by_field_name("attribute") == Some(node)
        {
            return Some(TokenKind::Property);
        }
        if lang == LanguageId::Java {
            if pk == "field_access" && parent.child_by_field_name("field") == Some(node) {
                return Some(TokenKind::Property);
            }
            if matches!(
                pk,
                "class_declaration"
                    | "interface_declaration"
                    | "enum_declaration"
                    | "record_declaration"
                    | "annotation_type_declaration"
            ) && parent.child_by_field_name("name") == Some(node)
            {
                return Some(TokenKind::Type);
            }
        }
    }

    // Properties & attributes
    if matches!(
        kind,
        "property_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "field_identifier"
            | "property_name"
            | "attribute_name"
    ) {
        return Some(TokenKind::Property);
    }

    // Markdown headings
    if matches!(kind, "atx_heading" | "setext_heading") {
        return Some(TokenKind::Keyword);
    }

    // Unnamed leaf tokens: keywords vs operators
    if !node.is_named() && node.child_count() == 0 {
        if kind == "non-sealed"
            || kind.starts_with('@')
            || (kind.len() >= 2 && kind.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_'))
        {
            return Some(TokenKind::Keyword);
        }
        if matches!(
            kind,
            "+" | "-"
                | "*"
                | "/"
                | "%"
                | "="
                | "=="
                | "==="
                | "!="
                | "!=="
                | "<"
                | "<="
                | ">"
                | ">="
                | "=>"
                | "->"
                | "&&"
                | "||"
                | "!"
                | "&"
                | "|"
                | "::"
                | "?"
                | ":"
                | "??"
        ) {
            if kind == ":"
                && node
                    .parent()
                    .is_some_and(|p| matches!(p.kind(), "pair" | "type_annotation"))
            {
                return None;
            }
            return Some(TokenKind::Operator);
        }
    }

    // SQL keyword nodes (`keyword_select`, `keyword_from`, etc.)
    if lang == LanguageId::Sql && kind.starts_with("keyword_") {
        return Some(TokenKind::Keyword);
    }

    None
}

// ---------------------------------------------------------------------------
// 4. Grammar-Aware Bracket Colorization
// ---------------------------------------------------------------------------

/// Computes grammar-aware bracket colorization spans from a Tree-sitter [`Tree`],
/// guaranteeing brackets inside strings, Rust raw strings (`r#"}"#`), JS regexes (`/}/`),
/// and comments are never treated as code delimiters.
#[must_use]
pub fn ts_compute_bracket_color_spans(
    ts_tree: &Tree,
    text: &str,
    lines: &[String],
    first_line_1: usize,
    visible_rows: usize,
) -> Vec<BracketColorSpan> {
    if visible_rows == 0 || lines.is_empty() {
        return Vec::new();
    }
    let end_line_1 = first_line_1.saturating_add(visible_rows);
    let mut spans: Vec<BracketColorSpan> = Vec::new();
    let mut stack: Vec<(usize, char, u8)> = Vec::new();

    let mut cursor = ts_tree.root_node().walk();
    let mut visit_children = true;

    loop {
        let node = cursor.node();
        let kind = node.kind();

        // Skip comments, string literals, raw strings, and regexes completely.
        let skip_subtree = visit_children
            && (kind.contains("comment")
                || matches!(
                    kind,
                    "string"
                        | "string_literal"
                        | "raw_string_literal"
                        | "char_literal"
                        | "character_literal"
                        | "multiline_string_fragment"
                        | "regex"
                        | "regex_pattern"
                        | "quoted_attribute_value"
                        | "string_fragment"
                ));

        if visit_children && !skip_subtree {
            if node.child_count() == 0 {
                let raw = node_text(node, text);
                let bracket_ch = match raw {
                    "(" => Some('('),
                    ")" => Some(')'),
                    "[" => Some('['),
                    "]" => Some(']'),
                    "{" | "${" => Some('{'),
                    "}" => Some('}'),
                    _ => None,
                };
                if let Some(ch) = bracket_ch {
                    let mut pos = node.start_position();
                    if raw == "${" {
                        pos.column = pos.column.saturating_add(1);
                    }
                    let (line_number, col) = point_to_line_col(pos, lines);
                    if matches!(ch, '(' | '[' | '{') {
                        let depth = (stack.len() % 6) as u8;
                        let span_idx = spans.len();
                        spans.push(BracketColorSpan {
                            line_number,
                            col,
                            ch,
                            depth,
                            unmatched: true,
                        });
                        stack.push((span_idx, ch, depth));
                    } else if let Some(match_idx) = stack
                        .iter()
                        .rposition(|(_, open, _)| matches_pair(*open, ch))
                    {
                        let (open_span_idx, _, depth) = stack.remove(match_idx);
                        if let Some(open_span) = spans.get_mut(open_span_idx) {
                            open_span.unmatched = false;
                        }
                        spans.push(BracketColorSpan {
                            line_number,
                            col,
                            ch,
                            depth,
                            unmatched: false,
                        });
                    } else {
                        spans.push(BracketColorSpan {
                            line_number,
                            col,
                            ch,
                            depth: 0,
                            unmatched: true,
                        });
                    }
                }
            } else if cursor.goto_first_child() {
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

    spans
        .into_iter()
        .filter(|s| s.line_number >= first_line_1 && s.line_number < end_line_1)
        .collect()
}

const fn matches_pair(open: char, close: char) -> bool {
    matches!((open, close), ('(', ')') | ('[', ']') | ('{', '}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_js_member_method_calls_as_function_and_object_keys_as_property() {
        let src = "const el = {\n  scrollProgress: document.getElementById('scroll-progress'),\n  map: new Map(),\n};\n";
        let tree = parse_with_tree_sitter(src, LanguageId::JavaScript, None).expect("js tree");
        let lines: Vec<&str> = src.lines().collect();

        let line2_text = lines[1];
        let line2 = ts_highlight_line(&tree, line2_text, 1, LanguageId::JavaScript);
        let key_start = line2_text.find("scrollProgress").expect("key");
        let call_start = line2_text.find("getElementById").expect("call");
        let colon_pos = line2_text.find(':').expect("colon");

        assert!(line2.iter().any(|s| {
            s.start_col == key_start
                && s.end_col == key_start + "scrollProgress".len()
                && s.token_kind == TokenKind::Property
        }));
        assert!(line2.iter().any(|s| {
            s.start_col == call_start
                && s.end_col == call_start + "getElementById".len()
                && s.token_kind == TokenKind::Function
        }));
        assert!(
            !line2
                .iter()
                .any(|s| s.start_col == colon_pos && s.token_kind == TokenKind::Operator)
        );

        let line3_text = lines[2];
        let line3 = ts_highlight_line(&tree, line3_text, 2, LanguageId::JavaScript);
        let map_start = line3_text.find("Map").expect("Map");
        assert!(line3.iter().any(|s| {
            s.start_col == map_start
                && s.end_col == map_start + 3
                && s.token_kind == TokenKind::Function
        }));
    }

    #[test]
    fn highlights_and_projects_python_ast_with_decorators_fstrings_and_types() {
        let src = r#"import os
from dataclasses import dataclass

@dataclass
class UserService:
    """Service docstring."""

    async def greet(self, names: list[str]) -> str:
        msg = f"Hello {names[0]}"
        self.items.append(msg)
        return msg
"#;
        let tree = parse_with_tree_sitter(src, LanguageId::Python, None).expect("python tree");
        let lines: Vec<String> = src.lines().map(ToOwned::to_owned).collect();

        // Check Tree-sitter AST projection (imports, class, method with signature)
        let children = build_ast_children_from_ts(&tree, src, &lines, LanguageId::Python);
        assert!(children.iter().any(|n| n.kind == AstNodeKind::ImportGroup));
        let cls = children
            .iter()
            .find(|n| n.kind == AstNodeKind::Class && n.name.as_deref() == Some("UserService"))
            .expect("UserService class node");
        assert!(
            cls.signature
                .as_deref()
                .is_some_and(|s| s.contains("@dataclass"))
        );
        let method = cls
            .children
            .iter()
            .find(|n| n.kind == AstNodeKind::Method && n.name.as_deref() == Some("greet"))
            .expect("greet method node");
        assert!(
            method
                .signature
                .as_deref()
                .is_some_and(|s| s.contains("-> str"))
        );

        // Check viewport highlighting: class name as Type, function name as Function, member call as Function
        let class_line = &lines[4];
        let class_spans = ts_highlight_line(&tree, class_line, 4, LanguageId::Python);
        let svc_col = class_line.find("UserService").expect("UserService col");
        assert!(
            class_spans
                .iter()
                .any(|s| { s.start_col == svc_col && s.token_kind == TokenKind::Type })
        );

        let fn_line = &lines[7];
        let fn_spans = ts_highlight_line(&tree, fn_line, 7, LanguageId::Python);
        let greet_col = fn_line.find("greet").expect("greet col");
        assert!(
            fn_spans
                .iter()
                .any(|s| { s.start_col == greet_col && s.token_kind == TokenKind::Function })
        );

        let call_line = &lines[9];
        let call_spans = ts_highlight_line(&tree, call_line, 9, LanguageId::Python);
        let append_col = call_line.find("append").expect("append col");
        let items_col = call_line.find("items").expect("items col");
        assert!(
            call_spans
                .iter()
                .any(|s| { s.start_col == append_col && s.token_kind == TokenKind::Function })
        );
        assert!(
            call_spans
                .iter()
                .any(|s| { s.start_col == items_col && s.token_kind == TokenKind::Property })
        );
    }

    #[test]
    fn java_treesitter_highlights_java21_syntax_folds_outline_and_default_indent() {
        use crate::ast::extract_structure_outline;
        use crate::document::Document;
        use crate::folding::{FoldKind, compute_fold_ranges};
        use crate::highlight::{LexState, tokenize_line};
        use crate::session::EditorSession;
        use std::path::Path;

        assert_eq!(LanguageId::from_extension("java"), LanguageId::Java);
        assert_eq!(
            LanguageId::from_path(Path::new("src/main/java/com/acme/OrderService.java")),
            LanguageId::Java
        );

        let src = r#"package com.acme;

import java.util.List;
import java.util.Optional;

/**
 * Order service Javadoc.
 * @since 21
 */
public sealed interface Shape permits Circle, Rect {
    double area();
}

public record Circle(double radius) implements Shape {
    @Override
    public double area() {
        var json = """
            {"kind": "circle"}
            """;
        var label = switch ((int) radius) {
            case 0 -> "zero";
            default -> json;
        };
        return Math.PI * radius * radius + label.length();
    }
}

public enum Status {
    OPEN,
    CLOSED;

    public boolean isDone() {
        return this == CLOSED;
    }
}

public class OrderService {
    private final List<String> items;

    public OrderService(List<String> items) {
        this.items = items;
    }
}
"#;

        // 1. Tree-sitter parse + Java 21 highlighting
        let tree = parse_with_tree_sitter(src, LanguageId::Java, None).expect("java tree");
        let lines: Vec<&str> = src.lines().collect();

        let sealed_idx = lines
            .iter()
            .position(|l| l.contains("public sealed interface Shape permits"))
            .expect("sealed line");
        let sealed_spans =
            ts_highlight_line(&tree, lines[sealed_idx], sealed_idx, LanguageId::Java);
        let sealed_col = lines[sealed_idx].find("sealed").expect("sealed");
        let permits_col = lines[sealed_idx].find("permits").expect("permits");
        assert!(
            sealed_spans
                .iter()
                .any(|s| { s.start_col == sealed_col && s.token_kind == TokenKind::Keyword })
        );
        assert!(
            sealed_spans
                .iter()
                .any(|s| { s.start_col == permits_col && s.token_kind == TokenKind::Keyword })
        );

        let record_idx = lines
            .iter()
            .position(|l| l.contains("public record Circle"))
            .expect("record line");
        let record_spans =
            ts_highlight_line(&tree, lines[record_idx], record_idx, LanguageId::Java);
        let record_col = lines[record_idx].find("record").expect("record");
        assert!(
            record_spans
                .iter()
                .any(|s| { s.start_col == record_col && s.token_kind == TokenKind::Keyword })
        );

        let ann_idx = lines
            .iter()
            .position(|l| l.contains("@Override"))
            .expect("annotation line");
        let ann_spans = ts_highlight_line(&tree, lines[ann_idx], ann_idx, LanguageId::Java);
        assert!(
            ann_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Type || s.token_kind == TokenKind::Keyword)
        );

        let text_block_idx = lines
            .iter()
            .position(|l| l.contains(r#"{"kind": "circle"}"#))
            .expect("text block line");
        let tb_spans = ts_highlight_line(
            &tree,
            lines[text_block_idx],
            text_block_idx,
            LanguageId::Java,
        );
        assert!(tb_spans.iter().any(|s| s.token_kind == TokenKind::String));

        // 2. Lexical fallback highlighter handles text blocks and annotations
        let (_, tb_state1) = tokenize_line(LanguageId::Java, "var s = \"\"\"", LexState::Normal);
        assert_eq!(tb_state1, LexState::TextBlock);
        let (tb_mid, tb_state2) = tokenize_line(LanguageId::Java, "  hello", tb_state1);
        assert_eq!(tb_state2, LexState::TextBlock);
        assert!(tb_mid.iter().any(|s| s.token_kind == TokenKind::String));
        let (_, tb_state3) = tokenize_line(LanguageId::Java, "  \"\"\";", tb_state2);
        assert_eq!(tb_state3, LexState::Normal);

        // 3. Outline includes package, interface, record, enum, class, methods, constructor, fields
        let outline = extract_structure_outline(src, LanguageId::Java);
        let top_names: Vec<&str> = outline.iter().map(|s| s.name.as_str()).collect();
        assert!(top_names.contains(&"com.acme"));
        assert!(top_names.contains(&"Shape"));
        assert!(top_names.contains(&"Circle"));
        assert!(top_names.contains(&"Status"));
        assert!(top_names.contains(&"OrderService"));

        // 4. Folding includes imports, Javadoc comment, interface, record, enum, class, methods, switch
        let folds = compute_fold_ranges(src, LanguageId::Java);
        assert!(folds.iter().any(|f| f.kind == FoldKind::Imports));
        assert!(folds.iter().any(|f| f.kind == FoldKind::Comment));
        assert!(
            folds
                .iter()
                .any(|f| f.kind == FoldKind::Class && f.label == "Circle")
        );
        assert!(
            folds
                .iter()
                .any(|f| f.kind == FoldKind::Class && f.label == "Shape")
        );
        assert!(
            folds
                .iter()
                .any(|f| f.kind == FoldKind::Class && f.label == "Status")
        );
        assert!(
            folds
                .iter()
                .any(|f| f.kind == FoldKind::Class && f.label == "OrderService")
        );
        assert!(
            folds
                .iter()
                .any(|f| f.kind == FoldKind::Function && f.label == "area")
        );
        assert!(
            folds
                .iter()
                .any(|f| f.kind == FoldKind::Function && f.label == "OrderService")
        );
        assert!(folds.iter().any(|f| f.kind == FoldKind::Block));

        // 5. Default 4-space indentation for Java files
        let doc = Document::from_text(src).with_path("src/OrderService.java");
        let session = EditorSession::from_document(doc);
        assert_eq!(session.language(), LanguageId::Java);
        assert!(!session.indent_style().use_tabs);
        assert_eq!(session.indent_style().size, 4);
    }
}
