use crate::models::{HttpDocument, HttpHeader, HttpMethod, HttpQueryParam, HttpRequestBlock};
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Preamble,
    QueryOrHeaders,
    Headers,
    Body,
}

#[derive(Debug, Default)]
struct PendingMeta {
    title: Option<String>,
    name: Option<String>,
    no_redirect: bool,
    timeout_ms: Option<u64>,
    assertions: Vec<String>,
}

struct ActiveBlock {
    block: HttpRequestBlock,
    body_lines: Vec<(usize, String)>,
}

/// Parses a WebStorm / Visual Studio `.http` or `.rest` file into variables and request blocks.
///
/// Tracks exact 1-based `start_line` (request line) and `end_line` (last content line)
/// for each block so editors can render inline gutter Play actions.
#[must_use]
pub fn parse_http_document(source: &str) -> HttpDocument {
    let mut variables = BTreeMap::new();
    let mut requests = Vec::new();
    let mut warnings = Vec::new();

    if source.is_empty() {
        return HttpDocument {
            variables,
            requests,
            warnings,
        };
    }

    let mut state = ParseState::Preamble;
    let mut meta = PendingMeta::default();
    let mut active: Option<ActiveBlock> = None;

    for (idx, raw_line) in source.split('\n').enumerate() {
        let line_no = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();

        // Request delimiter `###` always terminates any active request block.
        if let Some(rest) = trimmed.strip_prefix("###") {
            if let Some(current) = active.take() {
                requests.push(finalize_block(current, requests.len()));
            }
            meta = PendingMeta::default();
            let title_text = rest.trim();
            if !title_text.is_empty() {
                meta.title = Some(title_text.to_owned());
            }
            state = ParseState::Preamble;
            continue;
        }

        match state {
            ParseState::Preamble => {
                if trimmed.is_empty() {
                    continue;
                }
                if let Some((key, val)) = parse_file_variable(trimmed) {
                    variables.insert(key, val);
                    continue;
                }
                if is_comment_line(trimmed) {
                    parse_directive_comment(trimmed, line_no, &mut meta, &mut warnings);
                    continue;
                }
                if let Some((method, url, http_version)) = parse_request_line(trimmed) {
                    let taken_meta = std::mem::take(&mut meta);
                    let mut block = HttpRequestBlock::new(method, url);
                    block.title = taken_meta.title;
                    block.name = taken_meta.name;
                    block.no_redirect = taken_meta.no_redirect;
                    block.timeout_ms = taken_meta.timeout_ms;
                    block.assertions = taken_meta.assertions;
                    block.http_version = http_version;
                    block.start_line = line_no;
                    block.end_line = line_no;

                    active = Some(ActiveBlock {
                        block,
                        body_lines: Vec::new(),
                    });
                    state = ParseState::QueryOrHeaders;
                } else {
                    warnings.push(format!(
                        "Line {line_no}: unrecognized line before request: '{trimmed}'"
                    ));
                }
            }
            ParseState::QueryOrHeaders => {
                if trimmed.is_empty() {
                    state = ParseState::Body;
                    continue;
                }
                if is_comment_line(trimmed) {
                    if let Some(current) = active.as_mut() {
                        parse_inline_block_comment(
                            trimmed,
                            line_no,
                            &mut current.block,
                            &mut warnings,
                        );
                    }
                    continue;
                }
                if trimmed.starts_with('?') || trimmed.starts_with('&') {
                    if let Some(current) = active.as_mut() {
                        append_query_continuation(&mut current.block.url, trimmed);
                        current.block.end_line = line_no;
                    }
                    continue;
                }
                state = ParseState::Headers;
                if let Some(current) = active.as_mut() {
                    parse_header_or_file_line(trimmed, line_no, &mut current.block, &mut warnings);
                }
            }
            ParseState::Headers => {
                if trimmed.is_empty() {
                    state = ParseState::Body;
                    continue;
                }
                if is_comment_line(trimmed) {
                    if let Some(current) = active.as_mut() {
                        parse_inline_block_comment(
                            trimmed,
                            line_no,
                            &mut current.block,
                            &mut warnings,
                        );
                    }
                    continue;
                }
                if let Some(current) = active.as_mut() {
                    parse_header_or_file_line(trimmed, line_no, &mut current.block, &mut warnings);
                }
            }
            ParseState::Body => {
                if let Some(current) = active.as_mut() {
                    current.body_lines.push((line_no, line.to_owned()));
                }
            }
        }
    }

    if let Some(current) = active.take() {
        requests.push(finalize_block(current, requests.len()));
    }

    HttpDocument {
        variables,
        requests,
        warnings,
    }
}

