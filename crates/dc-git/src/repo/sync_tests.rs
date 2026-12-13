//! Prompt 033: push preview, stash options and patch preview, repository facts and web links.

use super::*;
use crate::models::{GitOperationKind, PushPreview};
use crate::pr::PullRequestProvider;

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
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

fn write(root: &Path, rel: &str, content: &str) {
    let target = root.join(rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).expect("mkdir");
    }
    std::fs::write(target, content).expect("write");
}

/// Repository on `main` with one commit. `core.autocrlf` is pinned before the first commit, so
/// a global Git-for-Windows `core.autocrlf=true` cannot change the checked out files.
fn new_repo(dir: &Path) -> GitRepo {
    git_in(dir, &["init", "-q"]);
    for (key, value) in [
        ("user.name", "Tester"),
        ("user.email", "tester@example.com"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git_in(dir, &["config", key, value]);
    }
    git_in(dir, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    GitRepo::new(dir)
}

fn commit(dir: &Path, rel: &str, content: &str, message: &str) {
    write(dir, rel, content);
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", message]);
}

/// Work repository plus an empty bare repository registered as `origin`.
fn repo_with_bare_origin() -> (tempfile::TempDir, std::path::PathBuf, GitRepo) {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let work = tmp.path().join("work");
    let bare = tmp.path().join("origin.git");
    std::fs::create_dir_all(&work).expect("mkdir work");
    std::fs::create_dir_all(&bare).expect("mkdir bare");
    git_in(&bare, &["init", "-q", "--bare"]);
    let repo = new_repo(&work);
    commit(&work, "README.md", "hello\n", "initial");
    git_in(
        &work,
        &["remote", "add", "origin", bare.to_str().expect("utf8 path")],
    );
    (tmp, work, repo)
}

fn subjects(preview: &PushPreview) -> Vec<&str> {
    preview.commits.iter().map(|c| c.subject.as_str()).collect()
}

#[test]
fn push_preview_with_upstream_lists_outgoing_commits_and_nothing_after_the_push() {
    let (_tmp, work, repo) = repo_with_bare_origin();
    git_in(&work, &["push", "-q", "-u", "origin", "main"]);
    commit(&work, "a.txt", "a\n", "feat: outgoing one");

    let preview = repo.push_preview(None, None, 50).expect("preview");
    assert_eq!(preview.branch.as_deref(), Some("main"));
    assert!(!preview.detached);
    assert_eq!(preview.remote.as_deref(), Some("origin"));
    assert_eq!(preview.remote_branch.as_deref(), Some("main"));
    assert!(preview.has_upstream);
    assert!(preview.remote_branch_exists);
    assert_eq!(subjects(&preview), ["feat: outgoing one"]);
    assert!(!preview.truncated);
    assert_eq!(
        repo.outgoing_commits(None, None, 50).expect("outgoing"),
        preview.commits
    );

    // The real push through `GitRepo::push` with a full refspec, then nothing is outgoing.
    repo.push(
        Some("origin"),
        Some("refs/heads/main:refs/heads/main"),
        false,
        false,
    )
    .expect("push");
    let after = repo
        .push_preview(None, None, 50)
        .expect("preview after push");
    assert!(after.commits.is_empty());
    assert!(after.remote_branch_exists);
}

#[test]
fn push_preview_without_upstream_lists_only_what_the_remote_does_not_have() {
    let (_tmp, work, repo) = repo_with_bare_origin();
    git_in(&work, &["push", "-q", "-u", "origin", "main"]);
    git_in(&work, &["checkout", "-q", "-b", "feature/login"]);
    commit(&work, "b.txt", "b\n", "feat: one");
    commit(&work, "c.txt", "c\n", "feat: two");

    let preview = repo.push_preview(None, None, 50).expect("preview");
    assert_eq!(preview.branch.as_deref(), Some("feature/login"));
    assert!(!preview.has_upstream);
    assert_eq!(preview.remote.as_deref(), Some("origin"));
    assert_eq!(preview.remote_branch.as_deref(), Some("feature/login"));
    assert!(!preview.remote_branch_exists);
    // `initial` is on origin/main already and therefore not outgoing.
    assert_eq!(subjects(&preview), ["feat: two", "feat: one"]);

    let limited = repo.push_preview(None, None, 1).expect("limited");
    assert_eq!(subjects(&limited), ["feat: two"]);
    assert!(limited.truncated);

    // A push with `--set-upstream` makes the branch tracked.
    repo.push(
        Some("origin"),
        Some("refs/heads/feature/login:refs/heads/feature/login"),
        true,
        false,
    )
    .expect("push -u");
    let tracked = repo.push_preview(None, None, 50).expect("tracked");
    assert!(tracked.has_upstream);
    assert!(tracked.commits.is_empty());
}

#[test]
fn push_preview_to_an_empty_remote_lists_every_commit() {
    let (_tmp, work, repo) = repo_with_bare_origin();
    commit(&work, "a.txt", "a\n", "second");
    let preview = repo.push_preview(None, None, 50).expect("preview");
    assert_eq!(subjects(&preview), ["second", "initial"]);
    assert!(!preview.has_upstream);
}

#[test]
fn push_preview_reports_detached_unborn_and_remote_less_repositories_honestly() {
    let (_tmp, work, repo) = repo_with_bare_origin();
    git_in(&work, &["checkout", "-q", "--detach"]);
    let detached = repo.push_preview(None, None, 50).expect("detached");
    assert!(detached.detached);
    assert_eq!(detached.branch, None);
    assert_eq!(detached.remote_branch, None);

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let unborn = new_repo(tmp.path());
    let preview = unborn.push_preview(None, None, 50).expect("unborn");
    assert!(!preview.detached);
    assert_eq!(preview.remote, None);
    assert!(preview.commits.is_empty());

    commit(tmp.path(), "a.txt", "a\n", "only");
    let no_remote = unborn.push_preview(None, None, 50).expect("no remote");
    assert_eq!(no_remote.remote, None);
    assert!(no_remote.commits.is_empty());
    assert!(
        repo.push_preview(Some("--upload-pack=evil"), None, 5)
            .is_err()
    );
}

#[test]
fn full_refspec_pushes_the_branch_when_a_tag_has_the_same_name() {
    let (tmp, work, repo) = repo_with_bare_origin();
    git_in(&work, &["checkout", "-q", "-b", "release"]);
    commit(&work, "r.txt", "branch\n", "branch commit");
    git_in(&work, &["tag", "release", "main"]);
    repo.push(
        Some("origin"),
        Some("refs/heads/release:refs/heads/release"),
        true,
        false,
    )
    .expect("push branch next to a tag of the same name");
    let bare = tmp.path().join("origin.git");
    assert_eq!(
        git_in(&bare, &["log", "-1", "--format=%s", "refs/heads/release"]),
        "branch commit"
    );
    assert!(
        git_in(&bare, &["tag", "--list"]).is_empty(),
        "no tag was pushed"
    );
}

#[test]
fn stash_push_with_options_keeps_the_index_and_includes_untracked_files() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    commit(dir, "staged.txt", "base\n", "initial");
    write(dir, "unstaged.txt", "");
    git_in(dir, &["add", "unstaged.txt"]);
    git_in(dir, &["commit", "-q", "-m", "second"]);

    write(dir, "staged.txt", "staged change\n");
    git_in(dir, &["add", "staged.txt"]);
    write(dir, "unstaged.txt", "unstaged change\n");
    repo.stash_push_with_options(Some("keep it"), false, true)
        .expect("stash --keep-index");
    // The staged change stays staged and in the working tree; the unstaged one is stashed.
    assert_eq!(
        std::fs::read_to_string(dir.join("staged.txt")).expect("read"),
        "staged change\n"
    );
    assert_eq!(
        git_in(dir, &["diff", "--cached", "--name-only"]),
        "staged.txt"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("unstaged.txt")).expect("read"),
        ""
    );
    let list = repo.stash_list().expect("list");
    assert_eq!(list.len(), 1);
    assert!(list[0].message.contains("keep it"));

    git_in(dir, &["reset", "-q", "--hard"]);
    write(dir, "new file.txt", "untracked content\n");
    repo.stash_push_with_options(None, true, false)
        .expect("stash -u");
    assert!(!dir.join("new file.txt").exists());
    let patch = repo.stash_show_patch(0).expect("patch");
    assert!(patch.contains("new file.txt"), "{patch}");
    assert!(patch.contains("+untracked content"), "{patch}");
    let older = repo.stash_show_patch(1).expect("older patch");
    assert!(older.contains("+unstaged change"), "{older}");

    // The legacy wrapper still works.
    write(dir, "staged.txt", "again\n");
    repo.stash_push(None, false).expect("legacy stash push");
    assert_eq!(repo.stash_list().expect("list").len(), 3);
}

