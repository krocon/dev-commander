use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_bytes;
use crate::local_history::{HistoryAction, LocalHistoryStore};
use ignore::Match;
use ignore::gitignore::GitignoreBuilder;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Supported project ignore files managed by Dev Commander.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum IgnoreFileKind {
    GitIgnore,
    GitInfoExclude,
    PrettierIgnore,
    DockerIgnore,
    EslintIgnore,
}

impl IgnoreFileKind {
    /// All supported ignore file kinds in deterministic UI menu order.
    pub const ALL: [IgnoreFileKind; 5] = [
        IgnoreFileKind::GitIgnore,
        IgnoreFileKind::GitInfoExclude,
        IgnoreFileKind::PrettierIgnore,
        IgnoreFileKind::DockerIgnore,
        IgnoreFileKind::EslintIgnore,
    ];

    /// Relative POSIX path of this ignore file from the project root.
    pub const fn relative_filename(self) -> &'static str {
        match self {
            Self::GitIgnore => ".gitignore",
            Self::GitInfoExclude => ".git/info/exclude",
            Self::PrettierIgnore => ".prettierignore",
            Self::DockerIgnore => ".dockerignore",
            Self::EslintIgnore => ".eslintignore",
        }
    }

    /// Resolves the platform-native filesystem path for this ignore file under `project_root`.
    ///
    /// For `.git/info/exclude`, handles Git worktrees & submodules where `.git` is a file
    /// containing `gitdir: <path>` (resolving `commondir` if present).
    pub fn resolve_path(self, project_root: &Path) -> PathBuf {
        match self {
            Self::GitIgnore => project_root.join(".gitignore"),
            Self::GitInfoExclude => resolve_git_common_dir(project_root)
                .join("info")
                .join("exclude"),
            Self::PrettierIgnore => project_root.join(".prettierignore"),
            Self::DockerIgnore => project_root.join(".dockerignore"),
            Self::EslintIgnore => project_root.join(".eslintignore"),
        }
    }
}

fn resolve_git_common_dir(project_root: &Path) -> PathBuf {
    let dot_git = project_root.join(".git");
    if dot_git.is_file()
        && let Ok(content) = std::fs::read_to_string(&dot_git)
        && let Some(raw) = content
            .lines()
            .find_map(|line| line.trim().strip_prefix("gitdir:"))
    {
        let raw_path = PathBuf::from(raw.trim());
        let git_dir = if raw_path.is_absolute() {
            raw_path
        } else {
            project_root.join(raw_path)
        };
        let commondir_file = git_dir.join("commondir");
        if commondir_file.is_file()
            && let Ok(common_raw) = std::fs::read_to_string(&commondir_file)
        {
            let common_rel = common_raw.trim();
            if !common_rel.is_empty() {
                let common = PathBuf::from(common_rel);
                return if common.is_absolute() {
                    common
                } else {
                    git_dir.join(common)
                };
            }
        }
        return git_dir;
    }
    dot_git
}

/// How a target path is matched inside a specific ignore file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum IgnoreMatchState {
    NotIgnored,
    DirectEntry,
    PatternMatched,
    ExplicitlyUnignored,
}

/// Inspection or mutation result for a single ignore file relative to a target path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreFileStatus {
    pub kind: IgnoreFileKind,
    pub relative_file_name: String,
    pub ignore_file_path: String,
    pub file_exists: bool,
    pub relative_target: String,
    pub state: IgnoreMatchState,
    pub is_ignored: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub matched_pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub matched_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub history_snapshot_id: Option<String>,
}

/// Inspects all supported ignore files under `project_root` for `target_path`.
pub fn inspect_ignore_status(
    project_root: &Path,
    target_path: &Path,
) -> DcResult<Vec<IgnoreFileStatus>> {
    let target = resolve_target(project_root, target_path)?;
    let mut statuses = Vec::with_capacity(IgnoreFileKind::ALL.len());
    for kind in IgnoreFileKind::ALL {
        statuses.push(inspect_single_ignore_file(project_root, &target, kind)?);
    }
    Ok(statuses)
}

