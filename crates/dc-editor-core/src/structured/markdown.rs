//! GitHub Flavored Markdown (GFM) parser and sanitized HTML renderer for Dev Commander.
//!
//! Supports headings with deterministic slug anchors, TOC extraction, bold/italic/strikethrough/code,
//! fenced code blocks with language classes, Mermaid diagram block detection, GFM tables with column
//! alignment, task lists (`- [x]` / `- [ ]`), safe links/images, and blockquotes.

use crate::structured::xml::encode_xml_entities;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A heading entry extracted for the Markdown Table of Contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownHeading {
    pub level: u8,
    pub text: String,
    pub slug: String,
    pub line: usize,
}

/// Output of rendering GFM Markdown to sanitized HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownRenderResult {
    pub html: String,
    pub toc: Vec<MarkdownHeading>,
    pub mermaid_blocks: Vec<String>,
    pub task_total: usize,
    pub task_completed: usize,
}

fn slugify(text: &str, seen: &mut HashMap<String, usize>) -> String {
    let mut base = String::new();
    let mut prev_dash = false;
    for ch in text.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            base.push(ch);
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !base.is_empty() {
            base.push('-');
            prev_dash = true;
        }
    }
    let trimmed = base.trim_end_matches('-');
    let key = if trimmed.is_empty() {
        "section".to_string()
    } else {
        trimmed.to_string()
    };
    let count = seen.entry(key.clone()).or_insert(0);
    let slug = if *count == 0 {
        key
    } else {
        format!("{key}-{}", *count)
    };
    *count += 1;
    slug
}

fn parse_heading_line(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim().to_string();
    if text.is_empty() {
        return None;
    }
    Some((hashes as u8, text))
}

fn parse_fence_start(line: &str) -> Option<(char, usize, String)> {
    let trimmed = line.trim_start();
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|&c| c == first).count();
    if len < 3 {
        return None;
    }
    let info = trimmed[len..].trim();
    let lang = info
        .split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '+')
        .collect::<String>()
        .to_ascii_lowercase();
    Some((first, len, lang))
}

fn is_fence_end(line: &str, fence_char: char, min_len: usize) -> bool {
    let trimmed = line.trim();
    let count = trimmed.chars().take_while(|&c| c == fence_char).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    let non_space: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if non_space.len() < 3 {
        return false;
    }
    let first = non_space.chars().next();
    matches!(first, Some('-' | '*' | '_')) && non_space.chars().all(|c| Some(c) == first)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TableAlign {
    None,
    Left,
    Center,
    Right,
}

fn split_table_cells(line: &str) -> Vec<String> {
    let mut trimmed = line.trim();
    if let Some(stripped) = trimmed.strip_prefix('|') {
        trimmed = stripped;
    }
    if let Some(stripped) = trimmed.strip_suffix('|') {
        trimmed = stripped;
    }
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn parse_table_delimiter(line: &str) -> Option<Vec<TableAlign>> {
    if !line.contains('|') && !line.contains('-') {
        return None;
    }
    let cells = split_table_cells(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in cells {
        let c = cell.trim();
        if c.is_empty() {
            return None;
        }
        let left = c.starts_with(':');
        let right = c.ends_with(':');
        let core = c.trim_start_matches(':').trim_end_matches(':');
        if core.len() < 3 || !core.chars().all(|ch| ch == '-') {
            return None;
        }
        let align = match (left, right) {
            (true, true) => TableAlign::Center,
            (true, false) => TableAlign::Left,
            (false, true) => TableAlign::Right,
            (false, false) => TableAlign::None,
        };
        aligns.push(align);
    }
    Some(aligns)
}

fn parse_task_item(line: &str) -> Option<(bool, &str)> {
    let trimmed = line.trim_start();
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))?;
    if let Some(after) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        return Some((true, after));
    }
    if let Some(after) = rest.strip_prefix("[ ] ") {
        return Some((false, after));
    }
    if rest == "[x]" || rest == "[X]" {
        return Some((true, ""));
    }
    if rest == "[ ]" {
        return Some((false, ""));
    }
    None
}

