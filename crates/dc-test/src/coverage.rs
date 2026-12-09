use crate::models::{
    BranchCoverageHit, CoverageFormat, CoverageReport, CoverageSummaryRow, FileCoverage,
    LineCoverageHit, LineCoverageStatus, normalize_rel_path, round_percentage,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Default)]
pub(crate) struct FileAccumulator {
    pub(crate) line_hits: BTreeMap<u32, u64>,
    pub(crate) branches: BTreeMap<(u32, u32, u32), u64>,
    pub(crate) functions: BTreeMap<String, u64>,
    pub(crate) fallback_functions_total: Option<usize>,
    pub(crate) fallback_functions_covered: Option<usize>,
    pub(crate) fallback_lines_total: Option<usize>,
    pub(crate) fallback_lines_covered: Option<usize>,
    pub(crate) fallback_branches_total: Option<usize>,
    pub(crate) fallback_branches_covered: Option<usize>,
}

impl FileAccumulator {
    pub(crate) fn add_line_hit(&mut self, line: u32, hits: u64) {
        if line == 0 {
            return;
        }
        self.line_hits
            .entry(line)
            .and_modify(|cur| *cur = cur.saturating_add(hits))
            .or_insert(hits);
    }

    pub(crate) fn set_max_line_hit(&mut self, line: u32, hits: u64) {
        if line == 0 {
            return;
        }
        self.line_hits
            .entry(line)
            .and_modify(|cur| *cur = (*cur).max(hits))
            .or_insert(hits);
    }

    pub(crate) fn add_branch_hit(&mut self, line: u32, block: u32, branch: u32, hits: u64) {
        if line == 0 {
            return;
        }
        self.branches
            .entry((line, block, branch))
            .and_modify(|cur| *cur = cur.saturating_add(hits))
            .or_insert(hits);
    }

    pub(crate) fn register_function(&mut self, name: String) {
        self.functions.entry(name).or_insert(0);
    }

    pub(crate) fn add_function_hit(&mut self, name: String, hits: u64) {
        self.functions
            .entry(name)
            .and_modify(|cur| *cur = cur.saturating_add(hits))
            .or_insert(hits);
    }

    fn finalize(self, file_path: String) -> FileCoverage {
        let mut branch_counts_by_line: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        let mut branches = Vec::with_capacity(self.branches.len());

        for ((line, block, branch), hits) in self.branches {
            let entry = branch_counts_by_line.entry(line).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            if hits > 0 {
                entry.1 = entry.1.saturating_add(1);
            }
            branches.push(BranchCoverageHit {
                line,
                block,
                branch,
                hits,
            });
        }

        let mut lines = Vec::with_capacity(self.line_hits.len());
        let mut lines_covered = 0usize;
        let mut lines_partial = 0usize;
        let mut uncovered_lines = Vec::new();

        for (line, hits) in self.line_hits {
            let (br_total, br_covered) =
                branch_counts_by_line.get(&line).copied().unwrap_or((0, 0));
            let status = if hits == 0 {
                uncovered_lines.push(line);
                LineCoverageStatus::Uncovered
            } else if br_total > 0 && br_covered < br_total {
                lines_covered += 1;
                lines_partial += 1;
                LineCoverageStatus::Partial
            } else {
                lines_covered += 1;
                LineCoverageStatus::Covered
            };

            lines.push(LineCoverageHit {
                line,
                hits,
                status,
                branches_total: br_total,
                branches_covered: br_covered,
            });
        }

        let (lines_total, final_lines_covered) = if !lines.is_empty() {
            (lines.len(), lines_covered)
        } else {
            (
                self.fallback_lines_total.unwrap_or(0),
                self.fallback_lines_covered.unwrap_or(0),
            )
        };

        let (branches_total, branches_covered) = if !branches.is_empty() {
            let covered = branches.iter().filter(|b| b.hits > 0).count();
            (branches.len(), covered)
        } else {
            (
                self.fallback_branches_total.unwrap_or(0),
                self.fallback_branches_covered.unwrap_or(0),
            )
        };

        let (functions_total, functions_covered) = if !self.functions.is_empty() {
            let covered = self.functions.values().filter(|&&h| h > 0).count();
            (self.functions.len(), covered)
        } else {
            (
                self.fallback_functions_total.unwrap_or(0),
                self.fallback_functions_covered.unwrap_or(0),
            )
        };

        let line_pct = round_percentage(final_lines_covered, lines_total);
        let branch_pct = round_percentage(branches_covered, branches_total);
        let function_pct = round_percentage(functions_covered, functions_total);

        FileCoverage {
            file_path,
            lines,
            branches,
            lines_total,
            lines_covered: final_lines_covered,
            lines_partial,
            branches_total,
            branches_covered,
            functions_total,
            functions_covered,
            line_pct,
            branch_pct,
            function_pct,
            uncovered_lines,
        }
    }
}

