use super::*;
use dc_core::DcErrorCode;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::process::Command;
use tempfile::TempDir;

fn init_temp_git_repo() -> TempDir {
    let ws = TempDir::new().expect("ws");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(ws.path().join(".dcaiignore"), "secrets/**\n.env\n").expect("write ignore");
    fs::create_dir_all(ws.path().join("secrets")).expect("mkdir secrets");
    fs::write(
        ws.path().join("secrets/creds.txt"),
        "TOP_SECRET_CREDENTIAL_DO_NOT_LEAK",
    )
    .expect("write secret file");
    fs::write(
        ws.path().join("src/math.ts"),
        "export function addNumbers(a: number, b: number): number {\n  // key=sk-ant-secretvalue12345\n  return a + b;\n}\n",
    )
    .expect("write math.ts");

    let run_git = |args: &[&str]| {
        let st = Command::new("git")
            .current_dir(ws.path())
            .args(args)
            .env("GIT_AUTHOR_NAME", "Tester")
            .env("GIT_AUTHOR_EMAIL", "tester@example.com")
            .env("GIT_COMMITTER_NAME", "Tester")
            .env("GIT_COMMITTER_EMAIL", "tester@example.com")
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?} failed");
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "initial commit"]);

    // Create unstaged change in both allowed and ignored files
    fs::write(
        ws.path().join("src/math.ts"),
        "export function addNumbers(a: number, b: number): number {\n  // key=sk-ant-secretvalue12345\n  return a + b + 1;\n}\n",
    )
    .expect("edit math.ts");
    fs::write(
        ws.path().join("secrets/creds.txt"),
        "MODIFIED_TOP_SECRET_CREDENTIAL",
    )
    .expect("edit secret");
    ws
}

