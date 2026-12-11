//! Multi-path Git operations (files, directories and the repository root `.`).

use super::*;

/// Normalizes user supplied repository-relative pathspecs and rejects everything that could
/// address a location outside the repository before any `git` process or file access runs.
///
/// `.` stays valid and addresses the repository root.
pub(super) fn normalize_pathspecs(paths: &[String]) -> DcResult<Vec<String>> {
    if paths.is_empty() {
        return Err(invalid_pathspec("at least one path is required", ""));
    }
    paths.iter().map(|raw| normalize_pathspec(raw)).collect()
}

fn normalize_pathspec(raw: &str) -> DcResult<String> {
    let mut spec = raw.trim().replace('\\', "/");
    if spec.is_empty() || spec.contains('\0') {
        return Err(invalid_pathspec("path must not be empty", raw));
    }
    let bytes = spec.as_bytes();
    let has_drive_prefix = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes.get(2).is_none_or(|b| *b == b'/');
    if spec.starts_with('/') || spec.starts_with(':') || has_drive_prefix {
        return Err(invalid_pathspec(
            "path must be relative to the repository root",
            raw,
        ));
    }
    while let Some(rest) = spec.strip_prefix("./") {
        spec = rest.to_string();
    }
    while spec.len() > 1 && spec.ends_with('/') {
        spec.pop();
    }
    if spec.is_empty() {
        spec.push('.');
    }
    if spec != "."
        && spec
            .split('/')
            .any(|seg| seg == ".." || seg == "." || seg.is_empty())
    {
        return Err(invalid_pathspec(
            "path must stay inside the repository",
            raw,
        ));
    }
    Ok(spec)
}

fn invalid_pathspec(message: &str, raw: &str) -> DcError {
    DcError::new(
        DcErrorCode::InvalidPath,
        if raw.is_empty() {
            message.to_string()
        } else {
            format!("{message}: {raw}")
        },
    )
}

/// Returns true when `file` is `spec` itself or lies below the directory `spec`
/// (`.` matches the whole repository).
pub(super) fn path_matches_spec(file: &str, spec: &str) -> bool {
    spec == "."
        || file == spec
        || file
            .strip_prefix(spec)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn matches_any_spec(file: &str, specs: &[String]) -> bool {
    specs.iter().any(|spec| path_matches_spec(file, spec))
}

impl GitRepo {
    fn has_head(&self) -> DcResult<bool> {
        Ok(self
            .run_git_raw(&["rev-parse", "--verify", "HEAD"])?
            .success)
    }

    /// Stages files, directories or the repository root (`.`) and returns how many changed
    /// working-tree entries below `paths` were added to the index.
    pub fn stage_paths(&self, paths: &[String]) -> DcResult<usize> {
        let specs = normalize_pathspecs(paths)?;
        let affected = self
            .status()?
            .files
            .iter()
            .filter(|file| file.unstaged && matches_any_spec(&file.path, &specs))
            .count();
        let mut args = vec!["add", "--"];
        args.extend(specs.iter().map(String::as_str));
        self.run_git(&args)?;
        Ok(affected)
    }

    /// Removes files, directories or the repository root (`.`) from the index while keeping the
    /// working tree untouched (handles both a normal and an unborn `HEAD`).
    pub fn unstage_paths(&self, paths: &[String]) -> DcResult<()> {
        let specs = normalize_pathspecs(paths)?;
        let mut args = if self.has_head()? {
            vec!["reset", "-q", "HEAD", "--"]
        } else {
            vec!["rm", "--cached", "-r", "-q", "--"]
        };
        args.extend(specs.iter().map(String::as_str));
        self.run_git(&args)?;
        Ok(())
    }
}
