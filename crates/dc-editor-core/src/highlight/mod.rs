//! Fast lexical & checkpoint syntax highlighter mapped to `--syn-*` CSS tokens.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/highlight.rs` checkpoint architecture).

use crate::document::Document;
use serde::{Deserialize, Serialize};
use std::path::Path;

mod code;
mod scripting_data;
#[cfg(test)]
mod tests;
mod web_markup;

use code::*;
use scripting_data::*;
use web_markup::*;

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
    Go,
    C,
    Cpp,
    CSharp,
    Php,
    Ruby,
    Kotlin,
    Swift,
    Bash,
    Vue,
    GraphQl,
    Lua,
    Zig,
    Hcl,
    Protobuf,
}

impl LanguageId {
    pub fn from_path(path: &Path) -> Self {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower == "dockerfile"
                || lower.starts_with("dockerfile.")
                || lower == "containerfile"
                || lower.starts_with("containerfile.")
            {
                return Self::Dockerfile;
            }
            if lower == "cargo.toml" || lower.ends_with(".toml") {
                return Self::Toml;
            }
            if matches!(
                lower.as_str(),
                "gemfile" | "rakefile" | "guardfile" | "vagrantfile"
            ) {
                return Self::Ruby;
            }
            if matches!(
                lower.as_str(),
                ".bashrc" | ".bash_profile" | ".zshrc" | ".zprofile" | ".profile" | "pkgbuild"
            ) {
                return Self::Bash;
            }
            if lower == "go.mod" || lower == "go.work" {
                return Self::Go;
            }
            if lower == "package.swift" {
                return Self::Swift;
            }
            if lower == "build.zig" || lower == "build.zig.zon" {
                return Self::Zig;
            }
            if lower == ".terraform.lock.hcl" {
                return Self::Hcl;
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
            "go" => Self::Go,
            "c" | "h" => Self::C,
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "ipp" | "tpp" => Self::Cpp,
            "cs" | "csx" => Self::CSharp,
            "php" | "phtml" | "php5" => Self::Php,
            "rb" | "rake" | "gemspec" | "ru" => Self::Ruby,
            "kt" | "kts" => Self::Kotlin,
            "swift" => Self::Swift,
            "sh" | "bash" | "zsh" | "ksh" | "mksh" => Self::Bash,
            "vue" => Self::Vue,
            "graphql" | "gql" => Self::GraphQl,
            "lua" => Self::Lua,
            "zig" | "zon" => Self::Zig,
            "tf" | "tfvars" | "hcl" => Self::Hcl,
            "proto" => Self::Protobuf,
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
        if matches!(
            lower.as_str(),
            "sh" | "bash" | "zsh" | "dash" | "ash" | "ksh"
        ) {
            return Some(Self::Bash);
        }
        if lower == "ruby" {
            return Some(Self::Ruby);
        }
        if lower == "php" {
            return Some(Self::Php);
        }
        if lower == "lua" || lower == "luajit" {
            return Some(Self::Lua);
        }
        if lower == "swift" {
            return Some(Self::Swift);
        }
        if lower == "kotlin" {
            return Some(Self::Kotlin);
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
        LanguageId::Json => (tokenize_json(line), LexState::Normal),
        LanguageId::Http => (tokenize_http(line), LexState::Normal),
        LanguageId::Css => tokenize_css(line, state),
        LanguageId::Sql => tokenize_sql(line, state),
        LanguageId::Python => tokenize_python(line, state),
        LanguageId::JavaScript | LanguageId::TypeScript | LanguageId::Java | LanguageId::Rust => {
            tokenize_code(language, line, state)
        }
        // All 19 WASM-backed languages (including YAML, TOML, Dockerfile, Svelte, Go, C/C++, C#,
        // PHP, Ruby, Kotlin, Swift, Bash, Vue, GraphQL, Lua, Zig, HCL, Protobuf) use their real
        // Tree-sitter WASM grammar + highlights.scm query (old hand-written YAML/TOML/Dockerfile
        // lexers were removed in Prompt 019).
        other => (tokenize_with_wasm_pack_line(other, line), LexState::Normal),
    }
}

fn tokenize_with_wasm_pack_line(language: LanguageId, line: &str) -> Vec<HighlightSpan> {
    let Some(pack_id) = crate::language_pack::pack_id_for_language_id(language) else {
        return Vec::new();
    };
    let Ok(Some((pack, tree))) =
        crate::language_pack::parse_str_with_wasm_pack(pack_id, line, None)
    else {
        return Vec::new();
    };
    crate::language_pack::highlight_line_str_with_pack_query(&pack, &tree, line, 0, line)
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
