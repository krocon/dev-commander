use super::*;
use std::fs;
use tempfile::TempDir;

#[test]
fn detects_bom_and_roundtrips_encodings_and_line_endings() {
    let dir = TempDir::new().expect("temp dir");

    // UTF-8 BOM + CRLF
    let utf8_bom_path = dir.path().join("bom.txt");
    let bom_bytes = encode_text("hello\nworld", EncodingKind::Utf8Bom, LineEnding::Crlf);
    fs::write(&utf8_bom_path, &bom_bytes).expect("write bom");

    let mut doc = Document::open_file(&utf8_bom_path, None).expect("open utf8 bom");
    assert_eq!(doc.encoding(), EncodingKind::Utf8Bom);
    assert_eq!(doc.line_ending(), LineEnding::Crlf);
    assert_eq!(doc.text(), "hello\nworld");
    assert!(!doc.is_dirty());

    // Edit and atomic save preserves BOM + CRLF
    doc.replace_range(5, 5, "!", CoalesceKind::Insert);
    assert!(doc.is_dirty());
    doc.atomic_save(None).expect("atomic save");
    assert!(!doc.is_dirty());
    let saved = fs::read(&utf8_bom_path).expect("read saved");
    assert!(saved.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(saved.windows(2).any(|w| w == b"\r\n"));

    // UTF-16 LE BOM
    let utf16_path = dir.path().join("utf16le.txt");
    let u16_bytes = encode_text("cafe\u{00E9}\nrust", EncodingKind::Utf16Le, LineEnding::Lf);
    fs::write(&utf16_path, &u16_bytes).expect("write utf16le");
    let u16_doc = Document::open_file(&utf16_path, None).expect("open utf16le");
    assert_eq!(u16_doc.encoding(), EncodingKind::Utf16Le);
    assert_eq!(u16_doc.text(), "cafe\u{00E9}\nrust");

    // UTF-16 BE BOM
    let utf16be_path = dir.path().join("utf16be.txt");
    let u16be_bytes = encode_text("alpha\nbeta", EncodingKind::Utf16Be, LineEnding::Cr);
    fs::write(&utf16be_path, &u16be_bytes).expect("write utf16be");
    let u16be_doc = Document::open_file(&utf16be_path, None).expect("open utf16be");
    assert_eq!(u16be_doc.encoding(), EncodingKind::Utf16Be);
    assert_eq!(u16be_doc.line_ending(), LineEnding::Cr);
    assert_eq!(u16be_doc.text(), "alpha\nbeta");
}

#[test]
fn open_file_honours_cancellation_token() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("cancel.txt");
    fs::write(&path, "content").expect("write");

    let cancel = AtomicBool::new(true);
    let err = Document::open_file(&path, Some(&cancel)).expect_err("should cancel");
    assert_eq!(err.code, DcErrorCode::Cancelled);
}

#[test]
fn undo_redo_coalesces_sequential_typing_and_supports_group_break() {
    let mut doc = Document::from_text("");
    doc.replace_range(0, 0, "a", CoalesceKind::Insert);
    doc.replace_range(1, 1, "b", CoalesceKind::Insert);
    doc.replace_range(2, 2, "c", CoalesceKind::Insert);
    assert_eq!(doc.text(), "abc");
    assert_eq!(doc.undo_stack().undo_len(), 1);

    doc.break_undo_group();
    doc.replace_range(3, 3, "d", CoalesceKind::Insert);
    assert_eq!(doc.text(), "abcd");
    assert_eq!(doc.undo_stack().undo_len(), 2);

    doc.undo();
    assert_eq!(doc.text(), "abc");
    doc.undo();
    assert_eq!(doc.text(), "");
    doc.redo();
    assert_eq!(doc.text(), "abc");
    doc.redo();
    assert_eq!(doc.text(), "abcd");
}

