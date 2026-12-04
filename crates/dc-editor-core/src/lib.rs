//! Super-Editor Rust engine foundation for Dev Commander.
//!
//! Designed around the viewport-frame architecture proven in `krocon/editlicious` (`ed-core`):
//! the engine owns buffers, cursors, syntax/AST state, and diff/LSP decorations in Rust and sends
//! only bounded viewport frames across IPC.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    Lf,
    Crlf,
    Cr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorPosition {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column (Unicode scalar count).
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameLine {
    pub line_number: usize,
    pub text: String,
    pub runnable_script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportFrame {
    pub total_lines: usize,
    pub first_line: usize,
    pub line_ending: LineEnding,
    pub caret: EditorPosition,
    pub lines: Vec<FrameLine>,
}

/// Lightweight in-memory document session to be backed by `ropey` + `syntect` + `tree-sitter`
/// in Prompts 005 and 006.
#[derive(Debug, Clone)]
pub struct EditorSession {
    lines: Vec<String>,
    line_ending: LineEnding,
    caret: EditorPosition,
}

impl EditorSession {
    pub fn from_text(text: &str) -> Self {
        let line_ending = detect_line_ending(text);
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<String> = if normalized.is_empty() {
            vec![String::new()]
        } else {
            normalized.split('\n').map(ToOwned::to_owned).collect()
        };

        Self {
            lines,
            line_ending,
            caret: EditorPosition { line: 1, column: 1 },
        }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn viewport_frame(&self, first_line: usize, visible_rows: usize) -> ViewportFrame {
        let start = first_line.max(1);
        let start_idx = start.saturating_sub(1).min(self.lines.len());
        let end_idx = start_idx.saturating_add(visible_rows).min(self.lines.len());

        let lines = self.lines[start_idx..end_idx]
            .iter()
            .enumerate()
            .map(|(offset, text)| FrameLine {
                line_number: start_idx + offset + 1,
                text: text.clone(),
                runnable_script: None,
            })
            .collect();

        ViewportFrame {
            total_lines: self.lines.len(),
            first_line: start,
            line_ending: self.line_ending,
            caret: self.caret,
            lines,
        }
    }
}

pub fn detect_line_ending(text: &str) -> LineEnding {
    if text.contains("\r\n") {
        LineEnding::Crlf
    } else if text.contains('\r') {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_bounded_viewport_frame_and_detects_crlf() {
        let session = EditorSession::from_text("line 1\r\nline 2\r\nline 3\r\nline 4");
        assert_eq!(session.line_ending(), LineEnding::Crlf);
        assert_eq!(session.line_count(), 4);

        let frame = session.viewport_frame(2, 2);
        assert_eq!(frame.total_lines, 4);
        assert_eq!(frame.lines.len(), 2);
        assert_eq!(frame.lines[0].line_number, 2);
        assert_eq!(frame.lines[0].text, "line 2");
        assert_eq!(frame.lines[1].line_number, 3);
        assert_eq!(frame.lines[1].text, "line 3");
    }
}
