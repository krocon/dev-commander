//! Trust model tests for the Prompt 034 clone commands: a clone only starts below a released
//! parent folder (trusted local workspace, session grant, persisted grant).

use std::path::{Path, PathBuf};
use std::process::Command;

use dc_core::DcErrorCode;
use dc_git::{CloneDestinationState, CloneOptions};
use tauri::Manager;
use tauri::ipc::Channel;
use tempfile::TempDir;

use crate::commands::BackendState;
use crate::git_clone_commands::{
    CLONE_REGISTRY, CLONE_SESSION_GRANTS, git_clone_cancel, git_clone_clear_url_history,
    git_clone_default_directory, git_clone_list_parents, git_clone_revoke_parent, git_clone_start,
    git_clone_url_history, git_clone_validate_target,
};
use crate::trust::TestTrustDirGuard;

fn git(dir: &Path, args: &[&str]) {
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
}

fn canon(path: &Path) -> PathBuf {
    dc_core::canonicalize(path).expect("canonicalize")
}

/// Bare repository with two commits.
fn bare_remote(root: &Path) -> PathBuf {
    let work = root.join("work");
    std::fs::create_dir_all(&work).expect("work");
    git(&work, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.email", "clone-ipc@example.com"),
        ("user.name", "Clone IPC"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&work, &["config", k, v]);
    }
    for i in 0..2 {
        std::fs::write(work.join(format!("f{i}.txt")), "x\n").expect("write");
        git(&work, &["add", "-A"]);
        git(&work, &["commit", "-q", "-m", &format!("c{i}")]);
    }
    let bare = root.join("origin.git");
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

async fn start(url: &Path, dest: &Path, id: &str) -> dc_core::DcResult<String> {
    let app = tauri::test::mock_app();
    app.manage(BackendState::default());
    git_clone_start(
        CloneOptions {
            url: url.to_string_lossy().into_owned(),
            destination: dest.to_string_lossy().into_owned(),
            depth: None,
            account_id: None,
        },
        id.to_string(),
        Channel::new(|_| Ok(())),
        app.state::<BackendState>(),
    )
    .await
}

#[tokio::test]
async fn clone_start_is_denied_without_a_released_parent_even_with_an_open_project() {
    let cfg = TempDir::new().expect("cfg");
    let _guard = TestTrustDirGuard::new(cfg.path());
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root);
    // Picked through the general `pick_folder_dialog` (e.g. Open Folder): no grant.
    let picked_elsewhere = root.join("picked-for-open-folder");
    std::fs::create_dir_all(&picked_elsewhere).expect("picked");
    let dest = picked_elsewhere.join("repo");

    let err = start(&bare, &dest, "deny-1").await.expect_err("denied");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.clone.destinationNotAuthorized")
    );
    assert!(!dest.exists(), "nothing created");

    // A trusted remote workspace never authorizes a local target.
    let mut trust = dc_core::load_workspace_trust(cfg.path()).expect("trust");
    trust.trusted_folders = vec!["remote://devbox/home/me/project".to_string()];
    dc_core::save_workspace_trust(cfg.path(), &trust).expect("save");
    let err = start(&bare, &dest, "deny-2")
        .await
        .expect_err("remote trust");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // Restricted local workspace open next to it: still decided by the parent alone.
    dc_core::revoke_trust(cfg.path(), &root).expect("restricted");
    let err = start(&bare, &dest, "deny-3").await.expect_err("restricted");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(CLONE_REGISTRY.is_empty());
}

