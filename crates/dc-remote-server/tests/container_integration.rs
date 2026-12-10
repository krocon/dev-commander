//! Real Docker container integration tests for Prompt 026:
//! 1. Ephemeral OpenSSH server container: SSH bootstrap (OS/arch detect + SHA-256 upload +
//!    version check), `RemoteWorkspaceClient` over real `ssh` stdio, file edit/save,
//!    disconnect & reconnect without buffer loss, PTY shell, workspace search, and Git commit.
//! 2. Ephemeral Dev Container: `devcontainer.json` parsing + Workspace Trust blocking
//!    untrusted `postCreateCommand`, `docker cp` bootstrap + SHA-256 verification,
//!    `RemoteWorkspaceClient` over `docker exec -i`, file/PTY/search/agent-tool execution.
//!
//! Run locally (requires Docker daemon + Linux `dc-server` binary) or in Linux CI:
//! ```bash
//! cargo build -p dc-remote-server --bin dc-server
//! cargo test -p dc-remote-server --test container_integration -- --ignored --nocapture
//! ```

use dc_core::DcErrorCode;
use dc_remote::{
    DirtyBufferJournal, REMOTE_SERVER_VERSION, RemoteClientOptions, RemoteDirtyBufferSnapshot,
    RemotePortForwardManager, RemoteTargetSpec, RemoteWorkspaceClient, SshTunnelManager,
    bootstrap_remote_server, build_server_launch_argv, discover_devcontainers,
    plan_devcontainer_startup,
};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct DockerContainerGuard {
    name: String,
}

impl Drop for DockerContainerGuard {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.name])
            .output();
    }
}

fn docker_available() -> bool {
    Command::new("docker")
        .args(["info", "--format", "{{.ServerVersion}}"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn find_free_loopback_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local_addr").port()
}

fn resolve_linux_dc_server_binary() -> Option<PathBuf> {
    for env_key in [
        "DC_REMOTE_SERVER_BIN_LINUX_AARCH64",
        "DC_REMOTE_SERVER_BIN_LINUX_X86_64",
        "DC_REMOTE_SERVER_BIN",
    ] {
        if let Some(val) = std::env::var_os(env_key).filter(|v| !v.is_empty()) {
            let p = PathBuf::from(val);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if cfg!(target_os = "linux") {
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_dc-server"));
        if bin.is_file() {
            return Some(bin);
        }
    }
    None
}

fn pick_base_image() -> String {
    if let Ok(img) = std::env::var("DC_REMOTE_TEST_IMAGE")
        && !img.trim().is_empty()
    {
        return img;
    }
    // Prefer an already-cached Debian/Ubuntu image so tests work offline & fast
    for candidate in ["rust:1-bookworm", "debian:bookworm-slim", "ubuntu:24.04"] {
        let ok = Command::new("docker")
            .args(["image", "inspect", candidate])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            return candidate.to_string();
        }
    }
    "debian:bookworm-slim".to_string()
}

fn run_checked(cmd: &mut Command, label: &str) -> String {
    let out = cmd.output().unwrap_or_else(|e| panic!("{label}: {e}"));
    assert!(
        out.status.success(),
        "{label} failed (status={:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn wait_for_tcp_port(port: u16, timeout: Duration) {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!("Timed out waiting for 127.0.0.1:{port} to accept TCP connections");
}

fn stage_linux_binary_in_config_dir(cfg_dir: &std::path::Path, linux_bin: &std::path::Path) {
    let arch = std::env::consts::ARCH;
    let dst_dir = cfg_dir
        .join("remote-servers")
        .join(REMOTE_SERVER_VERSION)
        .join(format!("linux-{arch}"));
    std::fs::create_dir_all(&dst_dir).expect("mkdir remote-servers");
    std::fs::copy(linux_bin, dst_dir.join("dc-server")).expect("copy linux dc-server");
}

/// Tiny Content-Length JSON-RPC stdio LSP server script installed inside test containers
/// that publishes a real `textDocument/publishDiagnostics` notification on `didOpen`.
const CONTAINER_LSP_PY: &str = r#"import json, sys

def send(obj):
    body = json.dumps(obj).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body)
    sys.stdout.buffer.flush()

while True:
    length = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            sys.exit(0)
        s = line.decode("ascii", "ignore").strip()
        if s == "":
            break
        if s.lower().startswith("content-length:"):
            length = int(s.split(":", 1)[1].strip())
    if length <= 0:
        continue
    msg = json.loads(sys.stdin.buffer.read(length).decode("utf-8"))
    method = msg.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"capabilities": {"textDocumentSync": 1}}})
    elif method == "textDocument/didOpen":
        uri = msg["params"]["textDocument"]["uri"]
        send({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": [{
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 6}},
                    "severity": 2,
                    "source": "container-lsp",
                    "message": "Container LSP diagnostic OK"
                }]
            }
        })
    elif method == "shutdown":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif method == "exit":
        sys.exit(0)
