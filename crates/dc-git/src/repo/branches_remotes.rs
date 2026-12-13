use super::*;

impl GitRepo {
    /// Lists all local branches, remote-tracking branches, and tags. The symbolic
    /// `refs/remotes/<remote>/HEAD` aliases are left out.
    pub fn list_branches_and_tags(&self) -> DcResult<Vec<BranchRef>> {
        let out = self.run_git(&[
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname)%1f%(refname:short)%1f%(objectname)%1f%(HEAD)",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ])?;

        let mut refs = Vec::new();
        for line in out.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split(FIELD_SEP).collect();
            if parts.len() < 4 {
                continue;
            }
            let full_ref = parts[0];
            let short_name = parts[1];
            let target_hash = parts[2];
            let is_head = parts[3].trim() == "*";

            let kind = if full_ref.starts_with("refs/heads/") {
                BranchKind::Local
            } else if full_ref.starts_with("refs/remotes/") {
                // Skip symbolic HEAD aliases like origin/HEAD. Decided on the full name: newer
                // Git abbreviates `refs/remotes/origin/HEAD` to just `origin`.
                if full_ref.ends_with("/HEAD") {
                    continue;
                }
                BranchKind::Remote
            } else if full_ref.starts_with("refs/tags/") {
                BranchKind::Tag
            } else {
                continue;
            };

            refs.push(BranchRef {
                name: short_name.to_string(),
                full_ref: full_ref.to_string(),
                kind,
                is_head,
                target_hash: target_hash.to_string(),
            });
        }

        Ok(refs)
    }

    /// Lists branches and tags and groups them into a hierarchical sidebar tree.
    pub fn group_branches_tree(&self) -> DcResult<Vec<BranchTreeNode>> {
        let refs = self.list_branches_and_tags()?;
        Ok(group_branches_tree(&refs))
    }

    /// Checks out an existing branch or commit reference.
    pub fn checkout_branch(&self, name: &str) -> DcResult<()> {
        let trimmed = name.trim();
        validate_ref_arg(trimmed)?;
        self.run_git(&["checkout", trimmed])?;
        Ok(())
    }