pub(crate) fn assemble_report(
    format: CoverageFormat,
    accumulators: BTreeMap<String, FileAccumulator>,
) -> CoverageReport {
    let mut files = Vec::with_capacity(accumulators.len());
    let mut summary_rows = Vec::with_capacity(accumulators.len());
    let mut total_lines = 0usize;
    let mut covered_lines = 0usize;
    let mut total_branches = 0usize;
    let mut covered_branches = 0usize;
    let mut total_functions = 0usize;
    let mut covered_functions = 0usize;

    for (path, acc) in accumulators {
        let fc = acc.finalize(path);
        total_lines += fc.lines_total;
        covered_lines += fc.lines_covered;
        total_branches += fc.branches_total;
        covered_branches += fc.branches_covered;
        total_functions += fc.functions_total;
        covered_functions += fc.functions_covered;

        summary_rows.push(CoverageSummaryRow {
            file_path: fc.file_path.clone(),
            lines_covered: fc.lines_covered,
            lines_total: fc.lines_total,
            line_pct: fc.line_pct,
            branches_covered: fc.branches_covered,
            branches_total: fc.branches_total,
            branch_pct: fc.branch_pct,
            functions_covered: fc.functions_covered,
            functions_total: fc.functions_total,
            function_pct: fc.function_pct,
            first_uncovered_line: fc.uncovered_lines.first().copied(),
            uncovered_lines: fc.uncovered_lines.clone(),
        });
        files.push(fc);
    }

    CoverageReport {
        format,
        files,
        summary_rows,
        total_lines,
        covered_lines,
        total_branches,
        covered_branches,
        total_functions,
        covered_functions,
        line_pct: round_percentage(covered_lines, total_lines),
        branch_pct: round_percentage(covered_branches, total_branches),
        function_pct: round_percentage(covered_functions, total_functions),
    }
}

