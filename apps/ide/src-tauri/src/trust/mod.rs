//! Central Workspace Trust enforcement and native OS trust confirmation for `dev-commander-ide`.
//!
//! Every dangerous Tauri command (process execution, network access, filesystem/Git mutation,
//! Docker/Kubernetes/SSH/DevContainer actions, extension install/execution, AI agent execution)
//! MUST pass through [`require_trusted_workspace`] or [`require_trusted_workspace_or_active`].
//!
//! In production builds the trust store path is resolved solely from the OS application config
//! directory ([`dc_core::app_trust_config_dir`]) and can never be overridden by WebView IPC args.

mod dialog;
mod guards;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use dialog::confirm_trust_folder_natively;
pub(crate) use guards::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
#[cfg(test)]
pub(crate) use store::TestTrustDirGuard;
pub(crate) use store::trust_store_dir;
