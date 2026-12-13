use super::*;

impl GitRepo {
    /// Discards uncommitted changes for `path`. An untracked file or folder is removed file by
    /// file; tracked content is restored through [`Self::rollback_paths`] without deleting
    /// anything that is not under version control.
    pub fn rollback_file(&self, path: &str) -> DcResult<()> {
        validate_path_arg(path)?;
        let spec = [path.to_string()];
        let normalized = path_ops::normalize_pathspecs(&spec)?;
        let status = self.status()?;
        let mut affected = status
            .files
            .iter()
            .filter(|file| path_ops::path_matches_spec(&file.path, &normalized[0]))
            .peekable();
        let only_untracked = affected.peek().is_some()
            && affected.all(|file| file.status == FileStatusKind::Untracked);
        self.rollback_paths(&spec, only_untracked)?;
        Ok(())
    }

    /// Applies a unified diff patch to the working tree (`git apply`, or `--check` when `check_only`).
    pub fn apply_patch(&self, patch: &str, check_only: bool) -> DcResult<String> {
        if patch.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Patch must not be empty",
            ));
        }
        let args: &[&str] = if check_only {
            &["apply", "--check", "--whitespace=nowarn", "-"]
        } else {
            &["apply", "--whitespace=nowarn", "-"]
        };
        self.run_git_with_stdin(args, patch)
    }

    /// Applies stash entry `stash@{index}` without removing it from the stash stack.
    pub fn stash_apply(&self, index: usize) -> DcResult<()> {
        let spec = format!("stash@{{{index}}}");
        // Combined output: Git reports conflicts (`CONFLICT ...`) on stdout.
        self.run_git_combined(&["stash", "apply", &spec])?;
        Ok(())
    }

    /// Drops stash entry `stash@{index}` from the stash stack.
    pub fn stash_drop(&self, index: usize) -> DcResult<()> {
        let spec = format!("stash@{{{index}}}");
        self.run_git(&["stash", "drop", &spec])?;
        Ok(())
    }

    /// Returns the raw unified diff for `path` (staged when `cached` is true, working tree otherwise).
    pub fn diff_file_unified(&self, path: &str, cached: bool) -> DcResult<String> {
        validate_path_arg(path)?;
        let normalized = path.trim().replace('\\', "/");
        if cached {
            self.run_git(&["diff", "--cached", "--no-color", "--", &normalized])
        } else {
            self.run_git(&["diff", "--no-color", "--", &normalized])
        }
    }

    /// Returns the full unified diff of currently staged changes (`git diff --cached`).
    pub fn diff_staged_unified(&self) -> DcResult<String> {
        self.run_git(&["diff", "--cached", "--no-color", "--no-ext-diff"])
    }

    /// Returns the unified diff between `base_rev` and `head_rev` (prefers merge-base `...` diff,
    /// falling back to `..` when repos have unrelated histories).
    pub fn diff_between_revs_unified(&self, base_rev: &str, head_rev: &str) -> DcResult<String> {
        validate_ref_arg(base_rev)?;
        validate_ref_arg(head_rev)?;
        let triple = format!("{}...{}", base_rev.trim(), head_rev.trim());
        match self.run_git(&["diff", "--no-color", "--no-ext-diff", &triple]) {
            Ok(diff) => Ok(diff),
            Err(_) => {
                let double = format!("{}..{}", base_rev.trim(), head_rev.trim());
                self.run_git(&["diff", "--no-color", "--no-ext-diff", &double])
            }
        }
    }

    /// Returns the unified diff for either a single commit hash (`git show`) or a commit range
    /// (`a..b` / `a...b` via `git diff`).
    pub fn diff_commit_or_range_unified(&self, target: &str) -> DcResult<String> {
        let trimmed = target.trim();
        validate_ref_arg(trimmed)?;
        if trimmed.contains("..") {
            self.run_git(&["diff", "--no-color", "--no-ext-diff", trimmed])
        } else {
            self.run_git(&[
                "show",
                "--no-color",
                "--no-ext-diff",
                "--patch",
                "--stat",
                trimmed,
            ])
        }
    }

    pub fn stage_all_and_commit(&self, message: &str) -> DcResult<Option<String>> {
        let status = self.status()?;
        if status.files.is_empty() {
            return Ok(None);
        }
        let trimmed_msg = message.trim();
        if trimmed_msg.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "commit message must not be empty",
            ));
        }
        self.run_git(&["add", "-A"])?;
        let has_name = self
            .run_git_raw(&["config", "--get", "user.name"])
            .is_ok_and(|o| o.success && !String::from_utf8_lossy(&o.stdout).trim().is_empty());
        let has_email = self
            .run_git_raw(&["config", "--get", "user.email"])
            .is_ok_and(|o| o.success && !String::from_utf8_lossy(&o.stdout).trim().is_empty());

        if has_name && has_email {
            self.run_git(&["commit", "-m", trimmed_msg])?;
        } else {
            self.run_git(&[
                "-c",
                "user.name=Dev Commander Agent",
                "-c",
                "user.email=agent@dev-commander.local",
                "commit",
                "-m",
                trimmed_msg,
            ])?;
        }
        let hash = self.head_commit()?;
        Ok(Some(hash))
    }

    pub fn create_stash_snapshot(&self) -> DcResult<Option<String>> {
        let out = self.run_git(&["stash", "create"])?;
        let trimmed = out.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed.to_string()))
        }
    }

    /// Produces a binary-safe unified diff from `base_rev` to `target_rev`.
    pub fn diff_binary_between_revs(&self, base_rev: &str, target_rev: &str) -> DcResult<String> {
        let base_trimmed = base_rev.trim();
        let target_trimmed = target_rev.trim();
        validate_ref_arg(base_trimmed)?;
        validate_ref_arg(target_trimmed)?;
        self.run_git(&[
            "diff",
            "--binary",
            "--no-color",
            base_trimmed,
            target_trimmed,
        ])
    }

    /// Lists all untracked, non-ignored file paths relative to the repository root.
    pub fn list_untracked_files(&self) -> DcResult<Vec<String>> {
        let out = self.run_git(&["ls-files", "--others", "--exclude-standard", "-z"])?;
        Ok(out
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(|p| p.replace('\\', "/"))
            .collect())
    }

    /// Lists all file paths that differ between `base_rev` and the current working tree
    /// (covering both committed changes since `base_rev`, uncommitted tracked changes, and
    /// untracked non-ignored files), sorted and deduplicated.
    pub fn list_changed_paths_against_rev(&self, base_rev: &str) -> DcResult<Vec<String>> {
        let trimmed = base_rev.trim();
        validate_ref_arg(trimmed)?;
        let tracked_out = self.run_git(&["diff", "--name-only", "-z", trimmed])?;
        let mut set = std::collections::BTreeSet::new();
        for path in tracked_out.split('\0').filter(|p| !p.is_empty()) {
            set.insert(path.replace('\\', "/"));
        }
        for path in self.list_untracked_files()? {
            set.insert(path);
        }
        Ok(set.into_iter().collect())
    }

    /// Stages a file path into the Git index.
    pub fn stage_file(&self, path: &str) -> DcResult<()> {
        validate_path_arg(path)?;
        self.run_git(&["add", "--", path])?;
        Ok(())
    }

    /// Unstages a file path from the Git index (handling both normal and unborn HEAD).
    pub fn unstage_file(&self, path: &str) -> DcResult<()> {
        validate_path_arg(path)?;
        let has_head = self
            .run_git_raw(&["rev-parse", "--verify", "HEAD"])?
            .success;
        if has_head {
            self.run_git(&["reset", "HEAD", "--", path])?;
        } else {
            self.run_git(&["rm", "--cached", "--", path])?;
        }
        Ok(())
    }

    /// Creates a commit with `message` (or amends HEAD when `amend` is true) and returns the new
    /// full commit hash.
    pub fn commit(&self, message: &str, amend: bool) -> DcResult<String> {
        self.commit_with_options(message, amend, false)
    }

    /// Creates a commit with `message`, optional `--amend`, and optional GPG/SSH signing (`-S`).
    pub fn commit_with_options(&self, message: &str, amend: bool, sign: bool) -> DcResult<String> {
        if message.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "commit message must not be empty",
            ));
        }

        let mut args = vec!["commit"];
        if amend {
            args.push("--amend");
        }
        if sign {
            args.push("-S");
        }
        args.push("-m");
        args.push(message);
        self.run_git(&args)?;

        let hash = self.run_git(&["rev-parse", "HEAD"])?;
        Ok(hash.trim().to_string())
    }

    /// Lists all worktrees associated with this repository.
    pub fn list_worktrees(&self) -> DcResult<Vec<WorktreeInfo>> {
        let out = self.run_git(&["worktree", "list", "--porcelain"])?;
        Ok(parse_worktrees_porcelain(&out))
    }

    /// Adds a new linked worktree at `path` for `branch` (creating the branch if `create_branch`).
    pub fn add_worktree(
        &self,
        path: impl AsRef<Path>,
        branch: &str,
        create_branch: bool,
    ) -> DcResult<WorktreeInfo> {
        self.add_worktree_internal(path, branch, create_branch, None)
    }

    /// Adds a new linked worktree at `path` creating `branch` anchored explicitly at `start_rev`.
    pub fn add_worktree_from_rev(
        &self,
        path: impl AsRef<Path>,
        branch: &str,
        start_rev: &str,
    ) -> DcResult<WorktreeInfo> {
        let rev = start_rev.trim();
        validate_ref_arg(rev)?;
        self.add_worktree_internal(path, branch, true, Some(rev))
    }

    fn add_worktree_internal(
        &self,
        path: impl AsRef<Path>,
        branch: &str,
        create_branch: bool,
        start_rev: Option<&str>,
    ) -> DcResult<WorktreeInfo> {
        let trimmed_branch = branch.trim();
        if create_branch {
            validate_branch_name(trimmed_branch)?;
        } else {
            validate_ref_arg(trimmed_branch)?;
        }

        let path_str = path.as_ref().to_string_lossy().into_owned();
        if path_str.trim().is_empty() || path_str.starts_with('-') {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "invalid worktree path",
            ));
        }

        if create_branch {
            if let Some(rev) = start_rev {
                self.run_git(&["worktree", "add", "-b", trimmed_branch, &path_str, rev])?;
            } else {
                self.run_git(&["worktree", "add", "-b", trimmed_branch, &path_str])?;
            }
        } else {
            self.run_git(&["worktree", "add", &path_str, trimmed_branch])?;
        }

        let canonical_target = dc_core::canonicalize(path.as_ref()).ok();
        let list = self.list_worktrees()?;
        if let Some(found) = list.iter().find(|wt| {
            let wt_path = Path::new(&wt.path);
            wt_path == path.as_ref()
                || canonical_target
                    .as_ref()
                    .is_some_and(|c| dc_core::canonicalize(wt_path).ok().as_ref() == Some(c))
        }) {
            return Ok(found.clone());
        }

        Ok(WorktreeInfo {
            path: path_str,
            head_hash: self
                .run_git(&["rev-parse", "HEAD"])
                .unwrap_or_default()
                .trim()
                .to_string(),
            branch: Some(trimmed_branch.to_string()),
            is_bare: false,
            is_main: false,
            is_detached: false,
        })
    }

    /// Prunes stale linked worktree administrative metadata (`git worktree prune`).
    pub fn prune_worktrees(&self) -> DcResult<()> {
        self.run_git(&["worktree", "prune"])?;
        Ok(())
    }

    /// Removes a linked worktree at `path`.
    pub fn remove_worktree(&self, path: impl AsRef<Path>, force: bool) -> DcResult<()> {
        let path_str = path.as_ref().to_string_lossy().into_owned();
        if path_str.trim().is_empty() || path_str.starts_with('-') {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "invalid worktree path",
            ));
        }
        if force {
            self.run_git(&["worktree", "remove", "--force", &path_str])?;
        } else {
            self.run_git(&["worktree", "remove", &path_str])?;
        }
        Ok(())
    }

    /// Pushes current working-tree changes onto the stash stack.
    pub fn stash_push(&self, message: Option<&str>, include_untracked: bool) -> DcResult<()> {
        self.stash_push_with_options(message, include_untracked, false)
    }

    /// `git stash push` with `-u` (untracked files) and `--keep-index` (staged changes stay
    /// staged and in the working tree).
    pub fn stash_push_with_options(
        &self,
        message: Option<&str>,
        include_untracked: bool,
        keep_index: bool,
    ) -> DcResult<()> {
        let has_head = self
            .run_git_raw(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?
            .success;
        if !has_head {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "The repository has no commit yet, so there is nothing to stash against",
                &self.root,
            )
            .with_i18n("git.stash.noInitialCommit", Default::default()));
        }
        let mut args = vec!["stash", "push"];
        if include_untracked {
            args.push("-u");
        }
        if keep_index {
            args.push("--keep-index");
        }
        if let Some(msg) = message.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("-m");
            args.push(msg);
        }
        // `git stash push` without changes prints "No local changes to save" and exits 0:
        // whether a stash entry was created is read from `refs/stash` before and after.
        // Never repeated: `git stash push` writes `refs/stash` first and resets the working tree
        // afterwards, so a repeat after a late failure would create a second entry (E23).
        let before = self.stash_top()?;
        if let Err(err) = self.run_git(&args) {
            if self.stash_top()? != before {
                return Err(DcError::with_path(
                    DcErrorCode::Internal,
                    format!(
                        "The changes were saved as stash@{{0}}, but Git could not reset the working \
                         tree afterwards, so they are still there as well: {}",
                        err.message
                    ),
                    &self.root,
                ));
            }
            return Err(err);
        }
        if self.stash_top()? == before {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "No local changes to stash",
                &self.root,
            )
            .with_i18n("git.stash.nothingToStash", Default::default()));
        }
        Ok(())
    }

    /// Object id of `refs/stash`, or `None` without stash entries.
    pub(super) fn stash_top(&self) -> DcResult<Option<String>> {
        let out = self.run_git_raw(&["rev-parse", "--verify", "--quiet", "refs/stash"])?;
        Ok(out
            .success
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
    }

    /// Patch of `stash@{index}` including the untracked files of a `-u` stash, for the preview
    /// of the Unstash dialog. Larger patches are cut at [`MAX_STASH_PATCH_BYTES`] with a marker.
    pub fn stash_show_patch(&self, index: usize) -> DcResult<String> {
        let spec = format!("stash@{{{index}}}");
        let exists = self
            .run_git_raw(&["rev-parse", "--verify", "--quiet", &spec])?
            .success;
        if !exists {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                format!("{spec} does not exist"),
                &self.root,
            ));
        }
        let bytes = self.run_git_bytes(&[
            "stash",
            "show",
            "-p",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--include-untracked",
            &spec,
        ])?;
        Ok(truncate_patch(&bytes, MAX_STASH_PATCH_BYTES))
    }

    /// Lists all entries currently stored on the stash stack.
    pub fn stash_list(&self) -> DcResult<Vec<StashEntry>> {
        let out = self.run_git(&["stash", "list", "--format=%gd%x1f%aI%x1f%gs"])?;
        let mut entries = Vec::new();
        for (idx, line) in out.lines().enumerate() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.splitn(3, FIELD_SEP).collect();
            if parts.len() < 3 {
                continue;
            }
            let reference = parts[0].to_string();
            let timestamp = parts[1].to_string();
            let raw_subject = parts[2];
            let (branch, message) = parse_stash_subject(raw_subject);
            entries.push(StashEntry {
                index: idx,
                reference,
                branch,
                message,
                timestamp,
            });
        }
        Ok(entries)
    }

    /// Pops stash entry `stash@{index}` back into the working tree.
    pub fn stash_pop(&self, index: usize) -> DcResult<()> {
        let spec = format!("stash@{{{index}}}");
        self.run_git_combined(&["stash", "pop", &spec])?;
        Ok(())
    }

    /// Generates a patch string for a specific commit/range, or working-tree diff when `None`.
    pub fn create_patch(&self, commit_or_range: Option<&str>) -> DcResult<String> {
        if let Some(rev) = commit_or_range.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ref_arg(rev)?;
            if rev.contains("..") {
                self.run_git(&["format-patch", "--stdout", rev])
            } else {
                self.run_git(&["format-patch", "-1", "--stdout", rev])
            }
        } else {
            let has_head = self
                .run_git_raw(&["rev-parse", "--verify", "HEAD"])?
                .success;
            if has_head {
                self.run_git(&["diff", "HEAD"])
            } else {
                self.run_git(&["diff"])
            }
        }
    }
}

/// Largest stash patch [`GitRepo::stash_show_patch`] returns in one piece.
pub const MAX_STASH_PATCH_BYTES: usize = 1024 * 1024;

/// Lossy UTF-8 text of `bytes`, cut at `limit` bytes on a character boundary with a marker line.
fn truncate_patch(bytes: &[u8], limit: usize) -> String {
    if bytes.len() <= limit {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut text = String::from_utf8_lossy(&bytes[..limit]).into_owned();
    // A multi-byte character cut in half turns into U+FFFD at the end: drop it.
    while text.ends_with('\u{FFFD}') {
        text.pop();
    }
    if let Some(last_newline) = text.rfind('\n') {
        text.truncate(last_newline + 1);
    }
    text.push_str(&format!(
        "\n[Dev Commander: preview truncated after {} KiB of {} KiB]\n",
        limit / 1024,
        bytes.len() / 1024
    ));
    text
}
