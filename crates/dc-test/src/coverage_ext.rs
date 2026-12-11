//! Extended code coverage parsers for Python (`coverage.py` JSON + Cobertura XML),
//! Java (JaCoCo XML), Go (`go test -coverprofile`), .NET (Coverlet Cobertura XML),
//! and PHPUnit (Cobertura XML).

use crate::coverage::{FileAccumulator, assemble_report};
use crate::models::{CoverageFormat, CoverageReport, normalize_rel_path};
use crate::xml_util::{XmlNode, parse_xml_elements};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Normalizes a coverage file path relative to `workspace_root` when possible.
fn normalize_cov_path(raw: &str, workspace_root: Option<&Path>) -> String {
    let norm = normalize_rel_path(raw.trim());
    if let Some(root) = workspace_root {
        let root_norm = normalize_rel_path(&root.to_string_lossy())
            .trim_end_matches('/')
            .to_string();
        if !root_norm.is_empty() {
            let prefix = format!("{root_norm}/");
            if let Some(stripped) = norm.strip_prefix(&prefix) {
                return normalize_rel_path(stripped);
            }
            if let Ok(canon) = dc_core::canonicalize(root) {
                let canon_norm = normalize_rel_path(&canon.to_string_lossy())
                    .trim_end_matches('/')
                    .to_string();
                let canon_prefix = format!("{canon_norm}/");
                if let Some(stripped) = norm.strip_prefix(&canon_prefix) {
                    return normalize_rel_path(stripped);
                }
            }
        }
    }
    norm
}

