//! Fast lexical & checkpoint syntax highlighter mapped to `--syn-*` CSS tokens.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/highlight.rs` checkpoint architecture).

use crate::document::Document;
use serde::{Deserialize, Serialize};
use std::path::Path;

const CHECKPOINT_STRIDE: usize = 64;
const MAX_UNCACHED_LOOKBACK_LINES: usize = 128;

/// Supported syntax highlighting languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LanguageId {
    #[default]
    PlainText,
    JavaScript,
    TypeScript,
    Java,
    Rust,
    Python,
    Sql,
    Json,
    Xml,
    Html,
    Css,
    Markdown,
    Dockerfile,
    Toml,
    Yaml,
    Http,
    Svelte,
}

impl LanguageId {
    pub fn from_path(path: &Path) -> Self {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower == "dockerfile" || lower.starts_with("dockerfile.") {
                return Self::Dockerfile;
            }
            if lower == "cargo.toml" || lower.ends_with(".toml") {
                return Self::Toml;
            }
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        Self::from_extension(ext)
    }

    pub fn from_extension(ext: &str) -> Self {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "ts" | "mts" | "cts" | "tsx" => Self::TypeScript,
            "java" => Self::Java,
            "rs" => Self::Rust,
            "py" | "pyi" | "pyw" => Self::Python,
            "sql" | "ddl" | "dml" => Self::Sql,
            "json" | "jsonc" => Self::Json,
            "xml" | "svg" | "xhtml" | "plist" => Self::Xml,
            "html" | "htm" => Self::Html,
            "css" | "scss" | "less" => Self::Css,
            "md" | "markdown" | "mdx" => Self::Markdown,
            "dockerfile" | "containerfile" => Self::Dockerfile,
            "toml" => Self::Toml,
            "yml" | "yaml" => Self::Yaml,
            "http" | "rest" => Self::Http,
            "svelte" => Self::Svelte,
            _ => Self::PlainText,
        }
    }

    /// Detects a language from a POSIX shebang line (e.g. `#!/usr/bin/env python3`).
    #[must_use]
    pub fn from_shebang(first_line: &str) -> Option<Self> {
        let trimmed = first_line.trim_start_matches('\u{feff}').trim();
        let rest = trimmed.strip_prefix("#!")?.trim();
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let first = *tokens.first()?;
        let bin_name = first.rsplit(['/', '\\']).next().unwrap_or(first);
        let effective = if bin_name == "env" {
            tokens
                .iter()
                .skip(1)
                .find(|tok| !tok.starts_with('-'))
                .copied()?
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
        } else {
            bin_name
        };
        let lower = effective.to_ascii_lowercase();
        if lower == "python"
            || lower == "python3"
            || lower == "python2"
            || lower.starts_with("python3.")
            || lower == "pypy"
            || lower == "pypy3"
        {
            return Some(Self::Python);
        }
        if lower == "node" || lower == "nodejs" || lower == "deno" || lower == "bun" {
            return Some(Self::JavaScript);
        }
        None
    }

    /// Detects language from file path first, falling back to shebang inspection on `first_line`.
    #[must_use]
    pub fn from_path_and_content(path: Option<&Path>, first_line: Option<&str>) -> Self {
        if let Some(p) = path {
            let from_path = Self::from_path(p);
            if from_path != Self::PlainText {
                return from_path;
            }
        }
        if let Some(line) = first_line
            && let Some(from_shebang) = Self::from_shebang(line)
        {
            return from_shebang;
        }
        Self::PlainText
    }
}

/// Semantic syntax token kinds aligned with Dev Commander's `--syn-*` CSS variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TokenKind {
    Keyword,
    String,
    Number,
    Type,
    Function,
    Property,
    Comment,
    Operator,
    Plain,
}

impl TokenKind {
    pub fn css_var(self) -> &'static str {
        match self {
            Self::Keyword => "--syn-keyword",
            Self::String => "--syn-string",
            Self::Number => "--syn-number",
            Self::Type => "--syn-type",
            Self::Function => "--syn-function",
            Self::Property => "--syn-property",
            Self::Comment => "--syn-comment",
            Self::Operator => "--syn-operator",
            Self::Plain => "--ed-text",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Keyword => "syn-keyword",
            Self::String => "syn-string",
            Self::Number => "syn-number",
            Self::Type => "syn-type",
            Self::Function => "syn-function",
            Self::Property => "syn-property",
            Self::Comment => "syn-comment",
            Self::Operator => "syn-operator",
            Self::Plain => "syn-plain",
        }
    }
}

/// Highlight span within a single line (0-based Unicode scalar columns, half-open).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightSpan {
    pub start_col: usize,
    pub end_col: usize,
    pub token_kind: TokenKind,
}

/// Multiline lexer state persisted at checkpoint lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LexState {
    #[default]
    Normal,
    BlockComment,
    HtmlComment,
    TemplateString,
    TextBlock,
    CodeFence,
    SvelteScript,
    SvelteStyle,
    PythonTripleDouble,
    PythonTripleSingle,
}

/// Checkpoint-cached syntax highlighter.
#[derive(Debug, Clone, Default)]
pub struct Highlighter {
    language: LanguageId,
    /// `checkpoints[k]` stores the `LexState` at the START of line `k * CHECKPOINT_STRIDE`.
    checkpoints: Vec<LexState>,
}

impl Highlighter {
    pub fn new(language: LanguageId) -> Self {
        Self {
            language,
            checkpoints: vec![LexState::Normal],
        }
    }

    pub fn language(&self) -> LanguageId {
        self.language
    }

    pub fn set_language(&mut self, language: LanguageId) {
        if self.language != language {
            self.language = language;
            self.checkpoints.clear();
            self.checkpoints.push(LexState::Normal);
        }
    }

    /// Invalidates all cached checkpoints at or after `line_idx`.
    pub fn invalidate_from_line(&mut self, line_idx: usize) {
        let keep = (line_idx / CHECKPOINT_STRIDE) + 1;
        if self.checkpoints.len() > keep {
            self.checkpoints.truncate(keep);
        }
        if self.checkpoints.is_empty() {
            self.checkpoints.push(LexState::Normal);
        }
    }

    /// Pre-warms checkpoints up to `up_to_line` (bounded by document line count).
    pub fn build_checkpoints(&mut self, doc: &Document, up_to_line: usize) {
        if self.language == LanguageId::PlainText {
            return;
        }
        let target_line = up_to_line.min(doc.line_count().saturating_sub(1));
        let start_cp = self.checkpoints.len().saturating_sub(1);
        let start_line = start_cp * CHECKPOINT_STRIDE;
        if start_line > target_line {
            return;
        }
        let mut state = self.checkpoints.get(start_cp).copied().unwrap_or_default();
        for line_idx in start_line..=target_line {
            if line_idx % CHECKPOINT_STRIDE == 0 {
                let cp_idx = line_idx / CHECKPOINT_STRIDE;
                if cp_idx >= self.checkpoints.len() {
                    self.checkpoints.push(state);
                } else {
                    self.checkpoints[cp_idx] = state;
                }
            }
            let text = doc.line_text(line_idx);
            state = scan_line_state(self.language, &text, state);
        }
    }