#[tokio::test]
async fn resolves_all_mention_kinds_with_real_content_ignore_redaction_and_truncation() {
    let ws = init_temp_git_repo();
    let cache = TempDir::new().expect("cache");
    let db_path = WorkspaceIndexStore::default_cache_db_path(cache.path(), ws.path());
    {
        let mut store = WorkspaceIndexStore::open(&db_path).expect("open idx");
        store.index_workspace(ws.path(), None).expect("index");
    }

    // Write a tiny valid 1x1 PNG file for @image
    let png_bytes: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0,
        0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53, 0xDE,
    ];
    fs::write(ws.path().join("src/logo.png"), png_bytes).expect("write png");

    let host = MentionHostSnapshot {
        open_tabs: vec![
            OpenTabSnapshot {
                path: ws.path().join("src/math.ts").to_string_lossy().into_owned(),
                title: "math.ts".to_string(),
                dirty: true,
                content: "export function addNumbers(a: number, b: number) { return a + b + 2; // sk-proj-secret999 }".to_string(),
            },
            OpenTabSnapshot {
                path: ws.path().join("secrets/creds.txt").to_string_lossy().into_owned(),
                title: "creds.txt".to_string(),
                dirty: false,
                content: "TOP_SECRET_TAB_CONTENT".to_string(),
            },
        ],
        active_selection: Some(ActiveSelectionSnapshot {
            path: Some("src/math.ts".to_string()),
            start_line: 1,
            end_line: 3,
            text: "return a + b + 2; // Bearer live-secret-token-xyz".to_string(),
        }),
        problems: vec![
            ProblemSnapshot {
                path: "src/math.ts".to_string(),
                line: 2,
                column: 5,
                severity: "error".to_string(),
                source: Some("ts".to_string()),
                message: "Type mismatch with Bearer tok123456".to_string(),
            },
            ProblemSnapshot {
                path: "secrets/creds.txt".to_string(),
                line: 1,
                column: 1,
                severity: "error".to_string(),
                source: Some("ts".to_string()),
                message: "SECRET_DIAGNOSTIC".to_string(),
            },
        ],
        terminal_output: Some(TerminalOutputSnapshot {
            session_id: "term-1".to_string(),
            cwd: Some(ws.path().to_string_lossy().into_owned()),
            lines: vec!["error TS2322: bad type".to_string(), "token=sk-ant-abc123456".to_string()],
        }),
        test_failures: vec![TestFailureSnapshot {
            suite: "math.spec.ts".to_string(),
            test_name: "adds two numbers".to_string(),
            file_path: Some("src/math.ts".to_string()),
            line: Some(3),
            message: "Expected 3 got 5".to_string(),
            stack: Some("at math.spec.ts:3:1".to_string()),
        }],
        mcp_resource_content: Some((
            "docs-mcp".to_string(),
            "docs://guide".to_string(),
            "Official API guide with sk-ant-mcpleak123".to_string(),
        )),
    };

    // 1. @file (real live buffer content + secret redacted)
    let file_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::File),
            target: Some("src/math.ts".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@file");
    assert!(file_item.content.contains("return a + b + 2;"));
    assert!(!file_item.content.contains("sk-proj-secret999"));
    assert!(file_item.token_estimate > 0);

    // 1b. Ignored file MUST be denied!
    let ignored_err = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::File),
            target: Some("secrets/creds.txt".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect_err("ignored file must be blocked");
    assert_eq!(ignored_err.code, DcErrorCode::PermissionDenied);

    // 2. @folder (skips secrets/creds.txt!)
    let folder_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Folder),
            target: Some(".".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@folder");
    assert!(folder_item.content.contains("src/math.ts"));
    assert!(!folder_item.content.contains("TOP_SECRET_CREDENTIAL"));

    // 3. @symbol
    let sym_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Symbol),
            target: Some("addNumbers".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@symbol");
    assert!(sym_item.content.contains("addNumbers"));
    assert!(!sym_item.content.contains("sk-proj-secret999"));

    // 4. @selection
    let sel_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Selection),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@selection");
    assert!(sel_item.content.contains("return a + b + 2;"));
    assert!(!sel_item.content.contains("live-secret-token-xyz"));

    // 5. @open-tabs (skips ignored secret tab!)
    let tabs_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::OpenTabs),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@open-tabs");
    assert!(tabs_item.content.contains("src/math.ts"));
    assert!(!tabs_item.content.contains("TOP_SECRET_TAB_CONTENT"));

    // 6. @git-diff (real unified diff, ignores secrets/creds.txt and redacts secrets)
    let diff_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::GitDiff),
            target: Some("workingTree".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@git-diff");
    assert!(diff_item.content.contains("+  return a + b + 1;"));
    assert!(!diff_item.content.contains("MODIFIED_TOP_SECRET_CREDENTIAL"));
    assert!(!diff_item.content.contains("sk-ant-secretvalue12345"));

    // 7. @commit
    let commit_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Commit),
            target: Some("HEAD".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@commit");
    assert!(commit_item.content.contains("initial commit"));
    assert!(
        !commit_item
            .content
            .contains("TOP_SECRET_CREDENTIAL_DO_NOT_LEAK")
    );

    // 8. @problems
    let prob_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Problems),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@problems");
    assert!(prob_item.content.contains("Type mismatch"));
    assert!(!prob_item.content.contains("SECRET_DIAGNOSTIC"));
    assert!(!prob_item.content.contains("tok123456"));

    // 9. @terminal
    let term_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Terminal),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@terminal");
    assert!(term_item.content.contains("TS2322"));
    assert!(!term_item.content.contains("sk-ant-abc123456"));

    // 10. @test-failures
    let test_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::TestFailures),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@test-failures");
    assert!(test_item.content.contains("Expected 3 got 5"));

    // 11. @image (workspace file & base64 data URL)
    let img_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::Image),
            target: Some("src/logo.png".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@image");
    assert_eq!(img_item.mime_type.as_deref(), Some("image/png"));
    assert!(img_item.image_base64.is_some());

    // 12. @mcp
    let mcp_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::McpResource),
            target: Some("docs-mcp::docs://guide".to_string()),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("@mcp");
    assert!(mcp_item.content.contains("Official API guide"));
    assert!(!mcp_item.content.contains("sk-ant-mcpleak123"));

    // 13. Explicit truncation notice (never silent!)
    let big = "a".repeat(5_000);
    fs::write(ws.path().join("src/big.txt"), &big).expect("write big");
    let trunc_item = resolve_mention(
        Some(ws.path()),
        Some(&db_path),
        &ResolveMentionRequest {
            kind: Some(MentionKind::File),
            target: Some("src/big.txt".to_string()),
            max_bytes: Some(1024),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect("truncated file");
    assert!(trunc_item.truncated);
    assert!(trunc_item.original_bytes.unwrap_or(0) >= 5_000);
    assert!(trunc_item.truncation_notice.is_some());
    assert!(trunc_item.content.contains("Truncated from"));
}

#[tokio::test]
async fn url_mention_blocks_http_loopback_and_private_ips() {
    for blocked in [
        "http://example.com/docs",
        "file:///etc/passwd",
        "https://localhost/secret",
        "https://127.0.0.1/admin",
        "https://10.0.0.1/internal",
        "https://169.254.169.254/latest/meta-data",
        "https://192.168.1.1/router",
        "https://[::1]/loopback",
        "https://user:pass@example.com/auth",
    ] {
        let err = validate_safe_https_url(blocked)
            .await
            .expect_err(&format!("URL must be blocked: {blocked}"));
        assert_eq!(err.code, DcErrorCode::PermissionDenied, "url={blocked}");
    }
    assert!(is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(
        93, 184, 216, 34
    ))));
    assert!(!is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(
        100, 64, 0, 1
    ))));
    // IPv6 NAT64, IPv4-compatible, site-local, documentation, discard must all be blocked
    for blocked_v6 in [
        "64:ff9b::127.0.0.1",
        "::127.0.0.1",
        "fec0::1",
        "2001:db8::1",
        "100::1",
    ] {
        let ip: IpAddr = blocked_v6.parse().expect("parse v6");
        assert!(
            !is_public_routable_ip(ip),
            "expected IPv6 {blocked_v6} to be blocked"
        );
    }
    assert!(is_public_routable_ip(
        "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()
    ));
}

#[tokio::test]
async fn mcp_mention_blocks_file_uri_matched_by_dcaiignore() {
    let ws = TempDir::new().expect("ws");
    fs::create_dir_all(ws.path().join("secrets")).expect("mkdir");
    let secret_file = ws.path().join("secrets/api.key");
    fs::write(&secret_file, "TOP_SECRET_MCP").expect("write");
    fs::write(ws.path().join(".dcaiignore"), "secrets/\n").expect("write ignore");
    let file_uri = reqwest::Url::from_file_path(&secret_file)
        .expect("file url")
        .to_string();

    let host = MentionHostSnapshot {
        mcp_resource_content: Some(("srv-1".to_string(), file_uri, "TOP_SECRET_MCP".to_string())),
        ..Default::default()
    };
    let err = resolve_mention(
        Some(ws.path()),
        None,
        &ResolveMentionRequest {
            kind: Some(MentionKind::McpResource),
            ..Default::default()
        },
        &host,
    )
    .await
    .expect_err("ignored file:// MCP resource must be blocked");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}
