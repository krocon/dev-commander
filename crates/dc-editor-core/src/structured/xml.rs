//! Structured XML engine for Dev Commander Super-Editor.
//!
//! Provides pure-Rust well-formedness validation (`XmlError`), AST tree construction (`XmlNode`),
//! pretty formatting (`format_xml`), XPath querying (`/a/b`, `//tag`, `//tag[@attr="val"]`,
//! `//tag/@attr`), and XML/HTML special-character encoding and decoding.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Exact 1-based line/column diagnostic for malformed XML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XmlError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Validation result for an XML document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XmlValidationResult {
    pub valid: bool,
    pub errors: Vec<XmlError>,
}

/// Name/value pair for an XML element attribute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XmlAttribute {
    pub name: String,
    pub value: String,
}

/// Parsed XML element node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XmlNode {
    pub tag: String,
    pub attributes: Vec<XmlAttribute>,
    pub text: String,
    pub children: Vec<XmlNode>,
    pub line: usize,
    pub end_line: usize,
}

/// Single match produced by `query_xpath`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XPathMatch {
    pub path: String,
    pub node_kind: String,
    pub name: String,
    pub value: String,
    pub line: usize,
}

/// Encodes XML/HTML special characters (`&`, `<`, `>`, `"`, `'`) into named entities.
pub fn encode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// Decodes named XML/HTML entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&nbsp;`)
/// and numeric character references (`&#NN;`, `&#xHH;`).
pub fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(rel_semi) = input[i..].find(';')
        {
            let entity = &input[i + 1..i + rel_semi];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push_str(&decoded);
                i += rel_semi + 1;
                continue;
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some("\u{00A0}".to_string()),
        _ => {
            if let Some(hex) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                let code = u32::from_str_radix(hex, 16).ok()?;
                char::from_u32(code).map(|c| c.to_string())
            } else if let Some(dec) = entity.strip_prefix('#') {
                let code = dec.parse::<u32>().ok()?;
                char::from_u32(code).map(|c| c.to_string())
            } else {
                None
            }
        }
    }
}

struct XmlCursor<'a> {
    src: &'a str,
    pos: usize,
    line: usize,
    col: usize,
}

impl<'a> XmlCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.rest().starts_with(pat)
    }

    fn advance_char(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn advance_bytes(&mut self, count: usize) {
        let target = (self.pos + count).min(self.src.len());
        while self.pos < target {
            if self.advance_char().is_none() {
                break;
            }
        }
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.advance_char();
            } else {
                break;
            }
        }
    }

    fn error(&self, message: impl Into<String>) -> XmlError {
        XmlError {
            line: self.line,
            column: self.col,
            message: message.into(),
        }
    }
}

fn is_xml_name_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == ':'
}

fn is_xml_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.' || ch == ':'
}

fn read_xml_name(cursor: &mut XmlCursor<'_>) -> Result<String, XmlError> {
    let Some(first) = cursor.peek() else {
        return Err(cursor.error("Unexpected end of input while reading XML name"));
    };
    if !is_xml_name_start(first) {
        return Err(cursor.error(format!("Invalid XML name start character '{first}'")));
    }
    let mut name = String::new();
    while let Some(ch) = cursor.peek() {
        if is_xml_name_char(ch) {
            name.push(ch);
            cursor.advance_char();
        } else {
            break;
        }
    }
    Ok(name)
}

struct ParsedDocument {
    declaration: Option<String>,
    root: XmlNode,
}

