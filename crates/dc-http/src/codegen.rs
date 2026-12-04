use crate::models::{CodeSnippetLanguage, HttpHeader, HttpMethod, HttpRequestBlock};
use crate::parser::{build_effective_url, extract_query_params, format_request_as_http};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::fmt::Write as _;

/// Parses a POSIX (or Chrome DevTools) `curl` command into an `HttpRequestBlock`.
///
/// Supports `-X`/`--request`, `-H`/`--header`, `-d`/`--data`/`--data-raw`/`--data-binary`/
/// `--data-urlencode`, `-u`/`--user` (Basic Auth), `-A`/`--user-agent`, `-e`/`--referer`,
/// `-b`/`--cookie`, `-I`/`--head`, `-G`/`--get`, `-m`/`--max-time`, `-o`/`--output`, `--url`,
/// and multi-line `\` shell continuations.
pub fn import_curl(cmd: &str) -> DcResult<HttpRequestBlock> {
    let tokens = tokenize_shell_command(cmd)?;
    if tokens.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Empty cURL command",
        ));
    }

    let mut idx = 0;
    let first = tokens[0].as_str();
    if first.eq_ignore_ascii_case("curl") || first.eq_ignore_ascii_case("curl.exe") {
        idx = 1;
    } else if !first.starts_with('-') && !looks_like_url(first) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Expected command starting with 'curl', found '{first}'"),
        ));
    }

    let mut method: Option<HttpMethod> = None;
    let mut url: Option<String> = None;
    let mut headers: Vec<HttpHeader> = Vec::new();
    let mut data_parts: Vec<String> = Vec::new();
    let mut body_file: Option<String> = None;
    let mut output_file: Option<String> = None;
    let mut timeout_ms: Option<u64> = None;
    let mut force_get = false;

    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        match tok {
            "-X" | "--request" => {
                let raw_method = next_flag_value(&tokens, &mut idx, tok)?;
                method = Some(raw_method.parse::<HttpMethod>()?);
            }
            "-H" | "--header" => {
                let raw_header = next_flag_value(&tokens, &mut idx, tok)?;
                if let Some((name, val)) = raw_header.split_once(':') {
                    let clean_name = name.trim();
                    if !clean_name.is_empty() {
                        headers.push(HttpHeader::new(clean_name, val.trim()));
                    }
                }
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii"
            | "--data-urlencode" => {
                let payload = next_flag_value(&tokens, &mut idx, tok)?;
                if tok != "--data-raw"
                    && let Some(file_path) = payload.strip_prefix('@')
                    && !file_path.is_empty()
                {
                    body_file = Some(file_path.to_owned());
                } else {
                    data_parts.push(payload.to_owned());
                }
            }
            "-u" | "--user" => {
                let creds = next_flag_value(&tokens, &mut idx, tok)?;
                let encoded = encode_base64(creds.as_bytes());
                headers.push(HttpHeader::new("Authorization", format!("Basic {encoded}")));
            }
            "-A" | "--user-agent" => {
                let ua = next_flag_value(&tokens, &mut idx, tok)?;
                headers.push(HttpHeader::new("User-Agent", ua));
            }
            "-e" | "--referer" => {
                let referer = next_flag_value(&tokens, &mut idx, tok)?;
                headers.push(HttpHeader::new("Referer", referer));
            }
            "-b" | "--cookie" => {
                let cookie = next_flag_value(&tokens, &mut idx, tok)?;
                headers.push(HttpHeader::new("Cookie", cookie));
            }
            "-o" | "--output" => {
                let out = next_flag_value(&tokens, &mut idx, tok)?;
                output_file = Some(out.to_owned());
            }
            "-m" | "--max-time" => {
                let secs_str = next_flag_value(&tokens, &mut idx, tok)?;
                if let Ok(secs) = secs_str.parse::<f64>()
                    && secs > 0.0
                    && secs.is_finite()
                {
                    timeout_ms = Some((secs * 1_000.0).round() as u64);
                }
            }
            "--url" => {
                let target = next_flag_value(&tokens, &mut idx, tok)?;
                url = Some(target.to_owned());
            }
            "-I" | "--head" => {
                method = Some(HttpMethod::Head);
            }
            "-G" | "--get" => {
                force_get = true;
            }
            // Common flags that take a single value we safely skip.
            "--connect-timeout" | "--max-redirs" | "--resolve" | "--cacert" | "--cert"
            | "--key" | "-x" | "--proxy" | "-F" | "--form" | "-T" | "--upload-file" | "-w"
            | "--write-out" => {
                let _ = next_flag_value(&tokens, &mut idx, tok)?;
            }
            // Harmless boolean flags.
            "-s" | "--silent" | "-S" | "--show-error" | "-v" | "--verbose" | "-k"
            | "--insecure" | "-L" | "--location" | "-i" | "--include" | "--compressed"
            | "--http1.1" | "--http2" | "-sS" | "-fsSL" | "-sSL" | "-iL" | "--" => {}
            other => {
                if let Some(inline_method) = other.strip_prefix("-X")
                    && !inline_method.is_empty()
                {
                    method = Some(inline_method.parse::<HttpMethod>()?);
                } else if let Some(inline_header) = other.strip_prefix("-H")
                    && !inline_header.is_empty()
                {
                    if let Some((name, val)) = inline_header.split_once(':') {
                        headers.push(HttpHeader::new(name.trim(), val.trim()));
                    }
                } else if let Some(inline_data) = other.strip_prefix("-d")
                    && !inline_data.is_empty()
                {
                    data_parts.push(inline_data.to_owned());
                } else if let Some(inline_url) = other.strip_prefix("--url=") {
                    url = Some(inline_url.to_owned());
                } else if let Some(inline_method) = other.strip_prefix("--request=") {
                    method = Some(inline_method.parse::<HttpMethod>()?);
                } else if let Some(inline_header) = other.strip_prefix("--header=") {
                    if let Some((name, val)) = inline_header.split_once(':') {
                        headers.push(HttpHeader::new(name.trim(), val.trim()));
                    }
                } else if let Some(inline_data) = other
                    .strip_prefix("--data=")
                    .or_else(|| other.strip_prefix("--data-raw="))
                    .or_else(|| other.strip_prefix("--data-binary="))
                {
                    data_parts.push(inline_data.to_owned());
                } else if !other.starts_with('-') && url.is_none() {
                    url = Some(other.to_owned());
                }
            }
        }
        idx += 1;
    }

    let mut final_url = url.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "cURL command does not contain a target URL",
        )
    })?;

    let mut body = None;
    if !data_parts.is_empty() {
        let joined_data = data_parts.join("&");
        if force_get {
            if final_url.contains('?') {
                final_url.push('&');
            } else {
                final_url.push('?');
            }
            final_url.push_str(&joined_data);
        } else {
            body = Some(joined_data);
        }
    }

    let resolved_method = match method {
        Some(m) => m,
        None if force_get => HttpMethod::Get,
        None if body.is_some() || body_file.is_some() => HttpMethod::Post,
        None => HttpMethod::Get,
    };

    let mut block = HttpRequestBlock::new(resolved_method, final_url.clone());
    block.query_params = extract_query_params(&final_url);
    block.headers = headers;
    block.body = body;
    block.body_file = body_file;
    block.output_file = output_file;
    block.timeout_ms = timeout_ms;
    Ok(block)
}

