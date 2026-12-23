use crate::commands::BackendState;
use dc_core::DcErrorCode;
use std::path::Path;
use tauri::State;
use tauri::ipc::Channel;

pub(super) async fn assert_infra_git_collab_and_trusted_guards(
    cfg_path: &Path,
    ws_path: &Path,
    ws_str: String,
    state: State<'_, BackendState>,
) {
    // 5. Docker & Compose
    let docker_run_err = crate::sql_docker_commands::docker_run_container(
        dc_docker::ContainerRunRequest {
            image: "alpine:latest".to_string(),
            name: None,
            ports: Vec::new(),
            env: Vec::new(),
            detach: true,
        },
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("docker_run_container must fail in Restricted Mode");
    assert_eq!(docker_run_err.code, DcErrorCode::PermissionDenied);

    let docker_exec_err = crate::sql_docker_commands::docker_build_exec_shell_args(
        "cid".to_string(),
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("docker_build_exec_shell_args must fail in Restricted Mode");
    assert_eq!(docker_exec_err.code, DcErrorCode::PermissionDenied);

    let docker_build_err = crate::sql_docker_commands::docker_build_image(
        ws_path.join("Dockerfile").to_string_lossy().into_owned(),
        ws_str.clone(),
        "test:latest".to_string(),
        None,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("docker_build_image must fail in Restricted Mode");
    assert_eq!(docker_build_err.code, DcErrorCode::PermissionDenied);

    let docker_act_err = crate::commands::docker_container_action(
        "cid".to_string(),
        dc_docker::ContainerAction::Start,
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("docker_container_action must fail in Restricted Mode");
    assert_eq!(docker_act_err.code, DcErrorCode::PermissionDenied);

    let compose_err = crate::commands::docker_compose_action(
        ws_path
            .join("docker-compose.yml")
            .to_string_lossy()
            .into_owned(),
        dc_docker::ComposeAction::Up,
        None,
    )
    .await
    .expect_err("docker_compose_action must fail in Restricted Mode");
    assert_eq!(compose_err.code, DcErrorCode::PermissionDenied);

    // 6. Kubernetes apply / scale / restart / exec / port-forward / logs
    let k8s_apply_err = crate::platform_wave4_commands::k8s_apply_yaml_live(
        None,
        "default".to_string(),
        "kind: Pod".to_string(),
        false,
        false,
        false,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("k8s_apply_yaml_live must fail in Restricted Mode");
    assert_eq!(k8s_apply_err.code, DcErrorCode::PermissionDenied);

    let k8s_scale_err = crate::platform_wave4_commands::k8s_scale_workload_live(
        None,
        "default".to_string(),
        dc_k8s::K8sResourceKind::Deployment,
        "api".to_string(),
        2,
        false,
        false,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("k8s_scale_workload_live must fail in Restricted Mode");
    assert_eq!(k8s_scale_err.code, DcErrorCode::PermissionDenied);

    let k8s_exec_err = crate::platform_wave4_commands::k8s_build_pod_exec_command(
        None,
        "default".to_string(),
        "api-0".to_string(),
        None,
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("k8s_build_pod_exec_command must fail in Restricted Mode");
    assert_eq!(k8s_exec_err.code, DcErrorCode::PermissionDenied);

    let k8s_pf_err = crate::platform_wave4_commands::k8s_start_port_forward(
        "pf-1".to_string(),
        None,
        "default".to_string(),
        "svc/api".to_string(),
        8080,
        80,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("k8s_start_port_forward must fail in Restricted Mode");
    assert_eq!(k8s_pf_err.code, DcErrorCode::PermissionDenied);

    // 7. Remote SSH / SFTP / DevContainer
    let ssh_host = dc_remote::SshHostConfig {
        alias: "prod".to_string(),
        host_name: Some("10.0.0.1".to_string()),
        user: Some("dev".to_string()),
        port: Some(22),
        identity_file: None,
        proxy_jump: None,
        forward_agent: false,
        local_forwards: Vec::new(),
        remote_forwards: Vec::new(),
    };
    let ssh_tunnel_err = crate::platform_wave4_commands::remote_start_ssh_tunnel(
        ssh_host,
        dc_remote::SshTunnelSpec {
            id: "t1".to_string(),
            kind: dc_remote::SshTunnelKind::Local,
            bind_address: Some("127.0.0.1".to_string()),
            local_port: 5432,
            remote_host: Some("127.0.0.1".to_string()),
            remote_port: Some(5432),
            label: None,
        },
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("remote_start_ssh_tunnel must fail in Restricted Mode");
    assert_eq!(ssh_tunnel_err.code, DcErrorCode::PermissionDenied);

    let sftp_err = crate::platform_wave4_commands::remote_list_sftp_dir_live(
        "prod".to_string(),
        "/".to_string(),
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("remote_list_sftp_dir_live must fail in Restricted Mode");
    assert_eq!(sftp_err.code, DcErrorCode::PermissionDenied);

    // 8. Marketplace VSIX / Extensions / WASM Host / Docker CLI / K8s list / CDP / Git PR
    let vsix_err = crate::platform_wave4_commands::marketplace_install_vsix(
        dc_ext::VsixInstallRequest {
            package_id: "rust-lang.rust-analyzer".to_string(),
            version: Some("0.3.0".to_string()),
            download_url: None,
            expected_sha256: None,
            workspace_trusted: true,
            approved_permissions: Vec::new(),
        },
        None,
        Some(ws_str.clone()),
        state.clone(),
    )
    .await
    .expect_err("marketplace_install_vsix must fail in Restricted Mode");
    assert_eq!(vsix_err.code, DcErrorCode::PermissionDenied);

    let mkt_search_err = crate::platform_wave4_commands::marketplace_search_live(
        dc_ext::MarketplaceSearchQuery {
            query: "rust".to_string(),
            ..dc_ext::MarketplaceSearchQuery::default()
        },
        None,
        state.clone(),
    )
    .await
    .expect_err("marketplace_search_live must fail in Restricted Mode");
    assert_eq!(mkt_search_err.code, DcErrorCode::PermissionDenied);

    let docker_status_err = crate::commands::docker_daemon_status(state.clone())
        .await
        .expect_err("docker_daemon_status must fail in Restricted Mode");
    assert_eq!(docker_status_err.code, DcErrorCode::PermissionDenied);

    let docker_list_err = crate::commands::docker_list_containers(None, state.clone())
        .await
        .expect_err("docker_list_containers must fail in Restricted Mode");
    assert_eq!(docker_list_err.code, DcErrorCode::PermissionDenied);

    let k8s_pods_err = crate::platform_wave4_commands::k8s_list_pods_live(
        None,
        "default".to_string(),
        state.clone(),
    )
    .await
    .expect_err("k8s_list_pods_live must fail in Restricted Mode");
    assert_eq!(k8s_pods_err.code, DcErrorCode::PermissionDenied);

    let cdp_disc_err =
        crate::devtools_profiler_commands::devtools_discover_cdp_targets(9222, state.clone())
            .await
            .expect_err("devtools_discover_cdp_targets must fail in Restricted Mode");
    assert_eq!(cdp_disc_err.code, DcErrorCode::PermissionDenied);

    let pr_list_err = crate::wave2_commands::git_list_pull_requests(ws_str.clone())
        .await
        .expect_err("git_list_pull_requests must fail in Restricted Mode");
    assert_eq!(pr_list_err.code, DcErrorCode::PermissionDenied);

    let cl_err =
        crate::git_commands::git_create_changelist(ws_str.clone(), "feat".to_string(), None)
            .await
            .expect_err("git_create_changelist must fail in Restricted Mode");
    assert_eq!(cl_err.code, DcErrorCode::PermissionDenied);

    let wasm_err = crate::platform_wave4_commands::marketplace_run_wasm_sandbox(
        ws_str.clone(),
        None,
        None,
        None,
        None,
    )
    .await
    .expect_err("marketplace_run_wasm_sandbox must fail in Restricted Mode");
    assert_eq!(wasm_err.code, DcErrorCode::PermissionDenied);

    // 9. Preview server, Git, Security audit, Collab
    let preview_err = crate::devtools_profiler_commands::devtools_start_preview_server(
        ws_str.clone(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect_err("devtools_start_preview_server must fail in Restricted Mode");
    assert_eq!(preview_err.code, DcErrorCode::PermissionDenied);

    let audit_err = crate::indexer_arch_commands::security_run_dependency_audit(ws_str.clone())
        .await
        .expect_err("security_run_dependency_audit must fail in Restricted Mode");
    assert_eq!(audit_err.code, DcErrorCode::PermissionDenied);

    let git_push_err = crate::git_commands::git_push(ws_str.clone(), None, None, None, None)
        .await
        .expect_err("git_push must fail in Restricted Mode");
    assert_eq!(git_push_err.code, DcErrorCode::PermissionDenied);

    let git_commit_err =
        crate::commands::git_commit(ws_str.clone(), "test".to_string(), None, None)
            .await
            .expect_err("git_commit must fail in Restricted Mode");
    assert_eq!(git_commit_err.code, DcErrorCode::PermissionDenied);

    let collab_req = crate::collab_commands::CollabHostStartRequest {
        host_name: "Host".to_string(),
        workspace_root: Some(ws_str.clone()),
        ..Default::default()
    };
    let collab_err = crate::collab_commands::collab_host_start(
        collab_req,
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("collab_host_start must fail in Restricted Mode");
    assert_eq!(collab_err.code, DcErrorCode::PermissionDenied);

    // 10. Even when workspace IS trusted, Mock DAP MUST remain rejected in the desktop IDE,
    // and adapter install without explicit user confirmation MUST fail with Cancelled.
    dc_core::trust_folder(cfg_path, ws_path).expect("trust workspace");
    let unconfirmed_err = crate::debug_test_http_commands::debug_install_adapter(
        "vscode-js-debug".to_string(),
        false,
        Some(ws_str.clone()),
        Channel::new(|_| Ok(())),
        state.clone(),
    )
    .await
    .expect_err("debug_install_adapter(confirmed=false) must fail with Cancelled");
    assert_eq!(unconfirmed_err.code, DcErrorCode::Cancelled);

    let mock_cfg: dc_debug::LaunchConfiguration = serde_json::from_value(serde_json::json!({
        "name": "Mock",
        "type": "mock",
        "request": "launch",
        "program": "app.js",
        "cwd": ws_str,
    }))
    .expect("mock debug config");
    let mock_err = crate::debug_test_http_commands::debug_start_session(
        mock_cfg,
        Vec::new(),
        Some(ws_str),
        None,
        None,
        Channel::new(|_| Ok(())),
        state,
    )
    .await
    .expect_err("Mock DAP must be rejected even in a trusted desktop workspace");
    assert_eq!(mock_err.code, DcErrorCode::InvalidInput);
}
