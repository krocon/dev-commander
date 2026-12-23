//! Stateful and stateless native Rust HTTP/1.1, HTTP/2, and HTTPS client,
//! post-response assertion evaluator, and redacted persistent history store.

mod assertions;
mod history;
#[cfg(test)]
mod tests;
mod transport;

pub use assertions::evaluate_assertions;
pub use history::{HISTORY_FILE_NAME, HttpHistoryStore, build_redacted_history_entry};
pub use transport::{
    HttpCookieJar, new_cookie_jar, parse_set_cookie, send_http_request, send_http_request_with_jar,
};

use crate::env::{
    VariableContext, collect_secret_values, interpolate_request, interpolate_template, load_dotenv,
};
use crate::models::{
    HttpDocument, HttpEnvConfig, HttpExecutionOptions, HttpRequestBlock, HttpResponseData,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use reqwest::cookie::Jar;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Stateful native Rust HTTP/1.1, HTTP/2 & HTTPS (`rustls`) client maintaining chained responses,
/// a persistent cookie jar across requests, and optional redacted history.
#[derive(Debug)]
pub struct HttpClient {
    responses: BTreeMap<String, HttpResponseData>,
    history_store: Option<HttpHistoryStore>,
    cookie_jar: Arc<Jar>,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    /// Creates a new `HttpClient` without persistent history storage.
    #[must_use]
    pub fn new() -> Self {
        Self {
            responses: BTreeMap::new(),
            history_store: None,
            cookie_jar: Arc::new(Jar::default()),
        }
    }

    /// Attaches a persistent `HttpHistoryStore` for automatic redacted history recording.
    #[must_use]
    pub fn with_history(mut self, store: HttpHistoryStore) -> Self {
        self.history_store = Some(store);
        self
    }

    /// Returns the shared cookie jar used across requests on this client instance.
    #[must_use]
    pub fn cookie_jar(&self) -> Arc<Jar> {
        Arc::clone(&self.cookie_jar)
    }

    /// Resets the persistent cookie jar.
    pub fn clear_cookies(&mut self) {
        self.cookie_jar = Arc::new(Jar::default());
    }

    /// Stores a named response for downstream `{{name.response.body...}}` chaining.
    pub fn record_response(&mut self, name: impl Into<String>, response: HttpResponseData) {
        self.responses.insert(name.into(), response);
    }

    /// Returns all recorded named responses available for chaining.
    #[must_use]
    pub fn responses(&self) -> &BTreeMap<String, HttpResponseData> {
        &self.responses
    }

    /// Clears all recorded in-memory responses.
    pub fn clear_responses(&mut self) {
        self.responses.clear();
    }

    /// Executes a single `HttpRequestBlock` by index from a parsed `HttpDocument`.
    pub async fn execute_document_request(
        &mut self,
        doc: &HttpDocument,
        request_index: usize,
        env_config: &HttpEnvConfig,
        options: &HttpExecutionOptions,
    ) -> DcResult<HttpResponseData> {
        let req = doc.requests.get(request_index).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "Request index {request_index} out of range (document has {} requests)",
                    doc.requests.len()
                ),
            )
        })?;
        self.execute_request(req, &doc.variables, env_config, options)
            .await
    }

    /// Interpolates variables/chaining, executes the request via native `reqwest`/`rustls`,
    /// evaluates assertions, writes any `>>` output file losslessly (preserving binary bytes),
    /// caches named responses, and records redacted history.
    pub async fn execute_request(
        &mut self,
        request: &HttpRequestBlock,
        document_vars: &BTreeMap<String, String>,
        env_config: &HttpEnvConfig,
        options: &HttpExecutionOptions,
    ) -> DcResult<HttpResponseData> {
        let active_env = options
            .environment
            .as_deref()
            .or(env_config.active_environment.as_deref());

        let dotenv = if let Some(base_dir) = &options.base_dir {
            let dir = PathBuf::from(base_dir);
            tokio::task::spawn_blocking(move || load_dotenv(&dir))
                .await
                .map_err(|err| {
                    DcError::new(
                        DcErrorCode::Internal,
                        format!("Failed to join dotenv task: {err}"),
                    )
                })??
        } else {
            BTreeMap::new()
        };

        let ctx = VariableContext::new(
            env_config,
            active_env,
            document_vars,
            &options.extra_variables,
            &self.responses,
        )
        .with_dotenv(dotenv);

        let mut resolved = interpolate_request(request, &ctx);

        // Load external body file (`< ./payload.json` or `<@ ./payload.json`) confined to base_dir.
        if let Some(body_file) = &resolved.body_file {
            let file_path =
                resolve_confined_directive_path(body_file, options.base_dir.as_deref())?;
            let path_clone = file_path.clone();
            let raw_body = tokio::task::spawn_blocking(move || {
                std::fs::read_to_string(&path_clone)
                    .map_err(|err| DcError::from_io(err, &path_clone))
            })
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to join body file read task: {err}"),
                )
            })??;

            resolved.body = Some(if resolved.body_file_interpolate {
                interpolate_template(&raw_body, &ctx)
            } else {
                raw_body
            });
        }

        let mut response =
            send_http_request_with_jar(&resolved, options, Some(Arc::clone(&self.cookie_jar)))
                .await?;

        // Evaluate combined assertions from request directives and execution options.
        let mut all_assertions = resolved.assertions.clone();
        all_assertions.extend(options.assertions.iter().cloned());
        if !all_assertions.is_empty() {
            response.assertions = evaluate_assertions(&response, &all_assertions);
        }

        // Handle output file directive (`>> ./out.bin` / `>>! ./out.bin`) using lossless raw bytes.
        if let Some(output_file) = &resolved.output_file {
            let target = resolve_confined_directive_path(output_file, options.base_dir.as_deref())?;
            let overwrite = resolved.output_overwrite;
            let body_bytes = response
                .raw_body_bytes
                .clone()
                .unwrap_or_else(|| response.body.as_bytes().to_vec());
            let written_path = tokio::task::spawn_blocking(move || {
                write_output_file(&target, &body_bytes, overwrite)
            })
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to join output file write task: {err}"),
                )
            })??;
            response.saved_output_path = Some(written_path.to_string_lossy().into_owned());
        }

        if let Some(name) = &resolved.name {
            self.responses.insert(name.clone(), response.clone());
        }

        if let Some(store) = &self.history_store {
            let secrets = collect_secret_values(env_config, active_env);
            let store_clone = store.clone();
            let req_clone = resolved.clone();
            let resp_clone = response.clone();
            let env_owned = active_env.map(str::to_owned);
            tokio::task::spawn_blocking(move || {
                store_clone.record(&req_clone, &resp_clone, env_owned.as_deref(), &secrets)
            })
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to join history write task: {err}"),
                )
            })??;
        }

        Ok(response)
    }
}

fn resolve_confined_directive_path(raw: &str, base_dir: Option<&str>) -> DcResult<PathBuf> {
    let root = match base_dir {
        Some(base) if !base.trim().is_empty() => PathBuf::from(base),
        _ => std::env::current_dir().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidPath,
                format!("Unable to resolve base directory for file directive: {err}"),
            )
        })?,
    };
    dc_core::resolve_confined_path(&root, Path::new(raw))
}

fn write_output_file(target: &Path, bytes: &[u8], overwrite: bool) -> DcResult<PathBuf> {
    let final_path = if overwrite || !target.exists() {
        target.to_path_buf()
    } else {
        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        let stem = target
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("response");
        let ext = target.extension().and_then(|e| e.to_str());
        let mut idx = 1usize;
        loop {
            let candidate_name = match ext {
                Some(e) => format!("{stem}-{idx}.{e}"),
                None => format!("{stem}-{idx}"),
            };
            let candidate = parent.join(candidate_name);
            if !candidate.exists() {
                break candidate;
            }
            idx += 1;
        }
    };

    atomic_write_bytes(&final_path, bytes)?;
    Ok(final_path)
}