"#;

fn install_container_lsp_and_echo(container_name: &str) {
    let script = format!(
        r#"set -eu
MISSING=""
command -v python3 >/dev/null 2>&1 || MISSING="$MISSING python3"
command -v git >/dev/null 2>&1 || MISSING="$MISSING git"
if [ -n "$MISSING" ]; then
  apt-get update -qq >/dev/null
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq $MISSING >/dev/null
fi
cat <<'EOF' > /usr/local/bin/dc-test-lsp.py
{CONTAINER_LSP_PY}
EOF
chmod +x /usr/local/bin/dc-test-lsp.py
"#
    );
    run_checked(
        Command::new("docker").args(["exec", container_name, "sh", "-c", &script]),
        "install container python3/git and LSP stub",
    );
}

fn start_container_tcp_echo(container_name: &str, remote_port: u16) {
    let py = format!(
        "import socket\ns=socket.socket()\ns.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)\ns.bind(('127.0.0.1',{remote_port}))\ns.listen(5)\nwhile True:\n c,_=s.accept()\n d=c.recv(256)\n if d: c.sendall(b'CTR_ECHO:'+d)\n c.close()\n"
    );
    run_checked(
        Command::new("docker").args(["exec", "-d", container_name, "python3", "-c", &py]),
        "start container TCP echo listener",
    );
}

async fn verify_pty_and_lsp_on_client(
    client: &Arc<RemoteWorkspaceClient>,
    file_rel: &str,
    expected_marker: &str,
) {
    // 1. PTY terminal execution inside container
    let mut events_rx = client.subscribe_events();
    let shell_info: Value = client
        .request(
            "shell.spawn",
            json!({ "command": "/bin/sh", "args": [], "cols": 80, "rows": 24 }),
        )
        .await
        .expect("shell.spawn in container");
    let sid = shell_info["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_string();
    client
        .request::<Value>(
            "shell.write",
            json!({ "sessionId": sid, "data": format!("echo {expected_marker}\n") }),
        )
        .await
        .expect("shell.write in container");
    let mut collected = String::new();
    let pty_deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < pty_deadline && !collected.contains(expected_marker) {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), events_rx.recv()).await
            && ev.stream == "shell"
            && ev.session_id == sid
            && let Some(raw) = ev.payload.get("raw").and_then(Value::as_str)
        {
            collected.push_str(raw);
        }
    }
    assert!(
        collected.contains(expected_marker),
        "expected PTY output to contain '{expected_marker}', got: {collected}"
    );
    let _ = client
        .request::<Value>("shell.close", json!({ "sessionId": sid }))
        .await;

    // 2. Real stdio LSP diagnostics inside container
    let mut lsp_rx = client.subscribe_events();
    client
        .request::<Value>(
            "lsp.start_custom_server",
            json!({
                "id": "container-py-lsp",
                "name": "Container Test LSP",
                "languageIds": ["typescript", "rust", "plaintext"],
                "command": "python3",
                "args": ["/usr/local/bin/dc-test-lsp.py"],
                "fileExtensions": ["ts", "rs"]
            }),
        )
        .await
        .expect("lsp.start_custom_server in container");
    client
        .request::<Value>("editor.open_file", json!({ "path": file_rel }))
        .await
        .expect("open file for container LSP");

    let mut saw_diag = false;
    let lsp_deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < lsp_deadline {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(250), lsp_rx.recv()).await
            && ev.stream == "lsp"
            && ev
                .payload
                .to_string()
                .contains("Container LSP diagnostic OK")
        {
            saw_diag = true;
            break;
        }
        let diags: Value = client
            .request("lsp.diagnostics", json!({ "path": file_rel }))
            .await
            .unwrap_or_else(|_| json!([]));
        if diags.to_string().contains("Container LSP diagnostic OK") {
            saw_diag = true;
            break;
        }
    }
    assert!(
        saw_diag,
        "expected real LSP diagnostics from container LSP server"
    );
}