/// Adds `target_path` to the ignore file identified by `kind`.
///
/// Atomically creates missing ignore files, normalizes `/` relative paths, prevents duplicates,
/// preserves LF/CRLF line endings, and records a Local History snapshot before writing.
pub fn add_to_ignore_file(
    project_root: &Path,
    target_path: &Path,
    kind: IgnoreFileKind,
    config_dir: &Path,
) -> DcResult<IgnoreFileStatus> {
    let target = resolve_target(project_root, target_path)?;
    let current = inspect_single_ignore_file(project_root, &target, kind)?;
    if current.state == IgnoreMatchState::DirectEntry {
        return Ok(current);
    }

    let ignore_path = kind.resolve_path(project_root);
    let existing_bytes = if ignore_path.is_file() {
        std::fs::read(&ignore_path).map_err(|err| DcError::from_io(err, &ignore_path))?
    } else {
        Vec::new()
    };

    let history = LocalHistoryStore::new(config_dir.join("local-history"));
    let entry = target.canonical_entry();
    let snap = history.record_snapshot(
        &ignore_path,
        &existing_bytes,
        HistoryAction::Save,
        Some(format!(
            "Before adding {entry} to {}",
            kind.relative_filename()
        )),
    )?;

    let existing_text = String::from_utf8_lossy(&existing_bytes);
    let eol = detect_line_ending(&existing_text);
    let mut lines: Vec<String> = split_lines_preserving_empty(&existing_text);

    // Remove any exact negation lines for this target so re-ignoring stays clean and deduplicated.
    lines.retain(|line| !is_negation_for_target(line, &target.relative_posix, target.is_dir));

    let has_direct_line = lines
        .iter()
        .any(|line| is_direct_entry_for_target(line, &target.relative_posix, target.is_dir));
    if !has_direct_line {
        lines.push(entry);
    }

    let updated = join_lines_with_eol(&lines, eol);
    atomic_write_bytes(&ignore_path, updated.as_bytes())?;

    let mut next_status = inspect_single_ignore_file(project_root, &target, kind)?;
    next_status.history_snapshot_id = Some(snap.id);
    Ok(next_status)
}

/// Removes an exact entry from `kind` or appends a `!<rel_path>` negation for indirect matches.
///
/// Preserves LF/CRLF line endings and records a Local History snapshot before writing.
pub fn remove_or_unignore(
    project_root: &Path,
    target_path: &Path,
    kind: IgnoreFileKind,
    config_dir: &Path,
) -> DcResult<IgnoreFileStatus> {
    let target = resolve_target(project_root, target_path)?;
    let current = inspect_single_ignore_file(project_root, &target, kind)?;
    if !current.file_exists || !current.is_ignored {
        return Ok(current);
    }

    let ignore_path = kind.resolve_path(project_root);
    let existing_bytes =
        std::fs::read(&ignore_path).map_err(|err| DcError::from_io(err, &ignore_path))?;

    let history = LocalHistoryStore::new(config_dir.join("local-history"));
    let entry = target.canonical_entry();
    let snap = history.record_snapshot(
        &ignore_path,
        &existing_bytes,
        HistoryAction::Save,
        Some(format!(
            "Before unignoring {entry} in {}",
            kind.relative_filename()
        )),
    )?;

    let existing_text = String::from_utf8_lossy(&existing_bytes);
    let eol = detect_line_ending(&existing_text);
    let mut lines = split_lines_preserving_empty(&existing_text);

    if current.state == IgnoreMatchState::DirectEntry {
        lines.retain(|line| {
            !is_direct_entry_for_target(line, &target.relative_posix, target.is_dir)
        });

        // If a broader wildcard/parent rule still ignores the target, append a negation rule.
        let candidate_text = join_lines_with_eol(&lines, eol);
        let (state_after_removal, _, _) =
            evaluate_ignore_content(project_root, &target, &candidate_text)?;
        if matches!(
            state_after_removal,
            IgnoreMatchState::DirectEntry | IgnoreMatchState::PatternMatched
        ) {
            let negation = format!("!{entry}");
            if !lines
                .iter()
                .any(|line| is_negation_for_target(line, &target.relative_posix, target.is_dir))
            {
                lines.push(negation);
            }
        }
    } else if current.state == IgnoreMatchState::PatternMatched {
        let negation = format!("!{entry}");
        if !lines
            .iter()
            .any(|line| is_negation_for_target(line, &target.relative_posix, target.is_dir))
        {
            lines.push(negation);
        }
    }

    let updated = join_lines_with_eol(&lines, eol);
    atomic_write_bytes(&ignore_path, updated.as_bytes())?;

    let mut next_status = inspect_single_ignore_file(project_root, &target, kind)?;
    next_status.history_snapshot_id = Some(snap.id);
    Ok(next_status)
}

struct ResolvedTarget {
    relative_posix: String,
    joined_path: PathBuf,
    is_dir: bool,
}

