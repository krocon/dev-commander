//! Cross-platform OS keyring / credential store for AI provider API keys (`crates/dc-ai`).
//!
//! Secrets are never serialized into `ai_providers.json`, never logged, and never passed on
//! process command-line arguments (all secret writes stream over piped `stdin`).
//!
//! - **macOS**: `/usr/bin/security -i` with hex-encoded `-X` over stdin + `find/delete-generic-password`.
//! - **Linux**: Freedesktop Secret Service via `secret-tool` (`store` reads secret from stdin).
//! - **Windows**: PowerShell DPAPI (`ProtectedData::Protect` scoped to `CurrentUser`), writing
//!   only OS-encrypted ciphertext under `%LOCALAPPDATA%\dev-commander\keyring\`.

use crate::models::is_valid_env_var_name;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashMap;
use std::sync::RwLock;

/// Service namespace stored in the OS keyring for Dev Commander AI API keys.
pub const KEYRING_SERVICE_NAME: &str = "dev.devcommander.ai-keys";

/// Abstract secret storage backend so unit tests never touch the host user's real OS keyring.
pub trait SecretStore: Send + Sync {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>>;
    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()>;
    fn delete_secret(&self, account: &str) -> DcResult<bool>;
}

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

/// Validates a secret value before storing it in the OS keyring.
pub fn validate_secret_value(secret: &str) -> DcResult<String> {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "API key must not be empty",
        ));
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "API key must not contain control characters or newlines",
        ));
    }
    Ok(trimmed.to_string())
}

/// Lowercase hex encoder used to pass secrets safely to macOS `security -i` via `-X` over stdin.
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Builds the interactive stdin command fed to macOS `/usr/bin/security -i`.
pub fn build_macos_security_add_stdin(service: &str, account: &str, secret: &str) -> String {
    let hex = encode_hex_lower(secret.as_bytes());
    format!(
        "add-generic-password -U -a \"{account}\" -s \"{service}\" -l \"Dev Commander AI Key ({account})\" -X \"{hex}\"\n"
    )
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

/// Native OS keyring store backed by macOS Keychain, Linux Secret Service, or Windows DPAPI.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyringStore;

impl SecretStore for OsKeyringStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_secret_account(account)?;
        os_get_secret(&key)
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_secret_account(account)?;
        let value = validate_secret_value(secret)?;
        os_set_secret(&key, &value)
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_secret_account(account)?;
        os_delete_secret(&key)
    }
}

#[cfg(target_os = "macos")]
fn os_get_secret(account: &str) -> DcResult<Option<String>> {
    use std::process::Command;

    let output = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-a",
            account,
            "-s",
            KEYRING_SERVICE_NAME,
            "-w",
        ])
        .output()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to query macOS Keychain: {err}"),
            )
        })?;

    if output.status.success() {
        let val = String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_string();
        if val.is_empty() {
            Ok(None)
        } else {
            Ok(Some(val))
        }
    } else if output.status.code() == Some(44) {
        // errSecItemNotFound
        Ok(None)
    } else {
        // User denied keychain access or keychain locked: treat as unavailable rather than crashing UI.
        Ok(None)
    }
}

#[cfg(target_os = "macos")]
fn os_set_secret(account: &str, secret: &str) -> DcResult<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to launch macOS Keychain CLI: {err}"),
            )
        })?;

    let cmd = build_macos_security_add_stdin(KEYRING_SERVICE_NAME, account, secret);
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(cmd.as_bytes()).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to write Keychain command: {err}"),
            )
        })?;
    }

    let output = child.wait_with_output().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed waiting for macOS Keychain CLI: {err}"),
        )
    })?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(DcError::new(
            DcErrorCode::IoError,
            format!("macOS Keychain refused to store key: {}", stderr.trim()),
        ))
    }
}

