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

/// Maximum number of file arguments passed to a single `git` invocation.
const PATH_BATCH: usize = 200;

impl GitRepo {
    /// Discards local changes below `paths` (files, directories or `.`).
    ///
    /// - Files that exist in `HEAD` are restored in index and working tree.
    /// - Files that are staged but not part of `HEAD` are removed from the index; their working
    ///   copy is deleted only when `delete_untracked` is true.
    /// - Untracked files are deleted only when `delete_untracked` is true. Directories are never
    ///   removed recursively; only folders left empty by those deletions are cleaned up.
    pub fn rollback_paths(
        &self,
        paths: &[String],
        delete_untracked: bool,
    ) -> DcResult<RollbackResult> {
        let specs = normalize_pathspecs(paths)?;
        let affected: Vec<WorkingTreeFile> = self
            .status()?
            .files
            .into_iter()
            .filter(|file| matches_any_spec(&file.path, &specs))
            .collect();
        let head_paths = self.head_paths_for(&specs, &affected)?;

        let mut result = RollbackResult::default();
        let mut delete_candidates: Vec<String> = Vec::new();
        for file in &affected {
            if let Some(old) = file.old_path.as_deref()
                && head_paths.contains(old)
                && !result.reverted_files.iter().any(|p| p == old)
            {
                result.reverted_files.push(old.to_string());
            }
            if head_paths.contains(file.path.as_str()) {
                result.reverted_files.push(file.path.clone());
            } else if file.status == FileStatusKind::Untracked {
                if delete_untracked {
                    delete_candidates.push(file.path.clone());
                }
            } else {
                result.unstaged_files.push(file.path.clone());
                if delete_untracked {
                    delete_candidates.push(file.path.clone());
                }
            }
        }

        for chunk in result.unstaged_files.chunks(PATH_BATCH) {
            let mut args = vec!["rm", "--cached", "-f", "-q", "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.run_git(&args)?;
        }
        for chunk in result.reverted_files.chunks(PATH_BATCH) {
            let mut args = vec!["checkout", "HEAD", "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.run_git(&args)?;
        }
        for rel in delete_candidates {
            if self.delete_working_copy(&rel)? {
                result.deleted_untracked.push(rel);
            }
        }
        Ok(result)
    }

    /// Returns the subset of `HEAD` paths below `specs` plus the rename sources of `affected`.
    fn head_paths_for(
        &self,
        specs: &[String],
        affected: &[WorkingTreeFile],
    ) -> DcResult<std::collections::HashSet<String>> {
        let mut head_paths = std::collections::HashSet::new();
        if !self.has_head()? {
            return Ok(head_paths);
        }
        let mut args = vec!["ls-tree", "-r", "--name-only", "-z", "HEAD"];
        if !specs.iter().any(|spec| spec == ".") {
            args.push("--");
            args.extend(specs.iter().map(String::as_str));
            args.extend(affected.iter().filter_map(|f| f.old_path.as_deref()));
        }
        let out = self.run_git_bytes(&args)?;
        for raw in out.split(|b| *b == 0).filter(|raw| !raw.is_empty()) {
            head_paths.insert(String::from_utf8_lossy(raw).into_owned());
        }
        Ok(head_paths)
    }

    /// Deletes one working-tree file (never a directory, never through a symlink) and removes
    /// parent folders that became empty. Returns false when nothing was deleted.
    fn delete_working_copy(&self, rel: &str) -> DcResult<bool> {
        let rel_path = Path::new(rel);
        let Some(file_name) = rel_path.file_name() else {
            return Ok(false);
        };
        let parent_rel = rel_path.parent().filter(|p| !p.as_os_str().is_empty());
        let parent_abs = match parent_rel {
            Some(parent) => resolve_confined_relative_path(&self.root, parent)?,
            None => self.root.clone(),
        };
        let target = parent_abs.join(file_name);
        let Ok(meta) = std::fs::symlink_metadata(&target) else {
            return Ok(false);
        };
        if meta.file_type().is_dir() {
            return Ok(false);
        }
        std::fs::remove_file(&target).map_err(|e| DcError::from_io(e, &target))?;

        let mut current = parent_rel;
        while let Some(dir) = current {
            if std::fs::remove_dir(self.root.join(dir)).is_err() {
                break;
            }
            current = dir.parent().filter(|p| !p.as_os_str().is_empty());
        }
        Ok(true)
    }
}
