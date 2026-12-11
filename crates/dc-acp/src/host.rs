//! Tauri-free host interface for ACP reverse-RPC callbacks (`fs/*`, `terminal/*`,
//! `session/request_permission`) with strict Workspace Trust, `.dcaiignore`, and
//! path-confinement enforcement.

use crate::models::{AcpDiffHunkDto, AcpDiffItem, AcpPermissionDecision, AcpPermissionRequestDto};
use dc_ai::{AiFilePatch, AiIgnoreRules};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, resolve_confined_path};
use dc_diff::{DiffOptions, compute_diff};
use dc_shell::PtyManager;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

/// Boxed future returned by async [`AcpHost`] methods.
pub type HostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Tauri-free bridge connecting `dc-acp` to the IDE's open editor buffers,
/// Workspace Trust store, PTY manager, and UI permission prompt.
pub trait AcpHost: Send + Sync + 'static {
    /// Returns whether `workspace_root` is currently trusted.
    fn is_workspace_trusted(&self, workspace_root: &Path) -> bool;

    /// Returns the in-memory text of an open (possibly unsaved) editor buffer
    /// matching `canonical_path`, if currently open in `dc-editor-core`.
    fn read_open_buffer(&self, canonical_path: &Path) -> Option<String>;

    /// Notifies the host that `fs/write_text_file` wrote `new_content` to `canonical_path`.
    fn on_file_written(&self, _canonical_path: &Path, _new_content: &str) {}

    /// Returns the shared PTY manager used to service ACP `terminal/*` requests.
    fn pty_manager(&self) -> Arc<PtyManager>;

    /// Requests interactive user approval for `session/request_permission`.
    fn request_permission<'a>(
        &'a self,
        request: AcpPermissionRequestDto,
    ) -> HostFuture<'a, AcpPermissionDecision>;
}

/// Resolves and validates an ACP file path against Workspace Trust, path confinement,
/// and `.dcaiignore`/`.aiignore`.
pub fn validate_acp_file_access(
    host: &dyn AcpHost,
    workspace_root: &Path,
    requested_path: &Path,
) -> DcResult<(PathBuf, String)> {
    if !host.is_workspace_trusted(workspace_root) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "ACP file access is blocked in Restricted Mode (workspace is not trusted).",
            workspace_root,
        ));
    }

    let confined = resolve_confined_path(workspace_root, requested_path)?;
    let root_canon =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let rel_path = confined
        .strip_prefix(&root_canon)
        .unwrap_or(&confined)
        .to_string_lossy()
        .replace('\\', "/");

    let ignore_rules = AiIgnoreRules::load_from_workspace(&root_canon)?;
    if !rel_path.is_empty() && ignore_rules.is_ignored(&rel_path) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("Path `{rel_path}` is excluded by .dcaiignore / .aiignore."),
            &confined,
        ));
    }

    Ok((confined, rel_path))
}

/// Services ACP `fs/read_text_file`, preferring unsaved in-memory editor buffers over disk
/// and applying 1-based `line` and `limit` slicing according to the ACP v1 specification.
pub fn handle_read_text_file(
    host: &dyn AcpHost,
    workspace_root: &Path,
    requested_path: &Path,
    line: Option<u32>,
    limit: Option<u32>,
) -> DcResult<String> {
    let (confined, _rel) = validate_acp_file_access(host, workspace_root, requested_path)?;

    let full_text = if let Some(buf_text) = host.read_open_buffer(&confined) {
        buf_text
    } else {
        std::fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?
    };

    Ok(slice_text_lines(&full_text, line, limit))
}

/// Slices `text` using 1-based `line` start and optional `limit` line count.
pub fn slice_text_lines(text: &str, line: Option<u32>, limit: Option<u32>) -> String {
    if line.is_none() && limit.is_none() {
        return text.to_string();
    }
    let start_zero = line.unwrap_or(1).saturating_sub(1) as usize;
    let lines: Vec<&str> = text.split('\n').collect();
    if start_zero >= lines.len() {
        return String::new();
    }
    let slice = match limit {
        Some(0) => &[][..],
        Some(max_lines) => {
            let end = start_zero
                .saturating_add(max_lines as usize)
                .min(lines.len());
            &lines[start_zero..end]
        }
        None => &lines[start_zero..],
    };
    slice.join("\n")
}

/// Builds an [`AcpDiffItem`] with real granular line-based hunks using `dc_ai::AiFilePatch`.
pub fn build_acp_diff_item(
    confined_path: &Path,
    rel_path: String,
    old_text: String,
    new_text: String,
    existed_before: bool,
    applied_to_disk: bool,
    tool_call_id: Option<String>,
) -> AcpDiffItem {
    let diff_stats = compute_diff(&old_text, &new_text, &DiffOptions::default());
    let patch = AiFilePatch::from_contents(&rel_path, &old_text, &new_text);
    let hunks = patch
        .hunks
        .into_iter()
        .map(|h| AcpDiffHunkDto {
            id: h.id,
            old_start: h.old_start,
            old_lines: h.old_lines,
            new_start: h.new_start,
            new_lines: h.new_lines,
            old_text: h.old_text,
            new_text: h.new_text,
        })
        .collect();

    AcpDiffItem {
        path: confined_path.to_string_lossy().into_owned(),
        rel_path,
        old_text,
        new_text,
        added_lines: diff_stats.added,
        removed_lines: diff_stats.removed,
        hunks,
        existed_before,
        applied_to_disk,
        tool_call_id,
    }
}

/// Services ACP `fs/write_text_file`, enforcing Trust + confinement + `.dcaiignore`,
/// atomically writing the file, notifying the host, and returning an [`AcpDiffItem`]
/// so the IDE review queue and "Follow Agent" stay synchronized.
pub fn handle_write_text_file(
    host: &dyn AcpHost,
    workspace_root: &Path,
    requested_path: &Path,
    new_content: &str,
    tool_call_id: Option<String>,
) -> DcResult<AcpDiffItem> {
    let (confined, rel_path) = validate_acp_file_access(host, workspace_root, requested_path)?;

    let existed_before = confined.is_file();
    let old_text = if let Some(buf_text) = host.read_open_buffer(&confined) {
        buf_text
    } else if existed_before {
        std::fs::read_to_string(&confined).unwrap_or_default()
    } else {
        String::new()
    };

    atomic_write_bytes(&confined, new_content.as_bytes())?;
    host.on_file_written(&confined, new_content);

    Ok(build_acp_diff_item(
        &confined,
        rel_path,
        old_text,
        new_content.to_string(),
        existed_before,
        true,
        tool_call_id,
    ))
}

/// Converts a workspace path (absolute or relative) into a clean workspace-relative display path.
pub fn to_workspace_rel_path(workspace_root: &Path, path: &Path) -> String {
    let root_canon =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let target_canon = dc_core::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    target_canon
        .strip_prefix(&root_canon)
        .unwrap_or(&target_canon)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_text_lines_obeys_one_based_line_and_limit() {
        let src = "line1\nline2\nline3\nline4\nline5";
        assert_eq!(slice_text_lines(src, None, None), src);
        assert_eq!(slice_text_lines(src, Some(2), Some(2)), "line2\nline3");
        assert_eq!(slice_text_lines(src, Some(4), Some(10)), "line4\nline5");
        assert_eq!(slice_text_lines(src, Some(1), Some(0)), "");
        assert_eq!(slice_text_lines(src, Some(99), Some(5)), "");
        assert_eq!(slice_text_lines(src, None, Some(2)), "line1\nline2");
    }
}
