use super::*;

#[tauri::command]
pub async fn reveal_in_os_file_manager(
    path: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(Some(&path), &state)?;
    let target = PathBuf::from(path);
    tokio::task::spawn_blocking(move || reveal_path_native(&target))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

pub(crate) fn validate_associated_app_path(path: &str) -> DcResult<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Path must not be empty",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Path must not contain control characters",
        ));
    }
    let target = PathBuf::from(trimmed);
    if !target.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Target path does not exist",
            &target,
        ));
    }
    Ok(target)
}

#[tauri::command]
pub async fn open_in_associated_app(path: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(std::path::Path::new(path.trim()))?;
        let target = validate_associated_app_path(&path)?;
        open_associated_path_native(&target)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[cfg(target_os = "macos")]
fn open_associated_path_native(path: &std::path::Path) -> DcResult<()> {
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to open path in associated application: {err}"),
            )
        })
}

#[cfg(target_os = "windows")]
fn open_associated_path_native(path: &std::path::Path) -> DcResult<()> {
    std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to open path in associated application: {err}"),
            )
        })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_associated_path_native(path: &std::path::Path) -> DcResult<()> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to open path in associated application: {err}"),
            )
        })
}

#[cfg(target_os = "macos")]
fn reveal_path_native(path: &std::path::Path) -> DcResult<()> {
    let mut cmd = std::process::Command::new("open");
    if path.is_file() {
        cmd.arg("-R");
    }
    cmd.arg(path);
    cmd.spawn().map(|_| ()).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to reveal path: {err}"),
        )
    })
}

#[cfg(target_os = "windows")]
fn reveal_path_native(path: &std::path::Path) -> DcResult<()> {
    let mut cmd = std::process::Command::new("explorer");
    if path.is_file() {
        cmd.arg(format!("/select,{}", path.display()));
    } else {
        cmd.arg(path);
    }
    cmd.spawn().map(|_| ()).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to reveal path: {err}"),
        )
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn reveal_path_native(path: &std::path::Path) -> DcResult<()> {
    let dir = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    std::process::Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to reveal path: {err}"),
            )
        })
}

pub(crate) fn validate_external_url(url: &str) -> DcResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "URL must not be empty",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "URL must not contain control characters",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Only http:// and https:// URLs can be opened in the browser",
        ));
    }
    Ok(trimmed.to_string())
}

#[tauri::command]
pub async fn open_external_url(url: String, state: State<'_, BackendState>) -> DcResult<()> {
    crate::sync_onboarding_commands::require_welcome_or_trusted_local_workspace(None, &state)?;
    let validated = validate_external_url(&url)?;
    // Desktop E2E only (debug harness, never in release builds): record instead of launching.
    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    if crate::e2e_harness::record_external_url(&validated) {
        return Ok(());
    }
    tokio::task::spawn_blocking(move || open_url_native(&validated))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn watch_workspace_files(
    app: AppHandle,
    state: State<'_, BackendState>,
    root_path: String,
) -> DcResult<()> {
    let target = PathBuf::from(root_path.trim());
    if !target.exists() || !target.is_dir() {
        return Ok(());
    }
    state.set_active_workspace_root(Some(target.clone()));
    if state.lsp.workspace_folders().is_empty() {
        state.lsp.update_workspace_folders(vec![target.clone()]);
    }

    {
        let guard = state
            .watcher
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "watcher lock poisoned"))?;
        if guard.as_ref().is_some_and(|active| active.root == target) {
            return Ok(());
        }
    }

    let watch_root = target.clone();
    let (watcher, rx) = tokio::task::spawn_blocking(move || {
        WorkspaceWatcher::new(&watch_root, std::time::Duration::from_millis(200))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    {
        let mut guard = state
            .watcher
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "watcher lock poisoned"))?;
        *guard = Some(ActiveWorkspaceWatcher {
            root: target,
            _watcher: watcher,
        });
    }

    let lsp = Arc::clone(&state.lsp);
    std::thread::spawn(move || {
        while let Ok(batch) = rx.recv() {
            if !batch.is_empty() {
                let lsp_events: Vec<dc_lsp::LspFileEvent> = batch
                    .iter()
                    .map(|ev| dc_lsp::LspFileEvent {
                        uri: dc_lsp::path_to_file_uri(std::path::Path::new(&ev.path)),
                        change_type: match ev.kind {
                            dc_core::FsChangeKind::Created => dc_lsp::FileChangeType::Created,
                            dc_core::FsChangeKind::Removed => dc_lsp::FileChangeType::Deleted,
                            dc_core::FsChangeKind::Modified | dc_core::FsChangeKind::Renamed => {
                                dc_lsp::FileChangeType::Changed
                            }
                        },
                    })
                    .collect();
                lsp.did_change_watched_files_all(&lsp_events);
                let _ = app.emit("dc://file-changed", &batch);
            }
        }
    });

    Ok(())
}