impl ResolvedTarget {
    fn canonical_entry(&self) -> String {
        if self.is_dir {
            format!("{}/", self.relative_posix)
        } else {
            self.relative_posix.clone()
        }
    }
}

fn resolve_target(project_root: &Path, target_path: &Path) -> DcResult<ResolvedTarget> {
    if project_root.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Project root must not be empty",
        ));
    }
    if !project_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Project root does not exist",
            project_root,
        ));
    }
    if !project_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Project root is not a directory",
            project_root,
        ));
    }
    if target_path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target path must not be empty",
        ));
    }

    let relative_path = if target_path.is_absolute() {
        strip_prefix_flexible(project_root, target_path)?
    } else {
        target_path.to_path_buf()
    };

    let mut parts = Vec::new();
    for component in relative_path.components() {
        match component {
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Target path cannot escape project root",
                    target_path,
                ));
            }
        }
    }

    if parts.is_empty() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Target path must point to a file or subdirectory inside the project root",
            target_path,
        ));
    }

    let mut joined_path = project_root.to_path_buf();
    for part in &parts {
        joined_path.push(part);
    }

    let raw_ends_with_sep = target_path.to_string_lossy().ends_with(['/', '\\']);
    let is_dir = joined_path.is_dir() || target_path.is_dir() || raw_ends_with_sep;

    Ok(ResolvedTarget {
        relative_posix: parts.join("/"),
        joined_path,
        is_dir,
    })
}

fn strip_prefix_flexible(project_root: &Path, target_path: &Path) -> DcResult<PathBuf> {
    if let Ok(rel) = target_path.strip_prefix(project_root) {
        return Ok(rel.to_path_buf());
    }

    let root_canon = std::fs::canonicalize(project_root).ok();
    let target_canon = std::fs::canonicalize(target_path).ok().or_else(|| {
        let parent = target_path.parent()?;
        let name = target_path.file_name()?;
        std::fs::canonicalize(parent).ok().map(|p| p.join(name))
    });

    if let (Some(root_c), Some(target_c)) = (root_canon, target_canon)
        && let Ok(rel) = target_c.strip_prefix(&root_c)
    {
        return Ok(rel.to_path_buf());
    }

    Err(DcError::with_path(
        DcErrorCode::InvalidPath,
        "Target path is outside the project root",
        target_path,
    ))
}

fn inspect_single_ignore_file(
    project_root: &Path,
    target: &ResolvedTarget,
    kind: IgnoreFileKind,
) -> DcResult<IgnoreFileStatus> {
    let ignore_path = kind.resolve_path(project_root);
    let file_exists = ignore_path.is_file();

    let (state, matched_pattern, matched_line) = if file_exists {
        let raw = std::fs::read_to_string(&ignore_path)
            .map_err(|err| DcError::from_io(err, &ignore_path))?;
        evaluate_ignore_content(project_root, target, &raw)?
    } else {
        (IgnoreMatchState::NotIgnored, None, None)
    };

    Ok(IgnoreFileStatus {
        kind,
        relative_file_name: kind.relative_filename().to_string(),
        ignore_file_path: ignore_path.to_string_lossy().into_owned(),
        file_exists,
        relative_target: target.relative_posix.clone(),
        is_ignored: matches!(
            state,
            IgnoreMatchState::DirectEntry | IgnoreMatchState::PatternMatched
        ),
        state,
        matched_pattern,
        matched_line,
        history_snapshot_id: None,
    })
}

fn evaluate_ignore_content(
    project_root: &Path,
    target: &ResolvedTarget,
    content: &str,
) -> DcResult<(IgnoreMatchState, Option<String>, Option<usize>)> {
    let mut builder = GitignoreBuilder::new(project_root);
    for line in content.lines() {
        let clean = line.trim_end_matches('\r');
        let _ = builder.add_line(None, clean);
    }

    let matcher = builder.build().map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to compile ignore rules: {err}"),
        )
    })?;

    let direct_match = matcher.matched(&target.joined_path, target.is_dir);
    let ancestor_match = matcher.matched_path_or_any_parents(&target.joined_path, target.is_dir);

    let effective = match (direct_match, ancestor_match) {
        (Match::Whitelist(w), Match::Ignore(ig)) => {
            let w_line = find_pattern_line(content, w.original(), true).unwrap_or(0);
            let ig_line = find_pattern_line(content, ig.original(), false).unwrap_or(0);
            if ig_line > w_line {
                Match::Ignore(ig)
            } else {
                Match::Whitelist(w)
            }
        }
        (Match::Whitelist(w), _) => Match::Whitelist(w),
        (Match::Ignore(ig), _) => Match::Ignore(ig),
        (Match::None, other) => other,
    };

    match effective {
        Match::None => Ok((IgnoreMatchState::NotIgnored, None, None)),
        Match::Whitelist(glob) => {
            let pattern = glob.original().to_string();
            let line = find_pattern_line(content, &pattern, true);
            Ok((IgnoreMatchState::ExplicitlyUnignored, Some(pattern), line))
        }
        Match::Ignore(glob) => {
            let pattern = glob.original().to_string();
            let line = find_pattern_line(content, &pattern, false);
            let state =
                if is_direct_entry_for_target(&pattern, &target.relative_posix, target.is_dir) {
                    IgnoreMatchState::DirectEntry
                } else {
                    IgnoreMatchState::PatternMatched
                };
            Ok((state, Some(pattern), line))
        }
    }
}