/// Convenience helper converting a `curl` command directly into `.http` file syntax.
pub fn import_curl_as_http(cmd: &str) -> DcResult<String> {
    let block = import_curl(cmd)?;
    Ok(format_request_as_http(&block))
}

/// Generates an idiomatic code snippet for `req` in the requested target language.
#[must_use]
pub fn generate_snippet(req: &HttpRequestBlock, lang: CodeSnippetLanguage) -> String {
    let effective_url = build_effective_url(&req.url, &req.query_params);
    let wire_method = req.method.wire_method();
    let (headers, body) = effective_headers_and_body(req);

    match lang {
        CodeSnippetLanguage::Curl => {
            generate_curl_snippet(req, &effective_url, wire_method, &headers, body.as_deref())
        }
        CodeSnippetLanguage::Fetch => {
            generate_fetch_snippet(req, &effective_url, wire_method, &headers, body.as_deref())
        }
        CodeSnippetLanguage::AngularHttpClient => {
            generate_angular_snippet(&effective_url, wire_method, &headers, body.as_deref())
        }
        CodeSnippetLanguage::RustReqwest => generate_rust_reqwest_snippet(
            req,
            &effective_url,
            wire_method,
            &headers,
            body.as_deref(),
        ),
    }
}

fn effective_headers_and_body(req: &HttpRequestBlock) -> (Vec<HttpHeader>, Option<String>) {
    let mut headers: Vec<HttpHeader> = req.headers.iter().filter(|h| h.enabled).cloned().collect();

    if req.method == HttpMethod::Graphql {
        let has_ct = headers
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case("content-type"));
        if !has_ct {
            headers.push(HttpHeader::new("Content-Type", "application/json"));
        }

        let query_text = req.body.as_deref().unwrap_or("").trim();
        let already_wrapped = query_text.starts_with('{')
            && serde_json::from_str::<Value>(query_text)
                .ok()
                .and_then(|v| v.as_object().map(|m| m.contains_key("query")))
                .unwrap_or(false);

        if already_wrapped {
            return (headers, Some(query_text.to_owned()));
        }

        let mut map = serde_json::Map::new();
        map.insert("query".to_owned(), Value::String(query_text.to_owned()));
        if let Some(vars) = &req.graphql_variables
            && let Ok(parsed_vars) = serde_json::from_str::<Value>(vars.trim())
        {
            map.insert("variables".to_owned(), parsed_vars);
        }
        let wrapped =
            serde_json::to_string(&Value::Object(map)).unwrap_or_else(|_| query_text.to_owned());
        return (headers, Some(wrapped));
    }

    (headers, req.body.clone())
}

