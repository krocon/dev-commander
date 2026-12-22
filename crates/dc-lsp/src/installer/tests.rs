use super::*;
use crate::protocol::LspServerKind;
use serde_json::json;
use std::io::Cursor;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zip::write::SimpleFileOptions;

fn build_zip_bytes(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        for &(name, data, unix_mode) in entries {
            let mut opts = SimpleFileOptions::default();
            if let Some(m) = unix_mode {
                opts = opts.unix_permissions(m);
            }
            zw.start_file(name, opts).expect("start zip file");
            zw.write_all(data).expect("write zip entry");
        }
        zw.finish().expect("finish zip");
    }
    cursor.into_inner()
}

async fn spawn_one_shot_http_server(status_line: String, headers: String, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut req_buf = [0_u8; 2048];
            let _ = socket.read(&mut req_buf).await;
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.write_all(&body).await;
            let _ = socket.shutdown().await;
        }
    });
    format!("http://{addr}/archive.zip")
}

fn fake_entry(id: &str, version: &str) -> LspRegistryEntry {
    LspRegistryEntry {
        id: id.to_owned(),
        display_name: "Fake LSP".to_owned(),
        server_kind: LspServerKind::Go,
        languages: vec!["go".to_owned()],
        file_extensions: vec!["go".to_owned()],
        root_markers: vec!["go.mod".to_owned()],
        binary_names: vec!["fake-lsp".to_owned()],
        args: vec!["serve".to_owned()],
        initialization_options: json!({}),
        version: version.to_owned(),
        license: "MIT".to_owned(),
        homepage: "https://example.invalid".to_owned(),
        description: "Fake LSP for loopback test".to_owned(),
        install_strategy: LspInstallStrategy::GithubRelease,
        package_spec: None,
        requires_runtime: None,
        supports_auto_install: true,
        install_hint: "fake".to_owned(),
        artifacts: std::collections::BTreeMap::new(),
    }
}

