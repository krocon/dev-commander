//! Thin async Tauri IPC commands for complete Git workflows, PR/MR actions, real Gist creation,
//! and File-Compare / 3-way Merge persistence (`crates/dc-git`, `crates/dc-diff`).

mod advanced;
mod ai;
mod pr_gist;
mod repo_ops;
#[cfg(test)]
mod tests;
mod workflows;

use dc_core::{DcError, DcErrorCode};

pub use advanced::*;
pub use ai::*;
pub use pr_gist::*;
pub use repo_ops::*;
pub use workflows::*;

pub(super) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}
