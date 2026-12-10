//! SSRF-hardened network fetch and SHA-256 verified binary download for WASM extensions
//! and static registries (`crates/dc-ext`).
//!
//! Security guarantees:
//! - Explicit allowlist matching against declared hosts (`allowed_network_hosts`).
//! - HTTPS-only in production (explicit test-only opt-in for loopback integration servers).
//! - DNS resolution BEFORE connection, rejecting all private, loopback, link-local, CGNAT,
//!   multicast, unspecified, cloud-metadata, and IPv4-mapped IPv6 private addresses.
//! - DNS pinning (`reqwest::ClientBuilder::resolve_to_addrs`) preventing DNS rebinding races.
//! - `redirect::Policy::none()` with manual redirect resolution (max 5 hops), re-validating
//!   scheme, host allowlist, AND resolved IP addresses on EVERY hop.
//! - Streamed response byte caps and strict connect/request timeouts.

use crate::archive_extract::materialize_verified_binary;
use crate::marketplace::{compute_sha256_hex, verify_package_sha256};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::StreamExt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Maximum response body size for extension `http-fetch` calls (2 MiB).
pub const MAX_EXT_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum response size for SHA-256 verified server/adapter binary downloads (128 MiB).
pub const MAX_EXT_BINARY_DOWNLOAD_BYTES: usize = 128 * 1024 * 1024;
/// Maximum HTTP redirect hops followed with full SSRF + allowlist re-validation.
pub const MAX_HTTP_REDIRECT_HOPS: usize = 5;

/// Policy governing outbound HTTP requests from an extension or registry client.
#[derive(Debug, Clone)]
pub struct ExtensionNetworkPolicy {
    /// Explicit hostnames permitted (case-insensitive exact match). Empty = deny all.
    pub allowed_hosts: Vec<String>,
    /// Maximum response body bytes permitted.
    pub max_body_bytes: usize,
    /// Connect timeout.
    pub connect_timeout: Duration,
    /// Total request timeout.
    pub request_timeout: Duration,
    /// Strictly `false` in production; may only be enabled in local integration tests.
    pub allow_loopback_for_tests: bool,
}

impl ExtensionNetworkPolicy {
    pub fn for_hosts(allowed_hosts: Vec<String>) -> Self {
        Self {
            allowed_hosts,
            max_body_bytes: MAX_EXT_HTTP_BODY_BYTES,
            connect_timeout: Duration::from_secs(6),
            request_timeout: Duration::from_secs(15),
            allow_loopback_for_tests: false,
        }
    }

    #[doc(hidden)]
    pub fn with_loopback_for_tests(mut self, allow: bool) -> Self {
        self.allow_loopback_for_tests = allow;
        self
    }

    pub fn with_max_body_bytes(mut self, max_bytes: usize) -> Self {
        self.max_body_bytes = max_bytes;
        self
    }

    pub fn with_timeouts(mut self, connect_timeout: Duration, request_timeout: Duration) -> Self {
        self.connect_timeout = connect_timeout;
        self.request_timeout = request_timeout;
        self
    }
}

/// Request payload for `http_fetch_guarded`.
#[derive(Debug, Clone)]
pub struct GuardedHttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// Response payload returned by `http_fetch_guarded`.
#[derive(Debug, Clone)]
pub struct GuardedHttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body_bytes: Vec<u8>,
    pub final_url: String,
}

/// Validates a host entry in a manifest (`allowedNetworkHosts`). Rejects wildcards, schemes,
/// paths, ports, spaces, and embedded credentials.
pub fn is_valid_declared_network_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty()
        || trimmed != host
        || trimmed.len() > 253
        || trimmed.contains('*')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('@')
        || trimmed.contains(':')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.chars().any(char::is_whitespace)
    {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        && !trimmed.starts_with('.')
        && !trimmed.ends_with('.')
        && !trimmed.starts_with('-')
        && !trimmed.ends_with('-')
}

/// Returns `true` if `ip` is private, loopback, link-local, CGNAT, cloud metadata, multicast,
/// unspecified, documentation, or an IPv4-mapped IPv6 address wrapping a non-public IPv4 address.
pub fn is_blocked_ssrf_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let oct = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        // Shared / CGNAT 100.64.0.0/10
        || (oct[0] == 100 && (oct[1] & 0b1100_0000) == 64)
        // Current network 0.0.0.0/8
        || oct[0] == 0
        // Benchmarking 198.18.0.0/15
        || (oct[0] == 198 && (oct[1] == 18 || oct[1] == 19))
        // Reserved 240.0.0.0/4
        || oct[0] >= 240
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(mapped_v4) = v6.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped_v4);
    }
    let segs = v6.segments();
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        // Unique Local Addresses fc00::/7
        || (segs[0] & 0xfe00) == 0xfc00
        // Link-local unicast fe80::/10
        || (segs[0] & 0xffc0) == 0xfe80
        // Documentation 2001:db8::/32
        || (segs[0] == 0x2001 && segs[1] == 0x0db8)
}

