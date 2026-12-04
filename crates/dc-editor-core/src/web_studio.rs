//! Frontend & Web Studio editor capabilities: full CSS Emmet expansion,
//! HTML Emmet wrap/tag balancing, and SVG inspection/formatting/optimization (Prompt 039).

use crate::structured::html::{expand_emmet, is_void_html_tag};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// 1. Full CSS Emmet Expansion
// ---------------------------------------------------------------------------

/// Expands a CSS Emmet abbreviation (or `+`-chained sequence of abbreviations) into
/// standard CSS property declarations.
///
/// Examples:
/// - `df` -> `display: flex;`
/// - `m10-20` -> `margin: 10px 20px;`
/// - `p1r` -> `padding: 1rem;`
/// - `p10-20-30` -> `padding: 10px 20px 30px;`
/// - `bgc#fff` -> `background-color: #fff;`
/// - `c#333` -> `color: #333;`
/// - `bd1-s-#000` -> `border: 1px solid #000;`
/// - `jc-sb` -> `justify-content: space-between;`
/// - `ai-c` -> `align-items: center;`
/// - `w100p` -> `width: 100%;`
/// - `h100vh` -> `height: 100vh;`
/// - `fz14` -> `font-size: 14px;`
/// - `fw700` -> `font-weight: 700;`
/// - `br8` -> `border-radius: 8px;`
/// - `posa` -> `position: absolute;`
/// - `gap12` -> `gap: 12px;`
#[must_use]
pub fn expand_css_emmet(abbr: &str) -> Option<String> {
    let trimmed = abbr.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.contains('+') {
        let mut results = Vec::new();
        for part in trimmed.split('+') {
            results.push(expand_single_css_emmet(part.trim())?);
        }
        if results.is_empty() {
            return None;
        }
        return Some(results.join("\n"));
    }

    expand_single_css_emmet(trimmed)
}

fn expand_single_css_emmet(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }

    let (token, important) = match raw.strip_suffix('!') {
        Some(rest) if !rest.is_empty() => (rest, true),
        _ => (raw, false),
    };

    let (prop, val) = expand_css_pair(token)?;
    if important {
        Some(format!("{prop}: {val} !important;"))
    } else {
        Some(format!("{prop}: {val};"))
    }
}

fn expand_css_pair(token: &str) -> Option<(&'static str, String)> {
    // 1. Exact keyword lookup table
    if let Some((prop, val)) = exact_css_keyword(token) {
        return Some((prop, val.to_owned()));
    }

    // 2. Color abbreviations: `bgc#...`, `bg#...`, `c#...`
    if let Some(hex) = token.strip_prefix("bgc#") {
        return Some(("background-color", normalize_emmet_hex(hex)?));
    }
    if let Some(hex) = token.strip_prefix("bg#") {
        return Some(("background", normalize_emmet_hex(hex)?));
    }
    if let Some(hex) = token.strip_prefix("c#") {
        return Some(("color", normalize_emmet_hex(hex)?));
    }

    // 3. Border shorthand: `bd<width>-<style>-#<color>` (e.g. `bd1-s-#000`)
    if let Some(rest) = token.strip_prefix("bd")
        && let Some(val) = parse_border_shorthand(rest)
    {
        return Some(("border", val));
    }

    // 4. Unitless numeric properties: `fw700`, `lh1.5`, `op0.5`, `z10`, `fl1`, `fx1`
    for (prefix, prop) in [
        ("fw", "font-weight"),
        ("lh", "line-height"),
        ("op", "opacity"),
        ("z", "z-index"),
        ("fl", "flex"),
        ("fx", "flex"),
    ] {
        if let Some(rest) = token.strip_prefix(prefix)
            && !rest.is_empty()
            && let Some(val) = format_unitless_or_explicit_value(rest)
        {
            return Some((prop, val));
        }
    }

    // 5. Multi-value / dimensional CSS properties (longest prefixes checked first!)
    const LENGTH_PREFIXES: &[(&str, &str)] = &[
        ("rgap", "row-gap"),
        ("cgap", "column-gap"),
        ("bdrs", "border-radius"),
        ("minw", "min-width"),
        ("maxw", "max-width"),
        ("minh", "min-height"),
        ("maxh", "max-height"),
        ("miw", "min-width"),
        ("maw", "max-width"),
        ("mih", "min-height"),
        ("mah", "max-height"),
        ("gap", "gap"),
        ("mt", "margin-top"),
        ("mr", "margin-right"),
        ("mb", "margin-bottom"),
        ("ml", "margin-left"),
        ("pt", "padding-top"),
        ("pr", "padding-right"),
        ("pb", "padding-bottom"),
        ("pl", "padding-left"),
        ("fz", "font-size"),
        ("br", "border-radius"),
        ("m", "margin"),
        ("p", "padding"),
        ("w", "width"),
        ("h", "height"),
        ("t", "top"),
        ("r", "right"),
        ("b", "bottom"),
        ("l", "left"),
        ("g", "gap"),
    ];

    for &(prefix, prop) in LENGTH_PREFIXES {
        if let Some(rest) = token.strip_prefix(prefix)
            && !rest.is_empty()
            && starts_like_css_value(rest)
            && let Some(val) = format_css_multi_values(rest)
        {
            return Some((prop, val));
        }
    }

    None
}

