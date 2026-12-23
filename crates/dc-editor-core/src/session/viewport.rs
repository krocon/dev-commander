use super::*;

impl EditorSession {
    /// Computes a strictly bounded `O(visible_rows * visible_cols)` viewport frame.
    ///
    /// Skips lines hidden inside collapsed folds BEFORE counting `visible_rows` so folding
    /// never leaves an empty gap at the bottom of the viewport, and preserves `lex_state`
    /// cleanly across lines exceeding `MAX_FULL_LINE_LEX_CHARS`.
    pub fn viewport_frame(
        &self,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> ViewportFrame {
        let total_lines = self.line_count();
        let hidden = self.hidden_line_set();
        let total_visible_lines = total_lines.saturating_sub(hidden.len()).max(1);
        let mut start_line_1 = first_line.clamp(1, total_lines);
        while start_line_1 > 1 && hidden.contains(&start_line_1) {
            start_line_1 -= 1;
        }
        let start_idx = start_line_1 - 1;

        let is_package_json = self
            .document
            .path()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("package.json"));

        let mut in_scripts_block = if is_package_json {
            detect_scripts_block_state(&self.document, start_idx)
        } else {
            false
        };

        let mut lex_state = self.highlighter.state_at_line(&self.document, start_idx);
        let mut angular_hl = AngularViewportHighlighter::new(
            self.language(),
            self.ts_state.tree(),
            &self.document,
            start_idx,
            visible_rows.saturating_add(hidden.len()),
        );

        let mut lines = Vec::with_capacity(visible_rows);
        let mut spans = Vec::with_capacity(visible_rows);
        let mut colors = Vec::new();
        let mut text_safety_findings = Vec::new();
        let mut max_line_cols = 0_usize;
        let active_tab_size = usize::from(self.tab_size());

        let mut line_idx = start_idx;
        let mut last_rendered_idx = start_idx;

        while line_idx < total_lines && lines.len() < visible_rows {
            let line_number = line_idx + 1;
            if hidden.contains(&line_number) {
                // Keep lexer state accurate across folded lines (capped at 4096 chars per line).
                let raw_len = self.document.line_len_chars(line_idx);
                if raw_len <= MAX_FULL_LINE_LEX_CHARS {
                    let full_line = self.document.line_text(line_idx);
                    let (_, next_state) = self
                        .highlighter
                        .highlight_line_clipped(&full_line, lex_state, 0, 0);
                    lex_state = next_state;
                    angular_hl.skip_line(&full_line, line_idx);
                }
                line_idx += 1;
                continue;
            }

            let raw_len = self.document.line_len_chars(line_idx);
            max_line_cols = max_line_cols.max(raw_len);
            let slice_start = first_col.min(raw_len);
            let slice_end = if visible_cols == usize::MAX {
                raw_len
            } else {
                slice_start.saturating_add(visible_cols).min(raw_len)
            };

            // O(log N + visible_cols) rope slice for ultra-long minified lines.
            let line_slice = self.document.rope().line(line_idx);
            let visible_text = if slice_start < slice_end {
                line_slice.slice(slice_start..slice_end).to_string()
            } else {
                String::new()
            };
            let display_width = grapheme_display_width_with_tab(&visible_text, 0, active_tab_size);
            let has_rtl = line_has_rtl(&visible_text);
            if !visible_text.is_ascii() {
                text_safety_findings.extend(scan_line_text_safety(
                    line_number,
                    &visible_text,
                    first_col,
                ));
            }

            let has_semantics = !self.semantic_tokens.is_empty();
            let (line_spans, next_state) = if raw_len <= MAX_FULL_LINE_LEX_CHARS {
                let full_line = self.document.line_text(line_idx);
                let col_end = first_col.saturating_add(visible_cols);
                let (raw_spans, next_lex) = if let (Some(pack), Some(ts_tree)) =
                    (self.ts_state.compiled_pack(), self.ts_state.tree())
                {
                    let spans = highlight_line_with_pack_query(
                        pack,
                        ts_tree,
                        self.document.rope(),
                        line_idx,
                        &full_line,
                    );
                    (spans, lex_state)
                } else if let Some(ts_tree) = self.ts_state.tree() {
                    let spans = angular_hl.highlight_ts_line(
                        ts_tree,
                        &full_line,
                        line_idx,
                        self.language(),
                    );
                    (spans, lex_state)
                } else {
                    angular_hl.highlight_lex_line(
                        &self.highlighter,
                        &full_line,
                        lex_state,
                        line_idx,
                    )
                };
                let frame_spans = if has_semantics {
                    clip_merged_spans(
                        &merge_semantic_over_syntax(&raw_spans, &self.semantic_tokens, line_idx),
                        first_col,
                        col_end,
                    )
                } else {
                    clip_syntax_spans(&raw_spans, first_col, col_end)
                };
                let res = (frame_spans, next_lex);
                if matches!(
                    self.language(),
                    LanguageId::Css
                        | LanguageId::Html
                        | LanguageId::Svelte
                        | LanguageId::TypeScript
                        | LanguageId::JavaScript
                        | LanguageId::Json
                ) && (full_line.contains('#') || full_line.contains("rgb"))
                {
                    for swatch in extract_css_colors(&full_line) {
                        if swatch.end_col <= first_col || swatch.start_col >= col_end {
                            continue;
                        }
                        colors.push(FrameColorSwatch {
                            line_number,
                            start_col: swatch.start_col.saturating_sub(first_col),
                            end_col: swatch.end_col.min(col_end).saturating_sub(first_col),
                            hex: swatch.hex,
                            raw: swatch.raw,
                        });
                    }
                }
                res
            } else {
                // Highlight the visible horizontal slice WITHOUT overwriting `lex_state` from an
                // arbitrary mid-line fragment so subsequent lines never lose block-comment/string state.
                let (clipped_spans, _) = self.highlighter.highlight_line_clipped(
                    &visible_text,
                    lex_state,
                    0,
                    visible_cols,
                );
                let frame_spans = if has_semantics {
                    let shifted: Vec<HighlightSpan> = clipped_spans
                        .into_iter()
                        .map(|s| HighlightSpan {
                            start_col: s.start_col.saturating_add(first_col),
                            end_col: s.end_col.saturating_add(first_col),
                            token_kind: s.token_kind,
                        })
                        .collect();
                    let col_end = first_col.saturating_add(visible_cols);
                    let merged =
                        merge_semantic_over_syntax(&shifted, &self.semantic_tokens, line_idx);
                    clip_merged_spans(&merged, first_col, col_end)
                } else {
                    clipped_spans
                        .into_iter()
                        .map(FrameSpan::from_syntax)
                        .collect()
                };
                for swatch in extract_css_colors(&visible_text) {
                    colors.push(FrameColorSwatch {
                        line_number,
                        start_col: swatch.start_col,
                        end_col: swatch.end_col,
                        hex: swatch.hex,
                        raw: swatch.raw,
                    });
                }
                (frame_spans, lex_state)
            };
            lex_state = next_state;

            let runnable_script = if is_package_json {
                let trimmed = visible_text.trim();
                if trimmed.contains("\"scripts\"") && trimmed.contains('{') {
                    in_scripts_block = true;
                    None
                } else if in_scripts_block {
                    if trimmed.starts_with('}') {
                        in_scripts_block = false;
                        None
                    } else {
                        detect_runnable_script(trimmed)
                    }
                } else {
                    None
                }
            } else {
                None
            };

            lines.push(FrameLine {
                line_number,
                text: visible_text,
                display_width,
                raw_length: raw_len,
                has_rtl,
                runnable_script,
            });
            spans.push(line_spans);
            last_rendered_idx = line_idx;
            line_idx += 1;
        }

        // For standard/elevated files, also inspect bounded neighborhood for max_line_cols
        // so the horizontal scrollbar stays stable when scrolling vertically. For very large
        // files (>50k lines), reuse Document's O(1) cached sampled max line length.
        if total_lines <= 50_000 {
            let sample_end = total_lines.min(start_idx.saturating_add(visible_rows * 4).max(256));
            for idx in 0..sample_end.min(256) {
                max_line_cols = max_line_cols.max(self.document.line_len_chars(idx));
            }
        } else {
            max_line_cols = max_line_cols.max(self.document.sampled_max_line_chars());
        }

        let end_idx = last_rendered_idx.saturating_add(1).min(total_lines);
        let decorations = self.decorations.project_viewport(
            &self.document,
            start_idx,
            end_idx,
            first_col,
            visible_cols,
        );

        let primary_head = self.primary_caret().head;
        let large_file_profile = evaluate_large_file_profile(
            self.document.len_bytes(),
            total_lines,
            max_line_cols.max(self.document.sampled_max_line_chars()),
        );
        let (viewport_brackets, matching_bracket) = if large_file_profile.disable_brackets {
            (Vec::new(), None)
        } else {
            compute_viewport_brackets_and_match(
                &self.document,
                start_line_1,
                lines.len().max(visible_rows),
                primary_head,
            )
        };

        ViewportFrame {
            total_lines,
            total_bytes: self.document.len_bytes(),
            total_visible_lines,
            max_line_cols,
            first_line: start_line_1,
            first_col,
            line_ending: self.document.line_ending(),
            encoding: self.document.encoding(),
            dirty: self.document.is_dirty(),
            document_revision: self.document.revision(),
            read_only: self.read_only,
            read_only_reason: self.read_only_reason,
            language: self.language(),
            language_pack_id: self
                .ts_state
                .pack_id()
                .map(str::to_owned)
                .or_else(|| pack_id_for_language_id(self.language()).map(str::to_owned)),
            indent_style: self.indent_style,
            tab_size: self.tab_size(),
            caret: primary_head,
            carets: self.carets.clone(),
            lines,
            spans,
            decorations,
            colors,
            folded_line_starts: self.collapsed_folds.iter().copied().collect(),
            matching_bracket,
            viewport_brackets,
            large_file_profile,
            text_safety_findings,
            vim_state: self.vim.enabled.then(|| self.vim.status_dto()),
            tracked_bookmarks: self.bookmarks.entries().to_vec(),
        }
    }
}