fn host_matches_allowlist(host: &str, allowed_hosts: &[String]) -> bool {
    let normalized = strip_ipv6_brackets(host);
    allowed_hosts.iter().any(|allowed| {
        let clean = strip_ipv6_brackets(allowed.trim());
        !clean.is_empty() && clean.eq_ignore_ascii_case(normalized)
    })
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
}

/// Validates URL scheme, embedded credentials, host allowlist, and async DNS-resolved IP safety,
/// returning `(parsed_url, host, pinned_socket_addrs)`.
pub async fn validate_and_pin_url(
    raw_url: &str,
    policy: &ExtensionNetworkPolicy,
) -> DcResult<(reqwest::Url, String, Vec<SocketAddr>)> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Invalid or empty URL",
        ));
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Malformed URL '{trimmed}': {err}"),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Embedded URL credentials are forbidden",
        ));
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| DcError::new(DcErrorCode::PermissionDenied, "URL must contain a host"))?
        .to_string();

    let scheme = parsed.scheme();
    let scheme_ok = match scheme {
        "https" => true,
        "http" if policy.allow_loopback_for_tests => {
            let bare = strip_ipv6_brackets(&host);
            bare.eq_ignore_ascii_case("localhost")
                || bare
                    .parse::<IpAddr>()
                    .map(|ip| ip.is_loopback())
                    .unwrap_or(false)
        }
        _ => false,
    };
    if !scheme_ok {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("URL scheme '{scheme}' is not permitted for '{host}' (https:// required)"),
        ));
    }

    if !host_matches_allowlist(&host, &policy.allowed_hosts) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Network host '{host}' is not in declared allowedNetworkHosts"),
        ));
    }

    let port = parsed.port_or_known_default().unwrap_or(443);
    let bare_host = strip_ipv6_brackets(&host);

    let resolved: Vec<SocketAddr> = if let Ok(ip) = bare_host.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        tokio::net::lookup_host((bare_host, port))
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("DNS resolution failed for '{host}': {err}"),
                )
            })?
            .collect()
    };

    if resolved.is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("DNS returned no addresses for '{host}'"),
        ));
    }

    let mut safe_addrs = Vec::with_capacity(resolved.len());
    for addr in resolved {
        let ip = addr.ip();
        let allowed_loopback = policy.allow_loopback_for_tests && ip.is_loopback();
        if !allowed_loopback && is_blocked_ssrf_ip(ip) {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "SSRF protection blocked private/internal IP {ip} resolved for host '{host}'"
                ),
            ));
        }
        safe_addrs.push(addr);
    }

    Ok((parsed, host, safe_addrs))
}

