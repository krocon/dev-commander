//! Cross-platform OS keyring / credential store for AI provider API keys (`crates/dc-ai`).
//!
//! Delegates all OS keyring operations to [`dc_core::ServiceKeyringStore`] under the
//! `dev.devcommander.ai-keys` service namespace while keeping the AI env-var key validation and
//! read-through cache intact.

use crate::models::is_valid_env_var_name;
use dc_core::{
    DcError, DcErrorCode, DcResult, OsKeyringConfig, ServiceKeyringStore,
    build_macos_security_add_stdin as core_build_macos_security_add_stdin,
};
use std::collections::HashMap;
use std::sync::RwLock;

pub use dc_core::{SecretStore, encode_hex_lower, validate_secret_value};

/// Service namespace stored in the OS keyring for Dev Commander AI API keys.
pub const KEYRING_SERVICE_NAME: &str = "dev.devcommander.ai-keys";

const AI_KEYRING_CONFIG: OsKeyringConfig = OsKeyringConfig {
    service_name: KEYRING_SERVICE_NAME,
    label_prefix: "Dev Commander AI Key",
    windows_subdir: None,
};

/// Validates that a keyring account key is a safe uppercase identifier (e.g. `ANTHROPIC_API_KEY`).
pub fn validate_secret_account(account: &str) -> DcResult<String> {
    let trimmed = account.trim();
    if trimmed.is_empty() || !is_valid_env_var_name(trimmed) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Keyring account must be a valid environment variable name (e.g. ANTHROPIC_API_KEY)",
        ));
    }
    Ok(trimmed.to_string())
}

/// Builds the interactive stdin command fed to macOS `/usr/bin/security -i`.
pub fn build_macos_security_add_stdin(service: &str, account: &str, secret: &str) -> String {
    core_build_macos_security_add_stdin(service, "Dev Commander AI Key", account, secret)
}

/// Deterministic in-memory secret store for tests and isolated environments.
#[derive(Debug, Default)]
pub struct InMemorySecretStore {
    entries: RwLock<HashMap<String, String>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemorySecretStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_secret_account(account)?;
        let guard = self
            .entries
            .read()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        Ok(guard.get(&key).cloned())
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_secret_account(account)?;
        let value = validate_secret_value(secret)?;
        let mut guard = self
            .entries
            .write()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        guard.insert(key, value);
        Ok(())
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_secret_account(account)?;
        let mut guard = self
            .entries
            .write()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        Ok(guard.remove(&key).is_some())
    }
}

/// Read-through cache wrapper around a `SecretStore` so status checks avoid repeated OS subprocesses.
pub struct CachedSecretStore<S: SecretStore> {
    inner: S,
    cache: RwLock<HashMap<String, Option<String>>>,
}

impl<S: SecretStore> CachedSecretStore<S> {
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            cache: RwLock::new(HashMap::new()),
        }
    }

    pub fn invalidate_all(&self) {
        if let Ok(mut guard) = self.cache.write() {
            guard.clear();
        }
    }
}

impl<S: SecretStore> SecretStore for CachedSecretStore<S> {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_secret_account(account)?;
        if let Ok(guard) = self.cache.read()
            && let Some(cached) = guard.get(&key)
        {
            return Ok(cached.clone());
        }
        let fetched = self.inner.get_secret(&key)?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(key, fetched.clone());
        }
        Ok(fetched)
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_secret_account(account)?;
        let value = validate_secret_value(secret)?;
        self.inner.set_secret(&key, &value)?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(key, Some(value));
        }
        Ok(())
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_secret_account(account)?;
        let removed = self.inner.delete_secret(&key)?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(key, None);
        }
        Ok(removed)
    }
}

/// Native OS keyring store backed by macOS Keychain, Linux Secret Service, or Windows DPAPI
/// via [`dc_core::ServiceKeyringStore`].
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyringStore;

impl OsKeyringStore {
    fn service_store() -> ServiceKeyringStore {
        ServiceKeyringStore::new(AI_KEYRING_CONFIG)
    }
}

impl SecretStore for OsKeyringStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_secret_account(account)?;
        Self::service_store().get_secret(&key)
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_secret_account(account)?;
        let value = validate_secret_value(secret)?;
        Self::service_store().set_secret(&key, &value)
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_secret_account(account)?;
        Self::service_store().delete_secret(&key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_and_cached_secret_store_roundtrip_and_validate_inputs() {
        let store = CachedSecretStore::new(InMemorySecretStore::new());
        assert_eq!(store.get_secret("ANTHROPIC_API_KEY").expect("get"), None);

        store
            .set_secret("ANTHROPIC_API_KEY", "sk-ant-api03-example-secret")
            .expect("set secret");
        assert_eq!(
            store.get_secret("ANTHROPIC_API_KEY").expect("get cached"),
            Some("sk-ant-api03-example-secret".to_string())
        );

        assert!(store.delete_secret("ANTHROPIC_API_KEY").expect("delete"));
        assert_eq!(
            store.get_secret("ANTHROPIC_API_KEY").expect("get deleted"),
            None
        );

        assert!(store.set_secret("bad key!", "secret").is_err());
        assert!(store.set_secret("ANTHROPIC_API_KEY", "   ").is_err());
        assert!(
            store
                .set_secret("ANTHROPIC_API_KEY", "line1\nline2")
                .is_err()
        );
    }

    #[test]
    fn macos_security_stdin_command_hex_encodes_secret_without_quoting_hazards() {
        let secret = "sk-ant-\"quote\" $pecial!";
        let cmd = build_macos_security_add_stdin(KEYRING_SERVICE_NAME, "ANTHROPIC_API_KEY", secret);
        assert!(cmd.starts_with("add-generic-password -U -a \"ANTHROPIC_API_KEY\""));
        assert!(cmd.contains(&format!("-X \"{}\"", encode_hex_lower(secret.as_bytes()))));
        assert!(!cmd.contains(secret));
        assert!(cmd.ends_with('\n'));
    }
}
