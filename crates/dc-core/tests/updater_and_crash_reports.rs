use base64::Engine;
use dc_core::{
    CrashReportSource, CrashReportStore, DEFAULT_UPDATER_PUBKEY, DcErrorCode,
    ENTERPRISE_POLICY_FILE_NAME, ReleaseSettings, UpdateChannel, UpdateCheckStatus,
    UpdaterPolicySource, check_for_update_with_options, decode_minisign_public_key,
    download_and_verify_update_artifact, evaluate_updater_policy_with_env, is_newer_version,
    is_public_routable_ip, load_release_settings, read_log_entries, save_release_settings,
    scrub_crash_text_with_context, submit_scrubbed_crash_report, validate_crash_submit_endpoint,
    validate_updater_url, verify_minisign_signature,
};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Generates a fresh ephemeral Ed25519 keypair and encodes its public key + legacy (`Ed`)
/// Minisign signature in standard Tauri updater format.
fn generate_test_minisign_pair() -> (Ed25519KeyPair, [u8; 8], String) {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("ed25519 pkcs8");
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("ed25519 keypair");
    let key_id: [u8; 8] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];

    let mut pub_box = Vec::with_capacity(42);
    pub_box.extend_from_slice(b"Ed");
    pub_box.extend_from_slice(&key_id);
    pub_box.extend_from_slice(keypair.public_key().as_ref());
    let pub_line = base64::engine::general_purpose::STANDARD.encode(&pub_box);
    let pub_file = format!("untrusted comment: test key\n{pub_line}\n");
    let tauri_pubkey = base64::engine::general_purpose::STANDARD.encode(pub_file.as_bytes());

    (keypair, key_id, tauri_pubkey)
}

fn sign_test_minisign(keypair: &Ed25519KeyPair, key_id: &[u8; 8], payload: &[u8]) -> String {
    let raw_sig = keypair.sign(payload);
    let mut sig_box = Vec::with_capacity(74);
    sig_box.extend_from_slice(b"Ed");
    sig_box.extend_from_slice(key_id);
    sig_box.extend_from_slice(raw_sig.as_ref());
    let sig_line = base64::engine::general_purpose::STANDARD.encode(&sig_box);

    let trusted_comment = "timestamp:1765296000\tfile:dev-commander-1.1.0.tar.gz";
    let mut global_msg = Vec::with_capacity(64 + trusted_comment.len());
    global_msg.extend_from_slice(raw_sig.as_ref());
    global_msg.extend_from_slice(trusted_comment.as_bytes());
    let global_sig = keypair.sign(&global_msg);
    let global_line = base64::engine::general_purpose::STANDARD.encode(global_sig.as_ref());

    let sig_file = format!(
        "untrusted comment: signature from test key\n{sig_line}\ntrusted comment: {trusted_comment}\n{global_line}\n"
    );
    base64::engine::general_purpose::STANDARD.encode(sig_file.as_bytes())
}

type LoopbackRoute = (String, u16, Vec<(String, String)>, Vec<u8>);

