//! Real Wave-4 Tauri IPC commands for:
//! - Open VSX Marketplace, real `wasmi` WASM Sandbox & complete Extensions lifecycle (`dc-ext`),
//! - Live SSH config/tunnels/SFTP & Dev Containers (`dc-remote`),
//! - Live Kubernetes (`kubectl`) & Helm (`helm`) Explorer (`dc-k8s`),
//! - Persistent WebSocket Live Share host & guest sessions (`dc-collab`).

use crate::commands::{BackendState, app_config_dir};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_collab::{
    CollabChatMessage, CollabLiveEvent, CollabParticipant, CollabSecurityPolicy,
    CollabSessionSnapshot, CollabWsClient, CollabWsServer, CrdtOp, ParticipantRole,
    SpotlightTarget,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_ext::{
    HostCapability, InstalledExtension, InstalledPackageLock, InstalledVsixResult,
    MarketplaceSearchQuery, MarketplaceSearchResult, MigrationImportReport, OpenVsxClient,
    OpenVsxExtensionDetails, SAMPLE_TODO_LENS_WAT, SandboxHostState, SandboxLimits,
    SandboxedExtensionHost, VsixInstallRequest, install_extension_from_dir,
    list_installed_marketplace_locks, load_unified_extension_from_dir,
    pin_installed_marketplace_package, run_migration_import, run_wasm_security_probe,
    uninstall_marketplace_package, uninstall_unified_extension,
};
use dc_k8s::{
    ActiveK8sPortForward, HelmReleaseInfo, K8sActionResult, K8sPodInfo, K8sResourceKind,
    K8sSecretEntry, K8sServiceInfo, K8sWorkloadInfo, KubeConfigSummary, KubectlClient,
    build_pod_exec_argv, load_default_kubeconfig,
};
use dc_remote::{
    ActiveSshTunnelInfo, DevContainerConfig, DevContainerRunResult, DevContainerTemplateKind,
    SftpEntry, SshHostConfig, SshTunnelSpec, build_ssh_terminal_command,
    generate_devcontainer_template, list_sftp_dir_live, load_default_ssh_hosts,
    start_devcontainer_live,
};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Background task failed: {err}"),
    )
}

// ---------------------------------------------------------------------------
// Persistent Live Share Runtime State (owned by BackendState)
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct CollabRuntimeRegistry {
    host_server: Mutex<Option<Arc<CollabWsServer>>>,
    guest_client: Mutex<Option<Arc<CollabWsClient>>>,
}

impl CollabRuntimeRegistry {
    fn current_host(&self) -> DcResult<Arc<CollabWsServer>> {
        let guard = self.host_server.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })?;
        guard.clone().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No active Live Share host session. Start a session first.",
            )
        })
    }
}

/// Response returned when starting a real WebSocket Live Share host session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabHostStartResult {
    pub ws_url: String,
    pub snapshot: CollabSessionSnapshot,
}

/// Structured result of executing a real WASM security probe inside `wasmi`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WasmSecurityProbeResult {
    pub extension_id: String,
    pub ok: bool,
    pub blocked_reason: Option<String>,
    pub fuel_consumed: u64,
    pub fuel_limit: u64,
    pub duration_ms: u64,
}

// ---------------------------------------------------------------------------
// 1. Open VSX Marketplace, Real `wasmi` WASM Sandbox & Extensions Lifecycle
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn marketplace_search_live(
    query: MarketplaceSearchQuery,
    base_url: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<MarketplaceSearchResult> {
    require_trusted_workspace_or_active(None, &state)?;
    let client = match base_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => OpenVsxClient::with_base_url(url)?,
        None => OpenVsxClient::new()?,
    };
    client.search(&query).await
}

#[tauri::command]
pub async fn marketplace_get_extension_details(
    namespace: String,
    name: String,
    version: Option<String>,
    base_url: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<OpenVsxExtensionDetails> {
    require_trusted_workspace_or_active(None, &state)?;
    let client = match base_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => OpenVsxClient::with_base_url(url)?,
        None => OpenVsxClient::new()?,
    };
    client
        .get_extension(&namespace, &name, version.as_deref())
        .await
}

#[tauri::command]
pub async fn marketplace_install_vsix(
    request: VsixInstallRequest,
    base_url: Option<String>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<InstalledVsixResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let storage = app_config_dir().join("marketplace");
    let client = match base_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => OpenVsxClient::with_base_url(url)?,
        None => OpenVsxClient::new()?,
    };
    client.download_and_install_vsix(&request, &storage).await
}

