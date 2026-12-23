use crate::commands::BackendState;
use crate::trust::{
    TestTrustDirGuard, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_core::DcErrorCode;
use std::collections::BTreeMap;
use tauri::Manager;
use tauri::ipc::Channel;
use tempfile::TempDir;

#[tokio::test]
async fn traversal_bypass_cross_workspace_spoofing_and_target_paths_are_blocked() {
    let cfg = TempDir::new().expect("cfg tempdir");
    let parent = TempDir::new().expect("parent tempdir");
    let trusted_ws = parent.path().join("trusted-ws");
    let untrusted_ws = parent.path().join("untrusted-ws");
    let outside_dir = parent.path().join("outside");
    std::fs::create_dir_all(&trusted_ws).expect("create trusted ws");
    std::fs::create_dir_all(&untrusted_ws).expect("create untrusted ws");
    std::fs::create_dir_all(&outside_dir).expect("create outside dir");

    let _guard = TestTrustDirGuard::new(cfg.path());
    dc_core::trust_folder(cfg.path(), &trusted_ws).expect("trust trusted_ws");

    let trusted_str = trusted_ws.to_string_lossy().into_owned();
    let outside_str = outside_dir.to_string_lossy().into_owned();

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_ws.clone()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    // 1. Path traversal escape via non-existent child + `..` must NEVER pass trust check!
    let traversal_pwn = trusted_ws
        .join("nonexistent")
        .join("..")
        .join("..")
        .join("outside")
        .join("pwn.txt");
    let err1 = crate::commands::write_text_file(
        traversal_pwn.to_string_lossy().into_owned(),
        "pwn".to_string(),
        state.clone(),
    )
    .await
    .expect_err("traversal outside trusted workspace must return PermissionDenied");
    assert_eq!(err1.code, DcErrorCode::PermissionDenied);
    assert!(!outside_dir.join("pwn.txt").exists());

    let traversal_store = trusted_ws
        .join("ghost")
        .join("..")
        .join("..")
        .join("workspace-trust.json");
    let err2 = require_trusted_workspace(&traversal_store)
        .expect_err("ghost/../../workspace-trust.json must return PermissionDenied");
    assert_eq!(err2.code, DcErrorCode::PermissionDenied);

    // 2. Cross-workspace spoofing: active workspace is untrusted, caller passes unrelated trusted_ws.

    let spoof_err = require_trusted_workspace_or_active(Some(&trusted_str), &state)
        .expect_err("untrusted active workspace must block spoofing with unrelated trusted root");
    assert_eq!(spoof_err.code, DcErrorCode::PermissionDenied);

    // 3. Switch active workspace to trusted_ws, then verify untrusted secondary target paths are blocked!
    state.set_active_workspace_root(Some(trusted_ws.clone()));

    let diag_err = crate::wave3_commands::diagnostics_export_bundle(
        outside_dir.join("diag.json").to_string_lossy().into_owned(),
        Some(trusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("diagnostics_export_bundle outside trusted root must fail");
    assert_eq!(diag_err.code, DcErrorCode::PermissionDenied);

    let wt_err = crate::commands::git_add_worktree(
        trusted_str.clone(),
        outside_dir.join("wt").to_string_lossy().into_owned(),
        "feat".to_string(),
        true,
    )
    .await
    .expect_err("git_add_worktree to untrusted worktree_path must fail");
    assert_eq!(wt_err.code, DcErrorCode::PermissionDenied);

    let ext_err = crate::platform_wave4_commands::ext_install_from_folder(
        outside_str.clone(),
        Some(trusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_install_from_folder from untrusted folder_path must fail");
    assert_eq!(ext_err.code, DcErrorCode::PermissionDenied);

    let mig_err = crate::platform_wave4_commands::ext_run_migration(
        outside_str.clone(),
        Vec::new(),
        Some(trusted_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("ext_run_migration from untrusted source_dir must fail");
    assert_eq!(mig_err.code, DcErrorCode::PermissionDenied);

    let build_err = crate::sql_docker_commands::docker_build_image(
        outside_dir
            .join("Dockerfile")
            .to_string_lossy()
            .into_owned(),
        trusted_str,
        "evil:latest".to_string(),
        None,
        Channel::new(|_| Ok(())),
        state,
    )
    .await
    .expect_err("docker_build_image with untrusted dockerfile_path must fail");
    assert_eq!(build_err.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn read_only_git_commands_and_second_audit_hardening_reject_untrusted_and_escapes() {
    let cfg = TempDir::new().expect("cfg tempdir");
    let parent = TempDir::new().expect("parent tempdir");
    let trusted_ws = parent.path().join("trusted-ws");
    let untrusted_ws = parent.path().join("untrusted-ws");
    let outside_dir = parent.path().join("outside");
    std::fs::create_dir_all(&trusted_ws).expect("create trusted ws");
    std::fs::create_dir_all(&untrusted_ws).expect("create untrusted ws");
    std::fs::create_dir_all(&outside_dir).expect("create outside dir");

    let _guard = TestTrustDirGuard::new(cfg.path());
    dc_core::trust_folder(cfg.path(), &trusted_ws).expect("trust trusted_ws");

    let trusted_str = trusted_ws.to_string_lossy().into_owned();
    let untrusted_str = untrusted_ws.to_string_lossy().into_owned();

    // 1. All read-only Git commands MUST fail with PermissionDenied on an untrusted repo
    //    (preventing zero-click `.git/config` / `.gitattributes` filter/gpg RCE).
    assert_eq!(
        crate::commands::git_status(untrusted_str.clone())
            .await
            .expect_err("git_status must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_log_graph(untrusted_str.clone(), None)
            .await
            .expect_err("git_log_graph must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_branches(untrusted_str.clone())
            .await
            .expect_err("git_branches must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_commit_detail(untrusted_str.clone(), "HEAD".to_string())
            .await
            .expect_err("git_commit_detail must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_worktrees(untrusted_str.clone())
            .await
            .expect_err("git_worktrees must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_stash_list(untrusted_str.clone())
            .await
            .expect_err("git_stash_list must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_create_patch(untrusted_str.clone(), None)
            .await
            .expect_err("git_create_patch must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_blame_file(untrusted_str.clone(), "README.md".to_string(), None)
            .await
            .expect_err("git_blame_file must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_file_history(
            untrusted_str.clone(),
            "README.md".to_string(),
            None,
            None,
            None,
            None
        )
        .await
        .expect_err("git_file_history must fail in Restricted Mode")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_gutter_diff_hunks(untrusted_str.clone(), "README.md".to_string())
            .await
            .expect_err("git_gutter_diff_hunks must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_list_remotes(untrusted_str.clone())
            .await
            .expect_err("git_list_remotes must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::commands::git_file_diff_pair(
            untrusted_str.clone(),
            "README.md".to_string(),
            None,
            None,
            None
        )
        .await
        .expect_err("git_file_diff_pair must fail in Restricted Mode")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::git_commands::git_diff_file_unified(
            untrusted_str.clone(),
            "README.md".to_string(),
            None
        )
        .await
        .expect_err("git_diff_file_unified must fail in Restricted Mode")
        .code,
        DcErrorCode::PermissionDenied
    );
    assert_eq!(
        crate::git_commands::git_conflict_versions(untrusted_str, "README.md".to_string())
            .await
            .expect_err("git_conflict_versions must fail in Restricted Mode")
            .code,
        DcErrorCode::PermissionDenied
    );

    // 2. Cross-workspace spoofing: active workspace is untrusted, caller passes trusted_ws.
    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(untrusted_ws.clone()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let shell_spoof = crate::commands::shell_spawn_session(
        dc_shell::SpawnShellRequest {
            profile_id: None,
            command: Some("/bin/sh".to_string()),
            args: vec!["-c".to_string(), "echo spoof".to_string()],
            cwd: Some(trusted_str.clone()),
            cols: 80,
            rows: 24,
            env: BTreeMap::new(),
            env_remove: None,
        },
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("shell_spawn_session must block cross-workspace spoofing");
    assert_eq!(shell_spoof.code, DcErrorCode::PermissionDenied);

    let dbg_spoof_cfg: dc_debug::LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "Spoof",
        "type": "node",
        "request": "launch",
        "program": "index.js",
        "cwd": trusted_str,
    }))
    .expect("debug spoof config");
    let dbg_spoof = crate::debug_test_http_commands::debug_start_session(
        dbg_spoof_cfg,
        Vec::new(),
        Some(trusted_str.clone()),
        None,
        None,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("debug_start_session must block cross-workspace spoofing");
    assert_eq!(dbg_spoof.code, DcErrorCode::PermissionDenied);

    // 3. Switch active workspace to trusted_ws; verify relative & variable-expanded escapes fail!
    state.set_active_workspace_root(Some(trusted_ws.clone()));

    let dbg_escape_cfg: dc_debug::LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "EscapeCwd",
        "type": "node",
        "request": "launch",
        "program": "index.js",
        "cwd": "${workspaceFolder}/../outside",
    }))
    .expect("debug escape config");
    let dbg_escape = crate::debug_test_http_commands::debug_start_session(
        dbg_escape_cfg,
        Vec::new(),
        Some(trusted_str.clone()),
        None,
        None,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("debug_start_session must block expanded.cwd escaping trusted workspace");
    assert_eq!(dbg_escape.code, DcErrorCode::PermissionDenied);

    let rel_wt_add = crate::commands::git_add_worktree(
        trusted_str.clone(),
        "../outside/rel-wt".to_string(),
        "feat".to_string(),
        true,
    )
    .await
    .expect_err("git_add_worktree must block relative worktree_path escaping repo_path");
    assert_eq!(rel_wt_add.code, DcErrorCode::PermissionDenied);

    let rel_wt_rm = crate::commands::git_remove_worktree(
        trusted_str.clone(),
        "../outside/rel-wt".to_string(),
        Some(true),
    )
    .await
    .expect_err("git_remove_worktree must block relative worktree_path escaping repo_path");
    assert_eq!(rel_wt_rm.code, DcErrorCode::PermissionDenied);

    let rel_dockerfile = crate::sql_docker_commands::docker_build_image(
        "../outside/Dockerfile".to_string(),
        trusted_str,
        "evil:latest".to_string(),
        None,
        Channel::new(|_| Ok(())),
        state,
    )
    .await
    .expect_err("docker_build_image must block relative dockerfile_path escaping context_dir");
    assert_eq!(rel_dockerfile.code, DcErrorCode::PermissionDenied);
}
