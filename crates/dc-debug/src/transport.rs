//! TCP DAP adapter server launcher, port-banner discovery, and connect-with-timeout helpers.
//!
//! Handles real-world TCP DAP servers including:
//! - `vscode-js-debug`: `node dapDebugServer.js 0 127.0.0.1` -> `Debug server listening at 127.0.0.1:<port>`
//! - `codelldb`: `codelldb --port 0` -> `Listening on port <port>`
//! - `dlv dap`: `dlv dap --listen=127.0.0.1:0` -> `DAP server listening at: 127.0.0.1:<port>`

use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, mpsc};
use tokio::task::JoinHandle;

/// Default startup timeout while waiting for a TCP DAP adapter to print its listening port.
pub const DEFAULT_TCP_STARTUP_TIMEOUT: Duration = Duration::from_secs(15);

/// Default TCP connect timeout once the listening address is known.
pub const DEFAULT_TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Callback invoked for adapter server stdout/stderr diagnostic lines (`(is_stderr, line)`).
pub type AdapterOutputCallback = Arc<dyn Fn(bool, String) + Send + Sync>;

/// Running TCP DAP adapter server process capable of accepting multiple DAP connections
/// (e.g. a parent session plus one or more `startDebugging` child sessions in `vscode-js-debug`).
pub struct TcpAdapterServer {
    addr: SocketAddr,
    child: AsyncMutex<Option<Child>>,
    tasks: AsyncMutex<Vec<JoinHandle<()>>>,
}

impl std::fmt::Debug for TcpAdapterServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TcpAdapterServer")
            .field("addr", &self.addr)
            .finish()
    }
}

impl TcpAdapterServer {
    /// Spawns a TCP DAP server process, discovers its listening `SocketAddr` from stdout/stderr
    /// (or falls back to `fixed_port` when provided), and verifies TCP reachability.
    #[allow(clippy::too_many_arguments)]
    pub async fn spawn(
        program: &Path,
        args: &[String],
        cwd: Option<&Path>,
        env: &BTreeMap<String, String>,
        fixed_port: Option<u16>,
        startup_timeout: Duration,
        on_output: Option<AdapterOutputCallback>,
    ) -> DcResult<Self> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        if !env.is_empty() {
            cmd.envs(env);
        }

        let mut child = cmd.spawn().map_err(|err| DcError::from_io(err, program))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (addr_tx, mut addr_rx) = mpsc::channel::<SocketAddr>(4);
        let (diag_tx, mut diag_rx) = mpsc::channel::<String>(32);
        let mut tasks = Vec::new();

        if let Some(out) = stdout {
            let addr_tx_c = addr_tx.clone();
            let diag_tx_c = diag_tx.clone();
            let cb = on_output.clone();
            tasks.push(tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                let mut found_addr = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    if !found_addr && let Some(parsed) = parse_listening_addr_from_line(&line) {
                        found_addr = true;
                        let _ = addr_tx_c.send(parsed).await;
                    }
                    let _ = diag_tx_c.try_send(line.clone());
                    if let Some(ref sink) = cb {
                        sink(false, line);
                    }
                }
            }));
        }

        if let Some(err_stream) = stderr {
            let addr_tx_c = addr_tx.clone();
            let diag_tx_c = diag_tx.clone();
            let cb = on_output;
            tasks.push(tokio::spawn(async move {
                let mut lines = BufReader::new(err_stream).lines();
                let mut found_addr = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    if !found_addr && let Some(parsed) = parse_listening_addr_from_line(&line) {
                        found_addr = true;
                        let _ = addr_tx_c.send(parsed).await;
                    }
                    let _ = diag_tx_c.try_send(format!("[stderr] {line}"));
                    if let Some(ref sink) = cb {
                        sink(true, line);
                    }
                }
            }));
        }
        drop(addr_tx);
        drop(diag_tx);

        let discovered = discover_server_addr(
            &mut child,
            &mut addr_rx,
            &mut diag_rx,
            fixed_port,
            startup_timeout,
            program,
        )
        .await;

        match discovered {
            Ok(addr) => Ok(Self {
                addr,
                child: AsyncMutex::new(Some(child)),
                tasks: AsyncMutex::new(tasks),
            }),
            Err(err) => {
                for handle in tasks {
                    handle.abort();
                }
                let _ = child.kill().await;
                Err(err)
            }
        }
    }

    /// Returns the local TCP socket address the adapter server is listening on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Opens a fresh TCP connection to this adapter server with retry and timeout.
    pub async fn connect(&self, timeout: Duration) -> DcResult<TcpStream> {
        connect_tcp_with_retry(self.addr, timeout).await
    }

    /// Aborts background stream tasks and terminates the adapter server process.
    pub async fn shutdown(&self) {
        {
            let mut tasks = self.tasks.lock().await;
            for handle in tasks.drain(..) {
                handle.abort();
            }
        }
        {
            let mut guard = self.child.lock().await;
            if let Some(mut child) = guard.take() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
    }
}

