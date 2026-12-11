//! Structured HTML engine for Dev Commander Super-Editor.
//!
//! Provides HTML tag-tree depth analysis (up to 6 levels), Emmet abbreviation expansion
//! (`div.cls#id>ul>li*3`, `a[href]`, `button.primary{Click}`), and a CSP-hardened preview
//! HTML document wrapper for sandboxed `<iframe>` rendering.

use crate::structured::xml::encode_xml_entities;
use serde::{Deserialize, Serialize};

/// HTML tag nesting span with 1-based depth (clamped to `1..=6`) and line/column bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HtmlTagDepthSpan {
    pub tag_name: String,
    pub depth: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub start_col: usize,
    pub end_col: usize,
}

/// Options for wrapping an HTML document or fragment for sandboxed preview.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HtmlPreviewOptions {
    pub dark_mode: bool,
    pub viewport_width: Option<u32>,
    pub allow_inline_scripts: bool,
}

/// Returns `true` for HTML5 void elements that do not have a closing tag.
pub fn is_void_html_tag(tag: &str) -> bool {
    matches!(
        tag.to_ascii_lowercase().as_str(),
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

struct OpenTagFrame {
    tag_name: String,
    lower_name: String,
    depth: usize,
    start_line: usize,
    start_col: usize,
}

/// Analyzes HTML tag nesting and returns tag depth spans up to `max_depth` (clamped to `1..=6`).
pub fn analyze_html_tag_tree(input: &str, max_depth: usize) -> Vec<HtmlTagDepthSpan> {
    let depth_limit = max_depth.clamp(1, 6);
    let mut spans = Vec::new();
    let mut stack: Vec<OpenTagFrame> = Vec::new();

    let mut pos = 0usize;
    let mut line = 1usize;
    let mut col = 0usize;
    let bytes = input.as_bytes();

    while pos < bytes.len() {
        let rest = &input[pos..];

        if rest.starts_with("<!--") {
            let advance = rest.find("-->").map_or(rest.len(), |end| end + 3);
            advance_coords(&rest[..advance], &mut line, &mut col);
            pos += advance;
            continue;
        }

        if rest.starts_with("<!") || rest.starts_with("<?") {
            let advance = rest.find('>').map_or(rest.len(), |end| end + 1);
            advance_coords(&rest[..advance], &mut line, &mut col);
            pos += advance;
            continue;
        }

        if rest.starts_with("</") {
            let close_start_line = line;
            let advance = rest.find('>').map_or(rest.len(), |end| end + 1);
            let slice = &rest[..advance];
            let close_name = slice
                .trim_start_matches("</")
                .trim_end_matches('>')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            advance_coords(slice, &mut line, &mut col);
            let close_end_col = col;
            pos += advance;

            if !close_name.is_empty()
                && let Some(match_idx) = stack.iter().rposition(|f| f.lower_name == close_name)
            {
                let frame = stack.remove(match_idx);
                stack.truncate(match_idx);
                spans.push(HtmlTagDepthSpan {
                    tag_name: frame.tag_name,
                    depth: frame.depth.min(depth_limit),
                    start_line: frame.start_line,
                    end_line: close_start_line.max(frame.start_line),
                    start_col: frame.start_col,
                    end_col: close_end_col,
                });
            }
            continue;
        }

        if bytes[pos] == b'<' {
            let open_line = line;
            let open_col = col;
            let end_offset = find_tag_end(rest);
            let slice = &rest[..end_offset];
            advance_coords(slice, &mut line, &mut col);
            let end_col = col;
            pos += end_offset;

            let inner = slice.trim_start_matches('<').trim_end_matches('>').trim();
            let self_closing = inner.ends_with('/');
            let tag_name: String = inner
                .trim_end_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ':')
                .collect();

            // A tag name starts with an ASCII letter; `a < 5 && b > 3` is text, not a tag.
            if !tag_name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let lower_name = tag_name.to_ascii_lowercase();
            let depth = (stack.len() + 1).min(depth_limit);

            if self_closing || is_void_html_tag(&lower_name) {
                spans.push(HtmlTagDepthSpan {
                    tag_name,
                    depth,
                    start_line: open_line,
                    end_line: line,
                    start_col: open_col,
                    end_col,
                });
            } else {
                stack.push(OpenTagFrame {
                    tag_name,
                    lower_name,
                    depth,
                    start_line: open_line,
                    start_col: open_col,
                });
            }
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            if ch == '\n' {
                line += 1;
                col = 0;
            } else {
                col += 1;
            }
            pos += ch.len_utf8();
        } else {
            break;
        }
    }

    // Flush unclosed tags gracefully
    for frame in stack {
        spans.push(HtmlTagDepthSpan {
            tag_name: frame.tag_name,
            depth: frame.depth.min(depth_limit),
            start_line: frame.start_line,
            end_line: line.max(frame.start_line),
            start_col: frame.start_col,
            end_col: col,
        });
    }

    spans.sort_by_key(|s| (s.start_line, s.start_col, s.depth));
    spans
}

fn find_tag_end(slice: &str) -> usize {
    let mut quote: Option<char> = None;
    for (idx, ch) in slice.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            return idx + 1;
        }
    }
    slice.len()
}

