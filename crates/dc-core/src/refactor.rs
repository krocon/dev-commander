use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_bytes, resolve_confined_path};
use crate::local_history::{HistoryAction, LocalHistoryStore};
use ignore::WalkBuilder;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

const MAX_SCAN_FILE_BYTES: u64 = 4 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8_192;
const TS_JS_EXTENSIONS: &[&str] = &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
const SCAN_TS_JS_EXTENSIONS: &[&str] = &[
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "vue", "svelte",
];

/// A single import/module path edit produced by a safe move or rename preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ImportUpdateEdit {
    pub file_path: String,
    pub rel_path: String,
    pub line: usize,
    pub old_import: String,
    pub new_import: String,
    pub line_before: String,
    pub line_after: String,
}

/// Result of previewing or applying a safe file move/rename across a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SafeMovePreview {
    pub old_path: String,
    pub new_path: String,
    pub edits: Vec<ImportUpdateEdit>,
    pub affected_files: usize,
    pub history_snapshot_ids: Vec<String>,
}

/// A reference to a file discovered before deleting it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SafeDeleteUsage {
    pub file_path: String,
    pub rel_path: String,
    pub line: usize,
    pub column: usize,
    pub line_text: String,
    pub reference_kind: String,
}

/// Report returned by `check_safe_delete` listing all detected workspace references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SafeDeleteReport {
    pub target_path: String,
    pub can_safely_delete: bool,
    pub usages: Vec<SafeDeleteUsage>,
}

struct ComputedMovePlan {
    old_abs: PathBuf,
    new_abs: PathBuf,
    preview: SafeMovePreview,
    rewritten_files: BTreeMap<PathBuf, String>,
    moved_file_updated_content: Option<String>,
}

/// Previews all TypeScript/JavaScript/Rust import and module path updates required when moving
/// `old_path` to `new_path` inside `workspace_root`, without modifying any files on disk.
pub fn preview_safe_move_file(
    workspace_root: &Path,
    old_path: &Path,
    new_path: &Path,
) -> DcResult<SafeMovePreview> {
    let plan = compute_safe_move_plan(workspace_root, old_path, new_path)?;
    Ok(plan.preview)
}

/// Executes a safe file move from `old_path` to `new_path`, updating all referencing TS/JS/Rust
/// imports and recording Local History snapshots in `config_dir/local-history` before writing.
pub fn apply_safe_move_file(
    workspace_root: &Path,
    old_path: &Path,
    new_path: &Path,
    config_dir: &Path,
) -> DcResult<SafeMovePreview> {
    let mut plan = compute_safe_move_plan(workspace_root, old_path, new_path)?;
    if plan.old_abs == plan.new_abs {
        return Ok(plan.preview);
    }

    let history = LocalHistoryStore::new(config_dir.join("local-history"));
    let mut snapshot_ids: Vec<String> = Vec::new();

    // 1. Snapshot the moved file before removing/writing.
    let original_bytes =
        std::fs::read(&plan.old_abs).map_err(|err| DcError::from_io(err, &plan.old_abs))?;
    let new_rel = relative_posix(workspace_root, &plan.new_abs);
    let move_snap = history.record_snapshot(
        &plan.old_abs,
        &original_bytes,
        HistoryAction::Rename,
        Some(format!("Safe move to {new_rel}")),
    )?;
    snapshot_ids.push(move_snap.id);

    // 2. Snapshot every referencing file before modifying it and keep originals for rollback.
    let mut original_refs: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(plan.rewritten_files.len());
    for target_file in plan.rewritten_files.keys() {
        let before =
            std::fs::read(target_file).map_err(|err| DcError::from_io(err, target_file))?;
        let snap = history.record_snapshot(
            target_file,
            &before,
            HistoryAction::BatchReplace,
            Some(format!("Update imports for move to {new_rel}")),
        )?;
        snapshot_ids.push(snap.id);
        original_refs.push((target_file.clone(), before));
    }

    // 3. Write destination file atomically FIRST (keep source intact until all writes succeed).
    if let Some(updated_content) = &plan.moved_file_updated_content {
        atomic_write_bytes(&plan.new_abs, updated_content.as_bytes())?;
    } else {
        atomic_write_bytes(&plan.new_abs, &original_bytes)?;
    }

    // 4. Write all updated referencing files atomically; roll back on error so source is never lost.
    let mut written_refs: Vec<PathBuf> = Vec::new();
    for (target_file, updated) in &plan.rewritten_files {
        if let Err(err) = atomic_write_bytes(target_file, updated.as_bytes()) {
            let _ = std::fs::remove_file(&plan.new_abs);
            for rolled_path in written_refs {
                if let Some((_, orig)) = original_refs.iter().find(|(p, _)| p == &rolled_path) {
                    let _ = atomic_write_bytes(&rolled_path, orig);
                }
            }
            return Err(err);
        }
        written_refs.push(target_file.clone());
    }

    // 5. Only remove original file after destination and all import updates succeeded.
    std::fs::remove_file(&plan.old_abs).map_err(|err| DcError::from_io(err, &plan.old_abs))?;

    plan.preview.history_snapshot_ids = snapshot_ids;
    Ok(plan.preview)
}

