//! Real `git clone` tests against local bare repositories and loopback sockets (no network).

use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::clone::{CloneOptions, CloneProgressEvent, CloneProgressPhase};
use crate::clone_run::*;
use crate::repo::GitRepo;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn canon(path: &Path) -> PathBuf {
    dc_core::canonicalize(path).expect("canonicalize")
}

/// Bare repository with `commits` commits; `core.autocrlf` is fixed before the first commit.
fn bare_remote(root: &Path, name: &str, commits: usize) -> PathBuf {
    let work = root.join(format!("{name}-work"));
    std::fs::create_dir_all(&work).expect("work");
    git(&work, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.email", "clone-test@example.com"),
        ("user.name", "Clone Test"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&work, &["config", key, value]);
    }
    for i in 0..commits {
        std::fs::write(work.join(format!("file{i}.txt")), format!("content {i}\n")).expect("write");
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", &format!("commit {i}")]);
    }
    let bare = root.join(format!("{name}.git"));
    git(
        root,
        &[
            "clone",
            "-q",
            "--bare",
            work.to_str().expect("utf8"),
            bare.to_str().expect("utf8"),
        ],
    );
    bare
}

fn file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn options(url: &str, dest: &Path, depth: Option<u32>) -> CloneOptions {
    CloneOptions {
        url: url.to_string(),
        destination: dest.to_string_lossy().into_owned(),
        depth,
        account_id: None,
    }
}

fn run_clone(opts: &CloneOptions) -> (dc_core::DcResult<GitRepo>, Vec<CloneProgressEvent>) {
    let never = AtomicBool::new(false);
    let mut events = Vec::new();
    let result = GitRepo::clone_with_options(opts, &never, |e| events.push(e));
    (result, events)
}

#[test]
fn full_and_shallow_clones_of_a_local_remote() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root, "src repo Ü#&", 3);
    let parent = root.join("clones Ü#&");
    std::fs::create_dir_all(&parent).expect("parent");

    let full_dest = parent.join("full");
    let (result, events) = run_clone(&options(&bare.to_string_lossy(), &full_dest, None));
    let repo = result.expect("full clone");
    assert_eq!(repo.root(), full_dest.as_path());
    assert_eq!(git(&full_dest, &["rev-list", "--count", "HEAD"]), "3");
    assert!(full_dest.join("file2.txt").is_file());
    assert_eq!(
        events.last().map(|e| e.phase),
        Some(CloneProgressPhase::Done)
    );

    let shallow_dest = parent.join("shallow");
    let (result, events) = run_clone(&options(&file_url(&bare), &shallow_dest, Some(1)));
    result.expect("shallow clone");
    assert_eq!(git(&shallow_dest, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(
        git(&shallow_dest, &["rev-parse", "--is-shallow-repository"]),
        "true"
    );
    // `file://` transfers through the pack protocol, so the phases are reported.
    assert!(
        events
            .iter()
            .any(|e| e.phase == CloneProgressPhase::Receiving && e.percent.is_some()),
        "{events:?}"
    );
}

#[test]
fn not_empty_destination_is_refused_before_git_starts_and_empty_one_is_used() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root, "remote", 1);
    let full = root.join("full");
    std::fs::create_dir_all(&full).expect("full");
    std::fs::write(full.join("keep.txt"), "mine").expect("keep");
    let (result, events) = run_clone(&options(&file_url(&bare), &full, None));
    let err = result.expect_err("refused");
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.clone.destinationNotEmpty")
    );
    assert!(events.is_empty(), "git must not start: {events:?}");
    let entries: Vec<_> = std::fs::read_dir(&full).expect("read").collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        std::fs::read_to_string(full.join("keep.txt")).expect("read"),
        "mine"
    );

    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).expect("empty");
    run_clone(&options(&file_url(&bare), &empty, None))
        .0
        .expect("clone into empty folder");
    assert_eq!(git(&empty, &["rev-list", "--count", "HEAD"]), "1");

    // One missing parent level is created.
    let nested = root.join("new-parent").join("repo");
    run_clone(&options(&file_url(&bare), &nested, None))
        .0
        .expect("clone with new parent");
    assert!(nested.join(".git").exists());
}