fn find_pattern_line(content: &str, pattern: &str, is_whitelist: bool) -> Option<usize> {
    let target = pattern.trim();
    let mut found = None;
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim_end_matches('\r').trim();
        if trimmed == target
            || (is_whitelist
                && trimmed
                    .strip_prefix('!')
                    .is_some_and(|rest| rest.trim() == target))
        {
            found = Some(idx + 1);
        }
    }
    found
}

fn normalize_rule_line(line: &str) -> &str {
    let trimmed = line.trim();
    trimmed.strip_prefix('/').unwrap_or(trimmed)
}

fn is_direct_entry_for_target(line: &str, relative_posix: &str, is_dir: bool) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
        return false;
    }
    let normalized = normalize_rule_line(trimmed);
    if normalized == relative_posix {
        return true;
    }
    if is_dir
        && let Some(stripped) = normalized.strip_suffix('/')
        && stripped == relative_posix
    {
        return true;
    }
    false
}

fn is_negation_for_target(line: &str, relative_posix: &str, is_dir: bool) -> bool {
    let trimmed = line.trim();
    let Some(rest) = trimmed.strip_prefix('!') else {
        return false;
    };
    is_direct_entry_for_target(rest, relative_posix, is_dir)
}

fn detect_line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

fn split_lines_preserving_empty(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let normalized = text.replace("\r\n", "\n");
    let trimmed = normalized.strip_suffix('\n').unwrap_or(&normalized);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed.split('\n').map(str::to_string).collect()
}