fn content_type_for_path(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("wasm") => "application/wasm",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn decode_url_path(raw: &str) -> String {
    let without_query = raw.split(['?', '#']).next().unwrap_or("/");
    let bytes = without_query.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle_static_http_client(mut stream: std::net::TcpStream, canonical_root: &std::path::Path) {
    use std::io::{Read, Write};

    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    let mut buf = [0u8; 4096];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        let _ = stream.write_all(
            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    }

    let decoded = decode_url_path(raw_target);
    let rel = decoded.trim_start_matches('/');
    let mut candidate = if rel.is_empty() {
        canonical_root.join("index.html")
    } else {
        canonical_root.join(rel)
    };
    if candidate.is_dir() {
        candidate = candidate.join("index.html");
    }

    let Ok(canonical_file) = dc_core::canonicalize(&candidate) else {
        let _ = stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nNot Found",
        );
        return;
    };
    if !canonical_file.starts_with(canonical_root) || !canonical_file.is_file() {
        let _ = stream.write_all(
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nForbidden",
        );
        return;
    }

    let Ok(body) = std::fs::read(&canonical_file) else {
        let _ = stream.write_all(
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    };
    let mime = content_type_for_path(&canonical_file);
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    if method == "GET" {
        let _ = stream.write_all(&body);
    }
}

pub(super) fn spawn_static_server(
    root_dir: &std::path::Path,
    active_preview_ports: Arc<RwLock<BTreeSet<u16>>>,
) -> DcResult<ActiveStaticServer> {
    if !root_dir.exists() || !root_dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Static web server root must be an existing directory",
            root_dir,
        ));
    }
    let canonical_root = dc_core::canonicalize(root_dir).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to resolve web server root: {err}"),
        )
    })?;
    let listener = bind_preview_listener(None)?;
    let port = listener
        .local_addr()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read local web server address: {err}"),
            )
        })?
        .port();
    listener.set_nonblocking(true).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to configure local web server socket: {err}"),
        )
    })?;

    if let Ok(mut guard) = active_preview_ports.write() {
        guard.insert(port);
    }

    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_root = canonical_root.clone();
    std::thread::spawn(move || {
        while !thread_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    // On macOS/BSD an accepted socket inherits the listener's non-blocking
                    // flag, so a read can fail with WouldBlock before the request arrives.
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    let root = thread_root.clone();
                    std::thread::spawn(move || handle_static_http_client(stream, &root));
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });

    Ok(ActiveStaticServer {
        root: canonical_root,
        port,
        stop,
        active_preview_ports,
    })
}

#[tauri::command]
pub async fn start_static_web_server(
    state: State<'_, BackendState>,
    root_dir: String,
    entry_file: String,
) -> DcResult<StaticServerInfo> {
    let target_root = PathBuf::from(root_dir.trim());
    let canonical_target = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&target_root)?;
        if !target_root.exists() || !target_root.is_dir() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Static web server root must be an existing directory",
                &target_root,
            ));
        }
        dc_core::canonicalize(&target_root).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to resolve web server root: {err}"),
            )
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    let clean_entry = entry_file.trim().trim_start_matches('/').to_string();
    {
        let guard = state
            .static_server
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "static server lock poisoned"))?;
        if let Some(active) = guard.as_ref()
            && active.root == canonical_target
        {
            let url = if clean_entry.is_empty() {
                format!("http://127.0.0.1:{}/", active.port)
            } else {
                format!("http://127.0.0.1:{}/{clean_entry}", active.port)
            };
            return Ok(StaticServerInfo {
                port: active.port,
                url,
                root_dir: active.root.to_string_lossy().into_owned(),
            });
        }
    }

    let spawn_root = canonical_target.clone();
    let preview_ports = Arc::clone(&state.active_preview_ports);
    let active =
        tokio::task::spawn_blocking(move || spawn_static_server(&spawn_root, preview_ports))
            .await
            .map_err(|err| {
                DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
            })??;
    let port = active.port;
    let root_str = active.root.to_string_lossy().into_owned();

    {
        let mut guard = state
            .static_server
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "static server lock poisoned"))?;
        *guard = Some(active);
    }

    let url = if clean_entry.is_empty() {
        format!("http://127.0.0.1:{port}/")
    } else {
        format!("http://127.0.0.1:{port}/{clean_entry}")
    };
    Ok(StaticServerInfo {
        port,
        url,
        root_dir: root_str,
    })
}

#[cfg(target_os = "macos")]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[cfg(target_os = "windows")]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}