/// Extracts URL query parameters from a URL string (ignoring any `#fragment`).
#[must_use]
pub fn extract_query_params(url: &str) -> Vec<HttpQueryParam> {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let Some((_, query)) = without_fragment.split_once('?') else {
        return Vec::new();
    };
    if query.is_empty() {
        return Vec::new();
    }

    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => HttpQueryParam::new(k, v),
            None => HttpQueryParam::new(pair, ""),
        })
        .collect()
}

/// Combines `url` with `query_params` without duplicating params already present in `url`.
///
/// - If `query_params` is empty, `url` is returned unchanged.
/// - If `url` already has query pairs identical to all entries in `query_params`
///   (e.g., from `parse_http_document`), the query string is rebuilt using only enabled entries.
/// - Otherwise, enabled `query_params` are appended to `url`.
#[must_use]
pub fn build_effective_url(url: &str, query_params: &[HttpQueryParam]) -> String {
    if query_params.is_empty() {
        return url.to_owned();
    }

    let (without_frag, fragment) = match url.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (url, None),
    };

    let (base, existing_query) = match without_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (without_frag, None),
    };

    let enabled_pairs: Vec<String> = query_params
        .iter()
        .filter(|p| p.enabled && !p.key.is_empty())
        .map(|p| {
            if p.value.is_empty() {
                p.key.clone()
            } else {
                format!("{}={}", p.key, p.value)
            }
        })
        .collect();

    let mut out = match existing_query {
        None => {
            if enabled_pairs.is_empty() {
                base.to_owned()
            } else {
                format!("{base}?{}", enabled_pairs.join("&"))
            }
        }
        Some(existing) => {
            let existing_parsed = extract_query_params(without_frag);
            let same_pairs = existing_parsed.len() == query_params.len()
                && existing_parsed
                    .iter()
                    .zip(query_params.iter())
                    .all(|(a, b)| a.key == b.key && a.value == b.value);

            if same_pairs {
                if enabled_pairs.is_empty() {
                    base.to_owned()
                } else {
                    format!("{base}?{}", enabled_pairs.join("&"))
                }
            } else if enabled_pairs.is_empty() {
                without_frag.to_owned()
            } else if existing.is_empty() {
                format!("{base}?{}", enabled_pairs.join("&"))
            } else {
                format!("{base}?{existing}&{}", enabled_pairs.join("&"))
            }
        }
    };

    if let Some(frag) = fragment {
        out.push('#');
        out.push_str(frag);
    }
    out
}

/// Formats an `HttpRequestBlock` back into standard WebStorm / VS `.http` text.
#[must_use]
pub fn format_request_as_http(req: &HttpRequestBlock) -> String {
    let mut out = String::new();

    if let Some(title) = &req.title {
        let _ = writeln!(out, "### {title}");
    }
    if let Some(name) = &req.name {
        let _ = writeln!(out, "# @name {name}");
    }
    if req.no_redirect {
        let _ = writeln!(out, "# @no-redirect");
    }
    if let Some(timeout_ms) = req.timeout_ms {
        let _ = writeln!(out, "# @timeout {timeout_ms}");
    }
    for assertion in &req.assertions {
        let _ = writeln!(out, "# @assert {assertion}");
    }

    let effective_url = build_effective_url(&req.url, &req.query_params);
    match &req.http_version {
        Some(ver) if !ver.is_empty() => {
            let _ = writeln!(out, "{} {effective_url} {ver}", req.method.as_str());
        }
        _ => {
            let _ = writeln!(out, "{} {effective_url}", req.method.as_str());
        }
    }

    for header in req.headers.iter().filter(|h| h.enabled) {
        let _ = writeln!(out, "{}: {}", header.name, header.value);
    }

    if let Some(body_file) = &req.body_file {
        let prefix = if req.body_file_interpolate { "<@" } else { "<" };
        let _ = writeln!(out, "\n{prefix} {body_file}");
    } else if let Some(body) = &req.body
        && !body.is_empty()
    {
        let _ = write!(out, "\n{body}");
        if !body.ends_with('\n') {
            out.push('\n');
        }
        if let Some(vars) = &req.graphql_variables
            && !vars.trim().is_empty()
        {
            let _ = write!(out, "\n{vars}");
            if !vars.ends_with('\n') {
                out.push('\n');
            }
        }
    }

    if let Some(output_file) = &req.output_file {
        let op = if req.output_overwrite { ">>!" } else { ">>" };
        let _ = writeln!(out, "\n{op} {output_file}");
    }

    out.trim_end_matches('\n').to_owned()
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with('#') || trimmed.starts_with("//")
}