fn join_lines_with_eol(lines: &[String], eol: &str) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = lines.join(eol);
    out.push_str(eol);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn resolves_all_five_ignore_file_kinds() {
        let root = TempDir::new().expect("temp root");
        assert_eq!(IgnoreFileKind::GitIgnore.relative_filename(), ".gitignore");
        assert_eq!(
            IgnoreFileKind::GitInfoExclude.relative_filename(),
            ".git/info/exclude"
        );
        assert_eq!(
            IgnoreFileKind::PrettierIgnore.relative_filename(),
            ".prettierignore"
        );
        assert_eq!(
            IgnoreFileKind::DockerIgnore.relative_filename(),
            ".dockerignore"
        );
        assert_eq!(
            IgnoreFileKind::EslintIgnore.relative_filename(),
            ".eslintignore"
        );
        assert_eq!(
            IgnoreFileKind::GitInfoExclude.resolve_path(root.path()),
            root.path().join(".git").join("info").join("exclude")
        );
    }

    #[test]
    fn creates_ignore_file_prevents_duplicates_and_records_local_history() {
        let project = TempDir::new().expect("project dir");
        let config = TempDir::new().expect("config dir");
        let target = project.path().join("src").join("generated.ts");
        fs::create_dir_all(target.parent().expect("parent")).expect("create src");
        fs::write(&target, "export const x = 1;\n").expect("write target");

        let before = inspect_ignore_status(project.path(), &target).expect("inspect before");
        assert_eq!(before.len(), 5);
        assert!(
            before
                .iter()
                .all(|s| s.state == IgnoreMatchState::NotIgnored)
        );

        let added = add_to_ignore_file(
            project.path(),
            &target,
            IgnoreFileKind::PrettierIgnore,
            config.path(),
        )
        .expect("add to .prettierignore");
        assert_eq!(added.state, IgnoreMatchState::DirectEntry);
        assert!(added.is_ignored);
        assert!(added.file_exists);
        assert!(added.history_snapshot_id.is_some());

        let prettier_path = project.path().join(".prettierignore");
        assert_eq!(
            fs::read_to_string(&prettier_path).expect("read .prettierignore"),
            "src/generated.ts\n"
        );

        // Adding the same entry again must not duplicate it.
        let added_again = add_to_ignore_file(
            project.path(),
            &target,
            IgnoreFileKind::PrettierIgnore,
            config.path(),
        )
        .expect("add duplicate");
        assert_eq!(added_again.state, IgnoreMatchState::DirectEntry);
        assert_eq!(
            fs::read_to_string(&prettier_path).expect("read after duplicate"),
            "src/generated.ts\n"
        );

        // Local history must contain the pre-write snapshot.
        let history = LocalHistoryStore::new(config.path().join("local-history"));
        let snaps = history
            .list_snapshots(&prettier_path)
            .expect("list snapshots");
        assert_eq!(snaps.len(), 1);
    }

    #[test]
    fn preserves_crlf_and_handles_direct_remove_and_indirect_negation() {
        let project = TempDir::new().expect("project dir");
        let config = TempDir::new().expect("config dir");
        let gitignore = project.path().join(".gitignore");
        fs::write(&gitignore, "*.log\r\nsecret.txt\r\n").expect("write crlf gitignore");

        let log_file = project.path().join("debug.log");
        fs::write(&log_file, "log").expect("write debug.log");
        let secret_file = project.path().join("secret.txt");
        fs::write(&secret_file, "top").expect("write secret.txt");

        let log_statuses = inspect_ignore_status(project.path(), &log_file).expect("inspect log");
        let git_log = log_statuses
            .iter()
            .find(|s| s.kind == IgnoreFileKind::GitIgnore)
            .expect("gitignore status");
        assert_eq!(git_log.state, IgnoreMatchState::PatternMatched);
        assert!(git_log.is_ignored);

        // Unignoring an indirect pattern match appends a `!debug.log` negation line and preserves CRLF.
        let unignored = remove_or_unignore(
            project.path(),
            &log_file,
            IgnoreFileKind::GitIgnore,
            config.path(),
        )
        .expect("unignore log");
        assert_eq!(unignored.state, IgnoreMatchState::ExplicitlyUnignored);
        assert!(!unignored.is_ignored);
        assert!(unignored.history_snapshot_id.is_some());

        let after_unignore = fs::read_to_string(&gitignore).expect("read after unignore");
        assert_eq!(after_unignore, "*.log\r\nsecret.txt\r\n!debug.log\r\n");

        // Removing a direct entry deletes the line cleanly while preserving CRLF.
        let removed = remove_or_unignore(
            project.path(),
            &secret_file,
            IgnoreFileKind::GitIgnore,
            config.path(),
        )
        .expect("remove direct entry");
        assert_eq!(removed.state, IgnoreMatchState::NotIgnored);
        assert!(!removed.is_ignored);

        let after_remove = fs::read_to_string(&gitignore).expect("read after remove");
        assert_eq!(after_remove, "*.log\r\n!debug.log\r\n");

        // Re-adding `debug.log` removes the negation and adds a direct entry.
        let re_added = add_to_ignore_file(
            project.path(),
            &log_file,
            IgnoreFileKind::GitIgnore,
            config.path(),
        )
        .expect("re-add log");
        assert_eq!(re_added.state, IgnoreMatchState::DirectEntry);
        assert!(re_added.is_ignored);
        let after_readd = fs::read_to_string(&gitignore).expect("read after readd");
        assert_eq!(after_readd, "*.log\r\ndebug.log\r\n");
    }

    #[test]
    fn supports_git_info_exclude_and_rejects_path_traversal() {
        let project = TempDir::new().expect("project dir");
        let config = TempDir::new().expect("config dir");
        let local_notes = project.path().join("notes").join("scratch.md");
        fs::create_dir_all(local_notes.parent().expect("parent")).expect("create notes");
        fs::write(&local_notes, "# scratch\n").expect("write scratch");

        let status = add_to_ignore_file(
            project.path(),
            &local_notes,
            IgnoreFileKind::GitInfoExclude,
            config.path(),
        )
        .expect("add to .git/info/exclude");
        assert_eq!(status.state, IgnoreMatchState::DirectEntry);
        assert!(
            project
                .path()
                .join(".git")
                .join("info")
                .join("exclude")
                .is_file()
        );

        let escape_err = inspect_ignore_status(project.path(), Path::new("../outside.txt"))
            .expect_err("escape path must fail");
        assert_eq!(escape_err.code, DcErrorCode::InvalidPath);
    }
}
