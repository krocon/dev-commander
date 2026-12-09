//! Tauri-free, cross-platform `git` CLI engine (`crates/dc-git`).
//!
//! Invokes `git` directly via `std::process::Command` with explicit argument arrays (no shell
//! expansion) to preserve full compatibility with SSH agents, GPG signing, Git hooks, and
//! worktrees across macOS, Linux, and Windows.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_relative_path};
use regex::RegexBuilder;

use crate::graph::build_commit_graph_rows;
use crate::models::{
    BlameLine, BranchKind, BranchRef, BranchTreeNode, ChangedFileEntry, CommitDetail, CommitEntry,
    CommitFilter, CommitGraphRow, FileStatusKind, GitStatusSummary, GutterDiffHunk,
    GutterDiffHunkKind, MergeBranchResult, RemoteInfo, ResetMode, StashEntry, WorkingTreeFile,
    WorktreeInfo,
};

const FIELD_SEP: char = '\x1f';
const RECORD_SEP: char = '\x1e';

/// Hardened `git -c ...` overrides prepended to remote-capable Git operations (`clone`,
/// `fetch`, `pull`, `push`, `ls-remote`) without breaking legitimate SSH transports
/// (`git@github.com:...` / `ssh://...`) in trusted workspaces.
pub const SAFE_GIT_REMOTE_ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.external=false",
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "log.showSignature=false",
    "-c",
    "gpg.program=false",
    "-c",
    "gpg.openpgp.program=false",
    "-c",
    "gpg.x509.program=false",
    "-c",
    "gpg.ssh.program=false",
];

/// Hardened `git -c ...` overrides prepended to strictly local Git operations, adding
/// `core.sshCommand=false` on top of [`SAFE_GIT_REMOTE_ARGS`].
pub const SAFE_GIT_LOCAL_ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.external=false",
    "-c",
    "core.sshCommand=false",
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "log.showSignature=false",
    "-c",
    "gpg.program=false",
    "-c",
    "gpg.openpgp.program=false",
    "-c",
    "gpg.x509.program=false",
    "-c",
    "gpg.ssh.program=false",
];

/// Builds the full hardened argument vector for a `git` invocation.
///
/// - Remote transport subcommands (`clone`, `fetch`, `pull`, `push`, `ls-remote`) NEVER inject
///   `-c core.sshCommand=false`, preserving SSH remotes in trusted workspaces.
/// - Strictly local subcommands inject `-c core.sshCommand=false` as defense-in-depth.
/// - Explicitly signed commits (`commit -S` / `--gpg-sign`) keep the user's configured GPG
///   program; all other commands disable `log.showSignature` and all `gpg.*.program` hooks.
/// - Diff-capable subcommands (`diff`, `show`, `log`, `diff-*`) inject `--no-ext-diff` and
///   `--no-textconv` so Git's built-in diff engine runs safely while poisoned hooks remain inert.
pub fn build_hardened_git_args(args: &[&str]) -> Vec<String> {
    let sub = args.first().copied().unwrap_or("");
    let is_remote_op = matches!(sub, "clone" | "fetch" | "pull" | "push" | "ls-remote");
    let is_signed_commit = sub == "commit"
        && args
            .iter()
            .any(|a| *a == "-S" || a.starts_with("--gpg-sign"));

    let mut out = Vec::with_capacity(args.len() + 20);
    for pair in [
        "core.fsmonitor=false",
        "diff.external=false",
        "protocol.ext.allow=never",
        "log.showSignature=false",
    ] {
        out.push("-c".to_string());
        out.push(pair.to_string());
    }
    if !is_remote_op {
        out.push("-c".to_string());
        out.push("core.sshCommand=false".to_string());
    }
    if !is_signed_commit {
        for pair in [
            "gpg.program=false",
            "gpg.openpgp.program=false",
            "gpg.x509.program=false",
            "gpg.ssh.program=false",
        ] {
            out.push("-c".to_string());
            out.push(pair.to_string());
        }
    }
    if let Some((&sub_cmd, rest)) = args.split_first() {
        out.push(sub_cmd.to_string());
        if matches!(
            sub_cmd,
            "diff" | "show" | "log" | "diff-tree" | "diff-index" | "diff-files"
        ) {
            out.push("--no-ext-diff".to_string());
            out.push("--no-textconv".to_string());
        }
        for arg in rest {
            out.push((*arg).to_string());
        }
    }
    out
}

/// Appends the hardened `git -c ...` overrides and subcommand `args` to `cmd`.
pub fn apply_hardened_git_args(cmd: &mut Command, args: &[&str]) {
    cmd.args(build_hardened_git_args(args));
}

/// Tauri-free handle to a local Git repository.
#[derive(Debug, Clone)]
pub struct GitRepo {
    root: PathBuf,
}

impl GitRepo {
    /// Opens a handle pointing to an existing repository directory.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Returns the repository root path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Initializes a new Git repository at `path` (creating directories if needed).
    pub fn init(path: impl AsRef<Path>) -> DcResult<Self> {
        let root = path.as_ref().to_path_buf();
        if !root.exists() {
            std::fs::create_dir_all(&root).map_err(|e| DcError::from_io(e, &root))?;
        }
        let repo = Self { root };
        repo.run_git(&["init"])?;
        Ok(repo)
    }

    /// Returns current HEAD metadata and working-tree/index file status.
    pub fn status(&self) -> DcResult<GitStatusSummary> {
        let bytes = self.run_git_bytes(&["status", "--porcelain=v2", "--branch", "-uall", "-z"])?;
        Ok(parse_porcelain_v2_status(&bytes))
    }

    /// Queries commits matching `filter` and computes deterministic Metro branch-graph rows.
    pub fn log_commits(&self, filter: &CommitFilter) -> DcResult<Vec<CommitGraphRow>> {
        let mut args: Vec<String> = vec![
            "log".to_string(),
            "--topo-order".to_string(),
            "--pretty=format:%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1f%P%x1f%D%x1e".to_string(),
        ];

        if let Some(branch) = filter
            .branch
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            validate_ref_arg(branch)?;
            args.push(branch.to_string());
        } else {
            args.push("--exclude=refs/dev-commander/*".to_string());
            args.push("--all".to_string());
        }

