//! Lightweight, zero-dependency, panic-free XML parser for JUnit, TRX, JaCoCo, and Cobertura
//! test and coverage reports.

use std::collections::BTreeMap;

/// Minimal DOM node produced by [`parse_xml_elements`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlNode {
    pub name: String,
    pub attrs: BTreeMap<String, String>,
    pub text: String,
    pub children: Vec<XmlNode>,
}

impl XmlNode {
    /// Returns the attribute value for `key` if present.
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    /// Returns the first direct child matching `tag` (ignoring XML namespace prefixes).
    pub fn child(&self, tag: &str) -> Option<&XmlNode> {
        self.children
            .iter()
            .find(|c| strip_ns(&c.name).eq_ignore_ascii_case(tag))
    }

    /// Iterates direct children matching `tag` (ignoring XML namespace prefixes).
    pub fn children_named<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children
            .iter()
            .filter(move |c| strip_ns(&c.name).eq_ignore_ascii_case(tag))
    }

    /// Recursively collects all descendant nodes (including `self`) matching `tag`.
    pub fn collect_named<'a>(&'a self, tag: &str, out: &mut Vec<&'a XmlNode>) {
        if strip_ns(&self.name).eq_ignore_ascii_case(tag) {
            out.push(self);
        }
        for child in &self.children {
            child.collect_named(tag, out);
        }
    }

    /// Concatenates this node's text and all descendant text nodes.
    pub fn all_text(&self) -> String {
        let mut out = self.text.clone();
        for child in &self.children {
            let sub = child.all_text();
            if !sub.is_empty() {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&sub);
            }
        }
        out
    }
}

fn strip_ns(name: &str) -> &str {
    name.rsplit_once(':')
        .map(|(_, local)| local)
        .unwrap_or(name)
}

/// Decodes standard XML entities (`&lt;`, `&gt;`, `&amp;`, `&quot;`, `&apos;`, `&#N;`, `&#xH;`).
pub fn decode_xml_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        let Some(semi) = after_amp.find(';') else {
            out.push('&');
            rest = after_amp;
            continue;
        };
        let entity = &after_amp[..semi];
        match entity {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            num if num.starts_with("#x") || num.starts_with("#X") => {
                if let Ok(code) = u32::from_str_radix(&num[2..], 16)
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                }
            }
            num if num.starts_with('#') => {
                if let Ok(code) = num[1..].parse::<u32>()
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                }
            }
            _ => {
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &after_amp[semi + 1..];
    }
    out.push_str(rest);
    out
}

/// Parses an XML document into top-level [`XmlNode`] elements (tolerant of prologs, DOCTYPE,
/// comments, CDATA sections, and malformed trailing bytes).
pub fn parse_xml_elements(input: &str) -> Vec<XmlNode> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut roots: Vec<XmlNode> = Vec::new();

    // Skip UTF-8 BOM if present.
    if input.starts_with('\u{feff}') {
        i = 3;
    }

    while i < len {
        if bytes[i] == b'<' {
            // Comment: <!-- ... -->
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i += 4 + end + 3;
                } else {
                    break;
                }
                continue;
            }
            // CDATA: <![CDATA[ ... ]]>
            if input[i..].starts_with("<![CDATA[") {
                if let Some(end) = input[i + 9..].find("]]>") {
                    let cdata = &input[i + 9..i + 9 + end];
                    if let Some(top) = stack.last_mut() {
                        top.text.push_str(cdata);
                    }
                    i += 9 + end + 3;
                } else {
                    break;
                }
                continue;
            }
            // Processing instruction: <? ... ?>
            if input[i..].starts_with("<?") {
                if let Some(end) = input[i + 2..].find("?>") {
                    i += 2 + end + 2;
                } else {
                    break;
                }
                continue;
            }
            // Declaration / DOCTYPE: <! ... >
            if input[i..].starts_with("<!") {
                let mut depth = 1usize;
                let mut j = i + 2;
                while j < len && depth > 0 {
                    if bytes[j] == b'<' {
                        depth += 1;
                    } else if bytes[j] == b'>' {
                        depth -= 1;
                    }
                    j += 1;
                }
                i = j;
                continue;
            }
            // Closing tag: </name>
            if input[i..].starts_with("</") {
                if let Some(end) = input[i + 2..].find('>') {
                    let raw_name = input[i + 2..i + 2 + end].trim();
                    let target = strip_ns(raw_name);
                    if let Some(pos) = stack
                        .iter()
                        .rposition(|n| strip_ns(&n.name).eq_ignore_ascii_case(target))
                    {
                        while stack.len() > pos {
                            if let Some(popped) = stack.pop() {
                                if let Some(parent) = stack.last_mut() {
                                    parent.children.push(popped);
                                } else {
                                    roots.push(popped);
                                }
                            }
                        }
                    }
                    i += 2 + end + 1;
                } else {
                    break;
                }
                continue;
            }
            // Opening / self-closing tag: <name attr="val" ... />
            if let Some((node, self_closing, next_i)) = parse_open_tag(input, i) {
                i = next_i;
                if self_closing {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        roots.push(node);
                    }
                } else {
                    stack.push(node);
                }
                continue;
            }
            i += 1;
        } else {
            let start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            if let Some(top) = stack.last_mut() {
                let decoded = decode_xml_entities(&input[start..i]);
                top.text.push_str(&decoded);
            }
        }
    }

    while let Some(popped) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(popped);
        } else {
            roots.push(popped);
        }
    }

    roots
}

fn parse_open_tag(input: &str, start: usize) -> Option<(XmlNode, bool, usize)> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = start + 1;

    // Read tag name.
    let name_start = i;
    while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let name = input[name_start..i].to_string();
    let mut attrs = BTreeMap::new();
    let mut self_closing = false;

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            return None;
        }
        if bytes[i] == b'>' {
            i += 1;
            break;
        }
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'>' {
            self_closing = true;
            i += 2;
            break;
        }

        // Attribute name
        let attr_start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == attr_start {
            i += 1;
            continue;
        }
        let attr_name = input[attr_start..i].to_string();

        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let val_start = i;
                while i < len && bytes[i] != quote {
                    i += 1;
                }
                let raw_val = &input[val_start..i];
                if i < len && bytes[i] == quote {
                    i += 1;
                }
                attrs.insert(attr_name, decode_xml_entities(raw_val));
            } else {
                let val_start = i;
                while i < len
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'>'
                    && bytes[i] != b'/'
                {
                    i += 1;
                }
                attrs.insert(attr_name, decode_xml_entities(&input[val_start..i]));
            }
        } else {
            attrs.insert(attr_name, String::new());
        }
    }

    Some((
        XmlNode {
            name,
            attrs,
            text: String::new(),
            children: Vec::new(),
        },
        self_closing,
        i,
    ))
}
