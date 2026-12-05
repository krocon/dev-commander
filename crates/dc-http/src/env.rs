use crate::models::{HttpEnvConfig, HttpHeader, HttpRequestBlock, HttpResponseData};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, hash_map::RandomState};
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Standard public environment file compatible with WebStorm and Visual Studio `.http`.
pub const ENV_FILE_NAME: &str = "http-client.env.json";

/// Standard git-ignored private environment file for secrets and local overrides.
pub const PRIVATE_ENV_FILE_NAME: &str = "http-client.private.env.json";

/// Replacement token used when redacting secret header or environment values.
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

const MAX_INTERPOLATION_PASSES: usize = 10;

static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Detailed output of variable interpolation, including any unresolved placeholders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterpolationResult {
    pub resolved: String,
    pub unresolved: Vec<String>,
}

/// Resolution context supplying environments, file variables, `.env`, and chained responses.
#[derive(Debug, Clone)]
pub struct VariableContext<'a> {
    pub env_config: &'a HttpEnvConfig,
    pub active_environment: Option<&'a str>,
    pub file_variables: &'a BTreeMap<String, String>,
    pub extra_variables: &'a BTreeMap<String, String>,
    pub responses: &'a BTreeMap<String, HttpResponseData>,
    pub dotenv: BTreeMap<String, String>,
}

impl<'a> VariableContext<'a> {
    /// Creates a context from references to environment config, variables, and response history.
    #[must_use]
    pub fn new(
        env_config: &'a HttpEnvConfig,
        active_environment: Option<&'a str>,
        file_variables: &'a BTreeMap<String, String>,
        extra_variables: &'a BTreeMap<String, String>,
        responses: &'a BTreeMap<String, HttpResponseData>,
    ) -> Self {
        Self {
            env_config,
            active_environment: active_environment.or(env_config.active_environment.as_deref()),
            file_variables,
            extra_variables,
            responses,
            dotenv: BTreeMap::new(),
        }
    }

    /// Attaches parsed `.env` key-value pairs for `{{$dotenv KEY}}` lookups.
    #[must_use]
    pub fn with_dotenv(mut self, dotenv: BTreeMap<String, String>) -> Self {
        self.dotenv = dotenv;
        self
    }
}

/// Loads and merges `http-client.env.json` and `http-client.private.env.json` from `dir`.
///
/// Missing files are treated as empty; malformed JSON returns `DcErrorCode::InvalidInput`.
pub fn load_env_config(dir: &Path) -> DcResult<HttpEnvConfig> {
    let public_path = dir.join(ENV_FILE_NAME);
    let private_path = dir.join(PRIVATE_ENV_FILE_NAME);

    let public_text = if public_path.exists() {
        Some(
            std::fs::read_to_string(&public_path)
                .map_err(|err| DcError::from_io(err, &public_path))?,
        )
    } else {
        None
    };

    let private_text = if private_path.exists() {
        Some(
            std::fs::read_to_string(&private_path)
                .map_err(|err| DcError::from_io(err, &private_path))?,
        )
    } else {
        None
    };

    parse_env_json(public_text.as_deref(), private_text.as_deref()).map_err(|err| {
        if err.path.is_none() {
            DcError::with_path(err.code, err.message, dir)
        } else {
            err
        }
    })
}

/// Parses and merges in-memory JSON strings for public and private environment configs.
pub fn parse_env_json(
    public_json: Option<&str>,
    private_json: Option<&str>,
) -> DcResult<HttpEnvConfig> {
    let mut config = HttpEnvConfig::default();
    let mut secret_set = BTreeSet::new();

    if let Some(raw) = public_json {
        apply_env_layer(raw, false, &mut config, &mut secret_set)?;
    }
    if let Some(raw) = private_json {
        apply_env_layer(raw, true, &mut config, &mut secret_set)?;
    }

    config.secret_keys = secret_set.into_iter().collect();
    if config.active_environment.is_none() {
        config.active_environment = config.environments.keys().next().cloned();
    }
    Ok(config)
}

