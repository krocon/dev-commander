use crate::cpu::{parse_collapsed_stacks, parse_v8_cpuprofile};
use crate::heap::parse_v8_heapsnapshot;
use crate::models::{CpuProfileReport, HeapSnapshotReport};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

const MAX_PROFILE_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_LIVE_HEAP_SNAPSHOT_BYTES: usize = 128 * 1024 * 1024;
const V8_INSPECTOR_IO_TIMEOUT: Duration = Duration::from_secs(30);

/// Detected external native profiler CLI available on the host `PATH` (`samply`, `cargo-flamegraph`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeProfilerTool {
    pub id: String,
    pub name: String,
    pub command: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    pub description: String,
}

/// Loads and parses a `.cpuprofile` (V8 JSON) or `.folded` (collapsed stacks) file from disk.
pub fn load_cpu_profile_file(path: &Path) -> DcResult<CpuProfileReport> {
    let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "CPU profile path is not a file",
            path,
        ));
    }
    if meta.len() > MAX_PROFILE_FILE_BYTES {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "CPU profile file exceeds 256 MiB safety limit",
            path,
        ));
    }
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    let trimmed = raw.trim_start();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut report = if ext == "folded" || ext == "collapsed" || !trimmed.starts_with('{') {
        parse_collapsed_stacks(&raw)?
    } else {
        parse_v8_cpuprofile(&raw)?
    };
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        report.title = name.to_owned();
    }
    Ok(report)
}

/// Loads and parses a V8 `.heapsnapshot` file from disk.
pub fn load_heap_snapshot_file(path: &Path) -> DcResult<HeapSnapshotReport> {
    let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if !meta.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Heap snapshot path is not a file",
            path,
        ));
    }
    if meta.len() > MAX_PROFILE_FILE_BYTES {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "Heap snapshot file exceeds 256 MiB safety limit",
            path,
        ));
    }
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    let mut report = parse_v8_heapsnapshot(&raw)?;
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        report.title = name.to_owned();
    }
    Ok(report)
}

/// Validates a V8 Inspector WebSocket URL (loopback `ws://` or TLS `wss://`).
pub fn validate_inspector_ws_url(ws_url: &str) -> DcResult<String> {
    let trimmed = ws_url.trim();
    if trimmed.starts_with("wss://") {
        return Ok(trimmed.to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix("ws://") {
        let host_port = rest.split('/').next().unwrap_or("");
        let host = if host_port.starts_with('[') {
            host_port
                .split(']')
                .next()
                .map(|s| format!("{s}]"))
                .unwrap_or_default()
        } else {
            host_port.split(':').next().unwrap_or("").to_owned()
        };
        if matches!(
            host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "[::1]"
        ) {
            return Ok(trimmed.to_owned());
        }
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Plaintext ws:// V8 Inspector is restricted to loopback (got '{host}')"),
        ));
    }
    Err(DcError::new(
        DcErrorCode::InvalidInput,
        format!("Invalid V8 Inspector WebSocket URL: {trimmed}"),
    ))
}

/// Captures a live V8 CPU profile over WebSocket CDP (`Profiler.enable` -> `Profiler.start` ->
/// `duration_ms` -> `Profiler.stop`) and parses it into a normalized [`CpuProfileReport`].
pub async fn capture_v8_cpu_profile(ws_url: &str, duration_ms: u64) -> DcResult<CpuProfileReport> {
    let validated = validate_inspector_ws_url(ws_url)?;
    let clamped_ms = duration_ms.clamp(100, 60_000);

    let (mut ws, _) = connect_async(&validated).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to connect V8 Inspector '{validated}': {err}"),
        )
    })?;

    send_cdp_and_wait(&mut ws, 1, "Profiler.enable", None).await?;
    send_cdp_and_wait(&mut ws, 2, "Profiler.start", None).await?;
    tokio::time::sleep(Duration::from_millis(clamped_ms)).await;
    let stop_result = send_cdp_and_wait(&mut ws, 3, "Profiler.stop", None).await?;
    let _ = ws.close(None).await;

    let profile_val = stop_result.get("profile").ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "V8 Inspector Profiler.stop response did not contain a `profile` object",
        )
    })?;
    let profile_json = serde_json::to_string(profile_val).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize captured V8 profile: {err}"),
        )
    })?;
    let mut report = parse_v8_cpuprofile(&profile_json)?;
    report.title = format!("Live V8 CPU Capture ({clamped_ms}ms)");
    Ok(report)
}

