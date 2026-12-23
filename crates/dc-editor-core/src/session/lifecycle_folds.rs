use super::*;

impl EditorSession {
    pub fn from_text(text: &str) -> Self {
        Self::from_document(Document::from_text(text))
    }

    pub fn from_document(document: Document) -> Self {
        let first_line = (document.line_count() > 0).then(|| document.line_prefix_chars(0, 256));
        let detected_pack =
            detect_language_pack_id_for_path(document.path(), first_line.as_deref());
        let language = match detected_pack.as_deref() {
            Some(pack_id) => {
                let mapped = language_id_for_pack_id(pack_id);
                if mapped != LanguageId::PlainText {
                    mapped
                } else {
                    LanguageId::from_path_and_content(document.path(), first_line.as_deref())
                }
            }
            None => LanguageId::from_path_and_content(document.path(), first_line.as_deref()),
        };
        let indent_style = indent_style_for_pack_or_language(detected_pack.as_deref(), language);
        let mut ts_state = IncrementalTsState::new_with_pack(language, detected_pack);
        let _ = ts_state.ensure_parsed_if_sync(&document);
        Self {
            document,
            carets: vec![Caret::at(EditorPosition::new(1, 1))],
            secondary_carets: vec![Caret::at(EditorPosition::new(1, 1))],
            cursor_history: Vec::new(),
            block_selection: None,
            virtual_space: false,
            scroll: ScrollOffset::default(),
            secondary_scroll: ScrollOffset::default(),
            indent_style,
            tab_size: indent_style.size.clamp(1, 16),
            highlighter: Highlighter::new(language),
            ts_state,
            decorations: DecorationStore::new(),
            read_only: false,
            read_only_reason: None,
            collapsed_folds: BTreeSet::new(),
            fold_ranges: Vec::new(),
            fold_ranges_rev: None,
            semantic_tokens: Vec::new(),
            vim: VimState::default(),
            ignored_spell_words: BTreeSet::new(),
            bookmarks: BookmarkLineTracker::new(),
        }
    }

    /// Replaces the tracked bookmark lines for this session from the persistent store.
    pub fn sync_tracked_bookmarks(&mut self, entries: Vec<TrackedBookmarkLine>) {
        self.bookmarks
            .sync_from_store(entries, self.line_count(), self.document.state_id());
    }

    /// Returns the live in-memory tracked bookmark lines for this session.
    #[must_use]
    pub fn tracked_bookmarks(&self) -> &[TrackedBookmarkLine] {
        self.bookmarks.entries()
    }

    /// Returns `true` when any tracked bookmark line differs from its last persisted line.
    #[must_use]
    pub fn has_dirty_tracked_bookmarks(&self) -> bool {
        self.bookmarks.has_line_changes()
    }

    /// Marks the current tracked bookmark lines as persisted to `BookmarkStore`.
    pub fn mark_tracked_bookmarks_persisted(&mut self) {
        self.bookmarks.mark_persisted();
    }