/// Parses an LCOV tracefile (`lcov.info`) containing `SF`, `DA`, `BRDA`, `FN`, `FNDA`,
/// and `end_of_record` directives into a unified `CoverageReport`.
pub fn parse_lcov(input: &str) -> DcResult<CoverageReport> {
    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();
    let mut current_path: Option<String> = None;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "end_of_record" {
            current_path = None;
            continue;
        }

        if let Some(sf) = line.strip_prefix("SF:") {
            let normalized = normalize_rel_path(sf.trim());
            if !normalized.is_empty() {
                files.entry(normalized.clone()).or_default();
                current_path = Some(normalized);
            }
            continue;
        }

        let Some(ref path) = current_path else {
            continue;
        };
        let acc = files.entry(path.clone()).or_default();

        if let Some(rest) = line.strip_prefix("DA:") {
            // DA:<line>,<hits>[,<checksum>]
            let mut parts = rest.split(',');
            if let (Some(line_str), Some(hits_str)) = (parts.next(), parts.next())
                && let (Ok(line_num), Ok(hits)) = (
                    line_str.trim().parse::<u32>(),
                    hits_str.trim().parse::<u64>(),
                )
            {
                acc.add_line_hit(line_num, hits);
            }
        } else if let Some(rest) = line.strip_prefix("BRDA:") {
            // BRDA:<line>,<block>,<branch>,<taken>
            let mut parts = rest.split(',');
            if let (Some(line_s), Some(block_s), Some(branch_s), Some(taken_s)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && let (Ok(line_num), Ok(block), Ok(branch)) = (
                    line_s.trim().parse::<u32>(),
                    block_s.trim().parse::<u32>(),
                    branch_s.trim().parse::<u32>(),
                )
            {
                let taken_trimmed = taken_s.trim();
                let hits = if taken_trimmed == "-" {
                    0
                } else {
                    taken_trimmed.parse::<u64>().unwrap_or(0)
                };
                acc.add_branch_hit(line_num, block, branch, hits);
            }
        } else if let Some(rest) = line.strip_prefix("FN:") {
            // FN:<line>,<fn_name>
            if let Some((_line_s, fn_name)) = rest.split_once(',') {
                let name = fn_name.trim();
                if !name.is_empty() {
                    acc.register_function(name.to_string());
                }
            }
        } else if let Some(rest) = line.strip_prefix("FNDA:") {
            // FNDA:<hits>,<fn_name>
            if let Some((hits_s, fn_name)) = rest.split_once(',')
                && let Ok(hits) = hits_s.trim().parse::<u64>()
            {
                let name = fn_name.trim();
                if !name.is_empty() {
                    acc.add_function_hit(name.to_string(), hits);
                }
            }
        } else if let Some(rest) = line.strip_prefix("LF:")
            && let Ok(v) = rest.trim().parse::<usize>()
        {
            acc.fallback_lines_total = Some(v);
        } else if let Some(rest) = line.strip_prefix("LH:")
            && let Ok(v) = rest.trim().parse::<usize>()
        {
            acc.fallback_lines_covered = Some(v);
        } else if let Some(rest) = line.strip_prefix("BRF:")
            && let Ok(v) = rest.trim().parse::<usize>()
        {
            acc.fallback_branches_total = Some(v);
        } else if let Some(rest) = line.strip_prefix("BRH:")
            && let Ok(v) = rest.trim().parse::<usize>()
        {
            acc.fallback_branches_covered = Some(v);
        } else if let Some(rest) = line.strip_prefix("FNF:")
            && let Ok(v) = rest.trim().parse::<usize>()
        {
            acc.fallback_functions_total = Some(v);
        } else if let Some(rest) = line.strip_prefix("FNH:")
            && let Ok(v) = rest.trim().parse::<usize>()
        {
            acc.fallback_functions_covered = Some(v);
        }
    }

    if files.is_empty() && !input.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "LCOV input did not contain any valid SF records",
        ));
    }

    Ok(assemble_report(CoverageFormat::Lcov, files))
}

/// Parses an Istanbul / V8 `coverage-final.json` report (Vitest / Jest / NYC).
pub fn parse_istanbul_json(input: &str) -> DcResult<CoverageReport> {
    let root: Value = serde_json::from_str(input).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to parse Istanbul coverage JSON: {err}"),
        )
    })?;

    let map = root.as_object().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Istanbul coverage JSON root must be an object mapping file paths to coverage entries",
        )
    })?;

    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();

    for (key_path, entry) in map {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let file_path = obj
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or(key_path.as_str());
        let normalized = normalize_rel_path(file_path);
        let acc = files.entry(normalized).or_default();

        // Statements -> line hits (max hit count among statements starting on each line)
        if let (Some(stmt_map), Some(stmt_counts)) = (
            obj.get("statementMap").and_then(Value::as_object),
            obj.get("s").and_then(Value::as_object),
        ) {
            for (stmt_id, loc) in stmt_map {
                let Some(line) = loc
                    .get("start")
                    .and_then(|s| s.get("line"))
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                else {
                    continue;
                };
                let hits = stmt_counts
                    .get(stmt_id)
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                acc.set_max_line_hit(line, hits);
            }
        }

        // Branches -> BranchCoverageHit
        if let (Some(br_map), Some(br_counts)) = (
            obj.get("branchMap").and_then(Value::as_object),
            obj.get("b").and_then(Value::as_object),
        ) {
            for (br_id, meta) in br_map {
                let block = br_id.parse::<u32>().unwrap_or(0);
                let default_line = meta
                    .get("line")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .or_else(|| {
                        meta.get("loc")
                            .and_then(|l| l.get("start"))
                            .and_then(|s| s.get("line"))
                            .and_then(Value::as_u64)
                            .and_then(|n| u32::try_from(n).ok())
                    })
                    .unwrap_or(0);

                let locations = meta.get("locations").and_then(Value::as_array);
                let counts = br_counts
                    .get(br_id)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();

                for (arm_idx, count_val) in counts.iter().enumerate() {
                    let hits = count_val.as_u64().unwrap_or(0);
                    let arm_line = locations
                        .and_then(|locs| locs.get(arm_idx))
                        .and_then(|loc| loc.get("start"))
                        .and_then(|s| s.get("line"))
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(default_line);
                    let line = if default_line > 0 {
                        default_line
                    } else {
                        arm_line
                    };
                    if line > 0 {
                        acc.add_branch_hit(line, block, arm_idx as u32, hits);
                    }
                }
            }
        }

        // Functions -> function hits
        if let (Some(fn_map), Some(fn_counts)) = (
            obj.get("fnMap").and_then(Value::as_object),
            obj.get("f").and_then(Value::as_object),
        ) {
            for (fn_id, meta) in fn_map {
                let fn_name = meta
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("{fn_id}:{n}"))
                    .unwrap_or_else(|| format!("fn_{fn_id}"));
                let hits = fn_counts.get(fn_id).and_then(Value::as_u64).unwrap_or(0);
                acc.add_function_hit(fn_name, hits);
            }
        }
    }

    Ok(assemble_report(CoverageFormat::IstanbulJson, files))
}

