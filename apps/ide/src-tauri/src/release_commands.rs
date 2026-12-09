use crate::commands::{BackendState, app_config_dir};
use dc_core::{
    CrashReportExportResult, CrashReportPreview, CrashReportSource, CrashReportStore,
    CrashReportSummary, DEFAULT_UPDATER_PUBKEY, DcError, DcErrorCode, DcResult,
    MAX_UPDATE_ARTIFACT_BYTES, RecoveryBufferEntry, RecoveryJournal, ReleaseSettings,
    ReleaseStatusSnapshot, UnsavedRestartMode, UpdateChannel, UpdateCheckOutcome,
    UpdateCheckStatus, UpdateInstallOutcome, UpdateInstallRequest, UpdateStageResult,
    VerifiedUpdateArtifact, WebViewCrashInput, check_for_update_with_options,
    current_updater_target, download_and_verify_update_artifact, evaluate_updater_policy,
    load_release_settings, save_release_settings,
};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

#[cfg(any(test, all(debug_assertions, feature = "desktop-e2e")))]
const ENV_TEST_UPDATER_ENDPOINT: &str = "DC_DESKTOP_E2E_UPDATER_ENDPOINT";
#[cfg(any(test, all(debug_assertions, feature = "desktop-e2e")))]
const ENV_TEST_UPDATER_PUBKEY: &str = "DC_DESKTOP_E2E_UPDATER_PUBKEY";

/// Holds the most recent update check and cryptographically verified staged artifact in memory.
#[derive(Default)]
pub struct UpdaterRuntimeState {
    last_check: Mutex<Option<UpdateCheckOutcome>>,
    staged: Mutex<Option<VerifiedUpdateArtifact>>,
}

impl UpdaterRuntimeState {
    pub fn store_check(&self, outcome: UpdateCheckOutcome) {
        if let Ok(mut guard) = self.last_check.lock() {
            *guard = Some(outcome);
        }
    }

    pub fn last_check(&self) -> Option<UpdateCheckOutcome> {
        self.last_check.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn store_staged(&self, artifact: VerifiedUpdateArtifact) {
        if let Ok(mut guard) = self.staged.lock() {
            *guard = Some(artifact);
        }
    }

    pub fn staged_version(&self) -> Option<String> {
        self.staged
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|a| a.version.clone()))
    }
}

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn resolve_updater_endpoint(channel: UpdateChannel) -> (String, bool) {
    #[cfg(any(test, all(debug_assertions, feature = "desktop-e2e")))]
    {
        if let Ok(override_url) = std::env::var(ENV_TEST_UPDATER_ENDPOINT) {
            let trimmed = override_url.trim();
            if !trimmed.is_empty() {
                return (trimmed.to_string(), true);
            }
        }
    }
    (channel.default_endpoint().to_string(), false)
}

fn resolve_updater_pubkey() -> String {
    #[cfg(any(test, all(debug_assertions, feature = "desktop-e2e")))]
    {
        if let Ok(override_key) = std::env::var(ENV_TEST_UPDATER_PUBKEY) {
            let trimmed = override_key.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    DEFAULT_UPDATER_PUBKEY.to_string()
}

fn is_loopback_test_mode() -> bool {
    #[cfg(any(test, all(debug_assertions, feature = "desktop-e2e")))]
    {
        std::env::var(ENV_TEST_UPDATER_ENDPOINT)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    }
    #[cfg(not(any(test, all(debug_assertions, feature = "desktop-e2e"))))]
    {
        false
    }
}

/// Installs a chained Rust panic hook once per process that scrubs paths/secrets/code,
/// atomically writes a local crash report to `<app_config_dir>/crash-reports/`,
/// mirrors a redacted error into `RotatingLogger`, and delegates to the default hook.
pub fn install_crash_panic_hook() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic_info| {
            let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "Rust panic (non-string payload)".to_string()
            };
            let location = panic_info
                .location()
                .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
                .unwrap_or_else(|| "unknown-location".to_string());
            let backtrace = std::backtrace::Backtrace::capture().to_string();
            let config_dir = app_config_dir();
            let store = CrashReportStore::new(&config_dir);
            let _ = store.record_crash(
                CrashReportSource::RustPanic,
                &format!("Rust panic at {location}: {payload}"),
                &backtrace,
                "rust-panic-hook",
                &[],
            );
            previous(panic_info);
        }));
    });
}