/// Scans `workspace_root` for TS/JS and Rust imports/module declarations referencing `target_path`
/// before deleting the file.
pub fn check_safe_delete(workspace_root: &Path, target_path: &Path) -> DcResult<SafeDeleteReport> {
    validate_workspace_root(workspace_root)?;
    let canon_root = std::fs::canonicalize(workspace_root)
        .map_err(|err| DcError::from_io(err, workspace_root))?;
    let confined_target = resolve_confined_path(workspace_root, target_path)?;
    let root = normalize_lexical_path(workspace_root);
    let target_abs = match confined_target.strip_prefix(&canon_root) {
        Ok(rel) => root.join(rel),
        Err(_) => confined_target,
    };

    if !target_abs.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Target file does not exist",
            &target_abs,
        ));
    }
    if !target_abs.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Safe delete target must be a file",
            &target_abs,
        ));
    }

    let regexes = ImportRegexes::compile()?;
    let target_rust_mod = rust_module_info(&target_abs);
    let mut usages: Vec<SafeDeleteUsage> = Vec::new();

    for file_path in walk_workspace_source_files(&root) {
        if paths_equal(&file_path, &target_abs) {
            continue;
        }
        let Some(content) = read_utf8_source(&file_path) else {
            continue;
        };
        let rel_path = relative_posix(&root, &file_path);
        let ext = lowercase_extension(&file_path);

        if is_ts_js_scannable(ext.as_deref()) {
            collect_ts_js_delete_usages(
                &file_path,
                &rel_path,
                &content,
                &target_abs,
                &regexes,
                &mut usages,
            );
        } else if ext.as_deref() == Some("rs")
            && let Some(ref rust_info) = target_rust_mod
        {
            collect_rust_delete_usages(
                &file_path,
                &rel_path,
                &content,
                rust_info,
                &regexes,
                &mut usages,
            );
        }
    }

    usages.sort_by(|a, b| {
        a.rel_path
            .cmp(&b.rel_path)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.column.cmp(&b.column))
    });

    Ok(SafeDeleteReport {
        target_path: normalize_slashes(&target_abs.to_string_lossy()),
        can_safely_delete: usages.is_empty(),
        usages,
    })
}