fn parse_unordered_item(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
}

fn parse_ordered_item(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = &trimmed[digits..];
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
}

fn is_safe_url(url: &str) -> bool {
    // Strip ASCII control characters and whitespace before scheme validation to defeat
    // obfuscation such as `java\tscript:alert(1)` or `java\nscript:...`.
    let cleaned: String = url
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    let lower = cleaned.to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:text/html")
        || lower.starts_with("data:image/svg+xml")
    {
        return false;
    }
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with('#')
        || lower.starts_with('/')
        || lower.starts_with("./")
        || lower.starts_with("../")
        || lower.starts_with("data:image/png;")
        || lower.starts_with("data:image/jpeg;")
        || lower.starts_with("data:image/jpg;")
        || lower.starts_with("data:image/gif;")
        || lower.starts_with("data:image/webp;")
    {
        return true;
    }
    // Allow relative paths without a URI scheme before the first `/` or `?` or `#`.
    let before_delim = lower.split(['/', '?', '#']).next().unwrap_or(&lower);
    !before_delim.contains(':')
}

fn render_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        // Inline code: `...`
        if chars[i] == '`'
            && let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '`')
        {
            let code_str: String = chars[i + 1..i + 1 + rel_end].iter().collect();
            out.push_str("<code>");
            out.push_str(&encode_xml_entities(&code_str));
            out.push_str("</code>");
            i += rel_end + 2;
            continue;
        }

        // Image: ![alt](url)
        if chars[i] == '!'
            && i + 1 < chars.len()
            && chars[i + 1] == '['
            && let Some((alt, url, consumed)) = parse_bracket_link(&chars[i + 1..])
        {
            if is_safe_url(&url) {
                out.push_str("<img src=\"");
                out.push_str(&encode_xml_entities(&url));
                out.push_str("\" alt=\"");
                out.push_str(&encode_xml_entities(&alt));
                out.push_str("\" />");
            } else {
                out.push_str(&encode_xml_entities(&alt));
            }
            i += 1 + consumed;
            continue;
        }

        // Link: [label](url)
        if chars[i] == '['
            && let Some((label, url, consumed)) = parse_bracket_link(&chars[i..])
        {
            if is_safe_url(&url) {
                out.push_str("<a href=\"");
                out.push_str(&encode_xml_entities(&url));
                out.push_str("\" rel=\"noopener noreferrer\">");
                out.push_str(&render_inline(&label));
                out.push_str("</a>");
            } else {
                out.push_str(&render_inline(&label));
            }
            i += consumed;
            continue;
        }

        // Bold: **text** or __text__
        if i + 1 < chars.len()
            && ((chars[i] == '*' && chars[i + 1] == '*')
                || (chars[i] == '_' && chars[i + 1] == '_'))
        {
            let marker = chars[i];
            if let Some(end_offset) = find_double_marker(&chars[i + 2..], marker) {
                let inner: String = chars[i + 2..i + 2 + end_offset].iter().collect();
                out.push_str("<strong>");
                out.push_str(&render_inline(&inner));
                out.push_str("</strong>");
                i += end_offset + 4;
                continue;
            }
        }

        // Strikethrough: ~~text~~
        if i + 1 < chars.len()
            && chars[i] == '~'
            && chars[i + 1] == '~'
            && let Some(end_offset) = find_double_marker(&chars[i + 2..], '~')
        {
            let inner: String = chars[i + 2..i + 2 + end_offset].iter().collect();
            out.push_str("<del>");
            out.push_str(&render_inline(&inner));
            out.push_str("</del>");
            i += end_offset + 4;
            continue;
        }

        // Italic: *text* or _text_
        if (chars[i] == '*' || chars[i] == '_')
            && let Some(end_offset) = find_single_marker(&chars[i + 1..], chars[i])
            && end_offset > 0
        {
            let inner: String = chars[i + 1..i + 1 + end_offset].iter().collect();
            out.push_str("<em>");
            out.push_str(&render_inline(&inner));
            out.push_str("</em>");
            i += end_offset + 2;
            continue;
        }

        // Regular character (escaped)
        let mut ch_buf = [0u8; 4];
        let s = chars[i].encode_utf8(&mut ch_buf);
        out.push_str(&encode_xml_entities(s));
        i += 1;
    }

    out
}

