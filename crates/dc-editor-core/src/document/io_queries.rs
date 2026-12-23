use super::*;

impl Document {
    pub fn from_text(text: &str) -> Self {
        let line_ending = detect_line_ending(text);
        let mixed_line_endings = crate::compare_source::detect_compare_eol(text)
            == crate::compare_source::CompareEol::Mixed;
        let normalized = normalize_line_endings(text);
        let rope = Rope::from_str(&normalized);
        let cached_sampled_max_line_chars = Self::compute_sampled_max_line_chars(&rope);
        Self {
            rope,
            encoding: EncodingKind::Utf8,
            line_ending,
            path: None,
            revision: 0,
            state_id: 0,
            saved_state_id: 0,
            next_state_id: 1,
            undo: UndoStack::new(),
            pending_changes: Vec::new(),
            recent_edits: VecDeque::with_capacity(MAX_RECENT_EDIT_HISTORY),
            cached_sampled_max_line_chars,
            mixed_line_endings,
        }
    }

    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Streams a file directly into a `RopeBuilder` in 64 KiB chunks, honouring an optional
    /// `AtomicBool` cancellation token without materializing multiple full-file copies in RAM.
    pub fn open_file(path: &Path, cancel: Option<&AtomicBool>) -> DcResult<Self> {
        Self::open_file_internal(path, None, cancel)
    }

    /// Streams a file using an explicit `EncodingKind` override (used for "Reopen with Encoding").
    pub fn open_file_with_encoding(
        path: &Path,
        encoding_override: EncodingKind,
        cancel: Option<&AtomicBool>,
    ) -> DcResult<Self> {
        Self::open_file_internal(path, Some(encoding_override), cancel)
    }

    /// Reopens this document from disk using `encoding` (re-decoding original disk bytes).
    pub fn reopen_with_encoding(&mut self, encoding: EncodingKind) -> DcResult<()> {
        let Some(path) = self.path.clone() else {
            self.encoding = encoding;
            return Ok(());
        };
        let reopened = Self::open_file_with_encoding(&path, encoding, None)?;
        self.rope = reopened.rope;
        self.encoding = reopened.encoding;
        self.line_ending = reopened.line_ending;
        self.mixed_line_endings = reopened.mixed_line_endings;
        self.cached_sampled_max_line_chars = reopened.cached_sampled_max_line_chars;
        self.revision = self.revision.saturating_add(1);
        self.state_id = 0;
        self.saved_state_id = 0;
        self.next_state_id = 1;
        self.undo.clear();
        self.pending_changes.clear();
        self.recent_edits.clear();
        self.pending_changes.push(DocumentMutationEvent::FullReset);
        Ok(())
    }