/// Persists non-secret environment variables atomically to `http-client.env.json` in `dir`.
///
/// Any key listed in `config.secret_keys` is intentionally excluded from the public file.
pub fn save_env_config(dir: &Path, config: &HttpEnvConfig) -> DcResult<()> {
    let secrets: BTreeSet<&str> = config.secret_keys.iter().map(String::as_str).collect();
    let mut root = serde_json::Map::new();

    let shared_public: serde_json::Map<String, Value> = config
        .shared
        .iter()
        .filter(|(k, _)| !secrets.contains(k.as_str()))
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    if !shared_public.is_empty() {
        root.insert("$shared".to_owned(), Value::Object(shared_public));
    }

    for (env_name, vars) in &config.environments {
        let env_public: serde_json::Map<String, Value> = vars
            .iter()
            .filter(|(k, _)| !secrets.contains(k.as_str()))
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        root.insert(env_name.clone(), Value::Object(env_public));
    }

    atomic_write_json(&dir.join(ENV_FILE_NAME), &Value::Object(root))
}

/// Loads `.env` key-value pairs from `dir/.env`, returning an empty map if the file does not exist.
pub fn load_dotenv(dir: &Path) -> DcResult<BTreeMap<String, String>> {
    let path = dir.join(".env");
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let content = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
    Ok(parse_dotenv(&content))
}

/// Parses standard `.env` file syntax (`KEY=VALUE`, quoted values, `#` comments, optional `export`).
#[must_use]
pub fn parse_dotenv(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        let Some((raw_key, raw_val)) = body.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let val = unquote_dotenv_value(raw_val.trim());
        map.insert(key.to_owned(), val);
    }
    map
}

/// Interpolates all `{{...}}` placeholders in `template` using the supplied context.
#[must_use]
pub fn interpolate_template(template: &str, ctx: &VariableContext<'_>) -> String {
    interpolate_detailed(template, ctx).resolved
}

/// Interpolates `{{...}}` placeholders with transitive expansion and tracks unresolved names.
#[must_use]
pub fn interpolate_detailed(template: &str, ctx: &VariableContext<'_>) -> InterpolationResult {
    let mut current = template.to_owned();
    let mut unresolved = Vec::new();

    for _ in 0..MAX_INTERPOLATION_PASSES {
        let (next, changed, pass_unresolved) = interpolate_single_pass(&current, ctx);
        current = next;
        unresolved = pass_unresolved;
        if !changed {
            break;
        }
    }

    unresolved.sort();
    unresolved.dedup();
    InterpolationResult {
        resolved: current,
        unresolved,
    }
}

/// Returns a new `HttpRequestBlock` with all variable placeholders interpolated.
#[must_use]
pub fn interpolate_request(req: &HttpRequestBlock, ctx: &VariableContext<'_>) -> HttpRequestBlock {
    let mut resolved = req.clone();
    resolved.url = interpolate_template(&req.url, ctx);
    for param in &mut resolved.query_params {
        param.key = interpolate_template(&param.key, ctx);
        param.value = interpolate_template(&param.value, ctx);
    }
    for header in &mut resolved.headers {
        header.name = interpolate_template(&header.name, ctx);
        header.value = interpolate_template(&header.value, ctx);
    }
    if let Some(body) = &req.body {
        resolved.body = Some(interpolate_template(body, ctx));
    }
    if let Some(vars) = &req.graphql_variables {
        resolved.graphql_variables = Some(interpolate_template(vars, ctx));
    }
    if let Some(body_file) = &req.body_file {
        resolved.body_file = Some(interpolate_template(body_file, ctx));
    }
    if let Some(output_file) = &req.output_file {
        resolved.output_file = Some(interpolate_template(output_file, ctx));
    }
    resolved
}