    /// Computes initial `LexState` for `first_line_idx` with O(1) bounded lookback.
    pub fn state_at_line(&self, doc: &Document, first_line_idx: usize) -> LexState {
        if self.language == LanguageId::PlainText || first_line_idx == 0 {
            return LexState::Normal;
        }
        let target_cp = first_line_idx / CHECKPOINT_STRIDE;
        let (scan_start, mut state) = if target_cp < self.checkpoints.len() {
            (target_cp * CHECKPOINT_STRIDE, self.checkpoints[target_cp])
        } else {
            let last_cp_idx = self.checkpoints.len().saturating_sub(1);
            let last_cp_line = last_cp_idx * CHECKPOINT_STRIDE;
            if first_line_idx.saturating_sub(last_cp_line) <= MAX_UNCACHED_LOOKBACK_LINES {
                (
                    last_cp_line,
                    self.checkpoints
                        .get(last_cp_idx)
                        .copied()
                        .unwrap_or_default(),
                )
            } else {
                // Bounded O(1) lookback for distant jumps inside huge files.
                (
                    first_line_idx.saturating_sub(MAX_UNCACHED_LOOKBACK_LINES),
                    LexState::Normal,
                )
            }
        };

        for line_idx in scan_start..first_line_idx {
            let text = doc.line_text(line_idx);
            state = scan_line_state(self.language, &text, state);
        }
        state
    }

    /// Highlights `line` starting in `state`, returning `(spans, next_state)` clipped to
    /// `[first_col, first_col + visible_cols)`.
    pub fn highlight_line_clipped(
        &self,
        line: &str,
        state: LexState,
        first_col: usize,
        visible_cols: usize,
    ) -> (Vec<HighlightSpan>, LexState) {
        let (raw_spans, next_state) = tokenize_line(self.language, line, state);
        let col_end = first_col.saturating_add(visible_cols);
        let mut clipped = Vec::with_capacity(raw_spans.len());
        for span in raw_spans {
            if span.end_col <= first_col || span.start_col >= col_end {
                continue;
            }
            let s = span.start_col.max(first_col) - first_col;
            let e = span.end_col.min(col_end) - first_col;
            if s < e {
                clipped.push(HighlightSpan {
                    start_col: s,
                    end_col: e,
                    token_kind: span.token_kind,
                });
            }
        }
        (clipped, next_state)
    }
}

/// Tokenizes a single line for `language` starting in `state`.
pub fn tokenize_line(
    language: LanguageId,
    line: &str,
    state: LexState,
) -> (Vec<HighlightSpan>, LexState) {
    if line.is_empty() || language == LanguageId::PlainText {
        return (Vec::new(), state);
    }

    match language {
        LanguageId::PlainText => (Vec::new(), state),
        LanguageId::Markdown => tokenize_markdown(line, state),
        LanguageId::Xml | LanguageId::Html => tokenize_markup(line, state),
        LanguageId::Svelte => tokenize_svelte(line, state),
        LanguageId::Json => (tokenize_json(line), LexState::Normal),
        LanguageId::Yaml => (tokenize_yaml(line), LexState::Normal),
        LanguageId::Toml => (tokenize_toml(line), LexState::Normal),
        LanguageId::Dockerfile => (tokenize_dockerfile(line), LexState::Normal),
        LanguageId::Http => (tokenize_http(line), LexState::Normal),
        LanguageId::Css => tokenize_css(line, state),
        LanguageId::Sql => tokenize_sql(line, state),
        LanguageId::Python => tokenize_python(line, state),
        LanguageId::JavaScript | LanguageId::TypeScript | LanguageId::Java | LanguageId::Rust => {
            tokenize_code(language, line, state)
        }
    }
}

fn scan_line_state(language: LanguageId, line: &str, state: LexState) -> LexState {
    let (_, next) = tokenize_line(language, line, state);
    next
}