fn build_release_snapshot(
    config_dir: &std::path::Path,
    settings: ReleaseSettings,
) -> ReleaseStatusSnapshot {
    let policy = evaluate_updater_policy(config_dir);
    let (active_endpoint, _) = resolve_updater_endpoint(settings.update_channel);
    ReleaseStatusSnapshot {
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        platform_target: current_updater_target().to_string(),
        active_endpoint,
        settings,
        policy,
    }
}

#[tauri::command]
pub async fn release_get_settings() -> DcResult<ReleaseStatusSnapshot> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let settings = load_release_settings(&dir)?;
        Ok(build_release_snapshot(&dir, settings))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn release_save_settings(settings: ReleaseSettings) -> DcResult<ReleaseStatusSnapshot> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let saved = save_release_settings(&dir, settings)?;
        Ok(build_release_snapshot(&dir, saved))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn updater_check(
    manual: bool,
    state: State<'_, BackendState>,
) -> DcResult<UpdateCheckOutcome> {
    let dir = app_config_dir();
    let dir_for_load = dir.clone();
    let settings = tokio::task::spawn_blocking(move || load_release_settings(&dir_for_load))
        .await
        .map_err(join_err)??;
    let (endpoint, allow_loopback) = resolve_updater_endpoint(settings.update_channel);

    let outcome = check_for_update_with_options(
        &dir,
        env!("CARGO_PKG_VERSION"),
        &settings,
        manual,
        Some(&endpoint),
        None,
        allow_loopback,
        None,
    )
    .await?;

    state.updater_runtime.store_check(outcome.clone());
    Ok(outcome)
}

#[tauri::command]
pub async fn updater_verify_and_stage(
    manifest: Option<UpdateCheckOutcome>,
    state: State<'_, BackendState>,
) -> DcResult<UpdateStageResult> {
    let candidate = manifest
        .or_else(|| state.updater_runtime.last_check())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No pending update metadata available. Run Check for Updates first.",
            )
        })?;

    if candidate.status != UpdateCheckStatus::Available {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Update cannot be staged in state {:?}", candidate.status),
        ));
    }

    let version = candidate.available_version.clone().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Update manifest missing target version",
        )
    })?;
    let download_url = candidate.download_url.clone().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Update manifest missing artifact download URL",
        )
    })?;
    let signature = candidate.signature.clone().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Update manifest missing Minisign signature",
        )
    })?;

    let dir = app_config_dir();
    let pubkey = resolve_updater_pubkey();
    let allow_loopback = is_loopback_test_mode();

    let verified = download_and_verify_update_artifact(
        &dir,
        &version,
        &download_url,
        &signature,
        &pubkey,
        allow_loopback,
        MAX_UPDATE_ARTIFACT_BYTES,
        None,
    )
    .await?;

    let sha256 = verified.sha256.clone();
    let byte_length = verified.byte_length as u64;
    state.updater_runtime.store_staged(verified);

    Ok(UpdateStageResult {
        version: version.clone(),
        verified: true,
        sha256,
        byte_length,
        has_unsaved_changes: state.has_any_unsaved_changes(),
        message: format!("Verified Minisign/Ed25519 signature for Dev Commander {version}."),
    })
}

