use super::*;
use crate::session::EditorSession;
use std::path::PathBuf;

fn span_texts(line: &str, spans: &[HighlightSpan], kind: TokenKind) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    spans
        .iter()
        .filter(|s| s.token_kind == kind)
        .map(|s| chars[s.start_col..s.end_col].iter().collect())
        .collect()
}

#[test]
fn highlights_angular_template_tags_attrs_bindings_control_flow_and_interpolations() {
    let line = r#"<ul class="tag-list" [attr.aria-label]="tr('Einordnung', 'Classification')">"#;
    let (spans, state) = tokenize_angular_template_line(line, AngularTemplateState::Text, 0);
    assert_eq!(state, AngularTemplateState::Text);
    assert_eq!(
        span_texts(line, &spans, TokenKind::Keyword),
        vec!["<ul", ">"]
    );
    assert_eq!(span_texts(line, &spans, TokenKind::Number), vec!["class"]);
    assert_eq!(
        span_texts(line, &spans, TokenKind::Property),
        vec!["attr.aria-label"]
    );
    assert_eq!(span_texts(line, &spans, TokenKind::Function), vec!["tr"]);
    assert_eq!(
        span_texts(line, &spans, TokenKind::String),
        vec!["\"tag-list\"", "'Einordnung'", "'Classification'"]
    );
}

#[test]
fn highlights_angular_control_flow_pipes_and_multiline_open_tag() {
    let l1 = r#"@for (u of e.useCases; track u) { <dd [innerHTML]="e.summary | md"></dd> }"#;
    let (s1, st1) = tokenize_angular_template_line(l1, AngularTemplateState::Text, 0);
    assert_eq!(st1, AngularTemplateState::Text);
    assert_eq!(
        span_texts(l1, &s1, TokenKind::Keyword),
        vec!["@for", "of", "track", "<dd", "></dd>"]
    );
    assert_eq!(
        span_texts(l1, &s1, TokenKind::Property),
        vec!["useCases", "innerHTML", "summary"]
    );
    assert_eq!(span_texts(l1, &s1, TokenKind::Function), vec!["md"]);

    let tag_l1 = r#"<button type="button" [class.is-on]="fav()""#;
    let tag_l2 = r#"        [attr.aria-label]="tr('Merken', 'Save')">"#;
    let (ts1, st_mid) = tokenize_angular_template_line(tag_l1, AngularTemplateState::Text, 0);
    assert!(matches!(st_mid, AngularTemplateState::OpenTag { .. }));
    assert_eq!(span_texts(tag_l1, &ts1, TokenKind::Function), vec!["fav"]);

    let (ts2, st_end) = tokenize_angular_template_line(tag_l2, st_mid, 0);
    assert_eq!(st_end, AngularTemplateState::Text);
    assert_eq!(
        span_texts(tag_l2, &ts2, TokenKind::Property),
        vec!["attr.aria-label"]
    );
    assert_eq!(span_texts(tag_l2, &ts2, TokenKind::Function), vec!["tr"]);
    assert_eq!(
        span_texts(tag_l2, &ts2, TokenKind::String),
        vec!["'Merken'", "'Save'"]
    );
    assert_eq!(span_texts(tag_l2, &ts2, TokenKind::Keyword), vec![">"]);
}