    /// Creates a new local branch, optionally starting at `start_point` and checking it out.
    pub fn create_branch(
        &self,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> DcResult<()> {
        let trimmed = name.trim();
        validate_branch_name(trimmed)?;
        if let Some(sp) = start_point {
            validate_ref_arg(sp.trim())?;
        }

        if checkout {
            match start_point.map(str::trim).filter(|s| !s.is_empty()) {
                Some(sp) => self.run_git(&["checkout", "-b", trimmed, sp])?,
                None => self.run_git(&["checkout", "-b", trimmed])?,
            };
        } else {
            match start_point.map(str::trim).filter(|s| !s.is_empty()) {
                Some(sp) => self.run_git(&["branch", trimmed, sp])?,
                None => self.run_git(&["branch", trimmed])?,
            };
        }
        Ok(())
    }

    /// Deletes a local branch (`-d`, or `-D` when `force` is true).
    pub fn delete_branch(&self, name: &str, force: bool) -> DcResult<()> {
        let trimmed = name.trim();
        validate_branch_name(trimmed)?;
        let flag = if force { "-D" } else { "-d" };
        self.run_git(&["branch", flag, trimmed])?;
        Ok(())
    }

    pub fn rename_branch(&self, old_name: &str, new_name: &str) -> DcResult<()> {
        let old_trimmed = old_name.trim();
        let new_trimmed = new_name.trim();
        validate_branch_name(old_trimmed)?;
        validate_branch_name(new_trimmed)?;
        self.run_git(&["branch", "-m", old_trimmed, new_trimmed])?;
        Ok(())
    }

    /// Pushes local commits to a remote (optionally setting upstream or using `--force-with-lease`).
    pub fn push(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
        set_upstream: bool,
        force_with_lease: bool,
    ) -> DcResult<String> {
        let mut args = vec!["push"];
        if set_upstream {
            args.push("--set-upstream");
        }
        if force_with_lease {
            args.push("--force-with-lease");
        }
        let remote_val = remote.map(str::trim).filter(|s| !s.is_empty());
        let branch_val = branch.map(str::trim).filter(|s| !s.is_empty());
        if let Some(r) = remote_val {
            validate_ref_arg(r)?;
            args.push(r);
        } else if set_upstream || branch_val.is_some() {
            args.push("origin");
        }
        if let Some(b) = branch_val {
            validate_ref_arg(b)?;
            args.push(b);
        }
        self.run_git_combined(&args)
    }

    /// Pulls commits from a remote using merge or rebase.
    ///
    /// The strategy is always explicit: `--rebase`, or `--no-rebase --ff --no-edit` for a merge
    /// (fast-forward when possible, otherwise a merge commit). Without it Git 2.27+ refuses
    /// divergent branches, and a user's `pull.rebase` / `pull.ff=only` would silently turn the
    /// choice of the dialog around (Checklist E17). `--autostash` keeps local changes (also the
    /// editor buffers saved right before) out of the way and puts them back afterwards; when
    /// putting them back conflicts, the result says so and the changes stay in the stash.
    ///
    /// `--autostash` could not put the local changes back cleanly when a new stash entry
    /// remains afterwards: Git stores the autostash there only in that case. This is read from
    /// `refs/stash` instead of Git's message, which differs between Git versions (2.51: "Applying
    /// autostash resulted in conflicts", later: "Your local changes are stashed, however
    /// applying them resulted in conflicts") and with the user's locale.
    ///
    /// Never repeated after a failure: a pull may have fetched, merged or started rebasing
    /// before it stopped (Checklist E23).
    pub fn pull(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
        rebase: bool,
    ) -> DcResult<String> {
        let mut args = vec!["pull", "--autostash"];
        if rebase {
            args.push("--rebase");
        } else {
            args.extend(["--no-rebase", "--ff", "--no-edit"]);
        }
        if let Some(r) = remote.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ref_arg(r)?;
            args.push(r);
            if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
                validate_ref_arg(b)?;
                args.push(b);
            }
        }
        let stash_before = self.stash_top()?;
        let output = self.run_git_combined(&args)?;
        if self.stash_top()? != stash_before {
            return Err(autostash_error(output, &self.root));
        }
        Ok(output)
    }

    /// `Some(rebase)`: the caller's explicit choice; `None`: [`Self::pull_with_user_strategy`].
    pub fn pull_choice(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
        rebase: Option<bool>,
    ) -> DcResult<String> {
        match rebase {
            Some(rebase) => self.pull(remote, branch, rebase),
            None => self.pull_with_user_strategy(remote, branch),
        }
    }

    /// Pull without an explicit choice (Git browser toolbar, remote sessions): behaves like
    /// `git pull` did before Prompt 033. When the user configured a strategy (`pull.rebase`,
    /// `branch.<name>.rebase` or `pull.ff`, any value), a plain `git pull` lets Git apply it
    /// exactly (booleans like `yes`/`1`, `pull.ff=only` refusing a divergence included). Only
    /// without any configuration it passes `--no-rebase`, Git's own default before it started
    /// to refuse divergent branches. No `--autostash` on this path: it would change what a
    /// plain `git pull` does with a dirty working tree.
    pub fn pull_with_user_strategy(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
    ) -> DcResult<String> {
        let is_set = |key: &str| -> DcResult<bool> {
            Ok(self.run_git_raw(&["config", "--get", key])?.success)
        };
        let mut configured = is_set("pull.rebase")? || is_set("pull.ff")?;
        if !configured && let Some(name) = self.current_branch()? {
            configured = is_set(&format!("branch.{name}.rebase"))?;
        }
        let mut args = vec!["pull"];
        if !configured {
            args.extend(["--no-rebase", "--no-edit"]);
        }
        if let Some(r) = remote.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ref_arg(r)?;
            args.push(r);
            if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
                validate_ref_arg(b)?;
                args.push(b);
            }
        }
        self.run_git_combined(&args)
    }

    /// Fetches remote references (`--all` when `remote` is `None`, optionally `--prune`).
    pub fn fetch(&self, remote: Option<&str>, prune: bool) -> DcResult<String> {
        let mut args = vec!["fetch"];
        if prune {
            args.push("--prune");
        }
        if let Some(r) = remote.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ref_arg(r)?;
            args.push(r);
        } else {
            args.push("--all");
        }
        self.run_git_combined(&args)
    }

    /// Clones a repository from `url` into `destination`, streaming `--progress` lines to `on_progress`.
    pub fn clone_repo<F>(
        url: &str,
        destination: impl AsRef<Path>,
        mut on_progress: F,
    ) -> DcResult<Self>
    where
        F: FnMut(&str),
    {
        let trimmed_url = url.trim();
        if trimmed_url.is_empty() || trimmed_url.starts_with('-') || trimmed_url.contains('\0') {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Clone URL must not be empty or start with '-'",
            ));
        }
        let dest = destination.as_ref().to_path_buf();
        let dest_str = dest.to_string_lossy().into_owned();
        if dest_str.trim().is_empty() || dest_str.starts_with('-') {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Clone destination path is invalid",
            ));
        }

        let mut cmd = Command::new("git");
        apply_hardened_git_args(
            &mut cmd,
            &["clone", "--progress", "--", trimmed_url, &dest_str],
        );
        let mut child = cmd
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| DcError::from_io(err, &dest))?;

        let mut stderr_lines = Vec::new();
        if let Some(stderr) = child.stderr.take() {
            let mut reader = BufReader::new(stderr);
            let mut chunk = Vec::new();
            loop {
                chunk.clear();
                let mut byte = [0_u8; 1];
                let mut eof = false;
                loop {
                    match reader.read(&mut byte) {
                        Ok(0) => {
                            eof = true;
                            break;
                        }
                        Ok(_) => {
                            if byte[0] == b'\r' || byte[0] == b'\n' {
                                break;
                            }
                            chunk.push(byte[0]);
                        }
                        Err(err) => return Err(DcError::from_io(err, &dest)),
                    }
                }
                if !chunk.is_empty() {
                    let line = String::from_utf8_lossy(&chunk).trim().to_string();
                    if !line.is_empty() {
                        on_progress(&line);
                        stderr_lines.push(line);
                    }
                }
                if eof {
                    break;
                }
            }
        }

        let status = child.wait().map_err(|err| DcError::from_io(err, &dest))?;
        if status.success() {
            Ok(Self { root: dest })
        } else {
            let msg = if stderr_lines.is_empty() {
                "git clone failed".to_string()
            } else {
                stderr_lines.join("\n")
            };
            Err(DcError::with_path(DcErrorCode::Internal, msg, &dest))
        }
    }

    /// Resets the current branch to `target` using `Soft`, `Mixed`, or `Hard` mode.
    pub fn reset(&self, target: &str, mode: ResetMode) -> DcResult<String> {
        let trimmed = target.trim();
        validate_ref_arg(trimmed)?;
        self.run_git_combined(&["reset", mode.as_git_flag(), trimmed])
    }

    /// Rebases the current branch onto `upstream`, reporting conflicts cleanly.
    pub fn rebase(&self, upstream: &str) -> DcResult<MergeBranchResult> {
        let trimmed = upstream.trim();
        validate_ref_arg(trimmed)?;
        // `--autostash`: the editor buffers saved before the rebase must not block it.
        let stash_before = self.stash_top()?;
        let result = self.run_conflict_aware_op(&["rebase", "--autostash", trimmed])?;
        if result.merged && self.stash_top()? != stash_before {
            // The rebase itself is complete; only putting the local changes back conflicted.
            return Err(
                DcError::with_path(DcErrorCode::InvalidInput, result.output, &self.root)
                    .with_i18n("git.rebase.autostashConflict", Default::default()),
            );
        }
        Ok(result)
    }

    /// Applies commit `commit` onto HEAD (`git cherry-pick`), reporting conflicts cleanly.
    pub fn cherry_pick(&self, commit: &str) -> DcResult<MergeBranchResult> {
        let trimmed = commit.trim();
        validate_ref_arg(trimmed)?;
        self.run_conflict_aware_op(&["cherry-pick", trimmed])
    }

    /// Creates a new commit reverting `commit` (`git revert --no-edit`), reporting conflicts cleanly.
    pub fn revert_commit(&self, commit: &str) -> DcResult<MergeBranchResult> {
        let trimmed = commit.trim();
        validate_ref_arg(trimmed)?;
        self.run_conflict_aware_op(&["revert", "--no-edit", trimmed])
    }

    /// Creates a lightweight or annotated tag.
    pub fn create_tag(
        &self,
        name: &str,
        target: Option<&str>,
        message: Option<&str>,
    ) -> DcResult<()> {
        let trimmed = name.trim();
        validate_branch_name(trimmed)?;
        let mut args = vec!["tag"];
        if let Some(msg) = message.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("-a");
            args.push(trimmed);
            args.push("-m");
            args.push(msg);
        } else {
            args.push(trimmed);
        }
        if let Some(t) = target.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ref_arg(t)?;
            args.push(t);
        }
        self.run_git(&args)?;
        Ok(())
    }

    /// Deletes a local tag (`git tag -d`).
    pub fn delete_tag(&self, name: &str) -> DcResult<()> {
        let trimmed = name.trim();
        validate_branch_name(trimmed)?;
        self.run_git(&["tag", "-d", trimmed])?;
        Ok(())
    }

    /// Adds a new remote (`git remote add <name> <url>`).
    pub fn add_remote(&self, name: &str, url: &str) -> DcResult<()> {
        let trimmed_name = name.trim();
        let trimmed_url = url.trim();
        validate_branch_name(trimmed_name)?;
        if trimmed_url.is_empty() || trimmed_url.starts_with('-') || trimmed_url.contains('\0') {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Remote URL must not be empty or start with '-'",
            ));
        }
        self.run_git(&["remote", "add", trimmed_name, trimmed_url])?;
        Ok(())
    }

    /// Removes a configured remote (`git remote remove <name>`).
    pub fn remove_remote(&self, name: &str) -> DcResult<()> {
        let trimmed_name = name.trim();
        validate_branch_name(trimmed_name)?;
        self.run_git(&["remote", "remove", trimmed_name])?;
        Ok(())
    }

    fn run_conflict_aware_op(&self, args: &[&str]) -> DcResult<MergeBranchResult> {
        let out = self.run_git_raw(args)?;
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout).trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .trim()
        .to_string();

        if out.success {
            return Ok(MergeBranchResult {
                merged: true,
                has_conflicts: false,
                conflicting_files: Vec::new(),
                output: combined,
            });
        }

        let status = self.status()?;
        if status.has_conflicts {
            let conflicting_files = status
                .files
                .into_iter()
                .filter(|f| f.status == FileStatusKind::Conflicted)
                .map(|f| f.path)
                .collect();
            return Ok(MergeBranchResult {
                merged: false,
                has_conflicts: true,
                conflicting_files,
                output: combined,
            });
        }

        Err(DcError::with_path(
            DcErrorCode::Internal,
            combined,
            &self.root,
        ))
    }

    /// Merges `branch` into the current HEAD, surfacing merge conflicts in [`MergeBranchResult`].
    pub fn merge_branch(&self, branch: &str) -> DcResult<MergeBranchResult> {
        self.merge_branch_with_message(branch, None)
    }

    /// Merges `branch` into the current HEAD with an optional custom commit message.
    pub fn merge_branch_with_message(
        &self,
        branch: &str,
        message: Option<&str>,
    ) -> DcResult<MergeBranchResult> {
        let trimmed = branch.trim();
        validate_ref_arg(trimmed)?;
        if let Some(msg) = message.map(str::trim).filter(|s| !s.is_empty()) {
            self.run_conflict_aware_op(&["merge", "--no-ff", "-m", msg, trimmed])
        } else {
            self.run_conflict_aware_op(&["merge", "--no-edit", trimmed])
        }
    }

    /// Fast-forwards the current HEAD strictly to `branch` (`git merge --ff-only`).
    pub fn merge_ff_only(&self, branch: &str) -> DcResult<MergeBranchResult> {
        let trimmed = branch.trim();
        validate_ref_arg(trimmed)?;
        self.run_conflict_aware_op(&["merge", "--ff-only", trimmed])
    }

    /// Cherry-picks all commits in `base_rev..branch` onto the current HEAD, surfacing conflicts.
    pub fn cherry_pick_range(&self, base_rev: &str, branch: &str) -> DcResult<MergeBranchResult> {
        let base_trimmed = base_rev.trim();
        let branch_trimmed = branch.trim();
        validate_ref_arg(base_trimmed)?;
        validate_ref_arg(branch_trimmed)?;
        let count = self.count_unmerged_commits(branch_trimmed, base_trimmed)?;
        if count == 0 {
            return Ok(MergeBranchResult {
                merged: true,
                has_conflicts: false,
                conflicting_files: Vec::new(),
                output: "No new commits to cherry-pick.".to_string(),
            });
        }
        let range = format!("{base_trimmed}..{branch_trimmed}");
        self.run_conflict_aware_op(&["cherry-pick", &range])
    }

    /// Returns the full commit SHA of `HEAD`.
    pub fn head_commit(&self) -> DcResult<String> {
        Ok(self.run_git(&["rev-parse", "HEAD"])?.trim().to_string())
    }

    /// Returns the currently checked out local branch name, or `None` if HEAD is detached.
    pub fn current_branch(&self) -> DcResult<Option<String>> {
        let out = self.run_git_raw(&["symbolic-ref", "--short", "HEAD"])?;
        if !out.success {
            return Ok(None);
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let name = stdout.trim();
        if name.is_empty() {
            Ok(None)
        } else {
            Ok(Some(name.to_string()))
        }
    }

    /// Stages all working-tree and untracked (non-ignored) changes and commits them if dirty.
    /// Counts commits reachable from `branch` that are not reachable from `target_ref`.
    pub fn count_unmerged_commits(&self, branch: &str, target_ref: &str) -> DcResult<usize> {
        let trimmed_branch = branch.trim();
        let trimmed_target = target_ref.trim();
        validate_ref_arg(trimmed_branch)?;
        validate_ref_arg(trimmed_target)?;
        let range = format!("{trimmed_target}..{trimmed_branch}");
        let out = self.run_git(&["rev-list", "--count", &range])?;
        out.trim().parse::<usize>().map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to parse git rev-list count `{}`: {err}", out.trim()),
            )
        })
    }
}

fn autostash_error(output: String, root: &Path) -> DcError {
    DcError::with_path(DcErrorCode::InvalidInput, output, root)
        .with_i18n("git.pull.autostashConflict", Default::default())
}