fn parse_xml_document(input: &str) -> Result<ParsedDocument, XmlError> {
    let mut cursor = XmlCursor::new(input);
    let mut declaration: Option<String> = None;
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;

    while !cursor.is_eof() {
        if cursor.starts_with("<!--") {
            let start_line = cursor.line;
            let start_col = cursor.col;
            cursor.advance_bytes(4);
            if let Some(end_rel) = cursor.rest().find("-->") {
                cursor.advance_bytes(end_rel + 3);
            } else {
                return Err(XmlError {
                    line: start_line,
                    column: start_col,
                    message: "Unterminated XML comment".to_string(),
                });
            }
            continue;
        }

        if cursor.starts_with("<![CDATA[") {
            let start_line = cursor.line;
            let start_col = cursor.col;
            cursor.advance_bytes(9);
            if let Some(end_rel) = cursor.rest().find("]]>") {
                let cdata = cursor.rest()[..end_rel].to_string();
                cursor.advance_bytes(end_rel + 3);
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&cdata);
                } else if !cdata.trim().is_empty() {
                    return Err(XmlError {
                        line: start_line,
                        column: start_col,
                        message: "CDATA section outside root element".to_string(),
                    });
                }
            } else {
                return Err(XmlError {
                    line: start_line,
                    column: start_col,
                    message: "Unterminated CDATA section".to_string(),
                });
            }
            continue;
        }

        if cursor.starts_with("<?") {
            let start_line = cursor.line;
            let start_col = cursor.col;
            if let Some(end_rel) = cursor.rest().find("?>") {
                let pi = cursor.rest()[..end_rel + 2].to_string();
                if pi.starts_with("<?xml") && declaration.is_none() {
                    declaration = Some(pi);
                }
                cursor.advance_bytes(end_rel + 2);
            } else {
                return Err(XmlError {
                    line: start_line,
                    column: start_col,
                    message: "Unterminated processing instruction".to_string(),
                });
            }
            continue;
        }

        if cursor.starts_with("<!") {
            let start_line = cursor.line;
            let start_col = cursor.col;
            if let Some(end_rel) = cursor.rest().find('>') {
                cursor.advance_bytes(end_rel + 1);
            } else {
                return Err(XmlError {
                    line: start_line,
                    column: start_col,
                    message: "Unterminated XML declaration/DOCTYPE".to_string(),
                });
            }
            continue;
        }

        if cursor.starts_with("</") {
            let close_line = cursor.line;
            let close_col = cursor.col;
            cursor.advance_bytes(2);
            let close_name = read_xml_name(&mut cursor)?;
            cursor.skip_ws();
            if cursor.peek() != Some('>') {
                return Err(cursor.error(format!("Expected '>' to close </{close_name}>")));
            }
            cursor.advance_char();

            let Some(mut popped) = stack.pop() else {
                return Err(XmlError {
                    line: close_line,
                    column: close_col,
                    message: format!("Unexpected closing tag </{close_name}>"),
                });
            };
            if popped.tag != close_name {
                return Err(XmlError {
                    line: close_line,
                    column: close_col,
                    message: format!(
                        "Mismatched closing tag: expected </{}>, found </{close_name}>",
                        popped.tag
                    ),
                });
            }
            popped.end_line = close_line;
            popped.text = popped.text.trim().to_string();

            if let Some(parent) = stack.last_mut() {
                parent.children.push(popped);
            } else {
                if root.is_some() {
                    return Err(XmlError {
                        line: close_line,
                        column: close_col,
                        message: "Multiple root elements are not allowed in XML".to_string(),
                    });
                }
                root = Some(popped);
            }
            continue;
        }

        if cursor.starts_with("<") {
            let open_line = cursor.line;
            let open_col = cursor.col;
            if stack.is_empty() && root.is_some() {
                return Err(XmlError {
                    line: open_line,
                    column: open_col,
                    message: "Multiple root elements are not allowed in XML".to_string(),
                });
            }
            cursor.advance_char(); // '<'
            let tag = read_xml_name(&mut cursor)?;
            let mut attributes = Vec::new();
            let mut attr_names = HashSet::new();
            let mut self_closing = false;

            loop {
                cursor.skip_ws();
                if cursor.starts_with("/>") {
                    cursor.advance_bytes(2);
                    self_closing = true;
                    break;
                }
                if cursor.peek() == Some('>') {
                    cursor.advance_char();
                    break;
                }
                if cursor.is_eof() {
                    return Err(XmlError {
                        line: open_line,
                        column: open_col,
                        message: format!("Unclosed start tag <{tag}>"),
                    });
                }

                let attr_name = read_xml_name(&mut cursor)?;
                if !attr_names.insert(attr_name.clone()) {
                    return Err(
                        cursor.error(format!("Duplicate attribute '{attr_name}' on <{tag}>"))
                    );
                }
                cursor.skip_ws();
                if cursor.peek() != Some('=') {
                    return Err(cursor.error(format!("Expected '=' after attribute '{attr_name}'")));
                }
                cursor.advance_char();
                cursor.skip_ws();

                let Some(quote) = cursor.peek() else {
                    return Err(cursor.error(format!("Expected quote for attribute '{attr_name}'")));
                };
                if quote != '"' && quote != '\'' {
                    return Err(
                        cursor.error(format!("Attribute '{attr_name}' value must be quoted"))
                    );
                }
                cursor.advance_char();
                let val_start_line = cursor.line;
                let val_start_col = cursor.col;
                let mut raw_val = String::new();
                let mut closed_quote = false;
                while let Some(ch) = cursor.advance_char() {
                    if ch == quote {
                        closed_quote = true;
                        break;
                    }
                    if ch == '<' {
                        return Err(
                            cursor.error(format!("Unescaped '<' inside attribute '{attr_name}'"))
                        );
                    }
                    raw_val.push(ch);
                }
                if !closed_quote {
                    return Err(XmlError {
                        line: val_start_line,
                        column: val_start_col,
                        message: format!("Unterminated attribute value for '{attr_name}'"),
                    });
                }
                attributes.push(XmlAttribute {
                    name: attr_name,
                    value: decode_xml_entities(&raw_val),
                });
            }

            let node = XmlNode {
                tag,
                attributes,
                text: String::new(),
                children: Vec::new(),
                line: open_line,
                end_line: cursor.line,
            };

            if self_closing {
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else {
                    root = Some(node);
                }
            } else {
                stack.push(node);
            }
            continue;
        }

        // Text content until next '<'
        let text_line = cursor.line;
        let text_col = cursor.col;
        let mut raw_text = String::new();
        while let Some(ch) = cursor.peek() {
            if ch == '<' {
                break;
            }
            raw_text.push(ch);
            cursor.advance_char();
        }
        let decoded = decode_xml_entities(&raw_text);
        if let Some(top) = stack.last_mut() {
            top.text.push_str(&decoded);
        } else if !decoded.trim().is_empty() {
            return Err(XmlError {
                line: text_line,
                column: text_col,
                message: "Unexpected character data outside root element".to_string(),
            });
        }
    }

    if let Some(unclosed) = stack.pop() {
        return Err(XmlError {
            line: unclosed.line,
            column: 1,
            message: format!("Unclosed element <{}>", unclosed.tag),
        });
    }

    let Some(root_node) = root else {
        return Err(XmlError {
            line: 1,
            column: 1,
            message: "XML document has no root element".to_string(),
        });
    };

    Ok(ParsedDocument {
        declaration,
        root: root_node,
    })
}

