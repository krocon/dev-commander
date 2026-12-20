mod filters;
#[cfg(test)]
mod tests;

use filters::{
    FileMaskFilter, build_search_regex, build_workspace_walker, compute_rel_path, fuzzy_file_score,
    is_binary_bytes, is_cancelled, normalize_slashes, reserve_hit_slot, resolve_scoped_path,
    resolve_walk_root, validate_root_dir,
};

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_bytes;
use crate::local_history::{HistoryAction, LocalHistoryStore};
use ignore::WalkState;
use regex::{NoExpand, Regex};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const DEFAULT_MAX_RESULTS: usize = 2_000;
const DEFAULT_FILE_LIST_LIMIT: usize = 200;
const MAX_SEARCH_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const BINARY_SNIFF_BYTES: usize = 8_192;

fn default_max_results() -> usize {
    DEFAULT_MAX_RESULTS
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum SearchScope {
    #[default]
    Project,
    Directory(String),
    OpenFiles(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSearchOptions {
    pub query: String,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default)]
    pub regex: bool,
    #[serde(default)]
    pub file_masks: Vec<String>,
    #[serde(default)]
    pub scope: SearchScope,
    #[serde(default = "default_max_results")]
    pub max_results: usize,
}

impl Default for WorkspaceSearchOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            file_masks: Vec::new(),
            scope: SearchScope::Project,
            max_results: DEFAULT_MAX_RESULTS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSearchHit {
    pub file_path: String,
    pub rel_path: String,
    pub line_number: usize,
    pub column: usize,
    pub end_column: usize,
    pub line_text: String,
    pub matched_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSearchStats {
    pub total_hits: usize,
    pub files_searched: usize,
    pub files_with_hits: usize,
    pub truncated: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ReplacePreviewItem {
    pub file_path: String,
    pub rel_path: String,
    pub match_count: usize,
    pub sample_before: String,
    pub sample_after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceSummary {
    pub files_modified: usize,
    pub total_replacements: usize,
    pub skipped_files: usize,
    pub cancelled: bool,
    pub history_snapshot_ids: Vec<String>,
    pub items: Vec<ReplacePreviewItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileEntry {
    pub file_path: String,
    pub rel_path: String,
    pub file_name: String,
    pub score: i32,
}

/// High-speed parallel workspace search respecting `.gitignore`, skipping binary files,
/// filtering by include/exclude file masks, and streaming hits via `on_hit`.
pub fn search_workspace<F>(
    root: &Path,
    options: &WorkspaceSearchOptions,
    cancel: Option<&AtomicBool>,
    on_hit: F,
) -> DcResult<WorkspaceSearchStats>
where
    F: Fn(WorkspaceSearchHit) + Send + Sync,
{
    validate_root_dir(root)?;
    let regex = build_search_regex(options)?;
    let mask_filter = FileMaskFilter::parse(&options.file_masks)?;
    let max_results = if options.max_results == 0 {
        usize::MAX
    } else {
        options.max_results
    };

    if is_cancelled(cancel) {
        return Ok(WorkspaceSearchStats {
            cancelled: true,
            ..WorkspaceSearchStats::default()
        });
    }

    let hit_count = AtomicUsize::new(0);
    let files_searched = AtomicUsize::new(0);
    let files_with_hits = AtomicUsize::new(0);
    let truncated = AtomicBool::new(false);
    let was_cancelled = AtomicBool::new(false);

    match &options.scope {
        SearchScope::OpenFiles(files) => {
            for raw in files {
                if is_cancelled(cancel) {
                    was_cancelled.store(true, Ordering::Relaxed);
                    break;
                }
                let path = resolve_scoped_path(root, raw)?;
                if !path.is_file() {
                    continue;
                }
                let rel_path = compute_rel_path(root, &path);
                if !mask_filter.matches(&rel_path) {
                    continue;
                }
                let state = search_single_file(
                    &path,
                    &rel_path,
                    &regex,
                    max_results,
                    cancel,
                    &hit_count,
                    &files_searched,
                    &files_with_hits,
                    &truncated,
                    &was_cancelled,
                    &on_hit,
                );
                if matches!(state, WalkState::Quit) {
                    break;
                }
            }
        }
        SearchScope::Project | SearchScope::Directory(_) => {
            let search_root = resolve_walk_root(root, &options.scope)?;
            let builder = build_workspace_walker(&search_root);
            builder.build_parallel().run(|| {
                let regex = &regex;
                let mask_filter = &mask_filter;
                let hit_count = &hit_count;
                let files_searched = &files_searched;
                let files_with_hits = &files_with_hits;
                let truncated = &truncated;
                let was_cancelled = &was_cancelled;
                let on_hit = &on_hit;

                Box::new(move |entry_result| {
                    if is_cancelled(cancel) {
                        was_cancelled.store(true, Ordering::Relaxed);
                        return WalkState::Quit;
                    }
                    if truncated.load(Ordering::Relaxed) {
                        return WalkState::Quit;
                    }
                    let Ok(entry) = entry_result else {
                        return WalkState::Continue;
                    };
                    if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                        return WalkState::Continue;
                    }
                    let path = entry.path();
                    let rel_path = compute_rel_path(root, path);
                    if !mask_filter.matches(&rel_path) {
                        return WalkState::Continue;
                    }
                    search_single_file(
                        path,
                        &rel_path,
                        regex,
                        max_results,
                        cancel,
                        hit_count,
                        files_searched,
                        files_with_hits,
                        truncated,
                        was_cancelled,
                        on_hit,
                    )
                })
            });
        }
    }

    Ok(WorkspaceSearchStats {
        total_hits: hit_count.load(Ordering::Relaxed),
        files_searched: files_searched.load(Ordering::Relaxed),
        files_with_hits: files_with_hits.load(Ordering::Relaxed),
        truncated: truncated.load(Ordering::Relaxed),
        cancelled: was_cancelled.load(Ordering::Relaxed),
    })
}

/// Computes a non-mutating replacement preview for all matching UTF-8 files in the scope.
pub fn preview_replace_in_files(
    root: &Path,
    options: &WorkspaceSearchOptions,
    replacement: &str,
    cancel: Option<&AtomicBool>,
) -> DcResult<Vec<ReplacePreviewItem>> {
    validate_root_dir(root)?;
    let regex = build_search_regex(options)?;
    let mask_filter = FileMaskFilter::parse(&options.file_masks)?;
    let candidates = collect_scoped_files(root, &options.scope, &mask_filter, cancel)?;

    let mut items = Vec::new();
    for (path, rel_path) in candidates {
        if is_cancelled(cancel) {
            break;
        }
        let Some(text) = read_searchable_utf8(&path)? else {
            continue;
        };
        if let Some(preview) =
            build_replace_preview(&path, &rel_path, &text, &regex, replacement, options.regex)
        {
            items.push(preview);
        }
    }
    Ok(items)
}

/// Atomically replaces matches in scoped files (optionally restricted to `selected_files`),
/// recording a `LocalHistoryStore` snapshot (`HistoryAction::BatchReplace`) before modifying each file.
pub fn replace_in_files(
    root: &Path,
    options: &WorkspaceSearchOptions,
    replacement: &str,
    selected_files: Option<&[String]>,
    history: Option<&LocalHistoryStore>,
    cancel: Option<&AtomicBool>,
) -> DcResult<ReplaceSummary> {
    validate_root_dir(root)?;
    let regex = build_search_regex(options)?;
    let mask_filter = FileMaskFilter::parse(&options.file_masks)?;

    if is_cancelled(cancel) {
        return Ok(ReplaceSummary {
            cancelled: true,
            ..ReplaceSummary::default()
        });
    }

    let selected_set: Option<HashSet<String>> =
        selected_files.map(|files| files.iter().map(|entry| normalize_slashes(entry)).collect());

    let candidates = collect_scoped_files(root, &options.scope, &mask_filter, cancel)?;
    let mut summary = ReplaceSummary::default();

    for (path, rel_path) in candidates {
        if is_cancelled(cancel) {
            summary.cancelled = true;
            break;
        }

        let Some(text) = read_searchable_utf8(&path)? else {
            continue;
        };

        let Some(preview) =
            build_replace_preview(&path, &rel_path, &text, &regex, replacement, options.regex)
        else {
            continue;
        };

        if let Some(ref allowed) = selected_set {
            let norm_abs = normalize_slashes(&path.to_string_lossy());
            let norm_rel = normalize_slashes(&rel_path);
            if !allowed.contains(&norm_abs) && !allowed.contains(&norm_rel) {
                summary.skipped_files += 1;
                continue;
            }
        }

        let replaced = apply_replacement(&text, &regex, replacement, options.regex);
        if replaced == text {
            continue;
        }

        if let Some(store) = history {
            let label = Some(format!(
                "Batch replace '{}' -> '{}'",
                options.query, replacement
            ));
            let snapshot = store.record_snapshot(
                &path,
                text.as_bytes(),
                HistoryAction::BatchReplace,
                label,
            )?;
            summary.history_snapshot_ids.push(snapshot.id);
        }

        atomic_write_bytes(&path, replaced.as_bytes())?;
        summary.files_modified += 1;
        summary.total_replacements += preview.match_count;
        summary.items.push(preview);
    }

    Ok(summary)
}

/// Fast `.gitignore`-aware workspace file lookup with fuzzy ranking for `Go to File`.
pub fn list_workspace_files(
    root: &Path,
    query: &str,
    limit: usize,
) -> DcResult<Vec<WorkspaceFileEntry>> {
    validate_root_dir(root)?;
    let effective_limit = if limit == 0 {
        DEFAULT_FILE_LIST_LIMIT
    } else {
        limit
    };
    let trimmed_query = query.trim().to_lowercase();
    let results = Mutex::new(Vec::<WorkspaceFileEntry>::new());

    let builder = build_workspace_walker(root);
    builder.build_parallel().run(|| {
        let query_ref = &trimmed_query;
        let results_ref = &results;
        Box::new(move |entry_result| {
            let Ok(entry) = entry_result else {
                return WalkState::Continue;
            };
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                return WalkState::Continue;
            }
            let path = entry.path();
            let rel_path = compute_rel_path(root, path);
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| rel_path.clone());

            let score = if query_ref.is_empty() {
                1
            } else {
                fuzzy_file_score(query_ref, &file_name, &rel_path)
            };

            if score > 0
                && let Ok(mut guard) = results_ref.lock()
            {
                guard.push(WorkspaceFileEntry {
                    file_path: path.to_string_lossy().into_owned(),
                    rel_path,
                    file_name,
                    score,
                });
            }
            WalkState::Continue
        })
    });

    let mut entries = results.into_inner().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "Workspace file list collector lock was poisoned",
        )
    })?;

    entries.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.rel_path.len().cmp(&b.rel_path.len()))
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    entries.truncate(effective_limit);
    Ok(entries)
}

