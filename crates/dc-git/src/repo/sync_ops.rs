//! Push preview, repository facts for the `Git >` menu and GitHub/GitLab web links.

use super::*;
use crate::hosting_links::{
    WebLinkTarget, build_web_url, parse_remote_url, provider_for_host, repository_web_url,
};
use crate::models::{GitOperationKind, GitRepoContextSummary, PushPreview, RemoteWebLink};

/// Upstream of the checked out branch as configured in `branch.<name>.remote` / `.merge`.
pub(super) struct Upstream {
    pub(super) remote: String,
    pub(super) branch: String,
}

/// Snapshot of checked-out branch, upstream `(remote, branch)`, and remotes ordered by preference.
pub(crate) struct OrderedRemotesSnapshot {
    pub(crate) current_branch: Option<String>,
    pub(crate) upstream: Option<(String, String)>,
    pub(crate) remotes: Vec<(String, String)>,
}

impl GitRepo {
    fn config_value(&self, key: &str) -> DcResult<Option<String>> {
        let out = self.run_git_raw(&["config", "--get", key])?;
        if !out.success {
            return Ok(None);
        }
        let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!value.is_empty()).then_some(value))
    }

    pub(super) fn upstream_of(&self, branch: &str) -> DcResult<Option<Upstream>> {
        let remote = self.config_value(&format!("branch.{branch}.remote"))?;
        let merge = self.config_value(&format!("branch.{branch}.merge"))?;
        Ok(match (remote, merge) {
            // `.` means "this repository": no remote to push to or to link.
            (Some(remote), Some(merge)) if remote != "." => Some(Upstream {
                remote,
                branch: merge
                    .strip_prefix("refs/heads/")
                    .unwrap_or(merge.as_str())
                    .to_string(),
            }),
            _ => None,
        })
    }

    /// Configured remotes as `(name, fetch URL)` in `git remote` order.
    pub(crate) fn remotes_with_urls(&self) -> DcResult<Vec<(String, String)>> {
        let out = self.run_git(&["remote", "-v"])?;
        let mut remotes: Vec<(String, String)> = Vec::new();
        for line in out.lines() {
            let mut parts = line.split_whitespace();
            let (Some(name), Some(url)) = (parts.next(), parts.next()) else {
                continue;
            };
            if !remotes.iter().any(|(known, _)| known == name) {
                remotes.push((name.to_string(), url.to_string()));
            }
        }
        Ok(remotes)
    }

    pub(super) fn ref_exists(&self, full_ref: &str) -> DcResult<bool> {
        Ok(self
            .run_git_raw(&["rev-parse", "--verify", "--quiet", full_ref])?
            .success)
    }

    fn head_exists(&self) -> DcResult<bool> {
        self.ref_exists("HEAD^{commit}")
    }

    /// Outgoing commits of `HEAD` towards `remote`/`branch` (defaults as in
    /// [`Self::push_preview`]), newest first.
    pub fn outgoing_commits(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
        limit: usize,
    ) -> DcResult<Vec<CommitEntry>> {
        Ok(self.push_preview(remote, branch, limit)?.commits)
    }

    /// What a push of the checked out branch would send.
    ///
    /// Remote: `remote` > the branch's upstream remote > `origin` > the first remote. Target
    /// branch: `branch` > the upstream branch (same remote) > the local branch name. When the
    /// remote-tracking ref exists the commits are `<remote>/<target>..HEAD`; otherwise every
    /// commit of `HEAD` the remote does not know yet (`HEAD --not --remotes=<remote>`).
    pub fn push_preview(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
        limit: usize,
    ) -> DcResult<PushPreview> {
        let remote_arg = remote.map(str::trim).filter(|s| !s.is_empty());
        let branch_arg = branch.map(str::trim).filter(|s| !s.is_empty());
        if let Some(r) = remote_arg {
            validate_branch_name(r)?;
        }
        if let Some(b) = branch_arg {
            validate_branch_name(b)?;
        }
        let local = self.current_branch()?;
        let has_head = self.head_exists()?;
        let detached = local.is_none() && has_head;
        let upstream = match local.as_deref() {
            Some(name) => self.upstream_of(name)?,
            None => None,
        };
        let remotes = self.remotes_with_urls()?;
        let target_remote = remote_arg
            .map(str::to_string)
            .or_else(|| upstream.as_ref().map(|u| u.remote.clone()))
            .or_else(|| {
                remotes
                    .iter()
                    .find(|(name, _)| name == "origin")
                    .or_else(|| remotes.first())
                    .map(|(name, _)| name.clone())
            });
        let target_branch = branch_arg.map(str::to_string).or_else(|| {
            match (&upstream, target_remote.as_deref()) {
                (Some(u), Some(r)) if u.remote == r => Some(u.branch.clone()),
                _ => local.clone(),
            }
        });

        let mut preview = PushPreview {
            branch: local,
            detached,
            has_commits: has_head,
            remote: target_remote.clone(),
            remote_branch: target_branch.clone(),
            has_upstream: upstream.is_some(),
            remote_branch_exists: false,
            commits: Vec::new(),
            truncated: false,
        };
        let Some(remote_name) = target_remote else {
            return Ok(preview);
        };
        if !has_head {
            return Ok(preview);
        }
        let tracking = target_branch
            .as_deref()
            .map(|b| format!("refs/remotes/{remote_name}/{b}"));
        let mut args: Vec<String> = vec![
            "log".into(),
            "--topo-order".into(),
            "--pretty=format:%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1f%P%x1f%D%x1e".into(),
            format!("--max-count={}", limit.saturating_add(1)),
        ];
        match tracking {
            Some(tracking) if self.ref_exists(&tracking)? => {
                preview.remote_branch_exists = true;
                args.push(format!("{tracking}..HEAD"));
            }
            _ => {
                args.push("HEAD".into());
                args.push("--not".into());
                args.push(format!("--remotes={remote_name}"));
            }
        }
        args.push("--".into());
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut commits = parse_log_records(&self.run_git(&arg_refs)?);
        if commits.len() > limit {
            commits.truncate(limit);
            preview.truncated = true;
        }
        preview.commits = commits;
        Ok(preview)
    }

    /// Remote the menu links and the provider detection try first: the upstream remote of the
    /// checked out branch, then `origin`, then the first remote.
    fn preferred_remote<'a>(
        &self,
        remotes: &'a [(String, String)],
        upstream: Option<&Upstream>,
    ) -> Option<&'a (String, String)> {
        upstream
            .and_then(|u| remotes.iter().find(|(name, _)| *name == u.remote))
            .or_else(|| remotes.iter().find(|(name, _)| name == "origin"))
            .or_else(|| remotes.first())
    }

    /// Cheap facts for the `Git >` context menu. A folder outside any repository yields
    /// `is_git_repo: false` instead of an error.
    pub fn context_summary(&self) -> DcResult<GitRepoContextSummary> {
        let inside = self.run_git_raw(&["rev-parse", "--is-inside-work-tree"])?;
        if !inside.success || String::from_utf8_lossy(&inside.stdout).trim() != "true" {
            return Ok(GitRepoContextSummary::default());
        }
        let branch = self.current_branch()?;
        let head = self.run_git_raw(&["rev-parse", "--short", "--verify", "--quiet", "HEAD"])?;
        let head_short_hash = head
            .success
            .then(|| String::from_utf8_lossy(&head.stdout).trim().to_string())
            .filter(|h| !h.is_empty());
        let stash_count = self
            .run_git(&["stash", "list", "--format=%gd"])?
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count();
        let remotes = self.remotes_with_urls()?;
        let upstream = match branch.as_deref() {
            Some(name) => self.upstream_of(name)?,
            None => None,
        };
        // The preferred remote first, then any other: the same choice the web links make.
        let hosting_provider = self
            .preferred_remote(&remotes, upstream.as_ref())
            .into_iter()
            .chain(remotes.iter())
            .find_map(|(_, url)| {
                parse_remote_url(url)
                    .ok()
                    .and_then(|parsed| provider_for_host(&parsed.host))
            });
        // No optional locks: this query runs in the background next to writing operations.
        let status = self.run_git_readonly(&["status", "--porcelain=v1", "-unormal"])?;
        Ok(GitRepoContextSummary {
            is_git_repo: true,
            branch,
            head_short_hash,
            stash_count,
            remote_count: remotes.len(),
            hosting_provider,
            has_local_changes: status.lines().any(|l| !l.trim().is_empty()),
            operation_in_progress: self.operation_in_progress()?,
        })
    }

    /// The multi-step operation Git stopped in, read from the marker files in the Git
    /// directory. Also covers stops without conflict entries (a failed commit signature, a
    /// foreign `index.lock`), which `git status` alone does not show (Checklist E24).
    pub fn operation_in_progress(&self) -> DcResult<Option<GitOperationKind>> {
        let git_dir = self.git_dir()?;
        let has = |name: &str| git_dir.join(name).exists();
        Ok(if has("rebase-merge") || has("rebase-apply") {
            Some(GitOperationKind::Rebase)
        } else if has("MERGE_HEAD") {
            Some(GitOperationKind::Merge)
        } else if has("CHERRY_PICK_HEAD") {
            Some(GitOperationKind::CherryPick)
        } else if has("REVERT_HEAD") {
            Some(GitOperationKind::Revert)
        } else if has("BISECT_LOG") {
            Some(GitOperationKind::Bisect)
        } else {
            None
        })
    }

    /// Aborts the operation Git stopped in (`--abort`, `bisect reset`) and returns which one it
    /// was; `None` when nothing was in progress.
    pub fn abort_operation(&self) -> DcResult<Option<GitOperationKind>> {
        let Some(kind) = self.operation_in_progress()? else {
            return Ok(None);
        };
        let args: &[&str] = match kind {
            GitOperationKind::Rebase => &["rebase", "--abort"],
            GitOperationKind::Merge => &["merge", "--abort"],
            GitOperationKind::CherryPick => &["cherry-pick", "--abort"],
            GitOperationKind::Revert => &["revert", "--abort"],
            GitOperationKind::Bisect => &["bisect", "reset"],
        };
        self.run_git_combined(args)?;
        Ok(Some(kind))
    }

    /// Remotes ordered by preference (checked-out branch upstream -> `origin` -> remaining),
    /// plus checked-out local branch and upstream `(remote, branch)`.
    pub(crate) fn ordered_remotes_and_upstream(&self) -> DcResult<OrderedRemotesSnapshot> {
        let current_branch = self.current_branch()?;
        let upstream = match current_branch.as_deref() {
            Some(name) => self.upstream_of(name)?,
            None => None,
        };
        let remotes = self.remotes_with_urls()?;
        let mut ordered: Vec<(String, String)> = Vec::with_capacity(remotes.len());
        if let Some(pref) = self.preferred_remote(&remotes, upstream.as_ref()) {
            ordered.push(pref.clone());
        }
        for entry in remotes {
            if !ordered.iter().any(|(name, _)| *name == entry.0) {
                ordered.push(entry);
            }
        }
        let upstream_tuple = upstream.map(|u| (u.remote, u.branch));
        Ok(OrderedRemotesSnapshot {
            current_branch,
            upstream: upstream_tuple,
            remotes: ordered,
        })
    }

    /// Resolves `refs/remotes/<remote>/HEAD` symbolic target branch name, if present.
    pub(crate) fn remote_default_branch(&self, remote: &str) -> DcResult<Option<String>> {
        let ref_name = format!("refs/remotes/{remote}/HEAD");
        let out = self.run_git_raw(&["symbolic-ref", "--quiet", &ref_name])?;
        if !out.success {
            return Ok(None);
        }
        let target = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let prefix = format!("refs/remotes/{remote}/");
        Ok(target
            .strip_prefix(&prefix)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string))
    }

    /// Subject line of `HEAD`, or `None` for an unborn repository.
    pub(crate) fn head_commit_subject(&self) -> DcResult<Option<String>> {
        if !self.head_exists()? {
            return Ok(None);
        }
        let out = self.run_git_raw(&["log", "-1", "--format=%s", "HEAD"])?;
        if !out.success {
            return Ok(None);
        }
        let subject = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!subject.is_empty()).then_some(subject))
    }

    /// Browser link to the repository root, a folder or a file on GitHub/GitLab.
    ///
    /// `rel_path` is relative to the folder this handle was opened for (which may lie below the
    /// repository top level). `prefer_commit_sha` links the full `HEAD` hash (a permalink);
    /// otherwise the upstream branch is used when the checked out branch has one on that remote.
    pub fn build_remote_web_url(
        &self,
        rel_path: Option<&str>,
        is_dir: bool,
        start_line: Option<usize>,
        end_line: Option<usize>,
        prefer_commit_sha: bool,
    ) -> DcResult<RemoteWebLink> {
        let project_rel = match rel_path
            .map(str::trim)
            .filter(|p| !p.is_empty() && *p != ".")
        {
            Some(raw) => {
                validate_path_arg(raw)?;
                let normalized = path_ops::normalize_pathspecs(&[raw.to_string()])?;
                normalized.into_iter().next().filter(|p| p != ".")
            }
            None => None,
        };
        let branch = self.current_branch()?;
        let upstream = match branch.as_deref() {
            Some(name) => self.upstream_of(name)?,
            None => None,
        };
        let remotes = self.remotes_with_urls()?;
        let ordered: Vec<&(String, String)> = self
            .preferred_remote(&remotes, upstream.as_ref())
            .into_iter()
            .chain(remotes.iter())
            .collect();
        let hosted = ordered.into_iter().find_map(|(name, url)| {
            let parsed = parse_remote_url(url).ok()?;
            let provider = provider_for_host(&parsed.host)?;
            Some((name.clone(), parsed, provider))
        });
        let Some((remote_name, parsed, provider)) = hosted else {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "No GitHub or GitLab remote is configured for this repository",
                &self.root,
            ));
        };
        let upstream_branch = upstream
            .filter(|u| u.remote == remote_name)
            .map(|u| u.branch);
        let (git_ref, ref_is_commit) = match (&upstream_branch, prefer_commit_sha) {
            (Some(name), false) => (name.clone(), false),
            _ => {
                if !self.head_exists()? {
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "The repository has no commit yet",
                        &self.root,
                    ));
                }
                (self.head_commit()?, true)
            }
        };
        let prefix = self
            .run_git(&["rev-parse", "--show-prefix"])?
            .trim()
            .trim_end_matches('/')
            .to_string();
        let repo_path = match (prefix.is_empty(), project_rel) {
            (true, rel) => rel,
            (false, Some(rel)) => Some(format!("{prefix}/{rel}")),
            (false, None) => Some(prefix),
        };
        let url = build_web_url(
            &parsed,
            provider,
            &WebLinkTarget {
                git_ref: &git_ref,
                path: repo_path.as_deref(),
                is_dir: is_dir || repo_path.is_none(),
                start_line,
                end_line,
            },
        )?;
        Ok(RemoteWebLink {
            url,
            repo_url: repository_web_url(&parsed, provider)?,
            provider,
            remote: remote_name,
            git_ref,
            ref_is_commit,
            upstream_branch,
        })
    }
}
