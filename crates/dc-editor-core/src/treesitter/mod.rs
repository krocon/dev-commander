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

mod ast_code;
mod ast_data_markup;
mod ast_rust_python;
mod highlight_brackets;
mod navigation;
#[cfg(test)]
mod tests;

pub use ast_code::build_ast_children_from_ts;
pub use highlight_brackets::{ts_compute_bracket_color_spans, ts_highlight_line};
pub use navigation::{
    TsTextObjectKind, ts_enclosing_block, ts_selection_ancestors, ts_text_object_char_range,
};

use ast_data_markup::*;
use ast_rust_python::*;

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
