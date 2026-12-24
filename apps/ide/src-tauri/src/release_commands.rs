use crate::commands::{BackendState, app_config_dir};
use dc_core::{
    CrashReportExportResult, CrashReportPreview, CrashReportSource, CrashReportStore,
    CrashReportSubmitResult, CrashReportSummary, DEFAULT_UPDATER_PUBKEY, DcError, DcErrorCode,
    DcResult, MAX_UPDATE_ARTIFACT_BYTES, RecoveryBufferEntry, RecoveryJournal, ReleaseSettings,
    ReleaseStatusSnapshot, UnsavedRestartMode, UpdateChannel, UpdateCheckOutcome,
    UpdateCheckStatus, UpdateInstallOutcome, UpdateInstallRequest, UpdateStageResult,
    VerifiedUpdateArtifact, WebViewCrashInput, check_for_update_with_options,
    current_updater_target, download_and_verify_update_artifact, evaluate_updater_policy,
    evaluate_updater_policy_async, is_newer_version, load_release_settings, save_release_settings,
    submit_scrubbed_crash_report,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Manager, State};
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

/// Resolves the update manifest candidate for staging.
///
/// In production builds (`allow_override == false`), caller-supplied manifest overrides
/// are strictly forbidden (prevents WebView SSRF/redirect to arbitrary URLs); only the
/// Rust-verified `last_check` from `updater_check` is trusted, and `is_newer_version` is
/// enforced against `current_version`.
pub(crate) fn resolve_stage_candidate(
    override_manifest: Option<UpdateCheckOutcome>,
    stored: Option<UpdateCheckOutcome>,
    current_version: &str,
    allow_override: bool,
) -> DcResult<UpdateCheckOutcome> {
    let candidate = if allow_override {
        override_manifest.or(stored)
    } else {
        if let Some(ref supplied) = override_manifest {
            let matches_stored = stored.as_ref().is_some_and(|s| {
                s.available_version == supplied.available_version
                    && s.download_url == supplied.download_url
                    && s.signature == supplied.signature
            });
            if !matches_stored {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Caller-supplied update manifests are forbidden in production builds; run updater_check first.",
                ));
            }
        }
        stored
    }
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

    let version = candidate.available_version.as_deref().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Update manifest missing target version",
        )
    })?;
    if !is_newer_version(current_version, version) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Refusing to stage update version '{version}': must be strictly newer than installed '{current_version}'."
            ),
        ));
    }
    Ok(candidate)
}

#[tauri::command]
pub async fn updater_verify_and_stage(
    manifest: Option<UpdateCheckOutcome>,
    state: State<'_, BackendState>,
) -> DcResult<UpdateStageResult> {
    let allow_override = cfg!(any(test, all(debug_assertions, feature = "desktop-e2e")));
    let candidate = resolve_stage_candidate(
        manifest,
        state.updater_runtime.last_check(),
        env!("CARGO_PKG_VERSION"),
        allow_override,
    )?;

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
    workspace_root: Option<PathBuf>,
    editors: &dc_editor_core::EditorSessionStore,
    editor_titles: &Mutex<HashMap<String, String>>,
) -> DcResult<u32> {
    let workspace_root = workspace_root.unwrap_or_else(|| config_dir.join("default-workspace"));
    let journal = RecoveryJournal::new(config_dir, &workspace_root);
    let titles = editor_titles.lock().map(|g| g.clone()).unwrap_or_default();

    let mut saved_count: u32 = 0;
    for (buffer_id, handle) in editors.snapshot_handles() {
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

/// Validates dirty-buffer protection before restarting into an installed update.
/// Returns `Ok(true)` when a Hot-Exit snapshot must be written, `Ok(false)` when safe to proceed,
/// and `Err` whenever dirty buffers remain under `AbortIfDirty` or `SavedAll`.
pub(crate) fn validate_unsaved_restart_guard(
    has_dirty: bool,
    mode: UnsavedRestartMode,
) -> DcResult<bool> {
    if !has_dirty {
        return Ok(false);
    }
    match mode {
        UnsavedRestartMode::AbortIfDirty => Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Unsaved changes detected. Confirm Save All, Hot-Exit Snapshot, or Discard before restarting.",
        )),
        UnsavedRestartMode::SavedAll => Err(DcError::new(
            DcErrorCode::InvalidInput,
            "RequiresConfirmation: unsaved changes remain after Save All (for example untitled or failed saves). Confirm Hot-Exit Snapshot or Discard before restarting.",
        )),
        UnsavedRestartMode::HotExitSnapshot => Ok(true),
        UnsavedRestartMode::DiscardConfirmed => Ok(false),
    }
}

/// The restart would drop a theme that is being edited; no snapshot saves it.
fn refuse_unsaved_colors(app: &AppHandle) -> DcResult<()> {
    if !app
        .state::<crate::theme_studio_commands::ThemeStudioState>()
        .hub
        .has_changes()
    {
        return Ok(());
    }
    Err(DcError::localized(
        DcErrorCode::InvalidInput,
        "errors.themeStudioUnsaved",
        std::collections::BTreeMap::new(),
        "The live color editor has unsaved changes. Save or discard them first.",
    ))
}

