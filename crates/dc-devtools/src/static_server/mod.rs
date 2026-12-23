mod assets;
mod http;
#[cfg(test)]
mod tests;

pub use assets::{LIVE_RELOAD_COMMENT, inject_live_reload_html, resolve_mime_type};

use dc_core::{DcError, DcErrorCode, DcResult, WorkspaceWatcher};
use http::handle_connection;
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, oneshot};
use tokio::task::JoinHandle;

const MAX_STATIC_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Server-Sent Events endpoint for live reload broadcasts.
pub const LIVE_RELOAD_ENDPOINT: &str = "/___dc_live_reload";

/// Live reload broadcast event emitted over `/___dc_live_reload` SSE stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveReloadEvent {
    pub kind: String,
    pub path: String,
}

/// Configuration for [`StaticPreviewServer`].
#[derive(Debug, Clone)]
pub struct StaticServerConfig {
    pub root_dir: PathBuf,
    /// Loopback TCP port (`0` selects an OS-assigned ephemeral port).
    pub port: u16,
    /// Inject a live-reload SSE script and watch `root_dir` for changes.
    pub inject_live_reload: bool,
    /// Default file served for directory requests (defaults to `"index.html"`).
    pub index_file: String,
    /// Maximum single static file size allowed (defaults to 256 MiB).
    pub max_file_bytes: u64,
}

impl StaticServerConfig {
    #[must_use]
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
            port: 0,
            inject_live_reload: true,
            index_file: "index.html".to_owned(),
            max_file_bytes: MAX_STATIC_FILE_BYTES,
        }
    }
}

struct ServerState {
    canonical_root: PathBuf,
    inject_live_reload: bool,
    index_file: String,
    max_file_bytes: u64,
    reload_tx: broadcast::Sender<LiveReloadEvent>,
}

/// Lightweight loopback-only (`127.0.0.1`) async HTTP/1.1 static file server with SSE Live Reload,
/// HTTP `Range` streaming (`206 Partial Content`), and canonical `301` directory redirects.
pub struct StaticPreviewServer {
    addr: SocketAddr,
    root_dir: PathBuf,
    reload_tx: broadcast::Sender<LiveReloadEvent>,
    _watcher: Option<WorkspaceWatcher>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<JoinHandle<()>>,
}

impl StaticPreviewServer {
    /// Binds to `127.0.0.1:<port>`, starts the filtered file watcher (when live reload is enabled),
    /// and spawns the async accept loop.
    pub async fn start(config: StaticServerConfig) -> DcResult<Self> {
        let root_dir_for_check = config.root_dir.clone();
        let canonical_root = tokio::task::spawn_blocking(move || -> DcResult<PathBuf> {
            let meta = std::fs::metadata(&root_dir_for_check)
                .map_err(|err| DcError::from_io(err, &root_dir_for_check))?;
            if !meta.is_dir() {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Static preview root must be a directory",
                    &root_dir_for_check,
                ));
            }
            dc_core::canonicalize(&root_dir_for_check)
                .map_err(|err| DcError::from_io(err, &root_dir_for_check))
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join failed: {err}")))??;

        let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), config.port);
        let listener = TcpListener::bind(bind_addr).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to bind static preview server on {bind_addr}: {err}"),
            )
        })?;
        let local_addr = listener.local_addr().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to inspect static preview socket address: {err}"),
            )
        })?;

        let (reload_tx, _) = broadcast::channel::<LiveReloadEvent>(64);
        let watcher = if config.inject_live_reload {
            let tx_watch = reload_tx.clone();
            let root_for_watch = canonical_root.clone();
            match WorkspaceWatcher::new(&canonical_root, Duration::from_millis(80)) {
                Ok((w, rx)) => {
                    std::thread::spawn(move || {
                        while let Ok(events) = rx.recv() {
                            for ev in events {
                                let changed_path = PathBuf::from(&ev.path);
                                let canon_ev =
                                    dc_core::canonicalize(&changed_path).unwrap_or(changed_path);
                                let rel = canon_ev
                                    .strip_prefix(&root_for_watch)
                                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                                    .unwrap_or_else(|_| ev.path.clone());
                                let is_css = rel.to_ascii_lowercase().ends_with(".css");
                                let _ = tx_watch.send(LiveReloadEvent {
                                    kind: if is_css { "css" } else { "full" }.to_owned(),
                                    path: rel,
                                });
                            }
                        }
                    });
                    Some(w)
                }
                Err(_) => None,
            }
        } else {
            None
        };

        let state = Arc::new(ServerState {
            canonical_root: canonical_root.clone(),
            inject_live_reload: config.inject_live_reload,
            index_file: config.index_file,
            max_file_bytes: config.max_file_bytes,
            reload_tx: reload_tx.clone(),
        });

        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let join_handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _peer)) => {
                                let conn_state = Arc::clone(&state);
                                tokio::spawn(async move {
                                    let _ = handle_connection(stream, conn_state).await;
                                });
                            }
                            Err(_) => {
                                break;
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            addr: local_addr,
            root_dir: canonical_root,
            reload_tx,
            _watcher: watcher,
            shutdown_tx: Some(shutdown_tx),
            join_handle: Some(join_handle),
        })
    }

    /// Broadcasts a manual live-reload event to all connected SSE clients.
    pub fn notify_reload(&self, path: impl Into<String>) {
        let p = path.into();
        let is_css = p.to_ascii_lowercase().ends_with(".css");
        let _ = self.reload_tx.send(LiveReloadEvent {
            kind: if is_css { "css" } else { "full" }.to_owned(),
            path: p,
        });
    }

    /// Returns the bound loopback socket address (`127.0.0.1:<port>`).
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Returns the base HTTP URL for the running loopback preview server.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }

    /// Returns the canonicalized root directory served by this instance.
    #[must_use]
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Gracefully stops the listener task and waits for it to exit.
    pub async fn shutdown(mut self) {
        self._watcher = None;
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.await;
        }
    }
}

impl Drop for StaticPreviewServer {
    fn drop(&mut self) {
        self._watcher = None;
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            handle.abort();
        }
    }
}