fn push_span(spans: &mut Vec<HighlightSpan>, start_col: usize, end_col: usize, kind: TokenKind) {
    if start_col >= end_col || kind == TokenKind::Plain {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.token_kind == kind
        && last.end_col == start_col
    {
        last.end_col = end_col;
        return;
    }
    spans.push(HighlightSpan {
        start_col,
        end_col,
        token_kind: kind,
    });
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || ch == '$'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn tokenize_code(
    language: LanguageId,
    line: &str,
    mut state: LexState,
) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::BlockComment {
            let start = i;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if state == LexState::TemplateString {
            let start = i;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '`' {
                    i += 1;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        if state == LexState::TextBlock {
            let start = i;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if i + 2 < len && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        let ch = chars[i];

        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // Line comment `//`
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }

        // Block comment `/*`
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            state = LexState::BlockComment;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        // Template string in JS/TS
        if ch == '`' && matches!(language, LanguageId::JavaScript | LanguageId::TypeScript) {
            let start = i;
            i += 1;
            state = LexState::TemplateString;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '`' {
                    i += 1;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Java 15+ multiline text block `"""..."""`
        if language == LanguageId::Java
            && ch == '"'
            && i + 2 < len
            && chars[i + 1] == '"'
            && chars[i + 2] == '"'
        {
            let start = i;
            i += 3;
            state = LexState::TextBlock;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if i + 2 < len && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Java annotations `@Override`, `@SuppressWarnings`, etc.
        if language == LanguageId::Java && ch == '@' && i + 1 < len && is_ident_start(chars[i + 1])
        {
            let start = i;
            i += 1;
            while i < len && (is_ident_continue(chars[i]) || chars[i] == '.') {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Type);
            continue;
        }

        // Quoted strings (skip Rust lifetimes like `'a`)
        if ch == '"'
            || (ch == '\'' && (language != LanguageId::Rust || is_rust_char_literal(&chars, i)))
        {
            let quote = ch;
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }

        // Identifiers / keywords / types / functions / properties
        if is_ident_start(ch) {
            let start = i;
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            i += 1;
            while i < len && is_ident_continue(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < len && chars[look] == ' ' {
                look += 1;
            }
            let followed_by_paren = look < len && (chars[look] == '(' || chars[look] == '!');

            let kind = if is_code_keyword(language, &word) {
                TokenKind::Keyword
            } else if is_code_builtin_type(language, &word)
                || word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            {
                TokenKind::Type
            } else if followed_by_paren {
                TokenKind::Function
            } else if prev_is_dot {
                TokenKind::Property
            } else {
                TokenKind::Plain
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }

        // Operators
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '|' | '^' | '~' | '?' | ':'
        ) {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
        }
        i += 1;
    }

    (spans, state)
}

fn is_rust_char_literal(chars: &[char], idx: usize) -> bool {
    if idx + 2 < chars.len() && chars[idx + 1] != '\\' && chars[idx + 2] == '\'' {
        return true;
    }
    if idx + 3 < chars.len() && chars[idx + 1] == '\\' && chars[idx + 3] == '\'' {
        return true;
    }
    false
}

fn is_code_keyword(language: LanguageId, word: &str) -> bool {
    match language {
        LanguageId::Rust => matches!(
            word,
            "as" | "async"
                | "await"
                | "break"
                | "const"
                | "continue"
                | "crate"
                | "dyn"
                | "else"
                | "enum"
                | "extern"
                | "false"
                | "fn"
                | "for"
                | "if"
                | "impl"
                | "in"
                | "let"
                | "loop"
                | "match"
                | "mod"
                | "move"
                | "mut"
                | "pub"
                | "ref"
                | "return"
                | "self"
                | "Self"
                | "static"
                | "struct"
                | "super"
                | "trait"
                | "true"
                | "type"
                | "unsafe"
                | "use"
                | "where"
                | "while"
        ),
        LanguageId::JavaScript | LanguageId::TypeScript => matches!(
            word,
            "abstract"
                | "as"
                | "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "debugger"
                | "declare"
                | "default"
                | "delete"
                | "do"
                | "else"
                | "enum"
                | "export"
                | "extends"
                | "false"
                | "finally"
                | "for"
                | "from"
                | "function"
                | "if"
                | "implements"
                | "import"
                | "in"
                | "instanceof"
                | "interface"
                | "keyof"
                | "let"
                | "namespace"
                | "new"
                | "null"
                | "of"
                | "override"
                | "private"
                | "protected"
                | "public"
                | "readonly"
                | "return"
                | "satisfies"
                | "static"
                | "super"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "type"
                | "typeof"
                | "undefined"
                | "var"
                | "void"
                | "while"
                | "yield"
        ),
        LanguageId::Java => matches!(
            word,
            "abstract"
                | "assert"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "default"
                | "do"
                | "else"
                | "enum"
                | "extends"
                | "false"
                | "final"
                | "finally"
                | "for"
                | "goto"
                | "if"
                | "implements"
                | "import"
                | "instanceof"
                | "interface"
                | "native"
                | "new"
                | "null"
                | "package"
                | "permits"
                | "private"
                | "protected"
                | "public"
                | "record"
                | "return"
                | "sealed"
                | "static"
                | "strictfp"
                | "super"
                | "switch"
                | "synchronized"
                | "this"
                | "throw"
                | "throws"
                | "transient"
                | "true"
                | "try"
                | "var"
                | "void"
                | "volatile"
                | "when"
                | "while"
                | "yield"
        ),
        _ => false,
    }
}

fn is_code_builtin_type(language: LanguageId, word: &str) -> bool {
    match language {
        LanguageId::Java => matches!(
            word,
            "boolean"
                | "byte"
                | "short"
                | "int"
                | "long"
                | "char"
                | "float"
                | "double"
                | "String"
                | "Object"
                | "Integer"
                | "Long"
                | "Double"
                | "Boolean"
                | "Character"
                | "Byte"
                | "Short"
                | "Float"
                | "Void"
                | "List"
                | "Map"
                | "Set"
                | "Optional"
                | "Stream"
                | "Collection"
                | "Iterable"
                | "Comparable"
                | "Runnable"
                | "Throwable"
                | "Exception"
                | "RuntimeException"
        ),
        LanguageId::Rust => matches!(
            word,
            "bool"
                | "char"
                | "str"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "f32"
                | "f64"
                | "String"
                | "Vec"
                | "Option"
                | "Result"
                | "Box"
        ),
        LanguageId::TypeScript | LanguageId::JavaScript => matches!(
            word,
            "string"
                | "number"
                | "boolean"
                | "unknown"
                | "never"
                | "any"
                | "object"
                | "bigint"
                | "symbol"
                | "Promise"
                | "Array"
                | "Record"
                | "Map"
                | "Set"
        ),
        _ => false,
    }
}

fn is_python_string_prefix(chars: &[char], idx: usize) -> Option<usize> {
    let len = chars.len();
    let is_prefix_char = |c: char| matches!(c, 'f' | 'F' | 'r' | 'R' | 'b' | 'B' | 'u' | 'U');
    if idx + 1 < len && is_prefix_char(chars[idx]) && matches!(chars[idx + 1], '"' | '\'') {
        return Some(1);
    }
    if idx + 2 < len
        && is_prefix_char(chars[idx])
        && is_prefix_char(chars[idx + 1])
        && matches!(chars[idx + 2], '"' | '\'')
    {
        return Some(2);
    }
    None
}

fn is_python_keyword(word: &str) -> bool {
    matches!(
        word,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "case"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "match"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

fn is_python_builtin_type(word: &str) -> bool {
    matches!(
        word,
        "int"
            | "float"
            | "str"
            | "bool"
            | "bytes"
            | "bytearray"
            | "list"
            | "dict"
            | "set"
            | "frozenset"
            | "tuple"
            | "object"
            | "type"
            | "Any"
            | "Optional"
            | "Union"
            | "Sequence"
            | "Mapping"
            | "Iterable"
            | "Iterator"
            | "Callable"
            | "Literal"
            | "Final"
            | "ClassVar"
            | "Protocol"
            | "Self"
            | "Never"
            | "TypeVar"
            | "Generic"
            | "Exception"
            | "BaseException"
            | "ValueError"
            | "TypeError"
            | "KeyError"
            | "RuntimeError"
    )
}

fn tokenize_python(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if matches!(
            state,
            LexState::PythonTripleDouble | LexState::PythonTripleSingle
        ) {
            let quote = if state == LexState::PythonTripleDouble {
                '"'
            } else {
                '\''
            };
            let start = i;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if i + 2 < len
                    && chars[i] == quote
                    && chars[i + 1] == quote
                    && chars[i + 2] == quote
                {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // Line comment `#`
        if ch == '#' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }

        // Decorator `@name` / `@pkg.decorator`
        if ch == '@' {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Keyword);
            continue;
        }

        // Prefixed or plain strings (including triple-quoted `"""` / `'''`, f-strings, r-strings)
        let prefix_len = is_python_string_prefix(&chars, i).unwrap_or(0);
        if prefix_len > 0 || ch == '"' || ch == '\'' {
            let start = i;
            let is_raw = chars[start..start + prefix_len]
                .iter()
                .any(|c| *c == 'r' || *c == 'R');
            i += prefix_len;
            let quote = chars[i];
            let is_triple = i + 2 < len && chars[i + 1] == quote && chars[i + 2] == quote;
            if is_triple {
                i += 3;
                state = if quote == '"' {
                    LexState::PythonTripleDouble
                } else {
                    LexState::PythonTripleSingle
                };
                while i < len {
                    if !is_raw && chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if i + 2 < len
                        && chars[i] == quote
                        && chars[i + 1] == quote
                        && chars[i + 2] == quote
                    {
                        i += 3;
                        state = LexState::Normal;
                        break;
                    }
                    i += 1;
                }
                push_span(&mut spans, start, i, TokenKind::String);
                continue;
            }
            i += 1;
            while i < len {
                if !is_raw && chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }

        // Identifiers / keywords / types / functions / properties
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            i += 1;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < len && chars[look] == ' ' {
                look += 1;
            }
            let followed_by_paren = look < len && chars[look] == '(';

            let kind = if is_python_keyword(&word) {
                TokenKind::Keyword
            } else if is_python_builtin_type(&word)
                || word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            {
                TokenKind::Type
            } else if followed_by_paren {
                TokenKind::Function
            } else if prev_is_dot {
                TokenKind::Property
            } else {
                TokenKind::Plain
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }

        // Operators
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '|' | '^' | '~' | ':'
        ) {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
        }
        i += 1;
    }

    (spans, state)
}

fn tokenize_sql(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::BlockComment {
            let start = i;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        let ch = chars[i];
        if ch == '-' && i + 1 < len && chars[i + 1] == '-' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            state = LexState::BlockComment;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == quote {
                    i += 1;
                    if i < len && chars[i] == quote {
                        i += 1;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if is_ident_start(ch) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(chars[i]) {
                i += 1;
            }
            let upper: String = chars[start..i]
                .iter()
                .map(|c| c.to_ascii_uppercase())
                .collect();
            let kind = match upper.as_str() {
                "SELECT" | "FROM" | "WHERE" | "JOIN" | "LEFT" | "RIGHT" | "INNER" | "OUTER"
                | "ON" | "GROUP" | "BY" | "ORDER" | "HAVING" | "LIMIT" | "OFFSET" | "INSERT"
                | "INTO" | "VALUES" | "UPDATE" | "SET" | "DELETE" | "CREATE" | "ALTER" | "DROP"
                | "TABLE" | "VIEW" | "INDEX" | "AS" | "AND" | "OR" | "NOT" | "NULL" | "IS"
                | "IN" | "EXISTS" | "CASE" | "WHEN" | "THEN" | "ELSE" | "END" | "DISTINCT"
                | "UNION" | "ALL" | "PRIMARY" | "KEY" | "FOREIGN" | "REFERENCES" | "BEGIN"
                | "COMMIT" | "ROLLBACK" | "WITH" => TokenKind::Keyword,
                "INT" | "INTEGER" | "BIGINT" | "SMALLINT" | "VARCHAR" | "TEXT" | "CHAR"
                | "BOOLEAN" | "BOOL" | "DATE" | "TIMESTAMP" | "NUMERIC" | "DECIMAL" | "FLOAT"
                | "DOUBLE" | "UUID" | "JSON" | "JSONB" => TokenKind::Type,
                "COUNT" | "SUM" | "AVG" | "MIN" | "MAX" | "COALESCE" | "NOW" | "LOWER"
                | "UPPER" | "CONCAT" => TokenKind::Function,
                _ => TokenKind::Plain,
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }
        if matches!(ch, '=' | '<' | '>' | '!' | '+' | '-' | '*' | '/') {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
        }
        i += 1;
    }

    (spans, state)
}

fn tokenize_json(line: &str) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        let ch = chars[i];
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }
        if ch == '"' {
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let mut look = i;
            while look < len && chars[look].is_whitespace() {
                look += 1;
            }
            let kind = if look < len && chars[look] == ':' {
                TokenKind::Property
            } else {
                TokenKind::String
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }
        if ch.is_ascii_digit() || (ch == '-' && i + 1 < len && chars[i + 1].is_ascii_digit()) {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | 'e' | 'E' | '+' | '-'))
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < len && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if matches!(word.as_str(), "true" | "false" | "null") {
                push_span(&mut spans, start, i, TokenKind::Keyword);
            }
            continue;
        }
        i += 1;
    }
    spans
}

fn tokenize_markup(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::HtmlComment {
            let start = i;
            while i < len {
                if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if i + 3 < len
            && chars[i] == '<'
            && chars[i + 1] == '!'
            && chars[i + 2] == '-'
            && chars[i + 3] == '-'
        {
            let start = i;
            i += 4;
            state = LexState::HtmlComment;
            while i < len {
                if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if chars[i] == '<' {
            let open_start = i;
            i += 1;
            let is_decl = i < len && (chars[i] == '!' || chars[i] == '?');
            if i < len && (chars[i] == '/' || chars[i] == '!' || chars[i] == '?') {
                i += 1;
            }
            let tag_start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '-' | ':' | '_'))
            {
                i += 1;
            }
            let is_doctype = is_decl
                && chars[tag_start..i]
                    .iter()
                    .collect::<String>()
                    .eq_ignore_ascii_case("doctype");
            if i > tag_start {
                push_span(&mut spans, open_start, i, TokenKind::Keyword);
            } else {
                push_span(&mut spans, open_start, i, TokenKind::Operator);
                continue;
            }

            while i < len && chars[i] != '>' {
                if chars[i].is_whitespace() {
                    i += 1;
                    continue;
                }
                if chars[i] == '"' || chars[i] == '\'' {
                    let quote = chars[i];
                    let s = i;
                    i += 1;
                    while i < len && chars[i] != quote {
                        i += 1;
                    }
                    if i < len {
                        i += 1;
                    }
                    push_span(&mut spans, s, i, TokenKind::String);
                    continue;
                }
                if (chars[i] == '/' || chars[i] == '?') && i + 1 < len && chars[i + 1] == '>' {
                    push_span(&mut spans, i, i + 2, TokenKind::Keyword);
                    i += 2;
                    break;
                }
                if chars[i] == '=' || chars[i] == '/' || chars[i] == '?' {
                    push_span(&mut spans, i, i + 1, TokenKind::Operator);
                    i += 1;
                    continue;
                }
                let attr_start = i;
                while i < len
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '=' | '>' | '/' | '?')
                {
                    i += 1;
                }
                push_span(
                    &mut spans,
                    attr_start,
                    i,
                    if is_doctype {
                        TokenKind::Keyword
                    } else {
                        TokenKind::Property
                    },
                );
            }
            if i < len && chars[i] == '>' {
                push_span(&mut spans, i, i + 1, TokenKind::Keyword);
                i += 1;
            }
            continue;
        }
        i += 1;
    }

    (spans, state)
}

fn tokenize_css(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::BlockComment {
            let start = i;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        let ch = chars[i];
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            state = LexState::BlockComment;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < len && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }
        if ch == '@' {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '-') {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Keyword);
            continue;
        }
        if ch == '#' {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '-' || chars[i] == '_')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_digit() {
            let start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '%')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '-' || ch == '.' {
            let start = i;
            let is_class = ch == '.';
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '-' || chars[i] == '_')
            {
                i += 1;
            }
            let mut look = i;
            while look < len && chars[look].is_whitespace() {
                look += 1;
            }
            let kind = if is_class {
                TokenKind::Type
            } else if look < len && chars[look] == ':' {
                TokenKind::Property
            } else if look < len && chars[look] == '(' {
                TokenKind::Function
            } else {
                TokenKind::Plain
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }
        i += 1;
    }

    (spans, state)
}

fn tokenize_markdown(line: &str, state: LexState) -> (Vec<HighlightSpan>, LexState) {
    let trimmed = line.trim_start();
    let len = line.chars().count();
    let mut spans = Vec::new();

    if trimmed.starts_with("```") {
        let next = if state == LexState::CodeFence {
            LexState::Normal
        } else {
            LexState::CodeFence
        };
        push_span(&mut spans, 0, len, TokenKind::Comment);
        return (spans, next);
    }

    if state == LexState::CodeFence {
        push_span(&mut spans, 0, len, TokenKind::String);
        return (spans, state);
    }

    if trimmed.starts_with('#') {
        push_span(&mut spans, 0, len, TokenKind::Keyword);
        return (spans, state);
    }
    if trimmed.starts_with('>') {
        push_span(&mut spans, 0, len, TokenKind::Comment);
        return (spans, state);
    }

    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '`' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }
        i += 1;
    }

    (spans, state)
}

fn tokenize_dockerfile(line: &str) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut i = 0;
    while i < len && chars[i].is_whitespace() {
        i += 1;
    }
    if i >= len {
        return spans;
    }
    if chars[i] == '#' {
        push_span(&mut spans, i, len, TokenKind::Comment);
        return spans;
    }
    let start = i;
    while i < len && chars[i].is_ascii_alphabetic() {
        i += 1;
    }
    let instruction: String = chars[start..i]
        .iter()
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if matches!(
        instruction.as_str(),
        "FROM"
            | "RUN"
            | "CMD"
            | "LABEL"
            | "EXPOSE"
            | "ENV"
            | "ADD"
            | "COPY"
            | "ENTRYPOINT"
            | "VOLUME"
            | "USER"
            | "WORKDIR"
            | "ARG"
            | "ONBUILD"
            | "STOPSIGNAL"
            | "HEALTHCHECK"
            | "SHELL"
    ) {
        push_span(&mut spans, start, i, TokenKind::Keyword);
    }
    while i < len {
        if chars[i] == '"' || chars[i] == '\'' {
            let quote = chars[i];
            let s = i;
            i += 1;
            while i < len && chars[i] != quote {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_span(&mut spans, s, i, TokenKind::String);
            continue;
        }
        i += 1;
    }
    spans
}

fn tokenize_toml(line: &str) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut i = 0;
    while i < len && chars[i].is_whitespace() {
        i += 1;
    }
    if i >= len {
        return spans;
    }
    if chars[i] == '#' {
        push_span(&mut spans, i, len, TokenKind::Comment);
        return spans;
    }
    if chars[i] == '[' {
        let start = i;
        while i < len && chars[i] != '#' {
            i += 1;
        }
        push_span(&mut spans, start, i, TokenKind::Type);
        if i < len {
            push_span(&mut spans, i, len, TokenKind::Comment);
        }
        return spans;
    }

    let key_start = i;
    while i < len && chars[i] != '=' && chars[i] != '#' {
        i += 1;
    }
    if i < len && chars[i] == '=' {
        let mut key_end = i;
        while key_end > key_start && chars[key_end - 1].is_whitespace() {
            key_end -= 1;
        }
        push_span(&mut spans, key_start, key_end, TokenKind::Property);
        push_span(&mut spans, i, i + 1, TokenKind::Operator);
        i += 1;
    } else {
        i = key_start;
    }

    while i < len {
        let ch = chars[i];
        if ch == '#' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let s = i;
            i += 1;
            while i < len && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_span(&mut spans, s, i, TokenKind::String);
            continue;
        }
        if ch.is_ascii_digit() {
            let s = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '.' | '_' | '-'))
            {
                i += 1;
            }
            push_span(&mut spans, s, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let s = i;
            while i < len && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word: String = chars[s..i].iter().collect();
            if matches!(word.as_str(), "true" | "false") {
                push_span(&mut spans, s, i, TokenKind::Keyword);
            }
            continue;
        }
        i += 1;
    }
    spans
}