#[test]
fn undo_to_saved_state_clears_dirty_and_overlapping_edits_do_not_panic() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("clean.txt");
    fs::write(&path, "hello world").expect("write file");

    let mut doc = Document::open_file(&path, None).expect("open");
    assert!(!doc.is_dirty());

    doc.replace_range(5, 5, "!", CoalesceKind::Insert);
    assert!(doc.is_dirty());
    doc.undo();
    assert!(!doc.is_dirty());
    doc.redo();
    assert!(doc.is_dirty());

    doc.atomic_save(None).expect("save");
    assert!(!doc.is_dirty());
    doc.replace_range(6, 6, "?", CoalesceKind::Insert);
    assert!(doc.is_dirty());
    doc.undo();
    assert!(!doc.is_dirty());

    // Overlapping ranges must coalesce safely without panicking.
    doc.apply_edits(
        vec![
            (0, 6, "AA".to_string()),
            (3, 9, "BB".to_string()),
            (1, 4, "CC".to_string()),
        ],
        CoalesceKind::None,
    );
    assert!(doc.text().starts_with("AACCBB"));
}

#[test]
fn streams_multi_chunk_crlf_and_extended_encodings_via_rope_builder() {
    let dir = TempDir::new().expect("temp dir");

    // Place '\r' at byte 65535 and '\n' at byte 65536 across the 64 KiB chunk boundary
    let mut raw = vec![b'a'; STREAM_CHUNK_BYTES - 1];
    raw.extend_from_slice(b"\r\nsecond-line\r\n");
    let crlf_path = dir.path().join("chunk-boundary.txt");
    fs::write(&crlf_path, &raw).expect("write");

    let doc = Document::open_file(&crlf_path, None).expect("stream open");
    assert_eq!(doc.line_ending(), LineEnding::Crlf);
    assert_eq!(doc.line_count(), 3);
    assert_eq!(doc.line_len_chars(0), STREAM_CHUNK_BYTES - 1);
    assert_eq!(doc.line_text(1), "second-line");

    // Shift-JIS roundtrip & reopen_with_encoding
    let sjis_path = dir.path().join("japanese.txt");
    let sjis_bytes = encode_text(
        "日本語テスト\nline2",
        EncodingKind::ShiftJis,
        LineEnding::Lf,
    );
    fs::write(&sjis_path, &sjis_bytes).expect("write sjis");
    let mut sjis_doc = Document::open_file_with_encoding(&sjis_path, EncodingKind::ShiftJis, None)
        .expect("open sjis");
    assert_eq!(sjis_doc.encoding(), EncodingKind::ShiftJis);
    assert_eq!(sjis_doc.text(), "日本語テスト\nline2");

    // EUC-KR & GB18030 save + reopen
    let euckr_path = dir.path().join("korean.txt");
    let euckr_bytes = encode_text("한국어", EncodingKind::EucKr, LineEnding::Lf);
    fs::write(&euckr_path, &euckr_bytes).expect("write euckr");
    let euckr_doc = Document::open_file_with_encoding(&euckr_path, EncodingKind::EucKr, None)
        .expect("open euckr");
    assert_eq!(euckr_doc.text(), "한국어");

    let gb_path = dir.path().join("chinese.txt");
    let gb_bytes = encode_text("中文测试", EncodingKind::Gb18030, LineEnding::Lf);
    fs::write(&gb_path, &gb_bytes).expect("write gb18030");
    let gb_doc = Document::open_file_with_encoding(&gb_path, EncodingKind::Gb18030, None)
        .expect("open gb18030");
    assert_eq!(gb_doc.text(), "中文测试");

    // Reopen existing doc with explicit encoding resets dirty and re-decodes disk bytes
    sjis_doc.replace_range(0, 0, "dirty", CoalesceKind::Insert);
    assert!(sjis_doc.is_dirty());
    sjis_doc
        .reopen_with_encoding(EncodingKind::ShiftJis)
        .expect("reopen");
    assert!(!sjis_doc.is_dirty());
    assert_eq!(sjis_doc.text(), "日本語テスト\nline2");
}

#[test]
fn coalesces_typing_by_word_boundaries() {
    let mut doc = Document::from_text("");
    for (idx, ch) in "hello world".chars().enumerate() {
        doc.replace_range(idx, idx, &ch.to_string(), CoalesceKind::Insert);
    }
    assert_eq!(doc.text(), "hello world");
    // "hello" | " " | "world" -> 3 undo groups instead of 11 single-char steps
    assert_eq!(doc.undo_stack().undo_len(), 3);
    doc.undo();
    assert_eq!(doc.text(), "hello ");
    doc.undo();
    assert_eq!(doc.text(), "hello");
    doc.undo();
    assert_eq!(doc.text(), "");
}