/// Evaluates a dot/bracket JSON path (such as `accessToken`, `$.data.users[0].id`, or
/// `items.length`) against a parsed `serde_json::Value`.
#[must_use]
pub fn resolve_json_path(root: &Value, path: &str) -> Option<Value> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "$" || trimmed == "*" {
        return Some(root.clone());
    }

    let normalized = trimmed
        .strip_prefix("$.")
        .or_else(|| trimmed.strip_prefix('$'))
        .unwrap_or(trimmed);

    let segments = parse_json_path_segments(normalized)?;
    let mut current = root;

    for (idx, seg) in segments.iter().enumerate() {
        let is_last = idx + 1 == segments.len();
        match seg {
            PathSegment::Key(key) => match current {
                Value::Object(map) => {
                    if let Some(next) = map.get(key.as_str()) {
                        current = next;
                    } else if is_last && key == "length" {
                        return Some(Value::from(map.len()));
                    } else {
                        return None;
                    }
                }
                Value::Array(items) => {
                    if let Ok(index) = key.parse::<usize>() {
                        current = items.get(index)?;
                    } else if is_last && key == "length" {
                        return Some(Value::from(items.len()));
                    } else {
                        return None;
                    }
                }
                Value::String(s) if is_last && key == "length" => {
                    return Some(Value::from(s.chars().count()));
                }
                _ => return None,
            },
            PathSegment::Index(index) => match current {
                Value::Array(items) => {
                    current = items.get(*index)?;
                }
                _ => return None,
            },
        }
    }

    Some(current.clone())
}

/// Formats a `serde_json::Value` as a plain string suitable for interpolation into HTTP requests.
#[must_use]
pub fn json_value_to_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

/// Returns `true` if `name` is an HTTP header whose value must be redacted in logs and history.
#[must_use]
pub fn is_sensitive_header(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
            | "x-auth-token"
            | "x-access-token"
            | "x-csrf-token"
    )
}

/// Redacts a single header value when its header name is sensitive.
#[must_use]
pub fn redact_header_value(name: &str, value: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "authorization" | "proxy-authorization" => {
            if let Some((scheme, _)) = value.trim().split_once(char::is_whitespace) {
                format!("{scheme} {REDACTED_PLACEHOLDER}")
            } else {
                REDACTED_PLACEHOLDER.to_owned()
            }
        }
        "cookie" => {
            let parts: Vec<String> = value
                .split(';')
                .filter_map(|segment| {
                    let trimmed = segment.trim();
                    if trimmed.is_empty() {
                        return None;
                    }
                    match trimmed.split_once('=') {
                        Some((k, _)) => Some(format!("{}={REDACTED_PLACEHOLDER}", k.trim())),
                        None => Some(REDACTED_PLACEHOLDER.to_owned()),
                    }
                })
                .collect();
            if parts.is_empty() {
                REDACTED_PLACEHOLDER.to_owned()
            } else {
                parts.join("; ")
            }
        }
        "set-cookie" => {
            let mut segments = value.split(';');
            let Some(first) = segments.next() else {
                return REDACTED_PLACEHOLDER.to_owned();
            };
            let redacted_first = match first.trim().split_once('=') {
                Some((k, _)) => format!("{}={REDACTED_PLACEHOLDER}", k.trim()),
                None => REDACTED_PLACEHOLDER.to_owned(),
            };
            let attrs: Vec<&str> = segments.map(str::trim).filter(|s| !s.is_empty()).collect();
            if attrs.is_empty() {
                redacted_first
            } else {
                format!("{redacted_first}; {}", attrs.join("; "))
            }
        }
        _ if is_sensitive_header(&lower) => REDACTED_PLACEHOLDER.to_owned(),
        _ => value.to_owned(),
    }
}

/// Replaces occurrences of known private secret values inside `text` with `[REDACTED]`.
#[must_use]
pub fn redact_secret_values(text: &str, secret_values: &[String]) -> String {
    let mut out = text.to_owned();
    for secret in secret_values {
        if secret.len() >= 4 {
            out = out.replace(secret.as_str(), REDACTED_PLACEHOLDER);
        }
    }
    out
}

/// Redacts all sensitive headers and any known private environment secret values.
#[must_use]
pub fn redact_headers(headers: &[HttpHeader], secret_values: &[String]) -> Vec<HttpHeader> {
    headers
        .iter()
        .map(|h| {
            let value = if is_sensitive_header(&h.name) {
                redact_header_value(&h.name, &h.value)
            } else {
                redact_secret_values(&h.value, secret_values)
            };
            HttpHeader {
                name: h.name.clone(),
                value,
                enabled: h.enabled,
            }
        })
        .collect()
}