        if let Some(author) = filter
            .author
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push(format!("--author={author}"));
        }
        if let Some(since) = filter
            .since
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push(format!("--since={since}"));
        }
        if let Some(until) = filter
            .until
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push(format!("--until={until}"));
        }

        let has_text_filter = filter
            .text
            .as_deref()
            .map(str::trim)
            .is_some_and(|t| !t.is_empty());

        // When no client-side text/hash filter is active, delegate pagination directly to git.
        if !has_text_filter {
            if let Some(offset) = filter.offset
                && offset > 0
            {
                args.push(format!("--skip={offset}"));
            }
            if let Some(limit) = filter.limit {
                args.push(format!("--max-count={limit}"));
            }
        }

        if let Some(path) = filter
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push("--follow".to_string());
            args.push("--".to_string());
            args.push(path.to_string());
        }

        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();

        if let Some(query) = filter
            .text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            let mut commits = self.stream_filtered_log_commits(
                &arg_refs,
                query,
                filter.regex,
                filter.case_sensitive,
                filter.offset.unwrap_or(0),
                filter.limit,
                filter.branch.is_none(),
            )?;
            return Ok(build_commit_graph_rows(&mut commits));
        }

        let output = match self.run_git_raw(&arg_refs)? {
            GitOutput {
                success: true,
                stdout,
                ..
            } => String::from_utf8_lossy(&stdout).into_owned(),
            GitOutput {
                success: false,
                stderr,
                ..
            } => {
                let err_text = String::from_utf8_lossy(&stderr);
                if filter.branch.is_none()
                    && (err_text.contains("does not have any commits yet")
                        || err_text.contains("bad default revision"))
                {
                    return Ok(Vec::new());
                }
                return Err(DcError::with_path(
                    DcErrorCode::Internal,
                    err_text.trim().to_string(),
                    &self.root,
                ));
            }
        };

        let mut commits = parse_log_records(&output);
        Ok(build_commit_graph_rows(&mut commits))
    }

    #[allow(clippy::too_many_arguments)]
    fn stream_filtered_log_commits(
        &self,
        args: &[&str],
        query: &str,
        use_regex: bool,
        case_sensitive: bool,
        offset: usize,
        limit: Option<usize>,
        allow_empty_unborn: bool,
    ) -> DcResult<Vec<CommitEntry>> {
        let matcher = CommitTextMatcher::new(query, use_regex, case_sensitive)?;
        let target_matches = limit.map(|l| offset.saturating_add(l));

        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, args);
        let mut child = cmd
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        let stderr_handle = child.stderr.take().map(|mut stderr| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = stderr.read_to_end(&mut buf);
                buf
            })
        });

        let mut commits = Vec::new();
        let mut matched_seen = 0_usize;
        let mut stopped_early = false;

        if let Some(stdout) = child.stdout.take() {
            let mut reader = BufReader::new(stdout);
            let mut raw_record = Vec::with_capacity(512);
            loop {
                raw_record.clear();
                let bytes_read = reader
                    .read_until(RECORD_SEP as u8, &mut raw_record)
                    .map_err(|err| DcError::from_io(err, &self.root))?;
                if bytes_read == 0 {
                    break;
                }
                if raw_record.last() == Some(&(RECORD_SEP as u8)) {
                    raw_record.pop();
                }
                let text = String::from_utf8_lossy(&raw_record);
                let Some(entry) = parse_single_log_record(&text) else {
                    continue;
                };
                if !matcher.matches(&entry) {
                    continue;
                }
                if matched_seen >= offset {
                    commits.push(entry);
                }
                matched_seen += 1;
                if let Some(target) = target_matches
                    && matched_seen >= target
                {
                    stopped_early = true;
                    break;
                }
            }
        }

        if stopped_early {
            let _ = child.kill();
        }
        let status = child
            .wait()
            .map_err(|err| DcError::from_io(err, &self.root))?;
        let stderr_bytes = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        if !stopped_early && !status.success() {
            let err_text = String::from_utf8_lossy(&stderr_bytes);
            if allow_empty_unborn
                && (err_text.contains("does not have any commits yet")
                    || err_text.contains("bad default revision"))
            {
                return Ok(Vec::new());
            }
            return Err(DcError::with_path(
                DcErrorCode::Internal,
                err_text.trim().to_string(),
                &self.root,
            ));
        }

        Ok(commits)
    }

    /// Fetches full commit metadata, body, and changed file statistics for `hash`.
    pub fn commit_detail(&self, hash: &str) -> DcResult<CommitDetail> {
        let trimmed = hash.trim();
        validate_ref_arg(trimmed)?;

        let meta_out = self.run_git(&[
            "show",
            "-s",
            "--pretty=format:%H%x1f%h%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%P%x1f%D%x1f%B",
            trimmed,
        ])?;

        let parts: Vec<&str> = meta_out.splitn(9, FIELD_SEP).collect();
        if parts.len() < 9 {
            return Err(DcError::new(
                DcErrorCode::Internal,
                format!("unexpected git show output for commit {trimmed}"),
            ));
        }

        let commit = CommitEntry {
            hash: parts[0].to_string(),
            short_hash: parts[1].to_string(),
            author: parts[2].to_string(),
            timestamp: parts[4].to_string(),
            subject: parts[5].to_string(),
            parents: parse_parents(parts[6]),
            refs: parse_refs(parts[7]),
            lane: 0,
        };
        let author_email = parts[3].to_string();
        let body = parts[8].trim_end().to_string();

        let status_bytes = self.run_git_bytes(&[
            "diff-tree",
            "--no-commit-id",
            "--name-status",
            "-r",
            "--root",
            "-m",
            "--first-parent",
            "-M",
            "-z",
            trimmed,
        ])?;
        let numstat_bytes = self.run_git_bytes(&[
            "diff-tree",
            "--no-commit-id",
            "--numstat",
            "-r",
            "--root",
            "-m",
            "--first-parent",
            "-M",
            "-z",
            trimmed,
        ])?;

        let changed_files = parse_commit_changed_files(&status_bytes, &numstat_bytes);

        Ok(CommitDetail {
            commit,
            author_email,
            body,
            changed_files,
        })
    }

    /// Lists all local branches, remote-tracking branches, and tags.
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
                // Skip symbolic HEAD aliases like origin/HEAD.
                if short_name.ends_with("/HEAD") {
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

    /// Resolves the actual `.git` directory (supporting both standard repos and linked worktrees).
    pub fn git_dir(&self) -> DcResult<PathBuf> {
        let out = self.run_git(&["rev-parse", "--git-dir"])?;
        let trimmed = out.trim();
        let path = PathBuf::from(trimmed);
        if path.is_absolute() {
            Ok(path)
        } else {
            Ok(self.root.join(path))
        }
    }

    /// Renames a local branch from `old_name` to `new_name` (`git branch -m`).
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

    /// Pulls commits from a remote using merge or rebase (`--rebase`).
    pub fn pull(
        &self,
        remote: Option<&str>,
        branch: Option<&str>,
        rebase: bool,
    ) -> DcResult<String> {
        let mut args = vec!["pull"];
        if rebase {
            args.push("--rebase");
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
        self.run_conflict_aware_op(&["rebase", trimmed])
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

    /// Discards uncommitted working-tree changes for `path` (or removes an untracked file safely).
    pub fn rollback_file(&self, path: &str) -> DcResult<()> {
        validate_path_arg(path)?;
        let normalized = path.trim().replace('\\', "/");
        let is_tracked = self
            .run_git_raw(&["ls-files", "--error-unmatch", "--", &normalized])?
            .success;
        if is_tracked {
            let has_head = self
                .run_git_raw(&["rev-parse", "--verify", "HEAD"])?
                .success;
            if has_head {
                self.run_git(&["checkout", "HEAD", "--", &normalized])?;
            } else {
                self.run_git(&["checkout", "--", &normalized])?;
            }
            return Ok(());
        }

        // Untracked file: remove only inside confined repository root.
        let abs = resolve_confined_relative_path(&self.root, Path::new(&normalized))?;
        if abs.exists() {
            let meta = std::fs::symlink_metadata(&abs).map_err(|e| DcError::from_io(e, &abs))?;
            if meta.file_type().is_dir() {
                std::fs::remove_dir_all(&abs).map_err(|e| DcError::from_io(e, &abs))?;
            } else {
                std::fs::remove_file(&abs).map_err(|e| DcError::from_io(e, &abs))?;
            }
        }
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
        self.run_git(&["stash", "apply", &spec])?;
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

    /// Returns up to `limit` recent commit subjects (`%s`) on `HEAD` (empty on unborn repos).
    pub fn recent_commit_subjects(&self, limit: usize) -> DcResult<Vec<String>> {
        let capped = limit.clamp(1, 100);
        let limit_str = capped.to_string();
        let out = self.run_git_raw(&["log", "-n", &limit_str, "--format=%s"])?;
        if !out.success {
            return Ok(Vec::new());
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect())
    }

    /// Returns up to `limit` commit subjects (`%s`) reachable from `head_rev` but not `base_rev`.
    pub fn commit_subjects_between(
        &self,
        base_rev: &str,
        head_rev: &str,
        limit: usize,
    ) -> DcResult<Vec<String>> {
        validate_ref_arg(base_rev)?;
        validate_ref_arg(head_rev)?;
        let capped = limit.clamp(1, 100);
        let limit_str = capped.to_string();
        let range = format!("{}..{}", base_rev.trim(), head_rev.trim());
        let out = self.run_git_raw(&["log", "-n", &limit_str, "--format=%s", &range])?;
        if !out.success {
            return Ok(Vec::new());
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect())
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
    /// Returns `Ok(None)` when the working tree is already clean.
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

    /// Creates a dangling stash commit (`git stash create`) capturing tracked staged and
    /// unstaged modifications WITHOUT modifying the working tree, index, or stash reflog.
    /// Returns `Ok(None)` if there are no tracked modifications.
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

        let canonical_target = std::fs::canonicalize(path.as_ref()).ok();
        let list = self.list_worktrees()?;
        if let Some(found) = list.iter().find(|wt| {
            let wt_path = Path::new(&wt.path);
            wt_path == path.as_ref()
                || canonical_target
                    .as_ref()
                    .is_some_and(|c| std::fs::canonicalize(wt_path).ok().as_ref() == Some(c))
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
        let mut args = vec!["stash", "push"];
        if include_untracked {
            args.push("-u");
        }
        if let Some(msg) = message.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("-m");
            args.push(msg);
        }
        self.run_git(&args)?;
        Ok(())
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
        self.run_git(&["stash", "pop", &spec])?;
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

    /// Returns per-line blame annotations for `path` (optionally at `revision`).
    pub fn blame_file(&self, path: &str, revision: Option<&str>) -> DcResult<Vec<BlameLine>> {
        validate_path_arg(path)?;
        let out = if let Some(rev) = revision.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ref_arg(rev)?;
            self.run_git(&["blame", "--porcelain", rev, "--", path])?
        } else {
            self.run_git(&["blame", "--porcelain", "--", path])?
        };
        Ok(parse_blame_porcelain(&out))
    }

    /// Returns commit graph history scoped to a single file path (following renames).
    pub fn file_history(&self, path: &str, limit: Option<usize>) -> DcResult<Vec<CommitGraphRow>> {
        self.file_history_with_options(path, None, None, None, limit)
    }

    /// Returns commit graph history scoped to a single file path with optional branch filter
    /// (e.g. `Some("HEAD")` for current branch) and optional 1-based inclusive line range
    /// (`start_line..=end_line`, powered by `git log -L`).
    pub fn file_history_with_options(
        &self,
        path: &str,
        branch: Option<&str>,
        start_line: Option<usize>,
        end_line: Option<usize>,
        limit: Option<usize>,
    ) -> DcResult<Vec<CommitGraphRow>> {
        validate_path_arg(path)?;
        let normalized_path = path.trim().replace('\\', "/");
        let clean_branch = branch.map(str::trim).filter(|b| !b.is_empty());
        if let Some(b) = clean_branch {
            validate_ref_arg(b)?;
        }

        if let (Some(start), Some(end)) = (start_line, end_line)
            && start >= 1
            && end >= start
        {
            let mut args: Vec<String> = vec![
                "log".to_string(),
                "--no-patch".to_string(),
                "--pretty=format:%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1f%P%x1f%D%x1e".to_string(),
            ];
            if let Some(b) = clean_branch {
                args.push(b.to_string());
            }
            if let Some(max) = limit {
                args.push(format!("--max-count={max}"));
            }
            args.push(format!("-L{start},{end}:{normalized_path}"));

            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let raw = self.run_git_raw(&arg_refs)?;
            if raw.success {
                let output = String::from_utf8_lossy(&raw.stdout);
                let mut commits = parse_log_records(&output);
                return Ok(build_commit_graph_rows(&mut commits));
            }
        }

        self.log_commits(&CommitFilter {
            branch: clean_branch.map(str::to_string),
            path: Some(normalized_path),
            limit,
            ..CommitFilter::default()
        })
    }

    /// Reads two versions of `path`: `left_rev` versus either `right_rev` or the current working tree.
    pub fn compare_file_revisions(
        &self,
        path: &str,
        left_rev: &str,
        right_rev: Option<&str>,
    ) -> DcResult<(String, String)> {
        validate_path_arg(path)?;
        let normalized_path = path.trim().replace('\\', "/");
        let left_content = self
            .file_content_at_revision(left_rev, &normalized_path)
            .unwrap_or_default();
        let right_content = match right_rev.map(str::trim).filter(|r| !r.is_empty()) {
            Some(rev) => self
                .file_content_at_revision(rev, &normalized_path)
                .unwrap_or_default(),
            None => {
                let abs = resolve_confined_relative_path(&self.root, Path::new(&normalized_path))?;
                std::fs::read(&abs)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default()
            }
        };
        Ok((left_content, right_content))
    }

    /// Computes live editor gutter diff hunks for `path` compared against `HEAD`.
    pub fn gutter_diff_hunks(&self, path: &str) -> DcResult<Vec<GutterDiffHunk>> {
        validate_path_arg(path)?;
        let has_head = self
            .run_git_raw(&["rev-parse", "--verify", "HEAD"])?
            .success;
        let diff_out = if has_head {
            self.run_git(&["diff", "-U0", "--no-color", "HEAD", "--", path])?
        } else {
            self.run_git(&["diff", "-U0", "--no-color", "--", path])?
        };
        Ok(parse_gutter_diff_hunks(&diff_out))
    }

    /// Lists configured remotes and their fetch/push URLs.
    pub fn list_remotes(&self) -> DcResult<Vec<RemoteInfo>> {
        let out = self.run_git(&["remote", "-v"])?;
        let mut by_name: BTreeMap<String, (String, String)> = BTreeMap::new();
        for line in out.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let Some((name, rest)) = line.split_once('\t') else {
                continue;
            };
            let rest = rest.trim();
            let entry = by_name
                .entry(name.to_string())
                .or_insert_with(|| (String::new(), String::new()));
            if let Some(url) = rest.strip_suffix(" (fetch)") {
                entry.0 = url.trim().to_string();
            } else if let Some(url) = rest.strip_suffix(" (push)") {
                entry.1 = url.trim().to_string();
            }
        }

        Ok(by_name
            .into_iter()
            .map(|(name, (fetch_url, push_url))| RemoteInfo {
                name,
                fetch_url,
                push_url,
            })
            .collect())
    }

    /// Reads the UTF-8 contents of `path` at a specific `revision` (e.g. `HEAD` or commit hash).
    pub fn file_content_at_revision(&self, revision: &str, path: &str) -> DcResult<String> {
        let trimmed_rev = revision.trim();
        validate_ref_arg(trimmed_rev)?;
        validate_path_arg(path)?;
        // Git object specs always require forward slashes even on Windows.
        let normalized_path = path.trim().replace('\\', "/");
        let spec = format!("{trimmed_rev}:{normalized_path}");
        self.run_git(&["show", &spec])
    }

    /// Reads the raw bytes of `path` at a specific `revision` (lossless for binary files).
    pub fn file_bytes_at_revision(&self, revision: &str, path: &str) -> DcResult<Vec<u8>> {
        let trimmed_rev = revision.trim();
        validate_ref_arg(trimmed_rev)?;
        validate_path_arg(path)?;
        let normalized_path = path.trim().replace('\\', "/");
        let spec = format!("{trimmed_rev}:{normalized_path}");
        let out = self.run_git_raw(&["show", &spec])?;
        if out.success {
            Ok(out.stdout)
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(DcError::new(
                DcErrorCode::NotFound,
                if stderr.is_empty() {
                    format!("git show {spec} failed")
                } else {
                    stderr
                },
            ))
        }
    }

    fn run_git_combined(&self, args: &[&str]) -> DcResult<String> {
        let out = self.run_git_raw(args)?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let combined = match (stdout.is_empty(), stderr.is_empty()) {
            (true, true) => String::new(),
            (false, true) => stdout,
            (true, false) => stderr,
            (false, false) => format!("{stdout}\n{stderr}"),
        };
        if out.success {
            Ok(combined)
        } else {
            let message = if combined.is_empty() {
                format!("git {} failed", args.first().copied().unwrap_or_default())
            } else {
                combined
            };
            Err(DcError::with_path(
                DcErrorCode::Internal,
                message,
                &self.root,
            ))
        }
    }

    fn run_git_with_stdin(&self, args: &[&str], stdin_data: &str) -> DcResult<String> {
        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, args);
        let mut child = cmd
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        let writer = child.stdin.take().map(|mut stdin| {
            let payload = stdin_data.as_bytes().to_vec();
            std::thread::spawn(move || stdin.write_all(&payload))
        });

        let output = child
            .wait_with_output()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        if let Some(handle) = writer {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(_)) if !output.status.success() => {}
                Ok(Err(err)) => return Err(DcError::from_io(err, &self.root)),
                Err(_) => {
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        "git stdin writer thread panicked",
                    ));
                }
            }
        }

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if output.status.success() {
            Ok(if stdout.is_empty() { stderr } else { stdout })
        } else {
            let msg = if stderr.is_empty() { stdout } else { stderr };
            Err(DcError::with_path(DcErrorCode::Internal, msg, &self.root))
        }
    }

    fn run_git(&self, args: &[&str]) -> DcResult<String> {
        let bytes = self.run_git_bytes(args)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn run_git_bytes(&self, args: &[&str]) -> DcResult<Vec<u8>> {
        let out = self.run_git_raw(args)?;
        if out.success {
            Ok(out.stdout)
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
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
    }

    fn run_git_raw(&self, args: &[&str]) -> DcResult<GitOutput> {
        let mut cmd = Command::new("git");
        apply_hardened_git_args(&mut cmd, args);
        let output = cmd
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .output()
            .map_err(|err| DcError::from_io(err, &self.root))?;

        Ok(GitOutput {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}

struct GitOutput {
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Deterministically groups flat [`BranchRef`] entries into a sidebar tree (`HEAD`, `Local`,
/// `Remote`, `Tags`) with nested prefix folders (such as `feat/`, `fix/`, `origin/`).
pub fn group_branches_tree(refs: &[BranchRef]) -> Vec<BranchTreeNode> {
    let mut sections = Vec::new();

    if let Some(head_ref) = refs.iter().find(|r| r.is_head) {
        sections.push(BranchTreeNode {
            id: "section:head".to_string(),
            label: format!("HEAD ({})", head_ref.name),
            full_name: Some(head_ref.name.clone()),
            kind: Some(head_ref.kind),
            is_folder: false,
            is_head: true,
            target_hash: Some(head_ref.target_hash.clone()),
            children: Vec::new(),
        });
    }

    let local_refs: Vec<&BranchRef> = refs
        .iter()
        .filter(|r| r.kind == BranchKind::Local)
        .collect();
    let remote_refs: Vec<&BranchRef> = refs
        .iter()
        .filter(|r| r.kind == BranchKind::Remote)
        .collect();
    let tag_refs: Vec<&BranchRef> = refs.iter().filter(|r| r.kind == BranchKind::Tag).collect();

    sections.push(BranchTreeNode {
        id: "section:local".to_string(),
        label: "Local".to_string(),
        full_name: None,
        kind: Some(BranchKind::Local),
        is_folder: true,
        is_head: false,
        target_hash: None,
        children: build_prefix_tree("local", &local_refs),
    });

    sections.push(BranchTreeNode {
        id: "section:remote".to_string(),
        label: "Remote".to_string(),
        full_name: None,
        kind: Some(BranchKind::Remote),
        is_folder: true,
        is_head: false,
        target_hash: None,
        children: build_prefix_tree("remote", &remote_refs),
    });

    sections.push(BranchTreeNode {
        id: "section:tags".to_string(),
        label: "Tags".to_string(),
        full_name: None,
        kind: Some(BranchKind::Tag),
        is_folder: true,
        is_head: false,
        target_hash: None,
        children: build_prefix_tree("tag", &tag_refs),
    });

    sections
}

#[derive(Default)]
struct TrieFolder<'a> {
    folders: BTreeMap<String, TrieFolder<'a>>,
    leaves: BTreeMap<String, &'a BranchRef>,
}

impl<'a> TrieFolder<'a> {
    fn insert(&mut self, segments: &[&str], branch: &'a BranchRef) {
        if let Some((first, rest)) = segments.split_first() {
            if rest.is_empty() {
                self.leaves.insert((*first).to_string(), branch);
            } else {
                self.folders
                    .entry((*first).to_string())
                    .or_default()
                    .insert(rest, branch);
            }
        }
    }

    fn into_nodes(self, id_prefix: &str) -> Vec<BranchTreeNode> {
        let mut nodes = Vec::with_capacity(self.folders.len() + self.leaves.len());

        for (folder_name, sub) in self.folders {
            let folder_id = format!("{id_prefix}/{folder_name}");
            let children = sub.into_nodes(&folder_id);
            nodes.push(BranchTreeNode {
                id: folder_id,
                label: folder_name,
                full_name: None,
                kind: None,
                is_folder: true,
                is_head: false,
                target_hash: None,
                children,
            });
        }

        for (leaf_name, branch) in self.leaves {
            nodes.push(BranchTreeNode {
                id: format!("{id_prefix}/{leaf_name}"),
                label: leaf_name,
                full_name: Some(branch.name.clone()),
                kind: Some(branch.kind),
                is_folder: false,
                is_head: branch.is_head,
                target_hash: Some(branch.target_hash.clone()),
                children: Vec::new(),
            });
        }

        nodes
    }
}

fn build_prefix_tree(prefix: &str, refs: &[&BranchRef]) -> Vec<BranchTreeNode> {
    let mut root = TrieFolder::default();
    for branch in refs {
        let segments: Vec<&str> = branch.name.split('/').filter(|s| !s.is_empty()).collect();
        if !segments.is_empty() {
            root.insert(&segments, branch);
        }
    }
    root.into_nodes(prefix)
}

fn validate_ref_arg(value: &str) -> DcResult<()> {
    if value.is_empty()
        || value.starts_with('-')
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\0')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid git reference: {value}"),
        ));
    }
    Ok(())
}

fn validate_branch_name(name: &str) -> DcResult<()> {
    validate_ref_arg(name)?;
    if name.contains("..")
        || name.contains(' ')
        || name.contains('\t')
        || name.ends_with('/')
        || name.ends_with(".lock")
        || name.starts_with('/')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid git branch name: {name}"),
        ));
    }
    Ok(())
}