fn exact_css_keyword(token: &str) -> Option<(&'static str, &'static str)> {
    let pair = match token {
        // Display
        "df" => ("display", "flex"),
        "dg" => ("display", "grid"),
        "db" => ("display", "block"),
        "di" => ("display", "inline"),
        "dib" => ("display", "inline-block"),
        "dif" => ("display", "inline-flex"),
        "dig" => ("display", "inline-grid"),
        "dn" => ("display", "none"),
        // Position
        "posa" | "poa" => ("position", "absolute"),
        "posr" | "por" => ("position", "relative"),
        "posf" | "pof" => ("position", "fixed"),
        "poss" => ("position", "static"),
        "posst" => ("position", "sticky"),
        // Flex / Grid alignment
        "jc-sb" | "jcsb" => ("justify-content", "space-between"),
        "jc-sa" | "jcsa" => ("justify-content", "space-around"),
        "jc-se" | "jcse" => ("justify-content", "space-evenly"),
        "jc-c" | "jcc" => ("justify-content", "center"),
        "jc-fs" | "jcfs" => ("justify-content", "flex-start"),
        "jc-fe" | "jcfe" => ("justify-content", "flex-end"),
        "ai-c" | "aic" => ("align-items", "center"),
        "ai-fs" | "aifs" => ("align-items", "flex-start"),
        "ai-fe" | "aife" => ("align-items", "flex-end"),
        "ai-s" | "ais" => ("align-items", "stretch"),
        "ai-b" | "aib" => ("align-items", "baseline"),
        "fxd-c" | "fxdc" => ("flex-direction", "column"),
        "fxd-r" | "fxdr" => ("flex-direction", "row"),
        "fxw-w" | "fxww" => ("flex-wrap", "wrap"),
        "fxw-n" | "fxwn" => ("flex-wrap", "nowrap"),
        // Borders / Backgrounds
        "bdn" => ("border", "none"),
        "bgct" | "bgc-t" => ("background-color", "transparent"),
        "bg-n" | "bgn" => ("background", "none"),
        // Typography
        "fwb" => ("font-weight", "bold"),
        "fwn" => ("font-weight", "normal"),
        "fsi" => ("font-style", "italic"),
        "fsn" => ("font-style", "normal"),
        "tac" => ("text-align", "center"),
        "tal" => ("text-align", "left"),
        "tar" => ("text-align", "right"),
        "taj" => ("text-align", "justify"),
        "tdn" => ("text-decoration", "none"),
        "tdu" => ("text-decoration", "underline"),
        "ttu" => ("text-transform", "uppercase"),
        "ttl" => ("text-transform", "lowercase"),
        "ttc" => ("text-transform", "capitalize"),
        // Overflow, cursor, box-sizing, visibility
        "ovh" => ("overflow", "hidden"),
        "ova" => ("overflow", "auto"),
        "ovs" => ("overflow", "scroll"),
        "ovv" => ("overflow", "visible"),
        "curp" => ("cursor", "pointer"),
        "curd" => ("cursor", "default"),
        "bxzbb" => ("box-sizing", "border-box"),
        "bxzcb" => ("box-sizing", "content-box"),
        "vh" => ("visibility", "hidden"),
        "vv" => ("visibility", "visible"),
        "usn" => ("user-select", "none"),
        "pen" => ("pointer-events", "none"),
        _ => return None,
    };
    Some(pair)
}