pub(super) fn clip_syntax_spans(
    raw: &[HighlightSpan],
    first_col: usize,
    col_end: usize,
) -> Vec<FrameSpan> {
    let mut clipped = Vec::with_capacity(raw.len());
    for span in raw {
        if span.end_col <= first_col || span.start_col >= col_end {
            continue;
        }
        let s = span.start_col.max(first_col) - first_col;
        let e = span.end_col.min(col_end) - first_col;
        if s < e {
            clipped.push(FrameSpan {
                start_col: s,
                end_col: e,
                token_kind: span.token_kind,
                semantic_type: None,
                semantic_modifiers: Vec::new(),
            });
        }
    }
    clipped
}

pub(super) fn clip_merged_spans(
    merged: &[crate::semantic::MergedHighlightSpan],
    first_col: usize,
    col_end: usize,
) -> Vec<FrameSpan> {
    let mut clipped = Vec::with_capacity(merged.len());
    for span in merged {
        if span.end_col <= first_col || span.start_col >= col_end {
            continue;
        }
        let s = span.start_col.max(first_col) - first_col;
        let e = span.end_col.min(col_end) - first_col;
        if s < e {
            clipped.push(FrameSpan {
                start_col: s,
                end_col: e,
                token_kind: span.syntax_kind,
                semantic_type: span.semantic_type,
                semantic_modifiers: span.modifiers.clone(),
            });
        }
    }
    clipped
}

pub(super) fn detect_scripts_block_state(doc: &Document, before_line_idx: usize) -> bool {
    let scan_from = before_line_idx.saturating_sub(64);
    let mut inside = false;
    for idx in scan_from..before_line_idx {
        let line = doc.line_text(idx);
        let trimmed = line.trim();
        if trimmed.contains("\"scripts\"") && trimmed.contains('{') {
            inside = true;
        } else if inside && trimmed.starts_with('}') {
            inside = false;
        }
    }
    inside
}