/// Validates XML well-formedness and returns exact 1-based line/column diagnostics.
pub fn validate_xml(input: &str) -> XmlValidationResult {
    match parse_xml_document(input) {
        Ok(_) => XmlValidationResult {
            valid: true,
            errors: Vec::new(),
        },
        Err(err) => XmlValidationResult {
            valid: false,
            errors: vec![err],
        },
    }
}

/// Parses a well-formed XML document into its root `XmlNode` tree.
pub fn parse_xml_tree(input: &str) -> Result<XmlNode, XmlError> {
    parse_xml_document(input).map(|doc| doc.root)
}

fn format_xml_node(node: &XmlNode, depth: usize, indent_unit: &str, out: &mut String) {
    let indent = indent_unit.repeat(depth);
    out.push_str(&indent);
    out.push('<');
    out.push_str(&node.tag);
    for attr in &node.attributes {
        out.push(' ');
        out.push_str(&attr.name);
        out.push_str("=\"");
        out.push_str(&encode_xml_entities(&attr.value));
        out.push('"');
    }

    if node.children.is_empty() && node.text.is_empty() {
        out.push_str(" />\n");
        return;
    }

    out.push('>');

    if node.children.is_empty() {
        out.push_str(&encode_xml_entities(&node.text));
        out.push_str("</");
        out.push_str(&node.tag);
        out.push_str(">\n");
        return;
    }

    out.push('\n');
    if !node.text.is_empty() {
        out.push_str(&indent_unit.repeat(depth + 1));
        out.push_str(&encode_xml_entities(&node.text));
        out.push('\n');
    }
    for child in &node.children {
        format_xml_node(child, depth + 1, indent_unit, out);
    }
    out.push_str(&indent);
    out.push_str("</");
    out.push_str(&node.tag);
    out.push_str(">\n");
}

