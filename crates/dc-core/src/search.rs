use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_bytes, resolve_confined_path};
use crate::local_history::{HistoryAction, LocalHistoryStore};
use ignore::{WalkBuilder, WalkState};
use regex::{NoExpand, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const DEFAULT_MAX_RESULTS: usize = 2_000;
const DEFAULT_FILE_LIST_LIMIT: usize = 200;
const MAX_SEARCH_FILE_BYTES: u64 = 16 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8_192;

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

fn build_workspace_walker(search_root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(search_root);
    builder
        .hidden(false)
        .require_git(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .ignore(true)
        .parents(true)
        .filter_entry(|entry| entry.file_name() != ".git");
    builder
}

fn validate_root_dir(root: &Path) -> DcResult<()> {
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

fn resolve_walk_root(root: &Path, scope: &SearchScope) -> DcResult<PathBuf> {
    match scope {
        SearchScope::Project | SearchScope::OpenFiles(_) => Ok(root.to_path_buf()),
        SearchScope::Directory(dir) => {
            let trimmed = dir.trim();
            if trimmed.is_empty() {
                return Ok(root.to_path_buf());
            }
            let target = resolve_scoped_path(root, trimmed)?;
            if !target.exists() {
                return Err(DcError::with_path(
                    DcErrorCode::NotFound,
                    "Search scope directory does not exist",
                    &target,
                ));
            }
            if !target.is_dir() {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Search scope path is not a directory",
                    &target,
                ));
            }
            Ok(target)
        }
    }
}

fn resolve_scoped_path(root: &Path, raw: &str) -> DcResult<PathBuf> {
    resolve_confined_path(root, Path::new(raw))
}

fn compute_rel_path(root: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(root) {
        return normalize_slashes(&rel.to_string_lossy());
    }
    if let Ok(canon_root) = std::fs::canonicalize(root)
        && let Ok(rel) = path.strip_prefix(&canon_root)
    {
        return normalize_slashes(&rel.to_string_lossy());
    }
    normalize_slashes(&path.to_string_lossy())
}

fn normalize_slashes(raw: &str) -> String {
    raw.replace('\\', "/")
}

fn is_binary_bytes(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&b| b == 0)
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn reserve_hit_slot(hit_count: &AtomicUsize, max_results: usize) -> bool {
    let mut current = hit_count.load(Ordering::Relaxed);
    loop {
        if current >= max_results {
            return false;
        }
        match hit_count.compare_exchange_weak(
            current,
            current + 1,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

fn build_search_regex(options: &WorkspaceSearchOptions) -> DcResult<Regex> {
    if options.query.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Search query must not be empty",
        ));
    }
    let base = if options.regex {
        options.query.clone()
    } else {
        regex::escape(&options.query)
    };
    let pattern = if options.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive)
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid search pattern: {err}"),
            )
        })
}

struct CompiledMask {
    regex: Regex,
    match_full_path: bool,
}

impl CompiledMask {
    fn is_match(&self, rel_path: &str, file_name: &str) -> bool {
        if self.match_full_path {
            self.regex.is_match(rel_path)
        } else {
            self.regex.is_match(file_name) || self.regex.is_match(rel_path)
        }
    }
}

struct FileMaskFilter {
    includes: Vec<CompiledMask>,
    excludes: Vec<CompiledMask>,
}

impl FileMaskFilter {
    fn parse(raw_masks: &[String]) -> DcResult<Self> {
        let mut includes = Vec::new();
        let mut excludes = Vec::new();

        for raw in raw_masks {
            for part in raw.split([',', ';']) {
                let token = part.trim();
                if token.is_empty() {
                    continue;
                }
                let (is_exclude, glob) = match token.strip_prefix('!') {
                    Some(rest) => (true, rest.trim()),
                    None => (false, token),
                };
                if glob.is_empty() {
                    continue;
                }
                let compiled = compile_glob_mask(glob)?;
                if is_exclude {
                    excludes.push(compiled);
                } else {
                    includes.push(compiled);
                }
            }
        }

        Ok(Self { includes, excludes })
    }

    fn matches(&self, rel_path: &str) -> bool {
        let normalized = normalize_slashes(rel_path);
        let file_name = normalized.rsplit('/').next().unwrap_or(normalized.as_str());

        if self
            .excludes
            .iter()
            .any(|mask| mask.is_match(&normalized, file_name))
        {
            return false;
        }
        if self.includes.is_empty() {
            return true;
        }
        self.includes
            .iter()
            .any(|mask| mask.is_match(&normalized, file_name))
    }
}

