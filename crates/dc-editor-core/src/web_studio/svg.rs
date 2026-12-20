use super::emmet::find_tag_end_bytes;
use super::*;

/// Structural metadata extracted from an SVG document for the SVG Split-Preview HUD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SvgInspectInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_box: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
    pub element_count: usize,
    pub byte_len: usize,
}

/// Inspects an SVG document to extract `viewBox`, `width`, `height`, total element count, and byte length.
#[must_use]
pub fn inspect_svg(svg: &str) -> SvgInspectInfo {
    let mut view_box = None;
    let mut width = None;
    let mut height = None;
    let mut element_count = 0_usize;

    let bytes = svg.as_bytes();
    let mut pos = 0_usize;

    while pos < bytes.len() {
        let rest = &svg[pos..];
        if rest.starts_with("<!--") {
            pos += rest.find("-->").map_or(rest.len(), |end| end + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") || rest.starts_with("</") {
            pos += find_tag_end_bytes(rest);
            continue;
        }
        if bytes[pos] == b'<' {
            let tag_len = find_tag_end_bytes(rest);
            let tag_slice = &rest[..tag_len];
            let inner = tag_slice
                .trim_start_matches('<')
                .trim_end_matches('>')
                .trim();
            let tag_name: String = inner
                .trim_end_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(*c, '-' | ':' | '_'))
                .collect();

            if !tag_name.is_empty() {
                element_count += 1;
                if tag_name.eq_ignore_ascii_case("svg") && view_box.is_none() && width.is_none() {
                    let attrs = &inner[tag_name.len()..];
                    view_box = extract_xml_attr(attrs, "viewBox");
                    width = extract_xml_attr(attrs, "width");
                    height = extract_xml_attr(attrs, "height");
                }
            }
            pos += tag_len;
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }

    SvgInspectInfo {
        view_box,
        width,
        height,
        element_count,
        byte_len: svg.len(),
    }
}

pub(super) fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
    let chars: Vec<char> = attrs.chars().collect();
    let len = chars.len();
    let mut i = 0_usize;

    while i < len {
        while i < len && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        let key_start = i;
        while i < len && !chars[i].is_whitespace() && chars[i] != '=' && chars[i] != '/' {
            i += 1;
        }
        let key: String = chars[key_start..i].iter().collect();
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len && chars[i] == '=' {
            i += 1;
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
            if i < len && (chars[i] == '"' || chars[i] == '\'') {
                let q = chars[i];
                i += 1;
                let val_start = i;
                while i < len && chars[i] != q {
                    i += 1;
                }
                let val: String = chars[val_start..i].iter().collect();
                if i < len {
                    i += 1;
                }
                if key.eq_ignore_ascii_case(name) {
                    return Some(val);
                }
                continue;
            }
        }
        if i == key_start {
            i += 1;
        }
    }
    None
}

#[derive(Debug)]
pub(super) enum XmlToken {
    Open(String),
    SelfClose(String),
    Close(String),
    Comment(String),
    Prolog(String),
    Text(String),
}

pub(super) fn tokenize_xml_nodes(input: &str) -> Vec<XmlToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut pos = 0_usize;

    while pos < bytes.len() {
        let rest = &input[pos..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |i| i + 3);
            tokens.push(XmlToken::Comment(rest[..end].to_owned()));
            pos += end;
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            let end = find_tag_end_bytes(rest);
            tokens.push(XmlToken::Prolog(rest[..end].to_owned()));
            pos += end;
            continue;
        }
        if rest.starts_with("</") {
            let end = find_tag_end_bytes(rest);
            tokens.push(XmlToken::Close(rest[..end].trim().to_owned()));
            pos += end;
            continue;
        }
        if bytes[pos] == b'<' {
            let end = find_tag_end_bytes(rest);
            let slice = rest[..end].trim();
            if slice.ends_with("/>") {
                tokens.push(XmlToken::SelfClose(slice.to_owned()));
            } else {
                tokens.push(XmlToken::Open(slice.to_owned()));
            }
            pos += end;
            continue;
        }
        let next_lt = rest.find('<').unwrap_or(rest.len());
        let text = rest[..next_lt].trim();
        if !text.is_empty() {
            tokens.push(XmlToken::Text(text.to_owned()));
        }
        pos += next_lt;
    }

    tokens
}

/// Pretty-formats an SVG document with 2-space indentation per nesting level.
#[must_use]
pub fn format_svg(svg: &str) -> String {
    let tokens = tokenize_xml_nodes(svg);
    if tokens.is_empty() {
        return svg.trim().to_owned();
    }

    let mut lines: Vec<String> = Vec::with_capacity(tokens.len());
    let mut depth = 0_usize;
    let mut i = 0_usize;

    while i < tokens.len() {
        match &tokens[i] {
            XmlToken::Open(open) => {
                let indent = "  ".repeat(depth);
                // Keep `<tag>short text</tag>` compact on a single line.
                if i + 2 < tokens.len()
                    && let (XmlToken::Text(text), XmlToken::Close(close)) =
                        (&tokens[i + 1], &tokens[i + 2])
                {
                    lines.push(format!("{indent}{open}{text}{close}"));
                    i += 3;
                    continue;
                }
                // Keep empty `<tag></tag>` compact on one line.
                if i + 1 < tokens.len()
                    && let XmlToken::Close(close) = &tokens[i + 1]
                {
                    lines.push(format!("{indent}{open}{close}"));
                    i += 2;
                    continue;
                }
                lines.push(format!("{indent}{open}"));
                depth += 1;
            }
            XmlToken::Close(close) => {
                depth = depth.saturating_sub(1);
                let indent = "  ".repeat(depth);
                lines.push(format!("{indent}{close}"));
            }
            XmlToken::SelfClose(tag) | XmlToken::Comment(tag) | XmlToken::Prolog(tag) => {
                let indent = "  ".repeat(depth);
                lines.push(format!("{indent}{tag}"));
            }
            XmlToken::Text(text) => {
                let indent = "  ".repeat(depth);
                lines.push(format!("{indent}{text}"));
            }
        }
        i += 1;
    }

    lines.join("\n")
}