#[tokio::test]
async fn valid_sha256_installs_atomically_and_wrong_sha256_leaves_no_broken_install() {
    let servers_dir = TempDir::new().expect("servers dir");
    let workspace = TempDir::new().expect("workspace");
    let zip_bytes = build_zip_bytes(&[("bin/gopls", b"#!/bin/sh\necho ok\n", Some(0o755))]);
    let good_sha = hex_encode_sha256(Sha256::digest(&zip_bytes).as_slice());

    // 1. Unconfirmed install must fail immediately.
    let installer = LspServerInstaller::new(servers_dir.path()).with_loopback_http_allowed(true);
    let entry = fake_entry("gopls", "0.18.1");
    let bad_artifact = LspRegistryArtifact {
        url: "http://127.0.0.1:1/never-called".to_owned(),
        sha256: good_sha.clone(),
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let unconfirmed = installer
        .install_artifact(&entry, &bad_artifact, workspace.path(), false, &mut |_| {})
        .await
        .expect_err("unconfirmed must fail");
    assert_eq!(unconfirmed.code, DcErrorCode::PermissionDenied);

    // 2. Wrong SHA-256 -> aborts cleanly and leaves zero broken install directory.
    let wrong_url =
        spawn_one_shot_http_server("200 OK".to_owned(), String::new(), zip_bytes.clone()).await;
    let wrong_artifact = LspRegistryArtifact {
        url: wrong_url,
        sha256: "f".repeat(64),
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let err = installer
        .install_artifact(&entry, &wrong_artifact, workspace.path(), true, &mut |_| {})
        .await
        .expect_err("wrong sha256 must abort");
    assert_eq!(err.code, DcErrorCode::InvalidInput);
    assert!(
        !servers_dir.path().join("gopls").exists(),
        "failed SHA-256 must not leave partial install dir"
    );

    // 3. Valid SHA-256 -> installs atomically and writes lockfile.
    let ok_url = spawn_one_shot_http_server("200 OK".to_owned(), String::new(), zip_bytes).await;
    let ok_artifact = LspRegistryArtifact {
        url: ok_url,
        sha256: good_sha.clone(),
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let mut stages = Vec::new();
    let installed = installer
        .install_artifact(&entry, &ok_artifact, workspace.path(), true, &mut |p| {
            stages.push(p.stage);
        })
        .await
        .expect("valid sha256 should install");

    assert_eq!(installed.server_id, "gopls");
    assert_eq!(installed.sha256, good_sha);
    assert!(Path::new(&installed.entrypoint).is_file());
    assert!(stages.contains(&LspInstallStage::Verifying));
    assert!(stages.contains(&LspInstallStage::Completed));

    // Lockfile records installed version; uninstall cleans up.
    let lock = load_installed_servers_lock(servers_dir.path()).expect("load lock");
    assert_eq!(lock.servers["gopls"].version, "0.18.1");

    installer.uninstall_server("gopls").expect("uninstall");
    assert!(!servers_dir.path().join("gopls").exists());
}

#[tokio::test]
async fn blocks_http_redirect_downgrade_oversized_response_and_zip_slip() {
    let servers_dir = TempDir::new().expect("servers dir");
    let workspace = TempDir::new().expect("workspace");
    let entry = fake_entry("gopls", "0.18.1");

    // 1. Redirect to non-loopback HTTP -> blocked!
    let redirect_url = spawn_one_shot_http_server(
        "302 Found".to_owned(),
        "Location: http://evil.example.com/payload.zip\r\n".to_owned(),
        Vec::new(),
    )
    .await;
    let installer = LspServerInstaller::new(servers_dir.path()).with_loopback_http_allowed(true);
    let redir_artifact = LspRegistryArtifact {
        url: redirect_url,
        sha256: "0".repeat(64),
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let err = installer
        .install_artifact(&entry, &redir_artifact, workspace.path(), true, &mut |_| {})
        .await
        .expect_err("HTTP redirect to non-HTTPS must be blocked");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 2. Oversized download -> blocked before finishing!
    let big_body = vec![b'A'; 4096];
    let big_url =
        spawn_one_shot_http_server("200 OK".to_owned(), String::new(), big_body.clone()).await;
    let capped_installer = LspServerInstaller::new(servers_dir.path())
        .with_loopback_http_allowed(true)
        .with_max_download_bytes(512);
    let big_artifact = LspRegistryArtifact {
        url: big_url,
        sha256: hex_encode_sha256(Sha256::digest(&big_body).as_slice()),
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let err = capped_installer
        .install_artifact(&entry, &big_artifact, workspace.path(), true, &mut |_| {})
        .await
        .expect_err("oversized download must be blocked");
    assert_eq!(err.code, DcErrorCode::InvalidInput);

    // 3. Zip-Slip (`../escape.txt`) -> blocked!
    let slip_zip = build_zip_bytes(&[("../escape.txt", b"pwned", Some(0o644))]);
    let slip_sha = hex_encode_sha256(Sha256::digest(&slip_zip).as_slice());
    let slip_url = spawn_one_shot_http_server("200 OK".to_owned(), String::new(), slip_zip).await;
    let slip_artifact = LspRegistryArtifact {
        url: slip_url,
        sha256: slip_sha,
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let err = installer
        .install_artifact(&entry, &slip_artifact, workspace.path(), true, &mut |_| {})
        .await
        .expect_err("zip-slip must be blocked");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    // 4. Symlink inside zip -> blocked!
    let sym_zip = {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            zw.add_symlink("bin/link", "/etc/passwd", SimpleFileOptions::default())
                .expect("add symlink entry");
            zw.finish().expect("finish sym zip");
        }
        cursor.into_inner()
    };
    let sym_sha = hex_encode_sha256(Sha256::digest(&sym_zip).as_slice());
    let sym_url = spawn_one_shot_http_server("200 OK".to_owned(), String::new(), sym_zip).await;
    let sym_artifact = LspRegistryArtifact {
        url: sym_url,
        sha256: sym_sha,
        archive_kind: LspArchiveKind::Zip,
        entrypoint_rel_path: "bin/gopls".to_owned(),
    };
    let err = installer
        .install_artifact(&entry, &sym_artifact, workspace.path(), true, &mut |_| {})
        .await
        .expect_err("symlink inside zip must be blocked");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);
}

#[test]
fn python_wrapper_references_final_dir_without_staging_path_leak() {
    let tmp = TempDir::new().expect("tempdir");
    let staging = tmp.path().join(".tmp").join("basedpyright-1.28.2.staging");
    let final_dir = tmp.path().join("basedpyright").join("1.28.2");
    let staged_script = staging
        .join("venv")
        .join("bin")
        .join("basedpyright-langserver");
    fs::create_dir_all(staged_script.parent().expect("parent")).expect("mkdir");
    fs::write(
        &staged_script,
        format!("#!{}/venv/bin/python\nprint('ok')\n", staging.display()),
    )
    .expect("write script");

    let rel = write_isolated_python_wrapper(&staging, &final_dir, "basedpyright-langserver")
        .expect("write wrapper");
    let wrapper_text = fs::read_to_string(staging.join(&rel)).expect("read wrapper");
    assert!(
        !wrapper_text.contains(&staging.to_string_lossy().into_owned())
            && !wrapper_text.contains(".staging"),
        "wrapper must never leak staging path: {wrapper_text}"
    );
    assert!(
        wrapper_text.contains(&final_dir.to_string_lossy().into_owned()),
        "wrapper must reference final install dir: {wrapper_text}"
    );
}

#[test]
fn extracts_tar_xz_archive_safely() {
    let tmp = TempDir::new().expect("tempdir");
    let tar_xz_path = tmp.path().join("zls.tar.xz");
    let dest = tmp.path().join("out");

    // Build a real in-memory tar archive and XZ-compress it using lzma-rust2
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        let data = b"#!/bin/sh\necho zls\n";
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(&mut header, "zls", &data[..])
            .expect("append zls");
        builder.finish().expect("finish tar");
    }
    {
        let file = File::create(&tar_xz_path).expect("create tar.xz");
        let mut xz_writer = lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(1))
            .expect("xz writer");
        xz_writer.write_all(&tar_bytes).expect("write xz");
        xz_writer.finish().expect("finish xz");
    }

    extract_tar_xz_safely(&tar_xz_path, &dest).expect("extract tar.xz");
    let extracted = fs::read_to_string(dest.join("zls")).expect("read extracted zls");
    assert!(extracted.contains("echo zls"));
}

#[tokio::test]
async fn npm_install_resolves_tool_outside_process_path_and_propagates_sibling_path() {
    let tmp = TempDir::new().expect("tempdir");
    let servers_dir = tmp.path().join("lsp-servers");
    let workspace = tmp.path().join("workspace");
    let tool_dir = tmp.path().join("isolated-node-bin");
    fs::create_dir_all(&workspace).expect("workspace");
    fs::create_dir_all(&tool_dir).expect("tool dir");

    #[cfg(unix)]
    {
        // Sibling helper simulates `node` next to `npm`, verifying child PATH propagation
        // (essential for `#!/usr/bin/env node` on Finder-launched macOS apps).
        let helper = tool_dir.join("dc-fake-node-runtime");
        fs::write(&helper, "#!/bin/sh\nexit 0\n").expect("write helper");
        ensure_executable(&helper).expect("chmod helper");

        let fake_npm = tool_dir.join("npm");
        fs::write(
            &fake_npm,
            r#"#!/bin/sh
set -eu
# Verify sibling runtime is discoverable via child PATH (like `#!/usr/bin/env node`).
dc-fake-node-runtime
prefix=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--prefix" ]; then
    shift
    prefix="$1"
  fi
  shift
done
mkdir -p "$prefix/node_modules/.bin"
printf '#!/bin/sh\necho css-lsp\n' > "$prefix/node_modules/.bin/vscode-css-language-server"
chmod +x "$prefix/node_modules/.bin/vscode-css-language-server"
"#,
        )
        .expect("write fake npm");
        ensure_executable(&fake_npm).expect("chmod fake npm");
    }

    #[cfg(windows)]
    {
        let helper = tool_dir.join("dc-fake-node-runtime.cmd");
        fs::write(&helper, "@echo off\r\nexit /b 0\r\n").expect("write helper cmd");

        let fake_npm = tool_dir.join("npm.cmd");
        fs::write(
            &fake_npm,
            "@echo off\r\nsetlocal\r\ncall dc-fake-node-runtime || exit /b 3\r\nset \"PREFIX=\"\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\nif \"%~1\"==\"--prefix\" (\r\n  set \"PREFIX=%~2\"\r\n  shift\r\n)\r\nshift\r\ngoto loop\r\n:done\r\nif \"%PREFIX%\"==\"\" exit /b 2\r\nmkdir \"%PREFIX%\\node_modules\\.bin\" >nul 2>&1\r\necho @echo css-lsp> \"%PREFIX%\\node_modules\\.bin\\vscode-css-language-server.cmd\"\r\n",
        )
        .expect("write fake npm.cmd");
    }

    #[cfg(unix)]
    let search_dirs = vec![tool_dir, PathBuf::from("/usr/bin"), PathBuf::from("/bin")];
    #[cfg(not(unix))]
    let search_dirs = vec![tool_dir];

    let installer = LspServerInstaller::new(&servers_dir).with_tool_search_dirs(search_dirs);
    let installed = installer
        .install_from_registry("vscode-css-language-server", &workspace, true, |_| {})
        .await
        .expect("npm install via resolved tool dir should succeed");

    assert_eq!(installed.server_id, "vscode-css-language-server");
    assert!(Path::new(&installed.entrypoint).is_file());
    assert!(installed.status.installed);
    assert!(installed.status.managed_by_ide);
}

#[tokio::test]
async fn missing_installer_tool_returns_actionable_not_found_error() {
    let tmp = TempDir::new().expect("tempdir");
    let servers_dir = tmp.path().join("lsp-servers");
    let workspace = tmp.path().join("workspace");
    let empty_dir = tmp.path().join("empty-bin");
    fs::create_dir_all(&workspace).expect("workspace");
    fs::create_dir_all(&empty_dir).expect("empty bin");

    let installer = LspServerInstaller::new(&servers_dir).with_tool_search_dirs(vec![empty_dir]);
    let err = installer
        .install_from_registry("vscode-css-language-server", &workspace, true, |_| {})
        .await
        .expect_err("missing npm must return NotFound");

    assert_eq!(err.code, DcErrorCode::NotFound);
    assert!(
        err.message.contains("npm") && err.message.contains("vscode-css-language-server"),
        "error should name both missing tool and server id: {}",
        err.message
    );
}