/// Parses a `coverage.py` JSON report (`coverage json` / `pytest --cov --cov-report=json`).
pub fn parse_coverage_py_json(
    input: &str,
    workspace_root: Option<&Path>,
) -> DcResult<CoverageReport> {
    let root: Value = serde_json::from_str(input).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to parse coverage.py JSON: {err}"),
        )
    })?;

    let files_obj = root
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "coverage.py JSON missing top-level 'files' object",
            )
        })?;

    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();

    for (raw_path, entry) in files_obj {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let normalized = normalize_cov_path(raw_path, workspace_root);
        if normalized.is_empty() {
            continue;
        }
        let acc = files.entry(normalized).or_default();

        if let Some(executed) = obj.get("executed_lines").and_then(Value::as_array) {
            for line_val in executed {
                if let Some(line) = line_val.as_u64().and_then(|v| u32::try_from(v).ok()) {
                    acc.set_max_line_hit(line, 1);
                }
            }
        }
        if let Some(missing) = obj.get("missing_lines").and_then(Value::as_array) {
            for line_val in missing {
                if let Some(line) = line_val.as_u64().and_then(|v| u32::try_from(v).ok()) {
                    acc.add_line_hit(line, 0);
                }
            }
        }

        // Branch arcs: `[from_line, to_line]`
        if let Some(exec_br) = obj.get("executed_branches").and_then(Value::as_array) {
            for (idx, br) in exec_br.iter().enumerate() {
                if let Some(line) = br
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    && line > 0
                {
                    acc.add_branch_hit(line, 0, idx as u32, 1);
                }
            }
        }
        if let Some(miss_br) = obj.get("missing_branches").and_then(Value::as_array) {
            for (idx, br) in miss_br.iter().enumerate() {
                if let Some(line) = br
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    && line > 0
                {
                    acc.add_branch_hit(line, 1, idx as u32, 0);
                }
            }
        }

        if let Some(functions) = obj.get("functions").and_then(Value::as_object) {
            for (fn_name, fn_val) in functions {
                if fn_name.trim().is_empty() {
                    continue;
                }
                let covered = fn_val
                    .get("summary")
                    .and_then(|s| s.get("covered_lines"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                acc.add_function_hit(fn_name.clone(), covered);
            }
        }

        if let Some(summary) = obj.get("summary") {
            if let Some(num_stmts) = summary.get("num_statements").and_then(Value::as_u64) {
                acc.fallback_lines_total = Some(num_stmts as usize);
            }
            if let Some(cov_lines) = summary.get("covered_lines").and_then(Value::as_u64) {
                acc.fallback_lines_covered = Some(cov_lines as usize);
            }
            if let Some(num_br) = summary.get("num_branches").and_then(Value::as_u64) {
                acc.fallback_branches_total = Some(num_br as usize);
            }
            if let Some(cov_br) = summary.get("covered_branches").and_then(Value::as_u64) {
                acc.fallback_branches_covered = Some(cov_br as usize);
            }
        }
    }

    Ok(assemble_report(CoverageFormat::CoveragePyJson, files))
}

/// Parses a JaCoCo XML report (`target/site/jacoco/jacoco.xml`,
/// `build/reports/jacoco/test/jacocoTestReport.xml`).
pub fn parse_jacoco_xml(input: &str, workspace_root: Option<&Path>) -> DcResult<CoverageReport> {
    let roots = parse_xml_elements(input);
    let mut packages: Vec<&XmlNode> = Vec::new();
    for root in &roots {
        root.collect_named("package", &mut packages);
    }

    if packages.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "JaCoCo XML report did not contain any <package> elements",
        ));
    }

    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();

    for pkg in packages {
        let pkg_name = pkg.attr("name").unwrap_or("").trim().trim_matches('/');
        for sf in pkg.children_named("sourcefile") {
            let Some(sf_name) = sf.attr("name").map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let rel_path = resolve_java_source_path(pkg_name, sf_name, workspace_root);
            let acc = files.entry(rel_path).or_default();

            for line_el in sf.children_named("line") {
                let Some(nr) = line_el.attr("nr").and_then(|v| v.parse::<u32>().ok()) else {
                    continue;
                };
                let ci = line_el
                    .attr("ci")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                let mb = line_el
                    .attr("mb")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);
                let cb = line_el
                    .attr("cb")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);

                acc.set_max_line_hit(nr, if ci > 0 { ci } else { 0 });
                let total_br = mb.saturating_add(cb);
                for idx in 0..total_br {
                    let hit = u64::from(idx < cb);
                    acc.add_branch_hit(nr, 0, idx, hit);
                }
            }

            for counter in sf.children_named("counter") {
                let kind = counter.attr("type").unwrap_or("");
                let missed = counter
                    .attr("missed")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let covered = counter
                    .attr("covered")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let total = missed.saturating_add(covered);
                match kind {
                    "LINE" => {
                        acc.fallback_lines_total = Some(total);
                        acc.fallback_lines_covered = Some(covered);
                    }
                    "BRANCH" => {
                        acc.fallback_branches_total = Some(total);
                        acc.fallback_branches_covered = Some(covered);
                    }
                    "METHOD" => {
                        acc.fallback_functions_total = Some(total);
                        acc.fallback_functions_covered = Some(covered);
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(assemble_report(CoverageFormat::JacocoXml, files))
}

fn resolve_java_source_path(
    pkg_name: &str,
    sf_name: &str,
    workspace_root: Option<&Path>,
) -> String {
    let rel_suffix = if pkg_name.is_empty() {
        sf_name.to_string()
    } else {
        format!("{pkg_name}/{sf_name}")
    };
    if let Some(root) = workspace_root {
        for base in [
            "src/main/java",
            "src/test/java",
            "src/main/kotlin",
            "src/test/kotlin",
            "src",
        ] {
            let candidate = root.join(base).join(&rel_suffix);
            if candidate.is_file() {
                return normalize_rel_path(&format!("{base}/{rel_suffix}"));
            }
        }
    }
    normalize_rel_path(&rel_suffix)
}

/// Parses a Cobertura XML report (`coverage.xml`, `pytest --cov --cov-report=xml`,
/// `.NET` Coverlet `coverage.cobertura.xml`, PHPUnit `--coverage-cobertura`).
pub fn parse_cobertura_xml(input: &str, workspace_root: Option<&Path>) -> DcResult<CoverageReport> {
    let roots = parse_xml_elements(input);
    let mut classes: Vec<&XmlNode> = Vec::new();
    for root in &roots {
        root.collect_named("class", &mut classes);
    }

    if classes.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Cobertura XML report did not contain any <class> elements",
        ));
    }

    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();

    for cls in classes {
        let Some(filename) = cls
            .attr("filename")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let normalized = normalize_cov_path(filename, workspace_root);
        let acc = files.entry(normalized).or_default();

        if let Some(methods_el) = cls.child("methods") {
            for method in methods_el.children_named("method") {
                let m_name = method.attr("name").unwrap_or("method");
                let mut hit = 0u64;
                if let Some(lines_el) = method.child("lines") {
                    for l in lines_el.children_named("line") {
                        let h = l
                            .attr("hits")
                            .and_then(|v| v.parse::<u64>().ok())
                            .unwrap_or(0);
                        hit = hit.max(h);
                    }
                } else if let Some(rate) =
                    method.attr("line-rate").and_then(|v| v.parse::<f64>().ok())
                    && rate > 0.0
                {
                    hit = 1;
                }
                acc.add_function_hit(m_name.to_string(), hit);
            }
        }

        if let Some(lines_el) = cls.child("lines") {
            for line_el in lines_el.children_named("line") {
                let Some(nr) = line_el.attr("number").and_then(|v| v.parse::<u32>().ok()) else {
                    continue;
                };
                let hits = line_el
                    .attr("hits")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                acc.add_line_hit(nr, hits);

                if line_el.attr("branch") == Some("true")
                    && let Some(cond) = line_el.attr("condition-coverage")
                    && let Some((covered_b, total_b)) = parse_cobertura_condition_coverage(cond)
                {
                    for idx in 0..total_b {
                        acc.add_branch_hit(nr, 0, idx, u64::from(idx < covered_b));
                    }
                }
            }
        }
    }

    Ok(assemble_report(CoverageFormat::CoberturaXml, files))
}