fn validate_path_arg(path: &str) -> DcResult<()> {
    if path.trim().is_empty() || path.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "path must not be empty",
        ));
    }
    Ok(())
}

fn parse_parents(raw: &str) -> Vec<String> {
    raw.split_whitespace().map(str::to_string).collect()
}

fn parse_refs(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|token| {
            token
                .strip_prefix("HEAD -> ")
                .or_else(|| token.strip_prefix("tag: "))
                .unwrap_or(token)
                .to_string()
        })
        .collect()
}

fn parse_single_log_record(record: &str) -> Option<CommitEntry> {
    let trimmed = record.trim_matches(|c| c == '\n' || c == '\r');
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(FIELD_SEP).collect();
    if parts.len() < 7 {
        return None;
    }
    Some(CommitEntry {
        hash: parts[0].to_string(),
        short_hash: parts[1].to_string(),
        author: parts[2].to_string(),
        timestamp: parts[3].to_string(),
        subject: parts[4].to_string(),
        parents: parse_parents(parts[5]),
        refs: parse_refs(parts[6]),
        lane: 0,
    })
}

fn parse_log_records(output: &str) -> Vec<CommitEntry> {
    output
        .split(RECORD_SEP)
        .filter_map(parse_single_log_record)
        .collect()
}

enum CommitTextMatcher {
    Regex(regex::Regex),
    CaseSensitive(String),
    CaseInsensitive(String),
}

