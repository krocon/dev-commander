//! Fast lexical & checkpoint syntax highlighter mapped to `--syn-*` CSS tokens.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/highlight.rs` checkpoint architecture).

use crate::document::Document;
use serde::{Deserialize, Serialize};
use std::path::Path;

const CHECKPOINT_STRIDE: usize = 64;
const MAX_UNCACHED_LOOKBACK_LINES: usize = 128;

/// Supported syntax highlighting languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LanguageId {
    #[default]
    PlainText,
    JavaScript,
    TypeScript,
    Rust,
    Sql,
    Json,
    Xml,
    Html,
    Css,
    Markdown,
    Dockerfile,
    Toml,
    Yaml,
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
            "rs" => Self::Rust,
            "sql" | "ddl" | "dml" => Self::Sql,
            "json" | "jsonc" => Self::Json,
            "xml" | "svg" | "xhtml" | "plist" => Self::Xml,
            "html" | "htm" => Self::Html,
            "css" | "scss" | "less" => Self::Css,
            "md" | "markdown" | "mdx" => Self::Markdown,
            "dockerfile" | "containerfile" => Self::Dockerfile,
            "toml" => Self::Toml,
            "yml" | "yaml" => Self::Yaml,
            _ => Self::PlainText,
        }
    }
}

/// Semantic syntax token kinds aligned with Dev Commander's `--syn-*` CSS variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    CodeFence,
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
        LanguageId::Json => (tokenize_json(line), LexState::Normal),
        LanguageId::Yaml => (tokenize_yaml(line), LexState::Normal),
        LanguageId::Toml => (tokenize_toml(line), LexState::Normal),
        LanguageId::Dockerfile => (tokenize_dockerfile(line), LexState::Normal),
        LanguageId::Css => tokenize_css(line, state),
        LanguageId::Sql => tokenize_sql(line, state),
        LanguageId::JavaScript | LanguageId::TypeScript | LanguageId::Rust => {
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
        _ => false,
    }
}

fn is_code_builtin_type(language: LanguageId, word: &str) -> bool {
    match language {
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
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
            i += 1;
            if i < len && (chars[i] == '/' || chars[i] == '!' || chars[i] == '?') {
                push_span(&mut spans, i, i + 1, TokenKind::Operator);
                i += 1;
            }
            let tag_start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '-' | ':' | '_'))
            {
                i += 1;
            }
            push_span(&mut spans, tag_start, i, TokenKind::Keyword);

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
                push_span(&mut spans, attr_start, i, TokenKind::Property);
            }
            if i < len && chars[i] == '>' {
                push_span(&mut spans, i, i + 1, TokenKind::Operator);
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
        ];
        for (lang, line) in samples {
            let (spans, _) = tokenize_line(lang, line, LexState::Normal);
            assert!(!spans.is_empty(), "expected spans for {lang:?}");
        }
    }
}