#[cfg(target_os = "macos")]
fn os_delete_secret(account: &str) -> DcResult<bool> {
    use std::process::Command;

    let output = Command::new("/usr/bin/security")
        .args([
            "delete-generic-password",
            "-a",
            account,
            "-s",
            KEYRING_SERVICE_NAME,
        ])
        .output()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to access macOS Keychain: {err}"),
            )
        })?;

    if output.status.success() {
        Ok(true)
    } else if output.status.code() == Some(44) {
        Ok(false)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Failed to remove key from macOS Keychain: {}",
                stderr.trim()
            ),
        ))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn os_get_secret(account: &str) -> DcResult<Option<String>> {
    use std::process::Command;

    let output = match Command::new("secret-tool")
        .args([
            "lookup",
            "service",
            KEYRING_SERVICE_NAME,
            "account",
            account,
        ])
        .output()
    {
        Ok(out) => out,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Failed to query Linux Secret Service: {err}"),
            ));
        }
    };

    if output.status.success() {
        let val = String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_string();
        Ok((!val.is_empty()).then_some(val))
    } else {
        Ok(None)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn os_set_secret(account: &str, secret: &str) -> DcResult<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let label = format!("Dev Commander AI Key ({account})");
    let mut child = Command::new("secret-tool")
        .args([
            "store",
            "--label",
            &label,
            "service",
            KEYRING_SERVICE_NAME,
            "account",
            account,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Linux Secret Service (`secret-tool`) unavailable: {err}. Install libsecret-tools or set environment variable {account}."
                ),
            )
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(secret.as_bytes()).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to pipe secret to secret-tool: {err}"),
            )
        })?;
    }

    let output = child.wait_with_output().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed waiting for secret-tool: {err}"),
        )
    })?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(DcError::new(
            DcErrorCode::IoError,
            format!("secret-tool failed to save key: {}", stderr.trim()),
        ))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn os_delete_secret(account: &str) -> DcResult<bool> {
    use std::process::Command;

    let output = match Command::new("secret-tool")
        .args(["clear", "service", KEYRING_SERVICE_NAME, "account", account])
        .output()
    {
        Ok(out) => out,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Failed to clear Linux Secret Service entry: {err}"),
            ));
        }
    };

    Ok(output.status.success())
}

#[cfg(target_os = "windows")]
fn windows_dpapi_path(account: &str) -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(dc_core::default_config_dir);
    base.join("dev-commander")
        .join("keyring")
        .join(format!("{account}.dpapi"))
}

#[cfg(target_os = "windows")]
fn os_get_secret(account: &str) -> DcResult<Option<String>> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let path = windows_dpapi_path(account);
    if !path.is_file() {
        return Ok(None);
    }
    let encrypted_b64 =
        std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
    let trimmed = encrypted_b64.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let script = concat!(
        "Add-Type -AssemblyName System.Security; ",
        "$b64 = [Console]::In.ReadToEnd().Trim(); ",
        "$enc = [Convert]::FromBase64String($b64); ",
        "$raw = [System.Security.Cryptography.ProtectedData]::Unprotect($enc, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser); ",
        "[Console]::Out.Write([System.Text.Encoding]::UTF8.GetString($raw))"
    );
    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to query Windows DPAPI: {err}"),
            )
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(trimmed.as_bytes());
    }
    let output = child.wait_with_output().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed waiting for Windows DPAPI: {err}"),
        )
    })?;
    if output.status.success() {
        let val = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok((!val.is_empty()).then_some(val))
    } else {
        Ok(None)
    }
}

#[cfg(target_os = "windows")]
fn os_set_secret(account: &str, secret: &str) -> DcResult<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let script = concat!(
        "Add-Type -AssemblyName System.Security; ",
        "$raw = [System.Text.Encoding]::UTF8.GetBytes([Console]::In.ReadToEnd()); ",
        "$enc = [System.Security.Cryptography.ProtectedData]::Protect($raw, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser); ",
        "[Console]::Out.Write([Convert]::ToBase64String($enc))"
    );
    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to launch Windows DPAPI protector: {err}"),
            )
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(secret.as_bytes()).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed piping secret to Windows DPAPI: {err}"),
            )
        })?;
    }
    let output = child.wait_with_output().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed waiting for Windows DPAPI: {err}"),
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Windows DPAPI failed to protect key: {}", stderr.trim()),
        ));
    }
    let path = windows_dpapi_path(account);
    dc_core::atomic_write_bytes(&path, &output.stdout)
}

#[cfg(target_os = "windows")]
fn os_delete_secret(account: &str) -> DcResult<bool> {
    let path = windows_dpapi_path(account);
    if !path.exists() {
        return Ok(false);
    }
    std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
    Ok(true)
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