fn generate_curl_snippet(
    req: &HttpRequestBlock,
    url: &str,
    wire_method: &str,
    headers: &[HttpHeader],
    body: Option<&str>,
) -> String {
    let mut parts = vec![format!("curl -X {wire_method} {}", shell_single_quote(url))];

    if let Some(timeout_ms) = req.timeout_ms {
        let secs = (timeout_ms as f64 / 1_000.0).max(0.001);
        parts.push(format!("--max-time {secs:.3}"));
    }

    for header in headers {
        let combined = format!("{}: {}", header.name, header.value);
        parts.push(format!("-H {}", shell_single_quote(&combined)));
    }

    if let Some(body_file) = &req.body_file {
        parts.push(format!(
            "--data-binary {}",
            shell_single_quote(&format!("@{body_file}"))
        ));
    } else if let Some(payload) = body
        && !payload.is_empty()
    {
        parts.push(format!("--data-raw {}", shell_single_quote(payload)));
    }

    if let Some(output_file) = &req.output_file {
        parts.push(format!("-o {}", shell_single_quote(output_file)));
    }

    parts.join(" \\\n  ")
}

fn generate_fetch_snippet(
    req: &HttpRequestBlock,
    url: &str,
    wire_method: &str,
    headers: &[HttpHeader],
    body: Option<&str>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "const response = await fetch({}, {{",
        json_string_literal(url)
    );
    let _ = writeln!(out, "  method: {},", json_string_literal(wire_method));

    if req.no_redirect {
        out.push_str("  redirect: \"manual\",\n");
    }

    if !headers.is_empty() {
        out.push_str("  headers: {\n");
        for h in headers {
            let _ = writeln!(
                out,
                "    {}: {},",
                json_string_literal(&h.name),
                json_string_literal(&h.value)
            );
        }
        out.push_str("  },\n");
    }

    if let Some(payload) = body
        && !payload.is_empty()
    {
        if let Ok(parsed_json) = serde_json::from_str::<Value>(payload)
            && let Ok(pretty) = serde_json::to_string_pretty(&parsed_json)
        {
            let indented = indent_block(&pretty, "  ");
            let _ = writeln!(out, "  body: JSON.stringify({indented}),");
        } else {
            let _ = writeln!(out, "  body: {},", json_string_literal(payload));
        }
    }

    out.push_str("});\n\n");
    out.push_str("if (!response.ok) {\n");
    out.push_str("  throw new Error(`HTTP ${response.status} ${response.statusText}`);\n");
    out.push_str("}\n");
    out.push_str("const data = await response.text();\n");
    out.push_str("console.log(data);");
    out
}