#[test]
fn stash_show_patch_rejects_unknown_entries_and_caps_large_patches() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    commit(dir, "a.txt", "a\n", "initial");
    let err = repo.stash_show_patch(0).expect_err("no stash yet");
    assert_eq!(err.code, DcErrorCode::NotFound);

    let big = "x".repeat(200) + "\n";
    write(dir, "a.txt", &big.repeat(8 * 1024));
    repo.stash_push(None, false).expect("stash");
    let patch = repo.stash_show_patch(0).expect("patch");
    assert!(patch.len() < MAX_STASH_PATCH_BYTES + 200, "{}", patch.len());
    assert!(patch.contains("[Dev Commander: preview truncated after 1024 KiB"));
}

#[test]
fn stash_pop_with_a_conflict_fails_and_keeps_the_stash_entry() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    commit(dir, "a.txt", "base\n", "initial");
    write(dir, "a.txt", "stashed\n");
    repo.stash_push(None, false).expect("stash");
    commit(dir, "a.txt", "committed\n", "conflicting change");

    assert!(repo.stash_pop(0).is_err());
    assert_eq!(repo.stash_list().expect("list").len(), 1, "stash was kept");
    assert!(repo.status().expect("status").has_conflicts);
}

#[test]
fn context_summary_reports_counts_provider_and_local_changes() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let outside = GitRepo::new(tmp.path());
    let summary = outside.context_summary().expect("not a repo is no error");
    assert!(!summary.is_git_repo);
    assert_eq!(summary.remote_count, 0);

    let dir = tmp.path().join("repo");
    std::fs::create_dir_all(&dir).expect("mkdir");
    let repo = new_repo(&dir);
    let unborn = repo.context_summary().expect("unborn");
    assert!(unborn.is_git_repo);
    assert_eq!(unborn.head_short_hash, None);

    commit(&dir, "a.txt", "a\n", "initial");
    git_in(
        &dir,
        &[
            "remote",
            "add",
            "upstream",
            "git@gitlab.com:org/sub/repo.git",
        ],
    );
    git_in(
        &dir,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/octo/hello.git",
        ],
    );
    write(&dir, "a.txt", "changed\n");
    repo.stash_push(None, false).expect("stash");
    let summary = repo.context_summary().expect("summary");
    assert!(summary.is_git_repo);
    assert_eq!(summary.branch.as_deref(), Some("main"));
    assert!(summary.head_short_hash.is_some());
    assert_eq!(summary.stash_count, 1);
    assert_eq!(summary.remote_count, 2);
    assert_eq!(summary.hosting_provider, Some(PullRequestProvider::GitHub));
    assert!(!summary.has_local_changes);

    write(&dir, "new.txt", "untracked\n");
    assert!(repo.context_summary().expect("summary").has_local_changes);

    // A remote without hosting (a local path) as upstream: the provider of another remote.
    git_in(&dir, &["remote", "add", "local", "/srv/git/repo.git"]);
    git_in(&dir, &["config", "branch.main.remote", "local"]);
    git_in(&dir, &["config", "branch.main.merge", "refs/heads/main"]);
    assert_eq!(
        repo.context_summary().expect("summary").hosting_provider,
        Some(PullRequestProvider::GitHub)
    );

    // The upstream remote of the checked out branch wins over `origin`.
    git_in(&dir, &["config", "branch.main.remote", "upstream"]);
    git_in(&dir, &["config", "branch.main.merge", "refs/heads/main"]);
    assert_eq!(
        repo.context_summary().expect("summary").hosting_provider,
        Some(PullRequestProvider::GitLab)
    );
}