fn parse_cobertura_condition_coverage(raw: &str) -> Option<(u32, u32)> {
    // Example: `50% (1/2)`
    let open = raw.find('(')?;
    let close = raw[open + 1..].find(')')?;
    let inside = &raw[open + 1..open + 1 + close];
    let (cov_s, tot_s) = inside.split_once('/')?;
    let cov = cov_s.trim().parse::<u32>().ok()?;
    let tot = tot_s.trim().parse::<u32>().ok()?;
    Some((cov, tot))
}

/// Parses a Go `go test -coverprofile` file (`mode: set|count|atomic`).
///
/// Strips the Go module path declared in `<workspace_root>/go.mod` so file paths map directly
/// onto workspace-relative `.go` paths for the Coverage Grid and Editor Gutter.
pub fn parse_go_coverprofile(
    input: &str,
    workspace_root: Option<&Path>,
) -> DcResult<CoverageReport> {
    let go_module = workspace_root.and_then(read_go_module_path);
    let mut files: BTreeMap<String, FileAccumulator> = BTreeMap::new();
    let mut saw_mode = false;
    let mut saw_record = false;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("mode:") {
            saw_mode = true;
            continue;
        }

        // Format: `<file>:<startLine>.<startCol>,<endLine>.<endCol> <numStmt> <count>`
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let Ok(count) = parts[2].parse::<u64>() else {
            continue;
        };
        let Some((raw_file, span)) = parts[0].rsplit_once(':') else {
            continue;
        };
        let Some((start_pos, end_pos)) = span.split_once(',') else {
            continue;
        };
        let Some(start_line) = start_pos
            .split('.')
            .next()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(end_line) = end_pos
            .split('.')
            .next()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };

        let rel_file = resolve_go_cover_file_path(raw_file, go_module.as_deref(), workspace_root);
        let acc = files.entry(rel_file).or_default();
        let lo = start_line.min(end_line);
        let hi = start_line.max(end_line);
        for ln in lo..=hi {
            acc.set_max_line_hit(ln, count);
        }
        saw_record = true;
    }

    if !saw_mode && !saw_record && !input.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Go coverprofile missing 'mode:' header and valid block entries",
        ));
    }

    Ok(assemble_report(CoverageFormat::GoCoverProfile, files))
}

/// Reads the `module <path>` directive from `<workspace_root>/go.mod` if present.
pub fn read_go_module_path(workspace_root: &Path) -> Option<String> {
    let raw = fs::read_to_string(workspace_root.join("go.mod")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("module ") {
            let mod_path = rest.split_whitespace().next()?.trim_matches('"');
            if !mod_path.is_empty() {
                return Some(mod_path.to_string());
            }
        }
    }
    None
}

fn resolve_go_cover_file_path(
    raw_file: &str,
    go_module: Option<&str>,
    workspace_root: Option<&Path>,
) -> String {
    let norm = normalize_cov_path(raw_file, workspace_root);
    if let Some(module) = go_module {
        let mod_prefix = format!("{}/", module.trim_end_matches('/'));
        if let Some(stripped) = norm.strip_prefix(&mod_prefix) {
            return normalize_rel_path(stripped);
        }
    }
    norm
}
