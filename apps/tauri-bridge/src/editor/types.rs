//! IPC DTOs and viewport-window helpers shared across standalone Super-Editor commands.

use super::derived::EditorDerivedHub;
use dc_editor_core::{
    BatchTextEdit, DecorationKind, EditorPosition, EditorSession, EncodingKind, IndentStyle,
    LanguageId, LargeFileProfile, LineEnding, MoveDirection, MoveGranularity, ViewportFrame,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Summary DTO matching frontend `BufferSummary`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BufferSummaryDto {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub language: LanguageId,
    pub dirty: bool,
    pub line_count: usize,
    pub total_bytes: usize,
    pub line_ending: LineEnding,
    pub encoding: EncodingKind,
    pub indent_style: IndentStyle,
    pub read_only: bool,
    pub truncated: bool,
    pub large_file_warning: Option<String>,
    pub large_file_profile: LargeFileProfile,
}

/// Copy/Cut selection payload matching frontend `SelectionCopyPayload`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionCopyPayloadDto {
    pub text: String,
    pub whole_line: bool,
    pub segments: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutSelectionResultDto {
    pub text: String,
    pub whole_line: bool,
    pub segments: Vec<String>,
    pub frame: ViewportFrame,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceAllResultDto {
    pub replaced: usize,
    pub frame: ViewportFrame,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameWindowArgs {
    pub first_line: Option<usize>,
    pub visible_rows: Option<usize>,
    pub first_col: Option<usize>,
    pub visible_cols: Option<usize>,
    pub view_id: Option<String>,
}

impl FrameWindowArgs {
    pub(super) fn resolve(&self) -> (usize, usize, usize, usize, Option<&str>) {
        (
            self.first_line.unwrap_or(1).max(1),
            self.visible_rows.unwrap_or(60).clamp(1, 512),
            self.first_col.unwrap_or(0),
            self.visible_cols.unwrap_or(240).clamp(16, 4096),
            self.view_id.as_deref(),
        )
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EditorEditRequest {
    InsertText {
        text: String,
    },
    InsertWithAutoClose {
        ch: String,
    },
    InsertNewline,
    DeleteBackward,
    DeleteForward,
    PasteText {
        text: String,
        #[serde(default)]
        whole_line: bool,
    },
    ReplaceRange {
        start: EditorPosition,
        end: EditorPosition,
        text: String,
    },
    ApplyBatchEdits {
        edits: Vec<BatchTextEdit>,
        #[serde(default)]
        primary_index: Option<usize>,
    },
    MoveSelectedText {
        target: EditorPosition,
        #[serde(default)]
        copy_only: bool,
    },
    ReplaceAllText {
        text: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EditorSelectionRequest {
    SetCaret {
        position: EditorPosition,
    },
    AddCaret {
        position: EditorPosition,
    },
    ToggleCaret {
        position: EditorPosition,
    },
    SetSelection {
        anchor: EditorPosition,
        head: EditorPosition,
    },
    SetBlockSelection {
        anchor: EditorPosition,
        head: EditorPosition,
    },
    ClearSecondaryCarets,
    UndoCursor,
    MoveCarets {
        direction: MoveDirection,
        granularity: MoveGranularity,
        #[serde(default)]
        extend: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecorationInputDto {
    pub kind: DecorationKind,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub message: Option<String>,
    pub gutter: Option<String>,
    #[serde(default)]
    pub whole_line: bool,
}

pub(super) fn summarize_session(
    id: &str,
    title: &str,
    session: &EditorSession,
) -> BufferSummaryDto {
    let path_str = session
        .document()
        .path()
        .map(|p| p.to_string_lossy().into_owned());
    let profile = session.large_file_profile();
    BufferSummaryDto {
        id: id.to_owned(),
        title: title.to_owned(),
        path: path_str,
        language: session.language(),
        dirty: session.is_dirty(),
        line_count: session.line_count(),
        total_bytes: session.document().len_bytes(),
        line_ending: session.line_ending(),
        encoding: session.encoding(),
        indent_style: session.indent_style(),
        read_only: session.is_read_only(),
        truncated: false,
        large_file_warning: profile.banner_message.clone(),
        large_file_profile: profile,
    }
}

pub(super) fn title_for_path(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub(crate) fn frame_for_window(
    session: &mut EditorSession,
    window: Option<&FrameWindowArgs>,
) -> ViewportFrame {
    let (first_line, visible_rows, first_col, visible_cols, view_id) = match window {
        Some(w) => w.resolve(),
        None => {
            let cur_scroll = session.scroll();
            (
                cur_scroll.top_line.max(1),
                60,
                cur_scroll.left_col,
                240,
                None,
            )
        }
    };
    session.with_view(view_id, |view| {
        view.set_scroll(first_line, first_col);
        view.viewport_frame(first_line, visible_rows, first_col, visible_cols)
    })
}

pub(crate) fn record_window(
    hub: &EditorDerivedHub,
    buffer_id: &str,
    window: Option<&FrameWindowArgs>,
) {
    if let Some(w) = window {
        let (fl, vr, fc, vc, _) = w.resolve();
        hub.update_window(buffer_id, fl, vr, fc, vc);
    }
}