    fn open_file_internal(
        path: &Path,
        encoding_override: Option<EncodingKind>,
        cancel: Option<&AtomicBool>,
    ) -> DcResult<Self> {
        if is_cancelled(cancel) {
            return Err(DcError::with_path(
                DcErrorCode::Cancelled,
                "File open cancelled before start",
                path,
            ));
        }

        let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
        if !meta.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Path is not a regular file",
                path,
            ));
        }

        let mut file = File::open(path).map_err(|err| DcError::from_io(err, path))?;
        let mut first_buf = vec![0_u8; STREAM_CHUNK_BYTES];
        let mut first_len = 0_usize;
        while first_len < first_buf.len() {
            if is_cancelled(cancel) {
                return Err(DcError::with_path(
                    DcErrorCode::Cancelled,
                    "File open cancelled during read",
                    path,
                ));
            }
            let n = file
                .read(&mut first_buf[first_len..])
                .map_err(|err| DcError::from_io(err, path))?;
            if n == 0 {
                break;
            }
            first_len += n;
        }
        let first_slice = &first_buf[..first_len];
        let reached_eof_in_first = first_len < first_buf.len();

        let (encoding, bom_len) = match encoding_override {
            Some(explicit) => {
                let bom = match explicit {
                    EncodingKind::Utf8Bom if first_slice.starts_with(&[0xEF, 0xBB, 0xBF]) => 3,
                    EncodingKind::Utf16Le if first_slice.starts_with(&[0xFF, 0xFE]) => 2,
                    EncodingKind::Utf16Be if first_slice.starts_with(&[0xFE, 0xFF]) => 2,
                    _ => 0,
                };
                (explicit, bom)
            }
            None => detect_encoding_from_sample(first_slice, reached_eof_in_first),
        };

        let mut builder = RopeBuilder::new();
        let mut detected_eol: Option<LineEnding> = None;
        // Kinds seen while normalizing: bit 0 = CRLF, bit 1 = CR, bit 2 = LF.
        let mut seen_eol_kinds = 0u8;
        let mut pending_cr = false;

        let mut push_normalized_chunk = |decoded_chunk: &str, is_last: bool| {
            let mut normalized = String::with_capacity(decoded_chunk.len());
            let mut chars = decoded_chunk.chars().peekable();

            if pending_cr {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                    detected_eol.get_or_insert(LineEnding::Crlf);
                    seen_eol_kinds |= 1;
                } else {
                    detected_eol.get_or_insert(LineEnding::Cr);
                    seen_eol_kinds |= 2;
                }
                normalized.push('\n');
                pending_cr = false;
            }

            while let Some(ch) = chars.next() {
                if ch == '\r' {
                    match chars.peek() {
                        Some(&'\n') => {
                            let _ = chars.next();
                            detected_eol.get_or_insert(LineEnding::Crlf);
                            seen_eol_kinds |= 1;
                            normalized.push('\n');
                        }
                        Some(_) => {
                            detected_eol.get_or_insert(LineEnding::Cr);
                            seen_eol_kinds |= 2;
                            normalized.push('\n');
                        }
                        None => {
                            if is_last {
                                detected_eol.get_or_insert(LineEnding::Cr);
                                seen_eol_kinds |= 2;
                                normalized.push('\n');
                            } else {
                                pending_cr = true;
                            }
                        }
                    }
                } else {
                    if ch == '\n' {
                        seen_eol_kinds |= 4;
                    }
                    normalized.push(ch);
                }
            }

            if !normalized.is_empty() {
                builder.append(&normalized);
            }
        };

        let mut decoder = encoding.encoding_rs().new_decoder_without_bom_handling();
        let mut decode_buf = String::with_capacity(STREAM_CHUNK_BYTES * 2);

        let mut feed_bytes = |bytes: &[u8], is_last: bool| {
            if encoding == EncodingKind::Latin1 {
                decode_buf.clear();
                decode_buf.extend(bytes.iter().map(|&b| char::from(b)));
                push_normalized_chunk(&decode_buf, is_last);
                return;
            }
            let mut offset = 0_usize;
            loop {
                decode_buf.clear();
                let (result, read, _) =
                    decoder.decode_to_string(&bytes[offset..], &mut decode_buf, is_last);
                offset += read;
                let done_with_slice =
                    matches!(result, encoding_rs::CoderResult::InputEmpty) && offset >= bytes.len();
                if !decode_buf.is_empty() || (is_last && done_with_slice) {
                    push_normalized_chunk(&decode_buf, is_last && done_with_slice);
                }
                if done_with_slice {
                    break;
                }
                if read == 0 && decode_buf.is_empty() {
                    // Ensure forward progress if buffer needs additional capacity.
                    decode_buf.reserve(4096);
                }
            }
        };

        let first_body = &first_slice[bom_len.min(first_slice.len())..];
        if reached_eof_in_first {
            feed_bytes(first_body, true);
        } else {
            feed_bytes(first_body, false);
            let mut chunk = vec![0_u8; STREAM_CHUNK_BYTES];
            loop {
                if is_cancelled(cancel) {
                    return Err(DcError::with_path(
                        DcErrorCode::Cancelled,
                        "File open cancelled during streaming decode",
                        path,
                    ));
                }
                let n = file
                    .read(&mut chunk)
                    .map_err(|err| DcError::from_io(err, path))?;
                if n == 0 {
                    feed_bytes(&[], true);
                    break;
                }
                feed_bytes(&chunk[..n], false);
            }
        }

        if pending_cr {
            detected_eol.get_or_insert(LineEnding::Cr);
            seen_eol_kinds |= 2;
            builder.append("\n");
        }

        let rope = builder.finish();
        let cached_sampled_max_line_chars = Self::compute_sampled_max_line_chars(&rope);
        Ok(Self {
            rope,
            encoding,
            line_ending: detected_eol.unwrap_or(LineEnding::Lf),
            path: Some(path.to_path_buf()),
            revision: 0,
            state_id: 0,
            saved_state_id: 0,
            next_state_id: 1,
            undo: UndoStack::new(),
            pending_changes: Vec::new(),
            recent_edits: VecDeque::with_capacity(MAX_RECENT_EDIT_HISTORY),
            cached_sampled_max_line_chars,
            mixed_line_endings: seen_eol_kinds.count_ones() > 1,
        })
    }

    /// Saves the document atomically using chunked Rope streaming (zero full-file String allocation
    /// for UTF-8/UTF-8-BOM files).
    pub fn atomic_save(&mut self, target: Option<&Path>) -> DcResult<()> {
        let save_path = match target {
            Some(path) => path.to_path_buf(),
            None => self.path.clone().ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidPath,
                    "Document has no associated file path; provide a target path",
                )
            })?,
        };

        save_rope_atomic(&self.rope, &save_path, self.encoding, self.line_ending)?;

        self.path = Some(save_path);
        self.saved_state_id = self.state_id;
        // The file on disk now uses one line ending throughout.
        self.mixed_line_endings = false;
        self.undo.break_group();
        Ok(())
    }

    /// Marks the document saved at `saved_path` only if its revision still matches
    /// `expected_revision` (used after an unlocked snapshot save so concurrent edits remain dirty).
    pub fn mark_saved_at_revision(&mut self, saved_path: PathBuf, expected_revision: u64) -> bool {
        self.path = Some(saved_path);
        // The snapshot was written with one line ending throughout.
        self.mixed_line_endings = false;
        if self.revision == expected_revision {
            self.saved_state_id = self.state_id;
            self.undo.break_group();
            true
        } else {
            false
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Updates the document's associated file path (e.g. after an LSP `RenameFile` operation)
    /// without discarding unsaved in-memory edits or undo history.
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    pub fn encoding(&self) -> EncodingKind {
        self.encoding
    }

    pub fn set_encoding(&mut self, encoding: EncodingKind) {
        if self.encoding != encoding {
            self.encoding = encoding;
            self.state_id = self.mint_state_id();
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// `true` when the loaded text mixed line endings (normalized to [`Self::line_ending`]).
    /// Describes the file as opened: an EditorConfig `end_of_line` applied on open keeps it;
    /// only an explicit user choice ([`Self::clear_mixed_line_endings`]) or saving clears it.
    pub fn had_mixed_line_endings(&self) -> bool {
        self.mixed_line_endings
    }

    /// The user chose a line ending for the whole file (status bar / File Properties).
    pub fn clear_mixed_line_endings(&mut self) {
        self.mixed_line_endings = false;
    }

    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        if self.line_ending != line_ending {
            self.line_ending = line_ending;
            self.state_id = self.mint_state_id();
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.state_id != self.saved_state_id
    }

    pub fn state_id(&self) -> u64 {
        self.state_id
    }

    pub(super) fn mint_state_id(&mut self) -> u64 {
        let id = self.next_state_id;
        self.next_state_id = self.next_state_id.saturating_add(1);
        id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Returns up to `max_chars` prefix characters of 0-based `line_idx` without allocating the
    /// entire line (O(log N + max_chars), safe for 50+ MB single lines).
    pub fn line_prefix_chars(&self, line_idx: usize, max_chars: usize) -> String {
        if line_idx >= self.rope.len_lines() || max_chars == 0 {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let take = slice.len_chars().min(max_chars);
        let mut owned = slice.slice(..take).to_string();
        while owned.ends_with('\n') || owned.ends_with('\r') {
            owned.pop();
        }
        owned
    }

    /// Samples up to 256 lines (head, middle, tail) in O(log N) to estimate maximum line length
    /// without scanning an entire multi-million-line file.
    #[must_use]
    fn rope_line_len_chars(rope: &Rope, line_idx: usize) -> usize {
        if line_idx >= rope.len_lines() {
            return 0;
        }
        let slice = rope.line(line_idx);
        let mut len = slice.len_chars();
        while len > 0 {
            let ch = slice.char(len - 1);
            if ch == '\n' || ch == '\r' {
                len -= 1;
            } else {
                break;
            }
        }
        len
    }

    fn compute_sampled_max_line_chars(rope: &Rope) -> usize {
        let total = rope.len_lines().max(1);
        let mut max_len = 0_usize;
        let head = total.min(128);
        for i in 0..head {
            max_len = max_len.max(Self::rope_line_len_chars(rope, i));
        }
        if total > 128 {
            let mid = total / 2;
            for i in mid.saturating_sub(32)..total.min(mid.saturating_add(32)) {
                max_len = max_len.max(Self::rope_line_len_chars(rope, i));
            }
            for i in total.saturating_sub(64)..total {
                max_len = max_len.max(Self::rope_line_len_chars(rope, i));
            }
        }
        max_len
    }

    /// Returns the cached O(1) sampled max line length (computed on load and updated on edits).
    pub fn sampled_max_line_chars(&self) -> usize {
        self.cached_sampled_max_line_chars
    }

    /// Returns the 0-based line content without trailing `\n` or `\r`.
    pub fn line_text(&self, line_idx: usize) -> String {
        if line_idx >= self.rope.len_lines() {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let mut owned = slice.to_string();
        while owned.ends_with('\n') || owned.ends_with('\r') {
            owned.pop();
        }
        owned
    }

    /// Number of Unicode scalar characters on 0-based `line_idx` excluding line breaks.
    pub fn line_len_chars(&self, line_idx: usize) -> usize {
        if line_idx >= self.rope.len_lines() {
            return 0;
        }
        let slice = self.rope.line(line_idx);
        let mut len = slice.len_chars();
        while len > 0 {
            let ch = slice.char(len - 1);
            if ch == '\n' || ch == '\r' {
                len -= 1;
            } else {
                break;
            }
        }
        len
    }

    /// Returns `(start_char, content_end_char)` for 0-based `line_idx` (excluding trailing `\n`).
    pub fn line_char_range(&self, line_idx: usize) -> (usize, usize) {
        let clamped = line_idx.min(self.line_count().saturating_sub(1));
        let start = self.rope.line_to_char(clamped);
        let len = self.line_len_chars(clamped);
        (start, start + len)
    }

    /// Returns `(start_char, full_end_char)` including trailing `\n` if present.
    pub fn line_full_char_range(&self, line_idx: usize) -> (usize, usize) {
        let clamped = line_idx.min(self.line_count().saturating_sub(1));
        let start = self.rope.line_to_char(clamped);
        let end = if clamped + 1 < self.rope.len_lines() {
            self.rope.line_to_char(clamped + 1)
        } else {
            self.rope.len_chars()
        };
        (start, end)
    }

    /// Converts a 1-based `EditorPosition` into a clamped char offset.
    pub fn pos_to_char(&self, pos: EditorPosition) -> usize {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let (line_start, line_end) = self.line_char_range(line_idx);
        let col_offset = pos.column.saturating_sub(1);
        (line_start + col_offset).min(line_end)
    }

    /// Converts a char offset into a 1-based `EditorPosition`.
    pub fn char_to_pos(&self, char_idx: usize) -> EditorPosition {
        let clamped = char_idx.min(self.rope.len_chars());
        let line_idx = self.rope.char_to_line(clamped);
        let line_start = self.rope.line_to_char(line_idx);
        EditorPosition {
            line: line_idx + 1,
            column: clamped.saturating_sub(line_start) + 1,
        }
    }

    pub fn slice_chars(&self, start: usize, end: usize) -> String {
        let len = self.rope.len_chars();
        let a = start.min(len);
        let b = end.min(len);
        if a >= b {
            return String::new();
        }
        self.rope.slice(a..b).to_string()
    }

    pub fn break_undo_group(&mut self) {
        self.undo.break_group();
    }

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    pub fn undo_stack(&self) -> &UndoStack {
        &self.undo
    }
}
