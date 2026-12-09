//! LSP Semantic Tokens layer merging, frecency completion ranking, syntax conversion
//! refactorings, and cross-file Move Symbol planning (Prompt 037).

use crate::highlight::{HighlightSpan, TokenKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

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

/// Case-sensitivity mode for completion prefix filtering & scoring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompletionCaseSensitivity {
    /// First character of the prefix must match case (WebStorm default).
    #[default]
    FirstLetter,
    /// Every character of the prefix must match case exactly.
    All,
    /// Fully case-insensitive matching.
    None,
}

/// Input completion candidate scored by [`CompletionFrecencyScorer`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionCandidate {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Optional scope proximity (`0` = local block, `1` = enclosing function/class, `2` = module, `3+` = external).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_distance: Option<u32>,
    /// Whether the candidate type matches the expected target type at the call site.
    #[serde(default)]
    pub matches_expected_type: bool,
    /// Whether the language server marked this item as preselected.
    #[serde(default)]
    pub preselect: bool,
    /// Whether this symbol is deprecated.
    #[serde(default)]
    pub deprecated: bool,
}

impl CompletionCandidate {
    /// Creates a minimal completion candidate for tests or simple word lists.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            filter_text: None,
            sort_text: None,
            kind: None,
            scope_distance: None,
            matches_expected_type: false,
            preselect: false,
            deprecated: false,
        }
    }
}

/// Ranked completion candidate accompanied by its computed score and matched character indices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredCompletion {
    pub candidate: CompletionCandidate,
    pub score: f64,
    #[serde(default)]
    pub match_indices: Vec<usize>,
    #[serde(default = "default_true")]
    pub matched: bool,
}

const fn default_true() -> bool {
    true
}

/// Per-symbol usage statistics persisted locally per workspace language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrecencyEntry {
    pub count: u32,
    pub last_used_seq: u64,
}

/// Context- and usage-aware completion ranker combining LSP `sortText`, exact/prefix/CamelCase
/// matching, scope proximity, expected type fit, and local frecency statistics.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionFrecencyScorer {
    entries: BTreeMap<String, BTreeMap<String, FrecencyEntry>>,
    clock: u64,
}

impl CompletionFrecencyScorer {
    /// Creates an empty scorer with zero recorded selections.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that the user accepted `symbol` in `language`.
    pub fn record_selection(&mut self, language: &str, symbol: &str) {
        if language.is_empty() || symbol.is_empty() {
            return;
        }
        self.clock = self.clock.saturating_add(1);
        let lang_key = language.to_ascii_lowercase();
        let entry = self
            .entries
            .entry(lang_key)
            .or_default()
            .entry(symbol.to_owned())
            .or_insert(FrecencyEntry {
                count: 0,
                last_used_seq: 0,
            });
        entry.count = entry.count.saturating_add(1);
        entry.last_used_seq = self.clock;
    }

    /// Returns the stored frecency statistics for `(language, symbol)` if recorded.
    #[must_use]
    pub fn entry(&self, language: &str, symbol: &str) -> Option<&FrecencyEntry> {
        self.entries
            .get(&language.to_ascii_lowercase())
            .and_then(|map| map.get(symbol))
    }

    /// Clears all learned frecency statistics.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }

    /// Loads persisted frecency statistics from `<config_dir>/frecency.json`, returning an empty
    /// scorer if the file does not exist or cannot be parsed.
    #[must_use]
    pub fn load_from_dir(config_dir: &std::path::Path) -> Self {
        let path = config_dir.join("frecency.json");
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Persists frecency statistics atomically to `<config_dir>/frecency.json`.
    pub fn save_to_dir(&self, config_dir: &std::path::Path) -> dc_core::DcResult<()> {
        let path = config_dir.join("frecency.json");
        let bytes = serde_json::to_vec_pretty(self).map_err(|err| {
            dc_core::DcError::new(
                dc_core::DcErrorCode::Internal,
                format!("failed to serialize completion frecency: {err}"),
            )
        })?;
        dc_core::atomic_write_bytes(&path, &bytes)
    }

    /// Computes the frecency boost for `symbol` in `language`.
    #[must_use]
    pub fn frecency_bonus(&self, language: &str, symbol: &str) -> f64 {
        let Some(entry) = self.entry(language, symbol) else {
            return 0.0;
        };
        let freq = f64::from(entry.count).ln_1p() * 25.0;
        let age = self.clock.saturating_sub(entry.last_used_seq) as f64;
        let recency = 30.0 / (1.0 + age * 0.15);
        freq + recency
    }

    /// Evaluates lexical match, match indices, and composite score for `candidate`.
    #[must_use]
    pub fn evaluate_candidate(
        &self,
        language: &str,
        prefix: &str,
        candidate: &CompletionCandidate,
        case_sensitivity: CompletionCaseSensitivity,
    ) -> (f64, Vec<usize>, bool) {
        let mut score = 0.0_f64;
        let label = candidate.label.as_str();
        let target = candidate.filter_text.as_deref().unwrap_or(label);

        let (matched, lexical_score, raw_indices) = if prefix.is_empty() {
            (true, 0.0, Vec::new())
        } else if let Some((lex_score, indices)) =
            match_completion_query(target, prefix, case_sensitivity)
        {
            (true, lex_score, indices)
        } else {
            (false, -25.0, Vec::new())
        };
        score += lexical_score;

        let match_indices = if matched && target != label && !prefix.is_empty() {
            match_completion_query(label, prefix, case_sensitivity)
                .map(|(_, idx)| idx)
                .unwrap_or_default()
        } else {
            raw_indices
        };

        // 2. Scope proximity bonus
        if let Some(dist) = candidate.scope_distance {
            score += match dist {
                0 => 35.0,
                1 => 20.0,
                2 => 10.0,
                _ => 0.0,
            };
        }

        // 3. Expected target type fit
        if candidate.matches_expected_type {
            score += 25.0;
        }

        // 4. Server preselect / deprecated adjustments
        if candidate.preselect {
            score += 22.0;
        }
        if candidate.deprecated {
            score -= 18.0;
        }

        // 5. LSP `sort_text` hint (first 4 ASCII bytes big-endian so `"0001"` strictly beats `"0002"`)
        if let Some(sort_text) = &candidate.sort_text
            && !sort_text.is_empty()
        {
            let bytes = sort_text.as_bytes();
            let mut val = 0_u32;
            for i in 0..4 {
                let b = bytes.get(i).copied().unwrap_or(0).min(127);
                val = (val << 7) | u32::from(b);
            }
            const MAX_VAL: f64 = ((1_u32 << 28) - 1) as f64;
            let normalized = (MAX_VAL - f64::from(val)) / MAX_VAL;
            score += normalized * 15.0;
        }

        // 6. Local per-language frecency bonus
        score += self.frecency_bonus(language, label);

        // 7. Mild preference for shorter identifiers when no explicit server sortText is provided
        let length_penalty = if candidate.sort_text.is_some() {
            0.0
        } else {
            (label.len().min(64) as f64) * 0.05
        };
        (score - length_penalty, match_indices, matched)
    }

    /// Scores a single [`CompletionCandidate`] for `prefix` in `language`.
    #[must_use]
    pub fn score_candidate(
        &self,
        language: &str,
        prefix: &str,
        candidate: &CompletionCandidate,
    ) -> f64 {
        self.evaluate_candidate(language, prefix, candidate, CompletionCaseSensitivity::None)
            .0
    }

    /// Scores and sorts `candidates` from highest to lowest relevance using the given
    /// [`CompletionCaseSensitivity`]. When `filter_non_matching` is `true` and `prefix` is
    /// non-empty, candidates that do not match are excluded.
    #[must_use]
    pub fn rank_candidates_with_options(
        &self,
        language: &str,
        prefix: &str,
        candidates: &[CompletionCandidate],
        case_sensitivity: CompletionCaseSensitivity,
        filter_non_matching: bool,
    ) -> Vec<ScoredCompletion> {
        let mut scored: Vec<ScoredCompletion> = candidates
            .iter()
            .filter_map(|candidate| {
                let (score, match_indices, matched) =
                    self.evaluate_candidate(language, prefix, candidate, case_sensitivity);
                if filter_non_matching && !prefix.is_empty() && !matched {
                    return None;
                }
                Some(ScoredCompletion {
                    candidate: candidate.clone(),
                    score,
                    match_indices,
                    matched,
                })
            })
            .collect();

        scored.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| {
                    let sa = a
                        .candidate
                        .sort_text
                        .as_deref()
                        .unwrap_or(&a.candidate.label);
                    let sb = b
                        .candidate
                        .sort_text
                        .as_deref()
                        .unwrap_or(&b.candidate.label);
                    sa.cmp(sb)
                })
                .then_with(|| a.candidate.label.cmp(&b.candidate.label))
        });

        scored
    }

    /// Scores and sorts `candidates` from highest to lowest relevance.
    #[must_use]
    pub fn rank_candidates(
        &self,
        language: &str,
        prefix: &str,
        candidates: &[CompletionCandidate],
    ) -> Vec<ScoredCompletion> {
        self.rank_candidates_with_options(
            language,
            prefix,
            candidates,
            CompletionCaseSensitivity::None,
            false,
        )
    }
}