#[test]
fn a_failed_clone_leaves_nothing_behind_and_is_classified() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let dest = root.join("new-parent").join("missing-remote");
    let missing = root.join("does-not-exist.git");
    let (result, _) = run_clone(&options(&file_url(&missing), &dest, None));
    let err = result.expect_err("fails");
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.clone.repositoryNotFound"),
        "{err:?}"
    );
    assert!(!dest.exists());
    assert!(
        !root.join("new-parent").exists(),
        "created parent must be removed"
    );

    let empty = root.join("was-empty");
    std::fs::create_dir_all(&empty).expect("empty");
    let (result, _) = run_clone(&options(&file_url(&missing), &empty, None));
    assert!(result.is_err());
    assert!(empty.is_dir(), "a folder that existed before stays");
    assert_eq!(std::fs::read_dir(&empty).expect("read").count(), 0);
}

#[test]
fn credentials_never_reach_progress_or_errors_and_the_error_is_only_the_tail() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    // A port nobody listens on: connection refused right away.
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("addr").port()
    };
    for url in [
        format!("http://alice:SECRETpw42@127.0.0.1:{port}/repo.git"),
        format!("http://tokSECRET4242@127.0.0.1:{port}/repo.git"),
    ] {
        let dest = root.join(format!("dest-{}", url.len()));
        let (result, events) = run_clone(&options(&url, &dest, None));
        let err = result.expect_err("connection refused");
        let all = format!("{err:?} {events:?}");
        assert!(!all.contains("SECRET"), "{all}");
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.clone.networkUnreachable"),
            "{err:?}"
        );
        assert!(err.message.lines().count() <= 8);
        assert!(!dest.exists());
    }
}

#[test]
fn depth_and_url_are_validated_before_anything_is_created() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let dest = root.join("x");
    for opts in [
        options("file:///tmp/a.git", &dest, Some(0)),
        options("ext::sh -c touch% /tmp/pwned", &dest, None),
        options("-uecho", &dest, None),
    ] {
        assert!(run_clone(&opts).0.is_err());
        assert!(!dest.exists());
    }
}

/// Accepts connections and never answers, so `git-remote-http` hangs inside the clone.
/// Returns the port, the number of accepted connections and the closed connections.
fn hanging_server() -> (u16, Arc<AtomicUsize>, Arc<Mutex<Vec<bool>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let accepted = Arc::new(AtomicUsize::new(0));
    let accepted_in_thread = Arc::clone(&accepted);
    let closed = Arc::new(Mutex::new(Vec::new()));
    let closed_in_thread = Arc::clone(&closed);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            accepted_in_thread.fetch_add(1, Ordering::SeqCst);
            let closed = Arc::clone(&closed_in_thread);
            std::thread::spawn(move || {
                let mut buf = [0_u8; 1024];
                // Read until the client goes away (EOF/reset): the helper process was stopped.
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                closed.lock().expect("lock").push(true);
            });
        }
    });
    (port, accepted, closed)
}

fn cancel_while_running(dest: &Path) -> (dc_core::DcError, Arc<Mutex<Vec<bool>>>, Duration) {
    cancel_while_running_after(dest, || {})
}

/// Starts a clone that hangs on a loopback socket, runs `meanwhile` while Git runs, cancels.
fn cancel_while_running_after(
    dest: &Path,
    meanwhile: impl FnOnce(),
) -> (dc_core::DcError, Arc<Mutex<Vec<bool>>>, Duration) {
    let (port, accepted, closed) = hanging_server();
    let registry = CloneRegistry::new();
    let registration = registry.register("cancel-test").expect("register");
    let opts = options(&format!("http://127.0.0.1:{port}/slow.git"), dest, None);
    let started = Instant::now();
    let err = std::thread::scope(|scope| {
        let worker =
            scope.spawn(|| GitRepo::clone_with_options(&opts, registration.flag(), |_| {}));
        // Wait until Git's HTTP helper is connected to the server (starting `git` and
        // `git-remote-http` takes well over a fixed delay on Windows runners), then cancel.
        let deadline = Instant::now() + Duration::from_secs(30);
        while (accepted.load(Ordering::SeqCst) == 0 || !dest.exists()) && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            accepted.load(Ordering::SeqCst) > 0,
            "git never connected to the server"
        );
        assert!(!worker.is_finished(), "the clone must still be running");
        meanwhile();
        assert!(registry.cancel("cancel-test"));
        worker.join().expect("join").expect_err("cancelled")
    });
    let elapsed = started.elapsed();
    drop(registration);
    assert!(registry.is_empty(), "registry entry removed after cancel");
    (err, closed, elapsed)
}

