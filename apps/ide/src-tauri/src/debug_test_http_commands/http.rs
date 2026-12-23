use super::join_err;
use crate::commands::app_config_dir;
use dc_core::DcResult;
use dc_http::{HISTORY_FILE_NAME, HttpEnvConfig, HttpHistoryStore, load_env_config};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Prompt 053-C: Native HTTP Client Commands (Environments, History, Cookie Jar)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn http_list_environments(base_dir: Option<String>) -> DcResult<HttpEnvConfig> {
    let dir = base_dir
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    tokio::task::spawn_blocking(move || load_env_config(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn http_clear_history() -> DcResult<()> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        store.clear()
    })
    .await
    .map_err(join_err)?
}