fn find_double_marker(slice: &[char], marker: char) -> Option<usize> {
    let mut j = 0usize;
    while j + 1 < slice.len() {
        if slice[j] == marker && slice[j + 1] == marker {
            return Some(j);
        }
        j += 1;
    }
    None
}

fn find_single_marker(slice: &[char], marker: char) -> Option<usize> {
    for (idx, &ch) in slice.iter().enumerate() {
        if ch == marker {
            return Some(idx);
        }
    }
    None
}

fn parse_bracket_link(slice: &[char]) -> Option<(String, String, usize)> {
    if slice.first() != Some(&'[') {
        return None;
    }
    let close_bracket = slice.iter().position(|&c| c == ']')?;
    if slice.get(close_bracket + 1) != Some(&'(') {
        return None;
    }
    let close_paren = slice[close_bracket + 2..].iter().position(|&c| c == ')')?;
    let label: String = slice[1..close_bracket].iter().collect();
    let url: String = slice[close_bracket + 2..close_bracket + 2 + close_paren]
        .iter()
        .collect();
    Some((
        label,
        url.trim().to_string(),
        close_bracket + 2 + close_paren + 1,
    ))
}

/// Extracts the Table of Contents headings from a Markdown document while skipping fenced blocks.
pub fn extract_markdown_toc(input: &str) -> Vec<MarkdownHeading> {
    let mut toc = Vec::new();
    let mut seen_slugs: HashMap<String, usize> = HashMap::new();
    let mut in_fence: Option<(char, usize)> = None;

    for (idx, line) in input.lines().enumerate() {
        if let Some((fc, flen)) = in_fence {
            if is_fence_end(line, fc, flen) {
                in_fence = None;
            }
            continue;
        }
        if let Some((fc, flen, _)) = parse_fence_start(line) {
            in_fence = Some((fc, flen));
            continue;
        }
        if let Some((level, text)) = parse_heading_line(line) {
            let slug = slugify(&text, &mut seen_slugs);
            toc.push(MarkdownHeading {
                level,
                text,
                slug,
                line: idx + 1,
            });
        }
    }

    toc
}