#[tokio::test]
#[ignore = "Requires running Docker daemon and Linux dc-server binary (runs in Linux CI and local Docker verification)"]
async fn ssh_container_bootstrap_connect_edit_git_and_reconnect() {
    assert!(docker_available(), "Docker daemon must be running");
    let linux_bin = resolve_linux_dc_server_binary().expect(
        "Linux dc-server binary required (set DC_REMOTE_SERVER_BIN_LINUX_AARCH64 / _X86_64 on macOS, or run on Linux)",
    );
    let image = pick_base_image();
    let port = find_free_loopback_port();
    let tmp = TempDir::new().expect("tmp");
    let cfg_dir = tmp.path().join("cfg");
    std::fs::create_dir_all(&cfg_dir).expect("mkdir cfg");
    stage_linux_binary_in_config_dir(&cfg_dir, &linux_bin);

    // Generate ephemeral ed25519 keypair (never touches ~/.ssh!)
    let key_path = tmp.path().join("id_ed25519");
    run_checked(
        Command::new("ssh-keygen")
            .args(["-t", "ed25519", "-N", "", "-f"])
            .arg(&key_path),
        "ssh-keygen",
    );
    let pub_key = std::fs::read_to_string(tmp.path().join("id_ed25519.pub")).expect("read pubkey");

    // Start ephemeral container with OpenSSH server
    let container_name = format!("dc-ssh-e2e-{port}");
    let _guard = DockerContainerGuard {
        name: container_name.clone(),
    };
    run_checked(
        Command::new("docker").args([
            "run",
            "-d",
            "--name",
            &container_name,
            "-p",
            &format!("127.0.0.1:{port}:2222"),
            &image,
            "sleep",
            "300",
        ]),
        "docker run ssh container",
    );

    // Install openssh-server (if missing), configure key auth + test workspace + git repo
    let setup_script = format!(
        r#"set -eu
if ! command -v sshd >/dev/null 2>&1; then
  apt-get update -qq >/dev/null
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq openssh-server git >/dev/null
fi
mkdir -p /run/sshd /root/.ssh /workspaces/ssh-proj
printf '%s\n' '{}' > /root/.ssh/authorized_keys
chmod 700 /root/.ssh
chmod 600 /root/.ssh/authorized_keys
ssh-keygen -A >/dev/null 2>&1 || true
/usr/sbin/sshd -p 2222 -o PermitRootLogin=prohibit-password -o PasswordAuthentication=no -o StrictModes=no
cd /workspaces/ssh-proj
git init -b main >/dev/null
git config user.email "ssh-test@example.com"
git config user.name "SSH Container Test"
printf 'export const mode = "ssh";\n' > index.ts
git add index.ts
git commit -m "initial ssh commit" >/dev/null
"#,
        pub_key.trim().replace('\'', "'\"'\"'")
    );
    run_checked(
        Command::new("docker").args(["exec", &container_name, "sh", "-c", &setup_script]),
        "configure sshd + git repo in container",
    );
    install_container_lsp_and_echo(&container_name);
    start_container_tcp_echo(&container_name, 19871);
    wait_for_tcp_port(port, Duration::from_secs(15));

    // Write isolated ssh_config pointing to ephemeral loopback sshd
    let ssh_cfg_path = tmp.path().join("ssh_config");
    std::fs::write(
        &ssh_cfg_path,
        format!(
            "Host dc-ssh-test\n  HostName 127.0.0.1\n  Port {port}\n  User root\n  IdentityFile {}\n  IdentitiesOnly yes\n  StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n",
            key_path.display()
        ),
    )
    .expect("write ssh_config");

    let target = RemoteTargetSpec::Ssh {
        host_alias: "dc-ssh-test".to_string(),
        host_name: Some("127.0.0.1".to_string()),
        user: Some("root".to_string()),
        port: Some(port),
        identity_file: Some(key_path.to_string_lossy().into_owned()),
        proxy_jump: None,
        forward_agent: false,
        ssh_config_file: Some(ssh_cfg_path.to_string_lossy().into_owned()),
        remote_server_path: None,
    };

    // 1. Hoch-10: Plant an older `dc-server` stub (`0.0.1-stale`) at the target path FIRST,
    //    then run real SSH `bootstrap_remote_server` and assert it detects the version conflict,
    //    automatically upgrades to `REMOTE_SERVER_VERSION` with SHA-256 verification, and reports
    //    `upgraded_from_version == Some("0.0.1-stale")`!
    let stale_script = format!(
        r#"set -eu
mkdir -p "$HOME/.dev-commander/server/{REMOTE_SERVER_VERSION}"
cat <<'EOF' > "$HOME/.dev-commander/server/{REMOTE_SERVER_VERSION}/dc-server"
#!/bin/sh
echo "dc-server 0.0.1-stale"
EOF
chmod +x "$HOME/.dev-commander/server/{REMOTE_SERVER_VERSION}/dc-server"
"#
    );
    run_checked(
        Command::new("docker").args(["exec", &container_name, "sh", "-c", &stale_script]),
        "plant stale dc-server version in SSH container",
    );

    let report = bootstrap_remote_server(&target, &cfg_dir, false, |_, _| {})
        .await
        .expect("SSH bootstrap auto-upgrade dc-server");
    assert_eq!(report.server_version, REMOTE_SERVER_VERSION);
    assert_eq!(report.upgraded_from_version.as_deref(), Some("0.0.1-stale"));
    assert!(
        report.uploaded,
        "stale server binary MUST be replaced via upload"
    );
    assert!(report.target_platform.starts_with("linux-"));
    assert_eq!(report.sha256.len(), 64);

    // 2. Connect over real SSH stdio
    let launch_argv = build_server_launch_argv(
        &target,
        &report.remote_binary_path,
        "/workspaces/ssh-proj",
        true,
    )
    .expect("build ssh launch argv");
    let opts = RemoteClientOptions {
        workspace_root: "/workspaces/ssh-proj".to_string(),
        workspace_trusted: true,
        heartbeat_interval: Duration::from_secs(15),
        ..RemoteClientOptions::default()
    };
    let client = RemoteWorkspaceClient::spawn_and_connect(&launch_argv, opts.clone())
        .await
        .expect("connect over real SSH");
    assert_eq!(client.ready_info().os, "linux");

    // 3. Open file, apply unsaved edit, drop SSH transport, reconnect & rehydrate without loss!
    let opened: Value = client
        .request("editor.open_file", json!({ "path": "index.ts" }))
        .await
        .expect("open index.ts over SSH");
    let buf_id = opened["id"].as_str().expect("id").to_string();

    client
        .request::<Value>(
            "editor.apply_edit",
            json!({
                "bufferId": buf_id,
                "edit": { "kind": "insertText", "text": "// survived ssh reconnect\n" }
            }),
        )
        .await
        .expect("edit over SSH");
    let dirty_text: String = client
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text");

    let journal = DirtyBufferJournal::new();
    journal.upsert(RemoteDirtyBufferSnapshot {
        buffer_id: buf_id.clone(),
        path: Some("index.ts".to_string()),
        language: "typescript".to_string(),
        content: dirty_text.clone(),
        caret_line: 1,
        caret_col: 1,
        revision: 1,
    });

    client.force_kill_transport();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!client.is_connected());

    // Reconnect over SSH & rehydrate dirty buffer
    let client2 = RemoteWorkspaceClient::spawn_and_connect(&launch_argv, opts)
        .await
        .expect("reconnect over real SSH");
    let restored = client2
        .rehydrate_dirty_buffers(&journal.snapshot_all())
        .await
        .expect("rehydrate over SSH");
    assert_eq!(restored, 1);

    client2
        .request::<Value>("editor.save_file", json!({ "bufferId": buf_id }))
        .await
        .expect("save over SSH");

    // 4. Commit over SSH and verify on remote container
    client2
        .request::<Value>("git.stage", json!({ "paths": ["index.ts"] }))
        .await
        .expect("git.stage over SSH");
    let commit_hash: String = client2
        .request(
            "git.commit",
            json!({ "message": "feat: verified over real SSH container" }),
        )
        .await
        .expect("git.commit over SSH");
    assert!(!commit_hash.trim().is_empty());

    let search: Value = client2
        .request(
            "search.workspace",
            json!({ "searchId": "ssh-s1", "options": { "query": "survived ssh reconnect" } }),
        )
        .await
        .expect("search over SSH");
    assert!(search["totalHits"].as_u64().unwrap_or(0) >= 1);

    // 5. Hoch-10: PTY terminal + real stdio LSP diagnostics over SSH container
    verify_pty_and_lsp_on_client(&client2, "index.ts", "SSH_CONTAINER_PTY_OK").await;

    // 6. Hoch-8: SSH -F port forwarding through isolated ssh_config to container TCP echo server
    let ssh_pf = RemotePortForwardManager::new(Arc::new(SshTunnelManager::new()));
    let fwd_ssh = ssh_pf
        .forward_port_async(
            &target,
            Some(Arc::clone(&client2)),
            19871,
            None,
            "echo",
            false,
        )
        .await
        .expect("SSH -F port forward");
    tokio::time::sleep(Duration::from_millis(600)).await;
    let mut ssh_tcp = tokio::net::TcpStream::connect(("127.0.0.1", fwd_ssh.local_port))
        .await
        .expect("connect SSH forwarded port");
    ssh_tcp.write_all(b"SSH_FWD").await.expect("write ssh fwd");
    let mut ssh_buf = [0u8; 16];
    let n = tokio::time::timeout(Duration::from_secs(5), ssh_tcp.read(&mut ssh_buf))
        .await
        .expect("timeout ssh fwd")
        .expect("read ssh fwd");
    assert_eq!(&ssh_buf[..n], b"CTR_ECHO:SSH_FWD");
    ssh_pf.stop_all();

    // 7. Hoch-6: auto_bootstrap: false path ($HOME/.dev-commander/server/<ver>/dc-server) launches cleanly
    let no_bootstrap_argv = build_server_launch_argv(
        &target,
        &format!("$HOME/.dev-commander/server/{REMOTE_SERVER_VERSION}/dc-server"),
        "/workspaces/ssh-proj",
        true,
    )
    .expect("build $HOME launch argv");
    let client3 = RemoteWorkspaceClient::spawn_and_connect(
        &no_bootstrap_argv,
        RemoteClientOptions {
            workspace_root: "/workspaces/ssh-proj".to_string(),
            workspace_trusted: true,
            heartbeat_interval: Duration::from_secs(15),
            ..RemoteClientOptions::default()
        },
    )
    .await
    .expect("auto_bootstrap=false $HOME server launch over SSH");
    assert_eq!(client3.ready_info().server_version, REMOTE_SERVER_VERSION);
    client3.shutdown().await;

    client2.shutdown().await;
}