    pub fn open_file(path: &Path, cancel: Option<&AtomicBool>) -> DcResult<Self> {
        if dc_core::is_raster_image_path(path) {
            let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
            if !meta.is_file() {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Path is not a regular file",
                    path,
                ));
            }
            let doc = Document::from_text("").with_path(path.to_path_buf());
            let mut session = Self::from_document(doc);
            session.set_read_only_with_reason(Some(ReadOnlyReason::BinaryAsset));
            return Ok(session);
        }
        if dc_core::sniff_is_binary_file(path)? {
            let byte_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("binary file");
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "Binary file '{name}' ({}) cannot be displayed in the editor",
                    dc_core::format_byte_size(byte_len)
                ),
                path,
            ));
        }
        let doc = Document::open_file(path, cancel)?;
        let mut session = Self::from_document(doc);
        if let Some(reason) = detect_read_only_reason(path) {
            session.set_read_only_with_reason(Some(reason));
        }
        Ok(session)
    }

    pub fn atomic_save(&mut self, target: Option<&Path>) -> DcResult<()> {
        self.enforce_writable()?;
        self.document.atomic_save(target)?;
        if let Some(path) = self.document.path() {
            let detected = LanguageId::from_path(path);
            if detected != LanguageId::PlainText {
                self.highlighter.set_language(detected);
                self.ts_state.set_language(detected);
                let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
            }
        }
        Ok(())
    }

    /// Evaluates the authoritative graded [`LargeFileProfile`] for this session.
    #[must_use]
    pub fn large_file_profile(&self) -> LargeFileProfile {
        evaluate_large_file_profile(
            self.document.len_bytes(),
            self.document.line_count(),
            self.document.sampled_max_line_chars(),
        )
    }

    /// Returns a lock-free background Tree-sitter parse job when the session's AST needs an
    /// asynchronous refresh (e.g. files between `256 KiB` and `4 MiB`).
    #[must_use]
    pub fn prepare_background_parse(&self) -> Option<BackgroundParseJob> {
        self.ts_state.prepare_background_parse(&self.document)
    }

    /// Installs a background-parsed Tree-sitter AST if its generation is still current.
    pub fn install_background_tree(
        &mut self,
        expected_generation: u64,
        compiled_pack: Option<Arc<CompiledLanguagePack>>,
        tree: Arc<tree_sitter::Tree>,
    ) -> bool {
        self.ts_state
            .install_background_tree(expected_generation, compiled_pack, tree)
    }

    /// Updates language metadata after an unlocked snapshot save completes.
    pub fn on_snapshot_saved(&mut self, saved_path: std::path::PathBuf, expected_revision: u64) {
        let detected = LanguageId::from_path(&saved_path);
        let _ = self
            .document
            .mark_saved_at_revision(saved_path, expected_revision);
        if detected != LanguageId::PlainText && detected != self.language() {
            self.highlighter.set_language(detected);
            self.ts_state.set_language(detected);
            let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        }
    }

    /// Re-associates this open session with a renamed path while preserving unsaved edits and undo history.
    pub fn rename_path(&mut self, new_path: std::path::PathBuf) {
        let detected = LanguageId::from_path(&new_path);
        self.document.set_path(new_path);
        if detected != LanguageId::PlainText {
            self.highlighter.set_language(detected);
            self.ts_state.set_language(detected);
            let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    /// Returns up to `limit` most recent edit history entries on this buffer in chronological order.
    pub fn recent_edits(&self, limit: usize) -> Vec<RecentEditEntry> {
        self.document.recent_edits(limit)
    }

    /// Bounded text excerpt around `position` plus the document head (see
    /// [`Document::text_context`]); the replacement for full-text transfers in typing-driven
    /// consumers such as AI inline completion.
    pub fn text_context(
        &self,
        position: Option<EditorPosition>,
        limits: TextContextLimits,
    ) -> TextContextSlice {
        self.document.text_context(position, limits)
    }

    /// Resolves the enclosing Tree-sitter AST block at `caret` (e.g. function, method, struct,
    /// or control-flow block) anchored to exact Rope positions and byte offsets.
    pub fn enclosing_block_at(&mut self, caret: EditorPosition) -> Option<EnclosingBlockRange> {
        let tree = self.ts_state.ensure_parsed(&self.document)?;
        ts_enclosing_block(tree, &self.document, caret)
    }

    pub fn line_count(&self) -> usize {
        self.document.line_count()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.document.line_ending()
    }

    /// Explicit user choice of the line ending (IPC `editor_set_line_ending`); unlike the
    /// EditorConfig application on open it also ends the "mixed on load" state.
    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        self.document.clear_mixed_line_endings();
        self.document.set_line_ending(line_ending);
    }

    pub fn encoding(&self) -> EncodingKind {
        self.document.encoding()
    }

    pub fn set_encoding(&mut self, encoding: EncodingKind) {
        self.document.set_encoding(encoding);
    }

    pub fn reopen_with_encoding(&mut self, encoding: EncodingKind) -> DcResult<()> {
        if self
            .document
            .path()
            .is_some_and(dc_core::is_raster_image_path)
        {
            self.set_read_only_with_reason(Some(ReadOnlyReason::BinaryAsset));
            return Ok(());
        }
        if let Some(path) = self.document.path()
            && dc_core::sniff_is_binary_file(path)
                .unwrap_or_else(|_| dc_core::is_unsupported_binary_path(path))
        {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("binary file");
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Binary file '{name}' cannot be displayed in the editor"),
                path,
            ));
        }
        self.document.reopen_with_encoding(encoding)?;
        self.highlighter.invalidate_from_line(0);
        self.ts_state.invalidate();
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
        self.fold_ranges_rev = None;
        self.collapsed_folds.clear();
        self.semantic_tokens.clear();
        self.carets = vec![Caret::at(EditorPosition::new(1, 1))];
        self.secondary_carets = vec![Caret::at(EditorPosition::new(1, 1))];
        self.bookmarks.on_full_reload(self.line_count());
        Ok(())
    }

    /// Runs `f` against either the primary or secondary split view while sharing the same Rope.
    pub fn with_view<R>(&mut self, view_id: Option<&str>, f: impl FnOnce(&mut Self) -> R) -> R {
        if view_id != Some("secondary") {
            return f(self);
        }
        std::mem::swap(&mut self.carets, &mut self.secondary_carets);
        std::mem::swap(&mut self.scroll, &mut self.secondary_scroll);
        let result = f(self);
        std::mem::swap(&mut self.carets, &mut self.secondary_carets);
        std::mem::swap(&mut self.scroll, &mut self.secondary_scroll);
        result
    }

    pub fn push_cursor_snapshot(&mut self) {
        self.cursor_history.push(self.carets.clone());
        if self.cursor_history.len() > MAX_CURSOR_HISTORY {
            let overflow = self.cursor_history.len() - MAX_CURSOR_HISTORY;
            self.cursor_history.drain(0..overflow);
        }
    }

    pub fn undo_cursor(&mut self) -> bool {
        if let Some(prev) = self.cursor_history.pop() {
            self.carets = prev;
            self.normalize_carets();
            self.block_selection = None;
            return true;
        }
        false
    }

    pub fn ensure_fold_ranges_fresh(&mut self) {
        let rev = self.document.revision();
        let profile = self.large_file_profile();
        if profile.disable_folding {
            self.fold_ranges.clear();
            self.fold_ranges_rev = Some(rev);
            return;
        }
        if profile.viewport_folds_only {
            let anchor = self.scroll.top_line.max(1);
            self.ensure_windowed_folds_around(anchor, 256);
            return;
        }
        if self.fold_ranges_rev == Some(rev) {
            return;
        }
        if let (Some(pack), Some(tree)) = (self.ts_state.compiled_pack(), self.ts_state.tree())
            && pack.folds.is_some()
        {
            self.fold_ranges = extract_folds_with_pack_query(pack, tree, &self.document.text());
        } else {
            self.fold_ranges = compute_fold_ranges(&self.document.text(), self.language());
        }
        self.fold_ranges_rev = Some(rev);
    }

    /// Computes windowed fold ranges around `anchor_line` for Elevated/Large files (`viewport_folds_only`),
    /// preserving any already-collapsed fold entries outside the current window so `hidden_line_set()`
    /// stays accurate across scrolling and toggling at arbitrary line offsets (e.g. line 40,000 / 60,000).
    fn ensure_windowed_folds_around(&mut self, anchor_line: usize, visible_rows: usize) {
        let rev = self.document.revision();
        let computed = crate::folding::compute_fold_ranges_windowed(
            self.document.rope(),
            self.language(),
            anchor_line,
            visible_rows,
        );
        if self.fold_ranges_rev != Some(rev) {
            self.fold_ranges = computed;
            self.fold_ranges_rev = Some(rev);
            return;
        }
        let mut by_start: std::collections::BTreeMap<usize, FoldRange> = self
            .fold_ranges
            .iter()
            .filter(|r| self.collapsed_folds.contains(&r.start_line))
            .map(|r| (r.start_line, r.clone()))
            .collect();
        for r in computed {
            by_start.insert(r.start_line, r);
        }
        self.fold_ranges = by_start.into_values().collect();
    }

    pub fn fold_ranges(&mut self) -> &[FoldRange] {
        self.ensure_fold_ranges_fresh();
        &self.fold_ranges
    }

    /// Computes or returns fold ranges covering the given viewport window (`first_line..first_line+visible_rows`).
    pub fn fold_ranges_for_window(
        &mut self,
        first_line: usize,
        visible_rows: usize,
    ) -> &[FoldRange] {
        let profile = self.large_file_profile();
        if profile.disable_folding {
            self.fold_ranges.clear();
            self.fold_ranges_rev = Some(self.document.revision());
            return &self.fold_ranges;
        }
        if profile.viewport_folds_only {
            self.ensure_windowed_folds_around(first_line.max(1), visible_rows.max(64));
            return &self.fold_ranges;
        }
        self.fold_ranges()
    }

    /// Installs server-provided LSP folding ranges into this session so `toggle_fold`,
    /// `hidden_line_set`, and `viewport_frame` collapse and expand LSP-specific folds
    /// (e.g. `#region`, custom comment/import blocks, or custom `end_line` spans).
    ///
    /// Passing an empty list reverts to local AST/heuristic fold computation on next refresh.
    pub fn set_lsp_fold_ranges(&mut self, ranges: Vec<FoldRange>) {
        let total = self.line_count();
        let mut sanitized: Vec<FoldRange> = ranges
            .into_iter()
            .filter_map(|mut r| {
                let start = r.start_line.clamp(1, total);
                let end = r.end_line.min(total);
                if end <= start {
                    return None;
                }
                r.start_line = start;
                r.end_line = end;
                r.collapsed = self.collapsed_folds.contains(&start);
                Some(r)
            })
            .collect();

        if sanitized.is_empty() {
            self.fold_ranges_rev = None;
            return;
        }

        // Sort ascending by start_line, widest range first when duplicate starts appear.
        sanitized.sort_by(|a, b| {
            a.start_line
                .cmp(&b.start_line)
                .then_with(|| b.end_line.cmp(&a.end_line))
        });
        let mut deduped: Vec<FoldRange> = Vec::with_capacity(sanitized.len());
        for range in sanitized {
            if deduped
                .last()
                .is_some_and(|prev| prev.start_line == range.start_line)
            {
                continue;
            }
            deduped.push(range);
        }

        let valid_starts: BTreeSet<usize> = deduped.iter().map(|r| r.start_line).collect();
        self.collapsed_folds.retain(|s| valid_starts.contains(s));
        self.fold_ranges = deduped;
        self.fold_ranges_rev = Some(self.document.revision());
    }

    pub fn toggle_fold(&mut self, start_line: usize) -> bool {
        let profile = self.large_file_profile();
        if profile.disable_folding {
            return false;
        }
        if profile.viewport_folds_only {
            self.ensure_windowed_folds_around(start_line.max(1), 256);
        } else {
            self.ensure_fold_ranges_fresh();
        }
        if self.collapsed_folds.contains(&start_line) {
            self.collapsed_folds.remove(&start_line);
            return false;
        }
        if self.fold_ranges.iter().any(|r| r.start_line == start_line) {
            self.collapsed_folds.insert(start_line);
            return true;
        }
        false
    }

    pub fn set_collapsed_folds(&mut self, starts: Vec<usize>) {
        let profile = self.large_file_profile();
        if profile.disable_folding {
            self.collapsed_folds.clear();
            return;
        }
        if profile.viewport_folds_only {
            for &s in &starts {
                self.ensure_windowed_folds_around(s.max(1), 128);
            }
        } else {
            self.ensure_fold_ranges_fresh();
        }
        let valid: BTreeSet<usize> = self.fold_ranges.iter().map(|r| r.start_line).collect();
        self.collapsed_folds = starts.into_iter().filter(|s| valid.contains(s)).collect();
    }

    pub fn collapsed_folds(&self) -> &BTreeSet<usize> {
        &self.collapsed_folds
    }

    /// Computes 1-based line numbers currently hidden inside collapsed fold regions.
    pub fn hidden_line_set(&self) -> BTreeSet<usize> {
        let mut hidden = BTreeSet::new();
        if self.collapsed_folds.is_empty() {
            return hidden;
        }
        for range in &self.fold_ranges {
            if self.collapsed_folds.contains(&range.start_line) {
                for line in (range.start_line + 1)..=range.end_line {
                    hidden.insert(line);
                }
            }
        }
        hidden
    }

    /// Samples up to `max_samples` evenly spaced lines across the entire Rope in O(`max_samples`).
    pub fn minimap_slice(&self, max_samples: usize) -> Vec<String> {
        minimap_slice_from_rope(self.document.rope(), max_samples)
    }

    /// Computes document-consistent 6-level bracket depths for the visible line window.
    pub fn viewport_bracket_colors(
        &self,
        first_line: usize,
        visible_rows: usize,
    ) -> Vec<BracketColorSpan> {
        if self.large_file_profile().disable_brackets {
            return Vec::new();
        }
        if self.document.len_bytes() <= SYNC_TREESITTER_MAX_BYTES
            && let Some(ts_tree) = self.ts_state.tree()
        {
            let text = self.document.text();
            let lines: Vec<String> = text
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
                .collect();
            return ts_compute_bracket_color_spans(
                ts_tree,
                &text,
                &lines,
                first_line,
                visible_rows,
            );
        }
        compute_bracket_color_spans(&self.document, first_line, visible_rows)
    }
}
