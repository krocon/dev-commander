//! Tauri IPC commands for real Remote Workspaces (SSH, Dev Containers, WSL, and DirectStdio).
//!
//! Every subprocess-, connect-, bootstrap-, browse-, and port-forward command enforces
//! Workspace Trust (`remote://<scheme>/<authority>/<path>`) before spawning any external tool.
//! Zero commands accept a caller-supplied `config_dir` parameter.

use crate::commands::{BackendState, app_config_dir};
use crate::remote_routing::new_session_tunnel_manager;
use crate::trust::require_trusted_workspace;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_remote::{
    RemoteBootstrapReport, RemoteConnectRequest, RemoteConnectionStatusDto, RemoteDirEntry,
    RemoteLifecycleEvent, RemotePortForwardInfo, RemoteRecentProject, RemoteReconnectResult,
    RemoteTargetSpec, WslDistroInfo, bootstrap_remote_server, build_docker_exec_argv,
    build_ssh_exec_argv, build_wsl_exec_argv, discover_devcontainers, list_wsl_distros_live,
    load_recent_remote_projects, remove_recent_remote_project, shell_single_quote,
    start_devcontainer_live, validate_remote_path,
};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tauri::State;
use tauri::ipc::Channel;
use tokio::process::Command;
use tokio::sync::broadcast;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

#[tauri::command]
pub async fn remote_connection_status(
    state: State<'_, BackendState>,
) -> DcResult<RemoteConnectionStatusDto> {
    Ok(state.connection.status_dto())
}

#[tauri::command]
pub async fn remote_subscribe_events(
    on_event: Channel<RemoteLifecycleEvent>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let initial = state.connection.status_dto();
    let _ = on_event.send(RemoteLifecycleEvent::StateChanged { status: initial });
    let mut rx = state.connection.subscribe_lifecycle();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if on_event.send(ev).is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn remote_list_recent_projects() -> DcResult<Vec<RemoteRecentProject>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_recent_remote_projects(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn remote_remove_recent_project(
    project_id: String,
) -> DcResult<Vec<RemoteRecentProject>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || remove_recent_remote_project(&dir, &project_id))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn remote_list_wsl_distros() -> DcResult<Vec<WslDistroInfo>> {
    list_wsl_distros_live().await
}

#[tauri::command]
pub async fn remote_bootstrap_server(
    target: RemoteTargetSpec,
    remote_path: String,
    force_upgrade: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<RemoteBootstrapReport> {
    let normalized = validate_remote_path(&remote_path)?;
    let trust_uri = target.trust_uri(&normalized)?;
    let check_uri = trust_uri.clone();
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&check_uri)))
        .await
        .map_err(join_err)??;

    let dir = app_config_dir();
    let conn = state.connection.clone();
    bootstrap_remote_server(
        &target,
        &dir,
        force_upgrade.unwrap_or(false),
        |stage, msg| {
            conn.emit_lifecycle(RemoteLifecycleEvent::BootstrapProgress {
                stage: stage.to_string(),
                message: msg,
            });
        },
    )
    .await
}

#[tauri::command]
pub async fn remote_connect_workspace(
    mut request: RemoteConnectRequest,
    state: State<'_, BackendState>,
) -> DcResult<RemoteConnectionStatusDto> {
    let normalized = validate_remote_path(&request.remote_path)?;
    let trust_uri = request.target.trust_uri(&normalized)?;
    let check_uri = trust_uri.clone();
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&check_uri)))
        .await
        .map_err(join_err)??;

    // Hoch-7: If connecting to a Dev Container whose container is not started yet,
    // trust-check the local workspace root and start it via `start_devcontainer_live`.
    if let RemoteTargetSpec::DevContainer {
        ref name,
        ref mut container_id,
        ref config_path,
        ref local_workspace_root,
        ..
    } = request.target
        && container_id
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
    {
        let local_root = local_workspace_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| state.active_workspace_root())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Dev Container requires an active local workspace or running containerId",
                )
            })?;
        let root_for_check = local_root.clone();
        let wanted_name = name.clone();
        let wanted_cfg = config_path.clone();
        let config =
            tokio::task::spawn_blocking(move || -> DcResult<dc_remote::DevContainerConfig> {
                require_trusted_workspace(&root_for_check)?;
                let configs = discover_devcontainers(&root_for_check)?;
                configs
                    .into_iter()
                    .find(|c| {
                        wanted_cfg
                            .as_deref()
                            .is_some_and(|p| c.source_path.as_deref() == Some(p))
                            || c.name.eq_ignore_ascii_case(&wanted_name)
                    })
                    .ok_or_else(|| {
                        DcError::new(
                            DcErrorCode::NotFound,
                            format!("Dev Container configuration '{wanted_name}' not found"),
                        )
                    })
            })
            .await
            .map_err(join_err)??;

        let conn_for_log = state.connection.clone();
        let started = start_devcontainer_live(&local_root, &config, true, |line| {
            conn_for_log.emit_lifecycle(RemoteLifecycleEvent::BootstrapProgress {
                stage: "devcontainer".to_string(),
                message: line,
            });
        })
        .await?;
        let cid = started.container_id.ok_or_else(|| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Dev Container '{}' started without returning a containerId",
                    config.name
                ),
            )
        })?;
        *container_id = Some(cid);
        apply_devcontainer_post_start_workspace_folder(
            &mut request.remote_path,
            config.workspace_folder.as_deref(),
        );
    }

    // Hoch-A: Re-validate and re-check Workspace Trust on the final target + remote_path
    // after any Dev Container auto-start or workspace_folder rewrite (never bypass explicit restrictions!).
    verify_final_remote_connect_trust(&request.target, &request.remote_path).await?;

    let dir = app_config_dir();
    state
        .connection
        .connect_remote(request, &dir, true, new_session_tunnel_manager())
        .await
}

