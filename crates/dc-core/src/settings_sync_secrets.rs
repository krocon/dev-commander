//! Defense-in-depth secret stripping and fail-closed verification for Settings Sync.
//!
//! Ensures API keys, OAuth tokens, passwords, relay auth tokens, database credentials,
//! keychain references, SSH passphrases, private keys, and inline secret patterns are
//! NEVER exported into profile archives, sync folders, or sync Git repositories.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::security::scan_text_for_secrets;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Transparent audit summary of secrets stripped before exporting or syncing a profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncSecretStripReport {
    pub stripped_count: usize,
    #[serde(default)]
    pub stripped_paths: Vec<String>,
}

impl SyncSecretStripReport {
    pub fn record(&mut self, path: impl Into<String>) {
        self.stripped_count += 1;
        let path_str = path.into();
        if self.stripped_paths.len() < 128 && !self.stripped_paths.contains(&path_str) {
            self.stripped_paths.push(path_str);
        }
    }
}

/// Substrings (lowercased, stripped of `_` and `-`) identifying JSON object keys that may
/// carry secrets, credentials, or keychain references.
const SECRET_KEY_FRAGMENTS: &[&str] = &[
    "apikey",
    "authtoken",
    "relayauthtoken",
    "accesstoken",
    "refreshtoken",
    "oauthtoken",
    "oauth",
    "bearertoken",
    "bearer",
    "clientsecret",
    "secret",
    "password",
    "passwd",
    "passphrase",
    "privatekey",
    "sshkey",
    "sshpassphrase",
    "certkey",
    "signingkey",
    "encryptionkey",
    "keychain",
    "keyring",
    "credential",
    "authorization",
    "cookie",
    "connectionstring",
    "pem",
];

/// Keys that explicitly end with `token` or `pwd` (normalized) are also treated as sensitive,
/// while preserving harmless UI keys like `maxTokens`, `colorSchemeTokens`, `tokenBudget`, `tokenEstimate`.
const SAFE_TOKEN_KEYS: &[&str] = &[
    "maxtokens",
    "tokenbudget",
    "tokenestimate",
    "colorschemetokens",
    "tokencount",
    "tokens",
    "semantictokens",
    "tokenstyle",
    "tokenoverrides",
    "customtokens",
];

/// Returns `true` when a JSON property name represents a secret, credential, or keychain reference.
#[must_use]
pub fn is_secret_key_name(raw_key: &str) -> bool {
    let norm: String = raw_key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if norm.is_empty() || SAFE_TOKEN_KEYS.contains(&norm.as_str()) {
        return false;
    }
    if norm == "token" || norm == "pwd" || norm.ends_with("token") || norm.ends_with("pwd") {
        return true;
    }
    if norm == "xapikey" || norm == "headers" {
        return true;
    }
    SECRET_KEY_FRAGMENTS
        .iter()
        .any(|fragment| norm.contains(fragment))
}

/// Returns `true` when a string value looks like a raw credential, private key, JWT, or URI password.
#[must_use]
pub fn looks_like_secret_value(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() < 8 {
        return false;
    }
    if !scan_text_for_secrets("settings-sync.json", trimmed).is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }
    if lower.starts_with("bearer ") && trimmed.len() >= 16 {
        return true;
    }
    if lower.starts_with("basic ") && trimmed.len() >= 14 {
        return true;
    }
    if trimmed.starts_with("sk-")
        || trimmed.starts_with("sk-ant-")
        || trimmed.starts_with("sk-proj-")
        || trimmed.starts_with("ghp_")
        || trimmed.starts_with("gho_")
        || trimmed.starts_with("github_pat_")
        || trimmed.starts_with("glpat-")
        || trimmed.starts_with("AIza")
        || trimmed.starts_with("AKIA")
        || trimmed.starts_with("xoxb-")
        || trimmed.starts_with("xoxp-")
        || trimmed.starts_with("xoxa-")
    {
        return trimmed.len() >= 16;
    }
    if is_jwt_like(trimmed) {
        return true;
    }
    if has_embedded_uri_password(trimmed) {
        return true;
    }
    false
}

fn is_jwt_like(s: &str) -> bool {
    if !s.starts_with("eyJ") || s.contains(char::is_whitespace) {
        return false;
    }
    let mut parts = s.split('.');
    let (Some(p1), Some(p2), Some(p3), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    p1.len() >= 10
        && p2.len() >= 10
        && p3.len() >= 10
        && [p1, p2, p3].iter().all(|part| {
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
        })
}

fn has_embedded_uri_password(s: &str) -> bool {
    let Some(scheme_pos) = s.find("://") else {
        return false;
    };
    let after_scheme = &s[scheme_pos + 3..];
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme);
    let Some(at_pos) = authority.rfind('@') else {
        return false;
    };
    let userinfo = &authority[..at_pos];
    if let Some(colon_pos) = userinfo.find(':') {
        let pass = &userinfo[colon_pos + 1..];
        return !pass.is_empty();
    }
    false
}