fn advance_coords(slice: &str, line: &mut usize, col: &mut usize) {
    for ch in slice.chars() {
        if ch == '\n' {
            *line += 1;
            *col = 0;
        } else {
            *col += 1;
        }
    }
}

#[derive(Debug, Clone)]
struct EmmetNode {
    tag: String,
    id: Option<String>,
    classes: Vec<String>,
    attrs: Vec<(String, String)>,
    text: Option<String>,
    count: usize,
    children: Vec<EmmetNode>,
}

const MAX_EMMET_MULTIPLIER: usize = 100;

fn parse_emmet_node(token: &str) -> Result<EmmetNode, String> {
    let raw = token.trim();
    if raw.is_empty() {
        return Err("Empty Emmet element segment".to_string());
    }

    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;

    let mut tag = String::new();
    while i < chars.len()
        && (chars[i].is_ascii_alphanumeric() || chars[i] == '-' || chars[i] == ':')
    {
        tag.push(chars[i]);
        i += 1;
    }

    let mut id: Option<String> = None;
    let mut classes: Vec<String> = Vec::new();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut text: Option<String> = None;
    let mut count = 1usize;

    while i < chars.len() {
        match chars[i] {
            '.' => {
                i += 1;
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric()
                        || chars[i] == '-'
                        || chars[i] == '_'
                        || chars[i] == '$')
                {
                    i += 1;
                }
                let cls: String = chars[start..i].iter().collect();
                if cls.is_empty() {
                    return Err("Expected class name after '.' in Emmet abbreviation".to_string());
                }
                classes.push(cls);
            }
            '#' => {
                i += 1;
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric()
                        || chars[i] == '-'
                        || chars[i] == '_'
                        || chars[i] == '$')
                {
                    i += 1;
                }
                let val: String = chars[start..i].iter().collect();
                if val.is_empty() {
                    return Err("Expected id after '#' in Emmet abbreviation".to_string());
                }
                id = Some(val);
            }
            '[' => {
                i += 1;
                let start = i;
                let mut quote: Option<char> = None;
                while i < chars.len() {
                    if let Some(q) = quote {
                        if chars[i] == q {
                            quote = None;
                        }
                    } else if chars[i] == '"' || chars[i] == '\'' {
                        quote = Some(chars[i]);
                    } else if chars[i] == ']' {
                        break;
                    }
                    i += 1;
                }
                if i >= chars.len() || chars[i] != ']' {
                    return Err("Unterminated '[' attribute block in Emmet".to_string());
                }
                let attr_block: String = chars[start..i].iter().collect();
                i += 1; // consume ']'
                parse_emmet_attrs(&attr_block, &mut attrs)?;
            }
            '{' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != '}' {
                    i += 1;
                }
                if i >= chars.len() || chars[i] != '}' {
                    return Err("Unterminated '{' text block in Emmet".to_string());
                }
                let inner: String = chars[start..i].iter().collect();
                i += 1; // consume '}'
                text = Some(inner);
            }
            '*' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let num_str: String = chars[start..i].iter().collect();
                let parsed = num_str
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid Emmet multiplier '*{num_str}'"))?;
                if parsed == 0 || parsed > MAX_EMMET_MULTIPLIER {
                    return Err(format!(
                        "Emmet multiplier must be between 1 and {MAX_EMMET_MULTIPLIER}"
                    ));
                }
                count = parsed;
            }
            other => {
                return Err(format!(
                    "Unexpected character '{other}' in Emmet segment '{raw}'"
                ));
            }
        }
    }

    if tag.is_empty() {
        tag = "div".to_string();
    }

    Ok(EmmetNode {
        tag,
        id,
        classes,
        attrs,
        text,
        count,
        children: Vec::new(),
    })
}

