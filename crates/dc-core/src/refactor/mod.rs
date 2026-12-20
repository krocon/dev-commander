mod rewriters;
#[cfg(test)]
mod tests;

use rewriters::{
    ImportRegexes, collect_rust_delete_usages, collect_ts_js_delete_usages,
    rewrite_inbound_ts_js_imports, rewrite_outbound_ts_js_imports, rewrite_rust_references,
    rust_module_info,
};

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_bytes, resolve_confined_path};
use crate::local_history::{HistoryAction, LocalHistoryStore};
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

const MAX_SCAN_FILE_BYTES: u64 = 4 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8_192;
pub(super) const TS_JS_EXTENSIONS: &[&str] =
    &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
pub(super) const SCAN_TS_JS_EXTENSIONS: &[&str] = &[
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
    let canon_root =
        crate::canonicalize(workspace_root).map_err(|err| DcError::from_io(err, workspace_root))?;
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
    let canon_root =
        crate::canonicalize(workspace_root).map_err(|err| DcError::from_io(err, workspace_root))?;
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

pub(super) fn split_lines_preserving_endings(text: &str) -> Vec<&str> {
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

pub(super) fn split_line_ending(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

pub(super) fn walk_workspace_source_files(root: &Path) -> Vec<PathBuf> {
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

pub(super) fn read_utf8_source(path: &Path) -> Option<String> {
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

pub(super) fn validate_workspace_root(root: &Path) -> DcResult<()> {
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

pub(super) fn normalize_lexical_path(path: &Path) -> PathBuf {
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

pub(super) fn relative_path_between(from_dir: &Path, to_path: &Path) -> String {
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

pub(super) fn relative_posix(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    normalize_slashes(&rel.to_string_lossy())
}

pub(super) fn strip_ts_js_extension(path: &Path) -> PathBuf {
    if let Some(ext) = lowercase_extension(path)
        && TS_JS_EXTENSIONS.contains(&ext.as_str())
    {
        return path.with_extension("");
    }
    path.to_path_buf()
}

pub(super) fn is_ts_js_scannable(ext: Option<&str>) -> bool {
    ext.is_some_and(|e| SCAN_TS_JS_EXTENSIONS.contains(&e))
}

pub(super) fn lowercase_extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
}

pub(super) fn paths_equal(a: &Path, b: &Path) -> bool {
    normalize_slashes(&a.to_string_lossy()) == normalize_slashes(&b.to_string_lossy())
}

pub(super) fn normalize_slashes(raw: &str) -> String {
    raw.replace('\\', "/")
}
