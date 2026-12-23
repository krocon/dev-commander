use std::path::PathBuf;

#[cfg(test)]
static TEST_TRUST_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
static TEST_TRUST_DIR_OVERRIDE: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Scoped RAII guard for unit tests to isolate the Workspace Trust store inside a `TempDir`
/// across both async tasks and `tokio::task::spawn_blocking` worker threads without ever touching
/// the user's real OS config directory.
#[cfg(test)]
pub(crate) struct TestTrustDirGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: Option<PathBuf>,
}

#[cfg(test)]
impl TestTrustDirGuard {
    pub(crate) fn new(dir: &std::path::Path) -> Self {
        let lock = TEST_TRUST_DIR_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut slot = TEST_TRUST_DIR_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let prev = slot.replace(dir.to_path_buf());
        drop(slot);
        Self { _lock: lock, prev }
    }
}

#[cfg(test)]
impl Drop for TestTrustDirGuard {
    fn drop(&mut self) {
        let mut slot = TEST_TRUST_DIR_OVERRIDE
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = self.prev.take();
    }
}

/// Returns the authoritative trust store directory determined strictly in Rust.
pub(crate) fn trust_store_dir() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(dir) = TEST_TRUST_DIR_OVERRIDE
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return dir;
        }
    }
    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    {
        if let Some(dir) = std::env::var_os("DC_DESKTOP_E2E_CONFIG_DIR").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir);
        }
    }
    dc_core::app_trust_config_dir()
}