#[tauri::command]
pub async fn marketplace_list_installed_locks() -> DcResult<Vec<InstalledPackageLock>> {
    let storage = app_config_dir().join("marketplace");
    tokio::task::spawn_blocking(move || list_installed_marketplace_locks(&storage))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn marketplace_pin_package(
    package_id: String,
    pinned: bool,
) -> DcResult<InstalledPackageLock> {
    let storage = app_config_dir().join("marketplace");
    tokio::task::spawn_blocking(move || {
        pin_installed_marketplace_package(&storage, &package_id, pinned)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn marketplace_uninstall_package(
    package_id: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<InstalledPackageLock> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let storage = app_config_dir().join("marketplace");
    tokio::task::spawn_blocking(move || uninstall_marketplace_package(&storage, &package_id))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn marketplace_run_wasm_sandbox(
    workspace_root: String,
    extension_id: Option<String>,
    wasm_wat_or_base64: Option<String>,
    capabilities: Option<Vec<HostCapability>>,
    max_fuel: Option<u64>,
) -> DcResult<SandboxHostState> {
    let root = PathBuf::from(workspace_root);
    require_trusted_workspace(&root)?;
    let ext_id = extension_id.unwrap_or_else(|| "dev-commander.todo-lens-wasm".to_string());
    let caps = capabilities.unwrap_or_else(|| {
        vec![
            HostCapability::Commands,
            HostCapability::StatusBar,
            HostCapability::EditorDecorate,
        ]
    });
    let fuel = max_fuel.unwrap_or(50_000).clamp(100, 5_000_000);
    let source_bytes = wasm_wat_or_base64
        .filter(|s| !s.trim().is_empty())
        .map(String::into_bytes)
        .unwrap_or_else(|| SAMPLE_TODO_LENS_WAT.as_bytes().to_vec());

    tokio::task::spawn_blocking(move || {
        let limits = SandboxLimits::new(fuel, 4 * 1024 * 1024, root);
        let host = SandboxedExtensionHost::new(limits);
        host.execute_wasm_module(&ext_id, &source_bytes, &caps, "activate")
            .map_err(|err| DcError::new(DcErrorCode::PermissionDenied, err.to_string()))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn marketplace_run_wasm_security_probe(
    workspace_root: String,
    attack_kind: String,
) -> DcResult<WasmSecurityProbeResult> {
    let root = PathBuf::from(workspace_root);
    require_trusted_workspace(&root)?;
    tokio::task::spawn_blocking(move || {
        let start = std::time::Instant::now();
        let res = run_wasm_security_probe(&attack_kind, &root);
        let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        match res {
            Ok(state) => Ok(WasmSecurityProbeResult {
                extension_id: state.extension_id,
                ok: true,
                blocked_reason: None,
                fuel_consumed: state.fuel_consumed,
                fuel_limit: 50_000,
                duration_ms,
            }),
            Err(err) => {
                let fuel_consumed = match &err {
                    dc_ext::SandboxExecutionError::FuelExhausted { consumed, .. } => *consumed,
                    _ => 410,
                };
                Ok(WasmSecurityProbeResult {
                    extension_id: format!("untrusted.{attack_kind}"),
                    ok: false,
                    blocked_reason: Some(err.to_string()),
                    fuel_consumed,
                    fuel_limit: 50_000,
                    duration_ms,
                })
            }
        }
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_preview_local_folder(folder_path: String) -> DcResult<InstalledExtension> {
    let path = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || {
        load_unified_extension_from_dir(&path, dc_ext::ExtensionSource::LocalDev, true)
    })
    .await
    .map_err(join_err)
}

#[tauri::command]
pub async fn ext_install_from_folder(
    folder_path: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<InstalledExtension> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let source = PathBuf::from(folder_path);
    require_trusted_workspace(&source)?;
    let global_dir = app_config_dir().join("extensions");
    tokio::task::spawn_blocking(move || install_extension_from_dir(&source, &global_dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_uninstall_extension(
    extension_id: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let cfg = app_config_dir();
    let host = Arc::clone(&state.extension_host);
    tokio::task::spawn_blocking(move || {
        let removed = uninstall_unified_extension(&cfg, &extension_id, Some(&host))?;
        let _ = dc_ext::sync_language_packs_into_registry(&cfg);
        Ok(removed)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ext_run_migration(
    source_dir: String,
    selected_ids: Vec<String>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<MigrationImportReport> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let path = PathBuf::from(source_dir);
    require_trusted_workspace(&path)?;
    tokio::task::spawn_blocking(move || {
        let sel = (!selected_ids.is_empty()).then_some(selected_ids.as_slice());
        run_migration_import(&path, sel, &[])
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// 2. Live Remote SSH, SFTP, Tunnels & Dev Containers (`crates/dc-remote`)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn remote_list_ssh_hosts_live() -> DcResult<Vec<SshHostConfig>> {
    tokio::task::spawn_blocking(load_default_ssh_hosts)
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn remote_list_sftp_dir_live(
    host_alias: String,
    path: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<SftpEntry>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    list_sftp_dir_live(&host_alias, &path, Duration::from_secs(15)).await
}

#[tauri::command]
pub async fn remote_build_ssh_command(
    host: SshHostConfig,
    tunnels: Vec<SshTunnelSpec>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    Ok(build_ssh_terminal_command(&host, &tunnels))
}

#[tauri::command]
pub async fn remote_start_ssh_tunnel(
    host: SshHostConfig,
    tunnel: SshTunnelSpec,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ActiveSshTunnelInfo> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    state.ssh_tunnel_manager.start_tunnel(&host, tunnel)
}

#[tauri::command]
pub async fn remote_stop_ssh_tunnel(
    tunnel_id: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    state.ssh_tunnel_manager.stop_tunnel(&tunnel_id)
}

#[tauri::command]
pub async fn remote_list_ssh_tunnels(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ActiveSshTunnelInfo>> {
    state.ssh_tunnel_manager.list_active_tunnels()
}

#[tauri::command]
pub async fn remote_start_devcontainer_live(
    workspace_root: String,
    config: DevContainerConfig,
    workspace_trusted: bool,
    on_log: Channel<String>,
) -> DcResult<DevContainerRunResult> {
    let root = PathBuf::from(&workspace_root);
    require_trusted_workspace(&root)?;
    start_devcontainer_live(&root, &config, workspace_trusted, |line| {
        let _ = on_log.send(line);
    })
    .await
}

#[tauri::command]
pub async fn remote_generate_devcontainer_template(
    kind: DevContainerTemplateKind,
) -> DcResult<String> {
    Ok(generate_devcontainer_template(kind))
}

// ---------------------------------------------------------------------------
// 3. Live Kubernetes (`kubectl`) & Helm (`helm`) Explorer (`crates/dc-k8s`)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn k8s_load_kubeconfig(
    extra_prod_patterns: Option<Vec<String>>,
) -> DcResult<KubeConfigSummary> {
    let patterns = extra_prod_patterns.unwrap_or_default();
    tokio::task::spawn_blocking(move || load_default_kubeconfig(&patterns))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn k8s_list_namespaces_live(
    context: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .list_namespaces(context.as_deref())
        .await
}

#[tauri::command]
pub async fn k8s_list_pods_live(
    context: Option<String>,
    namespace: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<K8sPodInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .list_pods(context.as_deref(), &namespace)
        .await
}

#[tauri::command]
pub async fn k8s_list_workloads_live(
    context: Option<String>,
    namespace: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<K8sWorkloadInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .list_workloads(context.as_deref(), &namespace)
        .await
}

#[tauri::command]
pub async fn k8s_list_services_live(
    context: Option<String>,
    namespace: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<K8sServiceInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .list_services(context.as_deref(), &namespace)
        .await
}

#[tauri::command]
pub async fn k8s_list_secrets_live(
    context: Option<String>,
    namespace: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<K8sSecretEntry>> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .list_secrets_masked(context.as_deref(), &namespace)
        .await
}

#[tauri::command]
pub async fn k8s_list_helm_releases_live(
    context: Option<String>,
    namespace: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<HelmReleaseInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .list_helm_releases(context.as_deref(), &namespace)
        .await
}

#[tauri::command]
pub async fn k8s_get_resource_yaml_live(
    context: Option<String>,
    namespace: String,
    kind: K8sResourceKind,
    name: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(None, &state)?;
    KubectlClient::default()
        .get_resource_yaml(context.as_deref(), &namespace, kind, &name)
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn k8s_scale_workload_live(
    context: Option<String>,
    namespace: String,
    kind: K8sResourceKind,
    name: String,
    replicas: u32,
    is_production: bool,
    confirmed_prod: bool,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<K8sActionResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    KubectlClient::default()
        .scale_workload(
            context.as_deref(),
            &namespace,
            kind,
            &name,
            replicas,
            is_production,
            confirmed_prod,
        )
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn k8s_restart_workload_live(
    context: Option<String>,
    namespace: String,
    kind: K8sResourceKind,
    name: String,
    is_production: bool,
    confirmed_prod: bool,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<K8sActionResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    KubectlClient::default()
        .restart_workload(
            context.as_deref(),
            &namespace,
            kind,
            &name,
            is_production,
            confirmed_prod,
        )
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn k8s_apply_yaml_live(
    context: Option<String>,
    namespace: String,
    yaml: String,
    dry_run: bool,
    is_production: bool,
    confirmed_prod: bool,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<K8sActionResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    KubectlClient::default()
        .apply_yaml(
            context.as_deref(),
            &namespace,
            &yaml,
            dry_run,
            is_production,
            confirmed_prod,
        )
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn k8s_build_pod_exec_command(
    context: Option<String>,
    namespace: String,
    pod: String,
    container: Option<String>,
    shell: Option<String>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    build_pod_exec_argv(
        context.as_deref(),
        &namespace,
        &pod,
        container.as_deref(),
        shell.as_deref().unwrap_or("/bin/sh"),
    )
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn k8s_start_pod_logs_stream(
    stream_id: String,
    context: Option<String>,
    namespace: String,
    pod: String,
    container: Option<String>,
    previous: bool,
    follow: bool,
    tail_lines: Option<u32>,
    workspace_root: Option<String>,
    on_line: Channel<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let mut rx = state.k8s_runtime_manager.start_pod_log_stream(
        stream_id.clone(),
        context.as_deref(),
        &namespace,
        &pod,
        container.as_deref(),
        previous,
        follow,
        tail_lines.unwrap_or(200),
    )?;
    tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if on_line.send(line).is_err() {
                break;
            }
        }
    });
    Ok(stream_id)
}

#[tauri::command]
pub async fn k8s_stop_pod_logs_stream(
    stream_id: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    state.k8s_runtime_manager.stop_pod_log_stream(&stream_id)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn k8s_start_port_forward(
    id: String,
    context: Option<String>,
    namespace: String,
    resource_name: String,
    local_port: u16,
    target_port: u16,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<ActiveK8sPortForward> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    state.k8s_runtime_manager.start_port_forward(
        id,
        context.as_deref(),
        &namespace,
        &resource_name,
        local_port,
        target_port,
    )
}

#[tauri::command]
pub async fn k8s_stop_port_forward(
    id: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    state.k8s_runtime_manager.stop_port_forward(&id)
}

#[tauri::command]
pub async fn k8s_list_port_forwards(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<ActiveK8sPortForward>> {
    state.k8s_runtime_manager.list_port_forwards()
}

// ---------------------------------------------------------------------------
// 4. Persistent WebSocket Live Share (`crates/dc-collab`)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_host_start(
    host_name: String,
    bind_addr: Option<String>,
    ignore_patterns: Vec<String>,
    workspace_root: Option<String>,
    on_event: Channel<CollabLiveEvent>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabHostStartResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let bind = bind_addr
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| "127.0.0.1:0".to_string());
    let server = Arc::new(
        CollabWsServer::start(&bind, host_name, CollabSecurityPolicy::new(ignore_patterns)).await?,
    );
    let ws_url = server.ws_url();
    let snapshot = server.snapshot()?;

    let mut rx = server.subscribe_events();
    tokio::spawn(async move {
        while let Ok(evt) = rx.recv().await {
            if on_event.send(evt).is_err() {
                break;
            }
        }
    });

    let mut guard = state.collab_registry.host_server.lock().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "CollabRuntimeRegistry mutex poisoned",
        )
    })?;
    if let Some(prev) = guard.take() {
        prev.shutdown();
    }
    *guard = Some(server);

    Ok(CollabHostStartResult { ws_url, snapshot })
}

#[tauri::command]
pub async fn collab_host_stop(state: tauri::State<'_, BackendState>) -> DcResult<()> {
    let mut guard = state.collab_registry.host_server.lock().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "CollabRuntimeRegistry mutex poisoned",
        )
    })?;
    if let Some(prev) = guard.take() {
        prev.shutdown();
    }
    Ok(())
}

#[tauri::command]
pub async fn collab_get_snapshot(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Option<CollabSessionSnapshot>> {
    let host_opt = state
        .collab_registry
        .host_server
        .lock()
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })?
        .clone();
    if let Some(host) = host_opt {
        return Ok(Some(host.snapshot()?));
    }
    let guest_opt = state
        .collab_registry
        .guest_client
        .lock()
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })?
        .clone();
    Ok(guest_opt.and_then(|c| c.snapshot()))
}

#[tauri::command]
pub async fn collab_share_file(
    rel_path: String,
    content: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    let host = state.collab_registry.current_host()?;
    host.share_file(&rel_path, &content)
}

#[tauri::command]
pub async fn collab_approve_guest(
    request_id: String,
    role: ParticipantRole,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    let host = state.collab_registry.current_host()?;
    host.approve_guest(&request_id, role, None)
}

#[tauri::command]
pub async fn collab_reject_guest(
    request_id: String,
    reason: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    let host = state.collab_registry.current_host()?;
    host.reject_guest(
        &request_id,
        reason.as_deref().unwrap_or("Join request rejected by host"),
    )
}

#[tauri::command]
pub async fn collab_set_participant_role(
    participant_id: String,
    role: ParticipantRole,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    let host = state.collab_registry.current_host()?;
    host.set_participant_role(&participant_id, role, None)
}

#[tauri::command]
pub async fn collab_kick_participant(
    participant_id: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabParticipant> {
    let host = state.collab_registry.current_host()?;
    host.kick_participant(&participant_id)
}

#[tauri::command]
pub async fn collab_send_chat(
    text: String,
    code_ref: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CollabChatMessage> {
    if let Ok(host) = state.collab_registry.current_host() {
        return host.host_send_chat(text, code_ref);
    }
    let guest = state
        .collab_registry
        .guest_client
        .lock()
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })?
        .clone()
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No active Live Share session"))?;
    guest.send_chat(text.clone(), code_ref.clone())?;
    let sender = guest.participant();
    Ok(CollabChatMessage {
        id: "guest-pending".to_string(),
        sender_id: sender
            .as_ref()
            .map_or_else(|| "guest".to_string(), |p| p.id.clone()),
        sender_name: sender
            .as_ref()
            .map_or_else(|| "Guest".to_string(), |p| p.name.clone()),
        text,
        code_ref,
        timestamp_ms: 0,
    })
}

#[tauri::command]
pub async fn collab_send_ops(
    file_path: String,
    ops: Vec<CrdtOp>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    if let Ok(host) = state.collab_registry.current_host() {
        return host.host_submit_ops(&file_path, ops);
    }
    let guest = state
        .collab_registry
        .guest_client
        .lock()
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })?
        .clone()
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No active Live Share session"))?;
    guest.send_ops(&file_path, ops)
}

#[tauri::command]
pub async fn collab_update_presence(
    file_path: String,
    line: u32,
    column: u32,
    selection_end_line: Option<u32>,
    selection_end_col: Option<u32>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    if let Ok(host) = state.collab_registry.current_host() {
        return host.host_update_presence(
            file_path,
            line,
            column,
            selection_end_line,
            selection_end_col,
        );
    }
    let guest = state
        .collab_registry
        .guest_client
        .lock()
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "CollabRuntimeRegistry mutex poisoned",
            )
        })?
        .clone()
        .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No active Live Share session"))?;
    guest.send_presence(
        file_path,
        line,
        column,
        selection_end_line,
        selection_end_col,
    )
}

#[tauri::command]
pub async fn collab_spotlight_all(
    file_path: String,
    line: u32,
    column: u32,
    state: tauri::State<'_, BackendState>,
) -> DcResult<SpotlightTarget> {
    let host = state.collab_registry.current_host()?;
    host.host_spotlight(&file_path, line, column)
}

#[tauri::command]
pub async fn collab_update_ignore_pattern(
    pattern: String,
    remove: bool,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    let host = state.collab_registry.current_host()?;
    if remove {
        host.remove_ignore_pattern(&pattern)
    } else {
        host.add_ignore_pattern(pattern)
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn collab_guest_join(
    ws_url: String,
    invite_token: String,
    guest_name: String,
    fingerprint: Option<String>,
    requested_role: ParticipantRole,
    workspace_root: Option<String>,
    on_event: Channel<CollabLiveEvent>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let fp = fingerprint.unwrap_or_else(|| format!("fp-guest-{}", guest_name.trim()));
    let (client, request_id) = CollabWsClient::connect_and_request_join(
        &ws_url,
        &invite_token,
        &guest_name,
        &fp,
        requested_role,
    )
    .await?;
    let client = Arc::new(client);
    let mut rx = client.subscribe_events();
    tokio::spawn(async move {
        while let Ok(evt) = rx.recv().await {
            if on_event.send(evt).is_err() {
                break;
            }
        }
    });

    let mut guard = state.collab_registry.guest_client.lock().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "CollabRuntimeRegistry mutex poisoned",
        )
    })?;
    if let Some(prev) = guard.take() {
        prev.disconnect();
    }
    *guard = Some(client);
    Ok(request_id)
}

#[tauri::command]
pub async fn collab_guest_leave(state: tauri::State<'_, BackendState>) -> DcResult<()> {
    let mut guard = state.collab_registry.guest_client.lock().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "CollabRuntimeRegistry mutex poisoned",
        )
    })?;
    if let Some(prev) = guard.take() {
        prev.disconnect();
    }
    Ok(())
}
