use crate::models::{
    CodeCloneGroup, CodeCloneInstance, DeadCodeIssue, DeadCodeIssueKind, FileMetricsSummary,
    FunctionComplexityMetric,
};
use crate::parser::{
    collect_workspace_text_files, count_brace_delta, detect_language, extract_imports,
    extract_symbols, normalize_rel_path, rust_char_literal_end, strip_c_style_comments_line,
};
use dc_core::DcResult;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

/// Computes line statistics, function cyclomatic/cognitive complexity, and Maintainability Index.
pub fn analyze_file_metrics(rel_path: &str, text: &str) -> FileMetricsSummary {
    let norm_path = normalize_rel_path(rel_path);
    let language = detect_language(&norm_path).to_string();
    let is_rust = language == "rust";
    let is_sql = language == "sql";

    let (total_lines, sloc, comment_lines, blank_lines) =
        compute_line_counts(text, is_rust, is_sql);
    let class_count = count_type_declarations(text, &language);
    let functions = match language.as_str() {
        "typescript" | "javascript" => extract_brace_function_metrics(text, false),
        "rust" => extract_brace_function_metrics(text, true),
        "sql" => extract_sql_function_metrics(text),
        _ => Vec::new(),
    };

    let function_count = u32::try_from(functions.len()).unwrap_or(u32::MAX);
    let (avg_cyclomatic, max_cyclomatic, avg_cognitive, max_cognitive, total_cyclomatic) =
        if functions.is_empty() {
            (0.0, 0, 0.0, 0, 1u32)
        } else {
            let sum_cyc: u32 = functions.iter().map(|f| f.cyclomatic_complexity).sum();
            let max_cyc = functions
                .iter()
                .map(|f| f.cyclomatic_complexity)
                .max()
                .unwrap_or(0);
            let sum_cog: u32 = functions.iter().map(|f| f.cognitive_complexity).sum();
            let max_cog = functions
                .iter()
                .map(|f| f.cognitive_complexity)
                .max()
                .unwrap_or(0);
            let count_f = functions.len() as f64;
            (
                round2(f64::from(sum_cyc) / count_f),
                max_cyc,
                round2(f64::from(sum_cog) / count_f),
                max_cog,
                sum_cyc.max(1),
            )
        };

    let maintainability_index =
        compute_maintainability_index(text, &language, sloc, total_cyclomatic);

    FileMetricsSummary {
        rel_path: norm_path,
        language,
        total_lines,
        sloc,
        comment_lines,
        blank_lines,
        class_count,
        function_count,
        avg_cyclomatic,
        max_cyclomatic,
        avg_cognitive,
        max_cognitive,
        maintainability_index,
        functions,
    }
}

/// Analyzes metrics for all readable source files inside `root` (respecting `.gitignore`).
pub fn analyze_workspace_metrics(root: &Path) -> DcResult<Vec<FileMetricsSummary>> {
    let files = collect_workspace_text_files(root)?;
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8))
        .unwrap_or(4)
        .min(files.len().max(1));

    let source_files: Vec<(String, String)> = files
        .into_iter()
        .filter(|(rel, _)| {
            matches!(
                detect_language(rel),
                "typescript" | "javascript" | "rust" | "sql"
            )
        })
        .collect();

    if source_files.is_empty() {
        return Ok(Vec::new());
    }

    let chunk_size = source_files.len().div_ceil(worker_count);
    let mut results: Vec<FileMetricsSummary> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for chunk in source_files.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                chunk
                    .iter()
                    .map(|(rel, content)| analyze_file_metrics(rel, content))
                    .collect::<Vec<_>>()
            }));
        }
        let mut merged = Vec::with_capacity(source_files.len());
        for handle in handles {
            if let Ok(part) = handle.join() {
                merged.extend(part);
            }
        }
        merged
    });

    results.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(results)
}

/// Detects Type-1 (exact) and Type-2 (normalized identifier & literal) duplicate code blocks
/// across `files` using rolling hashes over comment-/whitespace-free token streams.
pub fn detect_code_clones(files: &[(String, String)], min_tokens: usize) -> Vec<CodeCloneGroup> {
    let window = min_tokens.max(5);
    let tokenized: Vec<(String, Vec<CloneToken>, Vec<String>)> = files
        .iter()
        .map(|(path, text)| {
            let norm_path = normalize_rel_path(path);
            let lang = detect_language(&norm_path);
            let tokens = tokenize_for_clones(text, lang);
            let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
            (norm_path, tokens, lines)
        })
        .collect();

    // Rolling hash over normalized tokens of length `window`.
    const BASE: u64 = 1_000_003;
    let mut base_pow: u64 = 1;
    for _ in 1..window {
        base_pow = base_pow.wrapping_mul(BASE);
    }

    let mut buckets: HashMap<u64, Vec<(usize, usize)>> = HashMap::new();
    let mut token_hashes: Vec<Vec<u64>> = Vec::with_capacity(tokenized.len());

    for (file_idx, (_, tokens, _)) in tokenized.iter().enumerate() {
        let hashes: Vec<u64> = tokens.iter().map(|t| fnv1a_64(t.norm.as_bytes())).collect();
        if hashes.len() >= window {
            let mut h: u64 = 0;
            for &val in &hashes[..window] {
                h = h.wrapping_mul(BASE).wrapping_add(val);
            }
            buckets.entry(h).or_default().push((file_idx, 0));

            for start in 1..=(hashes.len() - window) {
                let outgoing = hashes[start - 1].wrapping_mul(base_pow);
                h = h
                    .wrapping_sub(outgoing)
                    .wrapping_mul(BASE)
                    .wrapping_add(hashes[start + window - 1]);
                buckets.entry(h).or_default().push((file_idx, start));
            }
        }
        token_hashes.push(hashes);
    }

    // Track covered `(file_idx, start_tok..end_tok)` ranges so shifted windows are collapsed.
    let mut covered_spans: Vec<Vec<(usize, usize)>> = vec![Vec::new(); tokenized.len()];
    let mut raw_groups: Vec<CodeCloneGroup> = Vec::new();

    // Sort bucket keys deterministically by earliest (file_idx, start) occurrence.
    let mut candidate_buckets: Vec<Vec<(usize, usize)>> =
        buckets.into_values().filter(|occ| occ.len() >= 2).collect();
    candidate_buckets.sort_by(|a, b| a.first().cmp(&b.first()));

    for occurrences in candidate_buckets {
        // Partition bucket by exact normalized token sequence to eliminate hash collisions.
        let mut sub_groups: Vec<Vec<(usize, usize)>> = Vec::new();
        for &(f_idx, start) in &occurrences {
            let slice = &tokenized[f_idx].1[start..start + window];
            if let Some(group) = sub_groups.iter_mut().find(|g| {
                let (gf, gs) = g[0];
                norm_slices_equal(&tokenized[gf].1[gs..gs + window], slice)
            }) {
                // Prevent overlapping matches within the same file.
                let overlaps_same_file = group
                    .iter()
                    .any(|&(ef, es)| ef == f_idx && es.abs_diff(start) < window);
                if !overlaps_same_file {
                    group.push((f_idx, start));
                }
            } else {
                sub_groups.push(vec![(f_idx, start)]);
            }
        }

        for mut group in sub_groups {
            if group.len() < 2 {
                continue;
            }
            group.sort();

            // Skip if all occurrences in this group are already covered by an earlier maximal span.
            let all_covered = group
                .iter()
                .all(|&(f, s)| is_span_covered(&covered_spans[f], s, s + window));
            if all_covered {
                continue;
            }

            // Extend forward as far as every instance in the group continues to match identically.
            let mut match_len = window;
            while let Some(first_tok) = tokenized[group[0].0].1.get(group[0].1 + match_len) {
                let all_match = group[1..].iter().all(|&(f, s)| {
                    tokenized[f]
                        .1
                        .get(s + match_len)
                        .is_some_and(|t| t.norm == first_tok.norm)
                });
                if !all_match {
                    break;
                }
                // Stop before any two instances in the same file overlap.
                let would_overlap = group.iter().enumerate().any(|(i, &(fa, sa))| {
                    group[i + 1..]
                        .iter()
                        .any(|&(fb, sb)| fa == fb && sa + match_len + 1 > sb)
                });
                if would_overlap {
                    break;
                }
                match_len += 1;
            }

            // Record spans as covered.
            for &(f, s) in &group {
                covered_spans[f].push((s, s + match_len));
            }

            // Determine Type-1 vs Type-2 by comparing raw token streams against the first instance.
            let (f0, s0) = group[0];
            let base_raw = &tokenized[f0].1[s0..s0 + match_len];
            let mut min_raw_ratio = 1.0_f64;
            let mut all_exact = true;
            for &(f, s) in &group[1..] {
                let other = &tokenized[f].1[s..s + match_len];
                let matching = base_raw
                    .iter()
                    .zip(other.iter())
                    .filter(|(a, b)| a.raw == b.raw)
                    .count();
                if matching < match_len {
                    all_exact = false;
                }
                let ratio = matching as f64 / match_len.max(1) as f64;
                if ratio < min_raw_ratio {
                    min_raw_ratio = ratio;
                }
            }

            let clone_type = if all_exact { "type1" } else { "type2" }.to_string();
            let similarity = if all_exact {
                1.0
            } else {
                round2(min_raw_ratio.clamp(0.0, 0.99))
            };

            let mut instances = Vec::with_capacity(group.len());
            let mut max_line_span = 0u32;
            for &(f, s) in &group {
                let toks = &tokenized[f].1;
                let start_line = toks[s].line;
                let end_line = toks[s + match_len - 1].line;
                let span_lines = end_line.saturating_sub(start_line) + 1;
                if span_lines > max_line_span {
                    max_line_span = span_lines;
                }
                let snippet = build_snippet(&tokenized[f].2, start_line, end_line);
                instances.push(CodeCloneInstance {
                    rel_path: tokenized[f].0.clone(),
                    start_line,
                    end_line,
                    snippet,
                });
            }

            instances.sort_by(|a, b| {
                a.rel_path
                    .cmp(&b.rel_path)
                    .then_with(|| a.start_line.cmp(&b.start_line))
            });

            raw_groups.push(CodeCloneGroup {
                id: String::new(),
                clone_type,
                token_count: match_len,
                line_count: max_line_span,
                similarity,
                instances,
            });
        }
    }

    raw_groups.sort_by(|a, b| {
        b.token_count
            .cmp(&a.token_count)
            .then_with(|| b.instances.len().cmp(&a.instances.len()))
            .then_with(|| {
                a.instances
                    .first()
                    .map(|i| (&i.rel_path, i.start_line))
                    .cmp(&b.instances.first().map(|i| (&i.rel_path, i.start_line)))
            })
    });

    for (idx, group) in raw_groups.iter_mut().enumerate() {
        group.id = format!("clone-{}", idx + 1);
    }
    raw_groups
}

