use super::*;
use crate::document::Document;
use crate::extras::comment_style_for;
use crate::highlight::{LanguageId, TokenKind};
use crate::session::EditorSession;
use std::path::Path;

#[test]
fn tokenizes_svelte_script_style_and_template_blocks() {
    assert_eq!(LanguageId::from_extension("svelte"), LanguageId::Svelte);
    assert_eq!(
        LanguageId::from_path(Path::new("src/Counter.svelte")),
        LanguageId::Svelte
    );
    assert_eq!(
        comment_style_for(LanguageId::Svelte).block,
        Some(("<!--", "-->"))
    );

    let source = concat!(
        "<script lang=\"ts\">\n",
        "  let count: number = 0;\n",
        "</script>\n",
        "{#if count > 0}<Counter {count} />{/if}\n",
        "{#each items as item}<li>{item}</li>{/each}\n",
        "<style>\n",
        "  .btn { color: #2563eb; }\n",
        "</style>\n",
    );
    let doc = Document::from_text(source).with_path("src/Counter.svelte");
    let session = EditorSession::from_document(doc);
    let frame = session.viewport_frame(1, 10, 0, 120);
    assert_eq!(frame.language, LanguageId::Svelte);
    assert_eq!(frame.language_pack_id.as_deref(), Some("svelte"));
    assert!(
        frame.spans[0]
            .iter()
            .any(|s| s.token_kind == TokenKind::Type || s.token_kind == TokenKind::String),
        "expected Tree-sitter WASM spans on <script lang=\"ts\">"
    );
    assert!(
        frame.spans[3]
            .iter()
            .any(|s| s.token_kind == TokenKind::Keyword || s.token_kind == TokenKind::Type),
        "expected Tree-sitter WASM spans on Svelte {{#if}} template line"
    );
    assert!(
        frame.spans[4]
            .iter()
            .any(|s| s.token_kind == TokenKind::Keyword || s.token_kind == TokenKind::Type),
        "expected Tree-sitter WASM spans on Svelte {{#each}} template line"
    );
    assert!(
        frame.spans[5]
            .iter()
            .any(|s| s.token_kind == TokenKind::Type || s.token_kind == TokenKind::Operator),
        "expected Tree-sitter WASM spans on <style> tag"
    );
}

#[test]
fn expands_comprehensive_css_emmet_abbreviations() {
    let cases = [
        ("df", "display: flex;"),
        ("dg", "display: grid;"),
        ("db", "display: block;"),
        ("dib", "display: inline-block;"),
        ("dn", "display: none;"),
        ("m10-20", "margin: 10px 20px;"),
        ("m0-a", "margin: 0 auto;"),
        ("p1r", "padding: 1rem;"),
        ("p10-20-30", "padding: 10px 20px 30px;"),
        ("bgc#fff", "background-color: #fff;"),
        ("c#333", "color: #333;"),
        ("bd1-s-#000", "border: 1px solid #000;"),
        ("jc-sb", "justify-content: space-between;"),
        ("jc-c", "justify-content: center;"),
        ("ai-c", "align-items: center;"),
        ("w100p", "width: 100%;"),
        ("h100vh", "height: 100vh;"),
        ("fz14", "font-size: 14px;"),
        ("fw700", "font-weight: 700;"),
        ("br8", "border-radius: 8px;"),
        ("posa", "position: absolute;"),
        ("posr", "position: relative;"),
        ("gap12", "gap: 12px;"),
        ("dn!", "display: none !important;"),
    ];

    for (abbr, expected) in cases {
        assert_eq!(
            expand_css_emmet(abbr).as_deref(),
            Some(expected),
            "CSS Emmet mismatch for '{abbr}'"
        );
    }

    assert_eq!(
        expand_css_emmet("df+jc-sb+ai-c").as_deref(),
        Some("display: flex;\njustify-content: space-between;\nalign-items: center;")
    );
    assert_eq!(expand_css_emmet("not_a_css_emmet_word"), None);
}

#[test]
fn wraps_selection_with_emmet_abbreviation() {
    assert_eq!(
        wrap_with_emmet_abbreviation("Hello", "div.box").as_deref(),
        Some("<div class=\"box\">Hello</div>")
    );

    let nested = wrap_with_emmet_abbreviation("<span>Hi</span>", "section.card>div.body")
        .expect("nested wrap");
    assert_eq!(
        nested,
        "<section class=\"card\">\n  <div class=\"body\"><span>Hi</span></div>\n</section>"
    );

    let per_line = wrap_with_emmet_abbreviation("Alpha\nBeta", "ul>li*").expect("per-line");
    assert_eq!(per_line, "<ul>\n  <li>Alpha</li>\n  <li>Beta</li>\n</ul>");
}

#[test]
fn balances_html_tags_outward_and_inward() {
    let html = "<div><span>hello</span></div>";
    let hello_offset = html.find("hello").expect("hello") + 2;

    // Outward from inside text -> selects `<span>hello</span>`
    let span_range = balance_html_tag(html, hello_offset, true).expect("span outward");
    assert_eq!(&html[span_range.0..span_range.1], "<span>hello</span>");

    // Outward again from start of `<span>` -> selects `<div><span>hello</span></div>`
    let div_range = balance_html_tag(html, span_range.0, true).expect("div outward");
    assert_eq!(&html[div_range.0..div_range.1], html);

    // Inward from `<div>` opening tag -> selects child `<span>hello</span>`
    let inward_child = balance_html_tag(html, 1, false).expect("inward child");
    assert_eq!(&html[inward_child.0..inward_child.1], "<span>hello</span>");

    // Inward from inside `<span>` -> selects inner text `hello`
    let inward_text = balance_html_tag(html, hello_offset, false).expect("inward text");
    assert_eq!(&html[inward_text.0..inward_text.1], "hello");
}

#[test]
fn inspects_formats_and_optimizes_svg_documents() {
    let raw = r##"<?xml version="1.0" encoding="UTF-8"?>
<!-- generated icon -->
<svg   xmlns="http://www.w3.org/2000/svg"   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 24 24" width="24" height="24">
  <metadata><rdf>editor-info</rdf></metadata>
  <defs></defs>
  <g data-name="Layer 1"><path d="M0 0 L24 24"   stroke="#000" /><circle cx="12" cy="12" r="4"/></g>
</svg>"##;

    let info = inspect_svg(raw);
    assert_eq!(info.view_box.as_deref(), Some("0 0 24 24"));
    assert_eq!(info.width.as_deref(), Some("24"));
    assert_eq!(info.height.as_deref(), Some("24"));
    assert_eq!(info.element_count, 7); // svg, metadata, rdf, defs, g, path, circle
    assert_eq!(info.byte_len, raw.len());

    let formatted =
        format_svg("<svg viewBox=\"0 0 10 10\"><g><path d=\"M0 0\"/><text>Hi</text></g></svg>");
    assert!(formatted.contains("  <g>\n    <path d=\"M0 0\"/>\n    <text>Hi</text>\n  </g>"));

    let optimized = optimize_svg(raw);
    assert!(optimized.len() < raw.len());
    assert!(!optimized.contains("<!--"));
    assert!(!optimized.contains("<?xml"));
    assert!(!optimized.contains("<metadata>"));
    assert!(!optimized.contains("<defs>"));
    assert!(!optimized.contains("xmlns:inkscape"));
    assert!(!optimized.contains("data-name"));
    assert!(optimized.contains("<path d=\"M0 0 L24 24\" stroke=\"#000\"/>"));
    assert!(optimized.contains("<circle cx=\"12\" cy=\"12\" r=\"4\"/>"));
}