/// Captures a live V8 Heap Snapshot over WebSocket CDP (`HeapProfiler.enable` ->
/// `HeapProfiler.takeHeapSnapshot`), reassembling streamed `addHeapSnapshotChunk` events.
pub async fn capture_v8_heap_snapshot(ws_url: &str) -> DcResult<HeapSnapshotReport> {
    let validated = validate_inspector_ws_url(ws_url)?;
    let (mut ws, _) = connect_async(&validated).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to connect V8 Inspector '{validated}': {err}"),
        )
    })?;

    send_cdp_and_wait(&mut ws, 1, "HeapProfiler.enable", None).await?;
    let take_cmd = json!({
        "id": 2,
        "method": "HeapProfiler.takeHeapSnapshot",
        "params": { "reportProgress": false }
    });
    ws.send(Message::Text(take_cmd.to_string().into()))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to send HeapProfiler.takeHeapSnapshot: {err}"),
            )
        })?;

    let mut chunks = String::new();
    let collect_res = tokio::time::timeout(V8_INSPECTOR_IO_TIMEOUT, async {
        while let Some(frame_res) = ws.next().await {
            let msg = frame_res.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("V8 Inspector WebSocket read error: {err}"),
                )
            })?;
            let Message::Text(text) = msg else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(text.as_str()) else {
                continue;
            };
            if val.get("method").and_then(Value::as_str)
                == Some("HeapProfiler.addHeapSnapshotChunk")
                && let Some(chunk) = val
                    .get("params")
                    .and_then(|p| p.get("chunk"))
                    .and_then(Value::as_str)
            {
                if chunks.len().saturating_add(chunk.len()) > MAX_LIVE_HEAP_SNAPSHOT_BYTES {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        "Live V8 heap snapshot exceeded 128 MiB capture limit",
                    ));
                }
                chunks.push_str(chunk);
            } else if val.get("id").and_then(Value::as_u64) == Some(2) {
                if let Some(err) = val.get("error") {
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        format!("V8 HeapProfiler.takeHeapSnapshot failed: {err}"),
                    ));
                }
                break;
            }
        }
        Ok::<(), DcError>(())
    })
    .await
    .map_err(|_| {
        DcError::new(
            DcErrorCode::IoError,
            "Timed out waiting for V8 HeapProfiler.takeHeapSnapshot completion",
        )
    })?;
    let _ = ws.close(None).await;
    collect_res?;

    if chunks.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "V8 Inspector returned an empty heap snapshot stream",
        ));
    }

    let mut report = parse_v8_heapsnapshot(&chunks)?;
    report.title = "Live V8 Heap Snapshot".to_owned();
    Ok(report)
}

/// Detects optional native Rust profilers (`samply`, `cargo-flamegraph`) installed on `PATH`.
#[must_use]
pub fn detect_native_profilers() -> Vec<NativeProfilerTool> {
    let candidates = [
        (
            "samply",
            "samply",
            "samply",
            "Sampling CPU profiler for Rust/native binaries on macOS & Linux",
        ),
        (
            "cargo-flamegraph",
            "cargo-flamegraph",
            "cargo-flamegraph",
            "Generates folded stacks and flamegraphs for Cargo targets",
        ),
    ];

    candidates
        .into_iter()
        .map(|(id, name, bin, desc)| {
            let resolved = find_executable_in_path(bin);
            NativeProfilerTool {
                id: id.to_owned(),
                name: name.to_owned(),
                command: bin.to_owned(),
                available: resolved.is_some(),
                resolved_path: resolved,
                description: desc.to_owned(),
            }
        })
        .collect()
}