/// Executes an SSRF-hardened HTTP request with DNS pinning and manual allowlist-checked redirects.
pub async fn http_fetch_guarded(
    req: &GuardedHttpRequest,
    policy: &ExtensionNetworkPolicy,
) -> DcResult<GuardedHttpResponse> {
    let method = reqwest::Method::from_bytes(req.method.trim().to_ascii_uppercase().as_bytes())
        .map_err(|_| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported HTTP method '{}'", req.method),
            )
        })?;
    if !matches!(
        method,
        reqwest::Method::GET
            | reqwest::Method::HEAD
            | reqwest::Method::POST
            | reqwest::Method::PUT
            | reqwest::Method::PATCH
            | reqwest::Method::DELETE
    ) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "HTTP method '{}' is not allowed in extension sandbox",
                method
            ),
        ));
    }

    let mut current_url = req.url.clone();
    let mut current_method = method;
    let mut current_body = req.body.clone();
    let mut origin_host: Option<String> = None;

    for hop in 0..=MAX_HTTP_REDIRECT_HOPS {
        let (parsed, host, pinned_addrs) = validate_and_pin_url(&current_url, policy).await?;
        let normalized_host = strip_ipv6_brackets(&host).to_ascii_lowercase();
        let is_cross_host = match &origin_host {
            None => {
                origin_host = Some(normalized_host);
                false
            }
            Some(orig) => orig != &normalized_host,
        };

        let client = reqwest::Client::builder()
            .user_agent("DevCommander-ExtensionHost/1.0")
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(policy.connect_timeout)
            .timeout(policy.request_timeout)
            .resolve_to_addrs(strip_ipv6_brackets(&host), &pinned_addrs)
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to build guarded HTTP client: {err}"),
                )
            })?;

        let mut builder = client.request(current_method.clone(), parsed.clone());
        for (k, v) in &req.headers {
            if k.eq_ignore_ascii_case("host") {
                continue;
            }
            if is_cross_host
                && (k.eq_ignore_ascii_case("authorization")
                    || k.eq_ignore_ascii_case("cookie")
                    || k.eq_ignore_ascii_case("proxy-authorization"))
            {
                continue;
            }
            builder = builder.header(k.as_str(), v.as_str());
        }
        if let Some(ref body) = current_body {
            builder = builder.body(body.clone());
        }

        let resp = builder.send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Extension HTTP request to '{host}' failed: {err}"),
            )
        })?;

        let status = resp.status();
        if status.is_redirection() {
            if hop == MAX_HTTP_REDIRECT_HOPS {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Exceeded maximum HTTP redirect limit ({MAX_HTTP_REDIRECT_HOPS})"),
                ));
            }
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::IoError,
                        format!("HTTP redirect ({status}) missing Location header"),
                    )
                })?;
            let next = parsed.join(location).map_err(|err| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Invalid redirect target '{location}': {err}"),
                )
            })?;
            // Strip body on 301/302/303 redirects per RFC 9110.
            if matches!(status.as_u16(), 301..=303) {
                current_method = reqwest::Method::GET;
                current_body = None;
            }
            current_url = next.to_string();
            continue;
        }

        if let Some(content_len) = resp.content_length()
            && content_len > policy.max_body_bytes as u64
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "HTTP response size ({content_len} bytes) exceeds cap ({} bytes)",
                    policy.max_body_bytes
                ),
            ));
        }

        let headers: Vec<(String, String)> = resp
            .headers()
            .iter()
            .take(64)
            .filter_map(|(k, v)| {
                v.to_str()
                    .ok()
                    .map(|val| (k.as_str().to_string(), val.to_string()))
            })
            .collect();

        let mut body_bytes = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Error streaming HTTP response body: {err}"),
                )
            })?;
            if body_bytes.len().saturating_add(chunk.len()) > policy.max_body_bytes {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "Streamed HTTP response exceeded cap ({} bytes)",
                        policy.max_body_bytes
                    ),
                ));
            }
            body_bytes.extend_from_slice(&chunk);
        }

        return Ok(GuardedHttpResponse {
            status: status.as_u16(),
            headers,
            body_bytes,
            final_url: parsed.to_string(),
        });
    }

    Err(DcError::new(
        DcErrorCode::PermissionDenied,
        "HTTP redirect loop aborted",
    ))
}