fn char_matches(
    target_ch: char,
    query_ch: char,
    is_first_query_char: bool,
    case_sensitivity: CompletionCaseSensitivity,
) -> bool {
    match case_sensitivity {
        CompletionCaseSensitivity::All => target_ch == query_ch,
        CompletionCaseSensitivity::FirstLetter => {
            if is_first_query_char && query_ch.is_alphabetic() {
                target_ch == query_ch
            } else {
                target_ch.eq_ignore_ascii_case(&query_ch)
            }
        }
        CompletionCaseSensitivity::None => target_ch.eq_ignore_ascii_case(&query_ch),
    }
}

/// Computes `(lexical_score, match_char_indices)` for matching `query` against `target`.
fn match_completion_query(
    target: &str,
    query: &str,
    case_sensitivity: CompletionCaseSensitivity,
) -> Option<(f64, Vec<usize>)> {
    let target_chars: Vec<char> = target.chars().collect();
    let query_chars: Vec<char> = query.chars().collect();
    if query_chars.is_empty() {
        return Some((0.0, Vec::new()));
    }
    if query_chars.len() > target_chars.len() {
        return None;
    }

    // 1. Exact match
    if target == query {
        return Some((120.0, (0..target_chars.len()).collect()));
    }

    // 2. Exact case-sensitive prefix
    if target_chars
        .iter()
        .zip(query_chars.iter())
        .all(|(t, q)| t == q)
    {
        return Some((95.0, (0..query_chars.len()).collect()));
    }

    // 3. Case-policy-compliant prefix
    if target_chars
        .iter()
        .zip(query_chars.iter().enumerate())
        .all(|(&t, (i, &q))| char_matches(t, q, i == 0, case_sensitivity))
    {
        return Some((75.0, (0..query_chars.len()).collect()));
    }

    // 4. CamelCase / snake_case boundary initials match
    if let Some(indices) =
        match_camel_or_snake_indices(&target_chars, &query_chars, case_sensitivity)
    {
        return Some((60.0, indices));
    }

    // 5. Contiguous middle / substring match
    let max_start = target_chars.len() - query_chars.len();
    for start in 1..=max_start {
        let ok = query_chars
            .iter()
            .enumerate()
            .all(|(i, &q)| char_matches(target_chars[start + i], q, i == 0, case_sensitivity));
        if ok {
            return Some((35.0, (start..start + query_chars.len()).collect()));
        }
    }

    // 6. Ordered subsequence match
    let mut indices = Vec::with_capacity(query_chars.len());
    let mut q_idx = 0_usize;
    for (t_idx, &t_ch) in target_chars.iter().enumerate() {
        if char_matches(t_ch, query_chars[q_idx], q_idx == 0, case_sensitivity) {
            indices.push(t_idx);
            q_idx += 1;
            if q_idx == query_chars.len() {
                return Some((20.0, indices));
            }
        }
    }

    None
}

fn match_camel_or_snake_indices(
    target_chars: &[char],
    query_chars: &[char],
    case_sensitivity: CompletionCaseSensitivity,
) -> Option<Vec<usize>> {
    let mut boundaries: Vec<(usize, char)> = Vec::new();
    for (idx, &ch) in target_chars.iter().enumerate() {
        let is_boundary =
            idx == 0 || ch.is_ascii_uppercase() || matches!(target_chars[idx - 1], '_' | '-' | '.');
        if is_boundary && ch.is_ascii_alphanumeric() {
            boundaries.push((idx, ch));
        }
    }

    if query_chars.len() > boundaries.len() {
        return None;
    }

    let mut matched_indices = Vec::with_capacity(query_chars.len());
    let mut q_idx = 0_usize;
    for (pos, b_ch) in boundaries {
        if q_idx < query_chars.len()
            && char_matches(b_ch, query_chars[q_idx], q_idx == 0, case_sensitivity)
        {
            matched_indices.push(pos);
            q_idx += 1;
        }
    }
    if q_idx == query_chars.len() {
        Some(matched_indices)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 3. Extended Convert Syntax Refactorings
// ---------------------------------------------------------------------------

/// Supported structural syntax conversion code actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyntaxConvertKind {
    PromiseThenToAsyncAwait,
    AsyncAwaitToPromiseThen,
    ForLoopToMapFilter,
    ConcatToTemplateLiteral,
    IfElseToTernary,
    RequireToEsImport,
    AddOptionalChaining,
}

/// Output of a successful [`convert_syntax`] refactoring action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyntaxConversionResult {
    pub kind: SyntaxConvertKind,
    pub title: String,
    pub converted: String,
}

