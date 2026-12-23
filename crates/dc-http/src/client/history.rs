//! Redacted persistent HTTP execution history store.

use crate::env::{current_iso8601_utc, generate_uuid_v4, redact_headers, redact_secret_values};
use crate::models::{HttpHistoryEntry, HttpRequestBlock, HttpResponseData};
use crate::parser::build_effective_url;
use dc_core::{DcResult, atomic_write_json, default_config_dir, read_json_optional};
use std::path::{Path, PathBuf};

/// Default filename for persisted HTTP request history inside the config directory.
pub const HISTORY_FILE_NAME: &str = "http-history.json";

const MAX_HISTORY_ENTRIES: usize = 500;
const MAX_HISTORY_BODY_BYTES: usize = 256 * 1024;

/// Persistent JSON store for redacted HTTP execution history.
#[derive(Debug, Clone)]
pub struct HttpHistoryStore {
    path: PathBuf,
    max_entries: usize,
}

impl HttpHistoryStore {
    /// Creates a history store backed by a specific JSON file path.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            max_entries: MAX_HISTORY_ENTRIES,
        }
    }

    /// Creates a history store using Dev Commander's default config directory.
    #[must_use]
    pub fn default_store() -> Self {
        Self::new(default_config_dir().join(HISTORY_FILE_NAME))
    }

    /// Sets the maximum number of retained entries (newest first).
    #[must_use]
    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = max_entries.max(1);
        self
    }

    /// Returns the backing file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads all persisted history entries (newest first).
    pub fn load(&self) -> DcResult<Vec<HttpHistoryEntry>> {
        Ok(read_json_optional::<Vec<HttpHistoryEntry>>(&self.path)?.unwrap_or_default())
    }

    /// Builds a redacted `HttpHistoryEntry` from a request/response pair and persists it atomically.
    pub fn record(
        &self,
        req: &HttpRequestBlock,
        resp: &HttpResponseData,
        environment: Option<&str>,
        secret_values: &[String],
    ) -> DcResult<HttpHistoryEntry> {
        let entry = build_redacted_history_entry(req, resp, environment, secret_values);
        self.append_entry(entry.clone())?;
        Ok(entry)
    }

    /// Prepends `entry` to the persisted history list, enforcing `max_entries`.
    pub fn append_entry(&self, entry: HttpHistoryEntry) -> DcResult<Vec<HttpHistoryEntry>> {
        let mut entries = self.load()?;
        entries.insert(0, entry);
        entries.truncate(self.max_entries);
        atomic_write_json(&self.path, &entries)?;
        Ok(entries)
    }

    /// Searches persisted entries case-insensitively across method, URL, name, and status.
    pub fn search(&self, query: &str) -> DcResult<Vec<HttpHistoryEntry>> {
        let entries = self.load()?;
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Ok(entries);
        }
        Ok(entries
            .into_iter()
            .filter(|entry| {
                entry.url.to_ascii_lowercase().contains(&needle)
                    || entry.method.as_str().to_ascii_lowercase().contains(&needle)
                    || entry.status.to_string().contains(&needle)
                    || entry
                        .request_name
                        .as_deref()
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
            })
            .collect())
    }

    /// Looks up a single history entry by `id`.
    pub fn get(&self, id: &str) -> DcResult<Option<HttpHistoryEntry>> {
        Ok(self.load()?.into_iter().find(|e| e.id == id))
    }

    /// Deletes a single entry by `id`, returning `true` if one was removed.
    pub fn delete(&self, id: &str) -> DcResult<bool> {
        let mut entries = self.load()?;
        let before = entries.len();
        entries.retain(|e| e.id != id);
        if entries.len() == before {
            return Ok(false);
        }
        atomic_write_json(&self.path, &entries)?;
        Ok(true)
    }

    /// Clears all persisted history entries.
    pub fn clear(&self) -> DcResult<()> {
        let empty: Vec<HttpHistoryEntry> = Vec::new();
        atomic_write_json(&self.path, &empty)
    }
}

/// Builds a redacted `HttpHistoryEntry` suitable for logging or persistence.
#[must_use]
pub fn build_redacted_history_entry(
    req: &HttpRequestBlock,
    resp: &HttpResponseData,
    environment: Option<&str>,
    secret_values: &[String],
) -> HttpHistoryEntry {
    let effective_url = build_effective_url(&req.url, &req.query_params);
    let redacted_url = redact_secret_values(&effective_url, secret_values);
    let redacted_req_headers = redact_headers(&req.headers, secret_values);
    let redacted_resp_headers = redact_headers(&resp.headers, secret_values);
    let redacted_req_body = req.body.as_deref().map(|b| {
        truncate_utf8(
            &redact_secret_values(b, secret_values),
            MAX_HISTORY_BODY_BYTES,
        )
    });
    let redacted_resp_body = truncate_utf8(
        &redact_secret_values(&resp.body, secret_values),
        MAX_HISTORY_BODY_BYTES,
    );

    HttpHistoryEntry {
        id: generate_uuid_v4(),
        timestamp: current_iso8601_utc(),
        request_name: req.name.clone(),
        method: req.method,
        url: redacted_url,
        request_headers: redacted_req_headers,
        request_body: redacted_req_body,
        status: resp.status,
        status_text: resp.status_text.clone(),
        duration_ms: resp.timing.total_ms,
        response_size_bytes: resp.total_size_bytes,
        response_headers: redacted_resp_headers,
        response_body: redacted_resp_body,
        environment: environment.map(str::to_owned),
    }
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
