use super::{
    ImportUpdateEdit, SafeDeleteUsage, TS_JS_EXTENSIONS, lowercase_extension,
    normalize_lexical_path, normalize_slashes, paths_equal, relative_path_between,
    split_line_ending, split_lines_preserving_endings, strip_ts_js_extension,
};
use crate::error::{DcError, DcErrorCode, DcResult};
use regex::Regex;
use std::path::{Path, PathBuf};

pub(super) struct ImportRegexes {
    ts_js: Regex,
    rust_mod: Regex,
}

impl ImportRegexes {
    pub(super) fn compile() -> DcResult<Self> {
        let ts_js = Regex::new(
            r#"(?:\bfrom\s+|(?:^|[^\w$])import\s*\(\s*|(?:^|[^\w$])import\s+|(?:^|[^\w$])require\s*\(\s*)(?:'([^']+)'|"([^"]+)")"#,
        )
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Invalid TS regex: {err}")))?;

        let rust_mod =
            Regex::new(r#"(?:^|\s)(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;"#)
                .map_err(|err| {
                    DcError::new(DcErrorCode::Internal, format!("Invalid Rust regex: {err}"))
                })?;

        Ok(Self { ts_js, rust_mod })
    }
}

#[derive(Debug, Clone)]
pub(super) struct RustModuleInfo {
    pub(super) src_root: PathBuf,
    parent_dir: PathBuf,
    segments: Vec<String>,
    mod_name: String,
}

pub(super) fn rust_module_info(path: &Path) -> Option<RustModuleInfo> {
    if lowercase_extension(path).as_deref() != Some("rs") {
        return None;
    }
    let file_stem = path.file_stem()?.to_str()?;
    if file_stem == "lib" || file_stem == "main" {
        return None;
    }

    let parent_dir = path.parent()?.to_path_buf();
    let mut cursor = path.parent();
    let mut src_root: Option<PathBuf> = None;
    while let Some(dir) = cursor {
        if dir.file_name().and_then(|n| n.to_str()) == Some("src") {
            src_root = Some(dir.to_path_buf());
            break;
        }
        cursor = dir.parent();
    }
    let src_root = src_root?;
    let rel = path.strip_prefix(&src_root).ok()?;

    let mut segments: Vec<String> = Vec::new();
    let comps: Vec<&std::ffi::OsStr> = rel.components().map(|c| c.as_os_str()).collect();
    for (idx, comp) in comps.iter().enumerate() {
        let text = comp.to_str()?;
        if idx + 1 == comps.len() {
            if file_stem != "mod" {
                segments.push(file_stem.to_string());
            }
        } else {
            segments.push(text.to_string());
        }
    }
    if segments.is_empty() {
        return None;
    }

    let mod_name = segments.last()?.clone();
    let decl_parent = if file_stem == "mod" {
        parent_dir.parent().unwrap_or(&parent_dir).to_path_buf()
    } else {
        parent_dir
    };

    Some(RustModuleInfo {
        src_root,
        parent_dir: decl_parent,
        segments,
        mod_name,
    })
}

#[derive(Debug, Clone, Copy)]
enum SpecifierStyle {
    NoExt,
    DirectoryIndex,
    ExplicitExt,
    MappedJsForTs,
}

fn match_ts_js_specifier(
    importer_dir: &Path,
    specifier: &str,
    target_abs: &Path,
) -> Option<SpecifierStyle> {
    if !specifier.starts_with("./") && !specifier.starts_with("../") && specifier != "." {
        return None;
    }

    let resolved = normalize_lexical_path(&importer_dir.join(specifier));
    if paths_equal(&resolved, target_abs) {
        return Some(SpecifierStyle::ExplicitExt);
    }

    // Extensionless import matching `<stem>.ts` / `.tsx` / `.js` etc.
    if let Some(target_ext) = lowercase_extension(target_abs)
        && TS_JS_EXTENSIONS.contains(&target_ext.as_str())
    {
        let stripped_target = target_abs.with_extension("");
        if paths_equal(&resolved, &stripped_target) {
            return Some(SpecifierStyle::NoExt);
        }

        // TypeScript ESM style: `./foo.js` -> `foo.ts`
        if let Some(spec_ext) = lowercase_extension(&resolved)
            && matches!(spec_ext.as_str(), "js" | "jsx" | "mjs" | "cjs")
            && matches!(target_ext.as_str(), "ts" | "tsx" | "mts" | "cts")
            && paths_equal(&resolved.with_extension(""), &stripped_target)
        {
            return Some(SpecifierStyle::MappedJsForTs);
        }

        // Directory index import: `./dir` -> `dir/index.ts`
        if target_abs.file_stem().and_then(|s| s.to_str()) == Some("index")
            && let Some(index_dir) = target_abs.parent()
            && paths_equal(&resolved, index_dir)
        {
            return Some(SpecifierStyle::DirectoryIndex);
        }
    }

    None
}

fn format_ts_js_specifier(
    importer_dir: &Path,
    new_abs: &Path,
    style: SpecifierStyle,
    original_specifier: &str,
) -> String {
    let target_for_rel = match style {
        SpecifierStyle::ExplicitExt => new_abs.to_path_buf(),
        SpecifierStyle::NoExt => strip_ts_js_extension(new_abs),
        SpecifierStyle::MappedJsForTs => {
            let orig_ext = Path::new(original_specifier)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("js");
            new_abs.with_extension(orig_ext)
        }
        SpecifierStyle::DirectoryIndex => {
            if new_abs.file_stem().and_then(|s| s.to_str()) == Some("index") {
                new_abs
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| strip_ts_js_extension(new_abs))
            } else {
                strip_ts_js_extension(new_abs)
            }
        }
    };