/// Renders GFM Markdown into sanitized HTML with anchors, tables, task lists, code blocks,
/// and Mermaid block detection.
pub fn render_markdown_to_html(input: &str) -> MarkdownRenderResult {
    let lines: Vec<&str> = input.lines().collect();
    let mut html_blocks: Vec<String> = Vec::new();
    let mut toc: Vec<MarkdownHeading> = Vec::new();
    let mut mermaid_blocks: Vec<String> = Vec::new();
    let mut seen_slugs: HashMap<String, usize> = HashMap::new();
    let mut task_total = 0usize;
    let mut task_completed = 0usize;

    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let line_no = i + 1;

        if line.trim().is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block (or Mermaid block)
        if let Some((fc, flen, lang)) = parse_fence_start(line) {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !is_fence_end(lines[i], fc, flen) {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1; // consume closing fence
            }
            let raw_code = code_lines.join("\n");
            let escaped_code = encode_xml_entities(&raw_code);
            if lang == "mermaid" {
                mermaid_blocks.push(raw_code);
                html_blocks.push(format!(
                    "<div class=\"dc-mermaid-block\" data-mermaid=\"true\" data-source-line=\"{line_no}\"><div class=\"dc-mermaid-header\">Mermaid Diagram</div><pre class=\"dc-mermaid-source\">{escaped_code}</pre></div>"
                ));
            } else {
                let class_attr = if lang.is_empty() {
                    String::new()
                } else {
                    format!(" class=\"language-{lang}\"")
                };
                html_blocks.push(format!(
                    "<pre class=\"dc-md-pre\" data-source-line=\"{line_no}\"><code{class_attr}>{escaped_code}</code></pre>"
                ));
            }
            continue;
        }

        // Heading
        if let Some((level, text)) = parse_heading_line(line) {
            let slug = slugify(&text, &mut seen_slugs);
            let rendered = render_inline(&text);
            html_blocks.push(format!(
                "<h{level} id=\"{slug}\" data-source-line=\"{line_no}\">{rendered}</h{level}>"
            ));
            toc.push(MarkdownHeading {
                level,
                text,
                slug,
                line: line_no,
            });
            i += 1;
            continue;
        }

        // Horizontal rule
        if is_horizontal_rule(line) {
            html_blocks.push(format!("<hr data-source-line=\"{line_no}\" />"));
            i += 1;
            continue;
        }

        // GFM Table
        if i + 1 < lines.len()
            && line.contains('|')
            && let Some(aligns) = parse_table_delimiter(lines[i + 1])
        {
            let headers = split_table_cells(line);
            i += 2;
            let mut table_html = format!("<table data-source-line=\"{line_no}\"><thead><tr>");
            for (col_idx, header) in headers.iter().enumerate() {
                let align_attr =
                    align_attribute(aligns.get(col_idx).copied().unwrap_or(TableAlign::None));
                table_html.push_str(&format!("<th{align_attr}>{}</th>", render_inline(header)));
            }
            table_html.push_str("</tr></thead><tbody>");

            while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') {
                let cells = split_table_cells(lines[i]);
                table_html.push_str("<tr>");
                for col_idx in 0..headers.len() {
                    let cell = cells.get(col_idx).map(String::as_str).unwrap_or("");
                    let align_attr =
                        align_attribute(aligns.get(col_idx).copied().unwrap_or(TableAlign::None));
                    table_html.push_str(&format!("<td{align_attr}>{}</td>", render_inline(cell)));
                }
                table_html.push_str("</tr>");
                i += 1;
            }
            table_html.push_str("</tbody></table>");
            html_blocks.push(table_html);
            continue;
        }

        // Blockquote
        if line.trim_start().starts_with('>') {
            let mut quote_lines = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let stripped = lines[i]
                    .trim_start()
                    .strip_prefix("> ")
                    .or_else(|| lines[i].trim_start().strip_prefix('>'))
                    .unwrap_or("");
                quote_lines.push(render_inline(stripped));
                i += 1;
            }
            html_blocks.push(format!(
                "<blockquote data-source-line=\"{line_no}\"><p>{}</p></blockquote>",
                quote_lines.join("<br />")
            ));
            continue;
        }

        // Task list
        if parse_task_item(line).is_some() {
            let mut items_html =
                format!("<ul class=\"dc-md-task-list\" data-source-line=\"{line_no}\">");
            while i < lines.len() {
                if let Some((checked, body)) = parse_task_item(lines[i]) {
                    task_total += 1;
                    if checked {
                        task_completed += 1;
                    }
                    let checked_attr = if checked { " checked" } else { "" };
                    items_html.push_str(&format!(
                        "<li class=\"dc-md-task-item\"><input type=\"checkbox\" disabled{checked_attr} /> <span>{}</span></li>",
                        render_inline(body)
                    ));
                    i += 1;
                } else {
                    break;
                }
            }
            items_html.push_str("</ul>");
            html_blocks.push(items_html);
            continue;
        }

        // Unordered list
        if parse_unordered_item(line).is_some() {
            let mut items_html = format!("<ul data-source-line=\"{line_no}\">");
            while i < lines.len() {
                if parse_task_item(lines[i]).is_some() {
                    break;
                }
                if let Some(body) = parse_unordered_item(lines[i]) {
                    items_html.push_str(&format!("<li>{}</li>", render_inline(body)));
                    i += 1;
                } else {
                    break;
                }
            }
            items_html.push_str("</ul>");
            html_blocks.push(items_html);
            continue;
        }

        // Ordered list
        if parse_ordered_item(line).is_some() {
            let mut items_html = format!("<ol data-source-line=\"{line_no}\">");
            while i < lines.len() {
                if let Some(body) = parse_ordered_item(lines[i]) {
                    items_html.push_str(&format!("<li>{}</li>", render_inline(body)));
                    i += 1;
                } else {
                    break;
                }
            }
            items_html.push_str("</ol>");
            html_blocks.push(items_html);
            continue;
        }

        // Paragraph
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let l = lines[i];
            if l.trim().is_empty()
                || parse_heading_line(l).is_some()
                || parse_fence_start(l).is_some()
                || is_horizontal_rule(l)
                || l.trim_start().starts_with('>')
                || parse_task_item(l).is_some()
                || parse_unordered_item(l).is_some()
                || parse_ordered_item(l).is_some()
            {
                break;
            }
            if i + 1 < lines.len()
                && l.contains('|')
                && parse_table_delimiter(lines[i + 1]).is_some()
            {
                break;
            }
            para_lines.push(render_inline(l.trim()));
            i += 1;
        }
        if !para_lines.is_empty() {
            html_blocks.push(format!(
                "<p data-source-line=\"{line_no}\">{}</p>",
                para_lines.join(" ")
            ));
        }
    }

    MarkdownRenderResult {
        html: html_blocks.join("\n"),
        toc,
        mermaid_blocks,
        task_total,
        task_completed,
    }
}

