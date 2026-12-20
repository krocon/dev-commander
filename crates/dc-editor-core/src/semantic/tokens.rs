use super::*;

// ---------------------------------------------------------------------------
// 1. Semantic Tokens Decoding, Delta Application & Syntax Layer Merging
// ---------------------------------------------------------------------------

/// Standard LSP 3.17 semantic token types mapped to `--syn-sem-*` theme tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SemanticTokenType {
    Namespace,
    Type,
    Class,
    Enum,
    Interface,
    Struct,
    TypeParameter,
    Parameter,
    Variable,
    Property,
    EnumMember,
    Event,
    Function,
    Method,
    Macro,
    Keyword,
    Modifier,
    Comment,
    String,
    Number,
    Regexp,
    Operator,
    Decorator,
    Unknown,
}

impl SemanticTokenType {
    /// Maps an LSP semantic token type legend entry to a typed [`SemanticTokenType`].
    #[must_use]
    pub fn from_lsp_name(name: &str) -> Self {
        match name {
            "namespace" => Self::Namespace,
            "type" => Self::Type,
            "class" => Self::Class,
            "enum" => Self::Enum,
            "interface" => Self::Interface,
            "struct" => Self::Struct,
            "typeParameter" => Self::TypeParameter,
            "parameter" => Self::Parameter,
            "variable" => Self::Variable,
            "property" => Self::Property,
            "enumMember" => Self::EnumMember,
            "event" => Self::Event,
            "function" => Self::Function,
            "method" => Self::Method,
            "macro" => Self::Macro,
            "keyword" => Self::Keyword,
            "modifier" => Self::Modifier,
            "comment" => Self::Comment,
            "string" => Self::String,
            "number" => Self::Number,
            "regexp" => Self::Regexp,
            "operator" => Self::Operator,
            "decorator" => Self::Decorator,
            _ => Self::Unknown,
        }
    }

    /// Returns the `--syn-sem-*` CSS custom property for theme styling.
    #[must_use]
    pub const fn css_var(self) -> &'static str {
        match self {
            Self::Namespace => "--syn-sem-namespace",
            Self::Type => "--syn-sem-type",
            Self::Class => "--syn-sem-class",
            Self::Enum => "--syn-sem-enum",
            Self::Interface => "--syn-sem-interface",
            Self::Struct => "--syn-sem-struct",
            Self::TypeParameter => "--syn-sem-type-parameter",
            Self::Parameter => "--syn-sem-parameter",
            Self::Variable => "--syn-sem-variable",
            Self::Property => "--syn-sem-property",
            Self::EnumMember => "--syn-sem-enum-member",
            Self::Event => "--syn-sem-event",
            Self::Function => "--syn-sem-function",
            Self::Method => "--syn-sem-method",
            Self::Macro => "--syn-sem-macro",
            Self::Keyword => "--syn-keyword",
            Self::Modifier => "--syn-keyword",
            Self::Comment => "--syn-comment",
            Self::String => "--syn-string",
            Self::Number => "--syn-number",
            Self::Regexp => "--syn-string",
            Self::Operator => "--syn-operator",
            Self::Decorator => "--syn-sem-decorator",
            Self::Unknown => "--ed-text",
        }
    }

    /// Returns the CSS class name applied to rendered semantic token spans.
    #[must_use]
    pub const fn css_class(self) -> &'static str {
        match self {
            Self::Namespace => "syn-sem-namespace",
            Self::Type => "syn-sem-type",
            Self::Class => "syn-sem-class",
            Self::Enum => "syn-sem-enum",
            Self::Interface => "syn-sem-interface",
            Self::Struct => "syn-sem-struct",
            Self::TypeParameter => "syn-sem-type-parameter",
            Self::Parameter => "syn-sem-parameter",
            Self::Variable => "syn-sem-variable",
            Self::Property => "syn-sem-property",
            Self::EnumMember => "syn-sem-enum-member",
            Self::Event => "syn-sem-event",
            Self::Function => "syn-sem-function",
            Self::Method => "syn-sem-method",
            Self::Macro => "syn-sem-macro",
            Self::Keyword => "syn-keyword",
            Self::Modifier => "syn-keyword",
            Self::Comment => "syn-comment",
            Self::String => "syn-string",
            Self::Number => "syn-number",
            Self::Regexp => "syn-string",
            Self::Operator => "syn-operator",
            Self::Decorator => "syn-sem-decorator",
            Self::Unknown => "syn-plain",
        }
    }
}

/// Standard LSP 3.17 and Rust/TypeScript semantic token modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SemanticTokenModifier {
    Declaration,
    Definition,
    Readonly,
    Static,
    Deprecated,
    Abstract,
    Async,
    Modification,
    Documentation,
    DefaultLibrary,
    Mutable,
    Unsafe,
}