/// Applies the requested syntax refactoring to `code`, returning `None` if `code`
/// does not match an eligible pattern for `kind`.
#[must_use]
pub fn convert_syntax(code: &str, kind: SyntaxConvertKind) -> Option<SyntaxConversionResult> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (title, converted) = match kind {
        SyntaxConvertKind::PromiseThenToAsyncAwait => (
            "Convert Promise .then() to async/await",
            convert_promise_then_to_async_await(trimmed)?,
        ),
        SyntaxConvertKind::AsyncAwaitToPromiseThen => (
            "Convert async/await to Promise .then()",
            convert_async_await_to_promise_then(trimmed)?,
        ),
        SyntaxConvertKind::ForLoopToMapFilter => (
            "Convert for-loop to .map()/.filter()",
            convert_for_loop_to_map_filter(trimmed)?,
        ),
        SyntaxConvertKind::ConcatToTemplateLiteral => (
            "Convert string concatenation to template literal",
            convert_concat_to_template_literal(trimmed)?,
        ),
        SyntaxConvertKind::IfElseToTernary => (
            "Convert if/else to ternary expression",
            convert_if_else_to_ternary(trimmed)?,
        ),
        SyntaxConvertKind::RequireToEsImport => (
            "Convert CommonJS require() to ES Module import",
            convert_require_to_es_import(trimmed)?,
        ),
        SyntaxConvertKind::AddOptionalChaining => (
            "Add optional chaining (?.)",
            convert_add_optional_chaining(trimmed)?,
        ),
    };

    Some(SyntaxConversionResult {
        kind,
        title: title.to_owned(),
        converted,
    })
}

fn find_matching_delim(s: &str, open_idx: usize, open_ch: char, close_ch: char) -> Option<usize> {
    let mut depth = 0_usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for (rel_idx, ch) in s[open_idx..].char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            continue;
        }
        if ch == open_ch {
            depth += 1;
        } else if ch == close_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(open_idx + rel_idx);
            }
        }
    }
    None
}

fn parse_arrow_fn(callback: &str) -> Option<(String, String, bool)> {
    let trimmed = callback.trim();
    let arrow_pos = trimmed.find("=>")?;
    let raw_param = trimmed[..arrow_pos].trim();
    let param = raw_param
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(raw_param)
        .trim()
        .to_owned();
    if param.is_empty() {
        return None;
    }

    let raw_body = trimmed[arrow_pos + 2..].trim();
    if let Some(inner) = raw_body.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        Some((param, inner.trim().to_owned(), true))
    } else {
        Some((param, raw_body.to_owned(), false))
    }
}

fn convert_promise_then_to_async_await(code: &str) -> Option<String> {
    let (had_return, without_return) = if let Some(rest) = code.strip_prefix("return ") {
        (true, rest.trim())
    } else {
        (false, code)
    };
    let clean = without_return.trim_end_matches(';').trim();
    let then_pos = clean.find(".then(")?;
    let promise_expr = clean[..then_pos].trim();
    if promise_expr.is_empty() {
        return None;
    }

    let then_open = then_pos + 5; // index of '('
    let then_close = find_matching_delim(clean, then_open, '(', ')')?;
    let then_arg = &clean[then_open + 1..then_close];
    let (param, then_body, is_block) = parse_arrow_fn(then_arg)?;

    let body_stmt = if is_block {
        then_body
    } else if had_return {
        format!("return {then_body};")
    } else {
        format!("{then_body};")
    };

    let trailing = clean[then_close + 1..].trim();
    if let Some(after_catch) = trailing.strip_prefix(".catch(") {
        let catch_open_str = format!("({after_catch}");
        let catch_close = find_matching_delim(&catch_open_str, 0, '(', ')')?;
        let catch_arg = &catch_open_str[1..catch_close];
        let (err_param, catch_body, catch_is_block) = parse_arrow_fn(catch_arg)?;
        let catch_stmt = if catch_is_block {
            catch_body
        } else {
            format!("{catch_body};")
        };
        return Some(format!(
            "try {{\n  const {param} = await {promise_expr};\n  {body_stmt}\n}} catch ({err_param}) {{\n  {catch_stmt}\n}}"
        ));
    }

    Some(format!(
        "const {param} = await {promise_expr};\n{body_stmt}"
    ))
}

fn convert_async_await_to_promise_then(code: &str) -> Option<String> {
    let lines: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let first = *lines.first()?;

    // Case 1: `const x = await expr;` followed by body lines
    for kw in ["const ", "let ", "var "] {
        if let Some(rest) = first.strip_prefix(kw)
            && let Some((lhs, rhs)) = rest.split_once('=')
            && let Some(awaited) = rhs.trim().strip_prefix("await ")
        {
            let var_name = lhs.trim();
            let promise_expr = awaited.trim().trim_end_matches(';').trim();
            if var_name.is_empty() || promise_expr.is_empty() {
                return None;
            }
            if lines.len() == 1 {
                return Some(format!("{promise_expr}.then(({var_name}) => {var_name});"));
            }
            if lines.len() == 2
                && let Some(ret_expr) = lines[1].strip_prefix("return ")
            {
                let expr = ret_expr.trim().trim_end_matches(';').trim();
                return Some(format!(
                    "return {promise_expr}.then(({var_name}) => {expr});"
                ));
            }
            let body = lines[1..]
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            return Some(format!(
                "{promise_expr}.then(({var_name}) => {{\n{body}\n}});"
            ));
        }
    }

    // Case 2: `return await expr;`
    if let Some(rest) = first.strip_prefix("return ")
        && let Some(awaited) = rest.trim().strip_prefix("await ")
    {
        let promise_expr = awaited.trim().trim_end_matches(';').trim();
        if !promise_expr.is_empty() {
            return Some(format!("return {promise_expr}.then((result) => result);"));
        }
    }

    None
}

