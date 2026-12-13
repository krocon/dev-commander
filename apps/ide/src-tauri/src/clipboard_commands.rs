//! Native system clipboard access for the IDE WebView (`clipboard_*` commands).
//!
//! Why native: WebKitGTK (Linux) rejects `navigator.clipboard.writeText` once the user gesture
//! is consumed by an `await` (for example `Copy GitHub Link`, which first asks Rust for the
//! link). The official `tauri-plugin-clipboard-manager` is used from Rust only; none of its own
//! commands is granted to any WebView (`capabilities/*.json` carry no `clipboard-manager:*`
//! permission), so the WebView reaches the clipboard exclusively through the commands below.
//!
//! Trust model (`scripts/check-ipc-wiring.mjs`, `SYSTEM_CLIPBOARD_COMMANDS`): the system
//! clipboard is not workspace content, so these commands are not Workspace-Trust gated (copying
//! a link must also work in Restricted Mode). Writing does overwrite the user's clipboard, so
//! every command checks its size limit in Rust before the clipboard is touched, and only the
//! local main IDE window may call it (`permissions/main-ide.toml`).
//!
//! Prompt 036 adds the read path (`clipboard_read_text`) next to the write path in this file.

use std::borrow::Cow;
use std::collections::BTreeMap;

use dc_core::{DcError, DcErrorCode, DcResult};
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

/// Largest text `clipboard_write_text` puts on the system clipboard (1 MiB of UTF-8).
///
/// Hosting links, paths and references are a few KiB at most; 1 MiB leaves ample room for
/// copied snippets while keeping multi-megabyte payloads off the IPC boundary (architecture
/// rule 1). Larger text is rejected with `errors.clipboard.tooLarge`, never truncated.
pub const MAX_CLIPBOARD_WRITE_BYTES: usize = 1024 * 1024;

/// Rejects empty text and text above [`MAX_CLIPBOARD_WRITE_BYTES`] before the clipboard is
/// touched: an empty write would silently wipe the user's clipboard.
pub(crate) fn check_clipboard_write_text(text: &str) -> DcResult<()> {
    if text.is_empty() {
        return Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.clipboard.empty",
            BTreeMap::new(),
            "There is no text to copy.",
        ));
    }
    if text.len() > MAX_CLIPBOARD_WRITE_BYTES {
        let mut params = BTreeMap::new();
        params.insert("size".to_string(), text.len().to_string());
        params.insert("limit".to_string(), MAX_CLIPBOARD_WRITE_BYTES.to_string());
        return Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.clipboard.tooLarge",
            params,
            format!(
                "The text is too large for the clipboard ({} bytes, limit {MAX_CLIPBOARD_WRITE_BYTES} bytes).",
                text.len()
            ),
        ));
    }
    Ok(())
}

/// Checks `text` and hands it to `write`; a failing write becomes `errors.clipboard.writeFailed`.
pub(crate) fn write_clipboard_text_with(
    text: String,
    write: impl FnOnce(String) -> Result<(), String>,
) -> DcResult<()> {
    check_clipboard_write_text(&text)?;
    write(text).map_err(|detail| {
        let mut params = BTreeMap::new();
        params.insert("detail".to_string(), detail.clone());
        DcError::localized(
            DcErrorCode::IoError,
            "errors.clipboard.writeFailed",
            params,
            format!("The system clipboard could not be written: {detail}"),
        )
    })
}

/// Puts plain text on the system clipboard.
///
/// The plugin keeps its `arboard::Clipboard` in managed state for the app lifetime, so on X11 /
/// Wayland the selection stays owned (and the text pasteable) after this command returns.
#[tauri::command]
pub async fn clipboard_write_text(app: AppHandle, text: String) -> DcResult<()> {
    check_clipboard_write_text(&text)?;
    tokio::task::spawn_blocking(move || {
        write_clipboard_text_with(text, |text| {
            app.clipboard()
                .write_text(Cow::Owned(text))
                .map_err(|err| err.to_string())
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN_IDE_PERMISSIONS: &str = include_str!("../permissions/main-ide.toml");
    const DETACHED_EDITOR_PERMISSIONS: &str = include_str!("../permissions/detached-editor.toml");
    const CAPABILITIES: [&str; 2] = [
        include_str!("../capabilities/main-window.json"),
        include_str!("../capabilities/detached-editor.json"),
    ];

    fn message_key(err: &DcError) -> Option<&str> {
        err.message_key.as_deref()
    }

    #[test]
    fn writes_text_up_to_the_limit() {
        let at_limit = "a".repeat(MAX_CLIPBOARD_WRITE_BYTES);
        let mut written = None;
        write_clipboard_text_with(at_limit.clone(), |t| {
            written = Some(t);
            Ok(())
        })
        .expect("text at the limit is written");
        assert_eq!(written.as_deref(), Some(at_limit.as_str()));
    }

    #[test]
    fn rejects_text_above_the_limit_without_touching_the_clipboard() {
        // Multi-byte text: the limit counts UTF-8 bytes, not characters.
        let too_large = "\u{e4}".repeat(MAX_CLIPBOARD_WRITE_BYTES / 2 + 1);
        let mut called = false;
        let err = write_clipboard_text_with(too_large.clone(), |_| {
            called = true;
            Ok(())
        })
        .expect_err("too large");
        assert!(!called, "the clipboard must not be touched");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert_eq!(message_key(&err), Some("errors.clipboard.tooLarge"));
        let params = &err.params;
        assert_eq!(params.get("size"), Some(&too_large.len().to_string()));
        assert_eq!(
            params.get("limit"),
            Some(&MAX_CLIPBOARD_WRITE_BYTES.to_string())
        );
    }

    #[test]
    fn rejects_empty_text_without_touching_the_clipboard() {
        let mut called = false;
        let err = write_clipboard_text_with(String::new(), |_| {
            called = true;
            Ok(())
        })
        .expect_err("empty");
        assert!(!called);
        assert_eq!(message_key(&err), Some("errors.clipboard.empty"));
    }

    #[test]
    fn reports_a_failed_write_honestly() {
        let err = write_clipboard_text_with("https://example.com".into(), |_| {
            Err("clipboard occupied".to_string())
        })
        .expect_err("write failed");
        assert_eq!(err.code, DcErrorCode::IoError);
        assert_eq!(message_key(&err), Some("errors.clipboard.writeFailed"));
        assert!(err.message.contains("clipboard occupied"));
    }

    #[test]
    fn command_is_registered_for_the_main_window_only() {
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"clipboard_write_text"));
        assert!(MAIN_IDE_PERMISSIONS.contains("\"allow-clipboard-write-text\""));
        // Detached editor windows have no clipboard IPC (least privilege).
        assert!(!DETACHED_EDITOR_PERMISSIONS.contains("clipboard"));
    }

    #[test]
    fn no_webview_gets_the_plugin_commands() {
        // Reading the clipboard is reserved for a dedicated, size-checked command (Prompt 036).
        for capability in CAPABILITIES {
            assert!(
                !capability.contains("clipboard-manager"),
                "plugin permissions must not be granted to a WebView: {capability}"
            );
        }
        assert!(!MAIN_IDE_PERMISSIONS.contains("clipboard-manager"));
    }
}
