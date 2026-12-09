//! Backend connection abstraction (`Local` vs. active `Remote` workspace session).
//!
//! Introduced as the foundational transport boundary in `BackendState`: local workspaces take
//! a lock-free `AtomicBool` fast path with zero overhead, while connected remote workspaces
//! route workspace/editor/search/git/shell/LSP/test/debug/agent/ACP operations through the
//! active multiplexed remote channel.

use std::path::PathBuf;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// High-level execution mode for the IDE backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendConnectionMode {
    #[default]
    Local,
    Remote,
}

#[derive(Debug, Clone, Default)]
struct ActiveConnectionDescriptor {
    trust_uri: Option<String>,
    remote_workspace_root: Option<String>,
    label: Option<String>,
}

/// Thread-safe coordinator tracking whether the IDE backend currently operates locally
/// or against an active headless `dc-server` remote session.
pub struct BackendConnectionManager {
    remote_active: AtomicBool,
    descriptor: RwLock<ActiveConnectionDescriptor>,
}

impl Default for BackendConnectionManager {
    fn default() -> Self {
        Self::new_local()
    }
}

impl BackendConnectionManager {
    pub fn new_local() -> Self {
        Self {
            remote_active: AtomicBool::new(false),
            descriptor: RwLock::new(ActiveConnectionDescriptor::default()),
        }
    }

    /// Lock-free hot-path check used by high-frequency commands (such as keystroke editor frames).
    #[inline]
    pub fn is_remote(&self) -> bool {
        self.remote_active.load(Ordering::Acquire)
    }

    #[inline]
    pub fn mode(&self) -> BackendConnectionMode {
        if self.is_remote() {
            BackendConnectionMode::Remote
        } else {
            BackendConnectionMode::Local
        }
    }

    /// Returns the active remote Workspace Trust URI (`remote://...`) when connected remotely.
    pub fn active_remote_trust_uri(&self) -> Option<String> {
        if !self.is_remote() {
            return None;
        }
        self.descriptor
            .read()
            .ok()
            .and_then(|d| d.trust_uri.clone())
    }

    /// Returns the active remote workspace root path on the target host, if connected.
    pub fn active_remote_workspace_root(&self) -> Option<String> {
        if !self.is_remote() {
            return None;
        }
        self.descriptor
            .read()
            .ok()
            .and_then(|d| d.remote_workspace_root.clone())
    }

    /// Returns the active trust target path (`remote://...` when remote, else local workspace root).
    pub fn effective_trust_target(&self, local_workspace: Option<PathBuf>) -> Option<PathBuf> {
        if let Some(uri) = self.active_remote_trust_uri() {
            return Some(PathBuf::from(uri));
        }
        local_workspace
    }

    /// Returns the display label of the active connection (`None` when local).
    pub fn active_label(&self) -> Option<String> {
        if !self.is_remote() {
            return None;
        }
        self.descriptor.read().ok().and_then(|d| d.label.clone())
    }

    /// Marks a remote workspace descriptor active (used when transitioning Local -> Remote).
    pub fn set_remote_descriptor(
        &self,
        trust_uri: String,
        remote_workspace_root: String,
        label: String,
    ) {
        if let Ok(mut guard) = self.descriptor.write() {
            guard.trust_uri = Some(trust_uri);
            guard.remote_workspace_root = Some(remote_workspace_root);
            guard.label = Some(label);
        }
        self.remote_active.store(true, Ordering::Release);
    }

    /// Resets the backend connection cleanly to `Local` mode.
    pub fn reset_to_local(&self) {
        self.remote_active.store(false, Ordering::Release);
        if let Ok(mut guard) = self.descriptor.write() {
            *guard = ActiveConnectionDescriptor::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_local_and_switches_trust_target_cleanly() {
        let mgr = BackendConnectionManager::new_local();
        assert_eq!(mgr.mode(), BackendConnectionMode::Local);
        assert!(!mgr.is_remote());
        assert_eq!(
            mgr.effective_trust_target(Some(PathBuf::from("/local/ws"))),
            Some(PathBuf::from("/local/ws"))
        );

        mgr.set_remote_descriptor(
            "remote://ssh/devbox/srv/app".to_string(),
            "/srv/app".to_string(),
            "SSH: devbox".to_string(),
        );
        assert_eq!(mgr.mode(), BackendConnectionMode::Remote);
        assert!(mgr.is_remote());
        assert_eq!(
            mgr.effective_trust_target(Some(PathBuf::from("/local/ws"))),
            Some(PathBuf::from("remote://ssh/devbox/srv/app"))
        );
        assert_eq!(mgr.active_label().as_deref(), Some("SSH: devbox"));

        mgr.reset_to_local();
        assert_eq!(mgr.mode(), BackendConnectionMode::Local);
        assert_eq!(mgr.active_remote_trust_uri(), None);
    }
}