/// Pretty-formats a well-formed XML document with `indent_spaces` indentation.
pub fn format_xml(input: &str, indent_spaces: usize) -> Result<String, XmlError> {
    let doc = parse_xml_document(input)?;
    let spaces = indent_spaces.clamp(1, 8);
    let indent_unit = " ".repeat(spaces);
    let mut out = String::new();
    if let Some(decl) = doc.declaration {
        out.push_str(&decl);
        out.push('\n');
    }
    format_xml_node(&doc.root, 0, &indent_unit, &mut out);
    Ok(out.trim_end_matches('\n').to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum XPathAxis {
    Child,
    Descendant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum XPathPredicate {
    AttrEquals(String, String),
    AttrExists(String),
    Position(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct XPathStep {
    axis: XPathAxis,
    target: XPathTarget,
    predicate: Option<XPathPredicate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum XPathTarget {
    Tag(String),
    Wildcard,
    Attribute(String),
    Text,
}

fn parse_xpath(expr: &str) -> Result<Vec<XPathStep>, String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("XPath expression cannot be empty".to_string());
    }

    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0usize;
    let mut steps = Vec::new();

    while i < chars.len() {
        let axis = if i + 1 < chars.len() && chars[i] == '/' && chars[i + 1] == '/' {
            i += 2;
            XPathAxis::Descendant
        } else if chars[i] == '/' {
            i += 1;
            XPathAxis::Child
        } else if i == 0 {
            XPathAxis::Child
        } else {
            return Err(format!("Unexpected XPath token at index {i}"));
        };

        let start = i;
        let mut in_bracket = false;
        let mut quote: Option<char> = None;
        while i < chars.len() {
            let ch = chars[i];
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
            } else {
                if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                } else if ch == '[' {
                    in_bracket = true;
                } else if ch == ']' {
                    in_bracket = false;
                } else if ch == '/' && !in_bracket {
                    break;
                }
            }
            i += 1;
        }

        let raw_step: String = chars[start..i].iter().collect();
        let raw_step = raw_step.trim();
        if raw_step.is_empty() {
            return Err("Empty step in XPath expression".to_string());
        }

        let (head, pred_raw) = if let Some(b_start) = raw_step.find('[') {
            if !raw_step.ends_with(']') {
                return Err(format!("Unterminated predicate in XPath step '{raw_step}'"));
            }
            (
                raw_step[..b_start].trim(),
                Some(raw_step[b_start + 1..raw_step.len() - 1].trim()),
            )
        } else {
            (raw_step, None)
        };

        let target = if head == "*" {
            XPathTarget::Wildcard
        } else if head == "text()" {
            XPathTarget::Text
        } else if let Some(attr) = head.strip_prefix('@') {
            if attr.is_empty() {
                return Err("Empty attribute selector '@' in XPath".to_string());
            }
            XPathTarget::Attribute(attr.to_string())
        } else {
            XPathTarget::Tag(head.to_string())
        };

        let predicate = if let Some(pred) = pred_raw {
            if let Some(attr_expr) = pred.strip_prefix('@') {
                if let Some((attr_name, raw_val)) = attr_expr.split_once('=') {
                    let val = raw_val.trim();
                    let unquoted = if (val.starts_with('"') && val.ends_with('"'))
                        || (val.starts_with('\'') && val.ends_with('\''))
                    {
                        if val.len() >= 2 {
                            &val[1..val.len() - 1]
                        } else {
                            ""
                        }
                    } else {
                        val
                    };
                    Some(XPathPredicate::AttrEquals(
                        attr_name.trim().to_string(),
                        unquoted.to_string(),
                    ))
                } else {
                    Some(XPathPredicate::AttrExists(attr_expr.trim().to_string()))
                }
            } else {
                let pos = pred
                    .parse::<usize>()
                    .map_err(|_| format!("Unsupported XPath predicate '[{pred}]'"))?;
                if pos == 0 {
                    return Err("XPath positional predicates are 1-based".to_string());
                }
                Some(XPathPredicate::Position(pos))
            }
        } else {
            None
        };

        steps.push(XPathStep {
            axis,
            target,
            predicate,
        });
    }

    Ok(steps)
}

fn collect_descendants<'a>(node: &'a XmlNode, path: &str, out: &mut Vec<(String, &'a XmlNode)>) {
    out.push((path.to_string(), node));
    for child in &node.children {
        let child_path = format!("{path}/{}", child.tag);
        collect_descendants(child, &child_path, out);
    }
}

fn matches_tag(node: &XmlNode, target: &XPathTarget) -> bool {
    match target {
        XPathTarget::Tag(name) => node.tag == *name,
        XPathTarget::Wildcard => true,
        XPathTarget::Attribute(_) | XPathTarget::Text => false,
    }
}

fn apply_predicate<'a>(
    candidates: Vec<(String, &'a XmlNode)>,
    predicate: Option<&XPathPredicate>,
) -> Vec<(String, &'a XmlNode)> {
    let Some(pred) = predicate else {
        return candidates;
    };
    match pred {
        XPathPredicate::AttrEquals(name, expected) => candidates
            .into_iter()
            .filter(|(_, node)| {
                node.attributes
                    .iter()
                    .any(|a| a.name == *name && a.value == *expected)
            })
            .collect(),
        XPathPredicate::AttrExists(name) => candidates
            .into_iter()
            .filter(|(_, node)| node.attributes.iter().any(|a| a.name == *name))
            .collect(),
        XPathPredicate::Position(pos) => candidates
            .into_iter()
            .nth(pos.saturating_sub(1))
            .into_iter()
            .collect(),
    }
}

/// Evaluates an XPath query (`/a/b`, `//tag`, `//tag[@attr="val"]`, `//tag/@attr`, `//tag[1]`,
/// `//tag/text()`) against an XML document.
pub fn query_xpath(input: &str, expr: &str) -> Result<Vec<XPathMatch>, String> {
    let root = parse_xml_tree(input).map_err(|err| {
        format!(
            "XML parse error at {}:{}: {}",
            err.line, err.column, err.message
        )
    })?;
    let steps = parse_xpath(expr)?;
    if steps.is_empty() {
        return Ok(Vec::new());
    }

    let root_path = format!("/{}", root.tag);
    let mut current_elements: Vec<(String, &XmlNode)> = Vec::new();
    let mut results: Vec<XPathMatch> = Vec::new();

    for (step_idx, step) in steps.iter().enumerate() {
        let is_last = step_idx + 1 == steps.len();

        match &step.target {
            XPathTarget::Attribute(attr_name) => {
                let pool: Vec<(String, &XmlNode)> = if step_idx == 0 {
                    if step.axis == XPathAxis::Descendant {
                        let mut all = Vec::new();
                        collect_descendants(&root, &root_path, &mut all);
                        all
                    } else {
                        vec![(root_path.clone(), &root)]
                    }
                } else if step.axis == XPathAxis::Descendant {
                    let mut all = Vec::new();
                    for (p, n) in &current_elements {
                        collect_descendants(n, p, &mut all);
                    }
                    all
                } else {
                    current_elements.clone()
                };

                for (path, node) in pool {
                    for attr in &node.attributes {
                        if attr.name == *attr_name || attr_name == "*" {
                            results.push(XPathMatch {
                                path: format!("{path}/@{}", attr.name),
                                node_kind: "attribute".to_string(),
                                name: attr.name.clone(),
                                value: attr.value.clone(),
                                line: node.line,
                            });
                        }
                    }
                }
                return Ok(results);
            }
            XPathTarget::Text => {
                for (path, node) in &current_elements {
                    if !node.text.is_empty() {
                        results.push(XPathMatch {
                            path: format!("{path}/text()"),
                            node_kind: "text".to_string(),
                            name: node.tag.clone(),
                            value: node.text.clone(),
                            line: node.line,
                        });
                    }
                }
                return Ok(results);
            }
            XPathTarget::Tag(_) | XPathTarget::Wildcard => {
                let candidates: Vec<(String, &XmlNode)> = if step_idx == 0 {
                    match step.axis {
                        XPathAxis::Child => {
                            if matches_tag(&root, &step.target) {
                                vec![(root_path.clone(), &root)]
                            } else {
                                Vec::new()
                            }
                        }
                        XPathAxis::Descendant => {
                            let mut all = Vec::new();
                            collect_descendants(&root, &root_path, &mut all);
                            all.into_iter()
                                .filter(|(_, n)| matches_tag(n, &step.target))
                                .collect()
                        }
                    }
                } else {
                    let mut next = Vec::new();
                    for (parent_path, parent) in &current_elements {
                        match step.axis {
                            XPathAxis::Child => {
                                for child in &parent.children {
                                    if matches_tag(child, &step.target) {
                                        next.push((format!("{parent_path}/{}", child.tag), child));
                                    }
                                }
                            }
                            XPathAxis::Descendant => {
                                let mut desc = Vec::new();
                                for child in &parent.children {
                                    let cp = format!("{parent_path}/{}", child.tag);
                                    collect_descendants(child, &cp, &mut desc);
                                }
                                for item in desc {
                                    if matches_tag(item.1, &step.target) {
                                        next.push(item);
                                    }
                                }
                            }
                        }
                    }
                    next
                };

                current_elements = apply_predicate(candidates, step.predicate.as_ref());
                if is_last {
                    for (path, node) in &current_elements {
                        results.push(XPathMatch {
                            path: path.clone(),
                            node_kind: "element".to_string(),
                            name: node.tag.clone(),
                            value: node.text.clone(),
                            line: node.line,
                        });
                    }
                }
            }
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_well_formed_and_detects_mismatched_tags() {
        let valid = r#"<?xml version="1.0" encoding="UTF-8"?>
<catalog>
  <!-- comment -->
  <book id="1"><title>Rust &amp; Angular</title></book>
</catalog>"#;
        let ok = validate_xml(valid);
        assert!(ok.valid);
        assert!(ok.errors.is_empty());

        let broken = "<root>\n  <item>hello</wrong>\n</root>";
        let err = validate_xml(broken);
        assert!(!err.valid);
        assert_eq!(err.errors[0].line, 2);
        assert!(err.errors[0].message.contains("Mismatched closing tag"));
    }

    #[test]
    fn formats_xml_and_preserves_declaration() {
        let raw = r#"<?xml version="1.0"?><root><item id="a">One</item><empty/></root>"#;
        let formatted = format_xml(raw, 2).unwrap();
        assert!(formatted.starts_with("<?xml version=\"1.0\"?>\n<root>\n"));
        assert!(formatted.contains("  <item id=\"a\">One</item>"));
        assert!(formatted.contains("  <empty />"));
    }

    #[test]
    fn queries_xpath_paths_predicates_and_attributes() {
        let xml = r#"<workspace name="dc">
  <packages>
    <pkg id="ui" lang="ts">UI Kit</pkg>
    <pkg id="ed" lang="rust">Editor Core</pkg>
  </packages>
</workspace>"#;

        let abs = query_xpath(xml, "/workspace/packages/pkg").unwrap();
        assert_eq!(abs.len(), 2);

        let desc = query_xpath(xml, "//pkg").unwrap();
        assert_eq!(desc.len(), 2);

        let pred = query_xpath(xml, r#"//pkg[@lang="rust"]"#).unwrap();
        assert_eq!(pred.len(), 1);
        assert_eq!(pred[0].value, "Editor Core");

        let attrs = query_xpath(xml, "//pkg/@id").unwrap();
        assert_eq!(attrs.len(), 2);
        assert_eq!(attrs[0].value, "ui");
        assert_eq!(attrs[1].value, "ed");
    }

    #[test]
    fn encodes_and_decodes_xml_entities_roundtrip() {
        let raw = r#"<a href="x?a=1&b=2">Tom's & Jerry</a>"#;
        let encoded = encode_xml_entities(raw);
        assert_eq!(
            encoded,
            "&lt;a href=&quot;x?a=1&amp;b=2&quot;&gt;Tom&apos;s &amp; Jerry&lt;/a&gt;"
        );
        assert_eq!(decode_xml_entities(&encoded), raw);
        assert_eq!(decode_xml_entities("&#65;&#x42;&amp;"), "AB&");
    }
}