    let rel = relative_path_between(importer_dir, &target_for_rel);
    if rel.is_empty() || rel == "." {
        match style {
            SpecifierStyle::DirectoryIndex => "./".to_string(),
            _ => "./index".to_string(),
        }
    } else if rel.starts_with("../") || rel.starts_with("./") {
        rel
    } else {
        format!("./{rel}")
    }
}

pub(super) fn rewrite_inbound_ts_js_imports(
    file_path: &Path,
    rel_path: &str,
    content: &str,
    old_abs: &Path,
    new_abs: &Path,
    regexes: &ImportRegexes,
) -> (String, Vec<ImportUpdateEdit>) {
    let Some(importer_dir) = file_path.parent() else {
        return (content.to_string(), Vec::new());
    };
    let file_path_str = normalize_slashes(&file_path.to_string_lossy());
    let mut edits = Vec::new();
    let mut out = String::with_capacity(content.len());

    for (idx, line_with_ending) in split_lines_preserving_endings(content)
        .into_iter()
        .enumerate()
    {
        let (line_body, ending) = split_line_ending(line_with_ending);
        let mut replacements: Vec<(usize, usize, String, String)> = Vec::new();

        for caps in regexes.ts_js.captures_iter(line_body) {
            let Some(m) = caps.get(1).or_else(|| caps.get(2)) else {
                continue;
            };
            let old_spec = m.as_str();
            if let Some(style) = match_ts_js_specifier(importer_dir, old_spec, old_abs) {
                let new_spec = format_ts_js_specifier(importer_dir, new_abs, style, old_spec);
                if new_spec != old_spec {
                    replacements.push((m.start(), m.end(), old_spec.to_string(), new_spec));
                }
            }
        }

        if replacements.is_empty() {
            out.push_str(line_with_ending);
            continue;
        }

        let updated_line = apply_line_replacements(line_body, &replacements);
        for (_, _, old_spec, new_spec) in replacements {
            edits.push(ImportUpdateEdit {
                file_path: file_path_str.clone(),
                rel_path: rel_path.to_string(),
                line: idx + 1,
                old_import: old_spec,
                new_import: new_spec,
                line_before: line_body.to_string(),
                line_after: updated_line.clone(),
            });
        }
        out.push_str(&updated_line);
        out.push_str(ending);
    }

    (out, edits)
}