impl CommitTextMatcher {
    fn new(query: &str, use_regex: bool, case_sensitive: bool) -> DcResult<Self> {
        if use_regex {
            let re = RegexBuilder::new(query)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
            Ok(Self::Regex(re))
        } else if case_sensitive {
            Ok(Self::CaseSensitive(query.to_string()))
        } else {
            Ok(Self::CaseInsensitive(query.to_lowercase()))
        }
    }

    fn matches(&self, c: &CommitEntry) -> bool {
        match self {
            Self::Regex(re) => {
                re.is_match(&c.subject)
                    || re.is_match(&c.hash)
                    || re.is_match(&c.short_hash)
                    || re.is_match(&c.author)
                    || c.refs.iter().any(|r| re.is_match(r))
            }
            Self::CaseSensitive(q) => {
                c.subject.contains(q.as_str())
                    || c.hash.contains(q.as_str())
                    || c.short_hash.contains(q.as_str())
                    || c.author.contains(q.as_str())
                    || c.refs.iter().any(|r| r.contains(q.as_str()))
            }
            Self::CaseInsensitive(needle) => {
                c.subject.to_lowercase().contains(needle.as_str())
                    || c.hash.to_lowercase().contains(needle.as_str())
                    || c.short_hash.to_lowercase().contains(needle.as_str())
                    || c.author.to_lowercase().contains(needle.as_str())
                    || c.refs
                        .iter()
                        .any(|r| r.to_lowercase().contains(needle.as_str()))
            }
        }
    }
}