async fn spawn_loopback_http_server(routes: Vec<LoopbackRoute>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let routes_clone = routes.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");

                let matched = routes_clone.iter().find(|(p, _, _, _)| p == path);
                let (status, headers, body) = match matched {
                    Some((_, s, h, b)) => (*s, h.clone(), b.clone()),
                    None => (404, vec![], b"not found".to_vec()),
                };

                let status_text = match status {
                    200 => "OK",
                    302 => "Found",
                    _ => "Not Found",
                };
                let mut resp = format!(
                    "HTTP/1.1 {status} {status_text}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (k, v) in headers {
                    resp.push_str(&format!("{k}: {v}\r\n"));
                }
                resp.push_str("\r\n");
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.write_all(&body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    format!("http://127.0.0.1:{}", addr.port())
}

#[test]
fn default_updater_pubkey_decodes_cleanly() {
    assert!(decode_minisign_public_key(DEFAULT_UPDATER_PUBKEY).is_ok());
}

#[test]
fn semver_comparison_handles_stable_and_prerelease() {
    assert!(is_newer_version("1.0.0", "1.1.0"));
    assert!(is_newer_version("1.0.0", "1.0.1"));
    assert!(is_newer_version("1.0.0", "2.0.0"));
    assert!(is_newer_version("1.0.0", "1.1.0-beta.1"));
    assert!(is_newer_version("1.1.0-beta.1", "1.1.0-beta.2"));
    assert!(is_newer_version("1.1.0-beta.2", "1.1.0"));
    assert!(!is_newer_version("1.0.0", "1.0.0"));
    assert!(!is_newer_version("1.1.0", "1.0.9"));
    assert!(!is_newer_version("1.1.0", "1.1.0-beta.9"));
}

#[test]
fn updater_url_validation_enforces_https_and_rejects_credentials() {
    assert!(
        validate_updater_url(
            "https://github.com/krocon/dev-commander/releases/latest/download/latest.json",
            false
        )
        .is_ok()
    );
    assert!(validate_updater_url("http://example.com/latest.json", false).is_err());
    assert!(validate_updater_url("http://example.com/latest.json", true).is_err());
    assert!(validate_updater_url("http://127.0.0.1:9999/latest.json", false).is_err());
    assert!(validate_updater_url("http://127.0.0.1:9999/latest.json", true).is_ok());
    assert!(validate_updater_url("file:///etc/passwd", true).is_err());
    assert!(validate_updater_url("https://user:pass@github.com/latest.json", true).is_err());
}

#[test]
fn release_settings_default_to_opt_in_false_and_roundtrip() {
    let tmp = TempDir::new().expect("tempdir");
    let defaults = load_release_settings(tmp.path()).expect("load defaults");
    assert!(defaults.auto_update_enabled);
    assert_eq!(defaults.update_channel, UpdateChannel::Stable);
    assert!(!defaults.crash_reporting_opt_in);
    assert!(!defaults.usage_telemetry_opt_in);
    assert!(defaults.crash_report_endpoint.is_none());

    let updated = ReleaseSettings {
        auto_update_enabled: false,
        update_channel: UpdateChannel::Beta,
        crash_reporting_opt_in: true,
        usage_telemetry_opt_in: false,
        crash_report_endpoint: Some("http://insecure.example/crash".to_string()),
    };
    let saved = save_release_settings(tmp.path(), updated).expect("save");
    assert!(!saved.auto_update_enabled);
    assert_eq!(saved.update_channel, UpdateChannel::Beta);
    // Non-HTTPS crash endpoints are stripped by sanitization.
    assert!(saved.crash_report_endpoint.is_none());
}

#[tokio::test]
async fn updater_end_to_end_verifies_valid_signature_and_rejects_tampered_artifact_or_signature() {
    let tmp = TempDir::new().expect("tempdir");
    let (keypair, key_id, pubkey) = generate_test_minisign_pair();
    let (_, _, other_pubkey) = generate_test_minisign_pair();

    let good_payload = b"dev-commander-1.1.0-signed-update-payload-bytes".to_vec();
    let mut tampered_payload = good_payload.clone();
    tampered_payload[0] ^= 0xFF;

    let valid_sig = sign_test_minisign(&keypair, &key_id, &good_payload);
    let mut tampered_sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(&valid_sig)
        .expect("decode sig");
    tampered_sig_bytes[48] = if tampered_sig_bytes[48] == b'A' {
        b'B'
    } else {
        b'A'
    };
    let tampered_sig = base64::engine::general_purpose::STANDARD.encode(&tampered_sig_bytes);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);

    let base_url = spawn_loopback_http_server(vec![
        (
            "/latest.json".to_string(),
            200,
            vec![("Content-Type".to_string(), "application/json".to_string())],
            serde_json::to_vec(&json!({
                "version": "1.1.0",
                "notes": "## [1.1.0]\n- Signed update test release notes",
                "pub_date": "2026-12-09T16:00:00Z",
                "platforms": {
                    "darwin-aarch64": {
                        "signature": valid_sig,
                        "url": format!("http://127.0.0.1:{port}/good.tar.gz")
                    }
                }
            }))
            .expect("json"),
        ),
        (
            "/good.tar.gz".to_string(),
            200,
            vec![(
                "Content-Type".to_string(),
                "application/octet-stream".to_string(),
            )],
            good_payload.clone(),
        ),
        (
            "/tampered.tar.gz".to_string(),
            200,
            vec![(
                "Content-Type".to_string(),
                "application/octet-stream".to_string(),
            )],
            tampered_payload.clone(),
        ),
        (
            "/oversized.tar.gz".to_string(),
            200,
            vec![(
                "Content-Type".to_string(),
                "application/octet-stream".to_string(),
            )],
            vec![b'X'; 4096],
        ),
        (
            "/bad-redirect".to_string(),
            302,
            vec![(
                "Location".to_string(),
                "http://evil.example.com/payload.tar.gz".to_string(),
            )],
            vec![],
        ),
    ])
    .await;

    // Re-create a dedicated server with exact bound port inside manifest JSON.
    let manifest_body = serde_json::to_vec(&json!({
        "version": "1.1.0",
        "notes": "## [1.1.0]\n- Signed update test release notes",
        "pub_date": "2026-12-09T16:00:00Z",
        "platforms": {
            "darwin-aarch64": {
                "signature": valid_sig,
                "url": format!("{base_url}/good.tar.gz")
            }
        }
    }))
    .expect("manifest");
    let manifest_server = spawn_loopback_http_server(vec![(
        "/latest.json".to_string(),
        200,
        vec![("Content-Type".to_string(), "application/json".to_string())],
        manifest_body,
    )])
    .await;

    let settings = ReleaseSettings::default();

    // 1. Installed 1.0.0 detects 1.1.0 as available.
    let outcome = check_for_update_with_options(
        tmp.path(),
        "1.0.0",
        &settings,
        true,
        Some(&format!("{manifest_server}/latest.json")),
        Some("darwin-aarch64"),
        true,
        Some(""),
    )
    .await
    .expect("update check succeeds");

    assert_eq!(outcome.status, UpdateCheckStatus::Available);
    assert_eq!(outcome.available_version.as_deref(), Some("1.1.0"));
    assert!(
        outcome
            .release_notes
            .contains("Signed update test release notes")
    );

    // 2. Downloading good artifact with valid signature succeeds.
    let verified = download_and_verify_update_artifact(
        tmp.path(),
        "1.1.0",
        outcome.download_url.as_deref().expect("url"),
        outcome.signature.as_deref().expect("sig"),
        &pubkey,
        true,
        1024 * 1024,
        Some(""),
    )
    .await
    .expect("valid signed artifact passes verification");
    assert_eq!(verified.byte_length, good_payload.len());
    assert_eq!(verified.bytes, good_payload);

    // 3. Tampered artifact bytes -> HARD cryptographic failure!
    let tampered_err = download_and_verify_update_artifact(
        tmp.path(),
        "1.1.0",
        &format!("{base_url}/tampered.tar.gz"),
        &valid_sig,
        &pubkey,
        true,
        1024 * 1024,
        Some(""),
    )
    .await
    .expect_err("tampered artifact MUST fail signature check");
    assert_eq!(tampered_err.code, DcErrorCode::PermissionDenied);

    // 4. Tampered signature -> HARD cryptographic failure!
    let bad_sig_err = verify_minisign_signature(&pubkey, &tampered_sig, &good_payload)
        .expect_err("tampered signature MUST fail");
    assert_eq!(bad_sig_err.code, DcErrorCode::PermissionDenied);

    // 5. Wrong public key -> HARD cryptographic failure!
    let wrong_key_err = verify_minisign_signature(&other_pubkey, &valid_sig, &good_payload)
        .expect_err("wrong public key MUST fail");
    assert_eq!(wrong_key_err.code, DcErrorCode::PermissionDenied);

    // 6. Redirect to non-loopback HTTP -> blocked!
    let redirect_err = download_and_verify_update_artifact(
        tmp.path(),
        "1.1.0",
        &format!("{base_url}/bad-redirect"),
        &valid_sig,
        &pubkey,
        true,
        1024 * 1024,
        Some(""),
    )
    .await
    .expect_err("redirect to non-loopback HTTP must be rejected");
    assert_eq!(redirect_err.code, DcErrorCode::IoError);

    // 7. Streaming byte limit -> blocked!
    let limit_err = download_and_verify_update_artifact(
        tmp.path(),
        "1.1.0",
        &format!("{base_url}/oversized.tar.gz"),
        &valid_sig,
        &pubkey,
        true,
        1024,
        Some(""),
    )
    .await
    .expect_err("oversized artifact must be rejected");
    assert_eq!(limit_err.code, DcErrorCode::InvalidInput);

    // 8. Policy disable via env var blocks check & download.
    let env_blocked = check_for_update_with_options(
        tmp.path(),
        "1.0.0",
        &settings,
        true,
        Some(&format!("{manifest_server}/latest.json")),
        Some("darwin-aarch64"),
        true,
        Some("1"),
    )
    .await
    .expect("policy returns DisabledByPolicy");
    assert_eq!(env_blocked.status, UpdateCheckStatus::DisabledByPolicy);
    assert_eq!(
        env_blocked.policy.source,
        Some(UpdaterPolicySource::Environment)
    );

    // 9. Policy disable via policy.json blocks check & download.
    std::fs::write(
        tmp.path().join(ENTERPRISE_POLICY_FILE_NAME),
        r#"{"disableAutoUpdater": true, "reason": "Managed by Corporate IT"}"#,
    )
    .expect("write policy");
    let file_policy = evaluate_updater_policy_with_env(tmp.path(), Some(""));
    assert!(file_policy.disabled);
    assert_eq!(file_policy.source, Some(UpdaterPolicySource::PolicyFile));
    assert_eq!(
        file_policy.reason.as_deref(),
        Some("Managed by Corporate IT")
    );

    let file_blocked = download_and_verify_update_artifact(
        tmp.path(),
        "1.1.0",
        &format!("{base_url}/good.tar.gz"),
        &valid_sig,
        &pubkey,
        true,
        1024 * 1024,
        Some(""),
    )
    .await
    .expect_err("policy.json must block downloads");
    assert_eq!(file_blocked.code, DcErrorCode::PermissionDenied);

    // 10. Malformed policy.json fails closed.
    std::fs::write(tmp.path().join(ENTERPRISE_POLICY_FILE_NAME), "{broken json")
        .expect("write broken policy");
    let malformed_policy = evaluate_updater_policy_with_env(tmp.path(), Some(""));
    assert!(malformed_policy.disabled);
}