fn strip_comment_prefix(trimmed: &str) -> Option<&str> {
    if let Some(rest) = trimmed.strip_prefix('#') {
        Some(rest.trim())
    } else {
        trimmed.strip_prefix("//").map(str::trim)
    }
}

fn parse_file_variable(trimmed: &str) -> Option<(String, String)> {
    let rest = trimmed.strip_prefix('@')?;
    let (raw_key, raw_val) = rest.split_once('=')?;
    let key = raw_key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return None;
    }
    Some((key.to_owned(), raw_val.trim().to_owned()))
}

fn parse_directive_comment(
    trimmed: &str,
    line_no: usize,
    meta: &mut PendingMeta,
    warnings: &mut Vec<String>,
) {
    let Some(content) = strip_comment_prefix(trimmed) else {
        return;
    };
    let Some(directive) = content.strip_prefix('@') else {
        return;
    };

    let (name_part, arg_part) = split_directive_name_and_arg(directive);
    match name_part.to_ascii_lowercase().as_str() {
        "name" => {
            if !arg_part.is_empty() {
                meta.name = Some(arg_part.to_owned());
            } else {
                warnings.push(format!("Line {line_no}: '@name' directive missing value"));
            }
        }
        "no-redirect" => {
            meta.no_redirect = true;
        }
        "timeout" => match parse_duration_ms(arg_part) {
            Some(ms) => meta.timeout_ms = Some(ms),
            None => warnings.push(format!(
                "Line {line_no}: invalid '@timeout' value '{arg_part}'"
            )),
        },
        "assert" => {
            if !arg_part.is_empty() {
                meta.assertions.push(arg_part.to_owned());
            } else {
                warnings.push(format!(
                    "Line {line_no}: '@assert' directive missing expression"
                ));
            }
        }
        _ => {}
    }
}

fn parse_inline_block_comment(
    trimmed: &str,
    line_no: usize,
    block: &mut HttpRequestBlock,
    warnings: &mut Vec<String>,
) {
    let Some(content) = strip_comment_prefix(trimmed) else {
        return;
    };
    let Some(directive) = content.strip_prefix('@') else {
        return;
    };
    let (name_part, arg_part) = split_directive_name_and_arg(directive);
    if name_part.eq_ignore_ascii_case("assert") {
        if !arg_part.is_empty() {
            block.assertions.push(arg_part.to_owned());
            block.end_line = line_no;
        } else {
            warnings.push(format!(
                "Line {line_no}: '@assert' directive missing expression"
            ));
        }
    }
}

fn split_directive_name_and_arg(directive: &str) -> (&str, &str) {
    let trimmed = directive.trim();
    if let Some(idx) = trimmed.find(|c: char| c.is_whitespace() || c == '=') {
        let name = trimmed[..idx].trim();
        let rest = trimmed[idx..].trim_start_matches([' ', '\t', '=']).trim();
        (name, rest)
    } else {
        (trimmed, "")
    }
}

fn parse_duration_ms(raw: &str) -> Option<u64> {
    let token = raw.split_whitespace().next()?.trim();
    if let Some(ms_str) = token.strip_suffix("ms") {
        ms_str.trim().parse::<u64>().ok()
    } else if let Some(s_str) = token.strip_suffix('s') {
        s_str
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|s| s.checked_mul(1_000))
    } else if let Some(m_str) = token.strip_suffix('m') {
        m_str
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|m| m.checked_mul(60_000))
    } else {
        token.parse::<u64>().ok()
    }
}

fn parse_request_line(trimmed: &str) -> Option<(HttpMethod, String, Option<String>)> {
    let mut parts = trimmed.split_whitespace();
    let first = parts.next()?;

    if let Ok(method) = first.parse::<HttpMethod>() {
        let url = parts.next()?;
        let version = parts
            .next()
            .filter(|tok| tok.to_ascii_uppercase().starts_with("HTTP/"))
            .map(str::to_owned);
        return Some((method, url.to_owned(), version));
    }

    // Shorthand GET syntax (`https://example.com/api` or `{{host}}/api` or `/api`).
    if first.starts_with("http://")
        || first.starts_with("https://")
        || first.starts_with("{{")
        || first.starts_with('/')
    {
        let version = parts
            .next()
            .filter(|tok| tok.to_ascii_uppercase().starts_with("HTTP/"))
            .map(str::to_owned);
        return Some((HttpMethod::Get, first.to_owned(), version));
    }

    None
}

