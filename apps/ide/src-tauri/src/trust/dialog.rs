use dc_core::{DcError, DcErrorCode, DcResult, canonical_display_path};
use std::path::Path;
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// Presents a native OS confirmation dialog outside the WebView before persisting Workspace Trust.
///
/// The WebView cannot programmatically accept or dismiss this native modal dialog.
pub(crate) async fn confirm_trust_folder_natively(
    app: &tauri::AppHandle,
    folder: &Path,
) -> DcResult<()> {
    if folder.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Workspace trust path must not be empty",
        ));
    }

    let display_path = canonical_display_path(folder);
    let message = format!(
        "Do you trust the authors of the files in this folder?\n\n\
         {display_path}\n\n\
         Trusting this folder enables terminals, build/test tasks, language servers, debuggers, \
         extensions, Docker/Kubernetes/SSH commands, and AI agent actions for this workspace."
    );

    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app
        .dialog()
        .message(message)
        .title("Confirm Workspace Trust - Dev Commander")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Trust Folder".to_string(),
            "Keep Restricted".to_string(),
        ));

    if let Some(main_window) = app.get_webview_window("main") {
        builder = builder.parent(&main_window);
    }

    builder.show(move |confirmed| {
        let _ = tx.send(confirmed);
    });

    let confirmed = rx.await.unwrap_or(false);
    if !confirmed {
        return Err(DcError::with_path(
            DcErrorCode::Cancelled,
            "Workspace trust confirmation was cancelled by the user.",
            folder,
        ));
    }
    Ok(())
}
