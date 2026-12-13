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
//! Read path (`clipboard_read_text`, Prompt 036): `navigator.clipboard.readText()` blocks the
//! WKWebView behind a native "Paste" callout (protocol in the 036 design notes), so `Compare with
//! Clipboard` reads natively. `arboard` is used directly (not through the plugin) because the
//! plugin turns every error into a string and "no text on the clipboard"
//! (`arboard::Error::ContentNotAvailable`) must stay distinguishable from "cannot read". The text
//! is size- and line-checked here (`check_compare_text_limits`) before it reaches the WebView, is
//! never logged, and the command is only granted to windows that host the editor (main IDE and
//! detached editor windows); preview iframes have no IPC at all.

use std::borrow::Cow;
use std::collections::BTreeMap;

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_editor_core::{ClipboardText, classify_clipboard_text};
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

/// Outcome of the platform read, before classification (kept apart so tests need no clipboard).
pub(crate) enum ClipboardRead {
    Text(String),
    /// The clipboard is empty or holds no text (image, files, ...).
    NoText,
    /// The clipboard cannot be read; the detail never contains clipboard content.
    Failed(String),
    /// The operating system refused the read although the clipboard holds text (macOS
    /// pasteboard privacy: "Paste from Other Apps" denied, or the access alert declined).
    Refused,
}

/// Fallback reason text of a refused read (the UI shows its own localized hint).
pub(crate) const CLIPBOARD_READ_REFUSED: &str = "The operating system denied access to the clipboard (macOS: System Settings > Privacy & Security > Paste from Other Apps).";

/// Maps a platform read to [`ClipboardText`]; text goes through `check_compare_text_limits`
/// (inside `classify_clipboard_text`) so oversized content is dropped here, in Rust.
pub(crate) fn read_clipboard_text_with(
    read: impl FnOnce() -> ClipboardRead,
) -> DcResult<ClipboardText> {
    match read() {
        ClipboardRead::Text(text) => classify_clipboard_text(text),
        ClipboardRead::NoText => Ok(ClipboardText::Empty),
        ClipboardRead::Failed(reason) => Ok(ClipboardText::Unavailable {
            reason,
            denied: false,
        }),
        ClipboardRead::Refused => Ok(ClipboardText::Unavailable {
            reason: CLIPBOARD_READ_REFUSED.to_string(),
            denied: true,
        }),
    }
}

fn read_system_clipboard() -> ClipboardRead {
    let mut clipboard = match arboard::Clipboard::new() {
        Ok(clipboard) => clipboard,
        Err(err) => return ClipboardRead::Failed(err.to_string()),
    };
    match clipboard.get_text() {
        Ok(text) => ClipboardRead::Text(text),
        Err(arboard::Error::ContentNotAvailable) if pasteboard::text_read_refused() => {
            ClipboardRead::Refused
        }
        Err(arboard::Error::ContentNotAvailable) => ClipboardRead::NoText,
        Err(err) => ClipboardRead::Failed(err.to_string()),
    }
}

/// Tells a refused read apart from "no text" after `get_text` found nothing.
///
/// macOS 15.4+ (`NSPasteboard.accessBehavior`, Apple: "The default behavior for the General
/// pasteboard is to ask upon programmatic access"): a denied or declined read returns `nil` like
/// an empty pasteboard. The read counts as refused when the behavior is `alwaysDeny`, or when the
/// pasteboard still declares a plain-text type that could not be read.
#[cfg(target_os = "macos")]
mod pasteboard {
    use objc2::runtime::NSObjectProtocol;
    use objc2::sel;
    use objc2_app_kit::{NSPasteboard, NSPasteboardAccessBehavior, NSPasteboardTypeString};

    pub(super) fn text_read_refused() -> bool {
        let pasteboard = NSPasteboard::generalPasteboard();
        // `accessBehavior` exists from macOS 15.4 on; older systems have no privacy gate.
        if pasteboard.respondsToSelector(sel!(accessBehavior))
            && pasteboard.accessBehavior() == NSPasteboardAccessBehavior::AlwaysDeny
        {
            return true;
        }
        let Some(types) = pasteboard.types() else {
            return false;
        };
        // SAFETY: `NSPasteboardTypeString` is an immutable AppKit constant valid for the
        // lifetime of the process.
        let string_type = unsafe { NSPasteboardTypeString };
        types.containsObject(string_type)
    }
}