#[test]
fn cancelling_a_running_clone_stops_git_and_its_helper_and_cleans_up() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());

    let dest = root.join("created-parent").join("repo");
    let (err, closed, elapsed) = cancel_while_running(&dest);
    assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
    assert_eq!(err.message_key.as_deref(), Some("errors.clone.cancelled"));
    assert!(elapsed < Duration::from_secs(15), "{elapsed:?}");
    assert!(!dest.exists(), "new folder removed");
    assert!(
        !root.join("created-parent").exists(),
        "created parent removed"
    );
    // The connection of `git-remote-http` was closed: the helper was stopped as well.
    let deadline = Instant::now() + Duration::from_secs(5);
    while closed.lock().expect("lock").is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!closed.lock().expect("lock").is_empty());

    let existing = root.join("existing-empty");
    std::fs::create_dir_all(&existing).expect("existing");
    let (err, _, _) = cancel_while_running(&existing);
    assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
    assert!(existing.is_dir(), "a folder that existed before stays");
    assert_eq!(std::fs::read_dir(&existing).expect("read").count(), 0);
}

#[test]
fn registry_ids_cancel_and_cleanup() {
    let registry = CloneRegistry::new();
    assert!(!registry.cancel("unknown"));
    assert!(registry.register("").is_err());
    assert!(registry.register("bad id!").is_err());
    {
        let a = registry.register("a-1").expect("a");
        assert!(registry.register("a-1").is_err(), "duplicate id");
        assert_eq!(registry.len(), 1);
        assert!(registry.cancel("a-1"));
        assert!(a.flag().load(Ordering::SeqCst));
    }
    assert!(registry.is_empty());

    // App exit: every running clone is cancelled and the call waits for the cleanup.
    let registry = Arc::new(CloneRegistry::new());
    let worker_registry = Arc::clone(&registry);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let reg = worker_registry.register("long").expect("register");
        ready_tx.send(()).expect("ready");
        while !reg.flag().load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    ready_rx.recv().expect("ready");
    assert!(registry.cancel_all_and_wait(Duration::from_secs(5)));
    worker.join().expect("join");
    assert!(registry.is_empty());
}

#[test]
fn url_history_is_deduplicated_limited_and_free_of_credentials() {
    let cfg = TempDir::new().expect("cfg");
    assert!(
        load_clone_url_history(cfg.path())
            .expect("empty")
            .is_empty()
    );
    for i in 0..25 {
        record_clone_url(cfg.path(), &format!("https://host/o/r{i}.git")).expect("record");
    }
    record_clone_url(cfg.path(), "https://host/o/r3.git").expect("again");
    let urls =
        record_clone_url(cfg.path(), "https://bob:pw123@host/private.git").expect("with creds");
    assert_eq!(urls.len(), MAX_CLONE_URL_HISTORY);
    assert_eq!(urls[0], "https://host/private.git");
    assert_eq!(urls[1], "https://host/o/r3.git");
    assert_eq!(urls.iter().filter(|u| u.ends_with("/r3.git")).count(), 1);
    assert!(urls.iter().all(|u| !u.contains("pw123")));

    // Credentials written by an older build are dropped when loading.
    std::fs::write(
        cfg.path().join(CLONE_URL_HISTORY_FILE_NAME),
        r#"{"urls":["https://x:tok@h/a.git","ext::sh","https://h/a.git"]}"#,
    )
    .expect("write");
    assert_eq!(
        load_clone_url_history(cfg.path()).expect("load"),
        vec!["https://h/a.git".to_string()]
    );
    clear_clone_url_history(cfg.path()).expect("clear");
    assert!(load_clone_url_history(cfg.path()).expect("load").is_empty());
}

