//! Real subprocess integration test for `dc mcp` stdio-to-Streamable-HTTP bridge.

use dc_core::DcResult;
use dc_mcp::{
    IdeMcpHost, IdeMcpHostFuture, IdeMcpServerConfig, IdeMcpServerEvent, IdeMcpServerManager,
    ide_mcp_lockfile_path,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::broadcast;

struct StubHost(PathBuf);

impl IdeMcpHost for StubHost {
    fn active_workspace_root(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }

    fn is_workspace_trusted(&self, _workspace_root: &Path) -> bool {
        true
    }

    fn call_tool<'a>(
        &'a self,
        tool_name: &'a str,
        _arguments: Value,
        _event_tx: &'a broadcast::Sender<IdeMcpServerEvent>,
    ) -> IdeMcpHostFuture<'a, DcResult<Value>> {
        Box::pin(async move {
            Ok(json!({
                "tool": tool_name,
                "diagnostics": ["src/index.ts:1:1 [Error] Demo live diagnostic"]
            }))
        })
    }
}

#[tokio::test]
async fn dc_mcp_cli_binary_bridges_stdio_to_live_ide_mcp_server() {
    let cfg_dir = TempDir::new().expect("cfg");
    let ws_dir = TempDir::new().expect("ws");
    let server = IdeMcpServerManager::new();
    let host = Arc::new(StubHost(ws_dir.path().to_path_buf()));

    let status = server
        .start(cfg_dir.path(), IdeMcpServerConfig::default(), host)
        .await
        .expect("start ide server");
    assert!(status.running);
    let lockfile_path = ide_mcp_lockfile_path(cfg_dir.path());

    let dc_bin = env!("CARGO_BIN_EXE_dc");
    let mut child = Command::new(dc_bin)
        .args(["mcp", "--lockfile"])
        .arg(&lockfile_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dc mcp");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = BufReader::new(stdout).lines();

    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"clientInfo\":{\"name\":\"claude-code-cli\",\"version\":\"1.0\"}}}\n",
        )
        .await
        .expect("write init");
    stdin.flush().await.expect("flush");

    let init_resp: Value = serde_json::from_str(
        &lines
            .next_line()
            .await
            .expect("read init")
            .expect("init line"),
    )
    .expect("json init");
    assert_eq!(
        init_resp["result"]["serverInfo"]["name"],
        "dev-commander-ide"
    );
    assert_eq!(init_resp["result"]["protocolVersion"], "2025-11-25");

    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"ide_get_diagnostics\",\"arguments\":{}}}\n",
        )
        .await
        .expect("write diag");
    stdin.flush().await.expect("flush");

    let diag_resp: Value = serde_json::from_str(
        &lines
            .next_line()
            .await
            .expect("read diag")
            .expect("diag line"),
    )
    .expect("json diag");
    assert!(
        diag_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("Demo live diagnostic")
    );

    drop(stdin);
    let exit = child.wait().await.expect("wait dc mcp");
    assert!(exit.success(), "dc mcp must exit 0 cleanly on stdin EOF");

    let _ = server.stop().await;
}