#[test]
fn web_links_resolve_a_project_below_the_toplevel_and_choose_branch_or_commit() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    new_repo(dir);
    commit(dir, "web/a.txt", "1\n2\n3\n", "initial");
    commit(dir, "a.txt", "top level twin\n", "twin at the top level");
    git_in(
        dir,
        &["remote", "add", "origin", "git@github.com:octo/hello.git"],
    );
    let head = git_in(dir, &["rev-parse", "HEAD"]);
    let project = GitRepo::new(dir.join("web"));

    let permalink = project
        .build_remote_web_url(Some("a.txt"), false, Some(2), Some(3), false)
        .expect("link without upstream");
    assert_eq!(
        permalink.url,
        format!("https://github.com/octo/hello/blob/{head}/web/a.txt#L2-L3")
    );
    assert!(permalink.ref_is_commit);
    assert_eq!(permalink.repo_url, "https://github.com/octo/hello");
    assert_eq!(permalink.remote, "origin");
    assert_eq!(permalink.upstream_branch, None);

    git_in(dir, &["config", "branch.main.remote", "origin"]);
    git_in(dir, &["config", "branch.main.merge", "refs/heads/main"]);
    let open = project
        .build_remote_web_url(Some("a.txt"), false, None, None, false)
        .expect("open link");
    assert_eq!(
        open.url,
        "https://github.com/octo/hello/blob/main/web/a.txt"
    );
    assert!(!open.ref_is_commit);
    assert_eq!(open.upstream_branch.as_deref(), Some("main"));
    let copy = project
        .build_remote_web_url(Some("a.txt"), false, Some(1), None, true)
        .expect("copy link");
    assert_eq!(
        copy.url,
        format!("https://github.com/octo/hello/blob/{head}/web/a.txt#L1")
    );
    let root = project
        .build_remote_web_url(None, true, None, None, false)
        .expect("project root");
    assert_eq!(root.url, "https://github.com/octo/hello/tree/main/web");
    let toplevel = GitRepo::new(dir)
        .build_remote_web_url(Some("."), true, None, None, false)
        .expect("repository root");
    assert_eq!(toplevel.url, "https://github.com/octo/hello/tree/main");

    assert!(
        project
            .build_remote_web_url(Some("../a.txt"), false, None, None, true)
            .is_err()
    );
}

