use super::helpers::{
    build_sanitized_text_item, decode_base64_standard, encode_base64_standard, require_workspace,
    sniff_image_mime, strip_html_to_text, to_workspace_rel,
};
use super::{
    MAX_IMAGE_ATTACHMENT_BYTES, MAX_URL_FETCH_BYTES, MAX_URL_REDIRECT_HOPS, MentionHostSnapshot,
    ResolveMentionRequest, next_mention_id,
};
use crate::agent::AiIgnoreRules;
use crate::models::{ContextItem, ContextItemKind};
use dc_core::{DcError, DcErrorCode, DcResult, resolve_confined_path};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::Duration;

/// Validates a URL for `@url`: HTTPS-only, no userinfo, no loopback/private/link-local/CGNAT IPs.
pub async fn validate_safe_https_url(
    raw_url: &str,
) -> DcResult<(reqwest::Url, Vec<std::net::SocketAddr>)> {
    let parsed = reqwest::Url::parse(raw_url.trim()).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid URL for @url mention: {err}"),
        )
    })?;
    if parsed.scheme() != "https" {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "@url only permits https:// URLs (rejected scheme '{}://')",
                parsed.scheme()
            ),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "@url rejects URLs containing embedded credentials",
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@url requires a valid hostname"))?;
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".local")
        || host_lower.ends_with(".internal")
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("@url blocked local/internal host '{host}' (SSRF protection)"),
        ));
    }

    // If host is an IP literal, validate immediately.
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>()
        && !is_public_routable_ip(ip)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("@url blocked non-public IP address '{ip}' (SSRF protection)"),
        ));
    }

    let port = parsed.port_or_known_default().unwrap_or(443);
    let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("DNS resolution failed for '{host}': {err}"),
            )
        })?
        .collect();
    if resolved.is_empty() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("DNS returned no addresses for '{host}'"),
        ));
    }
    for addr in &resolved {
        if !is_public_routable_ip(addr.ip()) {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "@url blocked '{host}' because it resolved to non-public IP {} (SSRF protection)",
                    addr.ip()
                ),
            ));
        }
    }

    Ok((parsed, resolved))
}

/// Returns `true` ONLY for globally routable unicast IPv4/IPv6 addresses.
pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            is_public_ipv6(v6)
        }
    }
}

fn is_public_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    let is_cgnat = a == 100 && (64..=127).contains(&b);
    let is_benchmark = a == 198 && (b == 18 || b == 19);
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        || is_cgnat
        || is_benchmark
        || a >= 240)
}

fn is_public_ipv6(v6: Ipv6Addr) -> bool {
    let segs = v6.segments();
    let is_ula = (segs[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
    let is_site_local = (segs[0] & 0xffc0) == 0xfec0;
    let is_nat64 = segs[0] == 0x0064 && segs[1] == 0xff9b;
    let is_ipv4_compat = segs[0..6] == [0, 0, 0, 0, 0, 0];
    let is_documentation = segs[0] == 0x2001 && segs[1] == 0x0db8;
    let is_discard = segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0;
    !(v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || is_ula
        || is_link_local
        || is_site_local
        || is_nat64
        || is_ipv4_compat
        || is_documentation
        || is_discard)
}

pub(super) async fn resolve_url_mention(
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let initial_url = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@url requires an https:// URL"))?;

    let mut current_url = initial_url.to_string();
    let mut final_response = None;
    let mut final_parsed_url = None;

    for hop in 0..=MAX_URL_REDIRECT_HOPS {
        let (parsed, resolved_addrs) = validate_safe_https_url(&current_url).await?;
        let host = parsed.host_str().unwrap_or("").to_string();

        // Pin DNS resolution to the exact validated public IPs to prevent DNS rebinding!
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .resolve_to_addrs(&host, &resolved_addrs)
            .user_agent("DevCommander-ContextEngine/1.0")
            .build()
            .map_err(|err| {
                DcError::new(DcErrorCode::IoError, format!("HTTP client error: {err}"))
            })?;

        let resp = client.get(parsed.clone()).send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to fetch @url '{current_url}': {err}"),
            )
        })?;

        if resp.status().is_redirection() {
            if hop == MAX_URL_REDIRECT_HOPS {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("@url exceeded maximum redirect limit ({MAX_URL_REDIRECT_HOPS})"),
                ));
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::IoError,
                        "@url redirect missing Location header",
                    )
                })?;
            let next = parsed.join(loc).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid redirect URL: {err}"),
                )
            })?;
            current_url = next.to_string();
            continue;
        }

        if !resp.status().is_success() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("@url '{current_url}' returned HTTP {}", resp.status()),
            ));
        }

        final_parsed_url = Some(parsed);
        final_response = Some(resp);
        break;
    }

    let mut resp = final_response
        .ok_or_else(|| DcError::new(DcErrorCode::IoError, "No response received for @url"))?;
    let final_url = final_parsed_url
        .map(|u| u.to_string())
        .unwrap_or(current_url);

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/plain")
        .to_ascii_lowercase();

    // Stream response chunk-by-chunk up to MAX_URL_FETCH_BYTES before decoding.
    let mut downloaded: Vec<u8> = Vec::new();
    let mut download_capped = false;
    while let Some(chunk) = resp.chunk().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Error reading @url body: {err}"),
        )
    })? {
        let remaining = MAX_URL_FETCH_BYTES.saturating_sub(downloaded.len());
        if chunk.len() > remaining {
            downloaded.extend_from_slice(&chunk[..remaining]);
            download_capped = true;
            break;
        }
        downloaded.extend_from_slice(&chunk);
    }

    let raw_text = String::from_utf8_lossy(&downloaded).into_owned();
    let extracted = if content_type.contains("text/html") {
        strip_html_to_text(&raw_text)
    } else {
        raw_text
    };
    let mut payload = format!("URL: {final_url}\nContent-Type: {content_type}\n\n{extracted}");
    if download_capped {
        payload.push_str(&format!(
            "\n... [download stream capped at {} KiB]",
            MAX_URL_FETCH_BYTES / 1024
        ));
    }

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@url:{final_url}"));
    let mut item = build_sanitized_text_item(
        next_mention_id("url"),
        ContextItemKind::Url,
        label,
        Some(final_url),
        &payload,
        max_bytes,
    );
    if download_capped && !item.truncated {
        item.truncated = true;
        item.truncation_notice = Some(format!(
            "Response stream capped at {} KiB",
            MAX_URL_FETCH_BYTES / 1024
        ));
    }
    Ok(item)
}