fn parse_emmet_attrs(block: &str, out: &mut Vec<(String, String)>) -> Result<(), String> {
    let chars: Vec<char> = block.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let name_start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '=' {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect();
        if name.is_empty() {
            return Err("Empty attribute name in Emmet".to_string());
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let value = if i < chars.len() && chars[i] == '=' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                let q = chars[i];
                i += 1;
                let val_start = i;
                while i < chars.len() && chars[i] != q {
                    i += 1;
                }
                let val: String = chars[val_start..i].iter().collect();
                if i < chars.len() && chars[i] == q {
                    i += 1;
                }
                val
            } else {
                let val_start = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                chars[val_start..i].iter().collect()
            }
        } else {
            String::new()
        };
        out.push((name, value));
    }
    Ok(())
}

fn split_top_level(input: &str, delimiter: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut quote: Option<char> = None;

    for ch in input.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            current.push(ch);
            continue;
        }
        if ch == '[' {
            bracket_depth += 1;
        } else if ch == ']' {
            bracket_depth = bracket_depth.saturating_sub(1);
        } else if ch == '{' {
            brace_depth += 1;
        } else if ch == '}' {
            brace_depth = brace_depth.saturating_sub(1);
        }

        if ch == delimiter && bracket_depth == 0 && brace_depth == 0 {
            parts.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

fn expand_emmet_chain(expr: &str) -> Result<Vec<EmmetNode>, String> {
    let sibling_parts = split_top_level(expr, '+');
    let mut nodes = Vec::new();

    for part in sibling_parts {
        let chain = split_top_level(&part, '>');
        if chain.is_empty() {
            continue;
        }
        let mut parsed: Vec<EmmetNode> = Vec::with_capacity(chain.len());
        for seg in chain {
            parsed.push(parse_emmet_node(&seg)?);
        }
        while parsed.len() > 1 {
            if let Some(child) = parsed.pop()
                && let Some(parent) = parsed.last_mut()
            {
                parent.children.push(child);
            }
        }
        if let Some(root) = parsed.pop() {
            nodes.push(root);
        }
    }

    Ok(nodes)
}

fn replace_emmet_counter(template: &str, index: usize) -> String {
    template.replace('$', &index.to_string())
}

fn render_emmet_node(node: &EmmetNode, depth: usize, out: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    let void_tag = is_void_html_tag(&node.tag);

    for idx in 1..=node.count {
        let mut open = format!("<{}", node.tag);
        if let Some(id) = &node.id {
            open.push_str(" id=\"");
            open.push_str(&encode_xml_entities(&replace_emmet_counter(id, idx)));
            open.push('"');
        }
        if !node.classes.is_empty() {
            let joined: Vec<String> = node
                .classes
                .iter()
                .map(|c| replace_emmet_counter(c, idx))
                .collect();
            open.push_str(" class=\"");
            open.push_str(&encode_xml_entities(&joined.join(" ")));
            open.push('"');
        }
        for (k, v) in &node.attrs {
            open.push(' ');
            open.push_str(k);
            open.push_str("=\"");
            open.push_str(&encode_xml_entities(&replace_emmet_counter(v, idx)));
            open.push('"');
        }
        open.push('>');

        if void_tag {
            out.push(format!("{indent}{open}"));
            continue;
        }

        let rendered_text = node
            .text
            .as_deref()
            .map(|t| encode_xml_entities(&replace_emmet_counter(t, idx)))
            .unwrap_or_default();

        if node.children.is_empty() {
            out.push(format!("{indent}{open}{rendered_text}</{}>", node.tag));
        } else {
            out.push(format!("{indent}{open}"));
            if !rendered_text.is_empty() {
                out.push(format!("{}  {rendered_text}", indent));
            }
            for child in &node.children {
                render_emmet_node(child, depth + 1, out);
            }
            out.push(format!("{indent}</{}>", node.tag));
        }
    }
}

/// Expands an Emmet abbreviation (e.g. `div.cls#id>ul>li*3`, `a[href]`, `button.primary{Click}`)
/// into clean formatted HTML.
pub fn expand_emmet(abbr: &str) -> Result<String, String> {
    let trimmed = abbr.trim();
    if trimmed.is_empty() {
        return Err("Emmet abbreviation cannot be empty".to_string());
    }
    let nodes = expand_emmet_chain(trimmed)?;
    if nodes.is_empty() {
        return Err("Unable to parse Emmet abbreviation".to_string());
    }
    let mut lines = Vec::new();
    for node in &nodes {
        render_emmet_node(node, 0, &mut lines);
    }
    Ok(lines.join("\n"))
}

fn strip_dangerous_preview_tags(html: &str, allow_scripts: bool) -> String {
    use regex::Regex;
    use std::sync::OnceLock;

    static BASE_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static META_REFRESH_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static SCRIPT_BLOCK_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static SCRIPT_OPEN_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static EVENT_HANDLER_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static DANGEROUS_SCHEME_RE: OnceLock<Option<Regex>> = OnceLock::new();

    let mut cleaned = html.to_string();
    // Iteratively sanitize to defeat nested tag tricks such as `<scr<script>ipt>`.
    for _ in 0..4 {
        let prev = cleaned.clone();
        if let Some(re) = BASE_RE.get_or_init(|| Regex::new(r"(?is)<base\b[^>]*>").ok()) {
            cleaned = re.replace_all(&cleaned, "").into_owned();
        }
        if let Some(re) = META_REFRESH_RE.get_or_init(|| {
            Regex::new(r#"(?is)<meta\b[^>]*http-equiv\s*=\s*['"]?refresh[^>]*>"#).ok()
        }) {
            cleaned = re.replace_all(&cleaned, "").into_owned();
        }
        if !allow_scripts {
            if let Some(re) = SCRIPT_BLOCK_RE
                .get_or_init(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script\s*>").ok())
            {
                cleaned = re.replace_all(&cleaned, "").into_owned();
            }
            if let Some(re) =
                SCRIPT_OPEN_RE.get_or_init(|| Regex::new(r"(?is)</?script\b[^>]*>").ok())
            {
                cleaned = re.replace_all(&cleaned, "").into_owned();
            }
            if let Some(re) = EVENT_HANDLER_RE.get_or_init(|| {
                Regex::new(r#"(?is)\s+on[a-z0-9_-]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#).ok()
            }) {
                cleaned = re.replace_all(&cleaned, "").into_owned();
            }
            if let Some(re) = DANGEROUS_SCHEME_RE.get_or_init(|| {
                Regex::new(r"(?is)(?:j[\s\x00-\x1f]*a[\s\x00-\x1f]*v[\s\x00-\x1f]*a[\s\x00-\x1f]*s[\s\x00-\x1f]*c[\s\x00-\x1f]*r[\s\x00-\x1f]*i[\s\x00-\x1f]*p[\s\x00-\x1f]*t|v[\s\x00-\x1f]*b[\s\x00-\x1f]*s[\s\x00-\x1f]*c[\s\x00-\x1f]*r[\s\x00-\x1f]*i[\s\x00-\x1f]*p[\s\x00-\x1f]*t|data\s*:\s*(?:text/html|image/svg\+xml))\s*:?").ok()
            }) {
                cleaned = re.replace_all(&cleaned, "blocked:").into_owned();
            }
        }
        if cleaned == prev {
            break;
        }
    }
    cleaned
}

/// Builds a CSP-hardened HTML preview document safe for rendering inside a sandboxed `<iframe>`.
pub fn build_safe_html_preview(html: &str, options: &HtmlPreviewOptions) -> String {
    let script_policy = if options.allow_inline_scripts {
        "script-src 'unsafe-inline'"
    } else {
        "script-src 'none'"
    };
    let csp = format!(
        "default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; {script_policy};"
    );
    let sanitized = strip_dangerous_preview_tags(html, options.allow_inline_scripts);
    let (bg, fg, border) = if options.dark_mode {
        ("#1e1f22", "#e6edf3", "#383c44")
    } else {
        ("#ffffff", "#1f2328", "#d8dde6")
    };
    let max_width_css = options
        .viewport_width
        .map(|w| format!("max-width: {w}px; margin: 0 auto;"))
        .unwrap_or_default();

    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\">\n<style>\n:root {{ color-scheme: {scheme}; }}\nhtml, body {{ margin: 0; padding: 12px; background: {bg}; color: {fg}; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; line-height: 1.5; {max_width_css} }}\ntable {{ border-collapse: collapse; width: 100%; }}\nth, td {{ border: 1px solid {border}; padding: 6px 10px; }}\n</style>\n</head>\n<body>\n{sanitized}\n</body>\n</html>",
        scheme = if options.dark_mode { "dark" } else { "light" },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_html_tag_tree_up_to_six_levels_and_handles_void_tags() {
        let html = "<div>\n  <section>\n    <article>\n      <main>\n        <ul>\n          <li>\n            <span>deep</span><br>\n          </li>\n        </ul>\n      </main>\n    </article>\n  </section>\n</div>";
        let spans = analyze_html_tag_tree(html, 6);
        assert!(spans.iter().any(|s| s.tag_name == "div" && s.depth == 1));
        assert!(spans.iter().any(|s| s.tag_name == "li" && s.depth == 6));
        assert!(spans.iter().any(|s| s.tag_name == "span" && s.depth == 6));
        assert!(spans.iter().any(|s| s.tag_name == "br"));
    }

    #[test]
    fn does_not_treat_comparisons_in_text_as_tags() {
        let spans = analyze_html_tag_tree("<p>\nif a < 5 && b > 3\n</p>", 6);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].tag_name, "p");
        assert_eq!((spans[0].start_line, spans[0].end_line), (1, 3));
    }

    #[test]
    fn expands_emmet_abbreviations_correctly() {
        let nested = expand_emmet("div.cls#id>ul>li*3").unwrap();
        assert_eq!(
            nested,
            "<div id=\"id\" class=\"cls\">\n  <ul>\n    <li></li>\n    <li></li>\n    <li></li>\n  </ul>\n</div>"
        );

        let link = expand_emmet("a[href]").unwrap();
        assert_eq!(link, "<a href=\"\"></a>");

        let btn = expand_emmet("button.primary{Click}").unwrap();
        assert_eq!(btn, "<button class=\"primary\">Click</button>");

        let numbered = expand_emmet("ul>li.item{Item $}*2").unwrap();
        assert!(numbered.contains("<li class=\"item\">Item 1</li>"));
        assert!(numbered.contains("<li class=\"item\">Item 2</li>"));
    }

    #[test]
    fn builds_csp_hardened_preview_document() {
        let preview = build_safe_html_preview(
            "<h1>Hello</h1>",
            &HtmlPreviewOptions {
                dark_mode: true,
                viewport_width: Some(375),
                allow_inline_scripts: false,
            },
        );
        assert!(preview.contains("Content-Security-Policy"));
        assert!(preview.contains("script-src 'none'"));
        assert!(preview.contains("max-width: 375px"));
        assert!(preview.contains("<h1>Hello</h1>"));
    }

    #[test]
    fn defaults_inline_scripts_off_and_blocks_mixed_case_xss_bypass() {
        let defaults = HtmlPreviewOptions::default();
        assert!(!defaults.allow_inline_scripts);

        let preview = build_safe_html_preview(
            "<Base href=\"https://evil.test\"><scr<script>ipt>alert(1)</script><a href=\"jAvA\tScRiPt:alert(2)\" ONCLICK=\"evil()\">x</a>",
            &defaults,
        );
        assert!(preview.contains("script-src 'none'"));
        assert!(!preview.to_ascii_lowercase().contains("<base"));
        assert!(!preview.to_ascii_lowercase().contains("<script"));
        assert!(!preview.to_ascii_lowercase().contains("onclick"));
        assert!(!preview.to_ascii_lowercase().contains("javascript:"));
    }
}
