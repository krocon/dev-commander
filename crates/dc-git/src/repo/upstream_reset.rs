//! `Update Project > Reset to Remote Branch` (Design 043).

use super::*;
use crate::models::{GitOperationKind, UpstreamResetResult};

fn operation_key(kind: GitOperationKind) -> &'static str {
    match kind {
        GitOperationKind::Merge => "git.operation.merge",
        GitOperationKind::Rebase => "git.operation.rebase",
        GitOperationKind::CherryPick => "git.operation.cherryPick",
        GitOperationKind::Revert => "git.operation.revert",
        GitOperationKind::Bisect => "git.operation.bisect",
    }
}

impl GitRepo {
    fn refuse_reset(&self, message: &str, key: &str) -> DcError {
        DcError::with_path(DcErrorCode::InvalidInput, message, &self.root)
            .with_i18n(key, Default::default())
    }

    /// Makes the checked out branch equal to its remote-tracking branch (`reset --hard`).
    ///
    /// Uncommitted changes, untracked files included, are stashed first; without a stash entry
    /// for them nothing is reset. `expected_head` is the full commit hash the user saw in the
    /// preview: when the branch moved since then, commits nobody confirmed would leave it, so
    /// the reset is refused. Does not fetch.
    pub fn reset_to_upstream(&self, expected_head: &str) -> DcResult<UpstreamResetResult> {
        if let Some(kind) = self.operation_in_progress()? {
            return Err(self.refuse_reset(
                "Git is stopped in another operation; finish or abort it first",
                operation_key(kind),
            ));
        }
        let branch = self.current_branch()?;
        let upstream = match branch.as_deref() {
            Some(name) => self.upstream_of(name)?,
            None => None,
        };
        let (Some(branch), Some(upstream)) = (branch, upstream) else {
            return Err(self.refuse_reset(
                "The checked out branch has no upstream branch",
                "git.update.noUpstream",
            ));
        };
        let label = format!("{}/{}", upstream.remote, upstream.branch);
        let tracking = format!("refs/remotes/{label}");
        if !self.ref_exists(&tracking)? {
            return Err(self.refuse_reset(
                &format!("{label} does not exist (any more)"),
                "git.update.upstreamGone",
            ));
        }
        let previous_head = self.run_git(&["rev-parse", "--verify", "HEAD^{commit}"])?;
        let previous_head = previous_head.trim().to_string();
        if previous_head != expected_head.trim() {
            return Err(self.refuse_reset(
                "The branch changed since the preview; nothing was reset",
                "git.update.headMoved",
            ));
        }
        // Changes inside a submodule cannot be stashed here, and the reset leaves them alone.
        let status = self.run_git(&["status", "--porcelain=v1", "--ignore-submodules=dirty"])?;
        let stashed = status.lines().any(|line| !line.trim().is_empty());
        if stashed {
            let message = format!("Before resetting {branch} to {label}");
            self.stash_push_with_options(Some(&message), true, false)?;
        }
        if let Err(err) = self.run_git_combined(&["reset", "--hard", &tracking]) {
            let hint = if stashed {
                " (your changes are saved as stash@{0})"
            } else {
                ""
            };
            return Err(DcError::with_path(
                err.code,
                format!("{}{hint}", err.message),
                &self.root,
            ));
        }
        Ok(UpstreamResetResult {
            upstream: label,
            previous_head,
            stashed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_in(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("LC_ALL", "C")
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn configure(dir: &Path) {
        for (key, value) in [
            ("user.name", "Tester"),
            ("user.email", "tester@example.com"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git_in(dir, &["config", key, value]);
        }
    }

    fn commit(dir: &Path, rel: &str, content: &str, message: &str) {
        std::fs::write(dir.join(rel), content).expect("write");
        git_in(dir, &["add", "-A"]);
        git_in(dir, &["commit", "-q", "-m", message]);
    }

    fn read(dir: &Path, rel: &str) -> String {
        std::fs::read_to_string(dir.join(rel)).expect("read")
    }

    /// `main` with one local commit; `origin/main` (fetched) with another one that adds
    /// `theirs.txt`.
    fn diverged() -> (tempfile::TempDir, PathBuf, GitRepo) {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let work = tmp.path().join("work");
        let bare = tmp.path().join("origin.git");
        std::fs::create_dir_all(&work).expect("mkdir work");
        std::fs::create_dir_all(&bare).expect("mkdir bare");
        git_in(&bare, &["init", "-q", "--bare"]);
        git_in(&work, &["init", "-q", "-b", "main"]);
        configure(&work);
        commit(&work, "README.md", "base\n", "initial");
        git_in(
            &work,
            &["remote", "add", "origin", bare.to_str().expect("utf8")],
        );
        git_in(&work, &["push", "-q", "-u", "origin", "main"]);
        commit(&work, "theirs.txt", "theirs\n", "remote work");
        git_in(&work, &["push", "-q", "origin", "main"]);
        git_in(&work, &["reset", "-q", "--hard", "HEAD~1"]);
        commit(&work, "ours.txt", "ours\n", "local work");
        let repo = GitRepo::new(&work);
        (tmp, work, repo)
    }

    fn head(dir: &Path) -> String {
        git_in(dir, &["rev-parse", "HEAD"])
    }

    #[test]
    fn a_dirty_diverged_branch_equals_the_remote_and_the_changes_are_in_the_stash() {
        let (_tmp, work, repo) = diverged();
        let before = head(&work);
        std::fs::write(work.join("README.md"), "edited\n").expect("write");
        std::fs::write(work.join("new.txt"), "untracked\n").expect("write");

        let result = repo.reset_to_upstream(&before).expect("reset");
        assert_eq!(result.upstream, "origin/main");
        assert_eq!(result.previous_head, before);
        assert!(result.stashed);
        assert_eq!(head(&work), git_in(&work, &["rev-parse", "origin/main"]));
        assert_eq!(git_in(&work, &["status", "--porcelain"]), "");
        assert_eq!(git_in(&work, &["symbolic-ref", "--short", "HEAD"]), "main");
        assert!(work.join("theirs.txt").exists());
        assert!(!work.join("ours.txt").exists());

        let stashes = repo.stash_list().expect("list");
        assert_eq!(stashes.len(), 1);
        assert!(
            stashes[0].message.contains("origin/main"),
            "{}",
            stashes[0].message
        );
        repo.stash_pop(0).expect("pop");
        assert_eq!(read(&work, "README.md"), "edited\n");
        assert_eq!(read(&work, "new.txt"), "untracked\n");
    }

    #[test]
    fn a_clean_branch_is_reset_without_a_stash_entry() {
        let (_tmp, work, repo) = diverged();
        let result = repo.reset_to_upstream(&head(&work)).expect("reset");
        assert!(!result.stashed);
        assert!(repo.stash_list().expect("list").is_empty());
        assert_eq!(head(&work), git_in(&work, &["rev-parse", "origin/main"]));
    }

    #[test]
    fn an_untracked_file_in_the_way_of_a_remote_file_is_kept_in_the_stash() {
        let (_tmp, work, repo) = diverged();
        std::fs::write(work.join("theirs.txt"), "my own text\n").expect("write");
        let result = repo.reset_to_upstream(&head(&work)).expect("reset");
        assert!(result.stashed);
        assert_eq!(read(&work, "theirs.txt"), "theirs\n");
        assert_eq!(
            git_in(&work, &["show", "stash@{0}^3:theirs.txt"]),
            "my own text"
        );
    }

    #[test]
    fn a_commit_made_after_the_preview_stops_the_reset() {
        let (_tmp, work, repo) = diverged();
        let previewed = head(&work);
        commit(&work, "late.txt", "late\n", "made in a terminal");
        std::fs::write(work.join("README.md"), "edited\n").expect("write");
        let now = head(&work);

        let err = repo.reset_to_upstream(&previewed).expect_err("must refuse");
        assert_eq!(err.message_key.as_deref(), Some("git.update.headMoved"));
        assert_eq!(head(&work), now);
        assert_eq!(read(&work, "README.md"), "edited\n");
        assert!(repo.stash_list().expect("list").is_empty());
    }

    #[test]
    fn no_upstream_a_deleted_remote_branch_and_a_detached_head_are_refused() {
        let (_tmp, work, repo) = diverged();
        let tip = head(&work);
        std::fs::write(work.join("README.md"), "edited\n").expect("write");

        git_in(&work, &["update-ref", "-d", "refs/remotes/origin/main"]);
        let gone = repo.reset_to_upstream(&tip).expect_err("remote ref gone");
        assert_eq!(gone.message_key.as_deref(), Some("git.update.upstreamGone"));

        git_in(&work, &["branch", "--unset-upstream"]);
        let none = repo.reset_to_upstream(&tip).expect_err("no upstream");
        assert_eq!(none.message_key.as_deref(), Some("git.update.noUpstream"));

        git_in(&work, &["checkout", "-q", "--detach"]);
        let detached = repo.reset_to_upstream(&tip).expect_err("detached");
        assert_eq!(
            detached.message_key.as_deref(),
            Some("git.update.noUpstream")
        );
        assert_eq!(head(&work), tip);
        assert_eq!(read(&work, "README.md"), "edited\n");
        assert!(repo.stash_list().expect("list").is_empty());
    }

    #[test]
    fn a_stopped_merge_is_not_thrown_away() {
        let (_tmp, work, repo) = diverged();
        git_in(&work, &["merge", "--no-ff", "--no-commit", "origin/main"]);
        let err = repo
            .reset_to_upstream(&head(&work))
            .expect_err("merge in progress");
        assert_eq!(err.message_key.as_deref(), Some("git.operation.merge"));
        assert!(work.join(".git/MERGE_HEAD").exists());
    }
}
