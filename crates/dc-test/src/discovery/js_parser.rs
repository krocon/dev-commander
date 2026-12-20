use crate::models::{TestFramework, TestNode, TestNodeKind, TestStatus, normalize_rel_path};

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsTokenKind {
    Ident(String),
    StringLit(String),
    TemplateLit(String),
    Dot,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Other(char),
}

#[derive(Debug, Clone)]
struct JsToken {
    kind: JsTokenKind,
    line: u32,
    column: u32,
}

fn tokenize_js(source: &str) -> Vec<JsToken> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut tokens: Vec<JsToken> = Vec::new();

    while i < len {
        let b = bytes[i];

        // Whitespace
        if b == b'\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if b == b'\r' {
            i += 1;
            if i < len && bytes[i] == b'\n' {
                i += 1;
            }
            line += 1;
            col = 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            col += 1;
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            col += 2;
            while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
                col += 1;
            }
            continue;
        }

        // Block comment /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            col += 2;
            while i < len {
                if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    i += 2;
                    col += 2;
                    break;
                }
                if bytes[i] == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Regex literal /pattern/flags when `/` cannot be division
        if b == b'/' && can_start_js_regex(tokens.last()) {
            let start_line = line;
            let start_col = col;
            let mut j = i + 1;
            let mut in_class = false;
            let mut closed = false;
            while j < len && bytes[j] != b'\n' && bytes[j] != b'\r' {
                let c = bytes[j];
                if c == b'\\' && j + 1 < len {
                    j += 2;
                    continue;
                }
                if c == b'[' {
                    in_class = true;
                } else if c == b']' {
                    in_class = false;
                } else if c == b'/' && !in_class {
                    j += 1;
                    while j < len && bytes[j].is_ascii_alphabetic() {
                        j += 1;
                    }
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                col += (j - i) as u32;
                i = j;
                tokens.push(JsToken {
                    kind: JsTokenKind::Other('/'),
                    line: start_line,
                    column: start_col,
                });
                continue;
            }
        }

        // Single or double quoted string
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut value = String::new();
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    let next = bytes[i + 1];
                    match next {
                        b'n' => value.push('\n'),
                        b'r' => value.push('\r'),
                        b't' => value.push('\t'),
                        b'\\' => value.push('\\'),
                        b'\'' => value.push('\''),
                        b'"' => value.push('"'),
                        _ => {
                            if let Some(ch) = source[i + 1..].chars().next() {
                                value.push(ch);
                                let step = ch.len_utf8();
                                i += 1 + step;
                                col += 2;
                                continue;
                            }
                        }
                    }
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == quote {
                    i += 1;
                    col += 1;
                    break;
                }
                if c == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                    break;
                }
                if let Some(ch) = source[i..].chars().next() {
                    value.push(ch);
                    i += ch.len_utf8();
                    col += 1;
                } else {
                    break;
                }
            }
            tokens.push(JsToken {
                kind: JsTokenKind::StringLit(value),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Template literal `...`
        if b == b'`' {
            let start_line = line;
            let start_col = col;
            i += 1;
            col += 1;
            let mut value = String::new();
            let mut expr_depth = 0u32;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    let next = bytes[i + 1];
                    value.push(next as char);
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    expr_depth += 1;
                    value.push_str("${");
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == b'}' && expr_depth > 0 {
                    expr_depth -= 1;
                    value.push('}');
                    i += 1;
                    col += 1;
                    continue;
                }
                if c == b'`' && expr_depth == 0 {
                    i += 1;
                    col += 1;
                    break;
                }
                if c == b'\n' {
                    value.push('\n');
                    i += 1;
                    line += 1;
                    col = 1;
                    continue;
                }
                if let Some(ch) = source[i..].chars().next() {
                    value.push(ch);
                    i += ch.len_utf8();
                    col += 1;
                } else {
                    break;
                }
            }
            tokens.push(JsToken {
                kind: JsTokenKind::TemplateLit(value),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Identifier
        if is_js_ident_start(b) {
            let start_line = line;
            let start_col = col;
            let start = i;
            i += 1;
            col += 1;
            while i < len && is_js_ident_continue(bytes[i]) {
                i += 1;
                col += 1;
            }
            tokens.push(JsToken {
                kind: JsTokenKind::Ident(source[start..i].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Punctuation and other characters
        let start_line = line;
        let start_col = col;
        let Some(ch) = source[i..].chars().next() else {
            break;
        };
        let kind = match ch {
            '.' => JsTokenKind::Dot,
            '(' => JsTokenKind::LParen,
            ')' => JsTokenKind::RParen,
            '{' => JsTokenKind::LBrace,
            '}' => JsTokenKind::RBrace,
            '[' => JsTokenKind::LBracket,
            ']' => JsTokenKind::RBracket,
            ',' => JsTokenKind::Comma,
            other => JsTokenKind::Other(other),
        };
        tokens.push(JsToken {
            kind,
            line: start_line,
            column: start_col,
        });
        i += ch.len_utf8();
        col += 1;
    }

    tokens
}

fn is_js_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_js_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn can_start_js_regex(prev: Option<&JsToken>) -> bool {
    match prev.map(|t| &t.kind) {
        None => true,
        Some(
            JsTokenKind::LParen | JsTokenKind::LBrace | JsTokenKind::LBracket | JsTokenKind::Comma,
        ) => true,
        Some(JsTokenKind::Other(c)) => matches!(
            c,
            '=' | ':' | ';' | '!' | '?' | '&' | '|' | '+' | '-' | '*' | '%' | '^' | '~' | '<' | '>'
        ),
        Some(JsTokenKind::Ident(word)) => matches!(
            word.as_str(),
            "return" | "throw" | "case" | "in" | "of" | "typeof" | "void" | "delete" | "await"
        ),
        _ => false,
    }
}

struct ActiveSuite {
    node: TestNode,
    end_token_idx: usize,
}

/// Statically parses a TypeScript or JavaScript test file into a hierarchical `TestNode` tree.
///
/// Recognizes `describe`, `it`, `test`, `test.describe` (Playwright), `suite`, `context`,
/// `fdescribe`/`xdescribe`/`fit`/`xit`, `.only`, `.skip`, `.todo`, `.concurrent`, `.sequential`,
/// `.fails`, `.fixme`, `.each(...)`, `` .each`...` ``, and `.for(...)` with exact 1-based lines.
pub fn parse_ts_js_tests(source: &str, file_path: &str, framework: TestFramework) -> Vec<TestNode> {
    let normalized_file = normalize_rel_path(file_path);
    let tokens = tokenize_js(source);
    let mut roots: Vec<TestNode> = Vec::new();
    let mut suite_stack: Vec<ActiveSuite> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        flush_closed_suites(&mut suite_stack, &mut roots, i);

        let JsTokenKind::Ident(ref root_name) = tokens[i].kind else {
            i += 1;
            continue;
        };

        let Some(base_is_suite) = classify_js_root(root_name) else {
            i += 1;
            continue;
        };

        // Ignore property access (`regex.test(...)`) or declarations (`function test(...)`).
        if i > 0 {
            match &tokens[i - 1].kind {
                JsTokenKind::Dot => {
                    i += 1;
                    continue;
                }
                JsTokenKind::Ident(prev)
                    if matches!(
                        prev.as_str(),
                        "function"
                            | "const"
                            | "let"
                            | "var"
                            | "class"
                            | "async"
                            | "import"
                            | "export"
                    ) =>
                {
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }

        let start_line = tokens[i].line;
        let start_col = tokens[i].column;
        let mut is_suite = base_is_suite;
        let mut tags: Vec<String> = Vec::new();
        let mut is_skipped = false;

        match root_name.as_str() {
            "fdescribe" | "fit" => tags.push("only".to_string()),
            "xdescribe" | "xit" => {
                tags.push("skip".to_string());
                is_skipped = true;
            }
            _ => {}
        }

        // Parse modifier chain: `.describe`, `.only`, `.skip`, `.todo`, `.each`, `.for`, ...
        let mut j = i + 1;
        let mut valid_chain = true;
        let mut saw_each = false;

        while j + 1 < tokens.len() && tokens[j].kind == JsTokenKind::Dot {
            let JsTokenKind::Ident(ref modifier) = tokens[j + 1].kind else {
                valid_chain = false;
                break;
            };
            match modifier.as_str() {
                "describe" if root_name == "test" => {
                    is_suite = true;
                }
                "only" => push_unique_tag(&mut tags, "only"),
                "skip" | "fixme" => {
                    push_unique_tag(&mut tags, modifier);
                    is_skipped = true;
                }
                "todo" => {
                    push_unique_tag(&mut tags, "todo");
                    is_skipped = true;
                }
                "concurrent" | "sequential" | "parallel" | "serial" | "fails" | "slow" => {
                    push_unique_tag(&mut tags, modifier);
                }
                "each" | "for" => {
                    push_unique_tag(&mut tags, "each");
                    saw_each = true;
                    j += 2;
                    break;
                }
                _ => {
                    valid_chain = false;
                    break;
                }
            }
            j += 2;
        }

        if !valid_chain {
            i += 1;
            continue;
        }

        // Consume `.each(...)` or `.each` template literal table before the actual test call `(...)`.
        if saw_each {
            if j < tokens.len() && tokens[j].kind == JsTokenKind::LParen {
                let Some(close_table) = find_matching_paren(&tokens, j) else {
                    i += 1;
                    continue;
                };
                j = close_table + 1;
            } else if j < tokens.len() && matches!(tokens[j].kind, JsTokenKind::TemplateLit(_)) {
                j += 1;
            } else {
                i += 1;
                continue;
            }
        }

        // Must be followed by `(` and a string/template literal title as the first argument.
        if j >= tokens.len() || tokens[j].kind != JsTokenKind::LParen {
            i += 1;
            continue;
        }
        let call_lparen = j;
        let Some(call_rparen) = find_matching_paren(&tokens, call_lparen) else {
            i += 1;
            continue;
        };

        let title = match tokens.get(call_lparen + 1).map(|t| &t.kind) {
            Some(JsTokenKind::StringLit(s)) | Some(JsTokenKind::TemplateLit(s)) => s.clone(),
            _ => {
                i += 1;
                continue;
            }
        };

        let full_name = build_js_full_name(&suite_stack, &title);
        let status = if is_skipped {
            TestStatus::Skipped
        } else {
            TestStatus::Pending
        };

        if is_suite {
            let node = TestNode {
                id: format!("suite:{normalized_file}:{full_name}"),
                label: title,
                full_name,
                kind: TestNodeKind::Suite,
                framework,
                runner_id: None,
                file_path: Some(normalized_file.clone()),
                line: Some(start_line),
                column: Some(start_col),
                status,
                duration_ms: None,
                tags,
                failure: None,
                children: Vec::new(),
            };
            suite_stack.push(ActiveSuite {
                node,
                end_token_idx: call_rparen,
            });
            // Continue scanning inside the suite callback body right after the title argument.
            i = call_lparen + 2;
        } else {
            let node = TestNode {
                id: format!("test:{normalized_file}:{full_name}"),
                label: title,
                full_name,
                kind: TestNodeKind::Test,
                framework,
                runner_id: None,
                file_path: Some(normalized_file.clone()),
                line: Some(start_line),
                column: Some(start_col),
                status,
                duration_ms: None,
                tags,
                failure: None,
                children: Vec::new(),
            };
            if let Some(parent) = suite_stack.last_mut() {
                parent.node.children.push(node);
            } else {
                roots.push(node);
            }
            // Jump past the leaf test call so helpers/strings inside the test body are skipped.
            i = call_rparen + 1;
        }
    }

    flush_closed_suites(&mut suite_stack, &mut roots, usize::MAX);
    roots
}

fn classify_js_root(name: &str) -> Option<bool> {
    match name {
        "describe" | "fdescribe" | "xdescribe" | "suite" | "context" => Some(true),
        "it" | "fit" | "xit" | "test" => Some(false),
        _ => None,
    }
}

pub(super) fn push_unique_tag(tags: &mut Vec<String>, tag: &str) {
    if !tags.iter().any(|existing| existing == tag) {
        tags.push(tag.to_string());
    }
}

fn find_matching_paren(tokens: &[JsToken], open_idx: usize) -> Option<usize> {
    if tokens.get(open_idx)?.kind != JsTokenKind::LParen {
        return None;
    }
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        match tok.kind {
            JsTokenKind::LParen => depth += 1,
            JsTokenKind::RParen => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn build_js_full_name(stack: &[ActiveSuite], title: &str) -> String {
    if stack.is_empty() {
        return title.to_string();
    }
    let mut parts: Vec<&str> = stack.iter().map(|s| s.node.label.as_str()).collect();
    parts.push(title);
    parts.join(" ")
}

fn flush_closed_suites(
    stack: &mut Vec<ActiveSuite>,
    roots: &mut Vec<TestNode>,
    current_idx: usize,
) {
    while let Some(top) = stack.last() {
        if current_idx > top.end_token_idx {
            if let Some(finished) = stack.pop() {
                if let Some(parent) = stack.last_mut() {
                    parent.node.children.push(finished.node);
                } else {
                    roots.push(finished.node);
                }
            }
        } else {
            break;
        }
    }
}