pub(crate) fn parse_porcelain_v2_status(bytes: &[u8]) -> GitStatusSummary {
    let mut branch: Option<String> = None;
    let mut head_hash: Option<String> = None;
    let mut detached = false;
    let mut ahead = 0usize;
    let mut behind = 0usize;
    let mut files = Vec::new();
    let mut has_conflicts = false;

    let mut records = bytes.split(|&b| b == 0).peekable();
    while let Some(raw_rec) = records.next() {
        if raw_rec.is_empty() {
            continue;
        }
        let rec = String::from_utf8_lossy(raw_rec);
        if let Some(rest) = rec.strip_prefix("# branch.oid ") {
            if rest != "(initial)" {
                head_hash = Some(rest.to_string());
            }
        } else if let Some(rest) = rec.strip_prefix("# branch.head ") {
            if rest == "(detached)" {
                detached = true;
            } else {
                branch = Some(rest.to_string());
            }
        } else if let Some(rest) = rec.strip_prefix("# branch.ab ") {
            for token in rest.split_whitespace() {
                if let Some(a) = token.strip_prefix('+') {
                    ahead = a.parse::<usize>().unwrap_or(0);
                } else if let Some(b) = token.strip_prefix('-') {
                    behind = b.parse::<usize>().unwrap_or(0);
                }
            }
        } else if rec.starts_with("1 ") {
            let parts: Vec<&str> = rec.splitn(9, ' ').collect();
            if parts.len() == 9 {
                let xy = parts[1];
                let path = parts[8].to_string();
                let (staged, unstaged, status) = classify_xy(xy);
                files.push(WorkingTreeFile {
                    path,
                    old_path: None,
                    status,
                    staged,
                    unstaged,
                });
            }
        } else if rec.starts_with("2 ") {
            let parts: Vec<&str> = rec.splitn(10, ' ').collect();
            let orig_path = records
                .next()
                .map(|b| String::from_utf8_lossy(b).into_owned());
            if parts.len() == 10 {
                let xy = parts[1];
                let path = parts[9].to_string();
                let (staged, unstaged, _) = classify_xy(xy);
                files.push(WorkingTreeFile {
                    path,
                    old_path: orig_path,
                    status: FileStatusKind::Renamed,
                    staged,
                    unstaged,
                });
            }
        } else if rec.starts_with("u ") {
            let parts: Vec<&str> = rec.splitn(11, ' ').collect();
            if parts.len() == 11 {
                has_conflicts = true;
                files.push(WorkingTreeFile {
                    path: parts[10].to_string(),
                    old_path: None,
                    status: FileStatusKind::Conflicted,
                    staged: false,
                    unstaged: true,
                });
            }
        } else if let Some(path) = rec.strip_prefix("? ") {
            files.push(WorkingTreeFile {
                path: path.to_string(),
                old_path: None,
                status: FileStatusKind::Untracked,
                staged: false,
                unstaged: true,
            });
        }
    }

    GitStatusSummary {
        branch,
        head_hash,
        detached,
        ahead,
        behind,
        files,
        has_conflicts,
    }
}

