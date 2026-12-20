//! VS Code and WebStorm style power-editing operations: multi-caret navigation (including
//! CamelHumps subword boundaries), clipboard selection/line operations, multi-cursor occurrence
//! commands, line movement/duplication/deletion, case transformations, and auto-closing pairs.

use crate::deco::{Bias, EditMap};
use crate::document::{CoalesceKind, Document, EditorPosition};
use crate::highlight::LanguageId;
use crate::session::{Caret, EditorSession, next_grapheme_col, prev_grapheme_col};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod carets_clipboard;
mod helpers;
mod lines_editing;
#[cfg(test)]
mod tests;

use helpers::*;

/// Direction for caret navigation and selection extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveDirection {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
}

/// Movement step granularity for `move_carets`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveGranularity {
    Char,
    Word,
    Subword,
    Line,
    Document,
}

/// Target casing style for `transform_case`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaseTransformKind {
    Upper,
    Lower,
    Title,
    Camel,
    Pascal,
    Snake,
    Kebab,
    ScreamingSnake,
}

/// Free-function wrappers matching `ops.rs` conventions.
pub fn get_selected_texts(session: &EditorSession) -> Vec<String> {
    session.get_selected_texts()
}

pub fn copy_selection_or_lines(session: &EditorSession) -> (Vec<String>, bool) {
    session.copy_selection_or_lines()
}

pub fn cut_selection_or_lines(session: &mut EditorSession) -> (Vec<String>, bool) {
    session.cut_selection_or_lines()
}

pub fn paste_lines(session: &mut EditorSession, lines: &[String]) {
    session.paste_lines(lines);
}

pub fn toggle_caret_at(session: &mut EditorSession, pos: EditorPosition) {
    session.toggle_caret_at(pos);
}

pub fn move_carets(
    session: &mut EditorSession,
    dir: MoveDirection,
    granularity: MoveGranularity,
    extend: bool,
) {
    session.move_carets(dir, granularity, extend);
}

pub fn add_selection_to_next_find_match(session: &mut EditorSession) -> bool {
    session.add_selection_to_next_find_match()
}

pub fn skip_last_selection_to_next_find_match(session: &mut EditorSession) -> bool {
    session.skip_last_selection_to_next_find_match()
}

pub fn select_all_occurrences(session: &mut EditorSession) -> usize {
    session.select_all_occurrences()
}

pub fn add_cursor_above(session: &mut EditorSession) {
    session.add_cursor_above();
}

pub fn add_cursor_below(session: &mut EditorSession) {
    session.add_cursor_below();
}

pub fn add_cursors_to_line_ends(session: &mut EditorSession) {
    session.add_cursors_to_line_ends();
}

pub fn move_lines_up(session: &mut EditorSession) {
    session.move_lines_up();
}

pub fn move_lines_down(session: &mut EditorSession) {
    session.move_lines_down();
}

pub fn copy_lines_up(session: &mut EditorSession) {
    session.copy_lines_up();
}

pub fn copy_lines_down(session: &mut EditorSession) {
    session.copy_lines_down();
}

pub fn delete_lines(session: &mut EditorSession) {
    session.delete_lines();
}

pub fn insert_line_below(session: &mut EditorSession) {
    session.insert_line_below();
}

pub fn insert_line_above(session: &mut EditorSession) {
    session.insert_line_above();
}

pub fn delete_word_left(session: &mut EditorSession) {
    session.delete_word_left();
}

pub fn delete_word_right(session: &mut EditorSession) {
    session.delete_word_right();
}

pub fn trim_trailing_whitespace(session: &mut EditorSession) -> usize {
    session.trim_trailing_whitespace()
}

pub fn remove_duplicate_lines(session: &mut EditorSession) -> usize {
    session.remove_duplicate_lines()
}

pub fn transform_case(session: &mut EditorSession, kind: CaseTransformKind) {
    session.transform_case(kind);
}

pub fn insert_with_auto_close(session: &mut EditorSession, ch: char) {
    session.insert_with_auto_close(ch);
}