fn convert_for_loop_to_map_filter(code: &str) -> Option<String> {
    let for_pos = code.find("for")?;
    let paren_open = code[for_pos..].find('(')? + for_pos;
    let paren_close = find_matching_delim(code, paren_open, '(', ')')?;
    let header = code[paren_open + 1..paren_close].trim();

    let of_pos = header.find(" of ")?;
    let raw_var = header[..of_pos].trim();
    let item_var = raw_var
        .strip_prefix("const ")
        .or_else(|| raw_var.strip_prefix("let "))
        .or_else(|| raw_var.strip_prefix("var "))
        .unwrap_or(raw_var)
        .trim();
    let collection = header[of_pos + 4..].trim();
    if item_var.is_empty() || collection.is_empty() {
        return None;
    }

    let body_open = code[paren_close..].find('{')? + paren_close;
    let body_close = find_matching_delim(code, body_open, '{', '}')?;
    let body = code[body_open + 1..body_close].trim();

    // Optional `if (cond) { target.push(expr); }`
    let (filter_cond, push_stmt) = if let Some(after_if) = body.strip_prefix("if")
        && after_if
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '(')
    {
        let cond_open = body.find('(')?;
        let cond_close = find_matching_delim(body, cond_open, '(', ')')?;
        let cond = body[cond_open + 1..cond_close].trim().to_owned();
        let after_cond = body[cond_close + 1..].trim();
        let inner = if let Some(b_open) = after_cond.find('{') {
            let b_close = find_matching_delim(after_cond, b_open, '{', '}')?;
            after_cond[b_open + 1..b_close].trim()
        } else {
            after_cond
        };
        (Some(cond), inner)
    } else {
        (None, body)
    };

    let push_idx = push_stmt.find(".push(")?;
    let target = push_stmt[..push_idx].trim();
    let push_open = push_idx + 5;
    let push_close = find_matching_delim(push_stmt, push_open, '(', ')')?;
    let pushed_expr = push_stmt[push_open + 1..push_close].trim();
    if target.is_empty() || pushed_expr.is_empty() {
        return None;
    }

    let mut chain = collection.to_owned();
    if let Some(cond) = filter_cond {
        chain.push_str(&format!(".filter(({item_var}) => {cond})"));
    }
    if pushed_expr != item_var || !chain.contains(".filter(") {
        chain.push_str(&format!(".map(({item_var}) => {pushed_expr})"));
    }

    Some(format!("const {target} = {chain};"))
}

fn split_top_level_plus(expr: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut paren = 0_usize;
    let mut bracket = 0_usize;

    for ch in expr.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            current.push(ch);
            continue;
        }
        match ch {
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            '+' if paren == 0 && bracket == 0 => {
                parts.push(current.trim().to_owned());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    parts
}

fn strip_quoted_literal(token: &str) -> Option<&str> {
    if token.len() >= 2
        && ((token.starts_with('"') && token.ends_with('"'))
            || (token.starts_with('\'') && token.ends_with('\'')))
    {
        Some(&token[1..token.len() - 1])
    } else {
        None
    }
}

fn convert_concat_to_template_literal(code: &str) -> Option<String> {
    let has_semi = code.ends_with(';');
    let body = code.trim_end_matches(';').trim();

    // Preserve optional `const x = ...` / `return ...` prefix.
    let (prefix, expr) = if let Some(rest) = body.strip_prefix("return ") {
        ("return ".to_owned(), rest.trim())
    } else if let Some(eq_idx) = body.find('=')
        && !body[..eq_idx].contains('"')
        && !body[..eq_idx].contains('\'')
        && !body[..eq_idx].contains('+')
        && !body[eq_idx..].starts_with("==")
    {
        (
            format!("{} = ", body[..eq_idx].trim()),
            body[eq_idx + 1..].trim(),
        )
    } else {
        (String::new(), body)
    };

    let parts = split_top_level_plus(expr);
    if parts.len() < 2 {
        return None;
    }

    let has_string_literal = parts.iter().any(|p| strip_quoted_literal(p).is_some());
    if !has_string_literal {
        return None;
    }

    let mut template = String::from("`");
    for part in parts {
        if let Some(lit) = strip_quoted_literal(&part) {
            template.push_str(&lit.replace('`', "\\`").replace("${", "\\${"));
        } else {
            template.push_str("${");
            template.push_str(&part);
            template.push('}');
        }
    }
    template.push('`');

    let suffix = if has_semi { ";" } else { "" };
    Some(format!("{prefix}{template}{suffix}"))
}

fn convert_if_else_to_ternary(code: &str) -> Option<String> {
    if !code.starts_with("if") {
        return None;
    }
    let cond_open = code.find('(')?;
    let cond_close = find_matching_delim(code, cond_open, '(', ')')?;
    let cond = code[cond_open + 1..cond_close].trim();
    if cond.is_empty() {
        return None;
    }

    let then_rest = code[cond_close + 1..].trim();
    let then_open = then_rest.find('{')?;
    let then_close = find_matching_delim(then_rest, then_open, '{', '}')?;
    let then_body = then_rest[then_open + 1..then_close].trim();

    let after_then = then_rest[then_close + 1..].trim();
    let after_else = after_then.strip_prefix("else")?.trim();
    let else_open = after_else.find('{')?;
    let else_close = find_matching_delim(after_else, else_open, '{', '}')?;
    let else_body = after_else[else_open + 1..else_close].trim();

    // Pattern 1: return a; / return b;
    if let (Some(a), Some(b)) = (
        then_body.strip_prefix("return "),
        else_body.strip_prefix("return "),
    ) {
        let a_expr = a.trim().trim_end_matches(';').trim();
        let b_expr = b.trim().trim_end_matches(';').trim();
        return Some(format!("return {cond} ? {a_expr} : {b_expr};"));
    }

    // Pattern 2: lhs = a; / lhs = b;
    if let (Some((lhs_a, val_a)), Some((lhs_b, val_b))) =
        (then_body.split_once('='), else_body.split_once('='))
        && lhs_a.trim() == lhs_b.trim()
        && !lhs_a.trim().is_empty()
    {
        let lhs = lhs_a.trim();
        let a_expr = val_a.trim().trim_end_matches(';').trim();
        let b_expr = val_b.trim().trim_end_matches(';').trim();
        return Some(format!("{lhs} = {cond} ? {a_expr} : {b_expr};"));
    }

    None
}

fn convert_require_to_es_import(code: &str) -> Option<String> {
    let clean = code.trim_end_matches(';').trim();
    let rest = clean
        .strip_prefix("const ")
        .or_else(|| clean.strip_prefix("let "))
        .or_else(|| clean.strip_prefix("var "))?;
    let (lhs, rhs) = rest.split_once('=')?;
    let binding = lhs.trim();
    let rhs = rhs.trim();
    let after_req = rhs.strip_prefix("require(")?;
    let module_spec = after_req.strip_suffix(')')?.trim();
    if !((module_spec.starts_with('\'') && module_spec.ends_with('\''))
        || (module_spec.starts_with('"') && module_spec.ends_with('"')))
    {
        return None;
    }

    if let Some(inner) = binding.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        let specifiers: Vec<String> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|entry| {
                if let Some((orig, alias)) = entry.split_once(':') {
                    format!("{} as {}", orig.trim(), alias.trim())
                } else {
                    entry.to_owned()
                }
            })
            .collect();
        if specifiers.is_empty() {
            return None;
        }
        return Some(format!(
            "import {{ {} }} from {module_spec};",
            specifiers.join(", ")
        ));
    }

    if binding.is_empty() {
        return None;
    }
    Some(format!("import {binding} from {module_spec};"))
}

