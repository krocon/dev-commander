use super::*;

#[test]
fn supports_all_diff_algorithms() {
    let left = "fn a() {}\nfn b() {}\nfn c() {}\n";
    let right = "fn a() {}\nfn b_v2() {}\nfn c() {}\nfn d() {}\n";
    for alg in [
        DiffAlgorithm::Myers,
        DiffAlgorithm::Patience,
        DiffAlgorithm::Histogram,
    ] {
        let res = compute_diff(
            left,
            right,
            &DiffOptions {
                algorithm: alg,
                ..DiffOptions::default()
            },
        );
        assert_eq!(res.unchanged, 2);
        assert_eq!(res.modified, 1);
        assert_eq!(res.added, 1);
        assert_eq!(res.removed, 0);
        assert_eq!(res.hunks.len(), 2);
    }
}

#[test]
fn honors_whitespace_case_and_eol_options() {
    let left = "  Hello World  \r\nfoo = 1\r\n";
    let right = "hello   world\nfoo=1\n";

    let strict = compute_diff(left, right, &DiffOptions::default());
    assert_eq!(strict.unchanged, 0);
    assert_eq!(strict.modified, 2);

    let relaxed = compute_diff(
        left,
        right,
        &DiffOptions {
            algorithm: DiffAlgorithm::Histogram,
            whitespace: WhitespaceMode::IgnoreAll,
            ignore_eol: true,
            ignore_case: true,
        },
    );
    assert_eq!(relaxed.unchanged, 2);
    assert_eq!(relaxed.modified, 0);
    assert!(relaxed.hunks.is_empty());

    let trim_only = compute_diff(
        "  alpha  \n",
        "alpha\n",
        &DiffOptions {
            whitespace: WhitespaceMode::IgnoreTrim,
            ignore_eol: true,
            ..DiffOptions::default()
        },
    );
    assert_eq!(trim_only.unchanged, 1);
    assert!(trim_only.hunks.is_empty());
}

#[test]
fn computes_utf8_safe_inline_segments_on_modified_lines() {
    let left = "const greeting = \"Hallo Welt!\";\n";
    let right = "const greeting = \"Hallo Dev-Commander 🚀!\";\n";
    let res = compute_diff(left, right, &DiffOptions::default());
    assert_eq!(res.rows.len(), 1);
    let row = &res.rows[0];
    assert_eq!(row.kind, DiffLineKind::Modified);

    let left_joined: String = row.left_segments.iter().map(|s| s.text.as_str()).collect();
    let right_joined: String = row.right_segments.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(left_joined, "const greeting = \"Hallo Welt!\";");
    assert_eq!(
        right_joined,
        "const greeting = \"Hallo Dev-Commander 🚀!\";"
    );

    assert!(
        row.left_segments
            .iter()
            .any(|s| s.emphasized && s.text == "Welt")
    );
    assert!(
        row.right_segments
            .iter()
            .any(|s| s.emphasized && s.text.contains("Commander"))
    );
    assert!(
        row.left_segments
            .iter()
            .any(|s| !s.emphasized && s.text.contains("const greeting"))
    );
}

#[test]
fn applies_hunks_to_left_and_right_cleanly() {
    let left = "line1\nold_line2\nline3\n";
    let right = "line1\nnew_line2\nline3\nextra4\n";
    let res = compute_diff(left, right, &DiffOptions::default());
    assert_eq!(res.hunks.len(), 2);

    let updated_left = apply_hunk_to_left(left, right, &res.hunks[0]);
    assert_eq!(updated_left, "line1\nnew_line2\nline3\n");

    let updated_left_all = apply_hunk_to_left(&updated_left, right, &res.hunks[1]);
    assert_eq!(updated_left_all, right);

    let updated_right = apply_hunk_to_right(left, right, &res.hunks[0]);
    assert_eq!(updated_right, "line1\nold_line2\nline3\nextra4\n");

    let updated_right_all = apply_hunk_to_right(left, &updated_right, &res.hunks[1]);
    assert_eq!(updated_right_all, left);
}

#[test]
fn handles_empty_inputs() {
    let res = compute_diff("", "one\ntwo\n", &DiffOptions::default());
    assert_eq!(res.added, 2);
    assert_eq!(res.hunks.len(), 1);
    assert_eq!(
        apply_hunk_to_left("", "one\ntwo\n", &res.hunks[0]),
        "one\ntwo\n"
    );
    assert_eq!(apply_hunk_to_right("", "one\ntwo\n", &res.hunks[0]), "");
}

#[test]
fn histogram_diff_anchors_low_frequency_repeated_blocks_and_splits_cr_lines() {
    // Standalone CR (`\r`) line endings must split into distinct lines.
    let cr_res = compute_diff(
        "alpha\rbeta\rgamma",
        "alpha\rBETA\rgamma",
        &DiffOptions::default(),
    );
    assert_eq!(cr_res.rows.len(), 3);
    assert_eq!(cr_res.unchanged, 2);
    assert_eq!(cr_res.modified, 1);

    // IgnoreTrim inline diff must not highlight leading/trailing indentation changes.
    let (l_seg, r_seg) = compute_inline_segments(
        "    const x = 1;  ",
        "  const x = 2;",
        &DiffOptions {
            whitespace: WhitespaceMode::IgnoreTrim,
            ..DiffOptions::default()
        },
    );
    assert!(
        l_seg
            .iter()
            .any(|s| !s.emphasized && s.text.starts_with("    "))
    );
    assert!(l_seg.iter().any(|s| s.emphasized && s.text == "1"));
    assert!(r_seg.iter().any(|s| s.emphasized && s.text == "2"));
    assert!(
        !l_seg
            .iter()
            .any(|s| s.emphasized && s.text.trim().is_empty())
    );

    // Histogram diff anchors on repeated low-frequency lines even when no line is unique (count == 2).
    let left = "sep\nsep\nsep\nanchor_a\nanchor_b\nsep\nanchor_a\nanchor_b\n";
    let right = "sep\nnew_block\nsep\nanchor_a\nanchor_b\nsep\nanchor_a\nanchor_b\n";
    let hist = compute_diff(
        left,
        right,
        &DiffOptions {
            algorithm: DiffAlgorithm::Histogram,
            ..DiffOptions::default()
        },
    );
    assert_eq!(hist.unchanged, 7);
    assert_eq!(hist.modified, 1);
}