fn compute_safe_move_plan(
    workspace_root: &Path,
    old_path: &Path,
    new_path: &Path,
) -> DcResult<ComputedMovePlan> {
    validate_workspace_root(workspace_root)?;
    let canon_root = std::fs::canonicalize(workspace_root)
        .map_err(|err| DcError::from_io(err, workspace_root))?;
    let confined_old = resolve_confined_path(workspace_root, old_path)?;
    let confined_new = resolve_confined_path(workspace_root, new_path)?;
    let root = normalize_lexical_path(workspace_root);
    let old_abs = match confined_old.strip_prefix(&canon_root) {
        Ok(rel) => root.join(rel),
        Err(_) => confined_old,
    };
    let new_abs = match confined_new.strip_prefix(&canon_root) {
        Ok(rel) => root.join(rel),
        Err(_) => confined_new,
    };

    if !old_abs.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Source file does not exist",
            &old_abs,
        ));
    }
    if !old_abs.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Safe move source must be a regular file",
            &old_abs,
        ));
    }
    if old_abs == new_abs {
        return Ok(ComputedMovePlan {
            preview: SafeMovePreview {
                old_path: normalize_slashes(&old_abs.to_string_lossy()),
                new_path: normalize_slashes(&new_abs.to_string_lossy()),
                edits: Vec::new(),
                affected_files: 0,
                history_snapshot_ids: Vec::new(),
            },
            old_abs,
            new_abs,
            rewritten_files: BTreeMap::new(),
            moved_file_updated_content: None,
        });
    }
    if new_abs.exists() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "Destination file already exists",
            &new_abs,
        ));
    }

    let regexes = ImportRegexes::compile()?;
    let old_rust_mod = rust_module_info(&old_abs);
    let new_rust_mod = rust_module_info(&new_abs);

    let mut edits: Vec<ImportUpdateEdit> = Vec::new();
    let mut rewritten_files: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut moved_file_updated_content: Option<String> = None;

    // 1. Rewrite outbound relative TS/JS imports inside the moved file itself if its directory changed.
    let old_ext = lowercase_extension(&old_abs);
    if is_ts_js_scannable(old_ext.as_deref())
        && old_abs.parent() != new_abs.parent()
        && let Some(content) = read_utf8_source(&old_abs)
    {
        let rel_path = relative_posix(&root, &new_abs);
        let (updated, file_edits) =
            rewrite_outbound_ts_js_imports(&old_abs, &new_abs, &rel_path, &content, &regexes);
        if !file_edits.is_empty() {
            edits.extend(file_edits);
            moved_file_updated_content = Some(updated);
        }
    }

    // 2. Scan all workspace source files for inbound references to `old_abs`.
    for file_path in walk_workspace_source_files(&root) {
        if paths_equal(&file_path, &old_abs) {
            continue;
        }
        let Some(content) = read_utf8_source(&file_path) else {
            continue;
        };
        let rel_path = relative_posix(&root, &file_path);
        let ext = lowercase_extension(&file_path);

        if is_ts_js_scannable(ext.as_deref()) {
            let (updated, file_edits) = rewrite_inbound_ts_js_imports(
                &file_path, &rel_path, &content, &old_abs, &new_abs, &regexes,
            );
            if !file_edits.is_empty() {
                edits.extend(file_edits);
                rewritten_files.insert(file_path, updated);
            }
        } else if ext.as_deref() == Some("rs")
            && let (Some(old_info), Some(new_info)) = (&old_rust_mod, &new_rust_mod)
            && paths_equal(&old_info.src_root, &new_info.src_root)
        {
            let (updated, file_edits) = rewrite_rust_references(
                &file_path, &rel_path, &content, old_info, new_info, &regexes,
            );
            if !file_edits.is_empty() {
                edits.extend(file_edits);
                rewritten_files.insert(file_path, updated);
            }
        }
    }

    edits.sort_by(|a, b| {
        a.rel_path
            .cmp(&b.rel_path)
            .then_with(|| a.line.cmp(&b.line))
    });
    let affected_set: HashSet<&str> = edits.iter().map(|e| e.file_path.as_str()).collect();
    let affected_files = affected_set.len();

    Ok(ComputedMovePlan {
        preview: SafeMovePreview {
            old_path: normalize_slashes(&old_abs.to_string_lossy()),
            new_path: normalize_slashes(&new_abs.to_string_lossy()),
            edits,
            affected_files,
            history_snapshot_ids: Vec::new(),
        },
        old_abs,
        new_abs,
        rewritten_files,
        moved_file_updated_content,
    })
}