#[allow(clippy::too_many_arguments)]
fn search_single_file<F>(
    path: &Path,
    rel_path: &str,
    regex: &Regex,
    max_results: usize,
    cancel: Option<&AtomicBool>,
    hit_count: &AtomicUsize,
    files_searched: &AtomicUsize,
    files_with_hits: &AtomicUsize,
    truncated: &AtomicBool,
    was_cancelled: &AtomicBool,
    on_hit: &F,
) -> WalkState
where
    F: Fn(WorkspaceSearchHit) + Send + Sync,
{
    let Ok(meta) = std::fs::metadata(path) else {
        return WalkState::Continue;
    };
    if !meta.is_file() || meta.len() > MAX_SEARCH_FILE_BYTES {
        return WalkState::Continue;
    }

    let Ok(bytes) = std::fs::read(path) else {
        return WalkState::Continue;
    };
    if is_binary_bytes(&bytes) {
        return WalkState::Continue;
    }

    files_searched.fetch_add(1, Ordering::Relaxed);
    let text = String::from_utf8_lossy(&bytes);
    let file_path_string = path.to_string_lossy().into_owned();
    let mut found_in_file = false;

    for (line_idx, raw_line) in text.split('\n').enumerate() {
        if is_cancelled(cancel) {
            was_cancelled.store(true, Ordering::Relaxed);
            return WalkState::Quit;
        }
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        for m in regex.find_iter(line) {
            if is_cancelled(cancel) {
                was_cancelled.store(true, Ordering::Relaxed);
                return WalkState::Quit;
            }
            if !reserve_hit_slot(hit_count, max_results) {
                truncated.store(true, Ordering::Relaxed);
                return WalkState::Quit;
            }
            if !found_in_file {
                found_in_file = true;
                files_with_hits.fetch_add(1, Ordering::Relaxed);
            }
            let column = line[..m.start()].chars().count() + 1;
            let end_column = line[..m.end()].chars().count() + 1;
            on_hit(WorkspaceSearchHit {
                file_path: file_path_string.clone(),
                rel_path: rel_path.to_string(),
                line_number: line_idx + 1,
                column,
                end_column,
                line_text: line.to_string(),
                matched_text: m.as_str().to_string(),
            });
        }
    }

    WalkState::Continue
}

