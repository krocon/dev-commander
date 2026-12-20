use super::*;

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

pub(super) const fn default_true() -> bool {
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

pub(super) fn char_matches(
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
pub(super) fn match_completion_query(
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

pub(super) fn match_camel_or_snake_indices(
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