#[test]
fn cloning_an_empty_repository_succeeds_and_says_so() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = root.join("empty.git");
    std::fs::create_dir_all(&bare).expect("bare");
    git(&bare, &["init", "-q", "--bare"]);
    let dest = root.join("empty-clone");
    let (result, events) = run_clone(&options(&file_url(&bare), &dest, None));
    result.expect("an empty repository clones");
    assert!(dest.join(".git").exists());
    let done = events.last().expect("done event");
    assert_eq!(done.phase, CloneProgressPhase::Done);
    assert!(done.message.contains("empty repository"), "{done:?}");
}

#[cfg(unix)]
#[test]
fn cancel_never_follows_a_symlink_swapped_in_for_the_destination() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let victim = root.join("victim");
    std::fs::create_dir_all(&victim).expect("victim");
    std::fs::write(victim.join("precious.txt"), "keep me").expect("precious");
    for pre_existing in [false, true] {
        let dest = root.join(format!("dest-{pre_existing}"));
        if pre_existing {
            std::fs::create_dir_all(&dest).expect("empty dest");
        }
        let moved = root.join(format!("moved-{pre_existing}"));
        let (err, _, _) = cancel_while_running_after(&dest, || {
            std::fs::rename(&dest, &moved).expect("move away");
            std::os::unix::fs::symlink(&victim, &dest).expect("swap in symlink");
        });
        assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
        assert_eq!(
            std::fs::read_to_string(victim.join("precious.txt")).expect("still there"),
            "keep me"
        );
        assert_eq!(std::fs::read_dir(&victim).expect("victim").count(), 1);
        assert!(
            std::fs::symlink_metadata(&dest)
                .expect("link")
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            err.params.get("leftover").map(PathBuf::from),
            Some(dest.clone())
        );
        assert_eq!(
            err.params.get("leftoverReason").map(String::as_str),
            Some("changed")
        );
        assert!(err.message.contains("changed during the clone"));
        std::fs::remove_file(&dest).expect("unlink");
    }
}

#[test]
fn cancel_keeps_files_someone_else_wrote_into_the_destination() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    for pre_existing in [false, true] {
        let dest = root.join(format!("shared-{pre_existing}"));
        if pre_existing {
            std::fs::create_dir_all(&dest).expect("empty dest");
        }
        let (err, _, _) = cancel_while_running_after(&dest, || {
            std::fs::write(dest.join("foreign-note.txt"), "not from git").expect("foreign");
        });
        assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
        assert_eq!(
            std::fs::read_to_string(dest.join("foreign-note.txt")).unwrap_or_else(|io| panic!(
                "kept (pre_existing={pre_existing}, err={err:?}): {io}"
            )),
            "not from git"
        );
        assert!(
            !dest.join(".git").exists(),
            "the clone's own data is removed"
        );
        assert_eq!(
            err.params.get("leftover").map(PathBuf::from),
            Some(dest.clone())
        );
        assert_eq!(
            err.params.get("leftoverReason").map(String::as_str),
            Some("foreign")
        );
    }
}

#[test]
fn cleanup_removes_only_git_data_and_checked_out_entries() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root, "remote", 2);
    let dest = root.join("checked-out");
    run_clone(&options(&file_url(&bare), &dest, None))
        .0
        .expect("clone");
    std::fs::write(dest.join("mine.txt"), "foreign").expect("foreign");
    let identity = match crate::clone_run::probe_path(&dest) {
        crate::clone_run::PathProbe::Dir(id) => id,
        other => panic!("{other:?}"),
    };
    let mut cleanup = crate::clone_run::CloneCleanup {
        destination: dest.clone(),
        created_destination: true,
        identity: Some(identity),
        created_parent: None,
        armed: true,
    };
    let left = cleanup.run().expect("foreign file reported");
    assert_eq!(left.path, dest);
    assert_eq!(left.reason, crate::clone_run::LeftoverReason::Foreign);
    let left: Vec<String> = std::fs::read_dir(&dest)
        .expect("kept")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["mine.txt".to_string()]);
    // Without foreign files a folder this call created disappears completely.
    let clean = root.join("clean");
    run_clone(&options(&file_url(&bare), &clean, None))
        .0
        .expect("clone");
    let crate::clone_run::PathProbe::Dir(id) = crate::clone_run::probe_path(&clean) else {
        panic!("dir");
    };
    let mut cleanup = crate::clone_run::CloneCleanup {
        destination: clean.clone(),
        created_destination: true,
        identity: Some(id),
        created_parent: None,
        armed: true,
    };
    assert!(cleanup.run().is_none());
    assert!(!clean.exists());
}

