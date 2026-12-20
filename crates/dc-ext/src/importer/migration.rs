use super::slugify_id;
use super::snippets::{import_vscode_snippets_json, import_webstorm_live_templates_xml};
use super::theme::import_vscode_theme_json;
use super::vscode_configs::{
    import_vscode_keybindings_json, import_vscode_launch_json, import_vscode_tasks_json,
};
use crate::models::{ImportItemKind, ImportPreviewItem, ImportSourceIde, MigrationImportReport};
use dc_core::{DcError, DcErrorCode, DcResult, KeyBindingEntry, detect_keymap_conflicts};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SCAN_DEPTH: usize = 4;
const SKIPPED_SCAN_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    ".angular",
    ".next",
    "coverage",
];

/// Scans ONLY the caller-provided directory for importable VS Code and WebStorm configuration
/// files and returns preview entries. Never accesses user home directories automatically.
pub fn preview_vscode_migration(dir: &Path) -> DcResult<Vec<ImportPreviewItem>> {
    validate_scan_dir(dir)?;
    let mut files = Vec::new();
    collect_candidate_files(dir, 0, &mut files)?;
    files.sort();

    let mut previews = Vec::new();
    for path in files {
        if let Some(preview) = inspect_candidate_file(dir, &path) {
            previews.push(preview);
        }
    }

    Ok(previews)
}

/// Executes migration import over ONLY the caller-provided directory (optionally filtered to
/// `selected_ids` from `preview_vscode_migration`) and produces a `MigrationImportReport`.
pub fn run_migration_import(
    dir: &Path,
    selected_ids: Option<&[String]>,
    existing_bindings: &[KeyBindingEntry],
) -> DcResult<MigrationImportReport> {
    let preview_items = preview_vscode_migration(dir)?;
    let selected_set: Option<BTreeSet<&str>> =
        selected_ids.map(|ids| ids.iter().map(String::as_str).collect());

    let mut report = MigrationImportReport {
        source_dir: dir.to_string_lossy().into_owned(),
        preview_items: preview_items
            .iter()
            .cloned()
            .map(|mut item| {
                if let Some(ref filter) = selected_set {
                    item.selected = filter.contains(item.id.as_str());
                }
                item
            })
            .collect(),
        ..MigrationImportReport::default()
    };

    let mut combined_bindings = existing_bindings.to_vec();

    for item in &report.preview_items {
        if !item.selected {
            continue;
        }
        let path = PathBuf::from(&item.source_path);
        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(err) => {
                report
                    .errors
                    .push(format!("Failed to read '{}': {}", item.source_path, err));
                continue;
            }
        };

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty());

        match item.kind {
            ImportItemKind::VscodeTheme => match import_vscode_theme_json(&content, stem) {
                Ok(theme) => {
                    report
                        .warnings
                        .extend(theme.wcag_aa_warnings.iter().cloned());
                    report.themes.push(theme);
                }
                Err(err) => report
                    .errors
                    .push(format!("Theme '{}': {}", item.label, err.message)),
            },
            ImportItemKind::VscodeSnippets => match import_vscode_snippets_json(&content, stem) {
                Ok(snips) => report.snippets.extend(snips),
                Err(err) => report
                    .errors
                    .push(format!("Snippets '{}': {}", item.label, err.message)),
            },
            ImportItemKind::WebstormLiveTemplates => {
                match import_webstorm_live_templates_xml(&content, stem) {
                    Ok(snips) => report.snippets.extend(snips),
                    Err(err) => report
                        .errors
                        .push(format!("Live templates '{}': {}", item.label, err.message)),
                }
            }
            ImportItemKind::VscodeKeybindings => {
                match import_vscode_keybindings_json(&content, &combined_bindings) {
                    Ok(res) => {
                        for b in &res.bindings {
                            if !b.is_removal && !b.shortcut.is_empty() {
                                combined_bindings.push(KeyBindingEntry {
                                    action_id: b.action_id.clone(),
                                    shortcut: b.shortcut.clone(),
                                    when: b.when.clone(),
                                });
                            }
                        }
                        report.warnings.extend(res.warnings);
                        report.keybindings.extend(res.bindings);
                    }
                    Err(err) => report
                        .errors
                        .push(format!("Keybindings '{}': {}", item.label, err.message)),
                }
            }
            ImportItemKind::VscodeLaunch => match import_vscode_launch_json(&content) {
                Ok(launches) => report.launch_configs.extend(launches),
                Err(err) => report
                    .errors
                    .push(format!("Launch '{}': {}", item.label, err.message)),
            },
            ImportItemKind::VscodeTasks => match import_vscode_tasks_json(&content) {
                Ok(tasks) => report.task_configs.extend(tasks),
                Err(err) => report
                    .errors
                    .push(format!("Tasks '{}': {}", item.label, err.message)),
            },
        }
    }

    if !report.keybindings.is_empty() {
        report.keybinding_conflicts = detect_keymap_conflicts(&combined_bindings);
    }

    Ok(report)
}

