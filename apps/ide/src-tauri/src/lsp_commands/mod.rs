//! Thin async Tauri IPC layer for the live `dc_lsp::LspOrchestrator` (Prompt 018 & 051).
//!
//! Document synchronization (`didOpen` / incremental `didChange` / `didSave` / `didClose`) runs
//! exclusively inside Rust directly from `editor_commands` + `dc-editor-core` Ropes with zero
//! full-text IPC roundtrips. Every query below flushes pending Rope mutations first and converts
//! coordinates exclusively inside `dc-lsp` against the live Rope.

mod lifecycle;
mod queries;
#[cfg(test)]
mod tests;
mod workspace_edits;

pub use lifecycle::*;
pub use queries::*;
pub use workspace_edits::*;