pub(crate) fn apply_devcontainer_post_start_workspace_folder(
    remote_path: &mut String,
    workspace_folder: Option<&str>,
) {
    if (remote_path.trim().is_empty() || remote_path.trim() == "/")
        && let Some(folder) = workspace_folder.map(str::trim).filter(|s| !s.is_empty())
    {
        *remote_path = folder.to_string();
    }
}

pub(crate) async fn verify_final_remote_connect_trust(
    target: &RemoteTargetSpec,
    remote_path: &str,
) -> DcResult<String> {
    let final_normalized = validate_remote_path(remote_path)?;
    let final_trust_uri = target.trust_uri(&final_normalized)?;
    let uri_for_check = final_trust_uri.clone();
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&uri_for_check)))
        .await
        .map_err(join_err)??;
    Ok(final_trust_uri)
}

#[tauri::command]
pub async fn remote_disconnect_workspace(
    state: State<'_, BackendState>,
) -> DcResult<RemoteConnectionStatusDto> {
    Ok(state.connection.disconnect_remote().await)
}

#[tauri::command]
pub async fn remote_reconnect_workspace(
    state: State<'_, BackendState>,
) -> DcResult<RemoteReconnectResult> {
    let Some(trust_uri) = state.connection.active_remote_trust_uri() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No remote workspace session is active",
        ));
    };
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&trust_uri)))
        .await
        .map_err(join_err)??;
    let dir = app_config_dir();
    state.connection.reconnect_active_remote(&dir).await
}

#[tauri::command]
pub async fn remote_browse_host_dirs(
    target: RemoteTargetSpec,
    path: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<RemoteDirEntry>> {
    let raw_path = path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
        .to_string();
    let check_path = if raw_path == "~" {
        "/".to_string()
    } else {
        validate_remote_path(&raw_path)?
    };
    let trust_uri = target.trust_uri(&check_path)?;
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&trust_uri)))
        .await
        .map_err(join_err)??;

    // Fast path: if already connected to the same target authority, ask dc-server directly!
    if let Some(sess) = state.connection.active_session()
        && sess.target().authority() == target.authority()
        && let Ok(client) = sess.active_client().await
        && let Ok(entries) = client
            .request::<Vec<RemoteDirEntry>>("sys.list_dirs", json!({ "path": raw_path }))
            .await
    {
        return Ok(entries);
    }

    match target {
        RemoteTargetSpec::DirectStdio { .. } => {
            let p = raw_path.clone();
            tokio::task::spawn_blocking(move || list_local_dir_entries(&p))
                .await
                .map_err(join_err)?
        }
        RemoteTargetSpec::Ssh {
            host_alias,
            host_name,
            user,
            port,
            identity_file,
            proxy_jump,
            forward_agent,
            ssh_config_file,
            ..
        } => {
            let cmd = build_remote_ls_shell_script(&raw_path);
            let argv = build_ssh_exec_argv(
                &host_alias,
                host_name.as_deref(),
                user.as_deref(),
                port,
                identity_file.as_deref(),
                proxy_jump.as_deref(),
                forward_agent,
                ssh_config_file.as_deref(),
                &cmd,
            )?;
            run_remote_dir_listing_argv(&argv).await
        }
        RemoteTargetSpec::DevContainer {
            container_id,
            remote_user,
            ..
        } => {
            let cid = container_id.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Dev Container must be running (containerId required) before browsing folders",
                )
            })?;
            let cmd = build_remote_ls_shell_script(&raw_path);
            let args = vec!["sh".to_string(), "-c".to_string(), cmd];
            let argv = build_docker_exec_argv(&cid, remote_user.as_deref(), None, &args)?;
            run_remote_dir_listing_argv(&argv).await
        }
        RemoteTargetSpec::Wsl { distro, user, .. } => {
            let cmd = build_remote_ls_shell_script(&raw_path);
            let args = vec!["sh".to_string(), "-c".to_string(), cmd];
            let argv = build_wsl_exec_argv(&distro, user.as_deref(), &args)?;
            run_remote_dir_listing_argv(&argv).await
        }
    }
}

