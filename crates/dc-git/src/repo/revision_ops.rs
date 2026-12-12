//! Read-only views of other revisions: the content of one file as stored in a revision and the
//! files below a path that differ between a revision and the working tree.

use super::*;

/// Largest blob [`GitRepo::read_file_at_revision`] returns as text. Larger files are refused
/// instead of being pushed across IPC (the same limit the IDE applies to direct file reads).
pub const MAX_REVISION_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// A NUL byte within this many leading bytes marks a blob as binary.
const BINARY_SNIFF_BYTES: usize = 8 * 1024;

fn is_binary_content(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|b| *b == 0)
}

fn too_large(rel: &str, byte_len: usize, place: &str) -> DcError {
    DcError::new(
        DcErrorCode::InvalidInput,
        format!(
            "{rel} is {byte_len} bytes {place}; files larger than 16 MB are not loaded as text"
        ),
    )
}

/// Text of one side of a comparison; binary content is refused instead of shown as lossy text.
fn text_for_compare(rel: &str, bytes: Vec<u8>) -> DcResult<String> {
    if is_binary_content(&bytes) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{rel} is a binary file and cannot be compared as text"),
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Normalizes the path of one file below the handle's root; the root itself is refused.
fn normalize_file_path(path: &str) -> DcResult<String> {
    let rel = normalize_single_path(path)?;
    if rel == "." {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "path must name a file, not the repository root",
        ));
    }
    Ok(rel)
}

/// Normalizes one path below the repository handle's root. `.` addresses the root itself.
fn normalize_single_path(path: &str) -> DcResult<String> {
    validate_path_arg(path)?;
    path_ops::normalize_pathspecs(&[path.to_string()])?
        .pop()
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidPath, "path must not be empty"))
}