fn tokenize_yaml(line: &str) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut i = 0;
    while i < len && (chars[i].is_whitespace() || chars[i] == '-') {
        i += 1;
    }
    if i >= len {
        return spans;
    }
    if chars[i] == '#' {
        push_span(&mut spans, i, len, TokenKind::Comment);
        return spans;
    }
    let key_start = i;
    while i < len && chars[i] != ':' && chars[i] != '#' {
        i += 1;
    }
    if i < len && chars[i] == ':' {
        push_span(&mut spans, key_start, i, TokenKind::Property);
        push_span(&mut spans, i, i + 1, TokenKind::Operator);
        i += 1;
    } else {
        i = key_start;
    }

    while i < len {
        let ch = chars[i];
        if ch == '#' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let s = i;
            i += 1;
            while i < len && chars[i] != quote {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_span(&mut spans, s, i, TokenKind::String);
            continue;
        }
        if ch.is_ascii_digit() {
            let s = i;
            while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            push_span(&mut spans, s, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let s = i;
            while i < len && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word: String = chars[s..i].iter().collect();
            if matches!(word.as_str(), "true" | "false" | "null" | "yes" | "no") {
                push_span(&mut spans, s, i, TokenKind::Keyword);
            }
            continue;
        }
        i += 1;
    }
    spans
}