fn generate_angular_snippet(
    url: &str,
    wire_method: &str,
    headers: &[HttpHeader],
    body: Option<&str>,
) -> String {
    let mut out = String::new();
    out.push_str("import { inject } from '@angular/core';\n");
    out.push_str("import { HttpClient, HttpHeaders } from '@angular/common/http';\n");
    out.push_str("import { firstValueFrom } from 'rxjs';\n\n");
    out.push_str("const http = inject(HttpClient);\n");

    if !headers.is_empty() {
        out.push_str("const headers = new HttpHeaders({\n");
        for h in headers {
            let _ = writeln!(
                out,
                "  {}: {},",
                json_string_literal(&h.name),
                json_string_literal(&h.value)
            );
        }
        out.push_str("});\n\n");
    }

    out.push_str("const data = await firstValueFrom(\n");
    let _ = writeln!(
        out,
        "  http.request({}, {}, {{",
        json_string_literal(wire_method),
        json_string_literal(url)
    );
    if !headers.is_empty() {
        out.push_str("    headers,\n");
    }
    if let Some(payload) = body
        && !payload.is_empty()
    {
        if let Ok(parsed_json) = serde_json::from_str::<Value>(payload)
            && let Ok(pretty) = serde_json::to_string_pretty(&parsed_json)
        {
            let indented = indent_block(&pretty, "    ");
            let _ = writeln!(out, "    body: {indented},");
        } else {
            let _ = writeln!(out, "    body: {},", json_string_literal(payload));
        }
    }
    out.push_str("  }),\n");
    out.push_str(");\n");
    out.push_str("console.log(data);");
    out
}

fn generate_rust_reqwest_snippet(
    req: &HttpRequestBlock,
    url: &str,
    wire_method: &str,
    headers: &[HttpHeader],
    body: Option<&str>,
) -> String {
    let mut out = String::new();
    out.push_str("use std::time::Duration;\n\n");
    out.push_str("async fn run_request() -> Result<(), reqwest::Error> {\n");

    if req.no_redirect {
        out.push_str("    let client = reqwest::Client::builder()\n");
        out.push_str("        .redirect(reqwest::redirect::Policy::none())\n");
        out.push_str("        .build()?;\n");
    } else {
        out.push_str("    let client = reqwest::Client::new();\n");
    }

    let method_call = match wire_method {
        "GET" => format!("client.get({})", json_string_literal(url)),
        "POST" => format!("client.post({})", json_string_literal(url)),
        "PUT" => format!("client.put({})", json_string_literal(url)),
        "PATCH" => format!("client.patch({})", json_string_literal(url)),
        "DELETE" => format!("client.delete({})", json_string_literal(url)),
        "HEAD" => format!("client.head({})", json_string_literal(url)),
        other => format!(
            "client.request(reqwest::Method::from_bytes(b{}).unwrap_or(reqwest::Method::GET), {})",
            json_string_literal(other),
            json_string_literal(url)
        ),
    };

    let _ = writeln!(out, "    let response = {method_call}");

    if let Some(timeout_ms) = req.timeout_ms {
        let _ = writeln!(out, "        .timeout(Duration::from_millis({timeout_ms}))");
    }

    for h in headers {
        let _ = writeln!(
            out,
            "        .header({}, {})",
            json_string_literal(&h.name),
            json_string_literal(&h.value)
        );
    }

    if let Some(payload) = body
        && !payload.is_empty()
    {
        let _ = writeln!(out, "        .body({})", json_string_literal(payload));
    }

    out.push_str("        .send()\n");
    out.push_str("        .await?;\n\n");
    out.push_str("    let status = response.status();\n");
    out.push_str("    let text = response.text().await?;\n");
    out.push_str("    println!(\"{status}\\n{text}\");\n");
    out.push_str("    Ok(())\n");
    out.push('}');
    out
}

