//! Prompt 033: push preview, stash options and patch preview, repository facts and web links.

use super::*;
use crate::models::PushPreview;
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