#[test]
fn crash_report_scrubbing_removes_paths_usernames_secrets_and_code() {
    let raw = concat!(
        "Panic at /Users/alice/projects/secret-app/src/main.rs:42\n",
        "Also seen at C:\\Users\\bob\\work\\secret-app\\lib.ts and /home/charlie/.config\n",
        "User alice failed auth with Bearer eyJhbGciOiJIUzI1NiJ9.abcdef123456\n",
        "Keys: sk-ant-api03-1234567890abcdef123456, ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456, AKIAIOSFODNN7EXAMPLE\n",
        "password=SuperSecretPass123\n",
        "sourceCode: const secret = 'do not leak';\n",
        "```ts\nexport function proprietaryAlgo() { return 42; }\n```\n",
        "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQE\n-----END PRIVATE KEY-----"
    );

    let result = scrub_crash_text_with_context(
        raw,
        &[
            "/Users/alice/projects/secret-app",
            "C:\\Users\\bob\\work\\secret-app",
        ],
        Some("/Users/alice"),
        Some("alice"),
    );

    assert!(result.redactions >= 8, "redactions={}", result.redactions);
    assert!(!result.text.contains("alice"));
    assert!(!result.text.contains("bob"));
    assert!(!result.text.contains("charlie"));
    assert!(!result.text.contains("secret-app"));
    assert!(!result.text.contains("sk-ant-api03"));
    assert!(!result.text.contains("ghp_ABCDEF"));
    assert!(!result.text.contains("AKIAIOSFODNN7EXAMPLE"));
    assert!(!result.text.contains("SuperSecretPass123"));
    assert!(!result.text.contains("proprietaryAlgo"));
    assert!(!result.text.contains("do not leak"));
    assert!(!result.text.contains("MIIEvQIBADAN"));
    assert!(result.text.contains("<WORKSPACE>"));
    assert!(result.text.contains("<HOME>"));
    assert!(result.text.contains("[CODE_REDACTED]"));
    assert!(result.text.contains("[REDACTED]"));
}