#[test]
fn two_clones_into_the_same_missing_parent_both_succeed() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root, "remote", 1);
    let url = file_url(&bare);
    for round in 0..5 {
        let parent = root.join(format!("new-group-{round}"));
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| run_clone(&options(&url, &parent.join("a"), None)).0);
            let b = scope.spawn(|| run_clone(&options(&url, &parent.join("b"), None)).0);
            (a.join().expect("a"), b.join().expect("b"))
        });
        a.expect("first clone");
        b.expect("second clone");
        assert!(parent.join("a").join(".git").exists());
        assert!(parent.join("b").join(".git").exists());
    }
}

/// Clones fully, then puts the destination back into the state Git leaves mid-checkout: files
/// on disk, `HEAD` set, no `index` yet (only `index.lock`).
fn mid_checkout_state(root: &Path, bare: &Path, name: &str, pre_existing: bool) -> PathBuf {
    let dest = root.join(name);
    if pre_existing {
        std::fs::create_dir_all(&dest).expect("empty dest");
    }
    run_clone(&options(&file_url(bare), &dest, None))
        .0
        .expect("clone");
    std::fs::remove_file(dest.join(".git").join("index")).expect("drop index");
    std::fs::write(dest.join(".git").join("index.lock"), b"").expect("lock");
    dest
}

fn cleanup_for(dest: &Path, created: bool) -> crate::clone_run::CloneCleanup {
    let crate::clone_run::PathProbe::Dir(id) = crate::clone_run::probe_path(dest) else {
        panic!("dir");
    };
    crate::clone_run::CloneCleanup {
        destination: dest.to_path_buf(),
        created_destination: created,
        identity: Some(id),
        created_parent: None,
        armed: true,
    }
}

#[test]
fn cleanup_mid_checkout_removes_the_checked_out_files_without_an_index() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root, "remote", 3);

    let fresh = mid_checkout_state(&root, &bare, "fresh", false);
    assert!(fresh.join("file2.txt").exists());
    assert!(cleanup_for(&fresh, true).run().is_none());
    assert!(
        !fresh.exists(),
        "a folder this clone created is gone completely"
    );

    let empty_before = mid_checkout_state(&root, &bare, "empty-before", true);
    assert!(cleanup_for(&empty_before, false).run().is_none());
    assert!(empty_before.is_dir(), "a folder that existed stays");
    assert_eq!(std::fs::read_dir(&empty_before).expect("read").count(), 0);

    let shared = mid_checkout_state(&root, &bare, "shared", true);
    std::fs::write(shared.join("foreign.txt"), "not from git").expect("foreign");
    let left = cleanup_for(&shared, false)
        .run()
        .expect("foreign file reported");
    assert_eq!(left.reason, crate::clone_run::LeftoverReason::Foreign);
    let names: Vec<String> = std::fs::read_dir(&shared)
        .expect("read")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["foreign.txt".to_string()]);
}

/// Bare repository with `count` small files in one commit, written with `git fast-import`.
fn bare_remote_with_many_files(root: &Path, count: usize) -> PathBuf {
    let bare = root.join("many.git");
    std::fs::create_dir_all(&bare).expect("bare");
    git(&bare, &["init", "-q", "--bare", "-b", "main"]);
    let mut stream = String::new();
    for i in 0..count {
        let body = format!("file {i}\n");
        stream.push_str(&format!(
            "blob\nmark :{}\ndata {}\n{body}\n",
            i + 1,
            body.len()
        ));
    }
    stream.push_str(
        "commit refs/heads/main\ncommitter E2E <e2e@example.com> 1700000000 +0000\ndata 5\nmany\n",
    );
    for i in 0..count {
        stream.push_str(&format!("M 100644 :{} d{}/f{i}.txt\n", i + 1, i % 50));
    }
    stream.push('\n');
    let mut child = Command::new("git")
        .args(["fast-import", "--quiet"])
        .current_dir(&bare)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("fast-import");
    use std::io::Write as _;
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stream.as_bytes())
        .expect("write");
    assert!(child.wait().expect("wait").success());
    bare
}