impl SemanticTokenModifier {
    /// Maps an LSP semantic token modifier legend entry to a typed [`SemanticTokenModifier`].
    #[must_use]
    pub fn from_lsp_name(name: &str) -> Option<Self> {
        match name {
            "declaration" => Some(Self::Declaration),
            "definition" => Some(Self::Definition),
            "readonly" => Some(Self::Readonly),
            "static" => Some(Self::Static),
            "deprecated" => Some(Self::Deprecated),
            "abstract" => Some(Self::Abstract),
            "async" => Some(Self::Async),
            "modification" => Some(Self::Modification),
            "documentation" => Some(Self::Documentation),
            "defaultLibrary" => Some(Self::DefaultLibrary),
            "mutable" => Some(Self::Mutable),
            "unsafe" => Some(Self::Unsafe),
            _ => None,
        }
    }

    /// Returns the CSS modifier class (e.g. `syn-mod-deprecated`).
    #[must_use]
    pub const fn css_class(self) -> &'static str {
        match self {
            Self::Declaration => "syn-mod-declaration",
            Self::Definition => "syn-mod-definition",
            Self::Readonly => "syn-mod-readonly",
            Self::Static => "syn-mod-static",
            Self::Deprecated => "syn-mod-deprecated",
            Self::Abstract => "syn-mod-abstract",
            Self::Async => "syn-mod-async",
            Self::Modification => "syn-mod-modification",
            Self::Documentation => "syn-mod-documentation",
            Self::DefaultLibrary => "syn-mod-default-library",
            Self::Mutable => "syn-mod-mutable",
            Self::Unsafe => "syn-mod-unsafe",
        }
    }
}

/// Decoded absolute semantic token span (0-based line and column).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticTokenSpan {
    /// 0-based line index.
    pub line: usize,
    /// 0-based starting column.
    pub start_col: usize,
    /// Span length in columns.
    pub length: usize,
    pub token_type: SemanticTokenType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<SemanticTokenModifier>,
}

/// Server-provided mapping tables for decoding LSP integer semantic token payloads.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticTokenLegend {
    pub token_types: Vec<String>,
    pub token_modifiers: Vec<String>,
}

/// Single splice edit against a cached LSP semantic tokens `u32` buffer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticTokensEdit {
    pub start: usize,
    pub delete_count: usize,
    #[serde(default)]
    pub data: Vec<u32>,
}

/// Merged highlight span combining baseline syntactic highlighting with semantic overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergedHighlightSpan {
    pub start_col: usize,
    pub end_col: usize,
    pub syntax_kind: TokenKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_type: Option<SemanticTokenType>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<SemanticTokenModifier>,
}

/// Decodes LSP 5-tuple delta-encoded `data` (`[deltaLine, deltaStart, length, type, modifiers]`)
/// into sorted [`SemanticTokenSpan`] entries using `legend`.
#[must_use]
pub fn decode_semantic_tokens_data(
    data: &[u32],
    legend: &SemanticTokenLegend,
) -> Vec<SemanticTokenSpan> {
    let mut spans = Vec::with_capacity(data.len() / 5);
    let mut line = 0_usize;
    let mut col = 0_usize;

    for chunk in data.as_chunks::<5>().0 {
        let delta_line = chunk[0] as usize;
        let delta_start = chunk[1] as usize;
        let length = chunk[2] as usize;
        let type_idx = chunk[3] as usize;
        let modifier_bits = chunk[4];

        line = line.saturating_add(delta_line);
        if delta_line == 0 {
            col = col.saturating_add(delta_start);
        } else {
            col = delta_start;
        }

        if length == 0 {
            continue;
        }

        let token_type = legend
            .token_types
            .get(type_idx)
            .map(|name| SemanticTokenType::from_lsp_name(name))
            .unwrap_or(SemanticTokenType::Unknown);

        let mut modifiers = Vec::new();
        if modifier_bits != 0 {
            let mut bits = modifier_bits;
            while bits != 0 {
                let bit_idx = bits.trailing_zeros() as usize;
                if let Some(mod_name) = legend.token_modifiers.get(bit_idx)
                    && let Some(modifier) = SemanticTokenModifier::from_lsp_name(mod_name)
                {
                    modifiers.push(modifier);
                }
                bits &= bits - 1;
            }
        }

        spans.push(SemanticTokenSpan {
            line,
            start_col: col,
            length,
            token_type,
            modifiers,
        });
    }

    spans
}