#[test]
fn web_links_need_a_hosted_remote_and_a_commit() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    git_in(
        dir,
        &[
            "remote",
            "add",
            "origin",
            "https://gitlab.example.org/team/app.git",
        ],
    );
    let unborn = repo
        .build_remote_web_url(Some("a.txt"), false, None, None, true)
        .expect_err("no commit yet");
    assert_eq!(unborn.code, DcErrorCode::NotFound);

    commit(dir, "dir with space/ü#1.md", "x\n", "initial");
    let link = repo
        .build_remote_web_url(Some("dir with space/ü#1.md"), false, None, None, true)
        .expect("gitlab link");
    assert!(
        link.url
            .starts_with("https://gitlab.example.org/team/app/-/blob/")
            && link.url.ends_with("/dir%20with%20space/%C3%BC%231.md"),
        "{}",
        link.url
    );

    git_in(dir, &["remote", "set-url", "origin", "/srv/git/app.git"]);
    let err = repo
        .build_remote_web_url(None, true, None, None, true)
        .expect_err("no hosted remote");
    assert_eq!(err.code, DcErrorCode::InvalidInput);
}

// ---------------------------------------------------------------------------
// Abnahme Runde 1: explicit pull strategy, honest stash results, index.lock robustness
// ---------------------------------------------------------------------------

