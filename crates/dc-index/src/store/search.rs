use super::WorkspaceIndexStore;
use super::schema::{map_sqlite_err, row_to_file_record};
use crate::models::{
    CssVariableRecord, FullTextQueryHit, ImportEdgeRecord, IndexedFileRecord, IndexedSymbol,
    SymbolQueryHit,
};
use crate::parser::normalize_rel_path;
use dc_core::DcResult;
use rusqlite::params;

impl WorkspaceIndexStore {
    /// Searches indexed file paths using case-insensitive substring and subsequence scoring.
    pub fn search_files(&self, query: &str, limit: usize) -> DcResult<Vec<IndexedFileRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                     FROM files
                     ORDER BY rel_path ASC
                     LIMIT ?1",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let rows = stmt
                .query_map(
                    params![i64::try_from(limit).unwrap_or(i64::MAX)],
                    row_to_file_record,
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
            }
            return Ok(out);
        }

        let like_pattern = format!("%{}%", escape_like(&q));
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                 FROM files
                 WHERE lower(rel_path) LIKE ?1 ESCAPE '\\'
                 ORDER BY rel_path ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(params![&like_pattern], row_to_file_record)
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut scored: Vec<(f64, IndexedFileRecord)> = Vec::new();
        for row in rows {
            let rec = row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let score = score_path_match(&rec.rel_path, &q);
            scored.push((score, rec));
        }

        // Fall back to subsequence fuzzy matching when direct substring returned nothing.
        if scored.is_empty() {
            let mut all_stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                     FROM files",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let all_rows = all_stmt
                .query_map([], row_to_file_record)
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            for row in all_rows {
                let rec = row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
                if let Some(score) = subsequence_score(&rec.rel_path.to_ascii_lowercase(), &q) {
                    scored.push((score, rec));
                }
            }
        }

        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.rel_path.len().cmp(&b.1.rel_path.len()))
                .then_with(|| a.1.rel_path.cmp(&b.1.rel_path))
        });
        scored.truncate(limit);
        Ok(scored.into_iter().map(|(_, rec)| rec).collect())
    }

    /// Searches indexed AST/source symbols by name with exact/prefix/camelCase ranking.
    pub fn search_symbols(&self, query: &str, limit: usize) -> DcResult<Vec<SymbolQueryHit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let q = query.trim();
        if q.is_empty() {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT rel_path, name, kind, container, signature, line, column, exported
                     FROM symbols
                     ORDER BY exported DESC, name ASC, rel_path ASC
                     LIMIT ?1",
                )
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let rows = stmt
                .query_map(params![i64::try_from(limit).unwrap_or(i64::MAX)], |row| {
                    Ok(SymbolQueryHit {
                        rel_path: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        container: row.get(3)?,
                        signature: row.get(4)?,
                        line: row.get(5)?,
                        column: row.get(6)?,
                        exported: row.get::<_, i64>(7)? != 0,
                        score: 1.0,
                    })
                })
                .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
            }
            return Ok(out);
        }

        let q_lower = q.to_ascii_lowercase();
        // Subsequence LIKE pattern (`%w%f%s%`) allows CamelCase initials (`"WFS"` -> `WorkspaceFileStore`),
        // prefix, and substring matches to pass SQL pre-filtering before exact scoring.
        let like_pattern = build_subsequence_like_pattern(&q_lower);
        let candidate_limit = i64::try_from(limit.saturating_mul(50).max(1000)).unwrap_or(5000);

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, name, kind, container, signature, line, column, exported
                 FROM symbols
                 WHERE lower(name) LIKE ?1 ESCAPE '\\'
                 LIMIT ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(params![&like_pattern, candidate_limit], |row| {
                let rel_path: String = row.get(0)?;
                let name: String = row.get(1)?;
                let kind: String = row.get(2)?;
                let container: Option<String> = row.get(3)?;
                let signature: String = row.get(4)?;
                let line: u32 = row.get(5)?;
                let column: u32 = row.get(6)?;
                let exported: bool = row.get::<_, i64>(7)? != 0;
                Ok(SymbolQueryHit {
                    rel_path,
                    name,
                    kind,
                    container,
                    signature,
                    line,
                    column,
                    exported,
                    score: 0.0,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut hits = Vec::new();
        for row in rows {
            let mut hit = row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let score = score_symbol_match(&hit.name, q, &q_lower, hit.exported);
            if score > 0.0 {
                hit.score = score;
                hits.push(hit);
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.rel_path.cmp(&b.rel_path))
                .then_with(|| a.line.cmp(&b.line))
        });
        hits.truncate(limit);
        Ok(hits)
    }

    /// Executes a ranked full-text search using SQLite FTS5 (`files_fts`).
    pub fn search_fulltext(&self, query: &str, limit: usize) -> DcResult<Vec<FullTextQueryHit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let terms = tokenize_fts_terms(query);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let fts_expr = terms
            .iter()
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");

        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT fts.rel_path, f.language, fts.content, bm25(files_fts) AS rank
                 FROM files_fts fts
                 JOIN files f ON f.rel_path = fts.rel_path
                 WHERE files_fts MATCH ?1
                 ORDER BY rank ASC, fts.rel_path ASC
                 LIMIT ?2",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map(
                params![&fts_expr, i64::try_from(limit).unwrap_or(i64::MAX)],
                |row| {
                    let rel_path: String = row.get(0)?;
                    let language: String = row.get(1)?;
                    let content: String = row.get(2)?;
                    let rank: f64 = row.get(3)?;
                    Ok((rel_path, language, content, rank))
                },
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let lower_terms: Vec<String> = terms.iter().map(|t| t.to_ascii_lowercase()).collect();
        let mut hits = Vec::new();
        for row in rows {
            let (rel_path, language, content, rank) =
                row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
            let (line, snippet) = find_first_matching_line(&content, &lower_terms);
            let score = (-rank).max(0.0) + 1.0;
            hits.push(FullTextQueryHit {
                rel_path,
                language,
                line,
                snippet,
                score,
            });
        }
        Ok(hits)
    }

    /// Lists all indexed import/export/module edges ordered deterministically.
    pub fn list_imports(&self) -> DcResult<Vec<ImportEdgeRecord>> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT source_path, specifier, kind, line, imported_names_json
                 FROM imports
                 ORDER BY source_path ASC, line ASC, specifier ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let rows = stmt
            .query_map([], |row| {
                let source_path: String = row.get(0)?;
                let specifier: String = row.get(1)?;
                let kind: String = row.get(2)?;
                let line: u32 = row.get(3)?;
                let names_json: String = row.get(4)?;
                let imported_names: Vec<String> =
                    serde_json::from_str(&names_json).unwrap_or_default();
                Ok(ImportEdgeRecord {
                    source_path,
                    specifier,
                    kind,
                    line,
                    imported_names,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Lists all indexed file records ordered by `rel_path`.
    pub fn list_files(&self) -> DcResult<Vec<IndexedFileRecord>> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, language, size_bytes, mtime_secs, content_hash, line_count, last_indexed_at
                 FROM files
                 ORDER BY rel_path ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map([], row_to_file_record)
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Lists all symbols extracted for a specific normalized relative path.
    pub fn list_symbols_for_file(&self, rel_path: &str) -> DcResult<Vec<IndexedSymbol>> {
        let norm = normalize_rel_path(rel_path);
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT rel_path, name, kind, container, signature, line, column, exported
                 FROM symbols
                 WHERE rel_path = ?1
                 ORDER BY line ASC, column ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(params![&norm], |row| {
                Ok(IndexedSymbol {
                    rel_path: row.get(0)?,
                    name: row.get(1)?,
                    kind: row.get(2)?,
                    container: row.get(3)?,
                    signature: row.get(4)?,
                    line: row.get(5)?,
                    column: row.get(6)?,
                    exported: row.get::<_, i64>(7)? != 0,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Finds all definitions of a CSS custom property (accepts `--name` or `name`).
    pub fn find_css_variable(&self, name: &str) -> DcResult<Vec<CssVariableRecord>> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let normalized = if trimmed.starts_with("--") {
            trimmed.to_string()
        } else {
            format!("--{trimmed}")
        };
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT name, value, rel_path, line, selector
                 FROM css_vars
                 WHERE name = ?1
                 ORDER BY rel_path ASC, line ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map(params![&normalized], |row| {
                Ok(CssVariableRecord {
                    name: row.get(0)?,
                    value: row.get(1)?,
                    rel_path: row.get(2)?,
                    line: row.get(3)?,
                    selector: row.get(4)?,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }

    /// Lists all indexed CSS custom property definitions across the workspace.
    pub fn list_css_variables(&self) -> DcResult<Vec<CssVariableRecord>> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT name, value, rel_path, line, selector
                 FROM css_vars
                 ORDER BY name ASC, rel_path ASC, line ASC",
            )
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CssVariableRecord {
                    name: row.get(0)?,
                    value: row.get(1)?,
                    rel_path: row.get(2)?,
                    line: row.get(3)?,
                    selector: row.get(4)?,
                })
            })
            .map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| map_sqlite_err(err, self.db_path.as_deref()))?);
        }
        Ok(out)
    }
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn score_path_match(rel_path: &str, query_lower: &str) -> f64 {
    let lower = rel_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    if file_name == query_lower {
        return 100.0;
    }
    if file_name.starts_with(query_lower) {
        return 85.0;
    }
    if file_name.contains(query_lower) {
        return 70.0;
    }
    if lower.starts_with(query_lower) {
        return 60.0;
    }
    50.0
}

fn subsequence_score(haystack: &str, needle: &str) -> Option<f64> {
    let mut needle_chars = needle.chars();
    let mut target = needle_chars.next()?;
    let mut matched = 0usize;
    let mut first_idx: Option<usize> = None;
    for (idx, ch) in haystack.chars().enumerate() {
        if ch == target {
            if first_idx.is_none() {
                first_idx = Some(idx);
            }
            matched += 1;
            match needle_chars.next() {
                Some(next) => target = next,
                None => {
                    let span = idx.saturating_sub(first_idx.unwrap_or(0)) + 1;
                    let compactness = matched as f64 / span.max(1) as f64;
                    return Some(20.0 + compactness * 20.0);
                }
            }
        }
    }
    None
}

fn build_subsequence_like_pattern(query_lower: &str) -> String {
    let mut pattern = String::with_capacity(query_lower.len() * 2 + 2);
    pattern.push('%');
    for ch in query_lower.chars().take(12) {
        match ch {
            '%' | '_' | '\\' => {
                pattern.push('\\');
                pattern.push(ch);
            }
            other => pattern.push(other),
        }
        pattern.push('%');
    }
    pattern
}

fn extract_camel_and_snake_initials(name: &str) -> String {
    let mut initials = String::new();
    let mut prev_sep = true;
    for ch in name.chars() {
        if ch == '_' || ch == '-' || ch == '$' {
            prev_sep = true;
            continue;
        }
        if prev_sep || ch.is_ascii_uppercase() {
            initials.push(ch.to_ascii_lowercase());
        }
        prev_sep = false;
    }
    initials
}

fn is_ordered_subsequence(haystack: &str, needle: &str) -> bool {
    let mut needle_chars = needle.chars();
    let Some(mut cur) = needle_chars.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == cur {
            if let Some(next) = needle_chars.next() {
                cur = next;
            } else {
                return true;
            }
        }
    }
    false
}

fn score_symbol_match(name: &str, query_raw: &str, query_lower: &str, exported: bool) -> f64 {
    let name_lower = name.to_ascii_lowercase();
    let initials = extract_camel_and_snake_initials(name);
    let base = if name == query_raw {
        100.0
    } else if name_lower == query_lower {
        95.0
    } else if name.starts_with(query_raw) {
        85.0
    } else if name_lower.starts_with(query_lower) {
        80.0
    } else if !initials.is_empty() && initials == query_lower {
        78.0
    } else if !initials.is_empty() && initials.starts_with(query_lower) {
        72.0
    } else if name_lower.contains(query_lower) {
        60.0
    } else if is_ordered_subsequence(&initials, query_lower) {
        50.0
    } else if is_ordered_subsequence(&name_lower, query_lower) {
        30.0
    } else {
        return 0.0;
    };
    let export_boost = if exported { 5.0 } else { 0.0 };
    let brevity = 1.0 / (name.len().max(1) as f64);
    base + export_boost + brevity
}

pub(super) fn tokenize_fts_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    for ch in query.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            current.push(ch);
        } else if !current.is_empty() {
            terms.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

fn find_first_matching_line(content: &str, lower_terms: &[String]) -> (u32, String) {
    for (idx, line) in content.lines().enumerate() {
        let lower_line = line.to_ascii_lowercase();
        if lower_terms.iter().any(|t| lower_line.contains(t.as_str())) {
            let trimmed = line.trim();
            let snippet = if trimmed.chars().count() <= 200 {
                trimmed.to_string()
            } else {
                let mut s: String = trimmed.chars().take(197).collect();
                s.push_str("...");
                s
            };
            return (u32::try_from(idx + 1).unwrap_or(u32::MAX), snippet);
        }
    }
    let fallback = content.lines().next().unwrap_or("").trim().to_string();
    (1, fallback)
}