#[test]
fn cancelling_in_the_middle_of_the_checkout_leaves_no_half_folder() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote_with_many_files(&root, 20_000);
    let url = file_url(&bare);
    for (pre_existing, foreign) in [(false, false), (true, false), (false, true), (true, true)] {
        let dest = root.join(format!("big-{pre_existing}-{foreign}"));
        if pre_existing {
            std::fs::create_dir_all(&dest).expect("empty dest");
        }
        let registry = CloneRegistry::new();
        let registration = registry.register("mid-checkout").expect("register");
        let opts = options(&url, &dest, None);
        let (result, hit) = std::thread::scope(|scope| {
            let worker =
                scope.spawn(|| GitRepo::clone_with_options(&opts, registration.flag(), |_| {}));
            // Cancel as soon as Git is checking out: `index.lock` exists and files are on disk.
            let mut hit = false;
            let deadline = Instant::now() + Duration::from_secs(60);
            while !worker.is_finished() && Instant::now() < deadline {
                let locked = dest.join(".git").join("index.lock").exists();
                if locked && dest.join("d0").exists() {
                    hit = true;
                    if foreign {
                        // Someone else writes into a folder the repository also has, and next
                        // to it, while Git is still checking out.
                        std::fs::write(dest.join("d0").join("foreign-mine.txt"), "mine")
                            .expect("foreign in repo folder");
                        std::fs::write(dest.join("foreign-notes.txt"), "notes").expect("foreign");
                    }
                    registry.cancel("mid-checkout");
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            (worker.join().expect("join"), hit)
        });
        assert!(hit, "the cancel must land in the middle of the checkout");
        let err = result.expect_err("cancelled");
        assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
        if foreign {
            assert_eq!(
                err.params.get("leftoverReason").map(String::as_str),
                Some("foreign"),
                "{err:?}"
            );
            // Exactly the foreign files remain, nothing of the clone.
            let mut left: Vec<String> = Vec::new();
            for entry in walk(&dest) {
                left.push(
                    entry
                        .strip_prefix(&dest)
                        .expect("rel")
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
            left.sort();
            assert_eq!(left, vec!["d0", "d0/foreign-mine.txt", "foreign-notes.txt"]);
        } else {
            assert!(!err.params.contains_key("leftover"), "{err:?}");
            if pre_existing {
                assert!(dest.is_dir());
                assert_eq!(std::fs::read_dir(&dest).expect("read").count(), 0);
            } else {
                assert!(!dest.exists(), "no half folder");
            }
        }
    }
}

/// Every entry below `dir` (files and folders), without following links.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).expect("read").flatten() {
        let path = entry.path();
        out.push(path.clone());
        if entry.file_type().expect("type").is_dir() {
            out.extend(walk(&path));
        }
    }
    out
}

#[test]
fn foreign_files_in_repository_folders_survive_the_cleanup() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote_with_many_files(&root, 200);
    for (pre_existing, mid_checkout) in [(false, false), (true, false), (false, true), (true, true)]
    {
        let name = format!("shared-{pre_existing}-{mid_checkout}");
        let dest = if mid_checkout {
            mid_checkout_state(&root, &bare, &name, pre_existing)
        } else {
            let dest = root.join(&name);
            if pre_existing {
                std::fs::create_dir_all(&dest).expect("empty dest");
            }
            run_clone(&options(&file_url(&bare), &dest, None))
                .0
                .expect("clone");
            dest
        };
        std::fs::write(dest.join("d9").join("foreign-mine.txt"), "mine").expect("foreign");
        // A foreign file whose name differs from a repository file only in case, where the
        // repository file is not (yet) on disk: never deleted, whatever the file system.
        std::fs::remove_file(dest.join("d1").join("f1.txt")).expect("not checked out yet");
        std::fs::write(dest.join("d1").join("F1.txt"), "case").expect("case twin");
        let left = cleanup_for(&dest, !pre_existing)
            .run()
            .expect("foreign files reported");
        assert_eq!(left.reason, crate::clone_run::LeftoverReason::Foreign);
        assert_eq!(left.path, dest);
        let mut entries: Vec<String> = walk(&dest)
            .iter()
            .map(|p| {
                p.strip_prefix(&dest)
                    .expect("rel")
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            vec!["d1", "d1/F1.txt", "d9", "d9/foreign-mine.txt"],
            "{name}"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("d9").join("foreign-mine.txt")).expect("kept"),
            "mine"
        );
    }
}

