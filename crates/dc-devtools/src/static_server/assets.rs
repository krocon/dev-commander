use std::path::{Component, Path, PathBuf};

/// HTML comment & real EventSource live-reload hook injected when `inject_live_reload` is enabled.
pub const LIVE_RELOAD_COMMENT: &str = "<!-- dc-live-reload: active -->";

const LIVE_RELOAD_SNIPPET: &str = r#"
<!-- dc-live-reload: active -->
<script data-dc-live-reload="true">
(() => {
  if (typeof window === 'undefined' || typeof EventSource === 'undefined') return;
  const es = new EventSource('/___dc_live_reload');
  es.addEventListener('reload', (ev) => {
    try {
      const payload = JSON.parse(ev.data || '{}');
      if (payload.kind === 'css') {
        const links = document.querySelectorAll('link[rel="stylesheet"]');
        let swapped = false;
        links.forEach((link) => {
          const href = link.getAttribute('href');
          if (!href) return;
          const url = new URL(href, window.location.href);
          url.searchParams.set('__dc_hmr', String(Date.now()));
          link.setAttribute('href', url.toString());
          swapped = true;
        });
        if (swapped) return;
      }
    } catch (_) {}
    window.location.reload();
  });
})();
</script>
"#;

/// Resolves the HTTP `Content-Type` header for a static asset path.
#[must_use]
pub fn resolve_mime_type(path: &Path) -> &'static str {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return "application/octet-stream";
    };
    match ext.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "application/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" | "map" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        "xml" => "application/xml; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

/// Injects the real SSE live-reload script into an HTML byte buffer.
#[must_use]
pub fn inject_live_reload_html(raw: &[u8]) -> Vec<u8> {
    let Ok(html) = std::str::from_utf8(raw) else {
        return raw.to_vec();
    };
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + LIVE_RELOAD_SNIPPET.len());
        out.push_str(&html[..pos]);
        out.push_str(LIVE_RELOAD_SNIPPET);
        out.push_str(&html[pos..]);
        out.into_bytes()
    } else {
        let mut out = String::with_capacity(html.len() + LIVE_RELOAD_SNIPPET.len());
        out.push_str(html);
        out.push_str(LIVE_RELOAD_SNIPPET);
        out.into_bytes()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PathResolution {
    File(PathBuf),
    Redirect(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PathResolutionError {
    BadRequest,
    Forbidden,
    NotFound,
}

/// Safely resolves an HTTP request target against `canonical_root`, rejecting any traversal
/// and emitting `Redirect("/subdir/")` when a directory lacks a trailing slash.
pub(super) fn resolve_safe_path(
    canonical_root: &Path,
    request_target: &str,
    index_file: &str,
) -> Result<PathResolution, PathResolutionError> {
    let (raw_path, query_suffix) = match request_target.find('?') {
        Some(idx) => {
            let clean_q = request_target[idx..]
                .split('#')
                .next()
                .unwrap_or(&request_target[idx..]);
            (&request_target[..idx], clean_q)
        }
        None => (
            request_target.split('#').next().unwrap_or(request_target),
            "",
        ),
    };

    if !raw_path.starts_with('/') {
        return Err(PathResolutionError::BadRequest);
    }
    if raw_path.contains('\\') || raw_path.contains('\0') {
        return Err(PathResolutionError::Forbidden);
    }

    let decoded = percent_decode(raw_path).ok_or(PathResolutionError::BadRequest)?;
    if decoded.contains('\\') || decoded.contains('\0') {
        return Err(PathResolutionError::Forbidden);
    }

    let mut candidate = canonical_root.to_path_buf();
    for segment in decoded.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(PathResolutionError::Forbidden);
        }
        let seg_path = Path::new(segment);
        let mut comps = seg_path.components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(os_seg)), None) => candidate.push(os_seg),
            _ => return Err(PathResolutionError::Forbidden),
        }
    }

    if candidate.is_dir() {
        // Canonical directory redirect (`/subdir` -> `/subdir/`) so relative `./app.js` assets work!
        if raw_path != "/" && !raw_path.ends_with('/') {
            let canonical_dir =
                dc_core::canonicalize(&candidate).map_err(|_| PathResolutionError::Forbidden)?;
            if !canonical_dir.starts_with(canonical_root) {
                return Err(PathResolutionError::Forbidden);
            }
            return Ok(PathResolution::Redirect(format!(
                "{raw_path}/{query_suffix}"
            )));
        }
        candidate.push(index_file);
    }

    let canonical_target = match dc_core::canonicalize(&candidate) {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(PathResolutionError::NotFound);
        }
        Err(_) => return Err(PathResolutionError::Forbidden),
    };

    if !canonical_target.starts_with(canonical_root) {
        return Err(PathResolutionError::Forbidden);
    }
    if !canonical_target.is_file() {
        return Err(PathResolutionError::NotFound);
    }

    Ok(PathResolution::File(canonical_target))
}

/// Parses a single HTTP `Range: bytes=start-end` header against `total_len`.
/// Returns `Ok(Some((start, end_inclusive)))`, `Ok(None)` if no Range header, or `Err(())` if unsatisfiable.
pub(super) fn parse_byte_range(
    range_header: Option<&str>,
    total_len: u64,
) -> Result<Option<(u64, u64)>, ()> {
    let Some(raw) = range_header else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    let Some(spec) = trimmed.strip_prefix("bytes=") else {
        return Ok(None);
    };
    // Only handle single byte-range (ignore multi-range or treat first cleanly).
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((start_s, end_s)) = first.split_once('-') else {
        return Err(());
    };
    if total_len == 0 {
        return Err(());
    }
    if start_s.is_empty() {
        // Suffix range: `bytes=-N`
        let suffix_len: u64 = end_s.trim().parse().map_err(|_| ())?;
        if suffix_len == 0 {
            return Err(());
        }
        let start = total_len.saturating_sub(suffix_len);
        return Ok(Some((start, total_len - 1)));
    }
    let start: u64 = start_s.trim().parse().map_err(|_| ())?;
    if start >= total_len {
        return Err(());
    }
    let end = if end_s.trim().is_empty() {
        total_len - 1
    } else {
        let parsed_end: u64 = end_s.trim().parse().map_err(|_| ())?;
        if parsed_end < start {
            return Err(());
        }
        parsed_end.min(total_len - 1)
    };
    Ok(Some((start, end)))
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            let decoded = (hi << 4) | lo;
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