fn tokenize_http(line: &str) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len && chars[i].is_whitespace() {
        i += 1;
    }
    if i >= len {
        return spans;
    }

    // Request separator `###` with optional title
    if i + 2 < len && chars[i] == '#' && chars[i + 1] == '#' && chars[i + 2] == '#' {
        let sep_start = i;
        while i < len && chars[i] == '#' {
            i += 1;
        }
        push_span(&mut spans, sep_start, i, TokenKind::Operator);
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len {
            push_span(&mut spans, i, len, TokenKind::Comment);
        }
        return spans;
    }

    // Line comments `# ...` or `// ...`
    if chars[i] == '#' || (chars[i] == '/' && i + 1 < len && chars[i + 1] == '/') {
        push_span(&mut spans, i, len, TokenKind::Comment);
        return spans;
    }

    // File variable declaration `@name = value`
    if chars[i] == '@' {
        let var_start = i;
        i += 1;
        while i < len && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '-' | '.')) {
            i += 1;
        }
        push_span(&mut spans, var_start, i, TokenKind::Property);
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len && chars[i] == '=' {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
            i += 1;
        }
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len {
            push_http_text_with_vars(&mut spans, &chars, i, len, TokenKind::String);
        }
        return spans;
    }

    // External body or response redirect (`< ./body.json`, `>> ./resp.json`, `<> ./file`)
    if (chars[i] == '<' && (i + 1 < len && (chars[i + 1].is_whitespace() || chars[i + 1] == '>')))
        || (chars[i] == '>' && i + 1 < len && chars[i + 1] == '>')
    {
        let op_start = i;
        while i < len && matches!(chars[i], '<' | '>' | '!') {
            i += 1;
        }
        push_span(&mut spans, op_start, i, TokenKind::Operator);
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len {
            push_http_text_with_vars(&mut spans, &chars, i, len, TokenKind::String);
        }
        return spans;
    }

    // Request line: `METHOD url [HTTP/1.1]`
    if chars[i].is_ascii_alphabetic() {
        let word_start = i;
        let mut word_end = i;
        while word_end < len && chars[word_end].is_ascii_alphabetic() {
            word_end += 1;
        }
        let word: String = chars[word_start..word_end].iter().collect();
        let is_method = matches!(
            word.as_str(),
            "GET"
                | "POST"
                | "PUT"
                | "PATCH"
                | "DELETE"
                | "HEAD"
                | "OPTIONS"
                | "TRACE"
                | "CONNECT"
                | "GRAPHQL"
        ) && (word_end == len || chars[word_end].is_whitespace());

        if is_method {
            push_span(&mut spans, word_start, word_end, TokenKind::Keyword);
            let mut pos = word_end;
            while pos < len && chars[pos].is_whitespace() {
                pos += 1;
            }
            if pos < len {
                let mut url_end = len;
                while url_end > pos && chars[url_end - 1].is_whitespace() {
                    url_end -= 1;
                }
                // Check for optional trailing `HTTP/1.1` / `HTTP/2` version token.
                let mut version_start: Option<usize> = None;
                let mut scan = url_end;
                while scan > pos && !chars[scan - 1].is_whitespace() {
                    scan -= 1;
                }
                if scan > pos {
                    let tail: String = chars[scan..url_end].iter().collect();
                    if tail.starts_with("HTTP/") && tail.len() > 5 {
                        version_start = Some(scan);
                        let mut trimmed_url_end = scan;
                        while trimmed_url_end > pos && chars[trimmed_url_end - 1].is_whitespace() {
                            trimmed_url_end -= 1;
                        }
                        url_end = trimmed_url_end;
                    }
                }

                if pos < url_end {
                    push_http_text_with_vars(&mut spans, &chars, pos, url_end, TokenKind::String);
                }
                if let Some(ver_start) = version_start {
                    let mut ver_end = len;
                    while ver_end > ver_start && chars[ver_end - 1].is_whitespace() {
                        ver_end -= 1;
                    }
                    push_span(&mut spans, ver_start, ver_start + 4, TokenKind::Keyword);
                    push_span(
                        &mut spans,
                        ver_start + 4,
                        ver_start + 5,
                        TokenKind::Operator,
                    );
                    push_span(&mut spans, ver_start + 5, ver_end, TokenKind::Number);
                }
            }
            return spans;
        }

        // HTTP Header line: `Header-Name: value`
        let mut hdr_end = word_start;
        while hdr_end < len
            && (chars[hdr_end].is_ascii_alphanumeric() || matches!(chars[hdr_end], '-' | '_'))
        {
            hdr_end += 1;
        }
        if hdr_end < len && chars[hdr_end] == ':' && hdr_end > word_start {
            push_span(&mut spans, word_start, hdr_end, TokenKind::Property);
            push_span(&mut spans, hdr_end, hdr_end + 1, TokenKind::Operator);
            let mut val_start = hdr_end + 1;
            while val_start < len && chars[val_start].is_whitespace() {
                val_start += 1;
            }
            if val_start < len {
                let mut val_end = len;
                while val_end > val_start && chars[val_end - 1].is_whitespace() {
                    val_end -= 1;
                }
                push_http_text_with_vars(&mut spans, &chars, val_start, val_end, TokenKind::String);
            }
            return spans;
        }
    }

    // Body lines (JSON, GraphQL, or raw text with `{{vars}}`)
    while i < len {
        let ch = chars[i];
        if ch == '{'
            && i + 1 < len
            && chars[i + 1] == '{'
            && let Some(close_end) = find_http_var_end(&chars, i, len)
        {
            push_span(&mut spans, i, close_end, TokenKind::Type);
            i = close_end;
            continue;
        }
        if ch == '"' {
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let mut look = i;
            while look < len && chars[look].is_whitespace() {
                look += 1;
            }
            if look < len && chars[look] == ':' {
                push_span(&mut spans, start, i, TokenKind::Property);
            } else {
                push_http_text_with_vars(&mut spans, &chars, start, i, TokenKind::String);
            }
            continue;
        }
        if ch.is_ascii_digit() || (ch == '-' && i + 1 < len && chars[i + 1].is_ascii_digit()) {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | 'e' | 'E' | '+' | '-'))
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if matches!(
                word.as_str(),
                "true"
                    | "false"
                    | "null"
                    | "query"
                    | "mutation"
                    | "subscription"
                    | "fragment"
                    | "on"
            ) {
                push_span(&mut spans, start, i, TokenKind::Keyword);
            }
            continue;
        }
        i += 1;
    }

    spans
}

