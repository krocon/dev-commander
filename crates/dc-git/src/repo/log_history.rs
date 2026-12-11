use super::*;

impl GitRepo {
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
            if self.path_supports_follow(path) {
                args.push("--follow".to_string());
            }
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

    /// `git log --follow` is defined for a single regular file only, so it is skipped for the
    /// repository root and for directories.
    pub(super) fn path_supports_follow(&self, path: &str) -> bool {
        let trimmed = path.trim().trim_end_matches(['/', '\\']);
        !(trimmed.is_empty() || trimmed == "." || self.root.join(trimmed).is_dir())
    }

    /// Returns commit graph history scoped to a file (following renames) or a directory.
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
}
