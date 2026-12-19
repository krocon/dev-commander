//! Cross-platform OS keyring and secret-storage abstractions (`crates/dc-core`).
//!
//! Provides a single shared native credential-store implementation parameterized by
//! [`OsKeyringConfig`] so AI provider keys (`dev.devcommander.ai-keys`) and VCS hosting tokens
//! (`dev.devcommander.vcs-tokens`) share one audited keyring backend without duplicating OS code.
//!
//! Secrets are never serialized into settings JSON, never logged, and never passed on process
//! command-line arguments (all secret writes stream over piped `stdin`).
//!
//! - **macOS**: `/usr/bin/security -i` with hex-encoded `-X` over stdin + `find/delete-generic-password`.
//! - **Linux**: Freedesktop Secret Service via `secret-tool` (`store` reads secret from stdin).
//! - **Windows**: PowerShell DPAPI (`ProtectedData::Protect` scoped to `CurrentUser`), writing
//!   only OS-encrypted ciphertext under `%LOCALAPPDATA%\dev-commander\keyring\`.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// Abstract secret storage backend so unit tests and isolated harnesses never touch the real OS keyring.
pub trait SecretStore: Send + Sync {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>>;
    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()>;
    fn delete_secret(&self, account: &str) -> DcResult<bool>;
}

/// Service namespace and platform metadata for [`ServiceKeyringStore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsKeyringConfig {
    /// Service name stored in macOS Keychain / Linux Secret Service.
    pub service_name: &'static str,
    /// Human-readable label prefix shown in OS keyring viewers (e.g. `"Dev Commander VCS Token"`).
    pub label_prefix: &'static str,
    /// Optional subdirectory under `%LOCALAPPDATA%\dev-commander\keyring\` on Windows.
    /// `None` writes directly into `keyring\` (preserving backwards compatibility for AI keys).
    pub windows_subdir: Option<&'static str>,
}

/// Validates a keyring account key (safe ASCII identifier without path separators or control chars).
pub fn validate_keyring_account(account: &str) -> DcResult<String> {
    let trimmed = account.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.starts_with('.')
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Keyring account key must be 1-128 safe ASCII characters ([A-Za-z0-9._-])",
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
            "Secret value must not be empty",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Secret value must not contain control characters or newlines",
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
pub fn build_macos_security_add_stdin(
    service: &str,
    label_prefix: &str,
    account: &str,
    secret: &str,
) -> String {
    let hex = encode_hex_lower(secret.as_bytes());
    format!(
        "add-generic-password -U -a \"{account}\" -s \"{service}\" -l \"{label_prefix} ({account})\" -X \"{hex}\"\n"
    )
}

/// Deterministic in-memory secret store for tests and isolated environments.
#[derive(Debug, Default)]
pub struct InMemoryKeyringStore {
    entries: RwLock<HashMap<String, String>>,
}

impl InMemoryKeyringStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemoryKeyringStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_keyring_account(account)?;
        let guard = self
            .entries
            .read()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        Ok(guard.get(&key).cloned())
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_keyring_account(account)?;
        let value = validate_secret_value(secret)?;
        let mut guard = self
            .entries
            .write()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        guard.insert(key, value);
        Ok(())
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_keyring_account(account)?;
        let mut guard = self
            .entries
            .write()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        Ok(guard.remove(&key).is_some())
    }
}

/// Isolated JSON-file secret store strictly for automated tests and debug-only `desktop-e2e`
/// runs so test suites never touch the developer's or CI host's real OS keyring.
#[derive(Debug, Clone)]
pub struct FileTestSecretStore {
    path: PathBuf,
}

impl FileTestSecretStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load_map(&self) -> DcResult<BTreeMap<String, String>> {
        Ok(read_json_optional::<BTreeMap<String, String>>(&self.path)?.unwrap_or_default())
    }
}

impl SecretStore for FileTestSecretStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_keyring_account(account)?;
        Ok(self.load_map()?.get(&key).cloned())
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_keyring_account(account)?;
        let value = validate_secret_value(secret)?;
        let mut map = self.load_map()?;
        map.insert(key, value);
        atomic_write_json(&self.path, &map)
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_keyring_account(account)?;
        let mut map = self.load_map()?;
        let removed = map.remove(&key).is_some();
        atomic_write_json(&self.path, &map)?;
        Ok(removed)
    }
}

/// Native OS keyring store backed by macOS Keychain, Linux Secret Service, or Windows DPAPI,
/// scoped to a specific [`OsKeyringConfig`].
#[derive(Debug, Clone, Copy)]
pub struct ServiceKeyringStore {
    config: OsKeyringConfig,
}

impl ServiceKeyringStore {
    pub const fn new(config: OsKeyringConfig) -> Self {
        Self { config }
    }
}

impl SecretStore for ServiceKeyringStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let key = validate_keyring_account(account)?;
        os_get_secret(&self.config, &key)
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let key = validate_keyring_account(account)?;
        let value = validate_secret_value(secret)?;
        os_set_secret(&self.config, &key, &value)
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let key = validate_keyring_account(account)?;
        os_delete_secret(&self.config, &key)
    }
}

#[cfg(target_os = "macos")]
fn os_get_secret(config: &OsKeyringConfig, account: &str) -> DcResult<Option<String>> {
    use std::process::Command;

    let output = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-a",
            account,
            "-s",
            config.service_name,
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
        Ok((!val.is_empty()).then_some(val))
    } else if output.status.code() == Some(44) {
        // errSecItemNotFound
        Ok(None)
    } else {
        // User denied keychain access or keychain locked: treat as unavailable rather than crashing UI.
        Ok(None)
    }
}