fn find_http_var_end(chars: &[char], start: usize, limit: usize) -> Option<usize> {
    if start + 3 >= limit || chars[start] != '{' || chars[start + 1] != '{' {
        return None;
    }
    let mut j = start + 2;
    while j + 1 < limit {
        if chars[j] == '}' && chars[j + 1] == '}' {
            return Some(j + 2);
        }
        j += 1;
    }
    None
}

fn push_http_text_with_vars(
    spans: &mut Vec<HighlightSpan>,
    chars: &[char],
    start: usize,
    end: usize,
    base_kind: TokenKind,
) {
    let mut seg_start = start;
    let mut i = start;
    while i < end {
        if chars[i] == '{'
            && i + 1 < end
            && chars[i + 1] == '{'
            && let Some(var_end) = find_http_var_end(chars, i, end)
        {
            if seg_start < i {
                push_span(spans, seg_start, i, base_kind);
            }
            push_span(spans, i, var_end, TokenKind::Type);
            i = var_end;
            seg_start = i;
            continue;
        }
        i += 1;
    }
    if seg_start < end {
        push_span(spans, seg_start, end, base_kind);
    }
}

fn find_ascii_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    let lower = haystack.to_ascii_lowercase();
    lower.find(needle_lower)
}

fn append_shifted_spans(
    target: &mut Vec<HighlightSpan>,
    spans: Vec<HighlightSpan>,
    col_offset: usize,
) {
    for span in spans {
        push_span(
            target,
            span.start_col + col_offset,
            span.end_col + col_offset,
            span.token_kind,
        );
    }
}

