use super::clones::tokenize_for_clones;
use super::complexity::{count_function_params, extract_brace_function_metrics};
use super::{round2, strip_sql_comments_line};
use crate::models::{FileMetricsSummary, FunctionComplexityMetric};
use crate::parser::{
    collect_workspace_text_files, detect_language, normalize_rel_path, strip_c_style_comments_line,
};
use dc_core::DcResult;
use regex::Regex;
use std::collections::HashSet;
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
