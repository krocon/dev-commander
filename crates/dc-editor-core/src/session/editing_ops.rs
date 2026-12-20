use super::*;

impl EditorSession {
    /// Replaces the entire document text in a single atomic undoable edit.
    pub fn replace_all_text(&mut self, text: &str) {
        if self.read_only {
            return;
        }
        let len = self.document.len_chars();
        self.apply_document_edits(vec![(0, len, text.to_owned())], CoalesceKind::None);
    }

    /// Replaces the explicit range `[start, end)` with `text`.
    pub fn replace_pos_range(&mut self, start: EditorPosition, end: EditorPosition, text: &str) {
        if self.read_only {
            return;
        }
        let s = self.document.pos_to_char(start);
        let e = self.document.pos_to_char(end);
        let (a, b) = if s <= e { (s, e) } else { (e, s) };
        let deltas = self.apply_document_edits(vec![(a, b, text.to_owned())], CoalesceKind::None);
        if let Some(&(from, _, inserted)) = deltas.first() {
            let pos = self.document.char_to_pos(from + inserted);
            self.carets = vec![Caret::at(pos)];
            self.block_selection = None;
        }
    }

    /// Converts a 1-based `(line, utf16_column)` LSP position into a 1-based Unicode scalar [`EditorPosition`].
    #[must_use]
    pub fn utf16_pos_to_scalar_pos(&self, pos: EditorPosition) -> EditorPosition {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let target_utf16 = pos.column.saturating_sub(1);
        let line_text = self.document.line_text(line_idx);
        let mut utf16_seen = 0_usize;
        let mut scalar_col = 0_usize;
        for ch in line_text.chars() {
            if utf16_seen >= target_utf16 {
                break;
            }
            utf16_seen = utf16_seen.saturating_add(ch.len_utf16());
            scalar_col += 1;
        }
        EditorPosition::new(line_idx + 1, scalar_col + 1)
    }

    /// Applies multiple text edits (e.g. primary completion replacement + LSP `additionalTextEdits`
    /// auto-imports) in a **single atomic undo transaction**.
    ///
    /// When `primary_index` is given, places the primary caret at the exact mapped end offset of
    /// that edit (even if additional edits inserted lines above it).
    pub fn apply_batch_edits(&mut self, edits: &[BatchTextEdit], primary_index: Option<usize>) {
        if self.read_only || edits.is_empty() {
            return;
        }

        let mut char_edits: Vec<(usize, usize, String)> = Vec::with_capacity(edits.len());
        let mut primary_old_end: Option<usize> = None;

        for (idx, edit) in edits.iter().enumerate() {
            let start_pos = if edit.utf16_columns {
                self.utf16_pos_to_scalar_pos(edit.start)
            } else {
                edit.start
            };
            let end_pos = if edit.utf16_columns {
                self.utf16_pos_to_scalar_pos(edit.end)
            } else {
                edit.end
            };
            let s = self.document.pos_to_char(start_pos);
            let e = self.document.pos_to_char(end_pos);
            let (a, b) = if s <= e { (s, e) } else { (e, s) };
            if primary_index == Some(idx) {
                primary_old_end = Some(b);
            }
            char_edits.push((a, b, edit.new_text.clone()));
        }

        let deltas = self.apply_document_edits(char_edits, CoalesceKind::None);
        if let Some(old_end) = primary_old_end {
            let map = EditMap::new(&deltas);
            let mapped = map.map(old_end, Bias::Right);
            let pos = self.document.char_to_pos(mapped);
            self.carets = vec![Caret::at(pos)];
            self.block_selection = None;
        }
    }

    /// Moves or copies the active primary selection to `target`.
    pub fn move_selected_text(&mut self, target: EditorPosition, copy_only: bool) {
        if self.read_only {
            return;
        }
        let primary = self.primary_caret();
        if primary.is_empty() {
            return;
        }
        let (start_ch, end_ch) = primary.char_range(&self.document);
        let target_ch = self.document.pos_to_char(target);
        if !copy_only && target_ch >= start_ch && target_ch <= end_ch {
            return;
        }
        let selected = self.document.slice_chars(start_ch, end_ch);
        if selected.is_empty() {
            return;
        }
        let edits = if copy_only {
            vec![(target_ch, target_ch, selected.clone())]
        } else if target_ch < start_ch {
            vec![
                (target_ch, target_ch, selected.clone()),
                (start_ch, end_ch, String::new()),
            ]
        } else {
            vec![
                (start_ch, end_ch, String::new()),
                (target_ch, target_ch, selected.clone()),
            ]
        };
        let sel_len = selected.chars().count();
        self.apply_document_edits(edits, CoalesceKind::None);
        let final_start = if copy_only || target_ch < start_ch {
            target_ch
        } else {
            target_ch.saturating_sub(end_ch.saturating_sub(start_ch))
        };
        let a = self.document.char_to_pos(final_start);
        let b = self.document.char_to_pos(final_start + sel_len);
        self.carets = vec![Caret::selection(a, b)];
        self.block_selection = None;
    }