async fn discover_server_addr(
    child: &mut Child,
    addr_rx: &mut mpsc::Receiver<SocketAddr>,
    diag_rx: &mut mpsc::Receiver<String>,
    fixed_port: Option<u16>,
    startup_timeout: Duration,
    program: &Path,
) -> DcResult<SocketAddr> {
    let deadline = tokio::time::Instant::now() + startup_timeout;
    let mut recent_diag: Vec<String> = Vec::new();

    if let Some(port) = fixed_port.filter(|&p| p > 0) {
        let fixed_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        while tokio::time::Instant::now() < deadline {
            if let Ok(addr) = addr_rx.try_recv() {
                return Ok(addr);
            }
            if let Ok(stream) =
                tokio::time::timeout(Duration::from_millis(120), TcpStream::connect(fixed_addr))
                    .await
                && stream.is_ok()
            {
                return Ok(fixed_addr);
            }
            if let Ok(Some(status)) = child.try_wait() {
                drain_diag(diag_rx, &mut recent_diag);
                return Err(format_premature_exit(program, status, &recent_diag));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        drain_diag(diag_rx, &mut recent_diag);
        return Err(DcError::new(
            DcErrorCode::Cancelled,
            format!(
                "Timed out waiting for DAP TCP server '{}' on port {port}. Output: {}",
                program.display(),
                format_diag(&recent_diag)
            ),
        ));
    }

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            drain_diag(diag_rx, &mut recent_diag);
            return Err(DcError::new(
                DcErrorCode::Cancelled,
                format!(
                    "Timed out waiting for DAP TCP server '{}' to report listening port. Output: {}",
                    program.display(),
                    format_diag(&recent_diag)
                ),
            ));
        }

        tokio::select! {
            maybe_addr = addr_rx.recv() => {
                match maybe_addr {
                    Some(addr) => return Ok(addr),
                    None => {
                        drain_diag(diag_rx, &mut recent_diag);
                        let status_text = match child.try_wait() {
                            Ok(Some(status)) => format!("exited with {status}"),
                            _ => "closed stdout/stderr before reporting a listening port".to_owned(),
                        };
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!(
                                "DAP TCP server '{}' {status_text}. Output: {}",
                                program.display(),
                                format_diag(&recent_diag)
                            ),
                        ));
                    }
                }
            }
            Some(line) = diag_rx.recv() => {
                if recent_diag.len() < 20 {
                    recent_diag.push(line);
                }
            }
            status = child.wait() => {
                drain_diag(diag_rx, &mut recent_diag);
                return match status {
                    Ok(exit) => Err(format_premature_exit(program, exit, &recent_diag)),
                    Err(err) => Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("DAP TCP server '{}' wait failed: {err}", program.display()),
                    )),
                };
            }
            _ = tokio::time::sleep(remaining) => {}
        }
    }
}

fn drain_diag(diag_rx: &mut mpsc::Receiver<String>, buf: &mut Vec<String>) {
    while let Ok(line) = diag_rx.try_recv() {
        if buf.len() < 20 {
            buf.push(line);
        }
    }
}

fn format_diag(lines: &[String]) -> String {
    if lines.is_empty() {
        "<no output>".to_owned()
    } else {
        lines.join(" | ")
    }
}

fn format_premature_exit(
    program: &Path,
    status: std::process::ExitStatus,
    diag: &[String],
) -> DcError {
    DcError::new(
        DcErrorCode::IoError,
        format!(
            "DAP TCP server '{}' exited before accepting connections ({status}). Output: {}",
            program.display(),
            format_diag(diag)
        ),
    )
}