impl GitRepo {
    /// Abbreviated hash of the commit `rev` points to. Annotated tags are peeled to their commit.
    fn resolve_commit_short_hash(&self, rev: &str) -> DcResult<String> {
        let spec = format!("{rev}^{{commit}}");
        let out = self.run_git_raw(&["rev-parse", "--verify", "--quiet", "--short", &spec])?;
        let short = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.success && !short.is_empty() {
            return Ok(short);
        }
        Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!("unknown Git revision: {rev}"),
            &self.root,
        ))
    }

    /// Runs `git cat-file <flag> <object>` and returns its trimmed output, `None` when the
    /// object does not exist.
    fn cat_file_info(&self, flag: &str, object: &str) -> DcResult<Option<String>> {
        let out = self.run_git_raw(&["cat-file", flag, object])?;
        Ok(out
            .success
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
    }

    /// Loads the blob `rev:./rel` (relative to this handle's root). `None` when the path does
    /// not exist in `rev`; a folder or a blob above [`MAX_REVISION_TEXT_BYTES`] is an error.
    ///
    /// `./` makes Git resolve the path against the working directory of this handle. Without it
    /// `<rev>:<path>` is relative to the repository top level, which is a different file
    /// whenever the handle was opened for a folder below the top level.
    fn revision_blob(&self, rev: &str, rel: &str) -> DcResult<Option<Vec<u8>>> {
        let rev_path = format!("./{rel}");
        let object = format!("{rev}:{rev_path}");
        let Some(kind) = self.cat_file_info("-t", &object)? else {
            return Ok(None);
        };
        if kind != "blob" {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                format!("{rel} is not a file in {rev}"),
            ));
        }
        let byte_len = self
            .cat_file_info("-s", &object)?
            .and_then(|size| size.parse::<usize>().ok())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("could not read the size of {rel} in {rev}"),
                )
            })?;
        if byte_len > MAX_REVISION_TEXT_BYTES {
            return Err(too_large(rel, byte_len, &format!("in {rev}")));
        }
        self.file_bytes_at_revision(rev, &rev_path).map(Some)
    }

    /// Reads `path` as it is stored in `revision` (`HEAD`, a branch, a tag or a commit hash)
    /// without touching the working tree or the index.
    ///
    /// - A missing file or an unknown revision yields [`DcErrorCode::NotFound`].
    /// - Binary content (a NUL byte within the first 8 KiB) is reported through `is_binary` with
    ///   empty `content`.
    /// - Blobs above [`MAX_REVISION_TEXT_BYTES`] are refused before they are loaded.
    pub fn read_file_at_revision(
        &self,
        revision: &str,
        path: &str,
    ) -> DcResult<FileAtRevisionResult> {
        let rev = revision.trim();
        validate_ref_arg(rev)?;
        let rel = normalize_file_path(path)?;
        let resolved_short_hash = self.resolve_commit_short_hash(rev)?;
        let Some(bytes) = self.revision_blob(rev, &rel)? else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("{rel} does not exist in {rev}"),
            ));
        };
        let byte_len = bytes.len();
        let is_binary = is_binary_content(&bytes);
        let content = if is_binary {
            String::new()
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        Ok(FileAtRevisionResult {
            path: rel,
            revision: rev.to_string(),
            resolved_short_hash,
            content,
            is_binary,
            byte_len,
        })
    }

    /// Reads both sides of "compare `path` with `rev`": the file as stored in `rev` (left) and
    /// the file in the working tree (right), both relative to this handle's root.
    ///
    /// - A side that does not exist (file missing in `rev`, file deleted locally) is empty.
    /// - An unknown revision yields [`DcErrorCode::NotFound`] instead of an empty side.
    /// - Binary content or a side above [`MAX_REVISION_TEXT_BYTES`] yields
    ///   [`DcErrorCode::InvalidInput`] instead of lossy text.
    pub fn compare_revision_with_local(&self, path: &str, rev: &str) -> DcResult<(String, String)> {
        let rev = rev.trim();
        validate_ref_arg(rev)?;
        let rel = normalize_file_path(path)?;
        self.resolve_commit_short_hash(rev)?;
        let left = match self.revision_blob(rev, &rel)? {
            Some(bytes) => text_for_compare(&rel, bytes)?,
            None => String::new(),
        };

        let local = resolve_confined_relative_path(&self.root, Path::new(&rel))?;
        let right = match std::fs::metadata(&local) {
            Ok(meta) if meta.is_file() => {
                let byte_len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
                if byte_len > MAX_REVISION_TEXT_BYTES {
                    return Err(too_large(&rel, byte_len, "in the working tree"));
                }
                let bytes = std::fs::read(&local).map_err(|e| DcError::from_io(e, &local))?;
                text_for_compare(&rel, bytes)?
            }
            Ok(_) => {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    format!("{rel} is not a file in the working tree"),
                    &local,
                ));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(DcError::from_io(err, &local)),
        };
        Ok((left, right))
    }

    /// Lists the files below `path` that differ between `rev` and the working tree (`None`, an
    /// empty path or `.` address everything below the handle's root).
    ///
    /// Statuses describe the working tree relative to `rev`: `Added` exists only locally,
    /// `Deleted` exists only in `rev`. With `include_untracked` untracked (not ignored) files
    /// are reported as `Untracked`; an untracked file that also exists in `rev` is compared by
    /// content and reported as `Modified` or, when identical, not at all.
    pub fn diff_path_against_rev(
        &self,
        rev: &str,
        path: Option<&str>,
        include_untracked: bool,
    ) -> DcResult<Vec<ChangedFileEntry>> {
        let rev = rev.trim();
        validate_ref_arg(rev)?;
        let spec = match path.filter(|p| !p.trim().is_empty()) {
            Some(p) => normalize_single_path(p)?,
            None => ".".to_string(),
        };
        self.resolve_commit_short_hash(rev)?;

        let status_bytes = self.run_git_literal(&[
            "diff",
            "--name-status",
            "-M",
            "-z",
            "--relative",
            rev,
            "--",
            &spec,
        ])?;
        let numstat_bytes = self.run_git_literal(&[
            "diff",
            "--numstat",
            "-M",
            "-z",
            "--relative",
            rev,
            "--",
            &spec,
        ])?;
        let mut entries = parse_commit_changed_files(&status_bytes, &numstat_bytes);

        if include_untracked {
            let untracked = self.run_git_literal(&[
                "ls-files",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                &spec,
            ])?;
            for raw in untracked.split(|b| *b == 0).filter(|raw| !raw.is_empty()) {
                let file = String::from_utf8_lossy(raw).into_owned();
                self.merge_untracked_entry(rev, file, &mut entries)?;
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    /// Adds one untracked file to `entries`. When `git diff` already listed the path as deleted
    /// (the file exists in `rev` and locally, but is not tracked), the two views are merged.
    fn merge_untracked_entry(
        &self,
        rev: &str,
        file: String,
        entries: &mut Vec<ChangedFileEntry>,
    ) -> DcResult<()> {
        let Some(pos) = entries.iter().position(|entry| entry.path == file) else {
            entries.push(ChangedFileEntry {
                path: file,
                old_path: None,
                status: FileStatusKind::Untracked,
                additions: 0,
                deletions: 0,
            });
            return Ok(());
        };
        let rev_path = format!("./{file}");
        let stored = self.run_git_raw(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}:{rev_path}"),
        ])?;
        let local = self.run_git_literal(&["hash-object", "--", &file])?;
        let same = stored.success
            && String::from_utf8_lossy(&stored.stdout).trim()
                == String::from_utf8_lossy(&local).trim();
        if same {
            entries.remove(pos);
        } else {
            let entry = &mut entries[pos];
            entry.status = FileStatusKind::Modified;
            entry.additions = 0;
            entry.deletions = 0;
        }
        Ok(())
    }
}
