use crate::diagnostics::{LogLevel, RotatingLogger};
use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_bytes;
use crate::security::redact_secrets_in_text;
use crate::updater::ReleaseSettings;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

pub const CRASH_REPORTS_DIR_NAME: &str = "crash-reports";
pub const CRASH_EXPORTS_DIR_NAME: &str = "exports";
pub const MAX_CRASH_REPORTS: usize = 50;
pub const MAX_SINGLE_REPORT_BYTES: usize = 128 * 1024;
const MAX_FIELD_CHARS: usize = 16_384;

static CRASH_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CrashReportSource {
    RustPanic,
    WebViewError,
    UnhandledRejection,
    BackendError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WebViewCrashInput {
    pub source: CrashReportSource,
    pub message: String,
    #[serde(default)]
    pub stack: String,
    #[serde(default)]
    pub context: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportRecord {
    pub id: String,
    pub created_at_ms: u64,
    pub source: CrashReportSource,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub summary: String,
    pub stack_trace: String,
    pub context: String,
    pub redaction_count: u32,
    pub exported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportSummary {
    pub id: String,
    pub created_at_ms: u64,
    pub source: CrashReportSource,
    pub app_version: String,
    pub summary: String,
    pub redaction_count: u32,
    pub exported: bool,
}

impl From<&CrashReportRecord> for CrashReportSummary {
    fn from(rec: &CrashReportRecord) -> Self {
        Self {
            id: rec.id.clone(),
            created_at_ms: rec.created_at_ms,
            source: rec.source,
            app_version: rec.app_version.clone(),
            summary: rec.summary.clone(),
            redaction_count: rec.redaction_count,
            exported: rec.exported,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportPreview {
    pub summary: CrashReportSummary,
    pub scrubbed_json: String,
    pub scrubbed_fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportExportResult {
    pub report_id: String,
    pub export_path: String,
    pub byte_length: u64,
    pub scrubbed_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportSubmitResult {
    pub report_id: String,
    pub endpoint: String,
    pub http_status: u16,
    pub byte_length: u64,
    pub scrubbed_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrubResult {
    pub text: String,
    pub redactions: u32,
}

struct ScrubRegexes {
    fenced_code: Regex,
    code_kv: Regex,
    pem_block: Regex,
    unix_home: Regex,
    win_home: Regex,
    extra_secrets: Regex,
    kv_secrets: Regex,
}

fn scrub_regexes() -> Option<&'static ScrubRegexes> {
    static CACHE: OnceLock<Option<ScrubRegexes>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            Some(ScrubRegexes {
                fenced_code: Regex::new(r"(?s)```.*?```").ok()?,
                code_kv: Regex::new(
                    r"(?i)\b(sourceCode|bufferContent|fileContent|codeSnippet)\s*[:=]\s*[^\n]+",
                )
                .ok()?,
                pem_block: Regex::new(
                    r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
                )
                .ok()?,
                unix_home: Regex::new(r"(/(?:Users|home)/[A-Za-z0-9._-]+)").ok()?,
                win_home: Regex::new(r"([A-Za-z]:[/\\]Users[/\\][A-Za-z0-9._-]+)").ok()?,
                extra_secrets: Regex::new(
                    r"(?i)(?:Bearer\s+[A-Za-z0-9._~+/=-]{8,}|Basic\s+[A-Za-z0-9+/=]{8,}|sk-(?:proj-|ant-)?[A-Za-z0-9_-]{12,}|ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|AIza[0-9A-Za-z_-]{20,}|AKIA[0-9A-Z]{16}|xox[baprs]-[0-9A-Za-z-]{10,})",
                )
                .ok()?,
                kv_secrets: Regex::new(
                    r#"(?i)\b(password|passwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|refresh[_-]?token|private[_-]?key)\s*[:=]\s*[^\s,;'"&)}\]]+"#,
                )
                .ok()?,
            })
        })
        .as_ref()
}

fn replace_literal_count(input: &str, needle: &str, replacement: &str) -> (String, u32) {
    if needle.is_empty() || !input.contains(needle) {
        return (input.to_string(), 0);
    }
    let count = input.matches(needle).count() as u32;
    (input.replace(needle, replacement), count)
}

fn replace_regex_count(input: &str, regex: &Regex, replacement: &str) -> (String, u32) {
    let count = regex.find_iter(input).count() as u32;
    if count == 0 {
        return (input.to_string(), 0);
    }
    (regex.replace_all(input, replacement).into_owned(), count)
}

/// Strictly scrubs user home paths, workspace paths, usernames, secrets/API keys,
/// and code blocks/snippets from crash report text before persisting or exporting.
pub fn scrub_crash_text(raw: &str, workspace_roots: &[&str]) -> ScrubResult {
    let env_home = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok());
    let env_user = std::env::var("USER")
        .ok()
        .or_else(|| std::env::var("USERNAME").ok());
    scrub_crash_text_with_context(
        raw,
        workspace_roots,
        env_home.as_deref(),
        env_user.as_deref(),
    )
}

/// Deterministic scrubbing helper accepting explicit home/username values for testing.
pub fn scrub_crash_text_with_context(
    raw: &str,
    workspace_roots: &[&str],
    home_dir: Option<&str>,
    username: Option<&str>,
) -> ScrubResult {
    let mut text = raw.to_string();
    let mut redactions: u32 = 0;

    if let Some(rx) = scrub_regexes() {
        let (next, n) = replace_regex_count(&text, &rx.fenced_code, "[CODE_REDACTED]");
        text = next;
        redactions = redactions.saturating_add(n);

        let (next, n) = replace_regex_count(&text, &rx.code_kv, "$1=[CODE_REDACTED]");
        text = next;
        redactions = redactions.saturating_add(n);

        let (next, n) = replace_regex_count(&text, &rx.pem_block, "[REDACTED_PRIVATE_KEY]");
        text = next;
        redactions = redactions.saturating_add(n);
    }

    // 1. Scrub explicit workspace roots (longest first to avoid partial prefix matches).
    let mut sorted_roots: Vec<String> = workspace_roots
        .iter()
        .map(|r| r.trim().trim_end_matches(['/', '\\']).to_string())
        .filter(|r| !r.is_empty())
        .collect();
    sorted_roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
    for root in &sorted_roots {
        let (next, n) = replace_literal_count(&text, root, "<WORKSPACE>");
        text = next;
        redactions = redactions.saturating_add(n);

        let alt = if root.contains('\\') {
            root.replace('\\', "/")
        } else {
            root.replace('/', "\\")
        };
        if alt != *root {
            let (next, n) = replace_literal_count(&text, &alt, "<WORKSPACE>");
            text = next;
            redactions = redactions.saturating_add(n);
        }
    }

    // 2. Scrub explicit home directory from environment.
    if let Some(home) = home_dir
        .map(|h| h.trim().trim_end_matches(['/', '\\']))
        .filter(|h| !h.is_empty())
    {
        let (next, n) = replace_literal_count(&text, home, "<HOME>");
        text = next;
        redactions = redactions.saturating_add(n);

        let alt = if home.contains('\\') {
            home.replace('\\', "/")
        } else {
            home.replace('/', "\\")
        };
        if alt != home {
            let (next, n) = replace_literal_count(&text, &alt, "<HOME>");
            text = next;
            redactions = redactions.saturating_add(n);
        }
    }

    // 3. Scrub generic Unix and Windows home directory patterns.
    if let Some(rx) = scrub_regexes() {
        let (next, n) = replace_regex_count(&text, &rx.unix_home, "<HOME>");
        text = next;
        redactions = redactions.saturating_add(n);

        let (next, n) = replace_regex_count(&text, &rx.win_home, "<HOME>");
        text = next;
        redactions = redactions.saturating_add(n);
    }

    // 4. Scrub OS username occurrences (when non-trivial, >= 3 chars).
    if let Some(user) = username.map(str::trim).filter(|u| u.len() >= 3)
        && let Ok(user_rx) = Regex::new(&format!(r"\b{}\b", regex::escape(user)))
    {
        let (next, n) = replace_regex_count(&text, &user_rx, "<USER>");
        text = next;
        redactions = redactions.saturating_add(n);
    }

    // 5. Scrub API keys, tokens, credentials, and security scanner patterns.
    if let Some(rx) = scrub_regexes() {
        let (next, n) = replace_regex_count(&text, &rx.extra_secrets, "[REDACTED]");
        text = next;
        redactions = redactions.saturating_add(n);

        let (next, n) = replace_regex_count(&text, &rx.kv_secrets, "$1=[REDACTED]");
        text = next;
        redactions = redactions.saturating_add(n);
    }

    let after_core = redact_secrets_in_text(&text);
    if after_core != text {
        redactions = redactions.saturating_add(1);
        text = after_core;
    }

    // 6. Enforce bounded field size.
    if text.chars().count() > MAX_FIELD_CHARS {
        text = text.chars().take(MAX_FIELD_CHARS).collect::<String>();
        text.push_str("\n...[truncated]");
    }

    ScrubResult { text, redactions }
}

fn validate_report_id(id: &str) -> DcResult<&str> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Invalid crash report identifier",
        ));
    }
    Ok(trimmed)
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Manages scrubbed local crash reports under `<app_config_dir>/crash-reports/` with
/// atomic writes, strict size/count rotation, and mirrored entries in `RotatingLogger`.
pub struct CrashReportStore {
    config_dir: PathBuf,
    reports_dir: PathBuf,
    exports_dir: PathBuf,
    max_reports: usize,
}

impl CrashReportStore {
    pub fn new(config_dir: &Path) -> Self {
        Self::with_max_reports(config_dir, MAX_CRASH_REPORTS)
    }

    pub fn with_max_reports(config_dir: &Path, max_reports: usize) -> Self {
        let reports_dir = config_dir.join(CRASH_REPORTS_DIR_NAME);
        let exports_dir = reports_dir.join(CRASH_EXPORTS_DIR_NAME);
        Self {
            config_dir: config_dir.to_path_buf(),
            reports_dir,
            exports_dir,
            max_reports: max_reports.max(1),
        }
    }

    pub fn reports_dir(&self) -> &Path {
        &self.reports_dir
    }

    pub fn exports_dir(&self) -> &Path {
        &self.exports_dir
    }

    /// Scrubs, atomically persists, rotates, and logs a crash report into the Error Logging Center.
    pub fn record_crash(
        &self,
        source: CrashReportSource,
        summary_raw: &str,
        stack_raw: &str,
        context_raw: &str,
        workspace_roots: &[&str],
    ) -> DcResult<CrashReportRecord> {
        let summary_scrub = scrub_crash_text(summary_raw, workspace_roots);
        let stack_scrub = scrub_crash_text(stack_raw, workspace_roots);
        let context_scrub = scrub_crash_text(context_raw, workspace_roots);

        let now_ms = current_epoch_ms();
        let seq = CRASH_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("crash-{now_ms}-{seq}");

        let mut record = CrashReportRecord {
            id: id.clone(),
            created_at_ms: now_ms,
            source,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            summary: if summary_scrub.text.trim().is_empty() {
                "Unhandled error".to_string()
            } else {
                summary_scrub.text
            },
            stack_trace: stack_scrub.text,
            context: context_scrub.text,
            redaction_count: summary_scrub
                .redactions
                .saturating_add(stack_scrub.redactions)
                .saturating_add(context_scrub.redactions),
            exported: false,
        };

        let mut encoded = serde_json::to_vec_pretty(&record).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize crash report: {err}"),
            )
        })?;
        if encoded.len() > MAX_SINGLE_REPORT_BYTES {
            record.stack_trace = record.stack_trace.chars().take(4096).collect();
            record.context = record.context.chars().take(1024).collect();
            encoded = serde_json::to_vec_pretty(&record).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to serialize truncated crash report: {err}"),
                )
            })?;
        }

        std::fs::create_dir_all(&self.reports_dir)
            .map_err(|err| DcError::from_io(err, &self.reports_dir))?;
        let target_path = self.reports_dir.join(format!("{id}.json"));
        atomic_write_bytes(&target_path, &encoded)?;
        self.rotate_if_needed()?;

        // Mirror scrubbed summary into the rotating Error Logging Center (`logs/dev-commander.log`).
        let logger = RotatingLogger::new(&self.config_dir, 2 * 1024 * 1024, 5);
        let log_line = format!("[{id}] ({:?}) {}", record.source, record.summary);
        let _ = logger.log(LogLevel::Error, "core", &log_line);

        Ok(record)
    }

    fn rotate_if_needed(&self) -> DcResult<()> {
        if !self.reports_dir.is_dir() {
            return Ok(());
        }
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.reports_dir)
            .map_err(|err| DcError::from_io(err, &self.reports_dir))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                path.is_file()
                    && path.extension().and_then(|e| e.to_str()) == Some("json")
                    && path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|name| name.starts_with("crash-"))
            })
            .collect();

        if files.len() <= self.max_reports {
            return Ok(());
        }

        // Lexicographical sort on `crash-<epoch_ms>-<seq>.json` orders oldest first.
        files.sort();
        let excess = files.len() - self.max_reports;
        for old_path in files.into_iter().take(excess) {
            let _ = std::fs::remove_file(old_path);
        }
        Ok(())
    }

    pub fn list_summaries(&self) -> DcResult<Vec<CrashReportSummary>> {
        if !self.reports_dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut records = Vec::new();
        for entry in std::fs::read_dir(&self.reports_dir)
            .map_err(|err| DcError::from_io(err, &self.reports_dir))?
        {
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path)
                && let Ok(record) = serde_json::from_str::<CrashReportRecord>(&raw)
            {
                records.push(record);
            }
        }
        records.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(records.iter().map(CrashReportSummary::from).collect())
    }

    pub fn load_record(&self, report_id: &str) -> DcResult<CrashReportRecord> {
        let valid_id = validate_report_id(report_id)?;
        let path = self.reports_dir.join(format!("{valid_id}.json"));
        if !path.is_file() {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Crash report '{valid_id}' was not found"),
            ));
        }
        let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
        serde_json::from_str::<CrashReportRecord>(&raw).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to parse crash report '{valid_id}': {err}"),
            )
        })
    }

    /// Builds an exact preview of the scrubbed JSON payload before user export/submission.
    pub fn preview_report(&self, report_id: &str) -> DcResult<CrashReportPreview> {
        let record = self.load_record(report_id)?;
        let scrubbed_json = serde_json::to_string_pretty(&record).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to format crash report preview: {err}"),
            )
        })?;
        Ok(CrashReportPreview {
            summary: CrashReportSummary::from(&record),
            scrubbed_json,
            scrubbed_fields: vec![
                "Home directories (<HOME>)".to_string(),
                "Workspace paths (<WORKSPACE>)".to_string(),
                "OS usernames (<USER>)".to_string(),
                "API keys, tokens & credentials ([REDACTED])".to_string(),
                "Source code snippets & fenced blocks ([CODE_REDACTED])".to_string(),
            ],
        })
    }

    /// Exports the exact scrubbed JSON report atomically to `destination` (or into
    /// `<app_config_dir>/crash-reports/exports/<id>.json` when `destination` is `None`).
    pub fn export_report(
        &self,
        report_id: &str,
        destination: Option<&Path>,
    ) -> DcResult<CrashReportExportResult> {
        let mut record = self.load_record(report_id)?;
        record.exported = true;
        let scrubbed_json = serde_json::to_string_pretty(&record).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize crash report export: {err}"),
            )
        })?;

        let export_path = match destination {
            Some(path) => path.to_path_buf(),
            None => {
                std::fs::create_dir_all(&self.exports_dir)
                    .map_err(|err| DcError::from_io(err, &self.exports_dir))?;
                self.exports_dir.join(format!("{}.json", record.id))
            }
        };

        atomic_write_bytes(&export_path, scrubbed_json.as_bytes())?;

        // Persist updated `exported = true` flag on the stored report.
        let stored_path = self.reports_dir.join(format!("{}.json", record.id));
        let _ = atomic_write_bytes(&stored_path, scrubbed_json.as_bytes());

        Ok(CrashReportExportResult {
            report_id: record.id,
            export_path: export_path.to_string_lossy().to_string(),
            byte_length: scrubbed_json.len() as u64,
            scrubbed_json,
        })
    }

    pub fn delete_report(&self, report_id: &str) -> DcResult<bool> {
        let valid_id = validate_report_id(report_id)?;
        let path = self.reports_dir.join(format!("{valid_id}.json"));
        if !path.is_file() {
            return Ok(false);
        }
        std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
        Ok(true)
    }

    pub fn mark_exported(&self, report_id: &str) -> DcResult<CrashReportRecord> {
        let mut record = self.load_record(report_id)?;
        record.exported = true;
        let scrubbed_json = serde_json::to_string_pretty(&record).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize crash report: {err}"),
            )
        })?;
        let stored_path = self.reports_dir.join(format!("{}.json", record.id));
        atomic_write_bytes(&stored_path, scrubbed_json.as_bytes())?;
        Ok(record)
    }
}