fn collect_scoped_files(
    root: &Path,
    scope: &SearchScope,
    mask_filter: &FileMaskFilter,
    cancel: Option<&AtomicBool>,
) -> DcResult<Vec<(PathBuf, String)>> {
    let mut files = Vec::new();
    match scope {
        SearchScope::OpenFiles(list) => {
            for raw in list {
                if is_cancelled(cancel) {
                    break;
                }
                let path = resolve_scoped_path(root, raw)?;
                if !path.is_file() {
                    continue;
                }
                let rel_path = compute_rel_path(root, &path);
                if mask_filter.matches(&rel_path) {
                    files.push((path, rel_path));
                }
            }
        }
        SearchScope::Project | SearchScope::Directory(_) => {
            let search_root = resolve_walk_root(root, scope)?;
            let walker = build_workspace_walker(&search_root).build();
            for entry_result in walker {
                if is_cancelled(cancel) {
                    break;
                }
                let Ok(entry) = entry_result else {
                    continue;
                };
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let path = entry.into_path();
                let rel_path = compute_rel_path(root, &path);
                if mask_filter.matches(&rel_path) {
                    files.push((path, rel_path));
                }
            }
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(files)
}

fn read_searchable_utf8(path: &Path) -> DcResult<Option<String>> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if !meta.is_file() || meta.len() > MAX_SEARCH_FILE_BYTES {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|err| DcError::from_io(err, path))?;
    if is_binary_bytes(&bytes) {
        return Ok(None);
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Some(text)),
        Err(_) => Ok(None),
    }
}

fn build_replace_preview(
    path: &Path,
    rel_path: &str,
    text: &str,
    regex: &Regex,
    replacement: &str,
    use_regex: bool,
) -> Option<ReplacePreviewItem> {
    // Evaluate matches against the full text so multiline regexes produce previews identical to replace_in_files.
    let mut iter = regex.find_iter(text);
    let first = iter.next()?;
    let match_count = 1 + iter.count();

    let line_start = text[..first.start()]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let line_end = text[first.end()..]
        .find('\n')
        .map(|off| first.end() + off)
        .unwrap_or(text.len());
    let sample_slice = text[line_start..line_end].trim_end_matches('\r');
    let sample_before = sample_slice.to_string();
    let sample_after = apply_replacement(sample_slice, regex, replacement, use_regex);

    Some(ReplacePreviewItem {
        file_path: path.to_string_lossy().into_owned(),
        rel_path: rel_path.to_string(),
        match_count,
        sample_before,
        sample_after,
    })
}

fn apply_replacement(text: &str, regex: &Regex, replacement: &str, use_regex: bool) -> String {
    if use_regex {
        regex.replace_all(text, replacement).into_owned()
    } else {
        regex.replace_all(text, NoExpand(replacement)).into_owned()
    }
}