fn next_flag_value<'a>(tokens: &'a [String], idx: &mut usize, flag: &str) -> DcResult<&'a str> {
    if *idx + 1 >= tokens.len() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("cURL flag '{flag}' requires a value"),
        ));
    }
    *idx += 1;
    Ok(tokens[*idx].as_str())
}

fn looks_like_url(token: &str) -> bool {
    token.starts_with("http://") || token.starts_with("https://")
}

fn tokenize_shell_command(cmd: &str) -> DcResult<Vec<String>> {
    // Normalize POSIX `\\\n` and `\\\r\n` line continuations.
    let normalized = cmd.replace("\\\r\n", " ").replace("\\\n", " ");
    let chars: Vec<char> = normalized.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            if in_token {
                tokens.push(std::mem::take(&mut current));
                in_token = false;
            }
            i += 1;
            continue;
        }

        // ANSI-C quoting `$'...'` (common in Chrome DevTools "Copy as cURL").
        if ch == '$' && i + 1 < chars.len() && chars[i + 1] == '\'' {
            in_token = true;
            i += 2;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '\'' {
                    i += 1;
                    closed = true;
                    break;
                }
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    match chars[i] {
                        'n' => current.push('\n'),
                        'r' => current.push('\r'),
                        't' => current.push('\t'),
                        '\\' => current.push('\\'),
                        '\'' => current.push('\''),
                        '"' => current.push('"'),
                        other => current.push(other),
                    }
                    i += 1;
                } else {
                    current.push(chars[i]);
                    i += 1;
                }
            }
            if !closed {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Unterminated ANSI-C single quote in cURL command",
                ));
            }
            continue;
        }

        if ch == '\'' {
            in_token = true;
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '\'' {
                    i += 1;
                    closed = true;
                    break;
                }
                current.push(chars[i]);
                i += 1;
            }
            if !closed {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Unterminated single quote in cURL command",
                ));
            }
            continue;
        }

        if ch == '"' {
            in_token = true;
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '"' {
                    i += 1;
                    closed = true;
                    break;
                }
                if chars[i] == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    if matches!(next, '"' | '\\' | '$' | '`' | '\n') {
                        current.push(next);
                        i += 2;
                        continue;
                    }
                }
                current.push(chars[i]);
                i += 1;
            }
            if !closed {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Unterminated double quote in cURL command",
                ));
            }
            continue;
        }

        if ch == '\\' && i + 1 < chars.len() {
            in_token = true;
            current.push(chars[i + 1]);
            i += 2;
            continue;
        }

        in_token = true;
        current.push(ch);
        i += 1;
    }

    if in_token {
        tokens.push(current);
    }

    Ok(tokens)
}

fn shell_single_quote(value: &str) -> String {
    let escaped = value.replace('\'', "'\\''");
    format!("'{escaped}'")
}

fn json_string_literal(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{}\"", value.replace('"', "\\\"")))
}

fn indent_block(text: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (idx, line) in text.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
            out.push_str(prefix);
        }
        out.push_str(line);
    }
    out
}

