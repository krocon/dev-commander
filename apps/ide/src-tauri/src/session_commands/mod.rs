//! Thin async Tauri 2 IPC commands and background orchestrator for Prompt 015:
//! Parallel Agents in Git Worktrees, Agent Sessions Center, Review, Gates, Integration & PR.
//!
//! All pure Git/Worktree/Store/Limit/Sandbox logic lives Tauri-free in `crates/dc-ai`
//! and `crates/dc-git`. No command accepts a caller-supplied `config_dir`.

mod acp_runner;
mod builtin_runner;
mod gates_integration;
mod lifecycle;
mod provisioning;
mod review;
mod runtime;
#[cfg(test)]
mod tests;

pub use gates_integration::*;
pub use lifecycle::*;
pub use review::*;
pub use runtime::SessionHubRuntime;
pub(crate) use runtime::WorktreeAwareIdeAcpHost;