/// Recursively removes all secret keys and secret-looking string values from a JSON document,
/// recording every stripped JSON path in `report`.
pub fn strip_secrets_from_json(
    value: &mut Value,
    path_prefix: &str,
    report: &mut SyncSecretStripReport,
) {
    match value {
        Value::Object(map) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let child_path = if path_prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{path_prefix}.{key}")
                };
                if is_secret_key_name(&key) {
                    map.remove(&key);
                    report.record(child_path);
                    continue;
                }
                if let Some(child) = map.get_mut(&key) {
                    if let Value::String(text) = child
                        && looks_like_secret_value(text)
                    {
                        map.remove(&key);
                        report.record(child_path);
                        continue;
                    }
                    strip_secrets_from_json(child, &child_path, report);
                }
            }
        }
        Value::Array(items) => {
            let mut idx = 0usize;
            while idx < items.len() {
                let child_path = format!("{path_prefix}[{idx}]");
                if let Value::String(text) = &items[idx]
                    && looks_like_secret_value(text)
                {
                    items.remove(idx);
                    report.record(child_path);
                    continue;
                }
                strip_secrets_from_json(&mut items[idx], &child_path, report);
                idx += 1;
            }
        }
        Value::String(text) => {
            if looks_like_secret_value(text) {
                text.clear();
                report.record(path_prefix.to_string());
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Fail-closed Layer-4 verification run on final serialized profile JSON before writing to disk
/// or committing to a sync Git repository.
pub fn assert_no_secrets_in_serialized_json(serialized_json: &str) -> DcResult<()> {
    let findings = scan_text_for_secrets("dev-commander-profile.json", serialized_json);
    if !findings.is_empty() {
        let mut params = BTreeMap::new();
        params.insert("count".to_string(), findings.len().to_string());
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.syncSecretDetected",
            params,
            format!(
                "Blocked settings export/sync: detected {} potential secret(s) in serialized payload.",
                findings.len()
            ),
        ));
    }
    let parsed: Value = serde_json::from_str(serialized_json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid serialized settings JSON: {err}"),
        )
    })?;
    let mut probe = parsed;
    let mut audit = SyncSecretStripReport::default();
    strip_secrets_from_json(&mut probe, "", &mut audit);
    if audit.stripped_count > 0 {
        let mut params = BTreeMap::new();
        params.insert("count".to_string(), audit.stripped_count.to_string());
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.syncSecretDetected",
            params,
            format!(
                "Blocked settings export/sync: detected {} sensitive field(s) ({})",
                audit.stripped_count,
                audit.stripped_paths.join(", ")
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_all_secret_categories_and_preserves_safe_settings() {
        let mut doc = json!({
            "appearance": { "ideThemeId": "islands-dark", "uiZoom": 110 },
            "ai": {
                "maxTokens": 8192,
                "apiKey": "sk-proj-1234567890abcdefghijklmnop",
                "oauthToken": "ya29.a0AfH6SMBxSecretOAuthTokenValue",
                "refreshToken": "1//0gRefreshTokenValue123456",
                "keychainAccount": "anthropic:default",
                "secretAccount": "dc-openai-key",
                "headers": { "Authorization": "Bearer super-secret-jwt" }
            },
            "collab": {
                "relayUrl": "wss://relay.example.com",
                "relayAuthToken": "relay-secret-99999999"
            },
            "database": {
                "host": "localhost",
                "dbPassword": "super-secret-db-password",
                "connectionString": "postgres://admin:s3cr3tPass@db.internal:5432/app",
                "customUrl": "postgresql://user:hiddenpass@10.0.0.5:5432/prod"
            },
            "ssh": {
                "sshPassphrase": "my-ssh-passphrase",
                "privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA...\n-----END OPENSSH PRIVATE KEY-----",
                "inlinePem": "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----"
            },
            "misc": {
                "embeddedApiKey": "sk-ant-api03-1234567890abcdefghijklmnop",
                "embeddedGh": "ghp_1234567890abcdefghijklmnopqrstuvwxyz",
                "embeddedJwt": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
            }
        });

        let mut report = SyncSecretStripReport::default();
        strip_secrets_from_json(&mut doc, "", &mut report);

        assert!(report.stripped_count >= 14);
        assert_eq!(doc["appearance"]["ideThemeId"], "islands-dark");
        assert_eq!(doc["ai"]["maxTokens"], 8192);
        assert_eq!(doc["collab"]["relayUrl"], "wss://relay.example.com");
        assert_eq!(doc["database"]["host"], "localhost");

        let serialized = serde_json::to_string(&doc).expect("serialize");
        for forbidden in [
            "sk-proj-",
            "sk-ant-",
            "ya29.",
            "RefreshToken",
            "anthropic:default",
            "dc-openai-key",
            "relay-secret-",
            "super-secret-db-password",
            "s3cr3tPass",
            "hiddenpass",
            "my-ssh-passphrase",
            "PRIVATE KEY",
            "ghp_",
            "eyJhbGciOi",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "leaked secret fragment: {forbidden}"
            );
        }
        assert!(assert_no_secrets_in_serialized_json(&serialized).is_ok());
    }

    #[test]
    fn post_serialize_check_blocks_leaked_secret_fail_closed() {
        let leaked = r#"{"note":"sk-ant-api03-1234567890abcdefghijklmnop"}"#;
        let err = assert_no_secrets_in_serialized_json(leaked).expect_err("must reject");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.syncSecretDetected")
        );
    }
}
