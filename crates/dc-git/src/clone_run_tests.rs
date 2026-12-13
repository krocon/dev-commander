//! Real `git clone` tests against local bare repositories and loopback sockets (no network).

use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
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
fn hanging_server() -> (u16, Arc<Mutex<Vec<bool>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let closed = Arc::new(Mutex::new(Vec::new()));
    let closed_in_thread = Arc::clone(&closed);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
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
    (port, closed)
}

fn cancel_while_running(dest: &Path) -> (dc_core::DcError, Arc<Mutex<Vec<bool>>>, Duration) {
    let (port, closed) = hanging_server();
    let registry = CloneRegistry::new();
    let registration = registry.register("cancel-test").expect("register");
    let opts = options(&format!("http://127.0.0.1:{port}/slow.git"), dest, None);
    let started = Instant::now();
    let err = std::thread::scope(|scope| {
        let worker =
            scope.spawn(|| GitRepo::clone_with_options(&opts, registration.flag(), |_| {}));
        // Wait until Git really talks to the server, then cancel.
        let deadline = Instant::now() + Duration::from_secs(20);
        while !dest.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(400));
        assert!(!worker.is_finished(), "the clone must still be running");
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