pub(super) fn rewrite_outbound_ts_js_imports(
    old_abs: &Path,
    new_abs: &Path,
    rel_path: &str,
    content: &str,
    regexes: &ImportRegexes,
) -> (String, Vec<ImportUpdateEdit>) {
    let (Some(old_dir), Some(new_dir)) = (old_abs.parent(), new_abs.parent()) else {
        return (content.to_string(), Vec::new());
    };
    let file_path_str = normalize_slashes(&new_abs.to_string_lossy());
    let mut edits = Vec::new();
    let mut out = String::with_capacity(content.len());

    for (idx, line_with_ending) in split_lines_preserving_endings(content)
        .into_iter()
        .enumerate()
    {
        let (line_body, ending) = split_line_ending(line_with_ending);
        let mut replacements: Vec<(usize, usize, String, String)> = Vec::new();

        for caps in regexes.ts_js.captures_iter(line_body) {
            let Some(m) = caps.get(1).or_else(|| caps.get(2)) else {
                continue;
            };
            let old_spec = m.as_str();
            if !old_spec.starts_with("./") && !old_spec.starts_with("../") {
                continue;
            }
            let target_logical = normalize_lexical_path(&old_dir.join(old_spec));
            let rel = relative_path_between(new_dir, &target_logical);
            let new_spec = if rel.starts_with("../") || rel.starts_with("./") {
                rel
            } else if rel.is_empty() || rel == "." {
                "./".to_string()
            } else {
                format!("./{rel}")
            };

            if new_spec != old_spec {
                replacements.push((m.start(), m.end(), old_spec.to_string(), new_spec));
            }
        }

        if replacements.is_empty() {
            out.push_str(line_with_ending);
            continue;
        }

        let updated_line = apply_line_replacements(line_body, &replacements);
        for (_, _, old_spec, new_spec) in replacements {
            edits.push(ImportUpdateEdit {
                file_path: file_path_str.clone(),
                rel_path: rel_path.to_string(),
                line: idx + 1,
                old_import: old_spec,
                new_import: new_spec,
                line_before: line_body.to_string(),
                line_after: updated_line.clone(),
            });
        }
        out.push_str(&updated_line);
        out.push_str(ending);
    }

    (out, edits)
}

pub(super) fn rewrite_rust_references(
    file_path: &Path,
    rel_path: &str,
    content: &str,
    old_info: &RustModuleInfo,
    new_info: &RustModuleInfo,
    regexes: &ImportRegexes,
) -> (String, Vec<ImportUpdateEdit>) {
    let old_crate_path = format!("crate::{}", old_info.segments.join("::"));
    let new_crate_path = format!("crate::{}", new_info.segments.join("::"));
    let same_decl_dir = paths_equal(&old_info.parent_dir, &new_info.parent_dir);
    let is_decl_owner = is_rust_mod_owner(file_path, &old_info.parent_dir);
    let file_path_str = normalize_slashes(&file_path.to_string_lossy());

    let crate_pattern = format!(r"\b{}\b", regex::escape(&old_crate_path));
    let Ok(crate_re) = Regex::new(&crate_pattern) else {
        return (content.to_string(), Vec::new());
    };

    let mut edits = Vec::new();
    let mut out = String::with_capacity(content.len());

    for (idx, line_with_ending) in split_lines_preserving_endings(content)
        .into_iter()
        .enumerate()
    {
        let (line_body, ending) = split_line_ending(line_with_ending);
        let mut replacements: Vec<(usize, usize, String, String)> = Vec::new();

        if old_crate_path != new_crate_path {
            for m in crate_re.find_iter(line_body) {
                replacements.push((
                    m.start(),
                    m.end(),
                    old_crate_path.clone(),
                    new_crate_path.clone(),
                ));
            }
        }

        if same_decl_dir && is_decl_owner && old_info.mod_name != new_info.mod_name {
            for caps in regexes.rust_mod.captures_iter(line_body) {
                if let Some(m) = caps.get(1)
                    && m.as_str() == old_info.mod_name
                {
                    replacements.push((
                        m.start(),
                        m.end(),
                        format!("mod {}", old_info.mod_name),
                        format!("mod {}", new_info.mod_name),
                    ));
                }
            }
        }

        if replacements.is_empty() {
            out.push_str(line_with_ending);
            continue;
        }

        // Build actual text replacements (for `mod name`, replace only the identifier span).
        let text_replacements: Vec<(usize, usize, String, String)> = replacements
            .iter()
            .map(|(s, e, old_label, new_label)| {
                let rep = if let Some(new_mod_ident) = new_label.strip_prefix("mod ") {
                    new_mod_ident.to_string()
                } else {
                    new_label.clone()
                };
                (*s, *e, old_label.clone(), rep)
            })
            .collect();

        let updated_line = apply_line_replacements(line_body, &text_replacements);
        for (_, _, old_label, new_label) in replacements {
            edits.push(ImportUpdateEdit {
                file_path: file_path_str.clone(),
                rel_path: rel_path.to_string(),
                line: idx + 1,
                old_import: old_label,
                new_import: new_label,
                line_before: line_body.to_string(),
                line_after: updated_line.clone(),
            });
        }
        out.push_str(&updated_line);
        out.push_str(ending);
    }

    (out, edits)
}