fn convert_add_optional_chaining(code: &str) -> Option<String> {
    // Pattern 1: guard chain `a && a.b && a.b.c` -> `a?.b?.c`
    if code.contains("&&") {
        let has_semi = code.ends_with(';');
        let clean = code.trim_end_matches(';').trim();
        let parts: Vec<&str> = clean.split("&&").map(str::trim).collect();
        if parts.len() >= 2 {
            let mut valid_chain = true;
            for window in parts.windows(2) {
                let prev = window[0];
                let next = window[1];
                if !next.starts_with(prev)
                    || !next[prev.len()..].starts_with('.') && !next[prev.len()..].starts_with('[')
                {
                    valid_chain = false;
                    break;
                }
            }
            if valid_chain && let Some(&longest) = parts.last() {
                let chained = convert_dots_to_optional(longest);
                if chained != longest {
                    let suffix = if has_semi { ";" } else { "" };
                    return Some(format!("{chained}{suffix}"));
                }
            }
        }
    }

    // Pattern 2: plain member access chain `user.profile.email` -> `user?.profile?.email`
    let converted = convert_dots_to_optional(code);
    if converted != code {
        Some(converted)
    } else {
        None
    }
}

fn convert_dots_to_optional(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(code.len() + 8);
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut i = 0_usize;

    while i < len {
        let ch = chars[i];
        if let Some(q) = quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '.'
            && i > 0
            && i + 1 < len
            && chars[i - 1] != '?'
            && chars[i - 1] != '.'
            && chars[i + 1] != '.'
            && (chars[i - 1].is_ascii_alphanumeric()
                || matches!(chars[i - 1], '_' | '$' | ')' | ']'))
            && (chars[i + 1].is_ascii_alphabetic() || matches!(chars[i + 1], '_' | '$'))
        {
            out.push('?');
            out.push('.');
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }

    out
}

// ---------------------------------------------------------------------------
// 4. Move Symbol Refactoring Planner
// ---------------------------------------------------------------------------

/// Updated file content for an importer whose import statement was rewritten by Move Symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveSymbolFileUpdate {
    pub file_path: String,
    pub updated_text: String,
}

/// Complete dry-run plan for moving a top-level symbol to another module and rewriting imports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveSymbolPlan {
    pub symbol_name: String,
    pub source_file: String,
    pub target_file: String,
    pub extracted_snippet: String,
    pub updated_source_text: String,
    pub target_append_text: String,
    pub importer_updates: Vec<MoveSymbolFileUpdate>,
}

/// Extracts top-level TS/JS or Rust symbol `symbol_name` from `source_text`, ensures `export` /
/// `pub` visibility, removes it from `source_text`, and rewrites matching imports in `importers`.
pub fn plan_move_symbol(
    source_file: &str,
    source_text: &str,
    symbol_name: &str,
    target_file: &str,
    importers: &[(String, String)],
) -> DcResult<MoveSymbolPlan> {
    let symbol = symbol_name.trim();
    if symbol.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Symbol name cannot be empty",
        ));
    }
    if source_file == target_file {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Target file must differ from source file",
        ));
    }

    let is_rust = source_file.ends_with(".rs") || target_file.ends_with(".rs");
    let lines: Vec<&str> = source_text.lines().collect();

    let (start_line, end_line) =
        find_top_level_symbol_lines(&lines, symbol, is_rust).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Top-level symbol '{symbol}' not found in '{source_file}'"),
            )
        })?;

    let raw_snippet = lines[start_line..=end_line].join("\n");
    let extracted_snippet = ensure_symbol_visibility(&raw_snippet, is_rust);

    // Build updated source text removing the moved symbol cleanly.
    let mut remaining_lines: Vec<String> = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        if idx >= start_line && idx <= end_line {
            continue;
        }
        // Collapse double blank lines left around removed declaration.
        if idx == end_line + 1
            && line.trim().is_empty()
            && remaining_lines.last().is_some_and(|l| l.trim().is_empty())
        {
            continue;
        }
        remaining_lines.push((*line).to_owned());
    }
    let mut updated_source_text = remaining_lines
        .join("\n")
        .trim_start_matches('\n')
        .to_owned();
    if source_text.ends_with('\n') && !updated_source_text.is_empty() {
        updated_source_text.push('\n');
    }

    // If remaining code in source still references the moved symbol, insert an import from target.
    if contains_identifier(&updated_source_text, symbol) {
        let import_line = if is_rust {
            let target_mod = rust_module_stem(target_file);
            format!("use crate::{target_mod}::{symbol};")
        } else {
            let rel = compute_relative_ts_import(source_file, target_file);
            format!("import {{ {symbol} }} from '{rel}';")
        };
        updated_source_text = if updated_source_text.is_empty() {
            format!("{import_line}\n")
        } else {
            format!("{import_line}\n{updated_source_text}")
        };
    }

    let target_append_text = format!("\n{extracted_snippet}\n");

    // Rewrite importers
    let mut importer_updates = Vec::new();
    for (importer_path, importer_text) in importers {
        let rewritten = if is_rust {
            rewrite_rust_importer(importer_text, source_file, target_file, symbol)
        } else {
            rewrite_ts_importer(importer_path, importer_text, target_file, symbol)
        };
        if rewritten != *importer_text {
            importer_updates.push(MoveSymbolFileUpdate {
                file_path: importer_path.clone(),
                updated_text: rewritten,
            });
        }
    }

    Ok(MoveSymbolPlan {
        symbol_name: symbol.to_owned(),
        source_file: source_file.to_owned(),
        target_file: target_file.to_owned(),
        extracted_snippet,
        updated_source_text,
        target_append_text,
        importer_updates,
    })
}

fn find_top_level_symbol_lines(
    lines: &[&str],
    symbol: &str,
    is_rust: bool,
) -> Option<(usize, usize)> {
    // Prefer genuine Tree-sitter AST bounds so braces in raw strings, regexes, or block comments
    // never corrupt symbol extraction.
    let lang = if is_rust {
        crate::LanguageId::Rust
    } else {
        crate::LanguageId::TypeScript
    };
    let joined = lines.join("\n");
    let tree = crate::ast::parse_syntax_tree(&joined, lang);
    if let Some(node) = tree
        .root
        .children
        .iter()
        .find(|n| n.name.as_deref() == Some(symbol))
    {
        let start_idx = node
            .start_line
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        let end_idx = node
            .end_line
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        return Some((start_idx, end_idx.max(start_idx)));
    }

    let mut brace_depth = 0_usize;

    for (idx, line) in lines.iter().enumerate() {
        if brace_depth == 0 && matches_symbol_declaration(line, symbol, is_rust) {
            let mut end_idx = idx;
            let mut local_depth = brace_delta_in_line(line);
            let mut saw_open_brace = line.contains('{');

            if saw_open_brace && local_depth == 0 {
                return Some((idx, idx));
            }
            if !saw_open_brace && line.trim_end().ends_with(';') {
                return Some((idx, idx));
            }

            while end_idx + 1 < lines.len() {
                end_idx += 1;
                let cur = lines[end_idx];
                if cur.contains('{') {
                    saw_open_brace = true;
                }
                local_depth += brace_delta_in_line(cur);
                if saw_open_brace && local_depth <= 0 {
                    return Some((idx, end_idx));
                }
                if !saw_open_brace && cur.trim_end().ends_with(';') {
                    return Some((idx, end_idx));
                }
            }
            return Some((idx, end_idx));
        }

        let delta = brace_delta_in_line(line);
        if delta >= 0 {
            brace_depth = brace_depth.saturating_add(delta as usize);
        } else {
            brace_depth = brace_depth.saturating_sub(delta.unsigned_abs());
        }
    }

    None
}

