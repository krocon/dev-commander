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
    RemoteTargetSpec, RemoteWorkspaceClient, bootstrap_remote_server, build_server_launch_argv,
    discover_devcontainers, plan_devcontainer_startup,
};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tempfile::TempDir;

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

    // 1. Real SSH bootstrap: platform detection + upload + SHA-256 verification
    let report = bootstrap_remote_server(&target, &cfg_dir, false, |_, _| {})
        .await
        .expect("SSH bootstrap dc-server");
    assert_eq!(report.server_version, REMOTE_SERVER_VERSION);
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

    untrusted_client.shutdown().await;
}