fn compile_glob_mask(glob: &str) -> DcResult<CompiledMask> {
    let normalized = normalize_slashes(glob);
    let match_full_path = normalized.contains('/');
    let mut pattern = String::from("^");
    let chars: Vec<char> = normalized.chars().collect();
    let mut idx = 0;

    while idx < chars.len() {
        let ch = chars[idx];
        match ch {
            '*' => {
                if idx + 1 < chars.len() && chars[idx + 1] == '*' {
                    idx += 2;
                    if idx < chars.len() && chars[idx] == '/' {
                        pattern.push_str("(?:.*/)?");
                        idx += 1;
                    } else {
                        pattern.push_str(".*");
                    }
                    continue;
                }
                pattern.push_str("[^/]*");
            }
            '?' => pattern.push_str("[^/]"),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' => {
                pattern.push('\\');
                pattern.push(ch);
            }
            _ => pattern.push(ch),
        }
        idx += 1;
    }
    pattern.push('$');

    let regex = RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid file mask '{glob}': {err}"),
            )
        })?;

    Ok(CompiledMask {
        regex,
        match_full_path,
    })
}

fn fuzzy_file_score(query_lower: &str, file_name: &str, rel_path: &str) -> i32 {
    let name_lower = file_name.to_lowercase();
    let path_lower = rel_path.to_lowercase();

    if name_lower == query_lower {
        return 10_000;
    }
    if name_lower.starts_with(query_lower) {
        return 6_000 - (name_lower.len() as i32);
    }
    if let Some(pos) = name_lower.find(query_lower) {
        return 4_000 - (pos as i32) * 10 - (name_lower.len() as i32);
    }
    if let Some(pos) = path_lower.find(query_lower) {
        return 2_500 - (pos as i32) * 5 - (path_lower.len() as i32);
    }

    let name_subseq = subsequence_score(query_lower, &name_lower);
    if name_subseq > 0 {
        return 1_200 + name_subseq;
    }
    subsequence_score(query_lower, &path_lower)
}