/// `work` and a second clone `other` share `origin`; both committed different files, so `work`
/// and `origin/main` diverge.
fn diverged(config: &[(&str, &str)]) -> (tempfile::TempDir, std::path::PathBuf, GitRepo) {
    let (tmp, work, repo) = repo_with_bare_origin();
    git_in(&work, &["push", "-q", "-u", "origin", "main"]);
    let other = tmp.path().join("other");
    let bare = tmp.path().join("origin.git");
    git_in(
        tmp.path(),
        &[
            "clone",
            "-q",
            "-b",
            "main",
            "-c",
            "core.autocrlf=false",
            bare.to_str().expect("utf8"),
            other.to_str().expect("utf8"),
        ],
    );
    for (key, value) in [
        ("user.name", "Other"),
        ("user.email", "other@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git_in(&other, &["config", key, value]);
    }
    commit(&other, "theirs.txt", "theirs\n", "remote work");
    git_in(&other, &["push", "-q", "origin", "HEAD:main"]);
    commit(&work, "ours.txt", "ours\n", "local work");
    for (key, value) in config {
        git_in(&work, &["config", key, value]);
    }
    (tmp, work, repo)
}

fn subjects_of(dir: &Path) -> Vec<String> {
    git_in(dir, &["log", "--format=%s", "-3"])
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn pull_with_merge_reconciles_divergent_branches_whatever_the_user_config_says() {
    for config in [
        &[][..],
        &[("pull.rebase", "true")][..],
        &[("pull.ff", "only")][..],
        &[("pull.rebase", "true"), ("pull.ff", "only")][..],
    ] {
        let (_tmp, work, repo) = diverged(config);
        repo.pull(Some("origin"), Some("main"), false)
            .unwrap_or_else(|e| panic!("merge pull with {config:?}: {e}"));
        // A merge commit with both sides as parents: no rebase, no refusal.
        let parents = git_in(&work, &["log", "-1", "--format=%P"]);
        assert_eq!(parents.split_whitespace().count(), 2, "{config:?}");
        assert!(work.join("theirs.txt").exists() && work.join("ours.txt").exists());
    }
}

#[test]
fn pull_with_rebase_rebases_divergent_branches_whatever_the_user_config_says() {
    for config in [
        &[][..],
        &[("pull.rebase", "false")][..],
        &[("pull.ff", "only")][..],
    ] {
        let (_tmp, work, repo) = diverged(config);
        repo.pull(Some("origin"), Some("main"), true)
            .unwrap_or_else(|e| panic!("rebase pull with {config:?}: {e}"));
        let parents = git_in(&work, &["log", "-1", "--format=%P"]);
        assert_eq!(parents.split_whitespace().count(), 1, "{config:?}");
        assert_eq!(
            subjects_of(&work)[..2],
            ["local work", "remote work"],
            "{config:?}"
        );
    }
}

#[test]
fn pull_with_merge_reports_a_conflict_and_leaves_the_conflict_in_the_working_tree() {
    let (tmp, work, repo) = repo_with_bare_origin();
    git_in(&work, &["push", "-q", "-u", "origin", "main"]);
    let other = tmp.path().join("other");
    git_in(
        tmp.path(),
        &[
            "clone",
            "-q",
            "-b",
            "main",
            "-c",
            "core.autocrlf=false",
            tmp.path().join("origin.git").to_str().expect("utf8"),
            other.to_str().expect("utf8"),
        ],
    );
    git_in(&other, &["config", "user.name", "Other"]);
    git_in(&other, &["config", "user.email", "other@example.com"]);
    git_in(&other, &["config", "commit.gpgsign", "false"]);
    commit(&other, "README.md", "theirs\n", "remote edit");
    git_in(&other, &["push", "-q", "origin", "HEAD:main"]);
    commit(&work, "README.md", "ours\n", "local edit");

    let err = repo
        .pull(Some("origin"), Some("main"), false)
        .expect_err("conflicting merge");
    assert!(err.message.contains("CONFLICT"), "{}", err.message);
    assert!(repo.status().expect("status").has_conflicts);
}

#[test]
fn stash_push_without_changes_or_commits_is_reported_instead_of_succeeding() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    write(dir, "a.txt", "a\n");
    let unborn = repo
        .stash_push_with_options(None, true, false)
        .expect_err("no initial commit");
    assert_eq!(
        unborn.message_key.as_deref(),
        Some("git.stash.noInitialCommit")
    );

    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", "initial"]);
    let nothing = repo
        .stash_push_with_options(Some("x"), false, false)
        .expect_err("nothing to stash");
    assert_eq!(nothing.code, DcErrorCode::InvalidInput);
    assert_eq!(
        nothing.message_key.as_deref(),
        Some("git.stash.nothingToStash")
    );
    assert!(repo.stash_list().expect("list").is_empty());

    // With an existing entry the comparison still sees that nothing new was stashed.
    write(dir, "a.txt", "changed\n");
    repo.stash_push(None, false).expect("stash");
    assert!(repo.stash_push(None, false).is_err());
    assert_eq!(repo.stash_list().expect("list").len(), 1);
}

#[test]
fn push_preview_says_when_there_is_no_commit_to_push() {
    let (_tmp, _work, repo) = repo_with_bare_origin();
    assert!(
        repo.push_preview(None, None, 5)
            .expect("preview")
            .has_commits
    );
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let unborn = new_repo(tmp.path());
    git_in(tmp.path(), &["remote", "add", "origin", "/srv/git/x.git"]);
    let preview = unborn.push_preview(None, None, 5).expect("unborn preview");
    assert!(!preview.has_commits);
    assert_eq!(preview.branch.as_deref(), Some("main"));
}

/// Holds `.git/index.lock` for 4 ms every ~20 ms, like a background `git diff` or `git status`
/// of another tool, until `stop` is set: the lock appears in the MIDDLE of an operation.
fn flap_index_lock(
    dir: &Path,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    let lock = dir.join(".git").join("index.lock");
    std::thread::spawn(move || {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            if std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock)
                .is_ok()
            {
                std::thread::sleep(std::time::Duration::from_millis(4));
                let _ = std::fs::remove_file(&lock);
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    })
}

#[test]
fn stash_push_disturbed_mid_operation_never_creates_a_second_entry() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    for i in 0..30 {
        commit(dir, &format!("f{i}.txt"), "base\n", &format!("c{i}"));
    }
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flapper = flap_index_lock(dir, stop.clone());
    let mut failures = 0;
    for round in 0..25 {
        for i in 0..30 {
            write(dir, &format!("f{i}.txt"), &format!("round {round}\n"));
        }
        let before = repo.stash_list().expect("list").len();
        let result = repo.stash_push(Some(&format!("round {round}")), false);
        let after = repo.stash_list().expect("list").len();
        assert!(
            after <= before + 1,
            "round {round}: {before} -> {after} entries"
        );
        if let Err(err) = result {
            failures += 1;
            if after == before + 1 {
                assert!(
                    err.message.contains("saved as stash@{0}"),
                    "{}",
                    err.message
                );
            }
        }
        // Clean up for the next round whatever happened.
        let _ = std::fs::remove_file(dir.join(".git/index.lock"));
        let _ = Command::new("git")
            .args(["checkout", "-q", "--", "."])
            .current_dir(dir)
            .status();
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    flapper.join().expect("join");
    eprintln!("stash push under a flapping index.lock: {failures} of 25 rounds failed");
    // Every entry is unique: no stash message appears twice.
    let messages: Vec<String> = repo
        .stash_list()
        .expect("list")
        .into_iter()
        .map(|e| e.message)
        .collect();
    let unique: std::collections::BTreeSet<&String> = messages.iter().collect();
    assert_eq!(
        unique.len(),
        messages.len(),
        "duplicates in {messages:?} ({failures} failures)"
    );
}

#[test]
fn a_rebase_stopped_mid_way_is_reported_and_can_be_aborted() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    commit(dir, "base.txt", "base\n", "base");
    git_in(dir, &["checkout", "-q", "-b", "upstream"]);
    commit(dir, "up.txt", "up\n", "upstream work");
    git_in(dir, &["checkout", "-q", "main"]);
    for i in 0..40 {
        commit(dir, &format!("m{i}.txt"), "m\n", &format!("main {i}"));
    }
    let head = git_in(dir, &["rev-parse", "HEAD"]);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flapper = flap_index_lock(dir, stop.clone());
    let result = repo.rebase("refs/heads/upstream");
    eprintln!("rebase under a flapping index.lock: {result:?}");
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    flapper.join().expect("join");
    let _ = std::fs::remove_file(dir.join(".git/index.lock"));
    match result {
        Ok(r) if r.merged => assert_eq!(repo.operation_in_progress().expect("state"), None),
        other => {
            // Stopped part way: Git's own reason, and the state is visible instead of hidden.
            let state = repo.operation_in_progress().expect("state");
            if let Err(err) = &other {
                assert!(
                    !err.message.contains("already a rebase-merge"),
                    "{}",
                    err.message
                );
            }
            if state.is_some() {
                assert_eq!(state, Some(GitOperationKind::Rebase));
                assert_eq!(
                    repo.abort_operation().expect("abort"),
                    Some(GitOperationKind::Rebase)
                );
                assert_eq!(git_in(dir, &["rev-parse", "HEAD"]), head);
            }
        }
    }
    assert_eq!(repo.operation_in_progress().expect("state"), None);
}