/// No pasteboard privacy gate outside macOS: "no content" really means no text.
#[cfg(not(target_os = "macos"))]
mod pasteboard {
    pub(super) fn text_read_refused() -> bool {
        false
    }
}

/// Reads plain text from the system clipboard for `Compare with Clipboard` (the only caller; no
/// polling). Text above the compare limits fails with `errors.compare.tooLarge` /
/// `errors.compare.tooManyLines` and is never sent to the WebView.
#[tauri::command]
pub async fn clipboard_read_text() -> DcResult<ClipboardText> {
    tokio::task::spawn_blocking(|| read_clipboard_text_with(read_system_clipboard))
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
    fn write_command_is_registered_for_the_main_window_only() {
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"clipboard_write_text"));
        assert!(MAIN_IDE_PERMISSIONS.contains("\"allow-clipboard-write-text\""));
        // Detached editor windows never write the clipboard (least privilege).
        assert!(!DETACHED_EDITOR_PERMISSIONS.contains("clipboard-write"));
    }

    /// Prompt 036 (E9): reading is granted to every window that hosts the editor - the main IDE
    /// window and detached editor windows - because `Compare with Clipboard` works in both.
    #[test]
    fn read_command_is_registered_for_editor_windows() {
        assert!(crate::command_manifest::APP_COMMANDS.contains(&"clipboard_read_text"));
        assert!(MAIN_IDE_PERMISSIONS.contains("\"allow-clipboard-read-text\""));
        assert!(DETACHED_EDITOR_PERMISSIONS.contains("\"allow-clipboard-read-text\""));
    }

    #[test]
    fn read_maps_text_empty_and_unavailable() {
        let text = read_clipboard_text_with(|| ClipboardRead::Text("a\r\nb".into())).expect("text");
        assert_eq!(
            text,
            ClipboardText::Text {
                text: "a\r\nb".into(),
                byte_len: 4,
                line_count: 2,
                eol: dc_editor_core::CompareEol::Crlf,
            }
        );
        assert_eq!(
            read_clipboard_text_with(|| ClipboardRead::Text(String::new())).expect("empty"),
            ClipboardText::Empty
        );
        assert_eq!(
            read_clipboard_text_with(|| ClipboardRead::NoText).expect("no text"),
            ClipboardText::Empty
        );
        assert_eq!(
            read_clipboard_text_with(|| ClipboardRead::Failed("occupied".into())).expect("failed"),
            ClipboardText::Unavailable {
                reason: "occupied".into(),
                denied: false,
            }
        );
        assert_eq!(
            read_clipboard_text_with(|| ClipboardRead::Refused).expect("refused"),
            ClipboardText::Unavailable {
                reason: CLIPBOARD_READ_REFUSED.into(),
                denied: true,
            }
        );
    }

    #[test]
    fn read_rejects_oversized_text_in_rust() {
        let big = "x".repeat(dc_editor_core::MAX_COMPARE_TEXT_BYTES as usize + 1);
        let err = read_clipboard_text_with(|| ClipboardRead::Text(big)).expect_err("too large");
        assert_eq!(message_key(&err), Some("errors.compare.tooLarge"));
        assert_eq!(
            err.params.get("side").map(String::as_str),
            Some("clipboard")
        );
        // The error carries sizes only, never clipboard content.
        assert!(!err.message.contains("xxxx"));

        let many = "l\n".repeat(dc_editor_core::MAX_COMPARE_LINES as usize + 1);
        let err = read_clipboard_text_with(|| ClipboardRead::Text(many)).expect_err("lines");
        assert_eq!(message_key(&err), Some("errors.compare.tooManyLines"));
    }

    #[test]
    fn no_webview_gets_the_plugin_commands() {
        // Reading goes through the dedicated, size-checked `clipboard_read_text` (Prompt 036).
        for capability in CAPABILITIES {
            assert!(
                !capability.contains("clipboard-manager"),
                "plugin permissions must not be granted to a WebView: {capability}"
            );
        }
        assert!(!MAIN_IDE_PERMISSIONS.contains("clipboard-manager"));
    }
}