#[tokio::test]
#[ignore = "Requires running Docker daemon and Linux dc-server binary (runs in Linux CI and local Docker verification)"]
async fn devcontainer_bootstrap_trust_and_workspace_roundtrip() {
    assert!(docker_available(), "Docker daemon must be running");
    let linux_bin = resolve_linux_dc_server_binary().expect(
        "Linux dc-server binary required (set DC_REMOTE_SERVER_BIN_LINUX_AARCH64 / _X86_64 on macOS, or run on Linux)",
    );
    let image = pick_base_image();
    let tmp = TempDir::new().expect("tmp");
    let cfg_dir = tmp.path().join("cfg");
    let host_ws = tmp.path().join("devproj");
    std::fs::create_dir_all(host_ws.join(".devcontainer")).expect("mkdir .devcontainer");
    std::fs::create_dir_all(&cfg_dir).expect("mkdir cfg");
    stage_linux_binary_in_config_dir(&cfg_dir, &linux_bin);

    std::fs::write(
        host_ws.join(".devcontainer/devcontainer.json"),
        json!({
            "name": "Dev Commander E2E Container",
            "image": image,
            "workspaceFolder": "/workspaces/devproj",
            "forwardPorts": [4173],
            "postCreateCommand": "echo DEVCONTAINER_POST_CREATE_RAN"
        })
        .to_string(),
    )
    .expect("write devcontainer.json");
    std::fs::write(
        host_ws.join("main.rs"),
        "fn main() { println!(\"hello\"); }\n",
    )
    .expect("write main.rs");

    // 1. Parse devcontainer.json & verify Workspace Trust blocks untrusted postCreateCommand
    let discovered = discover_devcontainers(&host_ws).expect("discover devcontainer.json");
    assert_eq!(discovered.len(), 1);
    let dc_cfg = &discovered[0];
    let untrusted_plan = plan_devcontainer_startup(dc_cfg, false);
    assert!(
        untrusted_plan.post_create_command.is_none() && !untrusted_plan.blocked_commands.is_empty(),
        "untrusted workspace MUST block devcontainer postCreateCommand"
    );
    let trusted_plan = plan_devcontainer_startup(dc_cfg, true);
    assert!(trusted_plan.post_create_command.is_some());

    // 2. Start container mounting workspace
    let container_name = format!("dc-devc-e2e-{}", std::process::id());
    let _guard = DockerContainerGuard {
        name: container_name.clone(),
    };
    run_checked(
        Command::new("docker").args([
            "run",
            "-d",
            "--name",
            &container_name,
            "-v",
            &format!("{}:/workspaces/devproj", host_ws.display()),
            &image,
            "sleep",
            "300",
        ]),
        "docker run devcontainer",
    );
    install_container_lsp_and_echo(&container_name);
    start_container_tcp_echo(&container_name, 19872);
    run_checked(
        Command::new("docker").args([
            "exec",
            &container_name,
            "sh",
            "-c",
            "git config --global --add safe.directory /workspaces/devproj && cd /workspaces/devproj && git init -b main >/dev/null && git config user.email devc@example.com && git config user.name DevC && git add main.rs && git commit -m 'init devc' >/dev/null",
        ]),
        "init git in devcontainer",
    );

    let target = RemoteTargetSpec::DevContainer {
        name: "Dev Commander E2E Container".to_string(),
        container_id: Some(container_name.clone()),
        config_path: Some(".devcontainer/devcontainer.json".to_string()),
        local_workspace_root: Some(host_ws.to_string_lossy().into_owned()),
        image: Some(image),
        remote_user: None,
        remote_server_path: None,
    };

    // 3. Bootstrap dc-server into container via `docker cp` + SHA-256 verification
    let report = bootstrap_remote_server(&target, &cfg_dir, false, |_, _| {})
        .await
        .expect("devcontainer bootstrap");
    assert!(report.target_platform.starts_with("linux-"));
    assert_eq!(report.sha256.len(), 64);

    // 4. First connect UNTRUSTED -> verify writes/exec blocked inside container!
    let untrusted_argv = build_server_launch_argv(
        &target,
        &report.remote_binary_path,
        "/workspaces/devproj",
        false,
    )
    .expect("build docker exec argv");
    let untrusted_client = RemoteWorkspaceClient::spawn_and_connect(
        &untrusted_argv,
        RemoteClientOptions {
            workspace_root: "/workspaces/devproj".to_string(),
            workspace_trusted: false,
            ..RemoteClientOptions::default()
        },
    )
    .await
    .expect("connect untrusted devcontainer");
    let denied = untrusted_client
        .request::<Value>("shell.spawn", json!({ "cols": 80, "rows": 24 }))
        .await
        .expect_err("shell must be blocked when devcontainer is untrusted");
    assert_eq!(denied.code, DcErrorCode::PermissionDenied);

    // 5. Elevate trust -> edit/save file & run built-in agent tool inside container!
    untrusted_client
        .request::<Value>("sys.set_trust", json!({ "trusted": true }))
        .await
        .expect("elevate trust");
    untrusted_client
        .request::<Value>(
            "fs.write_text_file",
            json!({ "path": "from_container.txt", "content": "DEVCONTAINER_ROUNDTRIP_OK\n" }),
        )
        .await
        .expect("write inside devcontainer");

    assert_eq!(
        std::fs::read_to_string(host_ws.join("from_container.txt")).expect("read mounted file"),
        "DEVCONTAINER_ROUNDTRIP_OK\n"
    );

    let grep_res: Value = untrusted_client
        .request(
            "agent_tool.execute",
            json!({
                "toolName": "grep",
                "arguments": { "pattern": "DEVCONTAINER_ROUNDTRIP_OK" }
            }),
        )
        .await
        .expect("agent grep inside devcontainer");
    assert_eq!(grep_res["ok"], json!(true));
    assert!(
        grep_res["output"]
            .as_str()
            .unwrap_or("")
            .contains("from_container.txt")
    );

    // 6. Hoch-10: PTY terminal + real stdio LSP diagnostics inside Dev Container
    verify_pty_and_lsp_on_client(&untrusted_client, "main.rs", "DEVC_CONTAINER_PTY_OK").await;

    // 7. Hoch-8: Dynamic DevContainer TCP port forwarding WITHOUT `docker run -p`!
    let dc_pf = RemotePortForwardManager::new(Arc::new(SshTunnelManager::new()));
    let fwd_dc = dc_pf
        .forward_port_async(
            &target,
            Some(Arc::clone(&untrusted_client)),
            19872,
            None,
            "devc-echo",
            false,
        )
        .await
        .expect("dynamic devcontainer port forward");
    let mut dc_tcp = tokio::net::TcpStream::connect(("127.0.0.1", fwd_dc.local_port))
        .await
        .expect("connect devcontainer forwarded port");
    dc_tcp.write_all(b"DEVC_FWD").await.expect("write dc fwd");
    let mut dc_buf = [0u8; 20];
    let n = tokio::time::timeout(Duration::from_secs(5), dc_tcp.read(&mut dc_buf))
        .await
        .expect("timeout dc fwd")
        .expect("read dc fwd");
    assert_eq!(&dc_buf[..n], b"CTR_ECHO:DEVC_FWD");

    // 8. Hoch-10: Editor open + unsaved edit -> abrupt disconnect -> lossless reconnect + save + Git commit!
    let opened: Value = untrusted_client
        .request("editor.open_file", json!({ "path": "main.rs" }))
        .await
        .expect("open main.rs in devcontainer");
    let buf_id = opened["id"].as_str().expect("id").to_string();
    untrusted_client
        .request::<Value>(
            "editor.apply_edit",
            json!({
                "bufferId": buf_id,
                "edit": { "kind": "insertText", "text": "// survived devcontainer reconnect\n" }
            }),
        )
        .await
        .expect("edit main.rs");
    let dirty_text: String = untrusted_client
        .request("editor.get_text", json!({ "bufferId": buf_id }))
        .await
        .expect("get_text");
    let journal = DirtyBufferJournal::new();
    journal.upsert(RemoteDirtyBufferSnapshot {
        buffer_id: buf_id.clone(),
        path: Some("main.rs".to_string()),
        language: "rust".to_string(),
        content: dirty_text,
        caret_line: 1,
        caret_col: 1,
        revision: 1,
    });

    untrusted_client.force_kill_transport();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!untrusted_client.is_connected());

    let trusted_argv = build_server_launch_argv(
        &target,
        &report.remote_binary_path,
        "/workspaces/devproj",
        true,
    )
    .expect("build trusted docker exec argv");
    let reconnected = RemoteWorkspaceClient::spawn_and_connect(
        &trusted_argv,
        RemoteClientOptions {
            workspace_root: "/workspaces/devproj".to_string(),
            workspace_trusted: true,
            ..RemoteClientOptions::default()
        },
    )
    .await
    .expect("reconnect devcontainer");
    let restored_bufs = reconnected
        .rehydrate_dirty_buffers(&journal.snapshot_all())
        .await
        .expect("rehydrate devcontainer dirty buffer");
    assert_eq!(restored_bufs, 1);

    // Restore dynamic TCP forward after reconnect!
    let restored_ports = dc_pf
        .restore_all(&target, Some(Arc::clone(&reconnected)))
        .await;
    assert_eq!(restored_ports, 1);
    let mut dc_tcp2 = tokio::net::TcpStream::connect(("127.0.0.1", fwd_dc.local_port))
        .await
        .expect("connect restored devcontainer port");
    dc_tcp2.write_all(b"AFTER_RC").await.expect("write2");
    let mut dc_buf2 = [0u8; 20];
    let n2 = tokio::time::timeout(Duration::from_secs(5), dc_tcp2.read(&mut dc_buf2))
        .await
        .expect("timeout2")
        .expect("read2");
    assert_eq!(&dc_buf2[..n2], b"CTR_ECHO:AFTER_RC");
    dc_pf.stop_all();

    // Save restored buffer & commit inside Dev Container
    reconnected
        .request::<Value>("editor.save_file", json!({ "bufferId": buf_id }))
        .await
        .expect("save main.rs in devcontainer");
    assert!(
        std::fs::read_to_string(host_ws.join("main.rs"))
            .expect("read main.rs")
            .contains("survived devcontainer reconnect")
    );
    reconnected
        .request::<Value>("git.stage", json!({ "paths": ["main.rs"] }))
        .await
        .expect("git.stage in devcontainer");
    let hash: String = reconnected
        .request(
            "git.commit",
            json!({ "message": "feat: verified devcontainer reconnect + lsp + pty + forward" }),
        )
        .await
        .expect("git.commit in devcontainer");
    assert!(!hash.trim().is_empty());

    reconnected.shutdown().await;
}
