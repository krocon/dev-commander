use super::*;

#[test]
fn parses_16_color_bold_italic_underline_and_reset() {
    let input = "\x1b[1;3;4;31mError\x1b[0m plain \x1b[92;44mOK\x1b[m";
    let parsed = parse_ansi(input);

    assert_eq!(parsed.plain_text, "Error plain OK");
    assert_eq!(parsed.spans.len(), 3);

    assert_eq!(parsed.spans[0].text, "Error");
    assert!(parsed.spans[0].bold);
    assert!(parsed.spans[0].italic);
    assert!(parsed.spans[0].underline);
    assert_eq!(parsed.spans[0].fg, Some(AnsiColor::Palette { index: 1 }));

    assert_eq!(parsed.spans[1].text, " plain ");
    assert!(!parsed.spans[1].bold);
    assert_eq!(parsed.spans[1].fg, None);

    assert_eq!(parsed.spans[2].text, "OK");
    assert_eq!(parsed.spans[2].fg, Some(AnsiColor::Palette { index: 10 }));
    assert_eq!(parsed.spans[2].bg, Some(AnsiColor::Palette { index: 4 }));
}

#[test]
fn parses_256_color_and_24_bit_truecolor() {
    let input = "\x1b[38;5;208mOrange\x1b[48;2;16;32;48mTrue\x1b[38:2:255:128:64mColon\x1b[0m";
    let parsed = parse_ansi(input);

    assert_eq!(parsed.plain_text, "OrangeTrueColon");
    assert_eq!(parsed.spans.len(), 3);
    assert_eq!(parsed.spans[0].fg, Some(AnsiColor::Indexed { index: 208 }));
    assert_eq!(
        parsed.spans[1].bg,
        Some(AnsiColor::Rgb {
            r: 16,
            g: 32,
            b: 48
        })
    );
    assert_eq!(
        parsed.spans[2].fg,
        Some(AnsiColor::Rgb {
            r: 255,
            g: 128,
            b: 64
        })
    );
}

#[test]
fn preserves_escape_sequences_split_across_chunks() {
    let mut parser = AnsiParser::new();
    let first = parser.parse_chunk("hello \x1b[38;2;10;");
    assert_eq!(first.plain_text, "hello ");

    let second = parser.parse_chunk("20;30mworld\x1b[0m");
    assert_eq!(second.plain_text, "world");
    assert_eq!(second.spans.len(), 1);
    assert_eq!(
        second.spans[0].fg,
        Some(AnsiColor::Rgb {
            r: 10,
            g: 20,
            b: 30
        })
    );
}

#[test]
fn extracts_osc7_cwd_and_osc_titles_with_bel_and_st() {
    let bel = "\x1b]7;file://MacBook/Users/dev/my%20project\x07\x1b]2;zsh - dev\x07prompt$ ";
    let parsed_bel = parse_ansi(bel);
    assert_eq!(
        parsed_bel.detected_cwd.as_deref(),
        Some("/Users/dev/my project")
    );
    assert_eq!(parsed_bel.detected_title.as_deref(), Some("zsh - dev"));
    assert_eq!(parsed_bel.plain_text, "prompt$ ");

    let st = "\x1b]7;file://WINHOST/C:/Users/dev/repo\x1b\\\x1b]0;pwsh\x1b\\ready";
    let parsed_st = parse_ansi(st);
    assert_eq!(parsed_st.detected_cwd.as_deref(), Some("C:/Users/dev/repo"));
    assert_eq!(parsed_st.detected_title.as_deref(), Some("pwsh"));
    assert_eq!(parsed_st.plain_text, "ready");
}

#[test]
fn detects_cargo_typescript_vitest_stacktrace_paths_and_urls() {
    let sample = "\
error[E0308]: mismatched types\n\
  --> crates/dc-shell/src/pty.rs:42:13\n\
TS2322 at packages/shell-console/src/shell-console.component.ts(108,5)\n\
    at runTest (/Users/dev/app/src/app.spec.ts:19:7)\n\
Windows: C:\\repo\\src\\index.ts:12:4\n\
Docs: https://docs.rs/portable-pty/0.9.0/portable_pty/ (see also http://localhost:1460/shell).\n\
Time: 12:34:56 should not match.";

    let links = detect_links(sample);

    let cargo_link = links
        .iter()
        .find(|l| l.target == "crates/dc-shell/src/pty.rs")
        .expect("cargo link");
    assert_eq!(cargo_link.kind, DetectedLinkKind::File);
    assert_eq!(cargo_link.line, Some(42));
    assert_eq!(cargo_link.column, Some(13));

    let ts_link = links
        .iter()
        .find(|l| l.target == "packages/shell-console/src/shell-console.component.ts")
        .expect("ts paren link");
    assert_eq!(ts_link.line, Some(108));
    assert_eq!(ts_link.column, Some(5));

    let stack_link = links
        .iter()
        .find(|l| l.target == "/Users/dev/app/src/app.spec.ts")
        .expect("stacktrace link");
    assert_eq!(stack_link.line, Some(19));
    assert_eq!(stack_link.column, Some(7));

    let win_link = links
        .iter()
        .find(|l| l.target == "C:\\repo\\src\\index.ts")
        .expect("windows path link");
    assert_eq!(win_link.line, Some(12));
    assert_eq!(win_link.column, Some(4));

    assert!(links.iter().any(|l| {
        l.kind == DetectedLinkKind::Url
            && l.target == "https://docs.rs/portable-pty/0.9.0/portable_pty/"
    }));
    assert!(
        links.iter().any(|l| {
            l.kind == DetectedLinkKind::Url && l.target == "http://localhost:1460/shell"
        })
    );
    assert!(!links.iter().any(|l| l.text.contains("12:34:56")));
}

#[test]
fn handles_invalid_escape_sequences_followed_by_multibyte_utf8_without_panicking() {
    let parsed1 = parse_ansi("\x1b\u{00E4}hello");
    assert!(parsed1.plain_text.contains('\u{00E4}'));
    assert!(parsed1.plain_text.contains("hello"));

    let parsed2 = parse_ansi("\x1b(\u{00E4}world");
    assert!(parsed2.plain_text.contains('\u{00E4}'));
    assert!(parsed2.plain_text.contains("world"));

    let parsed3 = parse_ansi("before\x1b\u{20AC}\x1b(\u{20AC}after");
    assert!(parsed3.plain_text.contains("before"));
    assert!(parsed3.plain_text.contains("after"));
}

#[test]
fn long_osc_sequence_over_4096_bytes_preserves_trailing_text_and_osc7() {
    let mut parser = AnsiParser::new();
    let big_payload = "A".repeat(6000);
    // Split an overlong OSC-52 payload across two chunks, followed by real text + OSC-7 CWD.
    let chunk1 = format!("prefix\x1b]52;c;{}", &big_payload[..4500]);
    let chunk2 = format!(
        "{}\x07trailing-ok\x1b]7;file://localhost/tmp/after-osc52\x07",
        &big_payload[4500..]
    );

    let p1 = parser.parse_chunk(&chunk1);
    assert_eq!(p1.plain_text, "prefix");

    let p2 = parser.parse_chunk(&chunk2);
    assert_eq!(p2.plain_text, "trailing-ok");
    assert_eq!(p2.detected_cwd.as_deref(), Some("/tmp/after-osc52"));
}