    /// Executes any named `EditOperation` from the frontend on this Rust `EditorSession`.
    pub fn run_named_operation(&mut self, op: &str) -> DcResult<()> {
        match op {
            "duplicateLine" => self.duplicate_line_or_selection(),
            "joinLines" => self.join_lines(),
            "toggleCase" => self.toggle_case(),
            "sortLinesAsc" => self.sort_lines(true),
            "sortLinesDesc" => self.sort_lines(false),
            "reverseLines" => self.reverse_lines(),
            "transposeLines" => self.transpose_lines(),
            "indentLines" => self.indent_lines(),
            "unindentLines" => self.unindent_lines(),
            "convertIndentsToSpaces" => self.convert_indents(false),
            "convertIndentsToTabs" => self.convert_indents(true),
            "toggleLineComment" => {
                let _ = toggle_line_comment(self);
            }
            "toggleBlockComment" => {
                let _ = toggle_block_comment(self);
            }
            "expandWordSelection" => self.expand_word_selection(),
            "moveLinesUp" => self.move_lines_up(),
            "moveLinesDown" => self.move_lines_down(),
            "copyLinesUp" => self.copy_lines_up(),
            "copyLinesDown" => self.copy_lines_down(),
            "deleteLines" => self.delete_lines(),
            "insertLineBelow" => self.insert_line_below(),
            "insertLineAbove" => self.insert_line_above(),
            "deleteWordLeft" => self.delete_word_left(),
            "deleteWordRight" => self.delete_word_right(),
            "trimTrailingWhitespace" => {
                let _ = self.trim_trailing_whitespace();
            }
            "removeDuplicateLines" => {
                let _ = self.remove_duplicate_lines();
            }
            "addCursorAbove" => {
                self.push_cursor_snapshot();
                self.add_cursor_above();
            }
            "addCursorBelow" => {
                self.push_cursor_snapshot();
                self.add_cursor_below();
            }
            "addCursorsToLineEnds" => {
                self.push_cursor_snapshot();
                self.add_cursors_to_line_ends();
            }
            "addNextOccurrence" => {
                self.push_cursor_snapshot();
                let _ = self.add_selection_to_next_find_match();
            }
            "skipNextOccurrence" => {
                self.push_cursor_snapshot();
                let _ = self.skip_last_selection_to_next_find_match();
            }
            "selectAllOccurrences" => {
                self.push_cursor_snapshot();
                let _ = self.select_all_occurrences();
            }
            "selectAll" => {
                let last_line = self.line_count();
                let last_col = self.document.line_len_chars(last_line - 1) + 1;
                self.set_selection(
                    EditorPosition::new(1, 1),
                    EditorPosition::new(last_line, last_col),
                );
            }
            "transformUpper" => self.transform_case(CaseTransformKind::Upper),
            "transformLower" => self.transform_case(CaseTransformKind::Lower),
            "transformTitle" => self.transform_case(CaseTransformKind::Title),
            "transformCamel" => self.transform_case(CaseTransformKind::Camel),
            "transformPascal" => self.transform_case(CaseTransformKind::Pascal),
            "transformSnake" => self.transform_case(CaseTransformKind::Snake),
            "transformKebab" => self.transform_case(CaseTransformKind::Kebab),
            "transformScreamingSnake" => self.transform_case(CaseTransformKind::ScreamingSnake),
            "expandPostfix" => {
                let head = self.primary_caret().head;
                let line_idx = head.line.saturating_sub(1);
                let line = self.document.line_text(line_idx);
                let prefix: String = line.chars().take(head.column.saturating_sub(1)).collect();
                if let Some(exp) = expand_postfix(&prefix, self.language()) {
                    let start = EditorPosition::new(head.line, exp.replace_start_col + 1);
                    let end = EditorPosition::new(head.line, head.column);
                    self.replace_pos_range(start, end, &exp.replacement);
                }
            }
            other => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Unsupported editor operation: {other}"),
                ));
            }
        }
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.document.is_dirty()
    }

    /// Returns `true` when the buffer is locked against mutating text operations.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Returns the reason the buffer is currently in read-only mode, if any.
    pub fn read_only_reason(&self) -> Option<ReadOnlyReason> {
        self.read_only_reason
    }

    /// Enables or disables read-only mode (uses [`ReadOnlyReason::ManualToggle`] when enabling).
    /// Binary image assets remain locked read-only to prevent text saves from corrupting them.
    pub fn set_read_only(&mut self, read_only: bool) {
        if !read_only && self.read_only_reason == Some(ReadOnlyReason::BinaryAsset) {
            return;
        }
        self.read_only = read_only;
        self.read_only_reason = if read_only {
            Some(ReadOnlyReason::ManualToggle)
        } else {
            None
        };
    }

    /// Sets read-only mode with an explicit [`ReadOnlyReason`] (or clears it when `None`).
    pub fn set_read_only_with_reason(&mut self, reason: Option<ReadOnlyReason>) {
        self.read_only = reason.is_some();
        self.read_only_reason = reason;
    }

    /// Verifies that the buffer is writable, returning `PermissionDenied` when read-only.
    pub fn enforce_writable(&self) -> DcResult<()> {
        if self.read_only {
            let detail = self
                .read_only_reason
                .map(ReadOnlyReason::label)
                .unwrap_or("read-only");
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("Cannot modify read-only buffer ({detail})"),
            ));
        }
        Ok(())
    }

    pub fn text(&self) -> String {
        self.document.text()
    }

    pub fn language(&self) -> LanguageId {
        self.highlighter.language()
    }

    pub fn language_pack_id(&self) -> Option<&str> {
        self.ts_state.pack_id()
    }

    pub fn set_language(&mut self, language: LanguageId) {
        if language == LanguageId::Java && self.indent_style == IndentStyle::default() {
            self.indent_style = IndentStyle::default_for_language(language);
        }
        self.highlighter.set_language(language);
        self.ts_state.set_language(language);
        self.semantic_tokens.clear();
        self.fold_ranges_rev = None;
        if language == LanguageId::Python && self.indent_style == IndentStyle::default() {
            self.indent_style = IndentStyle {
                use_tabs: false,
                size: 4,
            };
        }
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
    }

    /// Binds this session to an explicit language pack ID (e.g. a `dc-ext` installed WASM pack)
    /// and reparses incrementally.
    pub fn set_language_pack(&mut self, pack_id: Option<String>) {
        let lang = pack_id
            .as_deref()
            .map(language_id_for_pack_id)
            .unwrap_or(LanguageId::PlainText);
        self.indent_style = indent_style_for_pack_or_language(pack_id.as_deref(), lang);
        self.highlighter.set_language(lang);
        self.ts_state.set_language_pack(lang, pack_id);
        self.semantic_tokens.clear();
        self.fold_ranges_rev = None;
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
    }

    /// Returns the active language pack's [`LanguageEditorConfig`] (comments, brackets, indent),
    /// if a language pack is bound to this session.
    #[must_use]
    pub fn editor_config(&self) -> Option<LanguageEditorConfig> {
        self.ts_state.pack_id().and_then(editor_config_for_pack)
    }

    /// Re-detects and reloads the language pack for this buffer's path (called when a language
    /// pack is installed, enabled, disabled, or uninstalled via `dc-ext`).
    pub fn reload_language_pack(&mut self) {
        let first_line =
            (self.document.line_count() > 0).then(|| self.document.line_prefix_chars(0, 256));
        let detected_pack =
            detect_language_pack_id_for_path(self.document.path(), first_line.as_deref());
        let lang = detected_pack
            .as_deref()
            .map(language_id_for_pack_id)
            .filter(|&l| l != LanguageId::PlainText)
            .unwrap_or_else(|| {
                LanguageId::from_path_and_content(self.document.path(), first_line.as_deref())
            });
        self.indent_style = indent_style_for_pack_or_language(detected_pack.as_deref(), lang);
        self.highlighter.set_language(lang);
        self.ts_state.invalidate();
        self.ts_state.set_language_pack(lang, detected_pack);
        self.fold_ranges_rev = None;
        let _ = self.ts_state.ensure_parsed_if_sync(&self.document);
    }

    pub fn indent_style(&self) -> IndentStyle {
        self.indent_style
    }

    pub fn set_indent_style(&mut self, indent_style: IndentStyle) {
        let clamped_size = indent_style.size.clamp(1, 16);
        self.indent_style = IndentStyle {
            use_tabs: indent_style.use_tabs,
            size: clamped_size,
        };
        self.tab_size = clamped_size;
    }

    pub fn tab_size(&self) -> u8 {
        self.tab_size.clamp(1, 16)
    }

    pub fn set_tab_size(&mut self, tab_size: u8) {
        self.tab_size = tab_size.clamp(1, 16);
    }

    /// Applies resolved `.editorconfig` indentation, tab width, and line ending settings.
    pub fn apply_editorconfig(&mut self, props: &EditorConfigProps) {
        if let Some(ref style) = props.indent_style {
            self.indent_style.use_tabs = style.eq_ignore_ascii_case("tab");
        }
        if let Some(indent_size) = props.indent_size {
            self.indent_style.size = (indent_size.clamp(1, 16)) as u8;
            if props.tab_width.is_none() {
                self.tab_size = self.indent_style.size;
            }
        }
        if let Some(tab_width) = props.tab_width {
            self.tab_size = (tab_width.clamp(1, 16)) as u8;
            if props.indent_size.is_none() {
                self.indent_style.size = self.tab_size;
            }
        }
        if let Some(ref eol) = props.end_of_line {
            match eol.to_ascii_lowercase().as_str() {
                "crlf" => self.document.set_line_ending(LineEnding::Crlf),
                "lf" => self.document.set_line_ending(LineEnding::Lf),
                _ => {}
            }
        }
    }

    /// Computes the 1-based visual display column at `pos`, expanding tabs using `self.tab_size()`.
    #[must_use]
    pub fn visual_column_at(&self, pos: EditorPosition) -> usize {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let col0 = pos.column.saturating_sub(1);
        let prefix = self.document.line_prefix_chars(line_idx, col0);
        grapheme_display_width_with_tab(&prefix, 0, usize::from(self.tab_size())) + 1
    }

    pub fn vim_enabled(&self) -> bool {
        self.vim.enabled
    }

    pub fn set_vim_enabled(&mut self, enabled: bool) {
        self.vim.set_enabled(enabled);
    }

    pub fn vim_status(&self) -> VimStatusDto {
        self.vim.status_dto()
    }

    pub fn handle_vim_key(
        &mut self,
        input: &VimKeyInput,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> VimKeyResponse {
        process_vim_key(
            self,
            input,
            first_line,
            visible_rows,
            first_col,
            visible_cols,
        )
    }

    pub fn ignore_spell_word(&mut self, word: &str) {
        let clean = word.trim().to_lowercase();
        if !clean.is_empty() {
            self.ignored_spell_words.insert(clean);
        }
    }

    pub fn ignored_spell_words(&self) -> &BTreeSet<String> {
        &self.ignored_spell_words
    }

    /// Replaces character range `[start_char, end_char)` directly via `apply_document_edits`.
    pub fn replace_char_range(
        &mut self,
        start_char: usize,
        end_char: usize,
        replacement: &str,
        coalesce: CoalesceKind,
    ) {
        self.apply_document_edits(
            vec![(start_char, end_char, replacement.to_owned())],
            coalesce,
        );
    }

    pub fn virtual_space(&self) -> bool {
        self.virtual_space
    }

    pub fn set_virtual_space(&mut self, enabled: bool) {
        self.virtual_space = enabled;
        if !enabled {
            for caret in &mut self.carets {
                caret.virtual_col = None;
            }
        }
    }

    pub fn scroll(&self) -> ScrollOffset {
        self.scroll
    }

    pub fn set_scroll(&mut self, top_line: usize, left_col: usize) {
        self.scroll = ScrollOffset {
            top_line: top_line.clamp(1, self.line_count()),
            left_col,
        };
    }

    pub fn decorations(&self) -> &DecorationStore {
        &self.decorations
    }

    pub fn decorations_mut(&mut self) -> &mut DecorationStore {
        &mut self.decorations
    }
}