#[cfg(unix)]
#[test]
fn cleanup_works_in_place_when_the_parent_is_not_writable() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let parent = root.join("locked-parent");
    std::fs::create_dir_all(&parent).expect("parent");
    let dest = parent.join("repo");
    std::fs::create_dir_all(&dest).expect("empty dest");
    let (err, _, _) = cancel_while_running_after(&dest, || {
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).expect("chmod");
    });
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).expect("restore");
    assert_eq!(err.code, dc_core::DcErrorCode::Cancelled);
    assert!(!err.params.contains_key("leftover"), "{err:?}");
    assert!(dest.is_dir());
    assert_eq!(std::fs::read_dir(&dest).expect("read").count(), 0);
}

#[cfg(unix)]
#[test]
fn a_failure_after_a_swapped_destination_never_claims_it_was_left_untouched() {
    use std::net::{Shutdown, TcpStream};
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let victim = root.join("victim");
    std::fs::create_dir_all(&victim).expect("victim");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let held: Arc<Mutex<Vec<TcpStream>>> = Arc::new(Mutex::new(Vec::new()));
    let held_in_thread = Arc::clone(&held);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            held_in_thread.lock().expect("lock").push(stream);
        }
    });
    let dest = root.join("dest");
    let moved = root.join("moved");
    let opts = options(&format!("http://127.0.0.1:{port}/fail.git"), &dest, None);
    let never = AtomicBool::new(false);
    let err = std::thread::scope(|scope| {
        let worker = scope.spawn(|| GitRepo::clone_with_options(&opts, &never, |_| {}));
        let deadline = Instant::now() + Duration::from_secs(30);
        while held.lock().expect("lock").is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::rename(&dest, &moved).expect("move away");
        std::os::unix::fs::symlink(&victim, &dest).expect("swap in symlink");
        // The server drops the connection: Git fails (and runs its own cleanup by path).
        for stream in held.lock().expect("lock").iter() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        worker.join().expect("join").expect_err("fails")
    });
    assert_ne!(err.code, dc_core::DcErrorCode::Cancelled);
    assert_eq!(
        err.params.get("leftoverReason").map(String::as_str),
        Some("changedAfterGitCleanup"),
        "{err:?}"
    );
    assert!(!err.message.contains("left untouched"), "{}", err.message);
}

#[test]
fn gitlinks_are_removed_only_as_empty_folders() {
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let work = root.join("with-gitlink-work");
    std::fs::create_dir_all(&work).expect("work");
    git(&work, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.email", "clone-test@example.com"),
        ("user.name", "Clone Test"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&work, &["config", k, v]);
    }
    std::fs::write(work.join("a.txt"), "a\n").expect("a");
    git(&work, &["add", "a.txt"]);
    // A submodule entry (gitlink) without checking the submodule out.
    git(
        &work,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,sub",
        ],
    );
    git(&work, &["commit", "-q", "-m", "with gitlink"]);
    let bare = root.join("with-gitlink.git");
    git(
        &root,
        &[
            "clone",
            "-q",
            "--bare",
            work.to_str().expect("utf8"),
            bare.to_str().expect("utf8"),
        ],
    );
    for foreign in [false, true] {
        let dest = root.join(format!("gl-{foreign}"));
        run_clone(&options(&file_url(&bare), &dest, None))
            .0
            .expect("clone");
        assert!(dest.join("sub").is_dir(), "gitlink is an empty folder");
        if foreign {
            std::fs::write(dest.join("sub").join("mine.txt"), "mine").expect("foreign");
        }
        let left = cleanup_for(&dest, true).run();
        if foreign {
            let left = left.expect("reported");
            assert_eq!(left.reason, crate::clone_run::LeftoverReason::Foreign);
            assert!(dest.join("sub").join("mine.txt").is_file());
            assert!(!dest.join("a.txt").exists());
            assert!(!dest.join(".git").exists());
        } else {
            assert!(left.is_none());
            assert!(!dest.exists());
        }
    }
}
