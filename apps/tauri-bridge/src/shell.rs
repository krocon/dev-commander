//! Shared `dc-shell` PTY Tauri commands for the standalone Shell Console app.

use crate::{StandaloneBridgeState, is_workspace_trusted, join_err, require_trusted_workspace};
use dc_core::DcResult;
use dc_shell::{
    CustomProfileSpec, ShellOutputChunk, ShellProfile, ShellSessionInfo, ShellSignal,
    SpawnShellRequest,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn detect_shell_profiles(
    custom_profiles: Option<Vec<CustomProfileSpec>>,
    workspace_root: Option<String>,
) -> DcResult<Vec<ShellProfile>> {
    let specs = custom_profiles.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        if specs.is_empty() {
            return dc_shell::detect_profiles();
        }
        let trusted = workspace_root
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|root| is_workspace_trusted(Path::new(root)))
            .unwrap_or(false);
        dc_shell::detect_profiles_for_workspace(&specs, trusted)
    })
    .await
    .map_err(join_err)
}

#[tauri::command]
pub async fn shell_spawn_session(
    request: SpawnShellRequest,
    on_chunk: Channel<ShellOutputChunk>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ShellSessionInfo> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || {
        let cwd_check = request
            .cwd
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_default();
        require_trusted_workspace(&cwd_check)?;
        pty.spawn_session(request, move |chunk| {
            let _ = on_chunk.send(chunk);
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn shell_write_input(
    session_id: String,
    data: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.write_input(&session_id, data.as_bytes()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn shell_resize(
    session_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.resize(&session_id, cols, rows))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn shell_signal(
    session_id: String,
    signal: ShellSignal,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.send_signal(&session_id, signal))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn shell_close_session(
    session_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Option<i32>> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.close_session(&session_id))
        .await
        .map_err(join_err)?
}