/// Parses a `cargo-llvm-cov --json` / `llvm-cov export` JSON payload into a unified `CoverageReport`.
pub fn parse_llvm_cov_json(input: &str) -> DcResult<CoverageReport> {
    let root: Value = serde_json::from_str(input).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to parse cargo-llvm-cov JSON: {err}"),
        )
    })?;

    let data_entries = root.get("data").and_then(Value::as_array).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "cargo-llvm-cov JSON missing top-level 'data' array",
        )
    })?;

    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();

    for data_block in data_entries {
        if let Some(file_list) = data_block.get("files").and_then(Value::as_array) {
            for file_obj in file_list {
                let Some(filename) = file_obj.get("filename").and_then(Value::as_str) else {
                    continue;
                };
                let normalized = normalize_rel_path(filename);
                let acc = files.entry(normalized).or_default();

                // Segments: [line, col, count, has_count, is_region_entry, (optional) is_gap_region]
                if let Some(segments) = file_obj.get("segments").and_then(Value::as_array) {
                    for seg in segments {
                        let Some(arr) = seg.as_array() else {
                            continue;
                        };
                        if arr.len() < 4 {
                            continue;
                        }
                        let Some(line) = arr[0].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                            continue;
                        };
                        let count = arr[2].as_u64().unwrap_or(0);
                        let has_count = arr[3].as_bool().unwrap_or(false);
                        let is_gap = arr.get(5).and_then(Value::as_bool).unwrap_or(false);
                        if has_count && !is_gap {
                            acc.set_max_line_hit(line, count);
                        }
                    }
                }

                // Branches: [line_start, col_start, line_end, col_end, true_count, false_count, ...]
                if let Some(branches) = file_obj.get("branches").and_then(Value::as_array) {
                    for (idx, br) in branches.iter().enumerate() {
                        let Some(arr) = br.as_array() else {
                            continue;
                        };
                        if arr.len() < 6 {
                            continue;
                        }
                        let Some(line) = arr[0].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                            continue;
                        };
                        let true_hits = arr[4].as_u64().unwrap_or(0);
                        let false_hits = arr[5].as_u64().unwrap_or(0);
                        let block = u32::try_from(idx).unwrap_or(0);
                        acc.add_branch_hit(line, block, 0, true_hits);
                        acc.add_branch_hit(line, block, 1, false_hits);
                    }
                }

                // Summary fallbacks (especially useful for function counts when `data[].functions` is omitted)
                if let Some(summary) = file_obj.get("summary") {
                    if let Some(lines) = summary.get("lines") {
                        acc.fallback_lines_total = lines
                            .get("count")
                            .and_then(Value::as_u64)
                            .map(|v| v as usize);
                        acc.fallback_lines_covered = lines
                            .get("covered")
                            .and_then(Value::as_u64)
                            .map(|v| v as usize);
                    }
                    if let Some(branches) = summary.get("branches") {
                        acc.fallback_branches_total = branches
                            .get("count")
                            .and_then(Value::as_u64)
                            .map(|v| v as usize);
                        acc.fallback_branches_covered = branches
                            .get("covered")
                            .and_then(Value::as_u64)
                            .map(|v| v as usize);
                    }
                    if let Some(funcs) = summary.get("functions") {
                        acc.fallback_functions_total = funcs
                            .get("count")
                            .and_then(Value::as_u64)
                            .map(|v| v as usize);
                        acc.fallback_functions_covered = funcs
                            .get("covered")
                            .and_then(Value::as_u64)
                            .map(|v| v as usize);
                    }
                }
            }
        }

        // Top-level function coverage entries in llvm-cov export
        if let Some(func_list) = data_block.get("functions").and_then(Value::as_array) {
            for func in func_list {
                let Some(name) = func.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let count = func.get("count").and_then(Value::as_u64).unwrap_or(0);
                let Some(first_file) = func
                    .get("filenames")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let normalized = normalize_rel_path(first_file);
                files
                    .entry(normalized)
                    .or_default()
                    .add_function_hit(name.to_string(), count);
            }
        }
    }

    Ok(assemble_report(CoverageFormat::LlvmCovJson, files))
}