/// Downloads a language-server or debug-adapter binary using SSRF-hardened HTTP, verifies its
/// mandatory 64-char hex SHA-256 checksum, and safely materializes it into `dest_dir` (unpacking
/// `.zip` or `.tar.gz`/`.tgz` archives with zip-slip/symlink protection, or writing raw binaries
/// atomically) with `0o755` permissions on Unix.
pub async fn download_verified_extension_binary(
    url: &str,
    expected_sha256: &str,
    dest_dir: &Path,
    binary_name: &str,
    policy: &ExtensionNetworkPolicy,
) -> DcResult<(PathBuf, String, usize)> {
    let clean_name = binary_name.trim();
    if clean_name.is_empty()
        || clean_name == "."
        || clean_name == ".."
        || clean_name.contains('\0')
        || clean_name.contains('/')
        || clean_name.contains('\\')
        || clean_name.contains("..")
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid target binary filename '{binary_name}'"),
        ));
    }

    let mut download_policy = policy.clone();
    download_policy.max_body_bytes = download_policy
        .max_body_bytes
        .min(MAX_EXT_BINARY_DOWNLOAD_BYTES);

    let req = GuardedHttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: Vec::new(),
        body: None,
    };
    let resp = http_fetch_guarded(&req, &download_policy).await?;
    if !(200..300).contains(&resp.status) {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("Binary download returned HTTP {} from {}", resp.status, url),
        ));
    }

    let body_bytes = resp.body_bytes;
    let body_len = body_bytes.len();
    verify_package_sha256(&body_bytes, expected_sha256)?;
    let actual_sha = compute_sha256_hex(&body_bytes);

    let final_url = resp.final_url;
    let dest_owned = dest_dir.to_path_buf();
    let name_owned = clean_name.to_string();
    let target = tokio::task::spawn_blocking(move || {
        materialize_verified_binary(&final_url, &body_bytes, &dest_owned, &name_owned)
    })
    .await
    .map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Binary extraction worker task failed: {err}"),
        )
    })??;

    Ok((target, actual_sha, body_len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn blocks_private_loopback_metadata_and_mapped_ipv6_addresses() {
        for addr in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.5",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
        ] {
            let ip: IpAddr = addr.parse().expect("valid ip");
            assert!(is_blocked_ssrf_ip(ip), "{addr} must be blocked");
        }
        let public_v4: IpAddr = "93.184.216.34".parse().expect("v4");
        assert!(!is_blocked_ssrf_ip(public_v4));
    }

    #[tokio::test]
    async fn rejects_private_ips_and_unlisted_hosts_in_default_policy() {
        let policy = ExtensionNetworkPolicy::for_hosts(vec![
            "127.0.0.1".to_string(),
            "169.254.169.254".to_string(),
            "api.github.com".to_string(),
        ]);

        let loopback = validate_and_pin_url("https://127.0.0.1/secret", &policy)
            .await
            .expect_err("loopback must be blocked by default SSRF guard");
        assert_eq!(loopback.code, DcErrorCode::PermissionDenied);

        let meta = validate_and_pin_url("https://169.254.169.254/latest/meta-data", &policy)
            .await
            .expect_err("metadata IP must be blocked");
        assert_eq!(meta.code, DcErrorCode::PermissionDenied);

        let unlisted = validate_and_pin_url("https://evil.example/exfil", &policy)
            .await
            .expect_err("unlisted host must be denied");
        assert_eq!(unlisted.code, DcErrorCode::PermissionDenied);
    }

    #[tokio::test]
    async fn performs_real_http_fetch_and_blocks_redirect_escape() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let resp = if req_str.contains("GET /ok ") {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 11\r\n\r\nhello-world"
                } else {
                    "HTTP/1.1 302 Found\r\nLocation: https://evil.example/steal\r\nContent-Length: 0\r\n\r\n"
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let policy = ExtensionNetworkPolicy::for_hosts(vec!["127.0.0.1".to_string()])
            .with_loopback_for_tests(true);

        let ok = http_fetch_guarded(
            &GuardedHttpRequest {
                method: "GET".to_string(),
                url: format!("http://127.0.0.1:{port}/ok"),
                headers: Vec::new(),
                body: None,
            },
            &policy,
        )
        .await
        .expect("allowed fetch succeeds");
        assert_eq!(ok.status, 200);
        assert_eq!(String::from_utf8_lossy(&ok.body_bytes), "hello-world");

        let redirect_err = http_fetch_guarded(
            &GuardedHttpRequest {
                method: "GET".to_string(),
                url: format!("http://127.0.0.1:{port}/redirect"),
                headers: Vec::new(),
                body: None,
            },
            &policy,
        )
        .await
        .expect_err("redirect to disallowed host must be denied");
        assert_eq!(redirect_err.code, DcErrorCode::PermissionDenied);

        let _ = server.await;
    }

    #[tokio::test]
    async fn binary_download_supports_over_2mb_allowed_redirect_and_safe_zip_extraction() {
        use std::io::Write;
        let tmp = tempfile::TempDir::new().expect("tempdir");

        // 1. Build a >2 MiB ZIP archive containing a nested executable `bin/my-lsp`.
        let mut zip_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut zip_buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zw.start_file("pkg-v1/bin/my-lsp", opts).expect("entry");
            let mut bin_payload = b"#!/bin/sh\necho ok\n".to_vec();
            bin_payload.resize(2_300_000, b'A');
            zw.write_all(&bin_payload).expect("write");
            zw.finish().expect("finish");
        }
        let zip_bytes = zip_buf.into_inner();
        assert!(zip_bytes.len() > MAX_EXT_HTTP_BODY_BYTES);
        let zip_sha = compute_sha256_hex(&zip_bytes);

        // 2. Build a malicious zip-slip archive targeting `../escaped-bin`.
        let mut bad_zip_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut bad_zip_buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escaped-bin", opts).expect("bad entry");
            zw.write_all(b"evil").expect("write evil");
            zw.finish().expect("finish");
        }
        let bad_zip_bytes = bad_zip_buf.into_inner();
        let bad_zip_sha = compute_sha256_hex(&bad_zip_bytes);

        // 3. Spin up two local servers to test cross-host redirect header stripping & allowed redirect.
        let origin_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind origin");
        let origin_port = origin_listener.local_addr().expect("addr").port();
        let cdn_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind cdn");
        let cdn_port = cdn_listener.local_addr().expect("addr").port();

        let zip_for_cdn = zip_bytes.clone();
        let bad_for_cdn = bad_zip_bytes.clone();
        let seen_auth_on_cross_host =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen_auth_clone = std::sync::Arc::clone(&seen_auth_on_cross_host);

        let origin_srv = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = origin_listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let resp = if req_str.contains("GET /download.zip ") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://localhost:{cdn_port}/asset.zip\r\nContent-Length: 0\r\n\r\n"
                    )
                } else {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://localhost:{cdn_port}/headers\r\nContent-Length: 0\r\n\r\n"
                    )
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let cdn_srv = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut sock, _)) = cdn_listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                if req_str.contains("GET /asset.zip ") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                        zip_for_cdn.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&zip_for_cdn).await;
                } else if req_str.contains("GET /bad.zip ") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                        bad_for_cdn.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&bad_for_cdn).await;
                } else {
                    let lower = req_str.to_ascii_lowercase();
                    if lower.contains("authorization:")
                        || lower.contains("cookie:")
                        || lower.contains("proxy-authorization:")
                    {
                        seen_auth_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                }
            }
        });

        let policy = ExtensionNetworkPolicy::for_hosts(vec![
            "127.0.0.1".to_string(),
            "localhost".to_string(),
        ])
        .with_loopback_for_tests(true)
        .with_max_body_bytes(MAX_EXT_BINARY_DOWNLOAD_BYTES);

        // Allowed cross-host redirect + >2 MiB ZIP download + safe extraction + chmod 0755.
        let (extracted_bin, actual_sha, downloaded_len) = download_verified_extension_binary(
            &format!("http://127.0.0.1:{origin_port}/download.zip"),
            &zip_sha,
            &tmp.path().join("ok-bin"),
            "my-lsp",
            &policy,
        )
        .await
        .expect("verified >2MiB zip download and extraction must succeed");
        assert_eq!(actual_sha, zip_sha);
        assert_eq!(downloaded_len, zip_bytes.len());
        assert!(extracted_bin.is_file());
        assert_eq!(
            extracted_bin.file_name().and_then(|n| n.to_str()),
            Some("my-lsp")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&extracted_bin)
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111, "extracted binary must be executable");
        }

        // Cross-host redirect must strip Authorization, Cookie, and Proxy-Authorization.
        let hdr_resp = http_fetch_guarded(
            &GuardedHttpRequest {
                method: "GET".to_string(),
                url: format!("http://127.0.0.1:{origin_port}/check-headers"),
                headers: vec![
                    (
                        "Authorization".to_string(),
                        "Bearer secret-token".to_string(),
                    ),
                    ("Cookie".to_string(), "session=xyz".to_string()),
                    (
                        "Proxy-Authorization".to_string(),
                        "Basic proxy-secret".to_string(),
                    ),
                ],
                body: None,
            },
            &policy,
        )
        .await
        .expect("cross-host redirect to allowed host succeeds");
        assert_eq!(hdr_resp.status, 200);
        assert!(
            !seen_auth_on_cross_host.load(std::sync::atomic::Ordering::SeqCst),
            "sensitive auth/cookie headers MUST be stripped on cross-host redirect"
        );

        // Zip-slip archive MUST fail with PermissionDenied!
        let slip_err = download_verified_extension_binary(
            &format!("http://localhost:{cdn_port}/bad.zip"),
            &bad_zip_sha,
            &tmp.path().join("slip-bin"),
            "escaped-bin",
            &policy,
        )
        .await
        .expect_err("zip-slip archive must be rejected");
        assert_eq!(slip_err.code, DcErrorCode::PermissionDenied);

        // Reject invalid binary_name "." and null bytes (MITTEL-4).
        for bad_name in [".", "..", "bin\0evil", "a/b"] {
            let err = download_verified_extension_binary(
                &format!("http://localhost:{cdn_port}/asset.zip"),
                &zip_sha,
                &tmp.path().join("bad-name"),
                bad_name,
                &policy,
            )
            .await
            .expect_err("unsafe binary_name must be rejected");
            assert_eq!(err.code, DcErrorCode::InvalidInput);
        }

        let _ = origin_srv.await;
        let _ = cdn_srv.await;
    }
}