fn align_attribute(align: TableAlign) -> &'static str {
    match align {
        TableAlign::None => "",
        TableAlign::Left => " style=\"text-align:left\"",
        TableAlign::Center => " style=\"text-align:center\"",
        TableAlign::Right => " style=\"text-align:right\"",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_gfm_tables_task_lists_code_mermaid_and_sanitizes_html() {
        let md = r#"# Dev Commander

> Fast **Rust** + *Angular* IDE with `inline` code and [Docs](https://example.com) and [Bad](javascript:alert(1)).

<script>alert('xss')</script>

## Checklist

- [x] JSON/JSONC mode
- [ ] XML XPath mode

| Mode | Engine | Status |
| :--- | :---: | ---: |
| JSON | Rust | Ready |
| XML | Rust | Ready |

```ts
const ok = true;
```

```mermaid
graph LR
  A[Editor] --> B[Preview]
```
"#;

        let res = render_markdown_to_html(md);
        assert_eq!(res.toc.len(), 2);
        assert_eq!(res.toc[0].slug, "dev-commander");
        assert_eq!(res.toc[1].slug, "checklist");
        assert_eq!(res.task_total, 2);
        assert_eq!(res.task_completed, 1);
        assert_eq!(res.mermaid_blocks.len(), 1);
        assert!(res.mermaid_blocks[0].contains("graph LR"));

        assert!(res.html.contains("<h1 id=\"dev-commander\""));
        assert!(res.html.contains("<strong>Rust</strong>"));
        assert!(res.html.contains("<em>Angular</em>"));
        assert!(res.html.contains("<code>inline</code>"));
        assert!(res.html.contains("<table"));
        assert!(res.html.contains("text-align:center"));
        assert!(res.html.contains("dc-md-task-list"));
        assert!(res.html.contains("language-ts"));
        assert!(res.html.contains("data-mermaid=\"true\""));
        assert!(!res.html.contains("<script>"));
        assert!(!res.html.contains("javascript:alert"));
    }

    #[test]
    fn extracts_toc_ignoring_headings_inside_fenced_blocks() {
        let md = "# Top\n```md\n# Not a heading\n```\n## Real Section\n## Real Section\n";
        let toc = extract_markdown_toc(md);
        assert_eq!(toc.len(), 3);
        assert_eq!(toc[0].text, "Top");
        assert_eq!(toc[1].slug, "real-section");
        assert_eq!(toc[2].slug, "real-section-1");
    }

    #[test]
    fn blocks_control_char_obfuscated_javascript_and_svg_data_urls() {
        let md = "[x](java\tscript:alert(1)) ![s](data:image/svg+xml;base64,PHN2Zz4=)";
        let res = render_markdown_to_html(md);
        assert!(!res.html.contains("javascript:"));
        assert!(!res.html.contains("java\tscript:"));
        assert!(!res.html.contains("data:image/svg+xml"));
    }
}