#[test]
fn highlights_inline_angular_component_template_inside_editor_session_frame() {
    let src = r#"import { Component } from '@angular/core';
import { tr } from '../core/i18n';

@Component({
  selector: 'app-detail',
  template: `
    <section id="kompatibilitaet" class="doc-section">
      <h2>{{ tr('Kompatibilität', 'Compatibility') }}</h2>
      @for (u of e.useCases; track u) { <li><a routerLink="/katalog" [queryParams]="{ use: u }">{{ useCase(u) }}</a></li> }
    </section>
  `,
  styles: [`
    .doc-section { color: #0033b3; }
  `],
})
export class DetailPage {
  readonly tr = tr;
}
"#;
    let session = EditorSession::from_document(
        Document::from_text(src)
            .with_path(PathBuf::from("/workspace/src/app/pages/detail.page.ts")),
    );
    let frame = session.viewport_frame(1, 30, 0, 200);

    // Line 7: `<section id="kompatibilitaet" class="doc-section">`
    let l7 = &frame.lines[6].text;
    let l7_chars: Vec<char> = l7.chars().collect();
    let kw7: Vec<String> = frame.spans[6]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Keyword)
        .map(|s| l7_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(kw7, vec!["<section", ">"]);

    let str7: Vec<String> = frame.spans[6]
        .iter()
        .filter(|s| s.token_kind == TokenKind::String)
        .map(|s| l7_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(str7, vec!["\"kompatibilitaet\"", "\"doc-section\""]);

    // Line 8: `<h2>{{ tr('Kompatibilität', 'Compatibility') }}</h2>` (Unicode scalar cols with umlaut!)
    let l8 = &frame.lines[7].text;
    let l8_chars: Vec<char> = l8.chars().collect();
    let fn8: Vec<String> = frame.spans[7]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Function)
        .map(|s| l8_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(fn8, vec!["tr"]);

    let str8: Vec<String> = frame.spans[7]
        .iter()
        .filter(|s| s.token_kind == TokenKind::String)
        .map(|s| l8_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(str8, vec!["'Kompatibilität'", "'Compatibility'"]);

    // Line 9: `@for (u of e.useCases; track u)` + `[queryParams]="{ use: u }"` + `{{ useCase(u) }}`
    let l9 = &frame.lines[8].text;
    let l9_chars: Vec<char> = l9.chars().collect();
    let prop9: Vec<String> = frame.spans[8]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Property)
        .map(|s| l9_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(prop9, vec!["useCases", "queryParams", "use"]);

    // Line 13: `.doc-section { color: #0033b3; }` inside `styles: [`...`]`
    assert!(
        frame.spans[12]
            .iter()
            .any(|s| s.token_kind == TokenKind::Type),
        "expected CSS class selector highlighted inside @Component styles"
    );
    assert!(
        frame.spans[12]
            .iter()
            .any(|s| s.token_kind == TokenKind::Property),
        "expected CSS property highlighted inside @Component styles"
    );
}

#[test]
fn highlights_standalone_angular_component_html_file() {
    let html = r#"@if (entry(); as e) {
  <dt>{{ tr('Paket', 'Package') }}</dt>
} @else {
  <app-not-found-page />
}
"#;
    let session = EditorSession::from_document(
        Document::from_text(html)
            .with_path(PathBuf::from("/workspace/src/app/detail.component.html")),
    );
    let frame = session.viewport_frame(1, 10, 0, 200);

    let l1 = &frame.lines[0].text;
    let l1_chars: Vec<char> = l1.chars().collect();
    let kw1: Vec<String> = frame.spans[0]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Keyword)
        .map(|s| l1_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(kw1, vec!["@if", "as"]);

    let l2 = &frame.lines[1].text;
    let l2_chars: Vec<char> = l2.chars().collect();
    let fn2: Vec<String> = frame.spans[1]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Function)
        .map(|s| l2_chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(fn2, vec!["tr"]);
}

#[test]
fn preserves_multiline_tag_state_when_viewport_scrolls_mid_template() {
    let mut lines = vec![
        "import { Component } from '@angular/core';".to_owned(),
        "@Component({".to_owned(),
        "  selector: 'app-scrolled',".to_owned(),
        "  template: `".to_owned(),
    ];
    for idx in 0..80 {
        lines.push(format!(
            "    <p id=\"p-{idx}\">{{{{ tr('Hallo', 'Hello') }}}}</p>"
        ));
    }
    lines.push("    <button type=\"button\" [class.is-on]=\"fav()\"".to_owned());
    lines.push("            [attr.aria-label]=\"tr('Merken', 'Save')\">".to_owned());
    lines.push("    </button>".to_owned());
    lines.push("  `,".to_owned());
    lines.push("})".to_owned());
    lines.push("export class ScrolledCmp {}".to_owned());
    let src = lines.join("\n");

    let session = EditorSession::from_document(
        Document::from_text(&src).with_path(PathBuf::from("/workspace/src/scrolled.page.ts")),
    );
    // Start viewport right on the second line of the multi-line `<button ...>` tag (1-based line 86).
    let frame = session.viewport_frame(86, 10, 0, 200);
    let line_text = &frame.lines[0].text;
    assert!(line_text.contains("[attr.aria-label]"));
    let chars: Vec<char> = line_text.chars().collect();
    let props: Vec<String> = frame.spans[0]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Property)
        .map(|s| chars[s.start_col..s.end_col].iter().collect())
        .collect();
    let fns: Vec<String> = frame.spans[0]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Function)
        .map(|s| chars[s.start_col..s.end_col].iter().collect())
        .collect();
    let kws: Vec<String> = frame.spans[0]
        .iter()
        .filter(|s| s.token_kind == TokenKind::Keyword)
        .map(|s| chars[s.start_col..s.end_col].iter().collect())
        .collect();
    assert_eq!(props, vec!["attr.aria-label"]);
    assert_eq!(fns, vec!["tr"]);
    assert_eq!(kws, vec![">"]);
}

#[test]
fn treats_dotted_contextual_keyword_names_as_properties_not_keywords() {
    let line = r#"<span>{{ item.of }} {{ item.as }} {{ item.track }}</span>"#;
    let (spans, state) = tokenize_angular_template_line(line, AngularTemplateState::Text, 0);
    assert_eq!(state, AngularTemplateState::Text);
    assert_eq!(
        span_texts(line, &spans, TokenKind::Property),
        vec!["of", "as", "track"]
    );
    assert_eq!(
        span_texts(line, &spans, TokenKind::Keyword),
        vec!["<span>", "</span>"]
    );
}
