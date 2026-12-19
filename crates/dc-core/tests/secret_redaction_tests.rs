use dc_core::{
    SyncSecretStripReport, looks_like_secret_value, redact_secrets_in_text, scan_text_for_secrets,
    strip_secrets_from_json,
};
use serde_json::json;

#[test]
fn redacts_all_github_and_gitlab_token_prefixes_and_authorization_headers() {
    let tokens = [
        concat!("ghp", "_", "1234567890abcdefghij1234567890abcdef"),
        concat!("gho", "_", "1234567890abcdefghij1234567890abcdef"),
        concat!("ghu", "_", "1234567890abcdefghij1234567890abcdef"),
        concat!("ghs", "_", "1234567890abcdefghij1234567890abcdef"),
        concat!("github_pat", "_", "11ABCDEFG0123456789_abcdefghijklmnop"),
        concat!("glpat", "-", "AbCdEf1234567890_-xy"),
    ];

    for token in tokens {
        let line = format!("failed request using {token} on host");
        let redacted = redact_secrets_in_text(&line);
        assert!(
            !redacted.contains(token),
            "token {token} leaked in redacted output: {redacted}"
        );
        assert!(
            redacted.contains("[REDACTED]"),
            "expected [REDACTED] marker for {token}: {redacted}"
        );

        let findings = scan_text_for_secrets("config.txt", &line);
        assert!(
            !findings.is_empty(),
            "expected secret scanner finding for {token}"
        );
        assert!(
            findings.iter().all(|f| !f.redacted_preview.contains(token)),
            "scanner preview must never contain raw token {token}"
        );
    }

    for header in [
        "Authorization: Bearer super_secret_bearer_token_999",
        "authorization: Basic dXNlcjpzZWNyZXRwYXNz",
        "Authorization: token legacy_opaque_secret_value",
    ] {
        let redacted = redact_secrets_in_text(header);
        assert!(
            redacted.contains("[REDACTED]"),
            "expected [REDACTED] for {header}: {redacted}"
        );
        assert!(
            !redacted.contains("super_secret_bearer_token_999")
                && !redacted.contains("dXNlcjpzZWNyZXRwYXNz")
                && !redacted.contains("legacy_opaque_secret_value"),
            "header secret leaked: {redacted}"
        );
    }
}

#[test]
fn settings_sync_preserves_default_clone_protocol_while_stripping_directory_and_tokens() {
    let mut doc = json!({
        "versionControl": {
            "defaultCloneDirectory": "/Users/dev/src",
            "defaultCloneProtocol": "ssh",
            "signCommits": true,
            "hostingToken": "ghp_1234567890abcdefghij1234567890abcdef",
            "notes": "ghu_short12345678"
        }
    });
    assert!(looks_like_secret_value("ghu_short12345678"));
    let mut report = SyncSecretStripReport::default();
    strip_secrets_from_json(&mut doc, "", &mut report);

    assert_eq!(doc["versionControl"]["defaultCloneProtocol"], json!("ssh"));
    assert_eq!(doc["versionControl"]["signCommits"], json!(true));
    assert!(doc["versionControl"].get("hostingToken").is_none());
    assert!(doc["versionControl"].get("notes").is_none());
    assert!(report.stripped_count >= 2);
}
