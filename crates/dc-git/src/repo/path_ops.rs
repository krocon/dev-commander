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
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(invalid_pathspec("path must not be empty", raw));
    }
    // Backslashes are separators on Windows only; elsewhere they are legal file name characters.
    let mut spec = if cfg!(windows) {
        raw.replace('\\', "/")
    } else {
        raw.to_string()
    };
    while let Some(rest) = spec.strip_prefix("./") {
        spec = rest.to_string();
    }
    while spec.len() > 1 && spec.ends_with('/') {
        spec.pop();
    }
    if spec.is_empty() {
        spec.push('.');
    }
    // Checked after stripping `./`, so `./:!x` or `./C:/x` cannot slip through. Git runs with
    // literal pathspecs as well (see `run_git_literal`), this is defense in depth.
    let bytes = spec.as_bytes();
    let has_drive_prefix = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes.get(2).is_none_or(|b| *b == b'/' || *b == b'\\');
    if spec.starts_with('/') || spec.starts_with('\\') || spec.starts_with(':') || has_drive_prefix
    {
        return Err(invalid_pathspec(
            "path must be relative to the repository root",
            raw,
        ));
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

    /// Runs `git` with literal pathspecs: glob characters (`pages/[id].tsx`) and pathspec magic
    /// (`:!x`, `:(glob)**`) in a path are never interpreted, a path only ever names itself or
    /// the directory below it.
    pub(super) fn run_git_literal(&self, args: &[&str]) -> DcResult<Vec<u8>> {
        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, args);
        let output = cmd
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .output()
            .map_err(|err| DcError::from_io(err, &self.root))?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let message = if stderr.is_empty() {
            format!("git {} failed", args.first().copied().unwrap_or_default())
        } else {
            stderr
        };
        Err(DcError::with_path(
            DcErrorCode::Internal,
            message,
            &self.root,
        ))
    }

    /// `git status` reports paths relative to the repository top level while every other
    /// command here runs relative to `self.root`. When the two differ, a path would address a
    /// different file than the one the status listed, so path operations are refused.
    fn ensure_root_is_toplevel(&self) -> DcResult<()> {
        let out = self.run_git_raw(&["rev-parse", "--show-prefix"])?;
        if out.success && !String::from_utf8_lossy(&out.stdout).trim().is_empty() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "This folder lies inside a Git repository but is not the repository root. \
                 Open the repository root to stage, unstage or roll back paths.",
                &self.root,
            ));
        }
        Ok(())
    }

    /// Stages files, directories or the repository root (`.`) and returns how many changed
    /// working-tree entries below `paths` were added to the index.
    pub fn stage_paths(&self, paths: &[String]) -> DcResult<usize> {
        let specs = normalize_pathspecs(paths)?;
        self.ensure_root_is_toplevel()?;
        let affected = self
            .status()?
            .files
            .iter()
            .filter(|file| file.unstaged && matches_any_spec(&file.path, &specs))
            .count();
        let mut args = vec!["add", "--"];
        args.extend(specs.iter().map(String::as_str));
        self.run_git_literal(&args)?;
        Ok(affected)
    }

    /// Removes files, directories or the repository root (`.`) from the index while keeping the
    /// working tree untouched (handles both a normal and an unborn `HEAD`).
    pub fn unstage_paths(&self, paths: &[String]) -> DcResult<()> {
        let specs = normalize_pathspecs(paths)?;
        self.ensure_root_is_toplevel()?;
        let mut args = if self.has_head()? {
            vec!["reset", "-q", "HEAD", "--"]
        } else {
            vec!["rm", "--cached", "-r", "-q", "--"]
        };
        args.extend(specs.iter().map(String::as_str));
        self.run_git_literal(&args)?;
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
        self.ensure_root_is_toplevel()?;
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

        // `git checkout HEAD -- a` replaces a directory `a/` that took the place of the tracked
        // file `a`, together with everything in it. Refuse before anything is changed.
        if let Some(blocked) = result
            .reverted_files
            .iter()
            .find(|rel| self.root.join(rel.as_str()).is_dir())
        {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "Cannot roll back '{blocked}': a folder now exists in place of the tracked \
                     file. Move or remove the folder first."
                ),
                self.root.join(blocked),
            ));
        }

        for chunk in result.unstaged_files.chunks(PATH_BATCH) {
            let mut args = vec!["rm", "--cached", "-f", "-q", "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.run_git_literal(&args)?;
        }
        for chunk in result.reverted_files.chunks(PATH_BATCH) {
            let mut args = vec!["checkout", "HEAD", "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.run_git_literal(&args)?;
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
        let out = self.run_git_literal(&args)?;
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