struct ImportRegexes {
    ts_js: Regex,
    rust_mod: Regex,
}

impl ImportRegexes {
    fn compile() -> DcResult<Self> {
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
struct RustModuleInfo {
    src_root: PathBuf,
    parent_dir: PathBuf,
    segments: Vec<String>,
    mod_name: String,
}

fn rust_module_info(path: &Path) -> Option<RustModuleInfo> {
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

fn rewrite_inbound_ts_js_imports(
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

fn rewrite_outbound_ts_js_imports(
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

fn rewrite_rust_references(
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

fn collect_ts_js_delete_usages(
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

fn collect_rust_delete_usages(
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

fn split_lines_preserving_endings(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            lines.push(&text[start..=i]);
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn split_line_ending(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

fn walk_workspace_source_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .require_git(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .ignore(true)
        .parents(true)
        .filter_entry(|entry| {
            let name = entry.file_name();
            name != ".git" && name != "node_modules" && name != "target" && name != "dist"
        });

    for entry in builder.build().flatten() {
        if entry.file_type().is_some_and(|ft| ft.is_file()) {
            files.push(normalize_lexical_path(entry.path()));
        }
    }
    files.sort();
    files
}

fn read_utf8_source(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SCAN_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(BINARY_SNIFF_BYTES).any(|&b| b == 0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn validate_workspace_root(root: &Path) -> DcResult<()> {
    if !root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            root,
        ));
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }
    Ok(())
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn relative_path_between(from_dir: &Path, to_path: &Path) -> String {
    let from_comps: Vec<Component<'_>> = from_dir.components().collect();
    let to_comps: Vec<Component<'_>> = to_path.components().collect();

    let mut common = 0;
    while common < from_comps.len()
        && common < to_comps.len()
        && from_comps[common] == to_comps[common]
    {
        common += 1;
    }

    let mut segments: Vec<String> = Vec::new();
    for comp in &from_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            segments.push("..".to_string());
        }
    }
    for comp in &to_comps[common..] {
        if let Component::Normal(part) = comp {
            segments.push(part.to_string_lossy().into_owned());
        }
    }
    segments.join("/")
}

fn relative_posix(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    normalize_slashes(&rel.to_string_lossy())
}

fn strip_ts_js_extension(path: &Path) -> PathBuf {
    if let Some(ext) = lowercase_extension(path)
        && TS_JS_EXTENSIONS.contains(&ext.as_str())
    {
        return path.with_extension("");
    }
    path.to_path_buf()
}

fn is_ts_js_scannable(ext: Option<&str>) -> bool {
    ext.is_some_and(|e| SCAN_TS_JS_EXTENSIONS.contains(&e))
}

fn lowercase_extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    normalize_slashes(&a.to_string_lossy()) == normalize_slashes(&b.to_string_lossy())
}

fn normalize_slashes(raw: &str) -> String {
    raw.replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn previews_and_applies_safe_move_for_ts_and_records_local_history() {
        let ws = TempDir::new().expect("workspace temp dir");
        let cfg = TempDir::new().expect("config temp dir");

        let utils_dir = ws.path().join("src").join("utils");
        let core_dir = ws.path().join("src").join("core");
        let features_dir = ws.path().join("src").join("features");
        fs::create_dir_all(&utils_dir).expect("create utils");
        fs::create_dir_all(&features_dir).expect("create features");

        let shared_file = utils_dir.join("shared.ts");
        let helper_file = utils_dir.join("helper.ts");
        let app_file = features_dir.join("app.ts");

        fs::write(&shared_file, "export const VALUE = 42;\n").expect("write shared");
        fs::write(
            &helper_file,
            "import { VALUE } from './shared';\nexport const calc = () => VALUE * 2;\n",
        )
        .expect("write helper");
        fs::write(
            &app_file,
            "import { calc } from '../utils/helper';\nexport const run = () => calc();\n",
        )
        .expect("write app");

        let new_helper = core_dir.join("math.ts");
        let preview =
            preview_safe_move_file(ws.path(), &helper_file, &new_helper).expect("preview move");
        assert_eq!(preview.affected_files, 2);
        assert!(preview.history_snapshot_ids.is_empty());
        assert!(
            preview
                .edits
                .iter()
                .any(|e| e.old_import == "../utils/helper" && e.new_import == "../core/math")
        );
        assert!(
            preview
                .edits
                .iter()
                .any(|e| e.old_import == "./shared" && e.new_import == "../utils/shared")
        );
        // Preview must not touch disk.
        assert!(helper_file.exists());
        assert!(!new_helper.exists());

        let applied = apply_safe_move_file(ws.path(), &helper_file, &new_helper, cfg.path())
            .expect("apply move");
        assert!(!helper_file.exists());
        assert!(new_helper.exists());
        assert_eq!(applied.history_snapshot_ids.len(), 2);

        let updated_app = fs::read_to_string(&app_file).expect("read updated app");
        assert!(updated_app.contains("from '../core/math'"));

        let updated_math = fs::read_to_string(&new_helper).expect("read updated math");
        assert!(updated_math.contains("from '../utils/shared'"));

        // Verify local history snapshots exist and can restore prior contents.
        let history = LocalHistoryStore::new(cfg.path().join("local-history"));
        let app_snaps = history.list_snapshots(&app_file).expect("list app snaps");
        assert_eq!(app_snaps.len(), 1);
        let original_app = history
            .read_snapshot_content(&app_snaps[0].id)
            .expect("read original app snapshot");
        assert!(String::from_utf8_lossy(&original_app).contains("../utils/helper"));
    }

    #[test]
    fn rewrites_rust_mod_and_crate_use_paths_and_detects_safe_delete_usages() {
        let ws = TempDir::new().expect("workspace temp dir");
        let cfg = TempDir::new().expect("config temp dir");
        let src = ws.path().join("src");
        fs::create_dir_all(&src).expect("create src");

        let lib_rs = src.join("lib.rs");
        let helper_rs = src.join("helper.rs");
        let consumer_rs = src.join("consumer.rs");
        let unused_rs = src.join("unused.rs");

        fs::write(&lib_rs, "pub mod consumer;\npub mod helper;\n").expect("write lib.rs");
        fs::write(&helper_rs, "pub fn answer() -> u32 { 42 }\n").expect("write helper.rs");
        fs::write(
            &consumer_rs,
            "use crate::helper::answer;\npub fn run() -> u32 { answer() }\n",
        )
        .expect("write consumer.rs");
        fs::write(&unused_rs, "pub fn noop() {}\n").expect("write unused.rs");

        // Safe delete must warn for referenced file and allow unused file.
        let busy_report = check_safe_delete(ws.path(), &helper_rs).expect("check busy delete");
        assert!(!busy_report.can_safely_delete);
        assert_eq!(busy_report.usages.len(), 2);

        let clean_report = check_safe_delete(ws.path(), &unused_rs).expect("check clean delete");
        assert!(clean_report.can_safely_delete);
        assert!(clean_report.usages.is_empty());

        // Safe rename of `helper.rs` -> `utils.rs` updates both `lib.rs` and `consumer.rs`.
        let renamed_rs = src.join("utils.rs");
        let applied = apply_safe_move_file(ws.path(), &helper_rs, &renamed_rs, cfg.path())
            .expect("apply rust rename");
        assert_eq!(applied.affected_files, 2);
        assert!(
            fs::read_to_string(&lib_rs)
                .expect("lib")
                .contains("pub mod utils;")
        );
        assert!(
            fs::read_to_string(&consumer_rs)
                .expect("consumer")
                .contains("use crate::utils::answer;")
        );
    }
}