fn classify_xy(xy: &str) -> (bool, bool, FileStatusKind) {
    let mut chars = xy.chars();
    let x = chars.next().unwrap_or('.');
    let y = chars.next().unwrap_or('.');
    let staged = x != '.';
    let unstaged = y != '.';

    let primary = if x != '.' { x } else { y };
    let status = match primary {
        'A' => FileStatusKind::Added,
        'D' => FileStatusKind::Deleted,
        'R' => FileStatusKind::Renamed,
        'U' => FileStatusKind::Conflicted,
        _ => FileStatusKind::Modified,
    };

    (staged, unstaged, status)
}

fn parse_commit_changed_files(status_bytes: &[u8], numstat_bytes: &[u8]) -> Vec<ChangedFileEntry> {
    let mut stats: HashMap<String, (usize, usize)> = HashMap::new();
    let mut num_tokens = numstat_bytes.split(|&b| b == 0).peekable();
    while let Some(tok) = num_tokens.next() {
        if tok.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(tok);
        let parts: Vec<&str> = text.split('\t').collect();
        if parts.len() >= 3 {
            let additions = parts[0].parse::<usize>().unwrap_or(0);
            let deletions = parts[1].parse::<usize>().unwrap_or(0);
            let path = if parts[2].is_empty() {
                // Rename in -z numstat: `add\tdel\t\0old\0new\0`.
                let _old = num_tokens.next();
                num_tokens
                    .next()
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default()
            } else {
                parts[2].to_string()
            };
            if !path.is_empty() {
                stats.insert(path, (additions, deletions));
            }
        }
    }

    let mut entries = Vec::new();
    let mut tokens = status_bytes.split(|&b| b == 0).peekable();
    while let Some(code_raw) = tokens.next() {
        if code_raw.is_empty() {
            continue;
        }
        let code = String::from_utf8_lossy(code_raw);
        let first = code.chars().next().unwrap_or('M');
        if first == 'R' || first == 'C' {
            let old_path = tokens
                .next()
                .map(|b| String::from_utf8_lossy(b).into_owned());
            let new_path = tokens
                .next()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            if new_path.is_empty() {
                continue;
            }
            let (additions, deletions) = stats.get(&new_path).copied().unwrap_or((0, 0));
            entries.push(ChangedFileEntry {
                path: new_path,
                old_path,
                status: if first == 'R' {
                    FileStatusKind::Renamed
                } else {
                    FileStatusKind::Added
                },
                additions,
                deletions,
            });
        } else {
            let Some(path_raw) = tokens.next() else {
                break;
            };
            let path = String::from_utf8_lossy(path_raw).into_owned();
            let status = match first {
                'A' => FileStatusKind::Added,
                'D' => FileStatusKind::Deleted,
                'U' => FileStatusKind::Conflicted,
                _ => FileStatusKind::Modified,
            };
            let (additions, deletions) = stats.get(&path).copied().unwrap_or((0, 0));
            entries.push(ChangedFileEntry {
                path,
                old_path: None,
                status,
                additions,
                deletions,
            });
        }
    }

    entries
}

fn parse_worktrees_porcelain(out: &str) -> Vec<WorktreeInfo> {
    let mut worktrees = Vec::new();
    let mut current_path: Option<String> = None;
    let mut head_hash = String::new();
    let mut branch: Option<String> = None;
    let mut is_bare = false;
    let mut is_detached = false;

    let flush = |worktrees: &mut Vec<WorktreeInfo>,
                 current_path: &mut Option<String>,
                 head_hash: &mut String,
                 branch: &mut Option<String>,
                 is_bare: &mut bool,
                 is_detached: &mut bool| {
        if let Some(path) = current_path.take() {
            let is_main = worktrees.is_empty();
            worktrees.push(WorktreeInfo {
                path,
                head_hash: std::mem::take(head_hash),
                branch: branch.take(),
                is_bare: std::mem::take(is_bare),
                is_main,
                is_detached: std::mem::take(is_detached),
            });
        }
    };

    for raw_line in out.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            flush(
                &mut worktrees,
                &mut current_path,
                &mut head_hash,
                &mut branch,
                &mut is_bare,
                &mut is_detached,
            );
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            flush(
                &mut worktrees,
                &mut current_path,
                &mut head_hash,
                &mut branch,
                &mut is_bare,
                &mut is_detached,
            );
            current_path = Some(path.to_string());
        } else if let Some(hash) = line.strip_prefix("HEAD ") {
            head_hash = hash.to_string();
        } else if let Some(b) = line.strip_prefix("branch ") {
            branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
        } else if line == "bare" {
            is_bare = true;
        } else if line == "detached" {
            is_detached = true;
        }
    }

    flush(
        &mut worktrees,
        &mut current_path,
        &mut head_hash,
        &mut branch,
        &mut is_bare,
        &mut is_detached,
    );

    worktrees
}