#[test]
fn crash_report_store_persists_rotates_logs_previews_and_exports() {
    let tmp = TempDir::new().expect("tempdir");
    let store = CrashReportStore::with_max_reports(tmp.path(), 3);

    let mut ids = Vec::new();
    for i in 0..5 {
        let rec = store
            .record_crash(
                CrashReportSource::WebViewError,
                &format!(
                    "Crash #{i} at /Users/devuser/repo/app.ts with ghp_1234567890abcdefghijklmno"
                ),
                "at render (/Users/devuser/repo/app.ts:10:5)",
                "editor-tab",
                &["/Users/devuser/repo"],
            )
            .expect("record crash");
        assert!(!rec.summary.contains("devuser"));
        assert!(!rec.summary.contains("ghp_12345"));
        ids.push(rec.id);
    }

    // Rotation enforces max_reports = 3.
    let summaries = store.list_summaries().expect("list summaries");
    assert_eq!(summaries.len(), 3);

    // RotatingLogger also received mirrored error entries for the Error Logging Center.
    let logs = read_log_entries(tmp.path(), None, None, Some("Crash #"), Some(50))
        .expect("read rotating logs");
    assert!(logs.len() >= 5);
    assert!(logs.iter().all(|entry| !entry.message.contains("devuser")));

    // Preview & export latest report.
    let latest_id = &summaries[0].id;
    let preview = store.preview_report(latest_id).expect("preview");
    assert!(preview.scrubbed_json.contains("<WORKSPACE>"));
    assert!(!preview.scrubbed_json.contains("devuser"));

    let exported = store
        .export_report(latest_id, None)
        .expect("export to confined exports dir");
    assert!(std::path::Path::new(&exported.export_path).is_file());
    let on_disk = std::fs::read_to_string(&exported.export_path).expect("read exported");
    assert_eq!(on_disk, exported.scrubbed_json);

    // Path traversal ID is rejected.
    let bad_id = store
        .preview_report("../settings")
        .expect_err("path traversal must fail");
    assert_eq!(bad_id.code, DcErrorCode::InvalidInput);

    // Delete works.
    assert!(store.delete_report(latest_id).expect("delete"));
    assert_eq!(store.list_summaries().expect("list after delete").len(), 2);
}

