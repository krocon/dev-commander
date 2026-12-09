use super::*;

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
pub(super) struct TrieFolder<'a> {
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

pub(super) fn build_prefix_tree(prefix: &str, refs: &[&BranchRef]) -> Vec<BranchTreeNode> {
    let mut root = TrieFolder::default();
    for branch in refs {
        let segments: Vec<&str> = branch.name.split('/').filter(|s| !s.is_empty()).collect();
        if !segments.is_empty() {
            root.insert(&segments, branch);
        }
    }
    root.into_nodes(prefix)
}

pub(super) fn validate_ref_arg(value: &str) -> DcResult<()> {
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

pub(super) fn validate_branch_name(name: &str) -> DcResult<()> {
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

pub(super) fn validate_path_arg(path: &str) -> DcResult<()> {
    if path.trim().is_empty() || path.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "path must not be empty",
        ));
    }
    Ok(())
}

pub(super) fn parse_parents(raw: &str) -> Vec<String> {
    raw.split_whitespace().map(str::to_string).collect()
}

pub(super) fn parse_refs(raw: &str) -> Vec<String> {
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

pub(super) fn parse_single_log_record(record: &str) -> Option<CommitEntry> {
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

pub(super) fn parse_log_records(output: &str) -> Vec<CommitEntry> {
    output
        .split(RECORD_SEP)
        .filter_map(parse_single_log_record)
        .collect()
}

pub(super) enum CommitTextMatcher {
    Regex(regex::Regex),
    CaseSensitive(String),
    CaseInsensitive(String),
}

impl CommitTextMatcher {
    pub(super) fn new(query: &str, use_regex: bool, case_sensitive: bool) -> DcResult<Self> {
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

    pub(super) fn matches(&self, c: &CommitEntry) -> bool {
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

pub(super) fn classify_xy(xy: &str) -> (bool, bool, FileStatusKind) {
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

pub(super) fn parse_commit_changed_files(
    status_bytes: &[u8],
    numstat_bytes: &[u8],
) -> Vec<ChangedFileEntry> {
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

pub(super) fn parse_worktrees_porcelain(out: &str) -> Vec<WorktreeInfo> {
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

pub(super) fn parse_stash_subject(subject: &str) -> (String, String) {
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
pub(super) struct BlameCommitMeta {
    author: String,
    timestamp: String,
    summary: String,
}

pub(super) fn parse_blame_porcelain(out: &str) -> Vec<BlameLine> {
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

pub(super) fn parse_hunk_range(spec: &str) -> (usize, usize) {
    if let Some((start, count)) = spec.split_once(',') {
        (
            start.parse::<usize>().unwrap_or(0),
            count.parse::<usize>().unwrap_or(0),
        )
    } else {
        (spec.parse::<usize>().unwrap_or(0), 1)
    }
}