#[test]
fn a_merge_or_rebase_stopped_by_a_failing_signature_is_detected_and_aborted() {
    // `commit.gpgsign=true` with the hardened `gpg.program=false`: Git stops without any
    // conflict entry, leaving MERGE_HEAD or rebase-merge behind.
    for rebase in [false, true] {
        let (_tmp, work, repo) = diverged(&[("commit.gpgsign", "true")]);
        let local = git_in(&work, &["rev-parse", "HEAD"]);
        let err = repo
            .pull(Some("origin"), Some("main"), rebase)
            .expect_err("signing fails");
        assert!(!err.message.is_empty());
        let status = repo.status().expect("status");
        assert!(
            !status.has_conflicts,
            "no conflict entries (rebase={rebase})"
        );
        let expected = if rebase {
            GitOperationKind::Rebase
        } else {
            GitOperationKind::Merge
        };
        assert_eq!(repo.operation_in_progress().expect("state"), Some(expected));
        assert_eq!(
            repo.context_summary()
                .expect("summary")
                .operation_in_progress,
            Some(expected)
        );
        assert_eq!(repo.abort_operation().expect("abort"), Some(expected));
        assert_eq!(repo.operation_in_progress().expect("state"), None);
        assert_eq!(
            git_in(&work, &["rev-parse", "HEAD"]),
            local,
            "rebase={rebase}"
        );
    }
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let clean = new_repo(tmp.path());
    commit(tmp.path(), "a.txt", "a\n", "only");
    assert_eq!(clean.abort_operation().expect("nothing to abort"), None);
}