#[tokio::test]
async fn crash_report_submit_enforces_opt_in_confirmation_https_ssrf_and_no_redirects() {
    use std::net::IpAddr;

    // SSRF IP classification checks.
    assert!(!is_public_routable_ip(
        "127.0.0.1".parse::<IpAddr>().expect("ip")
    ));
    assert!(!is_public_routable_ip(
        "10.0.0.1".parse::<IpAddr>().expect("ip")
    ));
    assert!(!is_public_routable_ip(
        "169.254.169.254".parse::<IpAddr>().expect("ip")
    ));
    assert!(!is_public_routable_ip(
        "192.168.1.5".parse::<IpAddr>().expect("ip")
    ));
    assert!(!is_public_routable_ip("::1".parse::<IpAddr>().expect("ip")));
    assert!(is_public_routable_ip(
        "1.1.1.1".parse::<IpAddr>().expect("ip")
    ));

    assert!(validate_crash_submit_endpoint("http://example.com/crash", false).is_err());
    assert!(validate_crash_submit_endpoint("https://user:pass@example.com/crash", false).is_err());

    let tmp = TempDir::new().expect("tempdir");
    let store = CrashReportStore::new(tmp.path());
    let rec = store
        .record_crash(
            CrashReportSource::WebViewError,
            "Submit test at /Users/alice/app.ts with sk-ant-1234567890abcdef",
            "stack",
            "ctx",
            &["/Users/alice"],
        )
        .expect("record");

    let server = spawn_loopback_http_server(vec![
        (
            "/ingest".to_string(),
            200,
            vec![("Content-Type".to_string(), "application/json".to_string())],
            b"{\"accepted\":true}".to_vec(),
        ),
        (
            "/redirect".to_string(),
            302,
            vec![(
                "Location".to_string(),
                "https://example.com/other".to_string(),
            )],
            vec![],
        ),
    ])
    .await;

    // 1. Default opt-in false -> PermissionDenied.
    let mut settings = ReleaseSettings {
        crash_reporting_opt_in: false,
        crash_report_endpoint: Some(format!("{server}/ingest")),
        ..ReleaseSettings::default()
    };
    let err = submit_scrubbed_crash_report(tmp.path(), &rec.id, &settings, true, true)
        .await
        .expect_err("opt-in false must be rejected");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 2. Opt-in true but confirmed false -> PermissionDenied.
    settings.crash_reporting_opt_in = true;
    let err = submit_scrubbed_crash_report(tmp.path(), &rec.id, &settings, false, true)
        .await
        .expect_err("unconfirmed submit must be rejected");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 3. Production SSRF guard rejects https://127.0.0.1 even with opt-in + confirmed.
    let ssrf_settings = ReleaseSettings {
        crash_reporting_opt_in: true,
        crash_report_endpoint: Some("https://127.0.0.1:4443/ingest".to_string()),
        ..ReleaseSettings::default()
    };
    let err = submit_scrubbed_crash_report(tmp.path(), &rec.id, &ssrf_settings, true, false)
        .await
        .expect_err("non-public IP must be blocked in production");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 4. Redirect -> forbidden (Policy::none).
    let redir_settings = ReleaseSettings {
        crash_reporting_opt_in: true,
        crash_report_endpoint: Some(format!("{server}/redirect")),
        ..ReleaseSettings::default()
    };
    let err = submit_scrubbed_crash_report(tmp.path(), &rec.id, &redir_settings, true, true)
        .await
        .expect_err("redirect must be rejected");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 5. Valid opt-in + confirmed submission succeeds and transmits scrubbed JSON only.
    let res = submit_scrubbed_crash_report(tmp.path(), &rec.id, &settings, true, true)
        .await
        .expect("valid scrubbed submit succeeds");
    assert_eq!(res.http_status, 200);
    assert!(!res.scrubbed_json.contains("alice"));
    assert!(!res.scrubbed_json.contains("sk-ant-123456"));
}