/// Optimizes and minifies an SVG document by stripping comments, XML prologs, `<metadata>` blocks,
/// editor-specific attributes, empty `<defs></defs>` containers, and redundant whitespace.
#[must_use]
pub fn optimize_svg(svg: &str) -> String {
    let tokens = tokenize_xml_nodes(svg);
    if tokens.is_empty() {
        return svg.trim().to_owned();
    }

    let mut out = String::with_capacity(svg.len());
    let mut skip_metadata_depth = 0_usize;
    let mut i = 0_usize;

    while i < tokens.len() {
        if skip_metadata_depth > 0 {
            match &tokens[i] {
                XmlToken::Open(tag) if tag_name_of(tag).eq_ignore_ascii_case("metadata") => {
                    skip_metadata_depth += 1;
                }
                XmlToken::Close(tag) if tag_name_of(tag).eq_ignore_ascii_case("metadata") => {
                    skip_metadata_depth = skip_metadata_depth.saturating_sub(1);
                }
                _ => {}
            }
            i += 1;
            continue;
        }

        match &tokens[i] {
            XmlToken::Comment(_) | XmlToken::Prolog(_) => {}
            XmlToken::Open(open) => {
                let name = tag_name_of(open);
                if name.eq_ignore_ascii_case("metadata") {
                    skip_metadata_depth = 1;
                    i += 1;
                    continue;
                }
                // Strip empty `<defs></defs>`
                if name.eq_ignore_ascii_case("defs")
                    && i + 1 < tokens.len()
                    && let XmlToken::Close(close) = &tokens[i + 1]
                    && tag_name_of(close).eq_ignore_ascii_case("defs")
                {
                    i += 2;
                    continue;
                }
                out.push_str(&minify_tag(open));
            }
            XmlToken::SelfClose(tag) => {
                if !tag_name_of(tag).eq_ignore_ascii_case("metadata") {
                    out.push_str(&minify_tag(tag));
                }
            }
            XmlToken::Close(close) => {
                let name = tag_name_of(close);
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            XmlToken::Text(text) => {
                let collapsed: Vec<&str> = text.split_whitespace().collect();
                out.push_str(&collapsed.join(" "));
            }
        }
        i += 1;
    }

    out
}

pub(super) fn tag_name_of(tag: &str) -> &str {
    let trimmed = tag
        .trim_start_matches("</")
        .trim_start_matches('<')
        .trim_end_matches("/>")
        .trim_end_matches('>');
    trimmed.split_whitespace().next().unwrap_or("")
}

pub(super) fn minify_tag(tag: &str) -> String {
    let self_closing = tag.ends_with("/>");
    let inner = tag
        .trim_start_matches('<')
        .trim_end_matches("/>")
        .trim_end_matches('>')
        .trim();

    let name = inner.split_whitespace().next().unwrap_or("");
    let attr_str = inner[name.len()..].trim();

    let mut out = String::with_capacity(tag.len());
    out.push('<');
    out.push_str(name);

    // Parse attributes and drop editor metadata attributes (`xmlns:inkscape`, `xmlns:sodipodi`, `data-name`).
    let chars: Vec<char> = attr_str.chars().collect();
    let len = chars.len();
    let mut i = 0_usize;

    while i < len {
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let key_start = i;
        while i < len && !chars[i].is_whitespace() && chars[i] != '=' {
            i += 1;
        }
        let key: String = chars[key_start..i].iter().collect();
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }

        let mut value: Option<(char, String)> = None;
        if i < len && chars[i] == '=' {
            i += 1;
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
            if i < len && (chars[i] == '"' || chars[i] == '\'') {
                let q = chars[i];
                i += 1;
                let val_start = i;
                while i < len && chars[i] != q {
                    i += 1;
                }
                let raw_val: String = chars[val_start..i].iter().collect();
                if i < len {
                    i += 1;
                }
                let compact_val: String = raw_val.split_whitespace().collect::<Vec<_>>().join(" ");
                value = Some((q, compact_val));
            }
        }

        let skip_attr = key.starts_with("inkscape:")
            || key.starts_with("sodipodi:")
            || key == "xmlns:inkscape"
            || key == "xmlns:sodipodi"
            || key == "data-name";

        if !skip_attr && !key.is_empty() {
            out.push(' ');
            out.push_str(&key);
            if let Some((q, v)) = value {
                out.push('=');
                out.push(q);
                out.push_str(&v);
                out.push(q);
            }
        }
    }

    if self_closing {
        out.push_str("/>");
    } else {
        out.push('>');
    }
    out
}