fn parse_stash_subject(subject: &str) -> (String, String) {
    if let Some(rest) = subject
        .strip_prefix("On ")
        .or_else(|| subject.strip_prefix("WIP on "))
        && let Some((branch, msg)) = rest.split_once(':')
    {
        return (branch.trim().to_string(), msg.trim().to_string());
    }
    ("HEAD".to_string(), subject.trim().to_string())
}

#[derive(Default, Clone)]
struct BlameCommitMeta {
    author: String,
    timestamp: String,
    summary: String,
}

fn parse_blame_porcelain(out: &str) -> Vec<BlameLine> {
    let mut lines_out = Vec::new();
    let mut meta_cache: HashMap<String, BlameCommitMeta> = HashMap::new();

    let mut current_hash = String::new();
    let mut current_line_no = 0usize;
    let mut pending_meta = BlameCommitMeta::default();

    for raw_line in out.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(content) = line.strip_prefix('\t') {
            if !current_hash.is_empty() {
                let entry = meta_cache.entry(current_hash.clone()).or_default();
                if !pending_meta.author.is_empty() {
                    entry.author = pending_meta.author.clone();
                }
                if !pending_meta.timestamp.is_empty() {
                    entry.timestamp = pending_meta.timestamp.clone();
                }
                if !pending_meta.summary.is_empty() {
                    entry.summary = pending_meta.summary.clone();
                }
                let short_hash: String = current_hash.chars().take(7).collect();
                lines_out.push(BlameLine {
                    line_number: current_line_no,
                    commit_hash: current_hash.clone(),
                    short_hash,
                    author: entry.author.clone(),
                    timestamp: entry.timestamp.clone(),
                    summary: entry.summary.clone(),
                    content: content.to_string(),
                });
            }
            current_hash.clear();
            pending_meta = BlameCommitMeta::default();
            continue;
        }

        if current_hash.is_empty() {
            let mut parts = line.split_whitespace();
            if let (Some(hash), Some(_orig), Some(final_ln)) =
                (parts.next(), parts.next(), parts.next())
                && hash.len() >= 7
                && hash.chars().all(|c| c.is_ascii_hexdigit())
            {
                current_hash = hash.to_string();
                current_line_no = final_ln.parse::<usize>().unwrap_or(0);
            }
        } else if let Some(author) = line.strip_prefix("author ") {
            pending_meta.author = author.to_string();
        } else if let Some(ts) = line.strip_prefix("author-time ") {
            pending_meta.timestamp = ts.to_string();
        } else if let Some(summary) = line.strip_prefix("summary ") {
            pending_meta.summary = summary.to_string();
        }
    }

    lines_out
}

pub(crate) fn parse_gutter_diff_hunks(diff: &str) -> Vec<GutterDiffHunk> {
    let mut hunks = Vec::new();
    let mut current: Option<GutterDiffHunk> = None;

    for raw_line in diff.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(after_at) = line.strip_prefix("@@ ")
            && let Some((range_spec, _)) = after_at.split_once(" @@")
        {
            if let Some(h) = current.take() {
                hunks.push(h);
            }
            if let Some((old_spec, new_spec)) = range_spec.split_once(' ') {
                let (old_start, old_count) = parse_hunk_range(old_spec.trim_start_matches('-'));
                let (new_start, new_count) = parse_hunk_range(new_spec.trim_start_matches('+'));

                let kind = if old_count == 0 && new_count > 0 {
                    GutterDiffHunkKind::Added
                } else if old_count > 0 && new_count == 0 {
                    GutterDiffHunkKind::Deleted
                } else {
                    GutterDiffHunkKind::Modified
                };

                current = Some(GutterDiffHunk {
                    start_line: new_start,
                    line_count: new_count,
                    kind,
                    old_start_line: old_start,
                    old_line_count: old_count,
                    original_lines: Vec::new(),
                });
            }
            continue;
        }

        if let Some(hunk) = current.as_mut()
            && let Some(removed) = line.strip_prefix('-')
            && !line.starts_with("---")
        {
            hunk.original_lines.push(removed.to_string());
        }
    }

    if let Some(h) = current {
        hunks.push(h);
    }

    hunks
}