fn normalize_emmet_hex(hex: &str) -> Option<String> {
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        1 => {
            let ch = hex.chars().next()?;
            Some(format!("#{ch}{ch}{ch}"))
        }
        2 => Some(format!("#{hex}{hex}{hex}")),
        3 | 4 | 6 | 8 => Some(format!("#{hex}")),
        _ => None,
    }
}

fn parse_border_shorthand(rest: &str) -> Option<String> {
    // e.g. `1-s-#000`, `2px-d-#2563eb`, `1-solid-#ccc`
    let parts: Vec<&str> = rest.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let width = format_css_length_atom(parts[0])?;
    let style = match parts[1] {
        "s" | "solid" => "solid",
        "d" | "dashed" => "dashed",
        "dt" | "dotted" => "dotted",
        "db" | "double" => "double",
        "n" | "none" => "none",
        _ => return None,
    };
    let color = if let Some(hex) = parts[2].strip_prefix('#') {
        normalize_emmet_hex(hex)?
    } else if parts[2].chars().all(|c| c.is_ascii_alphabetic()) && !parts[2].is_empty() {
        parts[2].to_owned()
    } else {
        return None;
    };
    Some(format!("{width} {style} {color}"))
}

fn starts_like_css_value(rest: &str) -> bool {
    let mut chars = rest.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first.is_ascii_digit() || first == '.' {
        return true;
    }
    if first == '-' {
        return chars.next().is_some_and(|c| c.is_ascii_digit() || c == '.');
    }
    rest == "a" || rest == "auto"
}

fn format_unitless_or_explicit_value(rest: &str) -> Option<String> {
    if rest.chars().all(|c| c.is_ascii_digit() || c == '.')
        && rest.chars().any(|c| c.is_ascii_digit())
    {
        return Some(rest.to_owned());
    }
    format_css_length_atom(rest)
}

fn format_css_multi_values(rest: &str) -> Option<String> {
    // Leading negative single value like `m-10` vs multi-value `m10-20` / `m10--20`
    let mut tokens: Vec<String> = Vec::new();
    let chars: Vec<char> = rest.chars().collect();
    let len = chars.len();
    let mut i = 0_usize;

    while i < len {
        let mut cur = String::new();
        if chars[i] == '-' {
            cur.push('-');
            i += 1;
        }
        while i < len && chars[i] != '-' {
            cur.push(chars[i]);
            i += 1;
        }
        if cur.is_empty() || cur == "-" {
            return None;
        }
        tokens.push(format_css_length_atom(&cur)?);
        if i < len && chars[i] == '-' {
            i += 1; // delimiter between values
            if i == len {
                return None;
            }
        }
    }

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn format_css_length_atom(atom: &str) -> Option<String> {
    if atom == "a" || atom == "auto" {
        return Some("auto".to_owned());
    }

    let (neg, body) = match atom.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", atom),
    };

    let num_end = body
        .char_indices()
        .find(|&(_, c)| !(c.is_ascii_digit() || c == '.'))
        .map_or(body.len(), |(idx, _)| idx);

    let num = &body[..num_end];
    if num.is_empty() || !num.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let unit_raw = &body[num_end..];

    let unit = match unit_raw {
        "" => {
            if num == "0" {
                ""
            } else {
                "px"
            }
        }
        "p" | "%" => "%",
        "r" | "rem" => "rem",
        "e" | "em" => "em",
        "px" => "px",
        "vh" => "vh",
        "vw" => "vw",
        "vmin" => "vmin",
        "vmax" => "vmax",
        "ch" => "ch",
        "fr" => "fr",
        "dvh" => "dvh",
        "svh" => "svh",
        _ => return None,
    };

    Some(format!("{neg}{num}{unit}"))
}

// ---------------------------------------------------------------------------
// 2. HTML Emmet Wrap with Abbreviation & Tag Balancing
// ---------------------------------------------------------------------------