#[test]
fn pull_and_rebase_keep_local_changes_with_autostash() {
    // Unsaved editor buffers are saved before the operation, so the working tree is dirty.
    for rebase in [true, false] {
        let (_tmp, work, repo) = diverged(&[]);
        write(&work, "README.md", "local edit, not committed\n");
        repo.pull(Some("origin"), Some("main"), rebase)
            .unwrap_or_else(|e| panic!("pull rebase={rebase} with a dirty tree: {e}"));
        assert!(work.join("theirs.txt").exists());
        assert_eq!(
            std::fs::read_to_string(work.join("README.md")).expect("read"),
            "local edit, not committed\n"
        );
        assert!(repo.stash_list().expect("list").is_empty());
    }
    let (_tmp, work, repo) = diverged(&[]);
    git_in(&work, &["fetch", "-q", "origin"]);
    write(&work, "README.md", "dirty during rebase\n");
    let result = repo
        .rebase("refs/remotes/origin/main")
        .expect("rebase with a dirty tree");
    assert!(result.merged && !result.has_conflicts, "{}", result.output);
    assert_eq!(
        std::fs::read_to_string(work.join("README.md")).expect("read"),
        "dirty during rebase\n"
    );
}

#[test]
fn a_conflicting_autostash_is_reported_and_the_changes_stay_in_the_stash() {
    let (tmp, work, repo) = diverged(&[]);
    // The remote changes README.md as well.
    let other = tmp.path().join("other");
    commit(&other, "README.md", "remote readme\n", "remote readme");
    git_in(&other, &["push", "-q", "origin", "HEAD:main"]);
    write(&work, "README.md", "local readme\n");
    let err = repo
        .pull(Some("origin"), Some("main"), true)
        .expect_err("autostash conflict");
    assert_eq!(
        err.message_key.as_deref(),
        Some("git.pull.autostashConflict")
    );
    assert_eq!(
        repo.stash_list().expect("list").len(),
        1,
        "changes kept in the stash"
    );
}

/// Outcome of a pull in a fresh diverged fixture: `Ok(parent count of HEAD)` or the error.
fn pull_outcome(
    config: &[(&str, &str)],
    run: impl Fn(&Path, &GitRepo) -> Result<(), String>,
) -> Result<usize, String> {
    let (_tmp, work, repo) = diverged(config);
    run(&work, &repo)?;
    Ok(git_in(&work, &["log", "-1", "--format=%P"])
        .split_whitespace()
        .count())
}

/// Whether the system or global Git config of this machine already sets a pull strategy.
fn effective_pull_config_is_set() -> bool {
    let dir = tempfile::TempDir::new().expect("tmp");
    ["pull.rebase", "pull.ff"].iter().any(|key| {
        Command::new("git")
            .args(["config", "--get", key])
            .current_dir(dir.path())
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    })
}