#[tauri::command]
pub async fn remote_list_forwarded_ports(
    state: State<'_, BackendState>,
) -> DcResult<Vec<RemotePortForwardInfo>> {
    Ok(state.connection.list_forwarded_ports())
}

#[tauri::command]
pub async fn remote_forward_port(
    remote_port: u16,
    local_port: Option<u16>,
    process_name: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<RemotePortForwardInfo> {
    let Some(sess) = state.connection.active_session() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Connect to a remote workspace before forwarding ports",
        ));
    };
    let trust_uri = sess.trust_uri();
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&trust_uri)))
        .await
        .map_err(join_err)??;
    let target = sess.target();
    let pf = sess.port_forwards();
    let client_opt = sess.active_client().await.ok();
    let proc_label = process_name.unwrap_or_else(|| "manual-forward".to_string());
    let info = pf
        .forward_port_async(
            &target,
            client_opt,
            remote_port,
            local_port,
            &proc_label,
            false,
        )
        .await?;
    state
        .connection
        .emit_lifecycle(RemoteLifecycleEvent::PortsUpdated {
            ports: sess.port_forwards().list_forwards(),
        });
    Ok(info)
}

#[tauri::command]
pub async fn remote_stop_forwarded_port(
    remote_port: u16,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let Some(sess) = state.connection.active_session() else {
        return Ok(false);
    };
    let pf = sess.port_forwards();
    let stopped = tokio::task::spawn_blocking(move || pf.stop_forward(remote_port))
        .await
        .map_err(join_err)??;
    state
        .connection
        .emit_lifecycle(RemoteLifecycleEvent::PortsUpdated {
            ports: sess.port_forwards().list_forwards(),
        });
    Ok(stopped)
}

fn build_remote_ls_shell_script(raw_path: &str) -> String {
    let target_expr = if raw_path == "~" {
        "\"$HOME\"".to_string()
    } else {
        shell_single_quote(raw_path)
    };
    format!(
        "d={target_expr}; cd \"$d\" 2>/dev/null || exit 1; cur=$(pwd); for f in \"$cur\"/*; do [ -e \"$f\" ] || continue; b=$(basename \"$f\"); if [ -d \"$f\" ]; then printf 'D\\t%s\\t%s\\n' \"$b\" \"$f\"; else printf 'F\\t%s\\t%s\\n' \"$b\" \"$f\"; fi; done"
    )
}

async fn run_remote_dir_listing_argv(argv: &[String]) -> DcResult<Vec<RemoteDirEntry>> {
    if argv.is_empty() {
        return Ok(Vec::new());
    }
    let out = tokio::time::timeout(
        Duration::from_secs(15),
        Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| DcError::new(DcErrorCode::IoError, "Timed out browsing remote directory"))?
    .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Remote browse failed: {err}")))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(DcError::new(
            DcErrorCode::IoError,
            if stderr.is_empty() {
                "Remote directory does not exist or is not accessible".to_string()
            } else {
                stderr
            },
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 3 {
            entries.push(RemoteDirEntry {
                is_dir: parts[0] == "D",
                name: parts[1].to_string(),
                path: parts[2].to_string(),
                size_bytes: 0,
            });
        }
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    Ok(entries)
}