fn brace_delta_in_line(line: &str) -> isize {
    let mut delta = 0_isize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0_usize;

    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            break;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if ch == '{' {
            delta += 1;
        } else if ch == '}' {
            delta -= 1;
        }
        i += 1;
    }

    delta
}

fn matches_symbol_declaration(line: &str, symbol: &str, is_rust: bool) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") {
        return false;
    }

    let mut rest = trimmed;
    if is_rust {
        loop {
            rest = rest.trim_start();
            if let Some(after_pub) = rest.strip_prefix("pub") {
                if after_pub.starts_with('(')
                    && let Some(close) = after_pub.find(')')
                {
                    rest = &after_pub[close + 1..];
                    continue;
                }
                if after_pub.chars().next().is_some_and(char::is_whitespace) {
                    rest = after_pub;
                    continue;
                }
            }
            let mut stripped = false;
            for kw in ["async", "const", "unsafe"] {
                if let Some(after) = strip_word(rest, kw) {
                    // `const NAME:` is a const item, not a modifier before `fn`
                    if kw == "const" && !after.trim_start().starts_with("fn") {
                        break;
                    }
                    rest = after;
                    stripped = true;
                    break;
                }
            }
            if !stripped {
                break;
            }
        }
        for decl_kw in ["fn", "struct", "enum", "trait", "type", "const", "static"] {
            if let Some(after) = strip_word(rest, decl_kw) {
                return extract_leading_ident(after.trim_start()) == symbol;
            }
        }
        false
    } else {
        loop {
            rest = rest.trim_start();
            let mut stripped = false;
            for kw in ["export", "default", "declare", "abstract", "async"] {
                if let Some(after) = strip_word(rest, kw) {
                    rest = after;
                    stripped = true;
                    break;
                }
            }
            if !stripped {
                break;
            }
        }
        for decl_kw in [
            "function",
            "class",
            "interface",
            "type",
            "enum",
            "const",
            "let",
            "var",
        ] {
            if let Some(after) = strip_word(rest, decl_kw) {
                return extract_leading_ident(after.trim_start()) == symbol;
            }
        }
        false
    }
}

fn strip_word<'a>(input: &'a str, kw: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(kw)?;
    if rest.chars().next().is_some_and(char::is_whitespace) {
        Some(rest)
    } else {
        None
    }
}

fn extract_leading_ident(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
        .map_or(s.len(), |(idx, _)| idx);
    &s[..end]
}

fn ensure_symbol_visibility(snippet: &str, is_rust: bool) -> String {
    let trimmed = snippet.trim_start();
    if is_rust {
        if trimmed.starts_with("pub ") || trimmed.starts_with("pub(") {
            snippet.to_owned()
        } else {
            let lead_len = snippet.len() - trimmed.len();
            format!("{}pub {trimmed}", &snippet[..lead_len])
        }
    } else if trimmed.starts_with("export ") {
        snippet.to_owned()
    } else {
        let lead_len = snippet.len() - trimmed.len();
        format!("{}export {trimmed}", &snippet[..lead_len])
    }
}