fn snapshot_dirty_buffers_for_hot_exit(
    config_dir: &std::path::Path,
    state: &BackendState,
) -> DcResult<u32> {
    let workspace_root = state
        .active_workspace_root()
        .unwrap_or_else(|| config_dir.join("default-workspace"));
    let journal = RecoveryJournal::new(config_dir, &workspace_root);
    let titles = state
        .editor_titles
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let mut saved_count: u32 = 0;
    for (buffer_id, handle) in state.editors.snapshot_handles() {
        let snapshot = {
            let Ok(session) = handle.lock() else {
                continue;
            };
            if !session.is_dirty() {
                continue;
            }
            let doc = session.document();
            let file_path = doc.path().map(|p| p.to_string_lossy().to_string());
            let title = titles
                .get(&buffer_id)
                .cloned()
                .or_else(|| {
                    doc.path()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| buffer_id.clone());
            let caret_pos = session
                .carets()
                .first()
                .map(|c| c.head)
                .unwrap_or_else(|| dc_editor_core::EditorPosition::new(1, 1));
            RecoveryBufferEntry {
                buffer_id: buffer_id.clone(),
                is_untitled: file_path.is_none(),
                file_path,
                title,
                content: doc.rope().to_string(),
                encoding: format!("{:?}", session.encoding()),
                cursor_line: caret_pos.line,
                cursor_col: caret_pos.column,
                saved_at_ms: 0,
                content_sha256: String::new(),
            }
        };
        journal.save_dirty_buffer(snapshot)?;
        saved_count = saved_count.saturating_add(1);
    }
    Ok(saved_count)
}

#[tauri::command]
pub async fn updater_install_and_restart(
    request: UpdateInstallRequest,
    app: AppHandle,
    state: State<'_, BackendState>,
) -> DcResult<UpdateInstallOutcome> {
    let dir = app_config_dir();
    let policy = evaluate_updater_policy(&dir);
    if policy.disabled {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            policy
                .reason
                .unwrap_or_else(|| "Auto-updater is disabled by enterprise policy.".to_string()),
        ));
    }

    let staged_ver = state.updater_runtime.staged_version().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "No cryptographically verified update is staged. Verify the update before installing.",
        )
    })?;
    if staged_ver != request.version {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Staged update version '{staged_ver}' does not match requested '{}'",
                request.version
            ),
        ));
    }

    let has_dirty = state.has_any_unsaved_changes();
    let mut hot_exit_saved_count = 0u32;
    if has_dirty {
        match request.unsaved_mode {
            UnsavedRestartMode::AbortIfDirty => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Unsaved changes detected. Confirm Save All, Hot-Exit Snapshot, or Discard before restarting.",
                ));
            }
            UnsavedRestartMode::HotExitSnapshot => {
                hot_exit_saved_count = snapshot_dirty_buffers_for_hot_exit(&dir, &state)?;
            }
            UnsavedRestartMode::DiscardConfirmed | UnsavedRestartMode::SavedAll => {}
        }
    }

    // In loopback desktop-e2e / test mode, stop before replacing the debug binary on disk.
    if is_loopback_test_mode() {
        return Ok(UpdateInstallOutcome {
            installed: true,
            restarted: false,
            hot_exit_saved_count,
            version: staged_ver.clone(),
            message: format!(
                "Verified update {staged_ver} passed signature & dirty-buffer checks (test mode; restart deferred)."
            ),
        });
    }

    // Production path: delegate actual binary replacement & restart to official `tauri-plugin-updater`.
    let dir_for_settings = dir.clone();
    let settings = tokio::task::spawn_blocking(move || load_release_settings(&dir_for_settings))
        .await
        .map_err(join_err)??;
    let (endpoint_str, _) = resolve_updater_endpoint(settings.update_channel);
    let endpoint_url = url::Url::parse(&endpoint_str).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid updater endpoint URL: {err}"),
        )
    })?;
    let pubkey = resolve_updater_pubkey();

    use tauri_plugin_updater::UpdaterExt;
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint_url])
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to configure updater endpoint: {err}"),
            )
        })?
        .pubkey(pubkey)
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to initialize Tauri updater: {err}"),
            )
        })?;

    let update = updater
        .check()
        .await
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Updater check failed: {err}")))?
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                "No signed update package found on remote channel",
            )
        })?;

    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to install signed update: {err}"),
            )
        })?;

    state.allow_close.store(true, Ordering::SeqCst);
    app.restart();
}