fn find_executable_in_path(name: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe.to_string_lossy().into_owned());
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

async fn send_cdp_and_wait<S>(
    ws: &mut S,
    id: u64,
    method: &str,
    params: Option<Value>,
) -> DcResult<Value>
where
    S: SinkExt<Message>
        + StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
    S::Error: std::fmt::Display,
{
    let req = json!({
        "id": id,
        "method": method,
        "params": params.unwrap_or_else(|| json!({})),
    });
    ws.send(Message::Text(req.to_string().into()))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to send V8 Inspector '{method}': {err}"),
            )
        })?;

    tokio::time::timeout(V8_INSPECTOR_IO_TIMEOUT, async {
        while let Some(frame_res) = ws.next().await {
            let msg = frame_res.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("V8 Inspector read error during '{method}': {err}"),
                )
            })?;
            let Message::Text(text) = msg else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(text.as_str()) else {
                continue;
            };
            if val.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(err) = val.get("error") {
                    return Err(DcError::new(
                        DcErrorCode::Internal,
                        format!("V8 Inspector '{method}' error: {err}"),
                    ));
                }
                return Ok(val.get("result").cloned().unwrap_or(Value::Null));
            }
        }
        Err(DcError::new(
            DcErrorCode::IoError,
            format!("V8 Inspector closed before replying to '{method}'"),
        ))
    })
    .await
    .map_err(|_| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Timed out waiting for V8 Inspector reply to '{method}'"),
        )
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[tokio::test]
    async fn captures_live_v8_cpu_profile_and_heap_snapshot_over_websocket() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind v8 mock ws");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (stream, _) = listener.accept().await.expect("accept");
                let mut ws = accept_async(stream).await.expect("ws accept");
                while let Some(Ok(Message::Text(raw))) = ws.next().await {
                    let req: Value = serde_json::from_str(raw.as_str()).expect("json");
                    let id = req["id"].as_u64().unwrap_or(0);
                    let method = req["method"].as_str().unwrap_or("");
                    match method {
                        "Profiler.stop" => {
                            let resp = json!({
                                "id": id,
                                "result": {
                                    "profile": {
                                        "nodes": [
                                            { "id": 1, "callFrame": { "functionName": "(root)", "scriptId": "0", "url": "", "lineNumber": -1, "columnNumber": -1 }, "hitCount": 0, "children": [2] },
                                            { "id": 2, "callFrame": { "functionName": "renderFrame", "scriptId": "1", "url": "src/app.ts", "lineNumber": 9, "columnNumber": 1 }, "hitCount": 4, "children": [] }
                                        ],
                                        "startTime": 0,
                                        "endTime": 4000,
                                        "samples": [2, 2, 2, 2],
                                        "timeDeltas": [1000, 1000, 1000, 1000]
                                    }
                                }
                            });
                            let _ = ws.send(Message::Text(resp.to_string().into())).await;
                        }
                        "HeapProfiler.takeHeapSnapshot" => {
                            let snapshot_json = r#"{"snapshot":{"meta":{"node_fields":["type","name","id","self_size","edge_count"],"node_types":[["synthetic","object"],"string","number","number","number"],"edge_fields":["type","name_or_index","to_node"],"edge_types":[["property"],"string_or_number","node"]},"title":"LiveV8"},"nodes":[0,0,1,0,1,1,1,2,256,0],"edges":[0,1,5],"strings":["(GC roots)","Widget"]}"#;
                            let mid = snapshot_json.len() / 2;
                            let c1 = json!({
                                "method": "HeapProfiler.addHeapSnapshotChunk",
                                "params": { "chunk": &snapshot_json[..mid] }
                            });
                            let c2 = json!({
                                "method": "HeapProfiler.addHeapSnapshotChunk",
                                "params": { "chunk": &snapshot_json[mid..] }
                            });
                            let done = json!({ "id": id, "result": {} });
                            let _ = ws.send(Message::Text(c1.to_string().into())).await;
                            let _ = ws.send(Message::Text(c2.to_string().into())).await;
                            let _ = ws.send(Message::Text(done.to_string().into())).await;
                        }
                        _ => {
                            let resp = json!({ "id": id, "result": {} });
                            let _ = ws.send(Message::Text(resp.to_string().into())).await;
                        }
                    }
                }
            }
        });

        let ws_url = format!("ws://127.0.0.1:{}/inspector", addr.port());
        let cpu = capture_v8_cpu_profile(&ws_url, 100)
            .await
            .expect("capture live v8 cpu profile");
        assert_eq!(cpu.total_samples, 4);
        assert_eq!(cpu.hotspots[0].name, "renderFrame");

        let heap = capture_v8_heap_snapshot(&ws_url)
            .await
            .expect("capture live v8 heap snapshot");
        assert_eq!(heap.total_shallow_bytes, 256);
        assert!(
            heap.constructors
                .iter()
                .any(|c| c.constructor_name == "Widget")
        );

        server.abort();
    }

    #[test]
    fn loads_folded_and_cpuprofile_files_and_deep_dominator_chain_converges() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let folded_path = dir.path().join("sample.folded");
        std::fs::write(&folded_path, "main;work 30\nmain;idle 70\n").expect("write folded");
        let report = load_cpu_profile_file(&folded_path).expect("load folded");
        assert_eq!(report.title, "sample.folded");
        assert_eq!(report.total_samples, 100);

        // Deep 160-node chain (> old 64-round limit!) verifying exact dominator convergence + O(N) same-ctor flag!
        let depth = 160usize;
        let mut nodes = Vec::with_capacity((depth + 1) * 5);
        let mut edges = Vec::with_capacity(depth * 3);
        // Node 0: synthetic root -> Node 1
        nodes.extend_from_slice(&[0, 0, 1, 0, 1]);
        edges.extend_from_slice(&[0, 1, 5]);
        for i in 1..=depth {
            let has_child = usize::from(i < depth);
            nodes.extend_from_slice(&[1, 1, (i + 1) as u64, 64, has_child as u64]);
            if i < depth {
                edges.extend_from_slice(&[0, 1, ((i + 1) * 5) as u64]);
            }
        }
        let snap = json!({
            "snapshot": {
                "meta": {
                    "node_fields": ["type", "name", "id", "self_size", "edge_count"],
                    "node_types": [["synthetic", "object"], "string", "number", "number", "number"],
                    "edge_fields": ["type", "name_or_index", "to_node"],
                    "edge_types": [["property"], "string_or_number", "node"]
                },
                "title": "DeepChain"
            },
            "nodes": nodes,
            "edges": edges,
            "strings": ["(GC roots)", "LinkedNode"]
        });
        let snap_path = dir.path().join("deep.heapsnapshot");
        std::fs::write(&snap_path, snap.to_string()).expect("write heap snapshot");
        let heap = load_heap_snapshot_file(&snap_path).expect("load deep heap snapshot");
        assert_eq!(heap.total_nodes, depth as u64);
        let linked = heap
            .constructors
            .iter()
            .find(|c| c.constructor_name == "LinkedNode")
            .expect("LinkedNode row");
        assert_eq!(linked.object_count, depth as u64);
        assert_eq!(linked.shallow_bytes, (depth * 64) as u64);
        // Top-most LinkedNode dominates all others -> retained equals full chain without double-counting!
        assert_eq!(linked.retained_bytes, (depth * 64) as u64);
    }
}