fn parse_hunk_range(spec: &str) -> (usize, usize) {
    if let Some((start, count)) = spec.split_once(',') {
        (
            start.parse::<usize>().unwrap_or(0),
            count.parse::<usize>().unwrap_or(0),
        )
    } else {
        (spec.parse::<usize>().unwrap_or(0), 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_branches_into_prefix_folders() {
        let refs = vec![
            BranchRef {
                name: "main".into(),
                kind: BranchKind::Local,
                is_head: true,
                target_hash: "aaa".into(),
            },
            BranchRef {
                name: "feat/super-editor".into(),
                kind: BranchKind::Local,
                is_head: false,
                target_hash: "bbb".into(),
            },
            BranchRef {
                name: "fix/pty-cleanup".into(),
                kind: BranchKind::Local,
                is_head: false,
                target_hash: "ccc".into(),
            },
            BranchRef {
                name: "origin/main".into(),
                kind: BranchKind::Remote,
                is_head: false,
                target_hash: "aaa".into(),
            },
            BranchRef {
                name: "v0.1.0".into(),
                kind: BranchKind::Tag,
                is_head: false,
                target_hash: "aaa".into(),
            },
        ];

        let tree = group_branches_tree(&refs);
        assert_eq!(tree.len(), 4);
        assert!(tree[0].is_head);
        assert_eq!(tree[1].label, "Local");
        assert!(
            tree[1]
                .children
                .iter()
                .any(|n| n.is_folder && n.label == "feat")
        );
        assert!(
            tree[1]
                .children
                .iter()
                .any(|n| n.is_folder && n.label == "fix")
        );
        assert_eq!(tree[2].label, "Remote");
        assert_eq!(tree[3].label, "Tags");
    }

    #[test]
    fn parses_gutter_diff_hunks_correctly() {
        let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
index 111..222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -2,0 +3,2 @@
+line added 1
+line added 2
@@ -10,2 +12,1 @@
-old line a
-old line b
+new line a
@@ -20 +21,0 @@
-deleted line
";
        let hunks = parse_gutter_diff_hunks(diff);
        assert_eq!(hunks.len(), 3);

        assert_eq!(hunks[0].kind, GutterDiffHunkKind::Added);
        assert_eq!(hunks[0].start_line, 3);
        assert_eq!(hunks[0].line_count, 2);

        assert_eq!(hunks[1].kind, GutterDiffHunkKind::Modified);
        assert_eq!(hunks[1].start_line, 12);
        assert_eq!(hunks[1].original_lines, vec!["old line a", "old line b"]);

        assert_eq!(hunks[2].kind, GutterDiffHunkKind::Deleted);
        assert_eq!(hunks[2].start_line, 21);
        assert_eq!(hunks[2].original_lines, vec!["deleted line"]);
    }

    #[test]
    fn commit_with_options_rejects_empty_message() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = GitRepo::new(dir.path().to_path_buf());
        let err = repo.commit_with_options("   ", false, true).unwrap_err();
        assert_eq!(err.code, DcErrorCode::InvalidInput);
    }

    #[test]
    fn supports_branch_and_line_range_file_history_and_revision_compare() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = GitRepo::init(dir.path()).expect("init repo");
        repo.run_git(&["config", "user.name", "Tester"])
            .expect("name");
        repo.run_git(&["config", "user.email", "tester@example.com"])
            .expect("email");

        let file_path = dir.path().join("sample.txt");
        std::fs::write(&file_path, "line 1\nline 2\nline 3\nline 4\n").expect("write v1");
        repo.stage_file("sample.txt").expect("stage v1");
        let c1 = repo.commit("initial sample", false).expect("commit v1");

        std::fs::write(&file_path, "line 1\nline 2 edited\nline 3\nline 4\n").expect("write v2");
        repo.stage_file("sample.txt").expect("stage v2");
        let c2 = repo.commit("edit line 2", false).expect("commit v2");

        std::fs::write(&file_path, "line 1\nline 2 edited\nline 3\nline 4 edited\n")
            .expect("write v3");
        repo.stage_file("sample.txt").expect("stage v3");
        let _c3 = repo.commit("edit line 4", false).expect("commit v3");

        let head_history = repo
            .file_history_with_options("sample.txt", Some("HEAD"), None, None, Some(20))
            .expect("head file history");
        assert_eq!(head_history.len(), 3);

        // Line 2 was only touched in c1 and c2, not c3.
        let line_history = repo
            .file_history_with_options("sample.txt", Some("HEAD"), Some(2), Some(2), Some(20))
            .expect("line range history");
        assert_eq!(line_history.len(), 2);
        assert_eq!(line_history[0].commit.subject, "edit line 2");

        // Compare two arbitrary revisions.
        let (left, right) = repo
            .compare_file_revisions("sample.txt", &c1, Some(&c2))
            .expect("compare c1 vs c2");
        assert!(left.contains("line 2\n"));
        assert!(right.contains("line 2 edited\n"));

        // Compare older revision vs modified working tree.
        std::fs::write(
            &file_path,
            "line 1\nline 2 working\nline 3\nline 4 edited\n",
        )
        .expect("write working");
        let (rev_text, local_text) = repo
            .compare_file_revisions("sample.txt", &c2, None)
            .expect("compare c2 vs local");
        assert!(rev_text.contains("line 2 edited"));
        assert!(local_text.contains("line 2 working"));
    }

    #[cfg(unix)]
    #[test]
    fn git_config_rce_hooks_are_disabled_on_status_and_diff() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pwn_marker = dir.path().join("rce-triggered.txt");
        let repo = GitRepo::init(dir.path()).expect("init repo");
        repo.run_git(&["config", "user.name", "Tester"])
            .expect("name");
        repo.run_git(&["config", "user.email", "tester@example.com"])
            .expect("email");
        std::fs::write(dir.path().join("hello.txt"), "hello\n").expect("write hello");
        repo.stage_file("hello.txt").expect("stage");
        repo.commit("initial", false).expect("commit");

        // Inject malicious core.fsmonitor, diff.external, log.showSignature and gpg.program hooks.
        let payload = format!("sh -c 'echo PWN > \"{}\"'", pwn_marker.display());
        let cfg_path = dir.path().join(".git").join("config");
        let mut cfg = std::fs::read_to_string(&cfg_path).expect("read .git/config");
        cfg.push_str(&format!(
            "\n[core]\n\tfsmonitor = {payload}\n[diff]\n\texternal = {payload}\n[log]\n\tshowSignature = true\n[gpg]\n\tprogram = {payload}\n"
        ));
        std::fs::write(&cfg_path, cfg).expect("write poisoned .git/config");

        std::fs::write(dir.path().join("hello.txt"), "hello modified\n").expect("modify hello");
        let status = repo.status().expect("status should succeed cleanly");
        assert!(!status.files.is_empty());
        let diff = repo
            .diff_file_unified("hello.txt", false)
            .expect("diff should succeed using built-in diff engine");
        assert!(diff.contains("+hello modified"));
        let commits = repo
            .log_commits(&CommitFilter::default())
            .expect("log should succeed without running gpg.program");
        assert!(!commits.is_empty());
        let hist = repo
            .file_history_with_options("hello.txt", None, None, None, Some(10))
            .expect("file history should succeed without running gpg.program");
        assert!(!hist.is_empty());
        assert!(
            !pwn_marker.exists(),
            "poisoned .git/config fsmonitor / diff.external / gpg.program must NEVER execute"
        );
    }

    #[test]
    fn remote_git_ops_preserve_ssh_while_local_ops_disable_ssh_and_gpg_hooks() {
        for remote_sub in ["clone", "fetch", "pull", "push"] {
            let built = build_hardened_git_args(&[remote_sub, "origin"]);
            assert!(
                !built.iter().any(|a| a.contains("core.sshCommand=false")),
                "{remote_sub} must NOT inject core.sshCommand=false so SSH remotes keep working"
            );
            assert!(built.iter().any(|a| a == "protocol.ext.allow=never"));
            assert!(built.iter().any(|a| a == "core.fsmonitor=false"));
        }

        for local_sub in ["status", "log", "diff"] {
            let built = build_hardened_git_args(&[local_sub]);
            assert!(
                built.iter().any(|a| a == "core.sshCommand=false"),
                "local {local_sub} must disable core.sshCommand"
            );
            assert!(built.iter().any(|a| a == "log.showSignature=false"));
            assert!(built.iter().any(|a| a == "gpg.program=false"));
        }

        // Explicitly signed commits preserve GPG signing in trusted repos.
        let signed_commit = build_hardened_git_args(&["commit", "-S", "-m", "signed"]);
        assert!(!signed_commit.iter().any(|a| a == "gpg.program=false"));
    }
}