/// Connects a `TcpStream` to `addr`, retrying brief `ECONNREFUSED` races until `timeout`.
pub async fn connect_tcp_with_retry(addr: SocketAddr, timeout: Duration) -> DcResult<TcpStream> {
    let deadline = tokio::time::Instant::now() + timeout;
    let mut last_err: Option<std::io::Error> = None;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            let detail = last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "connect timeout".to_owned());
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Failed to connect to DAP TCP server at {addr}: {detail}"),
            ));
        }

        let attempt_timeout = remaining.min(Duration::from_millis(500));
        match tokio::time::timeout(attempt_timeout, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Ok(Err(err)) => {
                last_err = Some(err);
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        }
    }
}

/// Parses a TCP DAP server listening address from a stdout/stderr startup banner line.
///
/// Recognized formats:
/// - `Debug server listening at 127.0.0.1:54321` (`vscode-js-debug`)
/// - `Debug server listening at ::1:54321` / `[::1]:54321` (`vscode-js-debug` IPv6)
/// - `DAP server listening at: 127.0.0.1:38697` (`dlv dap`)
/// - `Listening on port 49152` (`codelldb`)
/// - Generic `listening on|at <host>:<port>` or `port <N>`
pub fn parse_listening_addr_from_line(line: &str) -> Option<SocketAddr> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let listen_pos = lower.find("listening")?;
    let tail = trimmed[listen_pos + "listening".len()..].trim();
    let tail = tail
        .strip_prefix("at:")
        .or_else(|| tail.strip_prefix("at"))
        .or_else(|| tail.strip_prefix("on:"))
        .or_else(|| tail.strip_prefix("on"))
        .unwrap_or(tail)
        .trim();
    let tail = if let Some(after_colon) = tail.strip_prefix(": ") {
        after_colon.trim()
    } else {
        tail
    };

    // Case 1: "port <N>" (e.g. CodeLLDB: "Listening on port 49152")
    let tail_lower = tail.to_ascii_lowercase();
    if let Some(after_port) = tail_lower.strip_prefix("port") {
        let port_str = after_port
            .trim()
            .trim_start_matches(':')
            .trim()
            .split(|c: char| !c.is_ascii_digit())
            .next()?;
        let port: u16 = port_str.parse().ok().filter(|&p| p > 0)?;
        return Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }

    // Take first whitespace-delimited endpoint token and strip trailing punctuation.
    let token = tail
        .split_whitespace()
        .next()?
        .trim_end_matches(['.', ',', ';', ')', '"']);

    parse_host_port_token(token)
}

fn parse_host_port_token(token: &str) -> Option<SocketAddr> {
    if let Ok(sock) = token.parse::<SocketAddr>() {
        return Some(normalize_unspecified_addr(sock));
    }

    // Handle bare IPv6 without brackets, e.g. "::1:54321" or ":::54321" from Node's net.Server
    if let Some((host_part, port_part)) = token.rsplit_once(':') {
        let port: u16 = port_part.parse().ok().filter(|&p| p > 0)?;
        let host_clean = host_part.trim_matches(|c| c == '[' || c == ']');
        if host_clean.is_empty() || host_clean.eq_ignore_ascii_case("localhost") {
            return Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
        }
        if let Ok(ip) = host_clean.parse::<IpAddr>() {
            return Some(normalize_unspecified_addr(SocketAddr::new(ip, port)));
        }
    }

    None
}

fn normalize_unspecified_addr(addr: SocketAddr) -> SocketAddr {
    match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), addr.port())
        }
        _ => addr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vscode_js_debug_codelldb_and_delve_banners() {
        assert_eq!(
            parse_listening_addr_from_line("Debug server listening at 127.0.0.1:54321"),
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 54321))
        );
        assert_eq!(
            parse_listening_addr_from_line("Debug server listening at ::1:54322"),
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 54322))
        );
        assert_eq!(
            parse_listening_addr_from_line("Debug server listening at [::1]:54323"),
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 54323))
        );
        assert_eq!(
            parse_listening_addr_from_line("Debug server listening at localhost:9230"),
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9230))
        );
        assert_eq!(
            parse_listening_addr_from_line("Listening on port 49152"),
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 49152))
        );
        assert_eq!(
            parse_listening_addr_from_line("DAP server listening at: 127.0.0.1:38697"),
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 38697))
        );
        assert_eq!(
            parse_listening_addr_from_line("Listening at 0.0.0.0:8123"),
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8123))
        );
        assert_eq!(parse_listening_addr_from_line("unrelated log line"), None);
    }
}