fn append_query_continuation(url: &mut String, continuation: &str) {
    if let Some(rest) = continuation.strip_prefix('?') {
        if url.contains('?') {
            if !url.ends_with('?') && !url.ends_with('&') {
                url.push('&');
            }
            url.push_str(rest);
        } else {
            url.push('?');
            url.push_str(rest);
        }
    } else if let Some(rest) = continuation.strip_prefix('&') {
        if url.contains('?') {
            if !url.ends_with('?') && !url.ends_with('&') {
                url.push('&');
            }
            url.push_str(rest);
        } else {
            url.push('?');
            url.push_str(rest);
        }
    }
}

fn parse_output_directive(trimmed: &str) -> Option<(String, bool)> {
    if let Some(rest) = trimmed.strip_prefix(">>!") {
        let path = rest.trim();
        if !path.is_empty() {
            return Some((path.to_owned(), true));
        }
    } else if let Some(rest) = trimmed.strip_prefix(">>") {
        let path = rest.trim();
        if !path.is_empty() {
            return Some((path.to_owned(), false));
        }
    }
    None
}

fn parse_body_file_directive(trimmed: &str) -> Option<(String, bool)> {
    if let Some(rest) = trimmed.strip_prefix("<@") {
        let path = rest.trim();
        if !path.is_empty() {
            return Some((path.to_owned(), true));
        }
    } else if let Some(rest) = trimmed.strip_prefix('<') {
        let path = rest.trim();
        // Avoid misidentifying XML/HTML tags like `<root>` or `<html>` as a file reference!
        if !path.is_empty() && !path.ends_with('>') && rest.starts_with(char::is_whitespace) {
            return Some((path.to_owned(), false));
        }
    }
    None
}

fn parse_header_or_file_line(
    trimmed: &str,
    line_no: usize,
    block: &mut HttpRequestBlock,
    warnings: &mut Vec<String>,
) {
    if let Some((path, overwrite)) = parse_output_directive(trimmed) {
        block.output_file = Some(path);
        block.output_overwrite = overwrite;
        block.end_line = line_no;
        return;
    }
    if let Some((path, interpolate)) = parse_body_file_directive(trimmed) {
        block.body_file = Some(path);
        block.body_file_interpolate = interpolate;
        block.end_line = line_no;
        return;
    }
    if let Some((name, value)) = trimmed.split_once(':') {
        let clean_name = name.trim();
        if !clean_name.is_empty() {
            block
                .headers
                .push(HttpHeader::new(clean_name, value.trim()));
            block.end_line = line_no;
            return;
        }
    }
    warnings.push(format!("Line {line_no}: malformed header line '{trimmed}'"));
}