#[tokio::test]
async fn session_grant_persisted_grant_and_trusted_workspace_each_allow_a_clone() {
    let cfg = TempDir::new().expect("cfg");
    let _guard = TestTrustDirGuard::new(cfg.path());
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    let bare = bare_remote(&root);

    // (b) Session grant (what `git_clone_pick_directory` records after the native dialog).
    let session_base = root.join("session base");
    std::fs::create_dir_all(&session_base).expect("session");
    CLONE_SESSION_GRANTS.grant(&session_base).expect("grant");
    let path = start(&bare, &session_base.join("a"), "ok-session")
        .await
        .expect("session grant");
    assert!(Path::new(&path).join(".git").exists());

    // (c) Persisted grant, including one missing level below it.
    let persisted = root.join("persisted");
    std::fs::create_dir_all(&persisted).expect("persisted");
    dc_core::authorize_clone_parent(cfg.path(), &persisted).expect("authorize");
    let path = start(
        &bare,
        &persisted.join("new-group").join("b"),
        "ok-persisted",
    )
    .await
    .expect("persisted grant");
    assert!(Path::new(&path).join(".git").exists());
    assert_eq!(
        git_clone_list_parents().await.expect("list"),
        vec![persisted.to_string_lossy().replace('\\', "/")]
            .into_iter()
            .map(|p| dc_core::normalize_trust_path_str(&p, cfg!(windows)))
            .collect::<Vec<_>>()
    );

    // A hidden folder below a released folder is never a clone target (`~/.config/git`).
    std::fs::create_dir_all(persisted.join(".config")).expect("hidden");
    let err = start(
        &bare,
        &persisted.join(".config").join("git"),
        "hidden-parent",
    )
    .await
    .expect_err("hidden parent");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    let err = start(&bare, &persisted.join(".hidden-clone"), "hidden-name")
        .await
        .expect_err("hidden name");
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.clone.destination.hidden")
    );
    assert!(!persisted.join(".config").join("git").exists());

    // (a) Trusted local workspace.
    let trusted = root.join("trusted");
    std::fs::create_dir_all(&trusted).expect("trusted");
    dc_core::trust_folder(cfg.path(), &trusted).expect("trust");
    start(&bare, &trusted.join("c"), "ok-trusted")
        .await
        .expect("trusted workspace");

    // The history got the URLs (no credentials) and can be cleared.
    assert!(!git_clone_url_history().await.expect("history").is_empty());
    git_clone_clear_url_history().await.expect("clear");
    assert!(git_clone_url_history().await.expect("history").is_empty());

    // Revoking the persisted grant denies the next clone there.
    let listed = git_clone_list_parents().await.expect("list");
    git_clone_revoke_parent(listed[0].clone())
        .await
        .expect("revoke");
    let err = start(&bare, &persisted.join("d"), "after-revoke")
        .await
        .expect_err("revoked");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
    assert!(
        CLONE_REGISTRY.is_empty(),
        "registry empty after success and failure"
    );
}

#[tokio::test]
async fn validation_discloses_folders_only_below_a_released_parent() {
    let cfg = TempDir::new().expect("cfg");
    let _guard = TestTrustDirGuard::new(cfg.path());
    let tmp = TempDir::new().expect("tmp");
    let root = canon(tmp.path());
    std::fs::create_dir_all(root.join("repo")).expect("repo");
    std::fs::write(root.join("repo").join("x.txt"), "x").expect("x");
    let base = root.to_string_lossy().into_owned();
    let url = "https://example.com/owner/repo.git".to_string();

    let hidden = git_clone_validate_target(url.clone(), None, Some(base.clone()))
        .await
        .expect("validate");
    assert_eq!(hidden.destination_state, CloneDestinationState::Unchecked);
    assert!(!hidden.parent_authorized);

    dc_core::authorize_clone_parent(cfg.path(), &root).expect("authorize");
    let shown = git_clone_validate_target(url, None, Some(base))
        .await
        .expect("validate");
    assert_eq!(
        shown.destination_state,
        CloneDestinationState::ExistsNotEmpty
    );
    assert!(shown.parent_authorized);
}

#[tokio::test]
async fn cancel_of_an_unknown_clone_is_false_and_default_directory_follows_settings_project_home() {
    let cfg = TempDir::new().expect("cfg");
    let _guard = TestTrustDirGuard::new(cfg.path());
    assert!(!git_clone_cancel("nope".to_string()).await.expect("cancel"));

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    let project = TempDir::new().expect("project");
    backend.set_active_workspace_root(Some(project.path().to_path_buf()));
    app.manage(backend);
    let from_project = git_clone_default_directory(app.state::<BackendState>())
        .await
        .expect("default");
    assert_eq!(
        PathBuf::from(from_project),
        project.path().parent().expect("parent")
    );

    std::fs::write(
        cfg.path().join("ide_settings.json"),
        r#"{"versionControl":{"defaultCloneDirectory":"/srv/clones"}}"#,
    )
    .expect("settings");
    if cfg!(unix) {
        assert_eq!(
            git_clone_default_directory(app.state::<BackendState>())
                .await
                .expect("default"),
            "/srv/clones"
        );
    }
}

#[test]
fn closing_the_main_window_cancels_running_clones_detached_windows_do_not() {
    use crate::git_clone_commands::cancel_clones_for_destroyed_window as destroyed;
    // A private registry: the app-wide one is shared with clones of parallel tests.
    let registry = dc_git::CloneRegistry::new();
    let registration = registry.register("main-window-close").expect("register");
    assert_eq!(destroyed(&registry, "detached-editor-1"), 0);
    assert!(
        !registration
            .flag()
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    assert_eq!(destroyed(&registry, "main"), 1);
    assert!(
        registration
            .flag()
            .load(std::sync::atomic::Ordering::SeqCst)
    );
}