fn plain_git_pull(dir: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .args(["-c", "commit.gpgsign=false", "pull", "origin", "main"])
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

#[test]
fn pull_without_a_choice_does_what_plain_git_pull_does_for_every_configuration() {
    let configs: [&[(&str, &str)]; 8] = [
        &[("pull.rebase", "true")],
        &[("pull.rebase", "yes")],
        &[("pull.rebase", "1")],
        &[("pull.rebase", "false")],
        &[("pull.rebase", "merges")],
        &[("branch.main.rebase", "true")],
        &[("pull.ff", "only")],
        &[("pull.rebase", "false"), ("pull.ff", "only")],
    ];
    for config in configs {
        let ours = pull_outcome(config, |_, repo| {
            repo.pull_with_user_strategy(Some("origin"), Some("main"))
                .map(|_| ())
                .map_err(|e| e.message)
        });
        let plain = pull_outcome(config, |dir, _| plain_git_pull(dir));
        match (&ours, &plain) {
            (Ok(a), Ok(b)) => assert_eq!(a, b, "{config:?}: parents differ"),
            (Err(a), Err(_)) => assert!(!a.is_empty(), "{config:?}: honest refusal"),
            _ => panic!("{config:?}: ours {ours:?} vs plain git pull {plain:?}"),
        }
    }
    // Rebase configurations rebase, `pull.ff=only` refuses the divergence.
    assert_eq!(
        pull_outcome(&[("pull.rebase", "yes")], |_, r| r
            .pull_with_user_strategy(Some("origin"), Some("main"))
            .map(|_| ())
            .map_err(|e| e.message)),
        Ok(1)
    );
    assert!(
        pull_outcome(&[("pull.ff", "only")], |_, r| r
            .pull_with_user_strategy(Some("origin"), Some("main"))
            .map(|_| ())
            .map_err(|e| e.message))
        .is_err()
    );
    // Nothing configured: Git refuses, the toolbar path merges (Git's default before 2.27).
    // Git for Windows ships `pull.rebase=false` in its system config, so on such a machine the
    // case "nothing configured" does not exist; there both paths follow that setting, which the
    // comparison loop above already checks.
    if effective_pull_config_is_set() {
        let ours = pull_outcome(&[], |_, r| {
            r.pull_with_user_strategy(Some("origin"), Some("main"))
                .map(|_| ())
                .map_err(|e| e.message)
        });
        assert_eq!(ours, pull_outcome(&[], |dir, _| plain_git_pull(dir)));
        return;
    }
    assert!(pull_outcome(&[], |dir, _| plain_git_pull(dir)).is_err());
    assert_eq!(
        pull_outcome(&[], |_, r| r
            .pull_with_user_strategy(Some("origin"), Some("main"))
            .map(|_| ())
            .map_err(|e| e.message)),
        Ok(2)
    );
}

#[test]
fn a_rebase_whose_autostash_conflicts_is_reported_as_such_and_not_as_a_stopped_rebase() {
    let (tmp, work, repo) = diverged(&[]);
    let other = tmp.path().join("other");
    commit(&other, "README.md", "remote readme\n", "remote readme");
    git_in(&other, &["push", "-q", "origin", "HEAD:main"]);
    git_in(&work, &["fetch", "-q", "origin"]);
    write(&work, "README.md", "local readme\n");
    let err = repo
        .rebase("refs/remotes/origin/main")
        .expect_err("autostash conflict");
    assert_eq!(
        err.message_key.as_deref(),
        Some("git.rebase.autostashConflict")
    );
    // The rebase is complete; the local changes wait in the stash.
    assert_eq!(repo.operation_in_progress().expect("state"), None);
    assert_eq!(repo.stash_list().expect("list").len(), 1);
}

#[test]
fn background_status_does_not_write_the_index_while_plain_git_status_would() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path();
    let repo = new_repo(dir);
    commit(dir, "a.txt", "a\n", "initial");
    let index = dir.join(".git/index");
    let make_stat_dirty = || {
        // Same content, newer mtime: the index entry is stat-dirty and Git would refresh it.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        write(dir, "a.txt", "a\n");
    };
    make_stat_dirty();
    let before = std::fs::read(&index).expect("index");
    let status = repo.status().expect("status");
    assert!(status.files.is_empty());
    repo.context_summary().expect("summary");
    assert_eq!(
        std::fs::read(&index).expect("index"),
        before,
        "status left the index alone"
    );
    // Control: a plain `git status` does rewrite the index here, so the check above means something.
    git_in(dir, &["status", "--porcelain"]);
    assert_ne!(
        std::fs::read(&index).expect("index"),
        before,
        "plain status refreshes the index"
    );
}