/// Collects non-empty values corresponding to `config.secret_keys` for redaction.
#[must_use]
pub fn collect_secret_values(config: &HttpEnvConfig, active_env: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let target_env = active_env.or(config.active_environment.as_deref());

    for key in &config.secret_keys {
        if let Some(env_name) = target_env
            && let Some(val) = config
                .environments
                .get(env_name)
                .and_then(|vars| vars.get(key))
            && !val.is_empty()
        {
            out.push(val.clone());
        }
        if let Some(val) = config.shared.get(key)
            && !val.is_empty()
        {
            out.push(val.clone());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Generates an RFC 4122 version 4 UUID string using OS-seeded standard library entropy.
#[must_use]
pub fn generate_uuid_v4() -> String {
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&next_random_u64().to_be_bytes());
    bytes[8..].copy_from_slice(&next_random_u64().to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

/// Returns the current UTC timestamp formatted as ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
#[must_use]
pub fn current_iso8601_utc() -> String {
    format_unix_secs_iso8601(current_unix_secs())
}

/// Formats a Unix epoch timestamp in seconds into UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
#[must_use]
pub fn format_unix_secs_iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn next_random_u64() -> u64 {
    let seq = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let state = RandomState::new();
    let mut hasher = state.build_hasher();
    seq.hash(&mut hasher);
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    hasher.finish()
}

fn generate_random_int(min: i64, max: i64) -> i64 {
    let (low, high) = if min <= max { (min, max) } else { (max, min) };
    let span = high.abs_diff(low);
    if span == u64::MAX {
        return next_random_u64() as i64;
    }
    let offset = next_random_u64() % (span + 1);
    low.wrapping_add_unsigned(offset)
}

fn apply_env_layer(
    raw_json: &str,
    is_private: bool,
    config: &mut HttpEnvConfig,
    secret_set: &mut BTreeSet<String>,
) -> DcResult<()> {
    let parsed: Value = serde_json::from_str(raw_json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid environment JSON: {err}"),
        )
    })?;

    let Value::Object(top_map) = parsed else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Environment JSON root must be an object",
        ));
    };

    for (env_name, env_val) in top_map {
        let Value::Object(vars_map) = env_val else {
            continue;
        };

        let target = if env_name == "$shared" {
            &mut config.shared
        } else {
            config.environments.entry(env_name).or_default()
        };

        for (var_key, var_val) in vars_map {
            let string_val = json_value_to_string(&var_val);
            target.insert(var_key.clone(), string_val);
            if is_private {
                secret_set.insert(var_key);
            }
        }
    }

    Ok(())
}

fn unquote_dotenv_value(raw: &str) -> String {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        let inner = &raw[1..raw.len() - 1];
        inner
            .replace("\\n", "\n")
            .replace("\\r", "\r")
            .replace("\\t", "\t")
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        raw[1..raw.len() - 1].to_owned()
    } else {
        raw.to_owned()
    }
}

fn interpolate_single_pass(input: &str, ctx: &VariableContext<'_>) -> (String, bool, Vec<String>) {
    let mut out = String::with_capacity(input.len());
    let mut changed = false;
    let mut unresolved = Vec::new();
    let mut cursor = 0;

    while let Some(rel_start) = input[cursor..].find("{{") {
        let start = cursor + rel_start;
        out.push_str(&input[cursor..start]);

        let after_open = start + 2;
        if let Some(rel_end) = input[after_open..].find("}}") {
            let end = after_open + rel_end;
            let expr = input[after_open..end].trim();

            if let Some(value) = resolve_expression(expr, ctx) {
                if value != input[start..end + 2] {
                    changed = true;
                }
                out.push_str(&value);
            } else {
                unresolved.push(expr.to_owned());
                out.push_str(&input[start..end + 2]);
            }
            cursor = end + 2;
        } else {
            out.push_str(&input[start..]);
            return (out, changed, unresolved);
        }
    }

    out.push_str(&input[cursor..]);
    (out, changed, unresolved)
}

