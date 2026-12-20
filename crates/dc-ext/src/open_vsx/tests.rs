use super::*;
use std::io::{Cursor, Write};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn build_test_vsix(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        let options = SimpleFileOptions::default();
        for (name, data) in entries {
            writer.start_file(*name, options).expect("start zip file");
            writer.write_all(data).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

async fn start_mock_open_vsx_server(vsix_bytes: Vec<u8>, vsix_sha256: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock open-vsx server");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://127.0.0.1:{}", addr.port());
    let base_clone = base_url.clone();

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let vsix = vsix_bytes.clone();
            let sha = vsix_sha256.clone();
            let origin = base_clone.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");

                let (status, content_type, body): (&str, &str, Vec<u8>) =
                    if path.starts_with("/api/-/search") {
                        let json = serde_json::json!({
                            "offset": 0,
                            "totalSize": 1,
                            "extensions": [{
                                "namespace": "rust-lang",
                                "name": "rust-analyzer",
                                "displayName": "rust-analyzer",
                                "version": "0.4.2100",
                                "description": "Rust language support for Dev Commander",
                                "timestamp": "2026-12-01T12:00:00Z",
                                "verified": true,
                                "downloadCount": 1250000,
                                "averageRating": 4.9,
                                "categories": ["Programming Languages"],
                                "sha256": sha
                            }]
                        });
                        (
                            "200 OK",
                            "application/json",
                            serde_json::to_vec(&json).unwrap_or_default(),
                        )
                    } else if path == "/api/rust-lang/rust-analyzer" {
                        let json = serde_json::json!({
                            "namespace": "rust-lang",
                            "name": "rust-analyzer",
                            "displayName": "rust-analyzer",
                            "version": "0.4.2100",
                            "description": "Rust language support for Dev Commander",
                            "timestamp": "2026-12-01T12:00:00Z",
                            "verified": true,
                            "downloadCount": 1250000,
                            "averageRating": 4.9,
                            "categories": ["Programming Languages"],
                            "license": "MIT",
                            "files": {
                                "download": format!("{origin}/files/rust-analyzer.vsix"),
                                "sha256": format!("{origin}/files/rust-analyzer.vsix.sha256")
                            },
                            "allVersions": {
                                "latest": format!("{origin}/api/rust-lang/rust-analyzer/0.4.2100"),
                                "0.4.2100": format!("{origin}/api/rust-lang/rust-analyzer/0.4.2100")
                            }
                        });
                        (
                            "200 OK",
                            "application/json",
                            serde_json::to_vec(&json).unwrap_or_default(),
                        )
                    } else if path == "/files/rust-analyzer.vsix" {
                        ("200 OK", "application/octet-stream", vsix)
                    } else if path == "/files/rust-analyzer.vsix.sha256" {
                        (
                            "200 OK",
                            "text/plain",
                            format!("{sha}  rust-analyzer.vsix\n").into_bytes(),
                        )
                    } else {
                        ("404 Not Found", "text/plain", b"not found".to_vec())
                    };

                let headers = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(headers.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            });
        }
    });

    base_url
}

#[tokio::test]
async fn open_vsx_search_download_sha256_extract_and_uninstall_roundtrip() {
    let vsix = build_test_vsix(&[
        (
            "extension/package.json",
            br#"{"name":"rust-analyzer","version":"0.4.2100"}"#,
        ),
        ("extension/README.md", b"# rust-analyzer\n"),
    ]);
    let sha = compute_sha256_hex(&vsix);
    let base_url = start_mock_open_vsx_server(vsix, sha.clone()).await;

    let client = OpenVsxClient::with_base_url(base_url).expect("create OpenVsxClient");

    // 1. Live search
    let results = client
        .search(&MarketplaceSearchQuery {
            query: "rust".to_string(),
            page: 1,
            page_size: 10,
            ..MarketplaceSearchQuery::default()
        })
        .await
        .expect("live open-vsx search");
    assert_eq!(results.total_count, 1);
    assert_eq!(results.items[0].id, "rust-lang.rust-analyzer");
    assert_eq!(results.items[0].version, "0.4.2100");
    assert!(results.items[0].verified_publisher);

    // 2. Download, SHA-256 verify (via .sha256 endpoint), extract & lockfile
    let storage = TempDir::new().expect("storage temp dir");
    let installed = client
        .download_and_install_vsix(
            &VsixInstallRequest {
                package_id: "rust-lang.rust-analyzer".to_string(),
                version: None,
                download_url: None,
                expected_sha256: None,
                workspace_trusted: true,
                approved_permissions: vec![],
            },
            storage.path(),
        )
        .await
        .expect("download and install vsix");

    assert_eq!(installed.lock.id, "rust-lang.rust-analyzer");
    assert_eq!(installed.lock.version, "0.4.2100");
    assert_eq!(installed.lock.sha256, sha);
    assert!(
        installed
            .extracted_files
            .iter()
            .any(|p| p == "extension/package.json")
    );
    assert!(
        Path::new(&installed.install_dir)
            .join("extension/package.json")
            .is_file()
    );

    // 3. Tampered expected SHA-256 MUST fail cleanly
    let bad_sha = "0".repeat(64);
    let err = client
        .download_and_install_vsix(
            &VsixInstallRequest {
                package_id: "rust-lang.rust-analyzer".to_string(),
                version: None,
                download_url: None,
                expected_sha256: Some(bad_sha),
                workspace_trusted: true,
                approved_permissions: vec![],
            },
            storage.path(),
        )
        .await
        .expect_err("checksum mismatch must fail");
    assert_eq!(err.code, DcErrorCode::InvalidInput);

    // 4. Pin and uninstall
    let pinned = pin_installed_marketplace_package(storage.path(), "rust-lang.rust-analyzer", true)
        .expect("pin");
    assert!(pinned.pinned);
    assert_eq!(
        list_installed_marketplace_locks(storage.path())
            .expect("locks")
            .len(),
        1
    );

    uninstall_marketplace_package(storage.path(), "rust-lang.rust-analyzer").expect("uninstall");
    assert!(
        list_installed_marketplace_locks(storage.path())
            .expect("locks")
            .is_empty()
    );
    assert!(!Path::new(&installed.install_dir).exists());
}

#[test]
fn extract_vsix_rejects_zip_slip_traversal() {
    let evil_vsix = build_test_vsix(&[("../../pwn.txt", b"escape")]);
    let dest = TempDir::new().expect("dest");
    let err = extract_vsix_safely(&evil_vsix, dest.path()).expect_err("zip-slip must fail");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

#[tokio::test]
async fn open_vsx_reports_offline_error_honestly_without_mock_fallback() {
    let client =
        OpenVsxClient::with_base_url("http://127.0.0.1:9").expect("loopback unreachable url");
    let err = client
        .search(&MarketplaceSearchQuery::default())
        .await
        .expect_err("unreachable registry must return error");
    assert_eq!(err.code, DcErrorCode::IoError);
    assert!(err.message.contains("unreachable"));
}