fn contains_identifier(text: &str, ident: &str) -> bool {
    let mut start = 0_usize;
    while let Some(rel) = text[start..].find(ident) {
        let abs = start + rel;
        let end = abs + ident.len();
        let before_ok = abs == 0
            || !text[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
        let after_ok = end == text.len()
            || !text[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
        if before_ok && after_ok {
            return true;
        }
        start = end;
    }
    false
}

fn strip_ts_ext(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    for ext in [".tsx", ".ts", ".mts", ".cts", ".jsx", ".js", ".mjs", ".cjs"] {
        if let Some(stem) = normalized.strip_suffix(ext) {
            return stem.to_owned();
        }
    }
    normalized
}

fn compute_relative_ts_import(from_file: &str, to_file: &str) -> String {
    let from_norm = from_file.replace('\\', "/");
    let to_no_ext = strip_ts_ext(to_file);

    let from_parts: Vec<&str> = from_norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let from_dir = if from_parts.len() > 1 {
        &from_parts[..from_parts.len() - 1]
    } else {
        &[][..]
    };
    let to_parts: Vec<&str> = to_no_ext
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();

    let mut common = 0_usize;
    while common < from_dir.len() && common < to_parts.len() && from_dir[common] == to_parts[common]
    {
        common += 1;
    }

    let up_count = from_dir.len().saturating_sub(common);
    let mut rel_parts: Vec<String> = Vec::new();
    if up_count == 0 {
        rel_parts.push(".".to_owned());
    } else {
        for _ in 0..up_count {
            rel_parts.push("..".to_owned());
        }
    }
    for part in &to_parts[common..] {
        rel_parts.push((*part).to_owned());
    }
    rel_parts.join("/")
}

fn rust_module_stem(file_path: &str) -> String {
    Path::new(file_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module")
        .to_owned()
}

fn rewrite_ts_importer(
    importer_path: &str,
    importer_text: &str,
    target_file: &str,
    symbol: &str,
) -> String {
    let new_spec = compute_relative_ts_import(importer_path, target_file);
    let mut out_lines: Vec<String> = Vec::new();

    for line in importer_text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("import ")
            && let (Some(brace_open), Some(brace_close), Some(from_idx)) =
                (trimmed.find('{'), trimmed.find('}'), trimmed.find(" from "))
            && brace_open < brace_close
            && brace_close < from_idx
        {
            let inner = &trimmed[brace_open + 1..brace_close];
            let items: Vec<&str> = inner
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();

            let mut matched_item: Option<&str> = None;
            let mut remaining: Vec<&str> = Vec::new();
            for item in items {
                let imported_name = item.split_whitespace().next().unwrap_or("");
                if imported_name == symbol {
                    matched_item = Some(item);
                } else {
                    remaining.push(item);
                }
            }

            if let Some(moved) = matched_item {
                let after_from = trimmed[from_idx + 6..].trim();
                let quote = if after_from.starts_with('"') {
                    '"'
                } else {
                    '\''
                };
                let has_semi = trimmed.ends_with(';');
                let semi = if has_semi { ";" } else { "" };

                if remaining.is_empty() {
                    out_lines.push(format!(
                        "import {{ {moved} }} from {quote}{new_spec}{quote}{semi}"
                    ));
                } else {
                    let old_tail = &trimmed[from_idx..];
                    out_lines.push(format!("import {{ {} }}{old_tail}", remaining.join(", ")));
                    out_lines.push(format!(
                        "import {{ {moved} }} from {quote}{new_spec}{quote}{semi}"
                    ));
                }
                continue;
            }
        }
        out_lines.push(line.to_owned());
    }

    let mut result = out_lines.join("\n");
    if importer_text.ends_with('\n') && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn rewrite_rust_importer(
    importer_text: &str,
    source_file: &str,
    target_file: &str,
    symbol: &str,
) -> String {
    let source_mod = rust_module_stem(source_file);
    let target_mod = rust_module_stem(target_file);
    let mut out_lines: Vec<String> = Vec::new();

    for line in importer_text.lines() {
        let trimmed = line.trim();
        let needle_single = format!("::{source_mod}::{symbol};");
        if trimmed.starts_with("use ") && trimmed.contains(&needle_single) {
            out_lines.push(line.replace(&needle_single, &format!("::{target_mod}::{symbol};")));
            continue;
        }
        let needle_group = format!("::{source_mod}::{{");
        if trimmed.starts_with("use ")
            && let Some(group_pos) = trimmed.find(&needle_group)
            && let Some(close_brace) = trimmed[group_pos..].find('}')
        {
            let prefix = &trimmed[..group_pos];
            let list_start = group_pos + needle_group.len();
            let list_end = group_pos + close_brace;
            let items: Vec<&str> = trimmed[list_start..list_end]
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();

            if items.contains(&symbol) {
                let remaining: Vec<&str> = items.into_iter().filter(|&s| s != symbol).collect();
                if remaining.is_empty() {
                    out_lines.push(format!("{prefix}::{target_mod}::{symbol};"));
                } else {
                    out_lines.push(format!(
                        "{prefix}::{source_mod}::{{{}}};",
                        remaining.join(", ")
                    ));
                    out_lines.push(format!("{prefix}::{target_mod}::{symbol};"));
                }
                continue;
            }
        }
        out_lines.push(line.to_owned());
    }

    let mut result = out_lines.join("\n");
    if importer_text.ends_with('\n') && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_legend() -> SemanticTokenLegend {
        SemanticTokenLegend {
            token_types: vec![
                "namespace".to_owned(),
                "function".to_owned(),
                "parameter".to_owned(),
                "property".to_owned(),
                "variable".to_owned(),
            ],
            token_modifiers: vec![
                "declaration".to_owned(),
                "readonly".to_owned(),
                "deprecated".to_owned(),
                "async".to_owned(),
            ],
        }
    }

    #[test]
    fn decodes_semantic_tokens_and_applies_deltas() {
        let legend = sample_legend();
        // Token 0: line 0, col 9, len 7, function (1), declaration|async (0b1001 = 9)
        // Token 1: line 0, col 17 (deltaStart 8), len 4, parameter (2), readonly (0b0010 = 2)
        // Token 2: line 2 (deltaLine 2), col 4, len 6, property (3), deprecated (0b0100 = 4)
        let raw = vec![0, 9, 7, 1, 9, 0, 8, 4, 2, 2, 2, 4, 6, 3, 4];
        let decoded = decode_semantic_tokens_data(&raw, &legend);

        assert_eq!(decoded.len(), 3);
        assert_eq!(decoded[0].line, 0);
        assert_eq!(decoded[0].start_col, 9);
        assert_eq!(decoded[0].length, 7);
        assert_eq!(decoded[0].token_type, SemanticTokenType::Function);
        assert_eq!(
            decoded[0].modifiers,
            vec![
                SemanticTokenModifier::Declaration,
                SemanticTokenModifier::Async
            ]
        );
        assert_eq!(decoded[1].line, 0);
        assert_eq!(decoded[1].start_col, 17);
        assert_eq!(decoded[1].token_type, SemanticTokenType::Parameter);
        assert_eq!(decoded[1].modifiers, vec![SemanticTokenModifier::Readonly]);
        assert_eq!(decoded[2].line, 2);
        assert_eq!(decoded[2].start_col, 4);
        assert_eq!(decoded[2].token_type, SemanticTokenType::Property);
        assert_eq!(
            decoded[2].modifiers,
            vec![SemanticTokenModifier::Deprecated]
        );

        // Apply delta replacing token 1 with a variable token
        let updated = apply_semantic_tokens_delta(
            &raw,
            &[SemanticTokensEdit {
                start: 5,
                delete_count: 5,
                data: vec![0, 10, 5, 4, 2],
            }],
        );
        let decoded_after = decode_semantic_tokens_data(&updated, &legend);
        assert_eq!(decoded_after.len(), 3);
        assert_eq!(decoded_after[1].start_col, 19);
        assert_eq!(decoded_after[1].token_type, SemanticTokenType::Variable);
    }

    #[test]
    fn merges_semantic_tokens_over_syntax_spans_without_overlap() {
        let syntax = vec![
            HighlightSpan {
                start_col: 0,
                end_col: 5,
                token_kind: TokenKind::Keyword,
            },
            HighlightSpan {
                start_col: 6,
                end_col: 18,
                token_kind: TokenKind::Property,
            },
        ];
        let semantic = vec![SemanticTokenSpan {
            line: 0,
            start_col: 10,
            length: 5,
            token_type: SemanticTokenType::Parameter,
            modifiers: vec![SemanticTokenModifier::Readonly],
        }];

        let merged = merge_semantic_over_syntax(&syntax, &semantic, 0);
        assert_eq!(merged.len(), 4);
        assert_eq!(merged[0].start_col, 0);
        assert_eq!(merged[0].end_col, 5);
        assert_eq!(merged[0].semantic_type, None);

        assert_eq!(merged[1].start_col, 6);
        assert_eq!(merged[1].end_col, 10);
        assert_eq!(merged[1].syntax_kind, TokenKind::Property);
        assert_eq!(merged[1].semantic_type, None);

        assert_eq!(merged[2].start_col, 10);
        assert_eq!(merged[2].end_col, 15);
        assert_eq!(merged[2].semantic_type, Some(SemanticTokenType::Parameter));
        assert_eq!(merged[2].modifiers, vec![SemanticTokenModifier::Readonly]);

        assert_eq!(merged[3].start_col, 15);
        assert_eq!(merged[3].end_col, 18);
        assert_eq!(merged[3].semantic_type, None);

        // Verify strict non-overlapping ordering
        for pair in merged.windows(2) {
            assert!(pair[0].end_col <= pair[1].start_col);
        }
    }

    #[test]
    fn completion_frecency_scorer_promotes_recent_exact_and_camelcase_matches() {
        let mut scorer = CompletionFrecencyScorer::new();
        scorer.record_selection("typescript", "computeSemanticScore");
        scorer.record_selection("typescript", "computeSemanticScore");

        let candidates = vec![
            CompletionCandidate {
                label: "calculateSum".to_owned(),
                filter_text: None,
                sort_text: Some("0001".to_owned()),
                kind: Some("function".to_owned()),
                scope_distance: Some(2),
                matches_expected_type: false,
                preselect: false,
                deprecated: false,
            },
            CompletionCandidate {
                label: "computeSemanticScore".to_owned(),
                filter_text: None,
                sort_text: Some("0005".to_owned()),
                kind: Some("function".to_owned()),
                scope_distance: Some(0),
                matches_expected_type: true,
                preselect: false,
                deprecated: false,
            },
            CompletionCandidate::new("createSession"),
        ];

        let ranked = scorer.rank_candidates("typescript", "cSS", &candidates);
        assert_eq!(ranked[0].candidate.label, "computeSemanticScore");
        assert!(ranked[0].score > ranked[1].score);
        assert_eq!(ranked[0].match_indices, vec![0, 7, 15]);
    }

    #[test]
    fn completion_scorer_enforces_case_sensitivity_match_indices_and_disk_persistence() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let mut scorer = CompletionFrecencyScorer::new();
        scorer.record_selection("typescript", "UserService");
        scorer.record_selection("typescript", "UserService");
        scorer.save_to_dir(dir.path()).expect("save frecency");

        let reloaded = CompletionFrecencyScorer::load_from_dir(dir.path());
        assert_eq!(
            reloaded.entry("typescript", "UserService").map(|e| e.count),
            Some(2)
        );

        let candidates = vec![
            CompletionCandidate::new("userService"),
            CompletionCandidate::new("UserService"),
            CompletionCandidate::new("get_user_service"),
        ];

        // FirstLetter: 'Us' matches 'UserService' (capital U), rejects 'userService'
        let first_letter = reloaded.rank_candidates_with_options(
            "typescript",
            "Us",
            &candidates,
            CompletionCaseSensitivity::FirstLetter,
            true,
        );
        assert_eq!(first_letter.len(), 1);
        assert_eq!(first_letter[0].candidate.label, "UserService");
        assert_eq!(first_letter[0].match_indices, vec![0, 1]);

        // All: 'uS' requires exact case on every char
        let all_case = reloaded.rank_candidates_with_options(
            "typescript",
            "uS",
            &candidates,
            CompletionCaseSensitivity::All,
            true,
        );
        assert_eq!(all_case.len(), 1);
        assert_eq!(all_case[0].candidate.label, "userService");
        assert_eq!(all_case[0].match_indices, vec![0, 4]);

        // None: matches all three including snake_case middle/acronym
        let none_case = reloaded.rank_candidates_with_options(
            "typescript",
            "us",
            &candidates,
            CompletionCaseSensitivity::None,
            true,
        );
        assert_eq!(none_case.len(), 3);
        assert_eq!(none_case[0].candidate.label, "UserService");
    }

    #[test]
    fn converts_all_seven_syntax_refactoring_kinds() {
        let r1 = convert_syntax(
            "return fetchUser(id).then((user) => user.name);",
            SyntaxConvertKind::PromiseThenToAsyncAwait,
        )
        .expect("promise to async/await");
        assert!(r1.converted.contains("const user = await fetchUser(id);"));
        assert!(r1.converted.contains("return user.name;"));

        let r2 = convert_syntax(
            "const user = await fetchUser(id);\nreturn user.name;",
            SyntaxConvertKind::AsyncAwaitToPromiseThen,
        )
        .expect("async/await to promise");
        assert_eq!(
            r2.converted,
            "return fetchUser(id).then((user) => user.name);"
        );

        let r3 = convert_syntax(
            "for (const item of items) {\n  if (item.active) {\n    names.push(item.name);\n  }\n}",
            SyntaxConvertKind::ForLoopToMapFilter,
        )
        .expect("for loop to map/filter");
        assert_eq!(
            r3.converted,
            "const names = items.filter((item) => item.active).map((item) => item.name);"
        );

        let r4 = convert_syntax(
            r#"const msg = "Hello, " + user.name + "!";"#,
            SyntaxConvertKind::ConcatToTemplateLiteral,
        )
        .expect("concat to template literal");
        assert_eq!(r4.converted, "const msg = `Hello, ${user.name}!`;");

        let r5 = convert_syntax(
            "if (isAdmin) { return 'full'; } else { return 'limited'; }",
            SyntaxConvertKind::IfElseToTernary,
        )
        .expect("if/else to ternary");
        assert_eq!(r5.converted, "return isAdmin ? 'full' : 'limited';");

        let r6 = convert_syntax(
            "const { readFile, writeFile: save } = require('node:fs');",
            SyntaxConvertKind::RequireToEsImport,
        )
        .expect("require to es import");
        assert_eq!(
            r6.converted,
            "import { readFile, writeFile as save } from 'node:fs';"
        );

        let r7 = convert_syntax(
            "user && user.profile && user.profile.email",
            SyntaxConvertKind::AddOptionalChaining,
        )
        .expect("optional chaining");
        assert_eq!(r7.converted, "user?.profile?.email");
    }

    #[test]
    fn plans_move_symbol_for_typescript_and_rust_updating_importers() {
        let source_ts = r#"export function helperA() {
  return 1;
}

function formatPrice(cents: number): string {
  return `$${(cents / 100).toFixed(2)}`;
}
"#;
        let importer_a =
            "import { helperA, formatPrice } from './utils';\nconsole.log(formatPrice(500));\n";
        let importer_b =
            "import { formatPrice } from '../utils';\nexport const p = formatPrice(100);\n";

        let plan = plan_move_symbol(
            "src/utils.ts",
            source_ts,
            "formatPrice",
            "src/money/format.ts",
            &[
                ("src/app.ts".to_owned(), importer_a.to_owned()),
                ("src/views/cart.ts".to_owned(), importer_b.to_owned()),
            ],
        )
        .expect("ts move plan");

        assert!(
            plan.extracted_snippet
                .starts_with("export function formatPrice")
        );
        assert!(!plan.updated_source_text.contains("function formatPrice"));
        assert_eq!(plan.importer_updates.len(), 2);
        assert!(
            plan.importer_updates[0]
                .updated_text
                .contains("import { helperA } from './utils';")
        );
        assert!(
            plan.importer_updates[0]
                .updated_text
                .contains("import { formatPrice } from './money/format';")
        );
        assert!(
            plan.importer_updates[1]
                .updated_text
                .contains("import { formatPrice } from '../money/format';")
        );

        // Rust move symbol test
        let source_rs =
            "fn compute_tax(amount: u64) -> u64 {\n    amount / 10\n}\n\npub fn keep_me() {}\n";
        let importer_rs = "use crate::billing::{keep_me, compute_tax};\n";
        let rust_plan = plan_move_symbol(
            "src/billing.rs",
            source_rs,
            "compute_tax",
            "src/tax.rs",
            &[("src/main.rs".to_owned(), importer_rs.to_owned())],
        )
        .expect("rust move plan");

        assert!(
            rust_plan
                .extracted_snippet
                .starts_with("pub fn compute_tax")
        );
        assert_eq!(rust_plan.importer_updates.len(), 1);
        assert!(
            rust_plan.importer_updates[0]
                .updated_text
                .contains("use crate::billing::{keep_me};")
        );
        assert!(
            rust_plan.importer_updates[0]
                .updated_text
                .contains("use crate::tax::compute_tax;")
        );
    }
}