fn resolve_expression(expr: &str, ctx: &VariableContext<'_>) -> Option<String> {
    if expr.is_empty() {
        return None;
    }

    // 1. Dynamic system variables (`{{$...}}`).
    if let Some(sys) = expr.strip_prefix('$') {
        return resolve_system_variable(sys.trim(), ctx);
    }

    // 2. Response chaining (`{{requestName.response.body...}}` or `.headers...` or `.status`).
    if let Some(chained) = resolve_response_chain(expr, ctx.responses) {
        return Some(chained);
    }

    // 3. Explicit per-run overrides.
    if let Some(val) = ctx.extra_variables.get(expr) {
        return Some(val.clone());
    }

    // 4. Active environment variables.
    if let Some(env_name) = ctx.active_environment
        && let Some(env_vars) = ctx.env_config.environments.get(env_name)
        && let Some(val) = env_vars.get(expr)
    {
        return Some(val.clone());
    }

    // 5. File-level `@var = ...` variables.
    if let Some(val) = ctx.file_variables.get(expr) {
        return Some(val.clone());
    }

    // 6. `$shared` environment fallback.
    if let Some(val) = ctx.env_config.shared.get(expr) {
        return Some(val.clone());
    }

    None
}

fn resolve_system_variable(sys: &str, ctx: &VariableContext<'_>) -> Option<String> {
    let mut parts = sys.split_whitespace();
    let name = parts.next()?;

    match name {
        "uuid" | "guid" => Some(generate_uuid_v4()),
        "timestamp" => {
            let now = current_unix_secs() as i64;
            let offset_secs = match (parts.next(), parts.next()) {
                (Some(num_str), Some(unit)) => {
                    let count = num_str.parse::<i64>().ok()?;
                    let mult = match unit {
                        "s" | "sec" | "second" | "seconds" => 1_i64,
                        "m" | "min" | "minute" | "minutes" => 60,
                        "h" | "hour" | "hours" => 3_600,
                        "d" | "day" | "days" => 86_400,
                        _ => return None,
                    };
                    count.saturating_mul(mult)
                }
                _ => 0,
            };
            Some(now.saturating_add(offset_secs).to_string())
        }
        "isoTimestamp" => Some(current_iso8601_utc()),
        "randomInt" => {
            let min = parts.next().and_then(|s| s.parse::<i64>().ok());
            let max = parts.next().and_then(|s| s.parse::<i64>().ok());
            match (min, max) {
                (Some(a), Some(b)) => Some(generate_random_int(a, b).to_string()),
                (Some(a), None) => Some(generate_random_int(0, a).to_string()),
                _ => Some(generate_random_int(0, 1_000).to_string()),
            }
        }
        "dotenv" => {
            let key = parts.next()?;
            ctx.dotenv.get(key).cloned()
        }
        "processEnv" => {
            let key = parts.next()?;
            std::env::var(key).ok()
        }
        _ => None,
    }
}

fn resolve_response_chain(
    expr: &str,
    responses: &BTreeMap<String, HttpResponseData>,
) -> Option<String> {
    let (req_name, after_response) = expr.split_once(".response.")?;
    let response = responses.get(req_name)?;

    if after_response == "status" {
        return Some(response.status.to_string());
    }

    if let Some(header_name) = after_response.strip_prefix("headers.") {
        return response
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(header_name.trim()))
            .map(|h| h.value.clone());
    }

    if after_response == "body" || after_response == "body.*" {
        return Some(response.body.clone());
    }

    if let Some(body_path) = after_response.strip_prefix("body.") {
        let json: Value = serde_json::from_str(&response.body).ok()?;
        let found = resolve_json_path(&json, body_path)?;
        return Some(json_value_to_string(&found));
    }

    None
}

#[derive(Debug, PartialEq, Eq)]
enum PathSegment {
    Key(String),
    Index(usize),
}