/// Auto-detects coverage format (LCOV, Istanbul JSON, `cargo-llvm-cov` JSON, `coverage.py` JSON,
/// Cobertura XML, JaCoCo XML, or Go `coverprofile`) and parses it.
pub fn parse_coverage_auto(path_hint: Option<&Path>, content: &str) -> DcResult<CoverageReport> {
    parse_coverage_auto_in_workspace(path_hint, content, None)
}

/// Auto-detects and parses a coverage report while normalizing paths relative to `workspace_root`.
pub fn parse_coverage_auto_in_workspace(
    path_hint: Option<&Path>,
    content: &str,
    workspace_root: Option<&Path>,
) -> DcResult<CoverageReport> {
    let trimmed = content.trim_start();
    if let Some(path) = path_hint
        && let Some(ext) = path.extension().and_then(|e| e.to_str())
    {
        if ext.eq_ignore_ascii_case("info") || ext.eq_ignore_ascii_case("lcov") {
            return parse_lcov(content);
        }
        if ext.eq_ignore_ascii_case("out") && trimmed.starts_with("mode:") {
            return crate::coverage_ext::parse_go_coverprofile(content, workspace_root);
        }
    }

    if trimmed.starts_with("mode:") {
        return crate::coverage_ext::parse_go_coverprofile(content, workspace_root);
    }

    if trimmed.starts_with('<') {
        let lower_head: String = trimmed
            .chars()
            .take(512)
            .collect::<String>()
            .to_ascii_lowercase();
        if lower_head.contains("<report") || lower_head.contains("jacoco") {
            return crate::coverage_ext::parse_jacoco_xml(content, workspace_root);
        }
        if lower_head.contains("<coverage") {
            return crate::coverage_ext::parse_cobertura_xml(content, workspace_root);
        }
        return crate::coverage_ext::parse_jacoco_xml(content, workspace_root)
            .or_else(|_| crate::coverage_ext::parse_cobertura_xml(content, workspace_root));
    }

    if trimmed.starts_with('{') {
        let val: Value = serde_json::from_str(content).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("failed to parse coverage JSON: {err}"),
            )
        })?;
        if val.get("data").and_then(Value::as_array).is_some()
            || val
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|t| t.contains("llvm.coverage"))
        {
            return parse_llvm_cov_json(content);
        }
        if let Some(files_map) = val.get("files").and_then(Value::as_object)
            && (val.get("meta").is_some()
                || val.get("totals").is_some()
                || files_map
                    .values()
                    .any(|entry| entry.get("executed_lines").is_some()))
        {
            return crate::coverage_ext::parse_coverage_py_json(content, workspace_root);
        }
        return parse_istanbul_json(content);
    }

    parse_lcov(content)
}

/// Loads and auto-parses a coverage report file from disk.
pub fn load_coverage_file(path: &Path) -> DcResult<CoverageReport> {
    let content = fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    parse_coverage_auto(Some(path), &content)
}

/// Loads and auto-parses a coverage report file while resolving paths against `workspace_root`.
pub fn load_coverage_file_in_workspace(
    path: &Path,
    workspace_root: &Path,
) -> DcResult<CoverageReport> {
    let content = fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    parse_coverage_auto_in_workspace(Some(path), &content, Some(workspace_root))
}