fn finalize_block(mut active: ActiveBlock, index: usize) -> HttpRequestBlock {
    active.block.index = index;
    active.block.query_params = extract_query_params(&active.block.url);

    // Strip trailing blank lines from body section.
    while active
        .body_lines
        .last()
        .is_some_and(|(_, line)| line.trim().is_empty())
    {
        active.body_lines.pop();
    }

    // Extract trailing output redirect directives (`>> ./out.json` / `>>! ./out.json`).
    while let Some((line_no, last_line)) = active.body_lines.last() {
        if let Some((path, overwrite)) = parse_output_directive(last_line.trim()) {
            active.block.output_file = Some(path);
            active.block.output_overwrite = overwrite;
            active.block.end_line = active.block.end_line.max(*line_no);
            active.body_lines.pop();
            while active
                .body_lines
                .last()
                .is_some_and(|(_, line)| line.trim().is_empty())
            {
                active.body_lines.pop();
            }
        } else {
            break;
        }
    }

    // Strip leading blank lines from body section.
    let first_non_empty = active
        .body_lines
        .iter()
        .position(|(_, line)| !line.trim().is_empty());
    let body_slice: &[(usize, String)] = match first_non_empty {
        Some(pos) => &active.body_lines[pos..],
        None => &[],
    };

    if body_slice.len() == 1
        && let Some((line_no, only_line)) = body_slice.first()
        && let Some((path, interpolate)) = parse_body_file_directive(only_line.trim())
    {
        active.block.body_file = Some(path);
        active.block.body_file_interpolate = interpolate;
        active.block.end_line = active.block.end_line.max(*line_no);
        return active.block;
    }

    if !body_slice.is_empty() {
        if let Some((last_line_no, _)) = body_slice.last() {
            active.block.end_line = active.block.end_line.max(*last_line_no);
        }
        let joined = body_slice
            .iter()
            .map(|(_, line)| line.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        if active.block.method == HttpMethod::Graphql {
            let (query, vars) = split_graphql_body(&joined);
            active.block.body = Some(query);
            active.block.graphql_variables = vars;
        } else {
            active.block.body = Some(joined);
        }
    }

    active.block
}

fn split_graphql_body(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    // If body is already a JSON envelope containing a "query" field, leave intact.
    if trimmed.starts_with('{')
        && let Ok(serde_json::Value::Object(map)) =
            serde_json::from_str::<serde_json::Value>(trimmed)
        && map.contains_key("query")
    {
        return (raw.to_owned(), None);
    }

    // Look for the last blank-line separator followed by a JSON object (GraphQL variables block).
    let lines: Vec<&str> = raw.split('\n').collect();
    for idx in (0..lines.len()).rev() {
        if lines[idx].trim().is_empty() {
            let after = lines[idx + 1..].join("\n");
            let after_trimmed = after.trim();
            if after_trimmed.starts_with('{')
                && let Ok(serde_json::Value::Object(_)) =
                    serde_json::from_str::<serde_json::Value>(after_trimmed)
            {
                let before = lines[..idx].join("\n").trim_end().to_owned();
                if !before.is_empty() {
                    return (before, Some(after_trimmed.to_owned()));
                }
            }
        }
    }

    (raw.to_owned(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_request_http_document_with_exact_line_numbers() {
        let src = "\
@host = http://localhost:3000
@apiVersion = v1

### Authenticate user
# @name login
# @timeout 5000
# @assert status == 200
POST {{host}}/api/{{apiVersion}}/login HTTP/1.1
Content-Type: application/json

{
  \"username\": \"alice\",
  \"password\": \"secret\"
}

### List items with multiline query
# @name listItems
# @no-redirect
GET {{host}}/api/{{apiVersion}}/items
  ?page=1
  &limit=20
Authorization: Bearer {{login.response.body.accessToken}}

>> ./items-out.json
";

        let doc = parse_http_document(src);
        assert!(doc.warnings.is_empty(), "warnings: {:?}", doc.warnings);
        assert_eq!(
            doc.variables.get("host").map(String::as_str),
            Some("http://localhost:3000")
        );
        assert_eq!(
            doc.variables.get("apiVersion").map(String::as_str),
            Some("v1")
        );
        assert_eq!(doc.requests.len(), 2);

        let first = &doc.requests[0];
        assert_eq!(first.index, 0);
        assert_eq!(first.title.as_deref(), Some("Authenticate user"));
        assert_eq!(first.name.as_deref(), Some("login"));
        assert_eq!(first.method, HttpMethod::Post);
        assert_eq!(first.url, "{{host}}/api/{{apiVersion}}/login");
        assert_eq!(first.http_version.as_deref(), Some("HTTP/1.1"));
        assert_eq!(first.timeout_ms, Some(5000));
        assert!(!first.no_redirect);
        assert_eq!(first.assertions, vec!["status == 200"]);
        assert_eq!(first.start_line, 8);
        assert_eq!(first.end_line, 14);
        assert_eq!(first.headers.len(), 1);
        assert_eq!(first.headers[0].name, "Content-Type");
        assert!(first.body.as_deref().expect("body").contains("\"alice\""));

        let second = &doc.requests[1];
        assert_eq!(second.index, 1);
        assert_eq!(
            second.title.as_deref(),
            Some("List items with multiline query")
        );
        assert_eq!(second.name.as_deref(), Some("listItems"));
        assert_eq!(second.method, HttpMethod::Get);
        assert!(second.no_redirect);
        assert_eq!(
            second.url,
            "{{host}}/api/{{apiVersion}}/items?page=1&limit=20"
        );
        assert_eq!(second.query_params.len(), 2);
        assert_eq!(second.query_params[0], HttpQueryParam::new("page", "1"));
        assert_eq!(second.query_params[1], HttpQueryParam::new("limit", "20"));
        assert_eq!(second.output_file.as_deref(), Some("./items-out.json"));
        assert!(!second.output_overwrite);
        assert_eq!(second.start_line, 19);
        assert_eq!(second.end_line, 24);
    }

    #[test]
    fn parses_external_body_file_and_xml_body_without_confusion() {
        let src = "\
POST http://localhost:8080/upload
Content-Type: application/json

< ./payload.json

### XML payload
POST http://localhost:8080/xml
Content-Type: application/xml

<note><to>Alice</to></note>
>>! ./xml-response.xml
";
        let doc = parse_http_document(src);
        assert_eq!(doc.requests.len(), 2);
        assert_eq!(doc.requests[0].body_file.as_deref(), Some("./payload.json"));
        assert!(!doc.requests[0].body_file_interpolate);
        assert!(doc.requests[0].body.is_none());

        assert!(doc.requests[1].body_file.is_none());
        assert_eq!(
            doc.requests[1].body.as_deref(),
            Some("<note><to>Alice</to></note>")
        );
        assert_eq!(
            doc.requests[1].output_file.as_deref(),
            Some("./xml-response.xml")
        );
        assert!(doc.requests[1].output_overwrite);
    }

    #[test]
    fn parses_graphql_query_and_variables_block() {
        let src = "\
GRAPHQL http://localhost:4000/graphql
Authorization: Bearer tok

query GetUser($id: ID!) {
  user(id: $id) {
    name
  }
}

{
  \"id\": \"42\"
}
";
        let doc = parse_http_document(src);
        assert_eq!(doc.requests.len(), 1);
        let req = &doc.requests[0];
        assert_eq!(req.method, HttpMethod::Graphql);
        assert!(
            req.body
                .as_deref()
                .expect("query")
                .starts_with("query GetUser")
        );
        assert_eq!(
            req.graphql_variables.as_deref(),
            Some("{\n  \"id\": \"42\"\n}")
        );
    }

    #[test]
    fn handles_crlf_shorthand_get_and_empty_input() {
        assert!(parse_http_document("").requests.is_empty());

        let crlf = "### Quick check\r\nhttps://example.com/health\r\nAccept: text/plain\r\n";
        let doc = parse_http_document(crlf);
        assert_eq!(doc.requests.len(), 1);
        assert_eq!(doc.requests[0].method, HttpMethod::Get);
        assert_eq!(doc.requests[0].url, "https://example.com/health");
        assert_eq!(doc.requests[0].start_line, 2);
        assert_eq!(doc.requests[0].end_line, 3);
    }

    #[test]
    fn effective_url_avoids_query_duplication_and_honors_disabled_params() {
        let doc = parse_http_document("GET http://localhost/search\n  ?a=1\n  &b=2\n");
        let mut req = doc.requests[0].clone();
        assert_eq!(
            build_effective_url(&req.url, &req.query_params),
            "http://localhost/search?a=1&b=2"
        );

        req.query_params[1].enabled = false;
        assert_eq!(
            build_effective_url(&req.url, &req.query_params),
            "http://localhost/search?a=1"
        );

        assert_eq!(
            build_effective_url(
                "http://localhost/search",
                &[HttpQueryParam::new("q", "rust")]
            ),
            "http://localhost/search?q=rust"
        );
    }

    #[test]
    fn formats_request_back_to_valid_http_text() {
        let mut req = HttpRequestBlock::new(HttpMethod::Post, "http://localhost:3000/users");
        req.title = Some("Create user".to_owned());
        req.name = Some("createUser".to_owned());
        req.no_redirect = true;
        req.timeout_ms = Some(2500);
        req.headers
            .push(HttpHeader::new("Content-Type", "application/json"));
        req.body = Some("{\"name\":\"Ada\"}".to_owned());

        let formatted = format_request_as_http(&req);
        let reparsed = parse_http_document(&formatted);
        assert_eq!(reparsed.requests.len(), 1);
        assert_eq!(reparsed.requests[0].name.as_deref(), Some("createUser"));
        assert!(reparsed.requests[0].no_redirect);
        assert_eq!(reparsed.requests[0].timeout_ms, Some(2500));
        assert_eq!(
            reparsed.requests[0].body.as_deref(),
            Some("{\"name\":\"Ada\"}")
        );
    }
}