fn tokenize_svelte(line: &str, mut state: LexState) -> (Vec<HighlightSpan>, LexState) {
    if state == LexState::SvelteScript {
        if let Some(close_byte) = find_ascii_ci(line, "</script>") {
            let before = &line[..close_byte];
            let after = &line[close_byte..];
            let (mut spans, _) = tokenize_code(LanguageId::TypeScript, before, LexState::Normal);
            let col_offset = before.chars().count();
            let (tail_spans, next_state) = tokenize_svelte(after, LexState::Normal);
            append_shifted_spans(&mut spans, tail_spans, col_offset);
            return (spans, next_state);
        }
        let (spans, _) = tokenize_code(LanguageId::TypeScript, line, LexState::Normal);
        return (spans, LexState::SvelteScript);
    }

    if state == LexState::SvelteStyle {
        if let Some(close_byte) = find_ascii_ci(line, "</style>") {
            let before = &line[..close_byte];
            let after = &line[close_byte..];
            let (mut spans, _) = tokenize_css(before, LexState::Normal);
            let col_offset = before.chars().count();
            let (tail_spans, next_state) = tokenize_svelte(after, LexState::Normal);
            append_shifted_spans(&mut spans, tail_spans, col_offset);
            return (spans, next_state);
        }
        let (spans, _) = tokenize_css(line, LexState::Normal);
        return (spans, LexState::SvelteStyle);
    }

    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0_usize;

    while i < len {
        if state == LexState::HtmlComment {
            let start = i;
            while i < len {
                if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if i + 3 < len
            && chars[i] == '<'
            && chars[i + 1] == '!'
            && chars[i + 2] == '-'
            && chars[i + 3] == '-'
        {
            let start = i;
            i += 4;
            state = LexState::HtmlComment;
            while i < len {
                if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        // Svelte template block or expression: `{#if ...}`, `{#each ...}`, `{:else}`, `{/if}`, `{@html ...}`, `{expr}`
        if chars[i] == '{' {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
            i += 1;

            let expr_start = i;
            let mut depth = 1_usize;
            let mut quote: Option<char> = None;
            while i < len && depth > 0 {
                let c = chars[i];
                if let Some(q) = quote {
                    if c == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if c == q {
                        quote = None;
                    }
                    i += 1;
                    continue;
                }
                if matches!(c, '"' | '\'' | '`') {
                    quote = Some(c);
                    i += 1;
                    continue;
                }
                if c == '{' {
                    depth += 1;
                } else if c == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let expr_end = i;

            let mut inner_pos = expr_start;
            while inner_pos < expr_end && chars[inner_pos].is_whitespace() {
                inner_pos += 1;
            }
            if inner_pos < expr_end && matches!(chars[inner_pos], '#' | ':' | '/' | '@') {
                let kw_start = inner_pos;
                inner_pos += 1;
                while inner_pos < expr_end && chars[inner_pos].is_ascii_alphabetic() {
                    inner_pos += 1;
                }
                push_span(&mut spans, kw_start, inner_pos, TokenKind::Keyword);
            }
            if inner_pos < expr_end {
                let inner_str: String = chars[inner_pos..expr_end].iter().collect();
                let (inner_spans, _) =
                    tokenize_code(LanguageId::TypeScript, &inner_str, LexState::Normal);
                append_shifted_spans(&mut spans, inner_spans, inner_pos);
            }

            if i < len && chars[i] == '}' {
                push_span(&mut spans, i, i + 1, TokenKind::Operator);
                i += 1;
            }
            continue;
        }

        // Markup tags including `<script>` and `<style>` transitions
        if chars[i] == '<' {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
            i += 1;
            let mut is_closing = false;
            if i < len && (chars[i] == '/' || chars[i] == '!' || chars[i] == '?') {
                is_closing = chars[i] == '/';
                push_span(&mut spans, i, i + 1, TokenKind::Operator);
                i += 1;
            }
            let tag_start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '-' | ':' | '_'))
            {
                i += 1;
            }
            let tag_name: String = chars[tag_start..i].iter().collect();
            let tag_kind = if tag_name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase())
            {
                TokenKind::Type
            } else {
                TokenKind::Keyword
            };
            push_span(&mut spans, tag_start, i, tag_kind);

            let mut self_closing = false;
            while i < len && chars[i] != '>' {
                if chars[i].is_whitespace() {
                    i += 1;
                    continue;
                }
                if chars[i] == '"' || chars[i] == '\'' {
                    let quote = chars[i];
                    let s = i;
                    i += 1;
                    while i < len && chars[i] != quote {
                        i += 1;
                    }
                    if i < len {
                        i += 1;
                    }
                    push_span(&mut spans, s, i, TokenKind::String);
                    continue;
                }
                if chars[i] == '{' {
                    push_span(&mut spans, i, i + 1, TokenKind::Operator);
                    i += 1;
                    let es = i;
                    let mut depth = 1_usize;
                    while i < len && depth > 0 {
                        if chars[i] == '{' {
                            depth += 1;
                        } else if chars[i] == '}' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        i += 1;
                    }
                    let expr: String = chars[es..i].iter().collect();
                    let (expr_spans, _) =
                        tokenize_code(LanguageId::TypeScript, &expr, LexState::Normal);
                    append_shifted_spans(&mut spans, expr_spans, es);
                    if i < len && chars[i] == '}' {
                        push_span(&mut spans, i, i + 1, TokenKind::Operator);
                        i += 1;
                    }
                    continue;
                }
                if chars[i] == '=' || chars[i] == '/' || chars[i] == '?' {
                    if chars[i] == '/' && i + 1 < len && chars[i + 1] == '>' {
                        self_closing = true;
                    }
                    push_span(&mut spans, i, i + 1, TokenKind::Operator);
                    i += 1;
                    continue;
                }
                let attr_start = i;
                while i < len
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '=' | '>' | '/' | '?' | '{')
                {
                    i += 1;
                }
                push_span(&mut spans, attr_start, i, TokenKind::Property);
            }
            if i < len && chars[i] == '>' {
                push_span(&mut spans, i, i + 1, TokenKind::Operator);
                i += 1;
            }

            if !is_closing && !self_closing {
                let next_block_state = if tag_name.eq_ignore_ascii_case("script") {
                    Some(LexState::SvelteScript)
                } else if tag_name.eq_ignore_ascii_case("style") {
                    Some(LexState::SvelteStyle)
                } else {
                    None
                };

                if let Some(block_state) = next_block_state {
                    if i < len {
                        let tail: String = chars[i..].iter().collect();
                        let (tail_spans, final_state) = tokenize_svelte(&tail, block_state);
                        append_shifted_spans(&mut spans, tail_spans, i);
                        return (spans, final_state);
                    }
                    return (spans, block_state);
                }
            }
            continue;
        }

        i += 1;
    }

    (spans, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_typescript_and_rust_tokens_mapped_to_syn_vars() {
        let (ts_spans, _) = tokenize_line(
            LanguageId::TypeScript,
            "export const count: number = compute(42); // ok",
            LexState::Normal,
        );
        assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));
        assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Type));
        assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Function));
        assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Number));
        assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Comment));
        assert_eq!(TokenKind::Keyword.css_var(), "--syn-keyword");
        assert_eq!(TokenKind::Comment.css_class(), "syn-comment");

        let (rs_spans, _) = tokenize_line(
            LanguageId::Rust,
            "pub fn greet<'a>(name: &'a str) -> String { \"hi\".into() }",
            LexState::Normal,
        );
        assert!(rs_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));
        assert!(rs_spans.iter().any(|s| s.token_kind == TokenKind::String));
    }

    #[test]
    fn tracks_multiline_block_comments_across_checkpoints() {
        let mut lines = Vec::new();
        lines.push("/* start comment".to_owned());
        for idx in 0..70 {
            lines.push(format!("inside comment line {idx}"));
        }
        lines.push("end comment */".to_owned());
        lines.push("const x = 1;".to_owned());
        let doc = Document::from_text(&lines.join("\n"));

        let mut hl = Highlighter::new(LanguageId::TypeScript);
        hl.build_checkpoints(&doc, 72);

        let mid_state = hl.state_at_line(&doc, 65);
        assert_eq!(mid_state, LexState::BlockComment);

        let end_state = hl.state_at_line(&doc, 72);
        assert_eq!(end_state, LexState::Normal);
    }

    #[test]
    fn supports_all_twelve_languages() {
        let samples = [
            (LanguageId::JavaScript, "const s = `hi`;"),
            (LanguageId::TypeScript, "interface Foo { bar: string }"),
            (LanguageId::Rust, "let x: usize = 10;"),
            (LanguageId::Sql, "SELECT COUNT(*) FROM users WHERE id = 1;"),
            (LanguageId::Json, "{\"name\": \"dev\", \"active\": true}"),
            (LanguageId::Xml, "<root id=\"1\">text</root>"),
            (LanguageId::Html, "<div class=\"card\">hello</div>"),
            (LanguageId::Css, ".btn { color: #2563eb; }"),
            (LanguageId::Markdown, "# Heading"),
            (LanguageId::Dockerfile, "FROM rust:1.88"),
            (LanguageId::Toml, "version = \"0.1.0\""),
            (LanguageId::Yaml, "enabled: true"),
            (
                LanguageId::Http,
                "GET https://api.example.com/{{version}}/users HTTP/1.1",
            ),
            (LanguageId::Svelte, "{#if active}<Counter count={n} />{/if}"),
        ];
        for (lang, line) in samples {
            let (spans, _) = tokenize_line(lang, line, LexState::Normal);
            assert!(!spans.is_empty(), "expected spans for {lang:?}");
        }
    }

    #[test]
    fn highlights_http_methods_urls_vars_headers_separators_and_comments() {
        assert_eq!(LanguageId::from_extension("http"), LanguageId::Http);
        assert_eq!(LanguageId::from_extension(".rest"), LanguageId::Http);
        assert_eq!(
            LanguageId::from_path(Path::new("requests/api.http")),
            LanguageId::Http
        );

        let (req_spans, _) = tokenize_line(
            LanguageId::Http,
            "POST https://{{host}}/v1/orders HTTP/1.1",
            LexState::Normal,
        );
        assert!(
            req_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Keyword && s.start_col == 0 && s.end_col == 4)
        );
        assert!(req_spans.iter().any(|s| s.token_kind == TokenKind::String));
        assert!(req_spans.iter().any(|s| s.token_kind == TokenKind::Type));
        assert!(req_spans.iter().any(|s| s.token_kind == TokenKind::Number));

        let (gql_spans, _) = tokenize_line(
            LanguageId::Http,
            "GRAPHQL https://api.example.com/graphql",
            LexState::Normal,
        );
        assert!(
            gql_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Keyword && s.end_col == 7)
        );

        let (sep_spans, _) = tokenize_line(LanguageId::Http, "### Create user", LexState::Normal);
        assert!(
            sep_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Operator && s.end_col == 3)
        );
        assert!(sep_spans.iter().any(|s| s.token_kind == TokenKind::Comment));

        let (hdr_spans, _) = tokenize_line(
            LanguageId::Http,
            "Authorization: Bearer {{token}}",
            LexState::Normal,
        );
        assert!(
            hdr_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Property && s.end_col == 13)
        );
        assert!(
            hdr_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Operator)
        );
        assert!(hdr_spans.iter().any(|s| s.token_kind == TokenKind::String));
        assert!(hdr_spans.iter().any(|s| s.token_kind == TokenKind::Type));

        let (cmt_spans, _) = tokenize_line(LanguageId::Http, "# @name login", LexState::Normal);
        assert_eq!(cmt_spans.len(), 1);
        assert_eq!(cmt_spans[0].token_kind, TokenKind::Comment);

        let (var_spans, _) = tokenize_line(
            LanguageId::Http,
            "@baseUrl = http://localhost:3000",
            LexState::Normal,
        );
        assert!(
            var_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Property)
        );
        assert!(var_spans.iter().any(|s| s.token_kind == TokenKind::String));

        let (slash_cmt, _) = tokenize_line(LanguageId::Http, "// request note", LexState::Normal);
        assert_eq!(slash_cmt.len(), 1);
        assert_eq!(slash_cmt[0].token_kind, TokenKind::Comment);

        for method in ["GET", "PUT", "PATCH", "DELETE"] {
            let line = format!("{method} https://api.example.com/items/1");
            let (m_spans, _) = tokenize_line(LanguageId::Http, &line, LexState::Normal);
            assert_eq!(m_spans[0].token_kind, TokenKind::Keyword);
            assert_eq!(m_spans[0].end_col, method.len());
        }

        let (body_spans, _) = tokenize_line(
            LanguageId::Http,
            "  \"userId\": \"{{uid}}\", \"limit\": 25",
            LexState::Normal,
        );
        assert!(
            body_spans
                .iter()
                .any(|s| s.token_kind == TokenKind::Property)
        );
        assert!(body_spans.iter().any(|s| s.token_kind == TokenKind::Type));
        assert!(body_spans.iter().any(|s| s.token_kind == TokenKind::Number));
    }

    #[test]
    fn highlights_html_tags_doctype_attributes_and_values() {
        let doctype = "<!doctype html>";
        let (doc_spans, _) = tokenize_line(LanguageId::Html, doctype, LexState::Normal);
        assert!(doc_spans.iter().all(|s| s.token_kind == TokenKind::Keyword));
        let doc_tokens: Vec<&str> = doc_spans
            .iter()
            .map(|s| &doctype[s.start_col..s.end_col])
            .collect();
        assert_eq!(doc_tokens, vec!["<!doctype", "html>"]);

        let line = "<body class=\"main\"><div>Hi</div></body>";
        let (spans, _) = tokenize_line(LanguageId::Html, line, LexState::Normal);
        let keywords: Vec<&str> = spans
            .iter()
            .filter(|s| s.token_kind == TokenKind::Keyword)
            .map(|s| &line[s.start_col..s.end_col])
            .collect();
        assert_eq!(keywords, vec!["<body", "><div>", "</div></body>"]);
        assert!(spans.iter().any(
            |s| s.token_kind == TokenKind::Property && &line[s.start_col..s.end_col] == "class"
        ));
        assert!(
            spans.iter().any(|s| s.token_kind == TokenKind::String
                && &line[s.start_col..s.end_col] == "\"main\"")
        );
    }

    #[test]
    fn detects_python_extensions_and_shebangs_and_highlights_triple_quotes() {
        assert_eq!(
            LanguageId::from_path(Path::new("app.py")),
            LanguageId::Python
        );
        assert_eq!(
            LanguageId::from_path(Path::new("types.pyi")),
            LanguageId::Python
        );
        assert_eq!(
            LanguageId::from_path(Path::new("tray.pyw")),
            LanguageId::Python
        );
        assert_eq!(
            LanguageId::from_shebang("#!/usr/bin/env python3"),
            Some(LanguageId::Python)
        );
        assert_eq!(
            LanguageId::from_shebang("#!/usr/bin/python -u"),
            Some(LanguageId::Python)
        );
        assert_eq!(
            LanguageId::from_path_and_content(
                Some(Path::new("scripts/deploy")),
                Some("#!/usr/bin/env python3")
            ),
            LanguageId::Python
        );

        // Multi-line triple-quoted docstring state transitions
        let (s1, st1) = tokenize_line(
            LanguageId::Python,
            "    \"\"\"Start docstring",
            LexState::Normal,
        );
        assert_eq!(st1, LexState::PythonTripleDouble);
        assert!(s1.iter().any(|s| s.token_kind == TokenKind::String));

        let (s2, st2) = tokenize_line(LanguageId::Python, "    middle line", st1);
        assert_eq!(st2, LexState::PythonTripleDouble);
        assert!(s2.iter().any(|s| s.token_kind == TokenKind::String));

        let (s3, st3) = tokenize_line(LanguageId::Python, "    end\"\"\"  # done", st2);
        assert_eq!(st3, LexState::Normal);
        assert!(s3.iter().any(|s| s.token_kind == TokenKind::String));
        assert!(s3.iter().any(|s| s.token_kind == TokenKind::Comment));

        // Single triple quotes + decorator + f-string
        let (dec_spans, _) = tokenize_line(LanguageId::Python, "@dataclass", LexState::Normal);
        assert!(dec_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));

        let (sq1, sq_st1) = tokenize_line(LanguageId::Python, "msg = f'''hello", LexState::Normal);
        assert_eq!(sq_st1, LexState::PythonTripleSingle);
        assert!(sq1.iter().any(|s| s.token_kind == TokenKind::String));
        let (_, sq_st2) = tokenize_line(LanguageId::Python, "world'''", sq_st1);
        assert_eq!(sq_st2, LexState::Normal);
    }
}