pub(super) fn resolve_image_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
) -> DcResult<ContextItem> {
    let (raw_bytes, mime, display_path, label) = if let Some(inline) = req
        .inline_payload
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (detected_mime, b64_part) = if let Some(rest) = inline.strip_prefix("data:") {
            let Some((meta, data)) = rest.split_once(";base64,") else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "@image data URL must be base64-encoded",
                ));
            };
            (meta.trim().to_ascii_lowercase(), data.trim())
        } else {
            let m = req
                .mime_type
                .as_deref()
                .unwrap_or("image/png")
                .trim()
                .to_ascii_lowercase();
            (m, inline)
        };
        let bytes = decode_base64_standard(b64_part).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Invalid base64 payload for @image",
            )
        })?;
        if bytes.len() > MAX_IMAGE_ATTACHMENT_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "@image exceeds {} MiB size cap",
                    MAX_IMAGE_ATTACHMENT_BYTES / (1024 * 1024)
                ),
            ));
        }
        let sniffed = sniff_image_mime(&bytes).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported or invalid image format (claimed '{detected_mime}'; allowed: PNG, JPEG, WEBP, GIF)"),
            )
        })?;
        let lbl = req
            .label
            .clone()
            .unwrap_or_else(|| "@image:pasted".to_string());
        (bytes, sniffed, req.target.clone(), lbl)
    } else {
        let ws = require_workspace(workspace_root)?;
        let raw_target = req
            .target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "@image requires a workspace image path or pasted base64 image",
                )
            })?;
        let confined = resolve_confined_path(ws, Path::new(raw_target))?;
        let rel = to_workspace_rel(Some(ws), &confined.to_string_lossy());
        if ignore.is_ignored(&rel) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                format!("Image '{rel}' is excluded by .dcaiignore/.aiignore"),
                &confined,
            ));
        }
        let meta = fs::metadata(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        if meta.len() as usize > MAX_IMAGE_ATTACHMENT_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "Image '{rel}' exceeds {} MiB size cap",
                    MAX_IMAGE_ATTACHMENT_BYTES / (1024 * 1024)
                ),
                &confined,
            ));
        }
        let bytes = fs::read(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        let sniffed = sniff_image_mime(&bytes).ok_or_else(|| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("File '{rel}' is not a valid PNG, JPEG, WEBP, or GIF image"),
                &confined,
            )
        })?;
        let fname = rel.rsplit('/').next().unwrap_or(&rel);
        let lbl = req
            .label
            .clone()
            .unwrap_or_else(|| format!("@image:{fname}"));
        (bytes, sniffed, Some(rel), lbl)
    };

    let b64 = encode_base64_standard(&raw_bytes);
    let desc = format!(
        "[Attached image: {} ({}, {} bytes)]",
        display_path.as_deref().unwrap_or("clipboard"),
        mime,
        raw_bytes.len()
    );
    // Vision models typically charge ~256-1600 tokens per image; estimate proportionally.
    let vision_tokens = ((raw_bytes.len() / 1024).clamp(1, 2048) * 2).clamp(256, 1600);

    Ok(ContextItem {
        id: next_mention_id("image"),
        kind: ContextItemKind::Image,
        label,
        path: display_path,
        content: desc,
        byte_len: raw_bytes.len(),
        token_estimate: vision_tokens,
        truncated: false,
        original_bytes: None,
        truncation_notice: None,
        redacted_secrets: 0,
        mime_type: Some(mime.to_string()),
        image_base64: Some(b64),
        included: true,
    })
}

pub(super) fn resolve_mcp_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let (server_id, uri, text) = host.mcp_resource_content.as_ref().ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            "MCP resource content was not resolved; ensure the target MCP server is running",
        )
    })?;
    if let Some(ws) = workspace_root
        && uri.starts_with("file://")
        && let Ok(parsed) = reqwest::Url::parse(uri)
        && let Ok(file_path) = parsed.to_file_path()
    {
        let ws_canon = dc_core::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());
        let file_canon = dc_core::canonicalize(&file_path).unwrap_or(file_path);
        if let Ok(rel) = file_canon.strip_prefix(&ws_canon) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ignore.is_ignored(&rel_str) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("MCP resource '{uri}' points to ignored path '{rel_str}'"),
                ));
            }
        }
    }
    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@mcp:{server_id}:{uri}"));
    let payload = format!("MCP Resource: {server_id} / {uri}\n\n{text}");
    Ok(build_sanitized_text_item(
        next_mention_id("mcp"),
        ContextItemKind::McpResource,
        label,
        Some(uri.clone()),
        &payload,
        max_bytes,
    ))
}