#[tauri::command]
pub async fn crash_report_record_webview_error(
    input: WebViewCrashInput,
    state: State<'_, BackendState>,
) -> DcResult<CrashReportSummary> {
    let dir = app_config_dir();
    let ws_root = state
        .active_workspace_root()
        .map(|p| p.to_string_lossy().to_string());
    tokio::task::spawn_blocking(move || {
        let store = CrashReportStore::new(&dir);
        let roots: Vec<&str> = ws_root.as_deref().into_iter().collect();
        let record = store.record_crash(
            input.source,
            &input.message,
            &input.stack,
            &input.context,
            &roots,
        )?;
        Ok(CrashReportSummary::from(&record))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn crash_report_list() -> DcResult<Vec<CrashReportSummary>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || CrashReportStore::new(&dir).list_summaries())
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn crash_report_preview(report_id: String) -> DcResult<CrashReportPreview> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || CrashReportStore::new(&dir).preview_report(&report_id))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn crash_report_export(
    report_id: String,
    use_native_dialog: bool,
    app: AppHandle,
) -> DcResult<CrashReportExportResult> {
    let dir = app_config_dir();
    let destination: Option<PathBuf> = if use_native_dialog {
        let default_name = format!("{report_id}.json");
        let chosen = tokio::task::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("Export Scrubbed Crash Report")
                .set_file_name(&default_name)
                .add_filter("JSON Crash Report", &["json"])
                .blocking_save_file()
        })
        .await
        .map_err(join_err)?;

        let Some(file_path) = chosen else {
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                "Crash report export cancelled by user",
            ));
        };
        let path_buf = file_path.into_path().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidPath,
                format!("Unsupported save destination: {err}"),
            )
        })?;
        Some(path_buf)
    } else {
        None
    };

    tokio::task::spawn_blocking(move || {
        CrashReportStore::new(&dir).export_report(&report_id, destination.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn crash_report_delete(report_id: String) -> DcResult<bool> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || CrashReportStore::new(&dir).delete_report(&report_id))
        .await
        .map_err(join_err)?
}

/// Real Rust `serde_json` fixture payload for `export_ipc_types` contract tests.
pub fn build_release_ipc_fixture() -> serde_json::Value {
    let settings = ReleaseSettings::default();
    let status = ReleaseStatusSnapshot {
        current_version: "1.0.0".to_string(),
        platform_target: "darwin-aarch64".to_string(),
        active_endpoint: dc_core::STABLE_UPDATER_ENDPOINT.to_string(),
        settings: settings.clone(),
        policy: dc_core::UpdaterPolicyStatus::default(),
    };
    let check_outcome = UpdateCheckOutcome {
        status: UpdateCheckStatus::Available,
        current_version: "1.0.0".to_string(),
        available_version: Some("1.1.0".to_string()),
        channel: UpdateChannel::Stable,
        target: "darwin-aarch64".to_string(),
        release_notes: "## [1.1.0]\n- Signed release".to_string(),
        pub_date: Some("2026-12-09T16:00:00Z".to_string()),
        download_url: Some(
            "https://github.com/krocon/dev-commander/releases/download/v1.1.0/Dev.Commander_1.1.0_universal.app.tar.gz"
                .to_string(),
        ),
        signature: Some("dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Q=".to_string()),
        policy: dc_core::UpdaterPolicyStatus::default(),
        message: "Dev Commander 1.1.0 is available.".to_string(),
    };
    let stage_result = UpdateStageResult {
        version: "1.1.0".to_string(),
        verified: true,
        sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string(),
        byte_length: 1024,
        has_unsaved_changes: false,
        message: "Verified Minisign/Ed25519 signature for Dev Commander 1.1.0.".to_string(),
    };
    let install_request = UpdateInstallRequest {
        version: "1.1.0".to_string(),
        unsaved_mode: UnsavedRestartMode::HotExitSnapshot,
    };
    let install_outcome = UpdateInstallOutcome {
        installed: true,
        restarted: false,
        hot_exit_saved_count: 1,
        version: "1.1.0".to_string(),
        message: "Update installed.".to_string(),
    };
    let crash_summary = CrashReportSummary {
        id: "crash-1765296000000-1".to_string(),
        created_at_ms: 1765296000000,
        source: CrashReportSource::WebViewError,
        app_version: "1.0.0".to_string(),
        summary: "TypeError at <WORKSPACE>/src/app.ts".to_string(),
        redaction_count: 2,
        exported: false,
    };
    let crash_preview = CrashReportPreview {
        summary: crash_summary.clone(),
        scrubbed_json: "{\"id\":\"crash-1765296000000-1\"}".to_string(),
        scrubbed_fields: vec!["Home directories (<HOME>)".to_string()],
    };
    let crash_export = CrashReportExportResult {
        report_id: "crash-1765296000000-1".to_string(),
        export_path: "<HOME>/crash-exports/crash-1765296000000-1.json".to_string(),
        byte_length: 128,
        scrubbed_json: "{\"id\":\"crash-1765296000000-1\"}".to_string(),
    };
    serde_json::json!({
        "statusSnapshot": status,
        "checkOutcome": check_outcome,
        "stageResult": stage_result,
        "installRequest": install_request,
        "installOutcome": install_outcome,
        "crashSummary": crash_summary,
        "crashPreview": crash_preview,
        "crashExport": crash_export,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trust::TestTrustDirGuard;
    use tempfile::TempDir;

    #[test]
    fn hot_exit_snapshot_persists_dirty_editor_buffers_into_recovery_journal() {
        let tmp = TempDir::new().expect("tempdir");
        let _guard = TestTrustDirGuard::new(tmp.path());
        let state = BackendState::default();
        let ws = tmp.path().join("workspace");
        std::fs::create_dir_all(&ws).expect("ws dir");
        state.set_active_workspace_root(Some(ws.clone()));

        let mut session = dc_editor_core::EditorSession::from_text("const a = 1;\n");
        session.apply_batch_edits(
            &[dc_editor_core::BatchTextEdit {
                start: dc_editor_core::EditorPosition::new(1, 1),
                end: dc_editor_core::EditorPosition::new(1, 1),
                new_text: "// unsaved edit\n".to_string(),
                utf16_columns: false,
            }],
            Some(0),
        );
        assert!(session.is_dirty());
        state
            .editors
            .insert("buf-dirty-1".to_string(), session)
            .expect("insert session");

        let saved_count =
            snapshot_dirty_buffers_for_hot_exit(tmp.path(), &state).expect("hot exit snapshot");
        assert_eq!(saved_count, 1);

        let journal = RecoveryJournal::new(tmp.path(), &ws);
        let (buffers, corrupt) = journal
            .list_recoverable_buffers_checked()
            .expect("list recovery");
        assert!(corrupt.is_empty());
        assert_eq!(buffers.len(), 1);
        assert!(buffers[0].content.contains("// unsaved edit"));
    }

    #[tokio::test]
    async fn release_settings_and_crash_commands_persist_in_isolated_config_dir() {
        let tmp = TempDir::new().expect("tempdir");
        let _guard = TestTrustDirGuard::new(tmp.path());

        let initial = release_get_settings().await.expect("get settings");
        assert_eq!(initial.current_version, env!("CARGO_PKG_VERSION"));
        assert!(!initial.settings.crash_reporting_opt_in);
        assert!(!initial.settings.usage_telemetry_opt_in);

        let updated = release_save_settings(ReleaseSettings {
            auto_update_enabled: false,
            update_channel: UpdateChannel::Beta,
            crash_reporting_opt_in: false,
            usage_telemetry_opt_in: false,
            crash_report_endpoint: None,
        })
        .await
        .expect("save settings");
        assert!(!updated.settings.auto_update_enabled);
        assert_eq!(updated.settings.update_channel, UpdateChannel::Beta);

        let store = CrashReportStore::new(tmp.path());
        let rec = store
            .record_crash(
                CrashReportSource::WebViewError,
                "Boom at /Users/tester/secret/file.ts sk-ant-1234567890abcdef",
                "stack",
                "webview",
                &["/Users/tester/secret"],
            )
            .expect("record");

        let list = crash_report_list().await.expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, rec.id);

        let preview = crash_report_preview(rec.id.clone()).await.expect("preview");
        assert!(!preview.scrubbed_json.contains("tester"));
        assert!(!preview.scrubbed_json.contains("sk-ant-123456"));

        assert!(crash_report_delete(rec.id).await.expect("delete"));
        assert!(crash_report_list().await.expect("list empty").is_empty());
    }
}