#[cfg(target_os = "macos")]
fn os_set_secret(config: &OsKeyringConfig, account: &str, secret: &str) -> DcResult<()> {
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

    let cmd =
        build_macos_security_add_stdin(config.service_name, config.label_prefix, account, secret);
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
            format!("macOS Keychain refused to store secret: {}", stderr.trim()),
        ))
    }
}

#[cfg(target_os = "macos")]
fn os_delete_secret(config: &OsKeyringConfig, account: &str) -> DcResult<bool> {
    use std::process::Command;

    let output = Command::new("/usr/bin/security")
        .args([
            "delete-generic-password",
            "-a",
            account,
            "-s",
            config.service_name,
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
                "Failed to remove secret from macOS Keychain: {}",
                stderr.trim()
            ),
        ))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn os_get_secret(config: &OsKeyringConfig, account: &str) -> DcResult<Option<String>> {
    use std::process::Command;

    let output = match Command::new("secret-tool")
        .args(["lookup", "service", config.service_name, "account", account])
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
fn os_set_secret(config: &OsKeyringConfig, account: &str, secret: &str) -> DcResult<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let label = format!("{} ({account})", config.label_prefix);
    let mut child = Command::new("secret-tool")
        .args([
            "store",
            "--label",
            &label,
            "service",
            config.service_name,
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
                    "Linux Secret Service (`secret-tool`) unavailable: {err}. Install libsecret-tools."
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
            format!("secret-tool failed to save secret: {}", stderr.trim()),
        ))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn os_delete_secret(config: &OsKeyringConfig, account: &str) -> DcResult<bool> {
    use std::process::Command;

    let output = match Command::new("secret-tool")
        .args(["clear", "service", config.service_name, "account", account])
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
fn windows_dpapi_path(config: &OsKeyringConfig, account: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(crate::fs::default_config_dir);
    let mut dir = base.join("dev-commander").join("keyring");
    if let Some(sub) = config.windows_subdir {
        dir = dir.join(sub);
    }
    dir.join(format!("{account}.dpapi"))
}

#[cfg(target_os = "windows")]
fn os_get_secret(config: &OsKeyringConfig, account: &str) -> DcResult<Option<String>> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let path = windows_dpapi_path(config, account);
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
        .creation_flags(CREATE_NO_WINDOW)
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
fn os_set_secret(config: &OsKeyringConfig, account: &str, secret: &str) -> DcResult<()> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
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
        .creation_flags(CREATE_NO_WINDOW)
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
            format!("Windows DPAPI failed to protect secret: {}", stderr.trim()),
        ));
    }
    let path = windows_dpapi_path(config, account);
    crate::fs::atomic_write_bytes(&path, &output.stdout)
}

#[cfg(target_os = "windows")]
fn os_delete_secret(config: &OsKeyringConfig, account: &str) -> DcResult<bool> {
    let path = windows_dpapi_path(config, account);
    if !path.exists() {
        return Ok(false);
    }
    std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn in_memory_and_file_test_secret_stores_roundtrip_and_validate() {
        let mem = InMemoryKeyringStore::new();
        assert_eq!(mem.get_secret("vcs-acc-1").expect("get"), None);
        mem.set_secret("vcs-acc-1", "ghp_exampleToken1234567890")
            .expect("set");
        assert_eq!(
            mem.get_secret("vcs-acc-1").expect("get"),
            Some("ghp_exampleToken1234567890".to_string())
        );
        assert!(mem.delete_secret("vcs-acc-1").expect("delete"));
        assert!(!mem.delete_secret("vcs-acc-1").expect("delete twice"));

        assert!(mem.set_secret("../escape", "secret").is_err());
        assert!(mem.set_secret(".hidden", "secret").is_err());
        assert!(mem.set_secret("bad key", "secret").is_err());
        assert!(mem.set_secret("vcs-acc-1", "   ").is_err());
        assert!(mem.set_secret("vcs-acc-1", "a\nb").is_err());

        let tmp = TempDir::new().expect("tmp");
        let file_store = FileTestSecretStore::new(tmp.path().join("secrets.json"));
        file_store
            .set_secret("vcs-acc-2", "glpat-exampleToken123456")
            .expect("file set");
        assert_eq!(
            file_store.get_secret("vcs-acc-2").expect("file get"),
            Some("glpat-exampleToken123456".to_string())
        );
        assert!(file_store.delete_secret("vcs-acc-2").expect("file delete"));
        assert_eq!(file_store.get_secret("vcs-acc-2").expect("file gone"), None);
    }

    #[test]
    fn macos_security_command_hex_encodes_secret_for_custom_service() {
        let secret = "ghp_\"quoted\"$secret!";
        let cmd = build_macos_security_add_stdin(
            "dev.devcommander.vcs-tokens",
            "Dev Commander VCS Token",
            "vcs-abc123",
            secret,
        );
        assert!(cmd.contains("-s \"dev.devcommander.vcs-tokens\""));
        assert!(cmd.contains("-a \"vcs-abc123\""));
        assert!(cmd.contains(&format!("-X \"{}\"", encode_hex_lower(secret.as_bytes()))));
        assert!(!cmd.contains(secret));
    }
}