fn parse_json_path_segments(path: &str) -> Option<Vec<PathSegment>> {
    let mut segments = Vec::new();
    let chars: Vec<char> = path.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        match chars[i] {
            '.' => {
                i += 1;
            }
            '[' => {
                i += 1;
                if i >= chars.len() {
                    return None;
                }
                if chars[i] == '\'' || chars[i] == '"' {
                    let quote = chars[i];
                    i += 1;
                    let mut key = String::new();
                    while i < chars.len() && chars[i] != quote {
                        key.push(chars[i]);
                        i += 1;
                    }
                    if i >= chars.len() || chars[i] != quote {
                        return None;
                    }
                    i += 1; // skip closing quote
                    if i >= chars.len() || chars[i] != ']' {
                        return None;
                    }
                    i += 1; // skip ']'
                    segments.push(PathSegment::Key(key));
                } else {
                    let mut num_str = String::new();
                    while i < chars.len() && chars[i] != ']' {
                        num_str.push(chars[i]);
                        i += 1;
                    }
                    if i >= chars.len() || chars[i] != ']' {
                        return None;
                    }
                    i += 1; // skip ']'
                    let idx = num_str.trim().parse::<usize>().ok()?;
                    segments.push(PathSegment::Index(idx));
                }
            }
            _ => {
                let mut key = String::new();
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    key.push(chars[i]);
                    i += 1;
                }
                if !key.is_empty() {
                    segments.push(PathSegment::Key(key));
                }
            }
        }
    }

    Some(segments)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::HttpTimingBreakdown;
    use tempfile::TempDir;

    fn sample_response(body: &str) -> HttpResponseData {
        HttpResponseData {
            status: 200,
            status_text: "OK".to_owned(),
            http_version: "HTTP/1.1".to_owned(),
            final_url: "http://localhost:3000/login".to_owned(),
            headers: vec![HttpHeader::new("X-Request-Id", "req-99")],
            cookies: Vec::new(),
            body: body.to_owned(),
            content_type: Some("application/json".to_owned()),
            is_json: true,
            is_binary: false,
            headers_size_bytes: 20,
            body_size_bytes: body.len() as u64,
            total_size_bytes: 20 + body.len() as u64,
            redirect_count: 0,
            timing: HttpTimingBreakdown::default(),
            assertions: Vec::new(),
            saved_output_path: None,
            raw_body_bytes: None,
        }
    }

    #[test]
    fn loads_and_merges_public_and_private_env_files() {
        let dir = TempDir::new().expect("temp dir");
        std::fs::write(
            dir.path().join(ENV_FILE_NAME),
            r#"{
                "$shared": { "apiVersion": "v2" },
                "dev": { "host": "http://localhost:3000", "port": 3000, "token": "placeholder" }
            }"#,
        )
        .expect("write public env");
        std::fs::write(
            dir.path().join(PRIVATE_ENV_FILE_NAME),
            r#"{
                "dev": { "token": "real-secret-token-123" }
            }"#,
        )
        .expect("write private env");

        let config = load_env_config(dir.path()).expect("load env");
        assert_eq!(
            config.shared.get("apiVersion").map(String::as_str),
            Some("v2")
        );
        let dev = config.environments.get("dev").expect("dev env");
        assert_eq!(
            dev.get("host").map(String::as_str),
            Some("http://localhost:3000")
        );
        assert_eq!(dev.get("port").map(String::as_str), Some("3000"));
        assert_eq!(
            dev.get("token").map(String::as_str),
            Some("real-secret-token-123")
        );
        assert_eq!(config.secret_keys, vec!["token"]);

        // Saving public env config must never leak private secret keys.
        let save_dir = TempDir::new().expect("save temp dir");
        save_env_config(save_dir.path(), &config).expect("save public env");
        let written = std::fs::read_to_string(save_dir.path().join(ENV_FILE_NAME)).expect("read");
        assert!(!written.contains("real-secret-token-123"));
        assert!(written.contains("http://localhost:3000"));
    }

    #[test]
    fn interpolates_vars_system_vars_dotenv_and_response_chaining() {
        let config = parse_env_json(
            Some(r#"{"$shared":{"ver":"v1"},"dev":{"host":"http://127.0.0.1:4000"}}"#),
            None,
        )
        .expect("parse env");

        let mut file_vars = BTreeMap::new();
        file_vars.insert("baseUrl".to_owned(), "{{host}}/api/{{ver}}".to_owned());

        let extra_vars = BTreeMap::new();
        let mut responses = BTreeMap::new();
        responses.insert(
            "login".to_owned(),
            sample_response(
                r#"{"accessToken":"jwt-abc","users":[{"id":7,"name":"Ada"},{"id":9,"name":"Grace"}]}"#,
            ),
        );

        let dotenv = parse_dotenv("# comment\nAPI_KEY=\"dotenv-secret\"\nEMPTY=\n");
        let ctx = VariableContext::new(&config, Some("dev"), &file_vars, &extra_vars, &responses)
            .with_dotenv(dotenv);

        assert_eq!(
            interpolate_template(
                "{{baseUrl}}/users/{{login.response.body.users[1].id}}",
                &ctx
            ),
            "http://127.0.0.1:4000/api/v1/users/9"
        );
        assert_eq!(
            interpolate_template("Bearer {{login.response.body.accessToken}}", &ctx),
            "Bearer jwt-abc"
        );
        assert_eq!(
            interpolate_template("{{login.response.body.$.users.0.name}}", &ctx),
            "Ada"
        );
        assert_eq!(
            interpolate_template("{{login.response.headers.x-request-id}}", &ctx),
            "req-99"
        );
        assert_eq!(
            interpolate_template("{{login.response.status}}", &ctx),
            "200"
        );
        assert_eq!(
            interpolate_template("{{$dotenv API_KEY}}", &ctx),
            "dotenv-secret"
        );

        let uuid = interpolate_template("{{$uuid}}", &ctx);
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4");

        let ts: u64 = interpolate_template("{{$timestamp}}", &ctx)
            .parse()
            .expect("numeric timestamp");
        assert!(ts > 1_700_000_000);

        let iso = interpolate_template("{{$isoTimestamp}}", &ctx);
        assert!(iso.ends_with('Z'));
        assert_eq!(iso.len(), 20);

        let rnd: i64 = interpolate_template("{{$randomInt 10 20}}", &ctx)
            .parse()
            .expect("randomInt");
        assert!((10..=20).contains(&rnd));

        // Unresolved placeholders stay intact without looping.
        let detailed = interpolate_detailed("hello {{missingVar}}", &ctx);
        assert_eq!(detailed.resolved, "hello {{missingVar}}");
        assert_eq!(detailed.unresolved, vec!["missingVar"]);
    }

    #[test]
    fn formats_known_iso8601_dates_including_leap_day() {
        assert_eq!(format_unix_secs_iso8601(0), "1970-01-01T00:00:00Z");
        // 2024-02-29T12:34:56Z
        assert_eq!(
            format_unix_secs_iso8601(1_709_210_096),
            "2024-02-29T12:34:56Z"
        );
    }

    #[test]
    fn redacts_authorization_cookies_and_private_secret_values() {
        let headers = vec![
            HttpHeader::new("Authorization", "Bearer top-secret-jwt"),
            HttpHeader::new("Cookie", "sid=abc123; prefs=dark"),
            HttpHeader::new("Set-Cookie", "session=xyz987; Path=/; HttpOnly; Secure"),
            HttpHeader::new("X-Api-Key", "sk-live-123456"),
            HttpHeader::new("X-Custom", "contains-my-secret-value-here"),
        ];
        let secrets = vec!["my-secret-value".to_owned()];

        let redacted = redact_headers(&headers, &secrets);
        assert_eq!(redacted[0].value, "Bearer [REDACTED]");
        assert_eq!(redacted[1].value, "sid=[REDACTED]; prefs=[REDACTED]");
        assert_eq!(
            redacted[2].value,
            "session=[REDACTED]; Path=/; HttpOnly; Secure"
        );
        assert_eq!(redacted[3].value, "[REDACTED]");
        assert_eq!(redacted[4].value, "contains-[REDACTED]-here");
    }
}