/// Wraps `selection` inside the innermost element produced by HTML Emmet abbreviation `abbr`.
///
/// Supports per-line wrapping when `abbr` ends with `*` (e.g. `ul>li*`).
#[must_use]
pub fn wrap_with_emmet_abbreviation(selection: &str, abbr: &str) -> Option<String> {
    let trimmed_abbr = abbr.trim();
    if trimmed_abbr.is_empty() {
        return None;
    }

    // Per-line repeating wrap mode: e.g. `ul>li*` wraps each non-empty line of `selection`.
    if let Some(base_abbr) = trimmed_abbr.strip_suffix('*')
        && !base_abbr.is_empty()
    {
        let lines: Vec<&str> = selection
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            return None;
        }
        let numbered_abbr = format!("{base_abbr}*{}", lines.len());
        let expanded = expand_emmet(&numbered_abbr).ok()?;
        let mut wrapped = expanded;
        for line in lines {
            let empty_pair_idx = wrapped.find("></")?;
            wrapped.insert_str(empty_pair_idx + 1, line);
        }
        return Some(wrapped);
    }

    let expanded = expand_emmet(trimmed_abbr).ok()?;
    let empty_pair_idx = expanded.find("></")?;

    if selection.contains('\n') {
        // Compute indentation of the leaf line so multi-line selection aligns neatly.
        let line_start = expanded[..empty_pair_idx]
            .rfind('\n')
            .map_or(0, |pos| pos + 1);
        let leaf_indent: String = expanded[line_start..empty_pair_idx]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let inner_indent = format!("{leaf_indent}  ");
        let indented_selection = selection
            .lines()
            .map(|l| {
                if l.trim().is_empty() {
                    String::new()
                } else {
                    format!("{inner_indent}{l}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");

        let mut out = String::with_capacity(expanded.len() + indented_selection.len() + 16);
        out.push_str(&expanded[..empty_pair_idx + 1]);
        out.push('\n');
        out.push_str(&indented_selection);
        out.push('\n');
        out.push_str(&leaf_indent);
        out.push_str(&expanded[empty_pair_idx + 1..]);
        Some(out)
    } else {
        let mut out = String::with_capacity(expanded.len() + selection.len());
        out.push_str(&expanded[..empty_pair_idx + 1]);
        out.push_str(selection);
        out.push_str(&expanded[empty_pair_idx + 1..]);
        Some(out)
    }
}

#[derive(Debug, Clone)]
struct TagRange {
    outer: (usize, usize),
    inner: Option<(usize, usize)>,
}

struct OpenTagEntry {
    lower_name: String,
    open_start: usize,
    open_end: usize,
}

fn parse_html_tag_ranges(html: &str) -> Vec<TagRange> {
    let mut ranges = Vec::new();
    let mut stack: Vec<OpenTagEntry> = Vec::new();
    let bytes = html.as_bytes();
    let mut pos = 0_usize;

    while pos < bytes.len() {
        let rest = &html[pos..];

        if rest.starts_with("<!--") {
            pos += rest.find("-->").map_or(rest.len(), |end| end + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            pos += rest.find('>').map_or(rest.len(), |end| end + 1);
            continue;
        }
        if rest.starts_with("</") {
            let tag_len = find_tag_end_bytes(rest);
            let close_end = pos + tag_len;
            let close_name = rest[2..tag_len.saturating_sub(1)]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if !close_name.is_empty()
                && let Some(match_idx) = stack.iter().rposition(|e| e.lower_name == close_name)
            {
                let entry = stack.remove(match_idx);
                stack.truncate(match_idx);
                ranges.push(TagRange {
                    outer: (entry.open_start, close_end),
                    inner: Some((entry.open_end, pos)),
                });
            }
            pos = close_end;
            continue;
        }
        if bytes[pos] == b'<' {
            let tag_len = find_tag_end_bytes(rest);
            let open_end = pos + tag_len;
            let slice = &rest[..tag_len];
            let inner = slice.trim_start_matches('<').trim_end_matches('>').trim();
            let self_closing = inner.ends_with('/');
            let tag_name: String = inner
                .trim_end_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ':')
                .collect();

            if !tag_name.is_empty() {
                let lower_name = tag_name.to_ascii_lowercase();
                if self_closing || is_void_html_tag(&lower_name) {
                    ranges.push(TagRange {
                        outer: (pos, open_end),
                        inner: None,
                    });
                } else {
                    stack.push(OpenTagEntry {
                        lower_name,
                        open_start: pos,
                        open_end,
                    });
                }
            }
            pos = open_end;
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }

    ranges
}

fn find_tag_end_bytes(slice: &str) -> usize {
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

/// Computes the balanced HTML tag byte range `(start, end)` around `offset`.
///
/// - When `outward == true`, returns the smallest enclosing element's outer `(start, end)` range
///   (stepping up to its parent when `offset` is already at the element's boundary).
/// - When `outward == false`, steps inward into the first child element (when on the opening/closing
///   tag) or the element's inner content range.
#[must_use]
pub fn balance_html_tag(html: &str, offset: usize, outward: bool) -> Option<(usize, usize)> {
    if html.is_empty() {
        return None;
    }
    let clamped = offset.min(html.len());
    let ranges = parse_html_tag_ranges(html);
    if ranges.is_empty() {
        return None;
    }

    let mut enclosing: Vec<&TagRange> = ranges
        .iter()
        .filter(|r| r.outer.0 <= clamped && clamped <= r.outer.1)
        .collect();
    enclosing.sort_by_key(|r| r.outer.1.saturating_sub(r.outer.0));

    let smallest = *enclosing.first()?;

    if outward {
        if (clamped == smallest.outer.0 || clamped == smallest.outer.1) && enclosing.len() > 1 {
            return Some(enclosing[1].outer);
        }
        return Some(smallest.outer);
    }

    // Inward balance
    let (inner_start, inner_end) = smallest.inner?;
    if clamped < inner_start || clamped > inner_end {
        // Cursor is on the opening or closing tag: prefer the first direct child element inside.
        let mut children: Vec<&TagRange> = ranges
            .iter()
            .filter(|r| {
                r.outer.0 >= inner_start && r.outer.1 <= inner_end && r.outer != smallest.outer
            })
            .collect();
        children.sort_by_key(|r| (r.outer.0, std::cmp::Reverse(r.outer.1)));
        if let Some(first_child) = children.first() {
            return Some(first_child.outer);
        }
    }

    if inner_start <= inner_end {
        Some((inner_start, inner_end))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 3. SVG Inspection, Pretty Formatting & Minifying Optimization
// ---------------------------------------------------------------------------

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

fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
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
enum XmlToken {
    Open(String),
    SelfClose(String),
    Close(String),
    Comment(String),
    Prolog(String),
    Text(String),
}

fn tokenize_xml_nodes(input: &str) -> Vec<XmlToken> {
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

fn tag_name_of(tag: &str) -> &str {
    let trimmed = tag
        .trim_start_matches("</")
        .trim_start_matches('<')
        .trim_end_matches("/>")
        .trim_end_matches('>');
    trimmed.split_whitespace().next().unwrap_or("")
}

fn minify_tag(tag: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extras::comment_style_for;
    use crate::highlight::{LanguageId, LexState, TokenKind, tokenize_line};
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

        let (open_script, s1) =
            tokenize_line(LanguageId::Svelte, "<script lang=\"ts\">", LexState::Normal);
        assert_eq!(s1, LexState::SvelteScript);
        assert!(
            open_script
                .iter()
                .any(|s| s.token_kind == TokenKind::Keyword)
        );

        let (ts_line, s2) = tokenize_line(LanguageId::Svelte, "  let count: number = 0;", s1);
        assert_eq!(s2, LexState::SvelteScript);
        assert!(ts_line.iter().any(|s| s.token_kind == TokenKind::Keyword));
        assert!(ts_line.iter().any(|s| s.token_kind == TokenKind::Type));
        assert!(ts_line.iter().any(|s| s.token_kind == TokenKind::Number));

        let (_, s3) = tokenize_line(LanguageId::Svelte, "</script>", s2);
        assert_eq!(s3, LexState::Normal);

        let (tpl_spans, s4) = tokenize_line(
            LanguageId::Svelte,
            "{#if count > 0}<Counter {count} />{/if}",
            s3,
        );
        assert_eq!(s4, LexState::Normal);
        assert!(tpl_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));
        assert!(tpl_spans.iter().any(|s| s.token_kind == TokenKind::Type));

        let (each_spans, _) = tokenize_line(
            LanguageId::Svelte,
            "{#each items as item}<li>{item}</li>{/each}",
            LexState::Normal,
        );
        assert!(
            each_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Keyword)
        );

        let (_, st1) = tokenize_line(LanguageId::Svelte, "<style>", LexState::Normal);
        assert_eq!(st1, LexState::SvelteStyle);
        let (css_line, st2) = tokenize_line(LanguageId::Svelte, "  .btn { color: #2563eb; }", st1);
        assert_eq!(st2, LexState::SvelteStyle);
        assert!(css_line.iter().any(|s| s.token_kind == TokenKind::Type));
        assert!(css_line.iter().any(|s| s.token_kind == TokenKind::Property));
        let (_, st3) = tokenize_line(LanguageId::Svelte, "</style>", st2);
        assert_eq!(st3, LexState::Normal);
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
}
