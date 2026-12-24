use super::os_server_watch::spawn_static_server;
use super::workspace_fs::LARGE_FILE_PREVIEW_BYTES;
use super::*;
use tauri::Manager;
use tempfile::TempDir;

#[tokio::test]
async fn app_info_and_themes_commands_return_data() {
    let info = get_app_info().await.expect("get_app_info");
    assert_eq!(info.name, "Dev Commander");

    let themes = list_themes().await.expect("list_themes");
    assert_eq!(themes.len(), 25);
    assert!(themes.iter().any(|t| t.id == "2026-dark-mid"));

    let shells = detect_shell_profiles(None, None)
        .await
        .expect("detect_shell_profiles");
    assert!(!shells.is_empty());
}

#[tokio::test]
async fn settings_and_layout_commands_roundtrip() {
    let dir = TempDir::new().expect("temp dir");
    let _cfg_guard = crate::trust::TestTrustDirGuard::new(dir.path());

    let mut settings = load_appearance_settings().await.expect("load settings");
    settings.ide_theme_id = "moonlight".to_string();
    settings.ui_zoom = 115;

    let saved_settings = save_appearance_settings(settings)
        .await
        .expect("save settings");
    assert_eq!(saved_settings.ide_theme_id, "moonlight");
    assert_eq!(saved_settings.ui_zoom, 115);

    let mut layout = load_workspace_layout().await.expect("load layout");
    layout.left_dock.size_px = 300;
    let saved_layout = save_workspace_layout(layout).await.expect("save layout");
    assert_eq!(saved_layout.left_dock.size_px, 300);
}

#[test]
fn validate_external_url_allows_http_and_https_only() {
    assert_eq!(
        validate_external_url("  http://localhost:1460  ").expect("valid http"),
        "http://localhost:1460"
    );
    assert_eq!(
        validate_external_url("https://example.com/path?q=1").expect("valid https"),
        "https://example.com/path?q=1"
    );
    assert!(validate_external_url("").is_err());
    assert!(validate_external_url("javascript:alert(1)").is_err());
    assert!(validate_external_url("file:///etc/passwd").is_err());
    assert!(validate_external_url("http://localhost:1460\nmalicious").is_err());
}

#[test]
fn static_web_server_serves_html_and_blocks_path_traversal() {
    use std::io::{Read, Write};

    let dir = TempDir::new().expect("temp dir");
    std::fs::write(
        dir.path().join("index.html"),
        "<h1>Hello Dev Commander</h1>",
    )
    .expect("write index.html");

    let preview_ports = Arc::new(RwLock::new(BTreeSet::new()));
    let server =
        spawn_static_server(dir.path(), Arc::clone(&preview_ports)).expect("spawn static server");
    assert!(server.port > 0);
    assert!(
        preview_ports
            .read()
            .expect("read preview ports")
            .contains(&server.port)
    );

    let mut stream = std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("connect");
    stream
        .write_all(b"GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .expect("write request");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read response");
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    assert!(response.contains("text/html"));
    assert!(response.contains("<h1>Hello Dev Commander</h1>"));

    let mut traversal =
        std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("connect traversal");
    traversal
        .write_all(b"GET /../../etc/passwd HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .expect("write traversal");
    let mut bad_resp = String::new();
    traversal
        .read_to_string(&mut bad_resp)
        .expect("read traversal");
    assert!(
        bad_resp.starts_with("HTTP/1.1 403") || bad_resp.starts_with("HTTP/1.1 404"),
        "unexpected traversal response: {bad_resp}"
    );
}

#[tokio::test]
async fn read_text_file_blocks_silent_truncation_over_16mb_and_safe_variant_sets_read_only() {
    let dir = TempDir::new().expect("temp dir");
    let huge_path = dir.path().join("huge.log");
    // Create a sparse/filled >16 MB file (16.5 MB).
    let payload = vec![b'A'; 16 * 1024 * 1024 + 512 * 1024];
    std::fs::write(&huge_path, &payload).expect("write >16MB file");
    let huge_str = huge_path.to_string_lossy().into_owned();

    let err = read_text_file(huge_str.clone())
        .await
        .expect_err("read_text_file must reject >16MB files");
    assert_eq!(err.code, DcErrorCode::InvalidInput);

    let safe = read_text_file_safe(huge_str)
        .await
        .expect("read_text_file_safe succeeds");
    assert!(safe.truncated);
    assert!(safe.read_only);
    assert!(safe.warning.is_some());
    assert_eq!(safe.byte_len, payload.len() as u64);
    assert!(safe.content.len() <= LARGE_FILE_PREVIEW_BYTES);
}

#[tokio::test]
async fn backend_workspace_trust_blocks_writes_and_deletes_until_trusted() {
    let ws = TempDir::new().expect("ws dir");
    let cfg = TempDir::new().expect("cfg dir");
    let forged_cfg = TempDir::new().expect("forged cfg dir");
    let _trust_guard = crate::trust::TestTrustDirGuard::new(cfg.path());
    let file_path = ws.path().join("notes.txt");
    let file_str = file_path.to_string_lossy().into_owned();
    let ws_str = ws.path().to_string_lossy().into_owned();

    let app = tauri::test::mock_app();
    app.manage(BackendState::default());
    let state = app.state::<BackendState>();

    // Even if a separate forged trust store trusts ws, the Rust-owned trust store MUST reject writes.
    dc_core::trust_folder(forged_cfg.path(), ws.path()).expect("forged trust");
    let forged_err = write_text_file(file_str.clone(), "hello".to_string(), state.clone())
        .await
        .expect_err("forged trust store must not bypass workspace trust");
    assert_eq!(forged_err.code, DcErrorCode::PermissionDenied);

    // Untrusted workspace must reject writes and deletes.
    let write_err = write_text_file(file_str.clone(), "hello".to_string(), state.clone())
        .await
        .expect_err("untrusted write must fail");
    assert_eq!(write_err.code, DcErrorCode::PermissionDenied);

    // After trusting folder in the real trust store, writes succeed.
    dc_core::trust_folder(cfg.path(), ws.path()).expect("trust folder");
    write_text_file(file_str.clone(), "hello".to_string(), state.clone())
        .await
        .expect("trusted write succeeds");
    assert_eq!(std::fs::read_to_string(&file_path).expect("read"), "hello");

    // After revoking trust, delete is blocked again.
    dc_core::revoke_trust(cfg.path(), ws.path()).expect("revoke trust");
    let del_err = delete_fs_entry(file_str, ws_str, true, state)
        .await
        .expect_err("revoked trust delete must fail");
    assert_eq!(del_err.code, DcErrorCode::PermissionDenied);
    assert!(file_path.exists());
}

#[test]
fn validate_associated_app_path_rejects_invalid_and_accepts_existing() {
    let empty = validate_associated_app_path("   ").expect_err("empty path must fail");
    assert_eq!(empty.code, DcErrorCode::InvalidPath);

    let ctrl = validate_associated_app_path("/tmp/foo\nbar").expect_err("control char must fail");
    assert_eq!(ctrl.code, DcErrorCode::InvalidPath);

    let dir = TempDir::new().expect("temp dir");
    let missing = dir.path().join("does-not-exist.json");
    let missing_err = validate_associated_app_path(&missing.to_string_lossy())
        .expect_err("missing path must fail");
    assert_eq!(missing_err.code, DcErrorCode::NotFound);

    let existing = dir.path().join("sample.json");
    std::fs::write(&existing, "{}").expect("write sample");
    let ok =
        validate_associated_app_path(&existing.to_string_lossy()).expect("existing path succeeds");
    assert_eq!(ok, existing);
}