#[tauri::command]
pub async fn updater_install_and_restart(
    request: UpdateInstallRequest,
    app: AppHandle,
    state: State<'_, BackendState>,
) -> DcResult<UpdateInstallOutcome> {
    let dir = app_config_dir();
    let policy = evaluate_updater_policy_async(dir.clone(), None).await?;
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

    refuse_unsaved_colors(&app)?;

    let has_dirty = state.has_any_unsaved_changes();
    let needs_hot_exit = validate_unsaved_restart_guard(has_dirty, request.unsaved_mode)?;
    let hot_exit_saved_count = if needs_hot_exit {
        let dir_for_hot_exit = dir.clone();
        let ws_root = state.active_workspace_root();
        let editors = Arc::clone(&state.editors);
        let editor_titles = Arc::clone(&state.editor_titles);
        tokio::task::spawn_blocking(move || {
            snapshot_dirty_buffers_for_hot_exit(
                &dir_for_hot_exit,
                ws_root,
                &editors,
                &editor_titles,
            )
        })
        .await
        .map_err(join_err)??
    } else {
        0
    };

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

    if update.version != staged_ver {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Remote update version '{}' changed after staging '{}' (TOCTOU protection); re-verify before installing.",
                update.version, staged_ver
            ),
        ));
    }

    let install_error = |err: tauri_plugin_updater::Error| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to install signed update: {err}"),
        )
    };
    let package = update
        .download(|_, _| {}, || {})
        .await
        .map_err(install_error)?;
    // the download takes a while: colors may have been changed meanwhile
    refuse_unsaved_colors(&app)?;
    update.install(package).map_err(install_error)?;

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
pub async fn crash_report_submit(
    report_id: String,
    confirmed: bool,
) -> DcResult<CrashReportSubmitResult> {
    let dir = app_config_dir();
    let dir_for_settings = dir.clone();
    let settings = tokio::task::spawn_blocking(move || load_release_settings(&dir_for_settings))
        .await
        .map_err(join_err)??;
    submit_scrubbed_crash_report(
        &dir,
        &report_id,
        &settings,
        confirmed,
        is_loopback_test_mode(),
    )
    .await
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
    let crash_submit = CrashReportSubmitResult {
        report_id: "crash-1765296000000-1".to_string(),
        endpoint: "https://crash.example.org/v1/reports".to_string(),
        http_status: 202,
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
        "crashSubmit": crash_submit,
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

        let saved_count = snapshot_dirty_buffers_for_hot_exit(
            tmp.path(),
            state.active_workspace_root(),
            &state.editors,
            &state.editor_titles,
        )
        .expect("hot exit snapshot");
        assert_eq!(saved_count, 1);

        let journal = RecoveryJournal::new(tmp.path(), &ws);
        let (buffers, corrupt) = journal
            .list_recoverable_buffers_checked()
            .expect("list recovery");
        assert!(corrupt.is_empty());
        assert_eq!(buffers.len(), 1);
        assert!(buffers[0].content.contains("// unsaved edit"));
    }

    #[test]
    fn production_stage_candidate_rejects_caller_override_and_downgrade() {
        let trusted = UpdateCheckOutcome {
            status: UpdateCheckStatus::Available,
            current_version: "1.0.0".to_string(),
            available_version: Some("1.1.0".to_string()),
            channel: UpdateChannel::Stable,
            target: "darwin-aarch64".to_string(),
            release_notes: "notes".to_string(),
            pub_date: None,
            download_url: Some(
                "https://github.com/krocon/dev-commander/releases/download/v1.1.0/app.tar.gz"
                    .to_string(),
            ),
            signature: Some("sig-trusted".to_string()),
            policy: dc_core::UpdaterPolicyStatus::default(),
            message: "ok".to_string(),
        };
        let spoofed = UpdateCheckOutcome {
            download_url: Some("https://evil.example.com/payload.tar.gz".to_string()),
            ..trusted.clone()
        };

        // Production (allow_override = false) MUST reject caller-supplied foreign manifest.
        let err = resolve_stage_candidate(Some(spoofed), Some(trusted.clone()), "1.0.0", false)
            .expect_err("caller override must be rejected in production");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Production rejects downgrade or same-version replay.
        let downgrade = UpdateCheckOutcome {
            available_version: Some("1.0.0".to_string()),
            ..trusted.clone()
        };
        let err = resolve_stage_candidate(None, Some(downgrade), "1.0.0", false)
            .expect_err("same-version replay must be rejected");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Production accepts Rust-stored strictly newer check.
        let ok = resolve_stage_candidate(None, Some(trusted), "1.0.0", false)
            .expect("stored newer check is allowed");
        assert_eq!(ok.available_version.as_deref(), Some("1.1.0"));
    }

    #[test]
    fn unsaved_restart_guard_rejects_saved_all_when_dirty_buffers_remain() {
        let err = validate_unsaved_restart_guard(true, UnsavedRestartMode::SavedAll)
            .expect_err("SavedAll must fail when dirty buffers still exist");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert!(err.message.contains("RequiresConfirmation"));

        let err2 = validate_unsaved_restart_guard(true, UnsavedRestartMode::AbortIfDirty)
            .expect_err("AbortIfDirty must fail when dirty buffers exist");
        assert_eq!(err2.code, DcErrorCode::InvalidInput);

        assert!(
            validate_unsaved_restart_guard(true, UnsavedRestartMode::HotExitSnapshot)
                .expect("hot exit")
        );
        assert!(
            !validate_unsaved_restart_guard(false, UnsavedRestartMode::SavedAll)
                .expect("clean saved all")
        );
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
