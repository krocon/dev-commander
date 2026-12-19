//! Real local loopback HTTP server tests for authenticated `git clone` (Prompt 035 Section 4):
//! - Server 1 requires HTTP Basic Auth with the account token and serves a real bare Git repo via
//!   Smart HTTP (`git upload-pack --stateless-rpc`); authenticated clone succeeds and Server 1
//!   records the expected `Authorization` header.
//! - Server 2 on a DIFFERENT loopback port receives ZERO `Authorization` header both when cloned
//!   directly with Server 1's credentials (host/port mismatch rule) AND when Server 1 redirects
//!   (HTTP 302) to Server 2 (redirect safety).
//! - After cloning, `.git/config`, `git remote get-url origin`, `argv` (`build_clone_command`),
//!   progress events, and error text contain ZERO trace of the token.
//! - Auth failure distinguishes `authUsed=true` (account token rejected) from `authUsed=false`
//!   (no account attached).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use base64::Engine;
use dc_git::{CloneFailureKind, CloneHttpCredentials, CloneOptions, GitRepo, build_clone_command};
use tempfile::TempDir;

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("LC_ALL", "C")
        .output()
        .expect("git command");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn create_bare_repo(root: &Path) -> PathBuf {
    let work = root.join("src-work");
    std::fs::create_dir_all(&work).expect("work dir");
    run_git(&work, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.email", "auth-test@example.com"),
        ("user.name", "Auth Test"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        run_git(&work, &["config", k, v]);
    }
    std::fs::write(work.join("README.md"), "# Private Repo\n").expect("write readme");
    run_git(&work, &["add", "-A"]);
    run_git(&work, &["commit", "-q", "-m", "initial private commit"]);
    let bare = root.join("private.git");
    run_git(
        root,
        &[
            "clone",
            "-q",
            "--bare",
            work.to_str().expect("utf8"),
            bare.to_str().expect("utf8"),
        ],
    );
    bare
}

#[derive(Clone)]
enum ServerMode {
    /// Requires `Authorization: Basic base64(user:token)` and serves `bare_repo` via Smart HTTP.
    SmartHttpAuth {
        expected_auth_header: String,
        bare_repo: PathBuf,
    },
    /// Always redirects every request with 302 to `redirect_target_origin`.
    Redirect302 { target_url: String },
    /// Challenges with 401 until valid Basic Auth is presented, then redirects with 302 to `target_url`.
    AuthThenRedirect302 {
        expected_auth_header: String,
        target_url: String,
    },
    /// Always responds 401 Unauthorized (used to verify foreign host never receives credentials).
    Always401,
}

struct LoopbackGitServer {
    port: u16,
    seen_auth_headers: Arc<Mutex<Vec<Option<String>>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl LoopbackGitServer {
    fn start(mode: ServerMode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let seen_auth_headers = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_auth_headers);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                        handle_http_request(&mut stream, &mode, &seen_clone);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            port,
            seen_auth_headers,
            stop,
            handle: Some(handle),
        }
    }

    fn received_auth_headers(&self) -> Vec<Option<String>> {
        self.seen_auth_headers.lock().expect("lock").clone()
    }
}

impl Drop for LoopbackGitServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

type ParsedHttpReq = (String, String, Vec<(String, String)>, Vec<u8>);

fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttpReq> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos;
            break;
        }
    }

    let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut content_len: usize = 0;
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if kl == "content-length" {
                content_len = val.parse().unwrap_or(0);
            } else if kl == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
            headers.push((kl, val));
        }
    }

    let mut body = raw[header_end + 4..].to_vec();
    if chunked {
        while !body.windows(5).any(|w| w == b"0\r\n\r\n") {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        body = decode_chunked(&body);
    } else {
        while body.len() < content_len {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        body.truncate(content_len);
    }

    Some((method, target, headers, body))
}

fn decode_chunked(mut input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = input.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&input[..pos]).unwrap_or("0").trim();
        let size =
            usize::from_str_radix(size_str.split(';').next().unwrap_or("0"), 16).unwrap_or(0);
        input = &input[pos + 2..];
        if size == 0 || input.len() < size {
            break;
        }
        out.extend_from_slice(&input[..size]);
        input = if input.len() >= size + 2 {
            &input[size + 2..]
        } else {
            &[]
        };
    }
    out
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) {
    let mut resp = format!("HTTP/1.1 {status}\r\n");
    for (k, v) in extra_headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_http_request(
    stream: &mut TcpStream,
    mode: &ServerMode,
    seen: &Arc<Mutex<Vec<Option<String>>>>,
) {
    let Some((method, target, headers, body)) = read_http_request(stream) else {
        return;
    };
    let auth = headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.clone());
    seen.lock().expect("lock").push(auth.clone());

    match mode {
        ServerMode::Always401 => {
            write_response(
                stream,
                "401 Unauthorized",
                &[("WWW-Authenticate", r#"Basic realm="Foreign""#)],
                b"Unauthorized",
            );
        }
        ServerMode::Redirect302 { target_url } => {
            write_response(
                stream,
                "302 Found",
                &[("Location", target_url.as_str())],
                b"",
            );
        }
        ServerMode::AuthThenRedirect302 {
            expected_auth_header,
            target_url,
        } => {
            if auth.as_deref() != Some(expected_auth_header.as_str()) {
                write_response(
                    stream,
                    "401 Unauthorized",
                    &[("WWW-Authenticate", r#"Basic realm="AuthThenRedirect""#)],
                    b"Authentication required",
                );
                return;
            }
            write_response(
                stream,
                "302 Found",
                &[("Location", target_url.as_str())],
                b"",
            );
        }
        ServerMode::SmartHttpAuth {
            expected_auth_header,
            bare_repo,
        } => {
            if auth.as_deref() != Some(expected_auth_header.as_str()) {
                write_response(
                    stream,
                    "401 Unauthorized",
                    &[("WWW-Authenticate", r#"Basic realm="DevCommanderTest""#)],
                    b"Authentication required",
                );
                return;
            }
            if method == "GET" && target.contains("/info/refs?service=git-upload-pack") {
                let out = Command::new("git")
                    .args([
                        "upload-pack",
                        "--stateless-rpc",
                        "--advertise-refs",
                        bare_repo.to_str().expect("utf8"),
                    ])
                    .output()
                    .expect("upload-pack advertise");
                let mut payload = b"001e# service=git-upload-pack\n0000".to_vec();
                payload.extend_from_slice(&out.stdout);
                write_response(
                    stream,
                    "200 OK",
                    &[(
                        "Content-Type",
                        "application/x-git-upload-pack-advertisement",
                    )],
                    &payload,
                );
            } else if method == "POST" && target.ends_with("/git-upload-pack") {
                let mut child = Command::new("git")
                    .args([
                        "upload-pack",
                        "--stateless-rpc",
                        bare_repo.to_str().expect("utf8"),
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("upload-pack spawn");
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(&body);
                }
                let out = child.wait_with_output().expect("upload-pack wait");
                write_response(
                    stream,
                    "200 OK",
                    &[("Content-Type", "application/x-git-upload-pack-result")],
                    &out.stdout,
                );
            } else {
                write_response(stream, "404 Not Found", &[], b"Not Found");
            }
        }
    }
}

#[test]
fn authenticated_clone_sends_token_only_to_matching_host_never_leaks_to_argv_config_or_foreign_port()
 {
    let tmp = TempDir::new().expect("tmp");
    let bare = create_bare_repo(tmp.path());
    let token = "ghp_LoopbackAuthTokenSecret1234567890abcd";
    let expected_basic = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("octo:{token}"))
    );

    let server1 = LoopbackGitServer::start(ServerMode::SmartHttpAuth {
        expected_auth_header: expected_basic.clone(),
        bare_repo: bare,
    });
    let server2 = LoopbackGitServer::start(ServerMode::Always401);
    let redirector = LoopbackGitServer::start(ServerMode::Redirect302 {
        target_url: format!(
            "http://127.0.0.1:{}/owner/private.git/info/refs?service=git-upload-pack",
            server2.port
        ),
    });

    let creds_for_server1 = CloneHttpCredentials {
        scheme: "http".to_string(),
        host: format!("127.0.0.1:{}", server1.port),
        username: "octo".to_string(),
        token: token.to_string(),
    };
    let server1_url = format!("http://127.0.0.1:{}/owner/private.git", server1.port);

    // 1. Built argv MUST NOT contain the token!
    let dest1 = tmp.path().join("cloned-ok");
    let (cmd, auth_applied) = build_clone_command(
        &server1_url,
        dest1.to_str().expect("utf8"),
        None,
        Some(&creds_for_server1),
    );
    assert!(auth_applied);
    for arg in cmd.get_args() {
        let s = arg.to_string_lossy();
        assert!(!s.contains(token), "token leaked into argv: {s}");
    }

    // 2. Real authenticated clone against Server 1 succeeds and Server 1 sees the token!
    let never = AtomicBool::new(false);
    let mut progress_lines = Vec::new();
    let cloned = GitRepo::clone_with_auth_options(
        &CloneOptions {
            url: server1_url.clone(),
            destination: dest1.to_string_lossy().into_owned(),
            depth: None,
            account_id: Some("ghes:local:octo".to_string()),
        },
        Some(&creds_for_server1),
        &never,
        |ev| progress_lines.push(ev.message),
    )
    .expect("authenticated clone must succeed");

    assert!(cloned.root().join("README.md").is_file());
    assert!(
        server1
            .received_auth_headers()
            .iter()
            .any(|h| h.as_deref() == Some(expected_basic.as_str())),
        "Server 1 must receive authenticated Basic header"
    );

    // 3. `.git/config`, remote URL, and progress lines must NOT contain the token!
    let git_config = std::fs::read_to_string(cloned.root().join(".git").join("config"))
        .expect("read .git/config");
    assert!(
        !git_config.contains(token) && !git_config.contains("DC_GIT_CRED"),
        ".git/config must not contain token or helper: {git_config}"
    );
    let remote_url = run_git(cloned.root(), &["remote", "get-url", "origin"]);
    assert_eq!(remote_url, server1_url);
    assert!(!remote_url.contains(token));
    assert!(
        progress_lines.iter().all(|line| !line.contains(token)),
        "progress events leaked token: {progress_lines:?}"
    );

    // 4. Host-mismatch rule: Server 1 credentials against Server 2 (different port) -> Server 2
    //    MUST receive ZERO Authorization header!
    let server2_url = format!("http://127.0.0.1:{}/owner/private.git", server2.port);
    let dest2 = tmp.path().join("cloned-host-mismatch");
    let mismatch_err = GitRepo::clone_with_auth_options(
        &CloneOptions {
            url: server2_url,
            destination: dest2.to_string_lossy().into_owned(),
            depth: None,
            account_id: Some("ghes:local:octo".to_string()),
        },
        Some(&creds_for_server1),
        &never,
        |_| {},
    )
    .expect_err("host mismatch clone must fail 401");
    assert_eq!(
        mismatch_err.message_key.as_deref(),
        Some(CloneFailureKind::AuthenticationFailed.message_key())
    );
    assert_eq!(
        mismatch_err.params.get("authUsed").map(String::as_str),
        Some("false")
    );
    assert!(
        server2.received_auth_headers().iter().all(Option::is_none),
        "Server 2 must NEVER receive Server 1 credentials: {:?}",
        server2.received_auth_headers()
    );

    // 5. Redirect safety: credentials scoped to `redirector` port must NOT reach `server2` port!
    let creds_for_redirector = CloneHttpCredentials {
        scheme: "http".to_string(),
        host: format!("127.0.0.1:{}", redirector.port),
        username: "octo".to_string(),
        token: token.to_string(),
    };
    let redirect_url = format!("http://127.0.0.1:{}/owner/private.git", redirector.port);
    let dest_redir = tmp.path().join("cloned-redirect");
    let _ = GitRepo::clone_with_auth_options(
        &CloneOptions {
            url: redirect_url,
            destination: dest_redir.to_string_lossy().into_owned(),
            depth: None,
            account_id: Some("ghes:redir:octo".to_string()),
        },
        Some(&creds_for_redirector),
        &never,
        |_| {},
    );
    assert!(
        server2.received_auth_headers().iter().all(Option::is_none),
        "Redirect target Server 2 must NEVER receive token: {:?}",
        server2.received_auth_headers()
    );

    // 6. Wrong token for Server 1 -> AuthenticationFailed with authUsed=true and NO token in error!
    let wrong_token = "ghp_WrongSecretTokenShouldNotLeakInError99";
    let bad_creds = CloneHttpCredentials {
        scheme: "http".to_string(),
        host: format!("127.0.0.1:{}", server1.port),
        username: "octo".to_string(),
        token: wrong_token.to_string(),
    };
    let dest_bad = tmp.path().join("cloned-bad-token");
    let bad_err = GitRepo::clone_with_auth_options(
        &CloneOptions {
            url: server1_url.clone(),
            destination: dest_bad.to_string_lossy().into_owned(),
            depth: None,
            account_id: Some("ghes:local:octo".to_string()),
        },
        Some(&bad_creds),
        &never,
        |_| {},
    )
    .expect_err("wrong token must fail");
    assert_eq!(
        bad_err.message_key.as_deref(),
        Some(CloneFailureKind::AuthenticationFailed.message_key())
    );
    assert_eq!(
        bad_err.params.get("authUsed").map(String::as_str),
        Some("true")
    );
    assert_eq!(
        bad_err.params.get("host").map(String::as_str),
        Some(format!("127.0.0.1:{}", server1.port).as_str())
    );
    assert!(
        !bad_err.message.contains(wrong_token),
        "error text leaked wrong token: {}",
        bad_err.message
    );

    // 7. Unauthenticated clone against Server 1 -> AuthenticationFailed with authUsed=false
    let dest_noauth = tmp.path().join("cloned-noauth");
    let noauth_err = GitRepo::clone_with_auth_options(
        &CloneOptions {
            url: server1_url,
            destination: dest_noauth.to_string_lossy().into_owned(),
            depth: None,
            account_id: None,
        },
        None,
        &never,
        |_| {},
    )
    .expect_err("unauthenticated clone must fail");
    assert_eq!(
        noauth_err.message_key.as_deref(),
        Some(CloneFailureKind::AuthenticationFailed.message_key())
    );
    assert_eq!(
        noauth_err.params.get("authUsed").map(String::as_str),
        Some("false")
    );
}

#[test]
fn authenticated_clone_401_then_basic_auth_then_302_redirect_never_forwards_credentials_to_server2()
{
    let tmp = TempDir::new().expect("tmp");
    let token = "ghp_RedirectLeakRegressionToken123456789";
    let expected_basic = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("octo:{token}"))
    );

    // Server 2 is on a different loopback port and challenges 401 on any request.
    let server2 = LoopbackGitServer::start(ServerMode::Always401);
    // Server 1 challenges with 401 first (forcing Git to send Basic Auth), then responds 302 to Server 2.
    let server1 = LoopbackGitServer::start(ServerMode::AuthThenRedirect302 {
        expected_auth_header: expected_basic.clone(),
        target_url: format!(
            "http://127.0.0.1:{}/owner/private.git/info/refs?service=git-upload-pack",
            server2.port
        ),
    });

    let creds_for_server1 = CloneHttpCredentials {
        scheme: "http".to_string(),
        host: format!("127.0.0.1:{}", server1.port),
        username: "octo".to_string(),
        token: token.to_string(),
    };
    let server1_url = format!("http://127.0.0.1:{}/owner/private.git", server1.port);
    let dest = tmp.path().join("cloned-auth-redirect");
    let never = AtomicBool::new(false);

    let err = GitRepo::clone_with_auth_options(
        &CloneOptions {
            url: server1_url,
            destination: dest.to_string_lossy().into_owned(),
            depth: None,
            account_id: Some("ghes:auth-redir:octo".to_string()),
        },
        Some(&creds_for_server1),
        &never,
        |_| {},
    )
    .expect_err("redirected clone to 401 Server 2 must fail");
    assert!(
        !err.message.contains(token),
        "redirect failure must not leak token: {}",
        err.message
    );

    // Prove Server 1 genuinely received our Basic Auth header before issuing the 302 redirect!
    let s1_headers = server1.received_auth_headers();
    assert!(
        s1_headers
            .iter()
            .any(|h| h.as_deref() == Some(expected_basic.as_str())),
        "Server 1 must have received Basic Auth before redirecting: {s1_headers:?}"
    );

    // Prove Git followed the 302 to Server 2 AND sent ZERO Authorization header to Server 2!
    let s2_headers = server2.received_auth_headers();
    assert!(
        !s2_headers.is_empty(),
        "Server 2 must have received the redirected request"
    );
    assert!(
        s2_headers.iter().all(Option::is_none),
        "Server 2 MUST NEVER receive Server 1's Basic Auth header across 302 redirect: {s2_headers:?}"
    );
}