fn validate_scan_dir(dir: &Path) -> DcResult<()> {
    if !dir.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Migration source directory does not exist",
            dir,
        ));
    }
    if !dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Migration source path is not a directory",
            dir,
        ));
    }
    Ok(())
}

fn collect_candidate_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> DcResult<()> {
    if depth > MAX_SCAN_DEPTH {
        return Ok(());
    }
    let iter = fs::read_dir(dir).map_err(|err| DcError::from_io(err, dir))?;
    for entry_res in iter {
        let entry = entry_res.map_err(|err| DcError::from_io(err, dir))?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if SKIPPED_SCAN_DIRS.contains(&name.as_str()) {
                continue;
            }
            collect_candidate_files(&path, depth + 1, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn inspect_candidate_file(root: &Path, path: &Path) -> Option<ImportPreviewItem> {
    let file_name = path.file_name()?.to_str()?;
    let lower_name = file_name.to_ascii_lowercase();
    let rel_path = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let stem = path.file_stem().and_then(|s| s.to_str());
    let id_slug = slugify_id(&rel_path);

    if lower_name == "keybindings.json" {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_keybindings_json(&content, &[]) {
            Ok(res) => (res.bindings.len(), res.warnings),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("keybindings-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeKeybindings,
            label: format!("VS Code Keybindings ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name == "launch.json" {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_launch_json(&content) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("launch-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeLaunch,
            label: format!("VS Code Launch Configs ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name == "tasks.json" {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_tasks_json(&content) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("tasks-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeTasks,
            label: format!("VS Code Tasks ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name.ends_with(".code-snippets")
        || (lower_name.ends_with(".json") && rel_path.to_ascii_lowercase().contains("snippets/"))
    {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_snippets_json(&content, stem) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("snippets-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeSnippets,
            label: format!("VS Code Snippets ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name.ends_with(".xml") {
        let content = fs::read_to_string(path).ok()?;
        if !content.contains("<templateSet") && !content.contains("<template") {
            return None;
        }
        let (count, warnings) = match import_webstorm_live_templates_xml(&content, stem) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("webstorm-templates-{id_slug}"),
            source_ide: ImportSourceIde::WebStorm,
            kind: ImportItemKind::WebstormLiveTemplates,
            label: format!("WebStorm Live Templates ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name.ends_with(".json")
        && lower_name != "dc-extension.json"
        && lower_name != "package.json"
        && lower_name != "settings.json"
    {
        let content = fs::read_to_string(path).ok()?;
        if let Ok(theme) = import_vscode_theme_json(&content, stem) {
            return Some(ImportPreviewItem {
                id: format!("theme-{id_slug}"),
                source_ide: ImportSourceIde::VsCode,
                kind: ImportItemKind::VscodeTheme,
                label: format!("VS Code Theme: {} ({rel_path})", theme.name),
                source_path: path.to_string_lossy().into_owned(),
                item_count: theme.all_tokens.len(),
                selected: true,
                warnings: theme.wcag_aa_warnings,
            });
        }
    }

    None
}