pub(super) fn collect_ts_js_delete_usages(
    file_path: &Path,
    rel_path: &str,
    content: &str,
    target_abs: &Path,
    regexes: &ImportRegexes,
    usages: &mut Vec<SafeDeleteUsage>,
) {
    let Some(importer_dir) = file_path.parent() else {
        return;
    };
    let file_path_str = normalize_slashes(&file_path.to_string_lossy());

    for (idx, line) in content.lines().enumerate() {
        for caps in regexes.ts_js.captures_iter(line) {
            let Some(m) = caps.get(1).or_else(|| caps.get(2)) else {
                continue;
            };
            if match_ts_js_specifier(importer_dir, m.as_str(), target_abs).is_some() {
                usages.push(SafeDeleteUsage {
                    file_path: file_path_str.clone(),
                    rel_path: rel_path.to_string(),
                    line: idx + 1,
                    column: line[..m.start()].chars().count() + 1,
                    line_text: line.trim().to_string(),
                    reference_kind: "tsImport".to_string(),
                });
            }
        }
    }
}

pub(super) fn collect_rust_delete_usages(
    file_path: &Path,
    rel_path: &str,
    content: &str,
    rust_info: &RustModuleInfo,
    regexes: &ImportRegexes,
    usages: &mut Vec<SafeDeleteUsage>,
) {
    let crate_path = format!("crate::{}", rust_info.segments.join("::"));
    let crate_pattern = format!(r"\b{}\b", regex::escape(&crate_path));
    let Ok(crate_re) = Regex::new(&crate_pattern) else {
        return;
    };
    let is_decl_owner = is_rust_mod_owner(file_path, &rust_info.parent_dir);
    let file_path_str = normalize_slashes(&file_path.to_string_lossy());

    for (idx, line) in content.lines().enumerate() {
        for m in crate_re.find_iter(line) {
            usages.push(SafeDeleteUsage {
                file_path: file_path_str.clone(),
                rel_path: rel_path.to_string(),
                line: idx + 1,
                column: line[..m.start()].chars().count() + 1,
                line_text: line.trim().to_string(),
                reference_kind: "rustUse".to_string(),
            });
        }
        if is_decl_owner {
            for caps in regexes.rust_mod.captures_iter(line) {
                if let Some(m) = caps.get(1)
                    && m.as_str() == rust_info.mod_name
                {
                    usages.push(SafeDeleteUsage {
                        file_path: file_path_str.clone(),
                        rel_path: rel_path.to_string(),
                        line: idx + 1,
                        column: line[..m.start()].chars().count() + 1,
                        line_text: line.trim().to_string(),
                        reference_kind: "rustMod".to_string(),
                    });
                }
            }
        }
    }
}

fn is_rust_mod_owner(file_path: &Path, target_parent_dir: &Path) -> bool {
    let Some(file_dir) = file_path.parent() else {
        return false;
    };
    let stem = file_path.file_stem().and_then(|s| s.to_str());
    if paths_equal(file_dir, target_parent_dir) && matches!(stem, Some("lib" | "main" | "mod")) {
        return true;
    }
    // Modern Rust 2018+ `foo.rs` declaring submodules inside `foo/`.
    if let (Some(target_dir_name), Some(target_grandparent)) = (
        target_parent_dir.file_name().and_then(|n| n.to_str()),
        target_parent_dir.parent(),
    ) && paths_equal(file_dir, target_grandparent)
        && stem == Some(target_dir_name)
    {
        return true;
    }
    false
}

fn apply_line_replacements(line: &str, replacements: &[(usize, usize, String, String)]) -> String {
    let mut sorted = replacements.to_vec();
    sorted.sort_by_key(|(start, _, _, _)| *start);
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0;
    for (start, end, _, replacement) in sorted {
        if start < cursor || end > line.len() {
            continue;
        }
        out.push_str(&line[cursor..start]);
        out.push_str(&replacement);
        cursor = end;
    }
    out.push_str(&line[cursor..]);
    out
}