/// Returns `true` iff `ip` is globally routable (rejects loopback, RFC1918 private,
/// CGNAT, link-local, ULA, unspecified, multicast, documentation, and IPv4-mapped non-public IPs).
pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 198 && (b == 18 || b == 19))
        || a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let seg0 = ip.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || is_ula || is_link_local)
}

/// Validates a crash-report submission endpoint (strictly HTTPS, no embedded credentials;
/// loopback HTTP is permitted only in test/desktop-e2e mode).
pub fn validate_crash_submit_endpoint(raw: &str, allow_loopback_http: bool) -> DcResult<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No crash report endpoint configured; use Export Report as File instead.",
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid crash report endpoint URL: {err}"),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Crash report endpoint URL must not contain embedded credentials",
        ));
    }
    let Some(host) = parsed.host_str() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Crash report endpoint URL is missing a host",
        ));
    };
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http"
            if allow_loopback_http
                && matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]") =>
        {
            Ok(parsed)
        }
        other => Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Crash report endpoint scheme '{other}' is forbidden; HTTPS is required"),
        )),
    }
}

/// Submits an already-scrubbed local crash report to the user's configured HTTPS endpoint.
/// Enforces: opt-in enabled, explicit preview confirmation, HTTPS-only, zero redirects, and
/// public-IP SSRF validation (with loopback allowed only in test mode).
pub async fn submit_scrubbed_crash_report(
    config_dir: &Path,
    report_id: &str,
    settings: &ReleaseSettings,
    confirmed: bool,
    allow_loopback_http: bool,
) -> DcResult<CrashReportSubmitResult> {
    if !settings.crash_reporting_opt_in {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Crash report submission is disabled (opt-in required in Settings > Updates & Privacy).",
        ));
    }
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Crash report submission requires explicit preview confirmation.",
        ));
    }
    let endpoint_raw = settings.crash_report_endpoint.as_deref().unwrap_or("");
    let endpoint_url = validate_crash_submit_endpoint(endpoint_raw, allow_loopback_http)?;

    let host = endpoint_url.host_str().unwrap_or("");
    let port = endpoint_url.port_or_known_default().unwrap_or(443);
    let mut pinned_addrs: Vec<std::net::SocketAddr> = Vec::new();
    if !allow_loopback_http {
        if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
            if !is_public_routable_ip(ip) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Refusing crash report submission to non-public IP '{ip}'"),
                ));
            }
            pinned_addrs.push(std::net::SocketAddr::new(ip, port));
        } else {
            let addrs = tokio::net::lookup_host((host, port)).await.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to resolve crash report endpoint host '{host}': {err}"),
                )
            })?;
            for sock in addrs {
                if !is_public_routable_ip(sock.ip()) {
                    return Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        format!(
                            "Refusing crash report submission: host '{host}' resolved to non-public IP '{}'",
                            sock.ip()
                        ),
                    ));
                }
                pinned_addrs.push(sock);
            }
            if pinned_addrs.is_empty() {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("Crash report endpoint host '{host}' resolved to no addresses"),
                ));
            }
        }
    }

    let cfg_dir_preview = config_dir.to_path_buf();
    let id_for_preview = report_id.to_string();
    let preview = tokio::task::spawn_blocking(move || {
        CrashReportStore::new(&cfg_dir_preview).preview_report(&id_for_preview)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    let mut client_builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("DevCommander/{}", env!("CARGO_PKG_VERSION")));
    if !pinned_addrs.is_empty() {
        // Pin validated public SocketAddrs to prevent DNS-rebinding TOCTOU between lookup and connect.
        client_builder = client_builder.resolve_to_addrs(host, &pinned_addrs);
    }
    let client = client_builder.build().map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to initialize crash submission HTTP client: {err}"),
        )
    })?;

    let response = client
        .post(endpoint_url.clone())
        .header("Content-Type", "application/json")
        .body(preview.scrubbed_json.clone())
        .send()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to submit crash report: {err}"),
            )
        })?;

    let status = response.status();
    if status.is_redirection() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Crash report endpoint attempted HTTP {} redirect (redirects are forbidden)",
                status.as_u16()
            ),
        ));
    }
    if !status.is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Crash report endpoint rejected submission with HTTP {}",
                status.as_u16()
            ),
        ));
    }

    let cfg_dir_mark = config_dir.to_path_buf();
    let id_for_mark = preview.summary.id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        CrashReportStore::new(&cfg_dir_mark).mark_exported(&id_for_mark)
    })
    .await;

    Ok(CrashReportSubmitResult {
        report_id: preview.summary.id,
        endpoint: endpoint_url.to_string(),
        http_status: status.as_u16(),
        byte_length: preview.scrubbed_json.len() as u64,
        scrubbed_json: preview.scrubbed_json,
    })
}