fn list_local_dir_entries(raw_path: &str) -> DcResult<Vec<RemoteDirEntry>> {
    let target = if raw_path == "~" {
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("/"))
    } else {
        std::path::PathBuf::from(raw_path)
    };
    let rd = std::fs::read_dir(&target).map_err(|err| DcError::from_io(err, &target))?;
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let path = entry.path();
        out.push(RemoteDirEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            is_dir: meta.is_dir(),
            size_bytes: if meta.is_dir() { 0 } else { meta.len() },
        });
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// Appends Prompt 026 `dc-remote` TypeScript declarations into `export_ipc_types` cleanly.
pub fn remote_ipc_ts_declarations() -> Vec<(String, String)> {
    use ts_rs::TS;
    let cfg = ts_rs::Config::default();
    vec![
        (
            "RemoteTargetKind".to_string(),
            dc_remote::RemoteTargetKind::decl(&cfg),
        ),
        (
            "RemoteConnectionPhase".to_string(),
            dc_remote::RemoteConnectionPhase::decl(&cfg),
        ),
        (
            "RemoteTargetSpec".to_string(),
            dc_remote::RemoteTargetSpec::decl(&cfg),
        ),
        (
            "RemoteConnectRequest".to_string(),
            dc_remote::RemoteConnectRequest::decl(&cfg),
        ),
        (
            "RemoteConnectionStatusDto".to_string(),
            dc_remote::RemoteConnectionStatusDto::decl(&cfg),
        ),
        (
            "RemoteDirEntry".to_string(),
            dc_remote::RemoteDirEntry::decl(&cfg),
        ),
        (
            "RemoteRecentProject".to_string(),
            dc_remote::RemoteRecentProject::decl(&cfg),
        ),
        (
            "RemotePortForwardInfo".to_string(),
            dc_remote::RemotePortForwardInfo::decl(&cfg),
        ),
        (
            "RemoteBootstrapReport".to_string(),
            dc_remote::RemoteBootstrapReport::decl(&cfg),
        ),
        (
            "RemoteDirtyBufferSnapshot".to_string(),
            dc_remote::RemoteDirtyBufferSnapshot::decl(&cfg),
        ),
        (
            "RemoteReconnectResult".to_string(),
            dc_remote::RemoteReconnectResult::decl(&cfg),
        ),
        (
            "WslDistroInfo".to_string(),
            dc_remote::WslDistroInfo::decl(&cfg),
        ),
        (
            "RemoteLifecycleEvent".to_string(),
            dc_remote::RemoteLifecycleEvent::decl(&cfg),
        ),
    ]
}

/// Returns golden JSON fixture values for `ipc-contract-generated.spec.ts` validation.
pub fn remote_ipc_golden_fixtures() -> Value {
    json!({
        "remoteConnectionStatus": RemoteConnectionStatusDto::local(),
        "remoteBootstrapReport": RemoteBootstrapReport {
            target_platform: "linux-x86_64".to_string(),
            remote_binary_path: "$HOME/.dev-commander/remote-server/1.0.0/dc-server".to_string(),
            client_version: dc_remote::REMOTE_SERVER_VERSION.to_string(),
            server_version: dc_remote::REMOTE_SERVER_VERSION.to_string(),
            sha256: "a".repeat(64),
            uploaded: true,
            upgraded_from_version: None,
        },
        "remoteReconnectResult": RemoteReconnectResult {
            status: RemoteConnectionStatusDto::local(),
            restored_buffers: 1,
            restored_buffer_paths: vec!["src/main.ts".to_string()],
            restored_ports: 1,
            upgraded_from_version: None,
        },
        "wslDistro": WslDistroInfo {
            name: "Ubuntu-24.04".to_string(),
            state: "Running".to_string(),
            wsl_version: 2,
            is_default: true,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trust::require_trusted_workspace;

    #[test]
    fn remote_trust_uri_is_denied_until_explicitly_trusted_in_isolated_store() {
        let tmp = tempfile::TempDir::new().expect("tmp");
        let target = RemoteTargetSpec::Ssh {
            host_alias: "prod-box".to_string(),
            host_name: None,
            user: Some("deploy".to_string()),
            port: None,
            identity_file: None,
            proxy_jump: None,
            forward_agent: false,
            ssh_config_file: None,
            remote_server_path: None,
        };
        let uri = target.trust_uri("/srv/app").expect("trust uri");
        assert_eq!(uri, "remote://ssh/prod-box/srv/app");

        // Untrusted remote URI MUST fail closed!
        let err = dc_core::require_trusted_workspace_in(tmp.path(), Path::new(&uri))
            .expect_err("untrusted remote URI must be denied");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Trusting the remote URI allows exact & child paths, still blocks sibling hosts
        dc_core::trust_folder(tmp.path(), Path::new(&uri)).expect("trust remote uri");
        assert!(dc_core::require_trusted_workspace_in(tmp.path(), Path::new(&uri)).is_ok());
        assert!(
            dc_core::require_trusted_workspace_in(
                tmp.path(),
                Path::new("remote://ssh/prod-box/srv/app/sub")
            )
            .is_ok()
        );
        let other = dc_core::require_trusted_workspace_in(
            tmp.path(),
            Path::new("remote://ssh/other-host/srv/app"),
        )
        .expect_err("different host must stay untrusted");
        assert_eq!(other.code, DcErrorCode::PermissionDenied);

        // Sanity check default trust store fails closed for nonexistent synthetic remote URI
        assert!(require_trusted_workspace(Path::new("remote://ssh/__untrusted_test__/x")).is_err());
    }
}