fn subsequence_score(query: &str, target: &str) -> i32 {
    let q_chars: Vec<char> = query.chars().collect();
    if q_chars.is_empty() {
        return 1;
    }
    let mut qi = 0usize;
    let mut consecutive = 0i32;
    let mut score = 0i32;
    let mut prev_sep = true;

    for ch in target.chars() {
        if qi < q_chars.len() && ch == q_chars[qi] {
            qi += 1;
            consecutive += 1;
            score += 12 + consecutive * 6 + if prev_sep { 15 } else { 0 };
        } else {
            consecutive = 0;
        }
        prev_sep = matches!(ch, '/' | '\\' | '-' | '_' | '.');
    }

    if qi == q_chars.len() { score } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;
    use std::time::Instant;
    use tempfile::TempDir;

    #[test]
    fn respects_gitignore_and_skips_binary_files() {
        let dir = TempDir::new().expect("create temp workspace");
        fs::write(dir.path().join(".gitignore"), "ignored_dir/\n*.log\n").expect("write gitignore");
        fs::create_dir_all(dir.path().join("src")).expect("create src");
        fs::create_dir_all(dir.path().join("ignored_dir")).expect("create ignored dir");

        fs::write(
            dir.path().join("src/main.rs"),
            "fn needle_func() {\n    println!(\"needle_func\");\n}\n",
        )
        .expect("write main.rs");
        fs::write(
            dir.path().join("ignored_dir/secret.rs"),
            "fn needle_func() {}\n",
        )
        .expect("write ignored file");
        fs::write(dir.path().join("debug.log"), "needle_func in log\n").expect("write log");
        fs::write(
            dir.path().join("src/blob.bin"),
            b"needle_func\0\x01\x02binary",
        )
        .expect("write binary");

        let hits = Mutex::new(Vec::new());
        let opts = WorkspaceSearchOptions {
            query: "needle_func".to_string(),
            ..WorkspaceSearchOptions::default()
        };

        let stats = search_workspace(dir.path(), &opts, None, |hit| {
            hits.lock().expect("lock hits").push(hit);
        })
        .expect("search workspace");

        let collected = hits.into_inner().expect("extract hits");
        assert_eq!(stats.total_hits, 2);
        assert_eq!(stats.files_with_hits, 1);
        assert!(!stats.cancelled);
        assert!(collected.iter().all(|h| h.rel_path == "src/main.rs"));
        assert_eq!(collected[0].line_number, 1);
        assert_eq!(collected[0].column, 4);
        assert_eq!(collected[0].end_column, 15);
    }

    #[test]
    fn filters_by_include_and_exclude_file_masks() {
        let dir = TempDir::new().expect("create temp workspace");
        fs::create_dir_all(dir.path().join("src")).expect("create src");

        fs::write(dir.path().join("src/app.ts"), "export const token = 1;\n").expect("write app");
        fs::write(
            dir.path().join("src/app.spec.ts"),
            "export const token = 2;\n",
        )
        .expect("write spec");
        fs::write(dir.path().join("src/readme.md"), "token in docs\n").expect("write md");

        let hits = Mutex::new(Vec::new());
        let opts = WorkspaceSearchOptions {
            query: "token".to_string(),
            file_masks: vec!["*.ts, !*.spec.ts".to_string()],
            ..WorkspaceSearchOptions::default()
        };

        search_workspace(dir.path(), &opts, None, |hit| {
            hits.lock().expect("lock hits").push(hit);
        })
        .expect("search with masks");

        let collected = hits.into_inner().expect("extract hits");
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].rel_path, "src/app.ts");
    }

    #[test]
    fn supports_regex_whole_word_and_case_sensitivity() {
        let dir = TempDir::new().expect("create temp workspace");
        fs::write(
            dir.path().join("sample.ts"),
            "const foo = 1;\nconst foobar = 2;\nconst FOO = 3;\nconst item_42 = 4;\n",
        )
        .expect("write sample");

        // Whole word + case-sensitive
        let whole_hits = Mutex::new(Vec::new());
        let whole_opts = WorkspaceSearchOptions {
            query: "foo".to_string(),
            case_sensitive: true,
            whole_word: true,
            ..WorkspaceSearchOptions::default()
        };
        search_workspace(dir.path(), &whole_opts, None, |hit| {
            whole_hits.lock().expect("lock").push(hit);
        })
        .expect("whole word search");
        let whole_list = whole_hits.into_inner().expect("extract");
        assert_eq!(whole_list.len(), 1);
        assert_eq!(whole_list[0].line_number, 1);

        // Regex match
        let regex_hits = Mutex::new(Vec::new());
        let regex_opts = WorkspaceSearchOptions {
            query: r"item_\d+".to_string(),
            regex: true,
            ..WorkspaceSearchOptions::default()
        };
        search_workspace(dir.path(), &regex_opts, None, |hit| {
            regex_hits.lock().expect("lock").push(hit);
        })
        .expect("regex search");
        let regex_list = regex_hits.into_inner().expect("extract");
        assert_eq!(regex_list.len(), 1);
        assert_eq!(regex_list[0].matched_text, "item_42");
    }

    #[test]
    fn honors_cancellation_flag() {
        let dir = TempDir::new().expect("create temp workspace");
        for i in 0..40 {
            fs::write(
                dir.path().join(format!("file_{i:02}.ts")),
                "const cancelTarget = true;\nconst cancelTarget2 = true;\n",
            )
            .expect("write file");
        }

        let cancel = AtomicBool::new(false);
        let seen = AtomicUsize::new(0);
        let opts = WorkspaceSearchOptions {
            query: "cancelTarget".to_string(),
            ..WorkspaceSearchOptions::default()
        };

        let stats = search_workspace(dir.path(), &opts, Some(&cancel), |_hit| {
            if seen.fetch_add(1, Ordering::Relaxed) == 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .expect("cancellable search");

        assert!(stats.cancelled);
        assert!(stats.total_hits < 80);
    }

    #[test]
    fn replace_in_files_writes_atomically_respects_selection_and_records_local_history() {
        let work_dir = TempDir::new().expect("work dir");
        let history_dir = TempDir::new().expect("history dir");
        let history = LocalHistoryStore::new(history_dir.path());

        let file_a = work_dir.path().join("a.ts");
        let file_b = work_dir.path().join("b.ts");
        fs::write(&file_a, "const oldName = 1;\nconsole.log(oldName);\n").expect("write a");
        fs::write(&file_b, "const oldName = 2;\n").expect("write b");

        let opts = WorkspaceSearchOptions {
            query: "oldName".to_string(),
            whole_word: true,
            case_sensitive: true,
            ..WorkspaceSearchOptions::default()
        };

        let preview =
            preview_replace_in_files(work_dir.path(), &opts, "newName", None).expect("preview");
        assert_eq!(preview.len(), 2);
        assert_eq!(preview[0].match_count, 2);

        let selected = vec!["a.ts".to_string()];
        let summary = replace_in_files(
            work_dir.path(),
            &opts,
            "newName",
            Some(&selected),
            Some(&history),
            None,
        )
        .expect("replace in files");

        assert_eq!(summary.files_modified, 1);
        assert_eq!(summary.total_replacements, 2);
        assert_eq!(summary.skipped_files, 1);
        assert_eq!(summary.history_snapshot_ids.len(), 1);
        assert!(!summary.cancelled);

        // Selected file is updated; unselected file stays untouched.
        assert_eq!(
            fs::read_to_string(&file_a).expect("read a"),
            "const newName = 1;\nconsole.log(newName);\n"
        );
        assert_eq!(
            fs::read_to_string(&file_b).expect("read b"),
            "const oldName = 2;\n"
        );

        // Verify Local History backup snapshot exists and restores original content.
        let snapshots = history.list_snapshots(&file_a).expect("list snapshots");
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].action, HistoryAction::BatchReplace);
        assert_eq!(snapshots[0].id, summary.history_snapshot_ids[0]);

        history
            .restore_snapshot(&snapshots[0].id, &file_a)
            .expect("restore snapshot");
        assert_eq!(
            fs::read_to_string(&file_a).expect("read restored a"),
            "const oldName = 1;\nconsole.log(oldName);\n"
        );
    }

    #[test]
    fn list_workspace_files_ranks_fuzzy_matches() {
        let dir = TempDir::new().expect("temp dir");
        fs::create_dir_all(dir.path().join("src/search")).expect("mkdir");
        fs::create_dir_all(dir.path().join("docs")).expect("mkdir");
        fs::write(dir.path().join("src/search/find-in-files.component.ts"), "").expect("write");
        fs::write(dir.path().join("src/search/quick-nav.component.ts"), "").expect("write");
        fs::write(dir.path().join("docs/finder-notes.md"), "").expect("write");

        let found = list_workspace_files(dir.path(), "find-in-files", 10).expect("list files");
        assert!(!found.is_empty());
        assert_eq!(found[0].rel_path, "src/search/find-in-files.component.ts");
    }

    #[test]
    fn searches_thousands_of_files_quickly_and_streams_first_hit() {
        let dir = TempDir::new().expect("temp dir");
        for bucket in 0..20 {
            let sub = dir.path().join(format!("pkg_{bucket:02}"));
            fs::create_dir_all(&sub).expect("create bucket");
            for idx in 0..100 {
                let content = if bucket == 10 && idx == 50 {
                    "export const fastStreamMarker = 'found';\n"
                } else {
                    "export const value = 12345;\n"
                };
                fs::write(sub.join(format!("mod_{idx:03}.ts")), content).expect("write file");
            }
        }

        let start = Instant::now();
        let hits = Mutex::new(Vec::new());
        let opts = WorkspaceSearchOptions {
            query: "fastStreamMarker".to_string(),
            file_masks: vec!["*.ts".to_string()],
            ..WorkspaceSearchOptions::default()
        };

        let stats = search_workspace(dir.path(), &opts, None, |hit| {
            hits.lock().expect("lock").push(hit);
        })
        .expect("fast workspace search");

        let elapsed = start.elapsed();
        assert_eq!(stats.total_hits, 1);
        assert_eq!(stats.files_searched, 2_000);
        assert!(
            elapsed.as_millis() < 2_000,
            "parallel search over 2,000 files took too long: {elapsed:?}"
        );
    }

    #[test]
    fn blocks_path_traversal_in_search_and_replace_scopes() {
        let root = TempDir::new().expect("ws root");
        let outside = TempDir::new().expect("outside dir");
        let secret_file = outside.path().join("secret.txt");
        fs::write(&secret_file, "SECRET_TOKEN").expect("write secret");

        let opts_dir = WorkspaceSearchOptions {
            query: "SECRET_TOKEN".to_string(),
            scope: SearchScope::Directory(outside.path().to_string_lossy().into_owned()),
            ..WorkspaceSearchOptions::default()
        };
        assert!(search_workspace(root.path(), &opts_dir, None, |_| {}).is_err());

        let opts_open = WorkspaceSearchOptions {
            query: "SECRET_TOKEN".to_string(),
            scope: SearchScope::OpenFiles(vec![secret_file.to_string_lossy().into_owned()]),
            ..WorkspaceSearchOptions::default()
        };
        assert!(replace_in_files(root.path(), &opts_open, "REDACTED", None, None, None).is_err());
        assert_eq!(
            fs::read_to_string(&secret_file).expect("read secret"),
            "SECRET_TOKEN"
        );
    }
}