/// Detects unreachable statements, unused exports, orphan files, and unused `package.json` dependencies.
pub fn detect_dead_code(
    files: &[(String, String)],
    package_json: Option<&str>,
) -> Vec<DeadCodeIssue> {
    let normalized_files: Vec<(String, String, &'static str)> = files
        .iter()
        .map(|(p, text)| {
            let norm = normalize_rel_path(p);
            let lang = detect_language(&norm);
            (norm, text.clone(), lang)
        })
        .collect();

    let mut issues = Vec::new();

    // 1. Unreachable code after terminating statements.
    for (rel_path, text, lang) in &normalized_files {
        if matches!(*lang, "typescript" | "javascript" | "rust") {
            detect_unreachable_in_file(rel_path, text, *lang == "rust", &mut issues);
        }
    }

    // Build shared symbol/import/reference indices across all files.
    let file_path_set: HashSet<String> =
        normalized_files.iter().map(|(p, _, _)| p.clone()).collect();
    let mut incoming_refs: HashMap<String, usize> = HashMap::new();
    let mut wildcard_imported_files: HashSet<String> = HashSet::new();
    let mut imported_packages: HashSet<String> = HashSet::new();
    let mut file_identifiers: HashMap<String, HashSet<String>> = HashMap::new();
    let mut html_contents = String::new();

    let ts_aliases = extract_tsconfig_aliases_from_files(&normalized_files);

    for (rel_path, text, lang) in &normalized_files {
        if *lang == "html" {
            html_contents.push_str(text);
            html_contents.push('\n');
        }
        file_identifiers.insert(rel_path.clone(), collect_identifier_set(text));

        let imports = extract_imports(rel_path, lang, text);
        for imp in &imports {
            if let Some(pkg) = extract_npm_package_name(&imp.specifier) {
                imported_packages.insert(pkg);
            }
            let target =
                resolve_internal_import(rel_path, &imp.specifier, &imp.kind, &file_path_set)
                    .or_else(|| {
                        resolve_tsconfig_alias_import(&imp.specifier, &ts_aliases, &file_path_set)
                    });
            if let Some(target) = target {
                *incoming_refs.entry(target.clone()).or_insert(0) += 1;
                if imp.imported_names.iter().any(|n| n == "*") {
                    wildcard_imported_files.insert(target);
                }
            }
        }

        // Track Angular templateUrl/styleUrl references so companion files aren't marked orphan.
        for linked in extract_angular_asset_refs(rel_path, text, &file_path_set) {
            *incoming_refs.entry(linked).or_insert(0) += 1;
        }
    }

    // 2. Unused exports (excluding entry points & test files).
    for (rel_path, text, lang) in &normalized_files {
        if !matches!(*lang, "typescript" | "javascript" | "rust") {
            continue;
        }
        if is_entry_or_test_file(rel_path) {
            continue;
        }
        if wildcard_imported_files.contains(rel_path) {
            continue;
        }

        let symbols = extract_symbols(rel_path, lang, text);
        let selectors = extract_component_selectors(text);

        for sym in symbols.into_iter().filter(|s| s.exported) {
            let referenced_elsewhere = file_identifiers
                .iter()
                .any(|(other_path, idents)| other_path != rel_path && idents.contains(&sym.name));

            let used_in_template = selectors.iter().any(|sel| html_contents.contains(sel));
            if !referenced_elsewhere && !used_in_template {
                issues.push(DeadCodeIssue {
                    kind: DeadCodeIssueKind::UnusedExport,
                    rel_path: rel_path.clone(),
                    symbol: Some(sym.name.clone()),
                    line: sym.line,
                    message: format!(
                        "Exported {} `{}` is never referenced outside `{}`",
                        sym.kind, sym.name, rel_path
                    ),
                    confidence: 0.85,
                });
            }
        }
    }

    // 3. Orphan files (non-entry source files with zero incoming imports).
    for (rel_path, _, lang) in &normalized_files {
        if !matches!(*lang, "typescript" | "javascript" | "rust") {
            continue;
        }
        if is_entry_or_test_file(rel_path) {
            continue;
        }
        if incoming_refs.get(rel_path).copied().unwrap_or(0) == 0 {
            issues.push(DeadCodeIssue {
                kind: DeadCodeIssueKind::OrphanFile,
                rel_path: rel_path.clone(),
                symbol: None,
                line: 1,
                message: format!("File `{rel_path}` has no incoming imports in the workspace"),
                confidence: 0.8,
            });
        }
    }

    // 4. Unused runtime dependencies from `package.json`.
    if let Some(pkg_raw) = package_json
        && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(pkg_raw)
        && let Some(deps) = parsed.get("dependencies").and_then(|v| v.as_object())
    {
        let mut dep_names: Vec<&String> = deps.keys().collect();
        dep_names.sort();
        for dep in dep_names {
            if !imported_packages.contains(dep.as_str()) {
                let line = find_json_key_line(pkg_raw, dep);
                issues.push(DeadCodeIssue {
                    kind: DeadCodeIssueKind::UnusedDependency,
                    rel_path: "package.json".to_string(),
                    symbol: Some(dep.clone()),
                    line,
                    message: format!(
                        "Dependency `{dep}` listed in package.json is not imported by any source file"
                    ),
                    confidence: 0.75,
                });
            }
        }
    }

    issues.sort_by(|a, b| {
        a.rel_path
            .cmp(&b.rel_path)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    issues
}

// ============================================================================
// Internal complexity & metrics helpers
// ============================================================================

fn compute_line_counts(text: &str, is_rust: bool, is_sql: bool) -> (u32, u32, u32, u32) {
    if text.is_empty() {
        return (0, 0, 0, 0);
    }
    let mut total_lines = 0u32;
    let mut sloc = 0u32;
    let mut comment_lines = 0u32;
    let mut blank_lines = 0u32;
    let mut in_block_comment = false;

    for raw_line in text.lines() {
        total_lines += 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if in_block_comment {
                comment_lines += 1;
            } else {
                blank_lines += 1;
            }
            continue;
        }

        let code = if is_sql {
            strip_sql_comments_line(raw_line, &mut in_block_comment)
        } else {
            strip_c_style_comments_line(raw_line, &mut in_block_comment, is_rust)
        };

        if code.trim().is_empty() {
            comment_lines += 1;
        } else {
            sloc += 1;
        }
    }

    (total_lines, sloc, comment_lines, blank_lines)
}

fn strip_sql_comments_line(line: &str, in_block_comment: &mut bool) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::with_capacity(len);
    let mut in_single_quote = false;

    while i < len {
        if *in_block_comment {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if in_single_quote {
            if bytes[i] == b'\'' {
                in_single_quote = false;
            }
            if let Some(ch) = line[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            break;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        if bytes[i] == b'\'' {
            in_single_quote = true;
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn count_type_declarations(text: &str, language: &str) -> u32 {
    static TS_TYPE_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static RS_TYPE_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let re = match language {
        "typescript" | "javascript" => TS_TYPE_RE
            .get_or_init(|| {
                Regex::new(
                    r"^(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:class|interface)\s+[A-Za-z_$]",
                )
            })
            .as_ref()
            .ok(),
        "rust" => RS_TYPE_RE
            .get_or_init(|| {
                Regex::new(
                    r"^(?:pub(?:\s*\([^)]*\))?\s+)?(?:struct|enum|trait)\s+[A-Za-z_]",
                )
            })
            .as_ref()
            .ok(),
        _ => None,
    };
    let Some(re) = re else {
        return 0;
    };
    let is_rust = language == "rust";
    let mut in_block = false;
    let mut count = 0u32;
    for line in text.lines() {
        let code = strip_c_style_comments_line(line, &mut in_block, is_rust);
        if re.is_match(code.trim()) {
            count += 1;
        }
    }
    count
}

#[derive(Debug)]
struct RawFuncHeader {
    name: String,
    kind: String,
    start_line_idx: usize,
    param_count: u32,
}

fn extract_brace_function_metrics(text: &str, is_rust: bool) -> Vec<FunctionComplexityMetric> {
    let mut stripped_lines = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        stripped_lines.push(strip_c_style_comments_line(line, &mut in_block, is_rust));
    }

    let mut results = Vec::new();
    let mut idx = 0usize;
    let total = stripped_lines.len();

    while idx < total {
        let trimmed = stripped_lines[idx].trim();
        let header = if is_rust {
            detect_rust_fn_header(trimmed, idx)
        } else {
            detect_ts_fn_header(trimmed, idx)
        };

        if let Some(hdr) = header {
            // Find opening brace `{` (may be on the same line or within next 6 lines for multi-line signatures).
            let mut body_start = idx;
            let mut found_open = false;
            let search_end = (idx + 8).min(total);
            for (look, line) in stripped_lines[idx..search_end].iter().enumerate() {
                let candidate = idx + look;
                if line.contains('{') {
                    body_start = candidate;
                    found_open = true;
                    break;
                }
                if line.trim_end().ends_with(';') {
                    break;
                }
            }

            if found_open {
                let mut depth: i32 = 0;
                let mut end_idx = body_start;
                for (j, line) in stripped_lines[body_start..].iter().enumerate() {
                    depth += count_brace_delta(line, is_rust);
                    end_idx = body_start + j;
                    if depth <= 0 {
                        break;
                    }
                }

                // Collect signature text from `idx..=body_start` for accurate multi-line param counts.
                let sig_joined = stripped_lines[idx..=body_start].join(" ");
                let param_count = count_function_params(&sig_joined, is_rust).max(hdr.param_count);

                let body_joined = stripped_lines[body_start..=end_idx].join("\n");
                let (cyclomatic, cognitive, max_nesting) =
                    compute_body_complexity(&body_joined, is_rust);

                let start_line = u32::try_from(hdr.start_line_idx + 1).unwrap_or(u32::MAX);
                let end_line = u32::try_from(end_idx + 1).unwrap_or(u32::MAX);
                let line_count = end_line.saturating_sub(start_line) + 1;

                results.push(FunctionComplexityMetric {
                    name: hdr.name,
                    kind: hdr.kind,
                    start_line,
                    end_line,
                    line_count,
                    param_count,
                    max_nesting,
                    cyclomatic_complexity: cyclomatic,
                    cognitive_complexity: cognitive,
                });

                idx = end_idx + 1;
                continue;
            }
        }
        idx += 1;
    }

    results
}

fn detect_rust_fn_header(trimmed: &str, line_idx: usize) -> Option<RawFuncHeader> {
    static RS_FN_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let re = RS_FN_RE
        .get_or_init(|| {
            Regex::new(
                r"^(?:pub(?:\s*\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\S+\s+)?fn\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)",
            )
        })
        .as_ref()
        .ok()?;
    let cap = re.captures(trimmed)?;
    let name = cap.name("name")?.as_str().to_string();
    let param_count = count_function_params(trimmed, true);
    Some(RawFuncHeader {
        name,
        kind: "function".to_string(),
        start_line_idx: line_idx,
        param_count,
    })
}

fn detect_ts_fn_header(trimmed: &str, line_idx: usize) -> Option<RawFuncHeader> {
    static TS_FN_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_ARROW_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_METHOD_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    if let Ok(re) = TS_FN_RE.get_or_init(|| {
        Regex::new(
            r"^(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\(",
        )
    }) && let Some(cap) = re.captures(trimmed)
        && let Some(name) = cap.name("name")
    {
        return Some(RawFuncHeader {
            name: name.as_str().to_string(),
            kind: "function".to_string(),
            start_line_idx: line_idx,
            param_count: count_function_params(trimmed, false),
        });
    }

    if let Ok(re) = TS_ARROW_RE.get_or_init(|| {
        Regex::new(
            r"^(?:export\s+)?(?:const|let|var)\s+(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?::[^=]+)?=\s*(?:async\s+)?\([^)]*\)\s*(?::[^=]+)?=>\s*\{",
        )
    }) && let Some(cap) = re.captures(trimmed)
        && let Some(name) = cap.name("name")
    {
        return Some(RawFuncHeader {
            name: name.as_str().to_string(),
            kind: "arrow".to_string(),
            start_line_idx: line_idx,
            param_count: count_function_params(trimmed, false),
        });
    }

    if let Ok(re) = TS_METHOD_RE.get_or_init(|| {
        Regex::new(
            r"^(?:(?:public|private|protected|readonly|static|override|async|get|set)\s+)*(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\([^)]*\)\s*(?::[^{;]+)?\{",
        )
    }) && let Some(cap) = re.captures(trimmed)
        && let Some(name_m) = cap.name("name")
    {
        let name = name_m.as_str();
        if !matches!(
            name,
            "if" | "for" | "while" | "switch" | "catch" | "return" | "else" | "do" | "try"
        ) {
            return Some(RawFuncHeader {
                name: name.to_string(),
                kind: "method".to_string(),
                start_line_idx: line_idx,
                param_count: count_function_params(trimmed, false),
            });
        }
    }

    None
}

fn count_function_params(signature: &str, is_rust: bool) -> u32 {
    let Some(open) = signature.find('(') else {
        return 0;
    };
    let mut depth = 0i32;
    let mut angle = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    let mut close = None;

    for (offset, ch) in signature[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }

    let Some(close_idx) = close else {
        return 0;
    };
    let inner = signature[open + 1..close_idx].trim();
    if inner.is_empty() {
        return 0;
    }

    let mut params = Vec::new();
    let mut start = 0usize;
    let mut paren = 0i32;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '(' => paren += 1,
            ')' => paren -= 1,
            '<' => angle += 1,
            '>' => angle = (angle - 1).max(0),
            '[' => bracket += 1,
            ']' => bracket -= 1,
            '{' => brace += 1,
            '}' => brace -= 1,
            ',' if paren == 0 && angle == 0 && bracket == 0 && brace == 0 => {
                params.push(inner[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    params.push(inner[start..].trim());

    let count = params
        .into_iter()
        .filter(|p| {
            if p.is_empty() {
                return false;
            }
            if is_rust {
                let compact: String = p.split_whitespace().collect::<Vec<_>>().join(" ");
                !matches!(
                    compact.as_str(),
                    "self" | "&self" | "&mut self" | "mut self"
                )
            } else {
                true
            }
        })
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BodyToken {
    Word(String),
    Op(String),
    OpenBrace,
    CloseBrace,
    Punct(char),
}

fn tokenize_body(body: &str, is_rust: bool) -> Vec<BodyToken> {
    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Skip string literals
        if b == b'"' || (!is_rust && (b == b'\'' || b == b'`')) {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if is_rust
            && b == b'\''
            && let Some(end) = rust_char_literal_end(bytes, i)
        {
            i = end;
            continue;
        }
        // Multi-char operators
        if i + 1 < len {
            let two = &bytes[i..i + 2];
            if matches!(two, b"&&" | b"||" | b"??" | b"=>" | b"?." | b"?:") {
                if let Ok(s) = std::str::from_utf8(two) {
                    tokens.push(BodyToken::Op(s.to_string()));
                }
                i += 2;
                continue;
            }
        }
        if b == b'{' {
            tokens.push(BodyToken::OpenBrace);
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(BodyToken::CloseBrace);
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || (!is_rust && b == b'$') {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (!is_rust && bytes[i] == b'$'))
            {
                i += 1;
            }
            if let Ok(word) = std::str::from_utf8(&bytes[start..i]) {
                tokens.push(BodyToken::Word(word.to_string()));
            }
            continue;
        }
        tokens.push(BodyToken::Punct(b as char));
        i += 1;
    }

    tokens
}

fn compute_body_complexity(body: &str, is_rust: bool) -> (u32, u32, u32) {
    let tokens = tokenize_body(body, is_rust);
    let mut cyclomatic: u32 = 1;
    let mut cognitive: u32 = 0;
    let mut max_nesting: u32 = 0;

    // Stack of booleans: `true` if that brace opened a control-flow block (which raises nesting),
    // `false` for function root or plain object/struct/match-arm blocks.
    let mut brace_stack: Vec<bool> = Vec::new();
    let mut match_brace_depths: Vec<usize> = Vec::new();
    let mut nesting: u32 = 0;
    let mut pending_control_block = false;
    let mut pending_match_block = false;
    let mut last_logical_op: Option<&str> = None;

    for (idx, tok) in tokens.iter().enumerate() {
        let prev = idx.checked_sub(1).and_then(|p| tokens.get(p));
        let next = tokens.get(idx + 1);

        match tok {
            BodyToken::Word(w) => match w.as_str() {
                "if" => {
                    let is_else_if = matches!(prev, Some(BodyToken::Word(pw)) if pw == "else");
                    cyclomatic += 1;
                    if is_else_if {
                        cognitive += 1;
                    } else {
                        cognitive += 1 + nesting;
                    }
                    pending_control_block = true;
                    last_logical_op = None;
                }
                "else" => {
                    let followed_by_if = matches!(next, Some(BodyToken::Word(nw)) if nw == "if");
                    if !followed_by_if {
                        cognitive += 1;
                        pending_control_block = true;
                    }
                    last_logical_op = None;
                }
                "for" | "while" | "loop" | "catch" => {
                    cyclomatic += 1;
                    cognitive += 1 + nesting;
                    pending_control_block = true;
                    last_logical_op = None;
                }
                "switch" => {
                    cognitive += 1 + nesting;
                    pending_control_block = true;
                    last_logical_op = None;
                }
                "match" if is_rust => {
                    cognitive += 1 + nesting;
                    pending_control_block = true;
                    pending_match_block = true;
                    last_logical_op = None;
                }
                "case" if !is_rust => {
                    cyclomatic += 1;
                    last_logical_op = None;
                }
                _ => {}
            },
            BodyToken::Op(op) => match op.as_str() {
                "&&" | "||" | "??" => {
                    cyclomatic += 1;
                    if last_logical_op != Some(op.as_str()) {
                        cognitive += 1;
                        last_logical_op = Some(op.as_str());
                    }
                }
                "=>" if is_rust => {
                    if match_brace_depths.last().copied() == Some(brace_stack.len()) {
                        let is_wildcard = matches!(prev, Some(BodyToken::Word(pw)) if pw == "_");
                        if !is_wildcard {
                            cyclomatic += 1;
                        }
                    }
                    last_logical_op = None;
                }
                _ => {
                    last_logical_op = None;
                }
            },
            BodyToken::Punct('?') if !is_rust => {
                // Ternary operator `?` (skip TS optional param/property like `foo?:`).
                let is_optional_type = matches!(next, Some(BodyToken::Punct(':')));
                if !is_optional_type {
                    cyclomatic += 1;
                    cognitive += 1 + nesting;
                }
                last_logical_op = None;
            }
            BodyToken::OpenBrace => {
                let is_root = brace_stack.is_empty();
                let raises_nesting = !is_root && pending_control_block;
                brace_stack.push(raises_nesting);
                if raises_nesting {
                    nesting += 1;
                    if nesting > max_nesting {
                        max_nesting = nesting;
                    }
                }
                if pending_match_block {
                    match_brace_depths.push(brace_stack.len());
                    pending_match_block = false;
                }
                pending_control_block = false;
                last_logical_op = None;
            }
            BodyToken::CloseBrace => {
                if match_brace_depths.last().copied() == Some(brace_stack.len()) {
                    match_brace_depths.pop();
                }
                if let Some(raised) = brace_stack.pop()
                    && raised
                {
                    nesting = nesting.saturating_sub(1);
                }
                last_logical_op = None;
            }
            BodyToken::Punct(';') | BodyToken::Punct(',') => {
                last_logical_op = None;
            }
            BodyToken::Punct(_) => {}
        }
    }

    (cyclomatic, cognitive, max_nesting)
}

fn extract_sql_function_metrics(text: &str) -> Vec<FunctionComplexityMetric> {
    static SQL_FN_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(fn_re) = SQL_FN_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^CREATE\s+(?:OR\s+REPLACE\s+)?(?P<kind>FUNCTION|PROCEDURE)\s+(?P<name>[A-Za-z_][A-Za-z0-9_.]*)",
        )
    }) else {
        return Vec::new();
    };

    let lines: Vec<&str> = text.lines().collect();
    let mut results = Vec::new();
    let mut idx = 0usize;
    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        if let Some(cap) = fn_re.captures(trimmed) {
            let name = cap
                .name("name")
                .map(|m| m.as_str())
                .unwrap_or("sql_fn")
                .to_string();
            let kind = cap
                .name("kind")
                .map(|m| m.as_str().to_ascii_lowercase())
                .unwrap_or_else(|| "function".to_string());
            let start_idx = idx;
            let mut end_idx = idx;
            for (j, line) in lines[idx + 1..].iter().enumerate() {
                let up = line.trim().to_ascii_uppercase();
                end_idx = idx + 1 + j;
                if up.starts_with("END;") || up.starts_with("$$") || up.starts_with("CREATE ") {
                    if up.starts_with("CREATE ") {
                        end_idx = end_idx.saturating_sub(1);
                    }
                    break;
                }
            }
            let block = lines[start_idx..=end_idx].join("\n");
            let param_count = count_function_params(&block, false);
            let upper = block.to_ascii_uppercase();
            let mut cyc = 1u32;
            let mut cog = 0u32;
            let mut nesting = 0u32;
            let mut max_nesting = 0u32;
            for word in upper.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                match word {
                    "IF" | "WHILE" | "LOOP" | "CASE" => {
                        cyc += 1;
                        cog += 1 + nesting;
                        nesting += 1;
                        max_nesting = max_nesting.max(nesting);
                    }
                    "WHEN" | "ELSIF" | "ELSEIF" | "AND" | "OR" => {
                        cyc += 1;
                        cog += 1;
                    }
                    "END" => {
                        nesting = nesting.saturating_sub(1);
                    }
                    _ => {}
                }
            }
            let start_line = u32::try_from(start_idx + 1).unwrap_or(u32::MAX);
            let end_line = u32::try_from(end_idx + 1).unwrap_or(u32::MAX);
            results.push(FunctionComplexityMetric {
                name,
                kind,
                start_line,
                end_line,
                line_count: end_line.saturating_sub(start_line) + 1,
                param_count,
                max_nesting,
                cyclomatic_complexity: cyc,
                cognitive_complexity: cog,
            });
            idx = end_idx + 1;
            continue;
        }
        idx += 1;
    }
    results
}

fn compute_maintainability_index(
    text: &str,
    language: &str,
    sloc: u32,
    total_cyclomatic: u32,
) -> f64 {
    if sloc == 0 {
        return 100.0;
    }
    let tokens = tokenize_for_clones(text, language);
    let total_tokens = tokens.len().max(1) as f64;
    let unique_tokens: HashSet<&str> = tokens.iter().map(|t| t.raw.as_str()).collect();
    let vocab = unique_tokens.len().max(2) as f64;
    let halstead_volume = (total_tokens * vocab.log2()).max(1.0);
    let loc = f64::from(sloc.max(1));
    let cyc = f64::from(total_cyclomatic.max(1));

    let raw_mi = 171.0 - 5.2 * halstead_volume.ln() - 0.23 * cyc - 16.2 * loc.ln();
    let normalized = (raw_mi * 100.0 / 171.0).clamp(0.0, 100.0);
    round2(normalized)
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

// ============================================================================
// Clone detection helpers
// ============================================================================

#[derive(Debug, Clone)]
struct CloneToken {
    raw: String,
    norm: String,
    line: u32,
}

fn tokenize_for_clones(text: &str, language: &str) -> Vec<CloneToken> {
    let is_rust = language == "rust";
    let is_sql = language == "sql";
    let mut tokens = Vec::new();
    let mut in_block = false;

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(line_idx + 1).unwrap_or(u32::MAX);
        let code = if is_sql {
            strip_sql_comments_line(raw_line, &mut in_block)
        } else {
            strip_c_style_comments_line(raw_line, &mut in_block, is_rust)
        };
        let bytes = code.as_bytes();
        let len = bytes.len();
        let mut i = 0;

        while i < len {
            let b = bytes[i];
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            // String literal
            if b == b'"' || (!is_rust && (b == b'\'' || b == b'`')) {
                let start = i;
                let q = b;
                i += 1;
                while i < len {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 1;
                        if let Some(escaped) = code[i..].chars().next() {
                            i += escaped.len_utf8();
                        }
                        continue;
                    }
                    if bytes[i] == q {
                        i += 1;
                        break;
                    }
                    if let Some(ch) = code[i..].chars().next() {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let raw = code[start..i].to_string();
                tokens.push(CloneToken {
                    raw,
                    norm: "$STR".to_string(),
                    line: line_no,
                });
                continue;
            }
            if is_rust
                && b == b'\''
                && let Some(end) = rust_char_literal_end(bytes, i)
            {
                tokens.push(CloneToken {
                    raw: code[i..end].to_string(),
                    norm: "$STR".to_string(),
                    line: line_no,
                });
                i = end;
                continue;
            }
            // Numeric literal
            if b.is_ascii_digit() {
                let start = i;
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                let raw = code[start..i].to_string();
                tokens.push(CloneToken {
                    raw,
                    norm: "$NUM".to_string(),
                    line: line_no,
                });
                continue;
            }
            // Identifier or keyword
            if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
                let start = i;
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
                {
                    i += 1;
                }
                let raw = code[start..i].to_string();
                let norm = if is_language_keyword(&raw) {
                    raw.clone()
                } else {
                    "$ID".to_string()
                };
                tokens.push(CloneToken {
                    raw,
                    norm,
                    line: line_no,
                });
                continue;
            }
            // Two-char operator or single punct (only slice ASCII pairs to preserve UTF-8 boundaries)
            if i + 1 < len && bytes[i].is_ascii() && bytes[i + 1].is_ascii() {
                let two = &code[i..i + 2];
                if matches!(
                    two,
                    "==" | "!="
                        | "<="
                        | ">="
                        | "&&"
                        | "||"
                        | "??"
                        | "=>"
                        | "->"
                        | "::"
                        | "+="
                        | "-="
                        | "*="
                        | "/="
                ) {
                    tokens.push(CloneToken {
                        raw: two.to_string(),
                        norm: two.to_string(),
                        line: line_no,
                    });
                    i += 2;
                    continue;
                }
            }
            if let Some(ch) = code[i..].chars().next() {
                let s = ch.to_string();
                tokens.push(CloneToken {
                    raw: s.clone(),
                    norm: s,
                    line: line_no,
                });
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    tokens
}

fn is_language_keyword(word: &str) -> bool {
    matches!(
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
            | "crate"
            | "default"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "extern"
            | "false"
            | "finally"
            | "fn"
            | "for"
            | "from"
            | "function"
            | "if"
            | "impl"
            | "implements"
            | "import"
            | "in"
            | "interface"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "new"
            | "null"
            | "private"
            | "protected"
            | "pub"
            | "public"
            | "readonly"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "trait"
            | "true"
            | "try"
            | "type"
            | "typeof"
            | "undefined"
            | "unsafe"
            | "use"
            | "var"
            | "void"
            | "where"
            | "while"
            | "yield"
    )
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn norm_slices_equal(a: &[CloneToken], b: &[CloneToken]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.norm == y.norm)
}

fn is_span_covered(spans: &[(usize, usize)], start: usize, end: usize) -> bool {
    spans.iter().any(|&(cs, ce)| start >= cs && end <= ce)
}

fn build_snippet(lines: &[String], start_line: u32, end_line: u32) -> String {
    let start_idx = usize::try_from(start_line.saturating_sub(1)).unwrap_or(0);
    let end_idx = usize::try_from(end_line)
        .unwrap_or(lines.len())
        .min(lines.len());
    if start_idx >= end_idx {
        return String::new();
    }
    let slice = &lines[start_idx..end_idx.min(start_idx + 8)];
    let joined = slice.join("\n");
    if joined.chars().count() <= 400 {
        joined
    } else {
        let mut s: String = joined.chars().take(397).collect();
        s.push_str("...");
        s
    }
}

// ============================================================================
// Dead code & unused export helpers
// ============================================================================

fn detect_unreachable_in_file(
    rel_path: &str,
    text: &str,
    is_rust: bool,
    issues: &mut Vec<DeadCodeIssue>,
) {
    let mut in_block_comment = false;
    // Stack indexed by brace depth: `true` if an unconditional terminator already executed in this block.
    let mut terminated_stack: Vec<bool> = vec![false];
    let mut reported_at_depth: Vec<bool> = vec![false];

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let code = strip_c_style_comments_line(raw_line, &mut in_block_comment, is_rust);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Handle leading closing braces before checking current statement.
        let leading_closes = trimmed.chars().take_while(|&c| c == '}').count();
        for _ in 0..leading_closes {
            if terminated_stack.len() > 1 {
                terminated_stack.pop();
                reported_at_depth.pop();
            }
        }

        let after_closes = trimmed.trim_start_matches('}').trim();
        let cur_depth = terminated_stack.len() - 1;

        if !after_closes.is_empty() && cur_depth > 0 {
            let resets_flow = after_closes.starts_with("case ")
                || after_closes.starts_with("default:")
                || after_closes.starts_with("else")
                || after_closes.starts_with("catch")
                || after_closes.starts_with("finally")
                || after_closes.starts_with(");")
                || after_closes.starts_with("),")
                || after_closes == ";";

            if resets_flow {
                terminated_stack[cur_depth] = false;
                reported_at_depth[cur_depth] = false;
            } else if terminated_stack[cur_depth]
                && !reported_at_depth[cur_depth]
                && !is_non_executable_item(after_closes, is_rust)
            {
                issues.push(DeadCodeIssue {
                    kind: DeadCodeIssueKind::UnreachableCode,
                    rel_path: rel_path.to_string(),
                    symbol: None,
                    line: line_no,
                    message: format!("Unreachable statement detected at `{rel_path}:{line_no}`"),
                    confidence: 0.9,
                });
                reported_at_depth[cur_depth] = true;
            } else if is_unconditional_terminator(after_closes, is_rust) {
                terminated_stack[cur_depth] = true;
            }
        }

        // Apply net brace changes for the remainder of the line.
        let delta = count_brace_delta(after_closes, is_rust);
        if delta > 0 {
            for _ in 0..delta {
                terminated_stack.push(false);
                reported_at_depth.push(false);
            }
        } else if delta < 0 {
            for _ in 0..(-delta) {
                if terminated_stack.len() > 1 {
                    terminated_stack.pop();
                    reported_at_depth.pop();
                }
            }
        }
    }
}

fn is_non_executable_item(stmt: &str, is_rust: bool) -> bool {
    if stmt.starts_with("#[") || stmt.starts_with('@') {
        return true;
    }
    if is_rust {
        stmt.starts_with("fn ")
            || stmt.starts_with("pub ")
            || stmt.starts_with("struct ")
            || stmt.starts_with("enum ")
            || stmt.starts_with("trait ")
            || stmt.starts_with("impl ")
            || stmt.starts_with("type ")
            || stmt.starts_with("const ")
            || stmt.starts_with("static ")
            || stmt.starts_with("use ")
            || stmt.starts_with("mod ")
    } else {
        stmt.starts_with("function ")
            || stmt.starts_with("async function ")
            || stmt.starts_with("type ")
            || stmt.starts_with("interface ")
    }
}

fn is_unconditional_terminator(stmt: &str, is_rust: bool) -> bool {
    // Ignore guarded single-line branches like `if (x) return;` or match arms `Foo => return,`.
    if stmt.contains("=>")
        || stmt.starts_with("if ")
        || stmt.starts_with("if(")
        || stmt.starts_with("else ")
        || stmt.starts_with("while ")
        || stmt.starts_with("for ")
        || stmt.contains('{')
    {
        return false;
    }
    let ends_stmt = stmt.ends_with(';');
    if !ends_stmt {
        return false;
    }
    if stmt == "return;"
        || stmt.starts_with("return ")
        || stmt.starts_with("return(")
        || stmt == "break;"
        || stmt.starts_with("break ")
        || stmt == "continue;"
        || stmt.starts_with("continue ")
    {
        return true;
    }
    if is_rust {
        stmt.starts_with("panic!(")
            || stmt.starts_with("unreachable!(")
            || stmt.starts_with("std::process::exit(")
    } else {
        stmt.starts_with("throw ") || stmt.starts_with("throw(")
    }
}

fn extract_tsconfig_aliases_from_files(
    files: &[(String, String, &str)],
) -> Vec<(String, Vec<String>)> {
    let mut mappings = Vec::new();
    for (rel_path, text, _) in files {
        if !rel_path.ends_with("tsconfig.json") && !rel_path.ends_with("tsconfig.base.json") {
            continue;
        }
        let stripped = dc_core::strip_jsonc(text);
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&stripped) else {
            continue;
        };
        let Some(opts) = val.get("compilerOptions") else {
            continue;
        };
        let base_url = opts
            .get("baseUrl")
            .and_then(serde_json::Value::as_str)
            .map(normalize_rel_path)
            .filter(|s| s != ".")
            .unwrap_or_default();
        if let Some(paths_obj) = opts.get("paths").and_then(serde_json::Value::as_object) {
            for (alias, targets_val) in paths_obj {
                if let Some(arr) = targets_val.as_array() {
                    let targets: Vec<String> = arr
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(|t| {
                            let norm = normalize_rel_path(t);
                            if base_url.is_empty() {
                                norm
                            } else {
                                format!("{base_url}/{norm}")
                            }
                        })
                        .collect();
                    if !targets.is_empty() {
                        mappings.push((alias.clone(), targets));
                    }
                }
            }
        }
    }
    mappings
}

fn resolve_tsconfig_alias_import(
    specifier: &str,
    aliases: &[(String, Vec<String>)],
    all_files: &HashSet<String>,
) -> Option<String> {
    for (pattern, targets) in aliases {
        let matched = if let Some((prefix, suffix)) = pattern.split_once('*') {
            specifier
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(suffix))
        } else if pattern == specifier {
            Some("")
        } else {
            None
        };
        if let Some(wildcard) = matched {
            for target_pat in targets {
                let substituted = normalize_rel_path(&target_pat.replace('*', wildcard));
                for cand in [
                    substituted.clone(),
                    format!("{substituted}.ts"),
                    format!("{substituted}.tsx"),
                    format!("{substituted}.js"),
                    format!("{substituted}/index.ts"),
                    format!("{substituted}/index.js"),
                ] {
                    if all_files.contains(&cand) {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}

/// Extracts identifier tokens strictly from code, skipping line/block comments and string/template
/// literals so comments or strings cannot mask unused exported symbols.
fn collect_identifier_set(text: &str) -> HashSet<String> {
    let mut idents = HashSet::new();
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        // Line comment `// ...`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        // Rust raw string literal `r#"..."#`
        if b == b'r' && i + 1 < len && (bytes[i + 1] == b'#' || bytes[i + 1] == b'"') {
            let mut hashes = 0usize;
            let mut j = i + 1;
            while j < len && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < len && bytes[j] == b'"' {
                i = j + 1;
                while i < len {
                    if bytes[i] == b'"' {
                        let mut closing = 0usize;
                        while closing < hashes
                            && i + 1 + closing < len
                            && bytes[i + 1 + closing] == b'#'
                        {
                            closing += 1;
                        }
                        if closing == hashes {
                            i += 1 + hashes;
                            break;
                        }
                    }
                    i += 1;
                }
                continue;
            }
        }
        // Quoted string / template literal (`"`, `'`, `` ` ``)
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            if let Ok(word) = std::str::from_utf8(&bytes[start..i]) {
                idents.insert(word.to_string());
            }
        } else {
            i += 1;
        }
    }
    idents
}

fn is_entry_or_test_file(rel_path: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    if matches!(
        file_name,
        "main.ts"
            | "main.tsx"
            | "main.js"
            | "main.jsx"
            | "index.ts"
            | "index.tsx"
            | "index.js"
            | "index.jsx"
            | "public-api.ts"
            | "lib.rs"
            | "main.rs"
            | "mod.rs"
            | "build.rs"
    ) {
        return true;
    }
    if file_name.contains(".spec.")
        || file_name.contains(".test.")
        || file_name.contains(".config.")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_tests.rs")
    {
        return true;
    }
    lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.starts_with("e2e/")
        || lower.contains("/e2e/")
        || lower.contains("/benches/")
}

fn extract_npm_package_name(specifier: &str) -> Option<String> {
    let spec = specifier.trim();
    if spec.is_empty()
        || spec.starts_with('.')
        || spec.starts_with('/')
        || spec.starts_with("node:")
        || spec.starts_with("crate::")
        || spec.starts_with("super::")
        || spec.starts_with("self::")
        || spec.contains("::")
    {
        return None;
    }
    if let Some(rest) = spec.strip_prefix('@') {
        let mut parts = rest.split('/');
        let scope = parts.next()?;
        let pkg = parts.next()?;
        if scope.is_empty() || pkg.is_empty() {
            return None;
        }
        return Some(format!("@{scope}/{pkg}"));
    }
    let root = spec.split('/').next()?;
    if root.is_empty() {
        None
    } else {
        Some(root.to_string())
    }
}

fn resolve_internal_import(
    source_path: &str,
    specifier: &str,
    kind: &str,
    all_files: &HashSet<String>,
) -> Option<String> {
    if kind == "rustMod" {
        let dir = parent_dir(source_path);
        let candidates = [
            join_rel(dir, &format!("{specifier}.rs")),
            join_rel(dir, &format!("{specifier}/mod.rs")),
        ];
        return candidates.into_iter().find(|c| all_files.contains(c));
    }

    if kind == "rustUse" {
        let crate_src = rust_crate_src_prefix(source_path);
        if let Some(rest) = specifier.strip_prefix("crate::") {
            let first = rest.split("::").next().unwrap_or("").trim();
            if !first.is_empty() {
                let candidates = [
                    join_rel(crate_src, &format!("{first}.rs")),
                    join_rel(crate_src, &format!("{first}/mod.rs")),
                ];
                return candidates.into_iter().find(|c| all_files.contains(c));
            }
        } else if let Some(rest) = specifier.strip_prefix("super::") {
            let dir = parent_dir(source_path);
            let parent = parent_dir(dir);
            let first = rest.split("::").next().unwrap_or("").trim();
            if !first.is_empty() {
                let candidates = [
                    join_rel(dir, &format!("{first}.rs")),
                    join_rel(parent, &format!("{first}.rs")),
                    join_rel(parent, &format!("{first}/mod.rs")),
                ];
                return candidates.into_iter().find(|c| all_files.contains(c));
            }
        }
        return None;
    }

    if specifier.starts_with('.') {
        let dir = parent_dir(source_path);
        let base = resolve_relative_posix(dir, specifier);
        let mut candidates = vec![
            base.clone(),
            format!("{base}.ts"),
            format!("{base}.tsx"),
            format!("{base}.mts"),
            format!("{base}.js"),
            format!("{base}.jsx"),
            format!("{base}.mjs"),
            format!("{base}/index.ts"),
            format!("{base}/index.tsx"),
            format!("{base}/index.js"),
        ];
        if let Some(stem) = base.strip_suffix(".js") {
            candidates.push(format!("{stem}.ts"));
            candidates.push(format!("{stem}.tsx"));
        }
        return candidates.into_iter().find(|c| all_files.contains(c));
    }

    None
}

fn extract_angular_asset_refs(
    source_path: &str,
    text: &str,
    all_files: &HashSet<String>,
) -> Vec<String> {
    static ASSET_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(re) = ASSET_RE
        .get_or_init(|| Regex::new(r#"(?:templateUrl|styleUrl)\s*:\s*['"](?P<path>[^'"]+)['"]"#))
    else {
        return Vec::new();
    };
    let dir = parent_dir(source_path);
    let mut out = Vec::new();
    for cap in re.captures_iter(text) {
        if let Some(m) = cap.name("path") {
            let resolved = resolve_relative_posix(dir, m.as_str());
            if all_files.contains(&resolved) {
                out.push(resolved);
            }
        }
    }
    out
}

fn extract_component_selectors(text: &str) -> Vec<String> {
    static SEL_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(re) =
        SEL_RE.get_or_init(|| Regex::new(r#"selector\s*:\s*['"](?P<sel>[A-Za-z0-9_-]+)['"]"#))
    else {
        return Vec::new();
    };
    re.captures_iter(text)
        .filter_map(|cap| cap.name("sel").map(|m| m.as_str().to_string()))
        .collect()
}

fn find_json_key_line(raw_json: &str, key: &str) -> u32 {
    let needle = format!("\"{key}\"");
    for (idx, line) in raw_json.lines().enumerate() {
        if line.contains(&needle) {
            return u32::try_from(idx + 1).unwrap_or(1);
        }
    }
    1
}

fn parent_dir(rel_path: &str) -> &str {
    match rel_path.rfind('/') {
        Some(idx) => &rel_path[..idx],
        None => "",
    }
}

fn join_rel(dir: &str, file: &str) -> String {
    if dir.is_empty() {
        file.to_string()
    } else {
        format!("{dir}/{file}")
    }
}

fn rust_crate_src_prefix(rel_path: &str) -> &str {
    if let Some(idx) = rel_path.find("/src/") {
        &rel_path[..idx + 4]
    } else if rel_path.starts_with("src/") {
        "src"
    } else {
        parent_dir(rel_path)
    }
}

fn resolve_relative_posix(base_dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn analyzes_ts_complexity_metrics_and_maintainability() {
        let source = r#"
// Leading comment
export class OrderProcessor {
    /* block
       comment */
    processOrder(items: number[], vip: boolean, coupon?: string): number {
        let total = 0;
        for (const item of items) {
            if (item > 0 && (vip || coupon)) {
                total += item > 100 ? item * 0.9 : item;
            } else {
                total += item;
            }
        }
        return total;
    }

    simple(x: number): number {
        return x + 1;
    }
}
"#;
        let summary = analyze_file_metrics("src/orders.ts", source);
        assert_eq!(summary.language, "typescript");
        assert_eq!(summary.class_count, 1);
        assert_eq!(summary.function_count, 2);
        assert_eq!(
            summary.total_lines,
            summary.sloc + summary.comment_lines + summary.blank_lines
        );
        assert!(summary.comment_lines >= 3);
        assert!(summary.maintainability_index > 0.0 && summary.maintainability_index <= 100.0);

        let complex = &summary.functions[0];
        assert_eq!(complex.name, "processOrder");
        assert_eq!(complex.param_count, 3);
        assert!(complex.max_nesting >= 2);
        // Base 1 + for + if + && + || + ternary ? = 6
        assert!(complex.cyclomatic_complexity >= 6);
        assert!(complex.cognitive_complexity > complex.cyclomatic_complexity);

        let simple = &summary.functions[1];
        assert_eq!(simple.name, "simple");
        assert_eq!(simple.param_count, 1);
        assert_eq!(simple.cyclomatic_complexity, 1);
        assert_eq!(simple.cognitive_complexity, 0);
        assert_eq!(simple.max_nesting, 0);
    }

    #[test]
    fn analyzes_rust_and_sql_metrics() {
        let rust_src = r#"
pub struct Evaluator;

pub fn evaluate<'a>(input: &'a str, strict: bool) -> usize {
    let mut score = 0;
    for ch in input.chars() {
        match ch {
            'a' => {
                if strict {
                    score += 2;
                }
            }
            'b' => score += 1,
            _ => {}
        }
    }
    score
}
"#;
        let rs_metrics = analyze_file_metrics("crates/demo/src/eval.rs", rust_src);
        assert_eq!(rs_metrics.language, "rust");
        assert_eq!(rs_metrics.class_count, 1);
        assert_eq!(rs_metrics.function_count, 1);
        let f = &rs_metrics.functions[0];
        assert_eq!(f.name, "evaluate");
        assert_eq!(f.param_count, 2);
        assert!(f.cyclomatic_complexity >= 5);
        assert!(f.cognitive_complexity >= 4);

        let sql_src = r#"
-- SQL discount function
CREATE OR REPLACE FUNCTION calc_discount(amount NUMERIC, tier INT) RETURNS NUMERIC AS $$
BEGIN
    IF amount > 100 AND tier > 1 THEN
        RETURN amount * 0.85;
    ELSIF amount > 50 THEN
        RETURN amount * 0.95;
    END IF;
    RETURN amount;
END;
$$ LANGUAGE plpgsql;
"#;
        let sql_metrics = analyze_file_metrics("db/discount.sql", sql_src);
        assert_eq!(sql_metrics.language, "sql");
        assert_eq!(sql_metrics.function_count, 1);
        assert!(sql_metrics.functions[0].cyclomatic_complexity >= 4);
    }

    #[test]
    fn analyzes_workspace_metrics_in_tempdir() {
        let dir = TempDir::new().expect("create tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
        std::fs::write(
            dir.path().join("src/a.ts"),
            "export function add(a: number, b: number) { return a + b; }\n",
        )
        .expect("write a.ts");
        std::fs::write(
            dir.path().join("src/b.rs"),
            "pub fn mul(a: i32, b: i32) -> i32 { a * b }\n",
        )
        .expect("write b.rs");

        let summaries = analyze_workspace_metrics(dir.path()).expect("workspace metrics");
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].rel_path, "src/a.ts");
        assert_eq!(summaries[1].rel_path, "src/b.rs");
    }

    #[test]
    fn detects_type1_and_type2_code_clones_ignoring_comments() {
        let file_a = r#"
// Calculate subtotal for cart
export function computeCartSubtotal(entries: number[], taxRate: number): number {
    let sum = 0;
    for (const entry of entries) {
        if (entry > 0) {
            sum += entry;
        }
    }
    return sum * (1 + taxRate);
}
"#;
        let file_b_exact = r#"
/* Exact copy with different comment */
export function computeCartSubtotal(entries: number[], taxRate: number): number {
    let sum = 0;
    for (const entry of entries) {
        if (entry > 0) {
            sum += entry;
        }
    }
    return sum * (1 + taxRate);
}
"#;
        let file_c_type2 = r#"
export function computeInvoiceTotal(lines: number[], vat: number): number {
    let acc = 0;
    for (const line of lines) {
        if (line > 10) {
            acc += line;
        }
    }
    return acc * (2 + vat);
}
"#;

        let exact_clones = detect_code_clones(
            &[
                ("src/a.ts".to_string(), file_a.to_string()),
                ("src/b.ts".to_string(), file_b_exact.to_string()),
            ],
            25,
        );
        assert!(!exact_clones.is_empty());
        assert_eq!(exact_clones[0].clone_type, "type1");
        assert!((exact_clones[0].similarity - 1.0).abs() < f64::EPSILON);
        assert_eq!(exact_clones[0].instances.len(), 2);

        let param_clones = detect_code_clones(
            &[
                ("src/a.ts".to_string(), file_a.to_string()),
                ("src/c.ts".to_string(), file_c_type2.to_string()),
            ],
            25,
        );
        assert!(!param_clones.is_empty());
        assert_eq!(param_clones[0].clone_type, "type2");
        assert!(param_clones[0].similarity < 1.0);
        assert_eq!(param_clones[0].instances.len(), 2);
    }

    #[test]
    fn detects_unreachable_unused_exports_orphans_and_unused_deps() {
        let files = vec![
            (
                "src/main.ts".to_string(),
                r#"
import { usedHelper } from './used';
import { reactive } from 'used-pkg';
export function bootstrap() {
    return reactive(usedHelper());
}
"#
                .to_string(),
            ),
            (
                "src/used.ts".to_string(),
                r#"
export function usedHelper(): number {
    return 42;
    const dead = 99;
}

export function unusedExportedHelper(): number {
    return 7;
}
"#
                .to_string(),
            ),
            (
                "src/orphan.ts".to_string(),
                r#"
export const lonelyValue = 123;
"#
                .to_string(),
            ),
            (
                "src/used.spec.ts".to_string(),
                r#"
export function testOnlyHelper() { return true; }
"#
                .to_string(),
            ),
        ];

        let pkg_json = r#"{
  "name": "demo-app",
  "dependencies": {
    "used-pkg": "^1.0.0",
    "ghost-pkg": "^2.3.4"
  }
}"#;

        let issues = detect_dead_code(&files, Some(pkg_json));

        assert!(issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnreachableCode && i.rel_path == "src/used.ts"
        }));
        assert!(issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnusedExport
                && i.rel_path == "src/used.ts"
                && i.symbol.as_deref() == Some("unusedExportedHelper")
        }));
        // Entry point `main.ts` and spec file `used.spec.ts` must NOT be reported as unused exports or orphans.
        assert!(!issues.iter().any(|i| i.rel_path == "src/main.ts"));
        assert!(!issues.iter().any(|i| i.rel_path == "src/used.spec.ts"));
        assert!(
            issues.iter().any(|i| {
                i.kind == DeadCodeIssueKind::OrphanFile && i.rel_path == "src/orphan.ts"
            })
        );
        assert!(issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnusedDependency
                && i.symbol.as_deref() == Some("ghost-pkg")
        }));
        assert!(!issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnusedDependency && i.symbol.as_deref() == Some("used-pkg")
        }));
    }

    #[test]
    fn handles_empty_unicode_crlf_and_rust_panic_unreachable_boundaries() {
        let empty = analyze_file_metrics("src/empty.ts", "");
        assert_eq!(empty.total_lines, 0);
        assert_eq!(empty.sloc, 0);
        assert!((empty.maintainability_index - 100.0).abs() < f64::EPSILON);

        let crlf_unicode = "export function gruss(name: string): string {\r\n    // Gruesse mit Umlauten: ae oe ue\r\n    return `Hallo ${name}!`;\r\n}\r\n";
        let m = analyze_file_metrics("src/gruss.ts", crlf_unicode);
        assert_eq!(m.total_lines, 4);
        assert_eq!(m.comment_lines, 1);
        assert_eq!(m.sloc, 3);
        assert_eq!(m.function_count, 1);

        assert!(detect_code_clones(&[], 20).is_empty());

        let rust_unreachable = vec![(
            "src/lib.rs".to_string(),
            r#"
pub fn crash_early(x: i32) -> i32 {
    if x < 0 {
        panic!("invalid negative input");
        let unreachable_var = x + 1;
    }
    x
}
"#
            .to_string(),
        )];
        let issues = detect_dead_code(&rust_unreachable, None);
        assert!(issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnreachableCode && i.rel_path == "src/lib.rs"
        }));
    }

    #[test]
    fn detect_code_clones_handles_multibyte_utf8_punctuation_without_panicking() {
        // Regression test for UTF-8 char-boundary panic on `&code[i..i + 2]` when encountering
        // multi-byte symbols such as em-dash `—` (3 bytes), `ɵ` (2 bytes), or 4-byte emoji.
        let body = "export function renderLabel(a: string) {\n\
            const sep = '—';\n\
            const sym = ɵ;\n\
            const escaped = \"\\—\";\n\
            const rocket = '🚀';\n\
            return [a, sep, sym, escaped, rocket].join('—');\n\
        }\n";
        let files = vec![
            ("src/a.ts".to_string(), body.to_string()),
            ("src/b.ts".to_string(), body.to_string()),
        ];
        let clones = detect_code_clones(&files, 10);
        assert!(!clones.is_empty());
    }
}