/// Applies LSP `textDocument/semanticTokens/full/delta` edits to a previous `u32` token array
/// in a single `O(N)` pass with safe bounds clamping.
#[must_use]
pub fn apply_semantic_tokens_delta(previous: &[u32], edits: &[SemanticTokensEdit]) -> Vec<u32> {
    if edits.is_empty() {
        return previous.to_vec();
    }

    let mut sorted_edits: Vec<&SemanticTokensEdit> = edits.iter().collect();
    sorted_edits.sort_by_key(|e| e.start);

    let mut out = Vec::with_capacity(previous.len());
    let mut cursor = 0_usize;

    for edit in sorted_edits {
        let start = edit.start.min(previous.len());
        if start > cursor {
            out.extend_from_slice(&previous[cursor..start]);
        }
        out.extend_from_slice(&edit.data);
        let next_cursor = start.saturating_add(edit.delete_count).min(previous.len());
        cursor = cursor.max(next_cursor);
    }

    if cursor < previous.len() {
        out.extend_from_slice(&previous[cursor..]);
    }

    out
}

/// Merges semantic token overlays for 0-based `line_number` over baseline syntactic `HighlightSpan`s.
///
/// Semantic spans win over overlapping syntax spans and split partially covered syntax spans so
/// the returned list is strictly sorted and non-overlapping. Uses `O(log N)` binary search on
/// `semantic_spans` (expected sorted by `line` as produced by [`decode_semantic_tokens_data`])
/// to guarantee sub-millisecond viewport rendering on 100k+ line files.
#[must_use]
pub fn merge_semantic_over_syntax(
    syntax_spans: &[HighlightSpan],
    semantic_spans: &[SemanticTokenSpan],
    line_number: usize,
) -> Vec<MergedHighlightSpan> {
    let mut line_semantics: Vec<&SemanticTokenSpan> = Vec::new();
    if semantic_spans.len() <= 32 {
        for sem in semantic_spans {
            if sem.line == line_number && sem.length > 0 {
                line_semantics.push(sem);
            }
        }
    } else {
        let start_idx = semantic_spans.partition_point(|s| s.line < line_number);
        for sem in &semantic_spans[start_idx..] {
            if sem.line != line_number {
                break;
            }
            if sem.length > 0 {
                line_semantics.push(sem);
            }
        }
    }

    if line_semantics.is_empty() {
        return syntax_spans
            .iter()
            .filter(|s| s.start_col < s.end_col)
            .map(|s| MergedHighlightSpan {
                start_col: s.start_col,
                end_col: s.end_col,
                syntax_kind: s.token_kind,
                semantic_type: None,
                modifiers: Vec::new(),
            })
            .collect();
    }

    line_semantics.sort_by_key(|s| (s.start_col, s.length));

    // Deduplicate overlapping semantic intervals so every emitted span is disjoint.
    let mut clean_semantics: Vec<(usize, usize, &SemanticTokenSpan)> =
        Vec::with_capacity(line_semantics.len());
    for sem in line_semantics {
        let mut s_start = sem.start_col;
        let s_end = sem.start_col.saturating_add(sem.length);
        if let Some(&(_, prev_end, _)) = clean_semantics.last() {
            if s_end <= prev_end {
                continue;
            }
            if s_start < prev_end {
                s_start = prev_end;
            }
        }
        if s_start < s_end {
            clean_semantics.push((s_start, s_end, sem));
        }
    }

    let mut merged = Vec::with_capacity(syntax_spans.len() + clean_semantics.len());

    // Emit syntax portions not covered by any semantic span.
    for syn in syntax_spans {
        if syn.start_col >= syn.end_col {
            continue;
        }
        let mut cursor = syn.start_col;
        for &(sem_start, sem_end, _) in &clean_semantics {
            if sem_end <= cursor {
                continue;
            }
            if sem_start >= syn.end_col {
                break;
            }
            if sem_start > cursor {
                merged.push(MergedHighlightSpan {
                    start_col: cursor,
                    end_col: sem_start,
                    syntax_kind: syn.token_kind,
                    semantic_type: None,
                    modifiers: Vec::new(),
                });
            }
            cursor = sem_end.min(syn.end_col);
            if cursor >= syn.end_col {
                break;
            }
        }
        if cursor < syn.end_col {
            merged.push(MergedHighlightSpan {
                start_col: cursor,
                end_col: syn.end_col,
                syntax_kind: syn.token_kind,
                semantic_type: None,
                modifiers: Vec::new(),
            });
        }
    }

    // Emit semantic spans, preserving underlying syntax_kind when overlapping one.
    for (sem_start, sem_end, sem) in clean_semantics {
        let underlying = syntax_spans
            .iter()
            .find(|syn| syn.start_col < sem_end && syn.end_col > sem_start)
            .map_or(TokenKind::Plain, |syn| syn.token_kind);
        merged.push(MergedHighlightSpan {
            start_col: sem_start,
            end_col: sem_end,
            syntax_kind: underlying,
            semantic_type: Some(sem.token_type),
            modifiers: sem.modifiers.clone(),
        });
    }

    merged.sort_by_key(|s| (s.start_col, s.end_col));
    merged
}

// ---------------------------------------------------------------------------
// 2. Smart Completion Frecency & Context Ranking
// ---------------------------------------------------------------------------
