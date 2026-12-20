use super::{BINARY_SNIFF_BYTES, SearchScope, WorkspaceSearchOptions};
use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::resolve_confined_path;
use ignore::WalkBuilder;
use regex::{Regex, RegexBuilder};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub(super) fn build_workspace_walker(search_root: &Path) -> WalkBuilder {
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

pub(super) fn validate_root_dir(root: &Path) -> DcResult<()> {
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

pub(super) fn resolve_walk_root(root: &Path, scope: &SearchScope) -> DcResult<PathBuf> {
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

pub(super) fn resolve_scoped_path(root: &Path, raw: &str) -> DcResult<PathBuf> {
    resolve_confined_path(root, Path::new(raw))
}

pub(super) fn compute_rel_path(root: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(root) {
        return normalize_slashes(&rel.to_string_lossy());
    }
    if let Ok(canon_root) = crate::canonicalize(root)
        && let Ok(rel) = path.strip_prefix(&canon_root)
    {
        return normalize_slashes(&rel.to_string_lossy());
    }
    normalize_slashes(&path.to_string_lossy())
}

pub(super) fn normalize_slashes(raw: &str) -> String {
    raw.replace('\\', "/")
}

pub(super) fn is_binary_bytes(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&b| b == 0)
}

pub(super) fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

pub(super) fn reserve_hit_slot(hit_count: &AtomicUsize, max_results: usize) -> bool {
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

pub(super) fn build_search_regex(options: &WorkspaceSearchOptions) -> DcResult<Regex> {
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

pub(super) struct CompiledMask {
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

pub(super) struct FileMaskFilter {
    includes: Vec<CompiledMask>,
    excludes: Vec<CompiledMask>,
}

impl FileMaskFilter {
    pub(super) fn parse(raw_masks: &[String]) -> DcResult<Self> {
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

    pub(super) fn matches(&self, rel_path: &str) -> bool {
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

pub(super) fn compile_glob_mask(glob: &str) -> DcResult<CompiledMask> {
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

pub(super) fn fuzzy_file_score(query_lower: &str, file_name: &str, rel_path: &str) -> i32 {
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

pub(super) fn subsequence_score(query: &str, target: &str) -> i32 {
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