/// Standard RFC 4648 Base64 encoder (zero external dependencies).
#[must_use]
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);

    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_rfc4648_base64_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(b"alice:secret"), "YWxpY2U6c2VjcmV0");
    }

    #[test]
    fn imports_multiline_curl_with_auth_headers_and_raw_json() {
        let cmd = r#"curl -X POST 'https://api.example.com/v1/items?active=true' \
  -u alice:secret \
  -H 'Content-Type: application/json' \
  -H "X-Trace-Id: trace-1" \
  --data-raw '{"name":"Widget","price":42}' \
  --max-time 8"#;

        let req = import_curl(cmd).expect("import curl");
        assert_eq!(req.method, HttpMethod::Post);
        assert_eq!(req.url, "https://api.example.com/v1/items?active=true");
        assert_eq!(req.query_params.len(), 1);
        assert_eq!(req.query_params[0].key, "active");
        assert_eq!(req.timeout_ms, Some(8_000));
        assert_eq!(
            req.headers
                .iter()
                .find(|h| h.name == "Authorization")
                .map(|h| h.value.as_str()),
            Some("Basic YWxpY2U6c2VjcmV0")
        );
        assert_eq!(
            req.body.as_deref(),
            Some("{\"name\":\"Widget\",\"price\":42}")
        );

        let http_text = import_curl_as_http(cmd).expect("as http");
        assert!(
            http_text
                .starts_with("# @timeout 8000\nPOST https://api.example.com/v1/items?active=true")
        );
    }

    #[test]
    fn imports_curl_defaults_to_post_with_data_and_supports_get_flag() {
        let implicit_post = import_curl("curl https://example.com/submit -d 'a=1' -d 'b=2'")
            .expect("implicit post");
        assert_eq!(implicit_post.method, HttpMethod::Post);
        assert_eq!(implicit_post.body.as_deref(), Some("a=1&b=2"));

        let forced_get = import_curl("curl -G https://example.com/search -d 'q=rust' -d 'p=1'")
            .expect("forced get");
        assert_eq!(forced_get.method, HttpMethod::Get);
        assert_eq!(forced_get.url, "https://example.com/search?q=rust&p=1");
        assert!(forced_get.body.is_none());
    }

    #[test]
    fn rejects_empty_or_unterminated_curl() {
        assert!(import_curl("").is_err());
        assert!(import_curl("curl 'https://unterminated").is_err());
        assert!(import_curl("curl -H 'Accept: */*'").is_err());
    }

    #[test]
    fn generates_snippets_for_all_four_languages() {
        let mut req = HttpRequestBlock::new(HttpMethod::Post, "http://localhost:3000/api/todos");
        req.headers
            .push(HttpHeader::new("Content-Type", "application/json"));
        req.headers
            .push(HttpHeader::new("Authorization", "Bearer tok-1"));
        req.body = Some(r#"{"title":"Ship dc-http"}"#.to_owned());
        req.timeout_ms = Some(5_000);

        let curl = generate_snippet(&req, CodeSnippetLanguage::Curl);
        assert!(curl.contains("curl -X POST 'http://localhost:3000/api/todos'"));
        assert!(curl.contains("-H 'Authorization: Bearer tok-1'"));
        assert!(curl.contains("--data-raw '{\"title\":\"Ship dc-http\"}'"));

        let fetch = generate_snippet(&req, CodeSnippetLanguage::Fetch);
        assert!(fetch.contains("await fetch(\"http://localhost:3000/api/todos\""));
        assert!(fetch.contains("JSON.stringify("));

        let angular = generate_snippet(&req, CodeSnippetLanguage::AngularHttpClient);
        assert!(angular.contains("inject(HttpClient)"));
        assert!(angular.contains("firstValueFrom"));
        assert!(angular.contains("http.request(\"POST\""));

        let rust = generate_snippet(&req, CodeSnippetLanguage::RustReqwest);
        assert!(rust.contains("reqwest::Client::new()"));
        assert!(rust.contains(".post(\"http://localhost:3000/api/todos\")"));
        assert!(rust.contains(".timeout(Duration::from_millis(5000))"));
    }
}
