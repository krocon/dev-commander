//! MCP OAuth 2.1 + PKCE (`S256`) implementation following the MCP Authorization specification:
//! - RFC 9728 Protected Resource Metadata (`/.well-known/oauth-protected-resource`)
//! - RFC 8414 / OpenID Connect Authorization Server Metadata
//! - RFC 7591 Dynamic Client Registration (when `registration_endpoint` is advertised)
//! - RFC 8707 Resource Indicators (`resource` parameter)
//! - Ephemeral local loopback callback listener (`127.0.0.1:0/callback`)
//! - OS Keychain token persistence via [`McpSecretStore`] + automatic `refresh_token` refresh

use crate::models::{McpOAuthConfig, McpOAuthStartResult};
use crate::security::{
    McpSecretStore, current_epoch_ms, encode_base64url_nopad, generate_random_base64url,
    oauth_keychain_account, redact_secrets_in_text, validate_mcp_url,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::StreamExt;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const MAX_OAUTH_RESPONSE_BYTES: usize = 1024 * 1024;
const OAUTH_HTTP_TIMEOUT_SECS: u64 = 20;
const OAUTH_CALLBACK_TIMEOUT_SECS: u64 = 180;
const TOKEN_REFRESH_SKEW_SECS: u64 = 60;

/// Stored OAuth 2.1 token record serialized compactly into the OS Keychain (`McpSecretStore`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthTokenRecord {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_epoch_secs: Option<u64>,
    pub client_id: String,
    pub token_endpoint: String,
    pub resource: String,
}

impl OAuthTokenRecord {
    pub fn is_expired_or_near(&self, now_epoch_secs: u64) -> bool {
        self.expires_at_epoch_secs
            .is_some_and(|exp| now_epoch_secs.saturating_add(TOKEN_REFRESH_SKEW_SECS) >= exp)
    }
}

/// Discovered RFC 9728 Protected Resource Metadata.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProtectedResourceMetadata {
    #[serde(default)]
    pub resource: Option<String>,
    #[serde(default)]
    pub authorization_servers: Vec<String>,
    #[serde(default)]
    pub scopes_supported: Vec<String>,
}

/// Discovered RFC 8414 / OIDC Authorization Server Metadata.
#[derive(Debug, Clone, Deserialize)]
pub struct AuthorizationServerMetadata {
    pub issuer: Option<String>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub registration_endpoint: Option<String>,
    #[serde(default)]
    pub scopes_supported: Vec<String>,
    #[serde(default)]
    pub code_challenge_methods_supported: Vec<String>,
}

/// Active PKCE + loopback callback handle ready for the user's browser to visit `authorization_url`.
pub struct PendingOAuthFlow {
    pub start_result: McpOAuthStartResult,
    completion: tokio::task::JoinHandle<DcResult<OAuthTokenRecord>>,
}

impl PendingOAuthFlow {
    /// Awaits completion of the browser callback and token exchange.
    pub async fn wait_for_completion(self) -> DcResult<OAuthTokenRecord> {
        self.completion.await.map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("OAuth callback task failed: {err}"),
            )
        })?
    }
}

/// Computes PKCE `S256` code challenge (`BASE64URL(SHA256(verifier))`).
pub fn compute_pkce_s256_challenge(verifier: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    encode_base64url_nopad(&hasher.finalize())
}

/// Parses `resource_metadata="..."` from an HTTP `WWW-Authenticate: Bearer ...` header (RFC 9728).
pub fn parse_www_authenticate_resource_metadata(header_value: &str) -> Option<String> {
    let lower = header_value.to_ascii_lowercase();
    let idx = lower.find("resource_metadata=")?;
    let rest = &header_value[idx + "resource_metadata=".len()..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].to_string())
    } else {
        let end = rest
            .find(|c: char| c == ',' || c.is_whitespace())
            .unwrap_or(rest.len());
        let val = rest[..end].trim();
        (!val.is_empty()).then(|| val.to_string())
    }
}

/// Reads a bounded HTTP response body via streaming (`MAX_OAUTH_RESPONSE_BYTES`).
pub async fn read_bounded_response_bytes(
    resp: reqwest::Response,
    max_bytes: usize,
) -> DcResult<Vec<u8>> {
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::new();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Failed reading HTTP response stream: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            )
        })?;
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("HTTP response exceeded {max_bytes}-byte safety limit"),
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

fn build_oauth_http_client() -> DcResult<Client> {
    // Disable automatic redirects so every redirect hop can be validated against HTTPS-only policy.
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(OAUTH_HTTP_TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("dev-commander-mcp/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to build OAuth HTTP client: {err}"),
            )
        })
}

async fn get_json_checked(client: &Client, raw_url: &str) -> DcResult<Option<Value>> {
    validate_mcp_url(raw_url)?;
    let resp = client.get(raw_url).send().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!(
                "OAuth discovery request failed: {}",
                redact_secrets_in_text(&err.to_string())
            ),
        )
    })?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let bytes = read_bounded_response_bytes(resp, MAX_OAUTH_RESPONSE_BYTES).await?;
    let val: Value = serde_json::from_slice(&bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid OAuth discovery JSON: {err}"),
        )
    })?;
    Ok(Some(val))
}

fn origin_base(url: &Url) -> String {
    let scheme = url.scheme();
    let host = url.host_str().unwrap_or("");
    match url.port() {
        Some(p) => format!("{scheme}://{host}:{p}"),
        None => format!("{scheme}://{host}"),
    }
}

/// Discovers RFC 9728 Protected Resource Metadata + RFC 8414/OIDC Authorization Server Metadata.
pub async fn discover_oauth_metadata(
    server_url: &str,
    explicit_resource_metadata_url: Option<&str>,
    oauth_cfg: Option<&McpOAuthConfig>,
) -> DcResult<(String, AuthorizationServerMetadata, Vec<String>)> {
    let parsed_server = validate_mcp_url(server_url)?;
    let client = build_oauth_http_client()?;

    // 1. Protected Resource Metadata (RFC 9728)
    let mut prm: Option<ProtectedResourceMetadata> = None;
    let mut prm_candidates = Vec::new();
    if let Some(explicit) = explicit_resource_metadata_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        prm_candidates.push(explicit.to_string());
    }
    let base = origin_base(&parsed_server);
    let path = parsed_server.path().trim_matches('/');
    if !path.is_empty() {
        prm_candidates.push(format!(
            "{base}/.well-known/oauth-protected-resource/{path}"
        ));
    }
    prm_candidates.push(format!("{base}/.well-known/oauth-protected-resource"));

    for candidate in &prm_candidates {
        if let Ok(Some(val)) = get_json_checked(&client, candidate).await
            && let Ok(parsed) = serde_json::from_value::<ProtectedResourceMetadata>(val)
        {
            prm = Some(parsed);
            break;
        }
    }

    let resource_indicator = prm
        .as_ref()
        .and_then(|p| p.resource.clone())
        .unwrap_or_else(|| server_url.trim().to_string());

    let auth_server_base = oauth_cfg
        .and_then(|c| c.authorization_server.clone())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            prm.as_ref()
                .and_then(|p| p.authorization_servers.first().cloned())
        })
        .unwrap_or_else(|| base.clone());

    let parsed_as = validate_mcp_url(&auth_server_base)?;
    let as_origin = origin_base(&parsed_as);
    let as_path = parsed_as.path().trim_matches('/');

    // 2. Authorization Server Metadata (RFC 8414 + OIDC Discovery fallback)
    let mut as_candidates = Vec::new();
    if !as_path.is_empty() {
        as_candidates.push(format!(
            "{as_origin}/.well-known/oauth-authorization-server/{as_path}"
        ));
        as_candidates.push(format!(
            "{as_origin}/.well-known/openid-configuration/{as_path}"
        ));
        as_candidates.push(format!(
            "{as_origin}/{as_path}/.well-known/openid-configuration"
        ));
    }
    as_candidates.push(format!(
        "{as_origin}/.well-known/oauth-authorization-server"
    ));
    as_candidates.push(format!("{as_origin}/.well-known/openid-configuration"));

    let mut as_meta: Option<AuthorizationServerMetadata> = None;
    for candidate in &as_candidates {
        if let Ok(Some(val)) = get_json_checked(&client, candidate).await
            && let Ok(parsed) = serde_json::from_value::<AuthorizationServerMetadata>(val)
        {
            as_meta = Some(parsed);
            break;
        }
    }

    let meta = as_meta.ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("OAuth 2.1 authorization server metadata not found for '{auth_server_base}'"),
        )
    })?;

    // Validate all discovered endpoints strictly (HTTPS-only with loopback exemption).
    validate_mcp_url(&meta.authorization_endpoint)?;
    validate_mcp_url(&meta.token_endpoint)?;
    if let Some(reg) = meta.registration_endpoint.as_deref() {
        validate_mcp_url(reg)?;
    }

    let scopes = if let Some(cfg_scopes) = oauth_cfg.map(|c| &c.scopes).filter(|s| !s.is_empty()) {
        cfg_scopes.clone()
    } else if let Some(prm_scopes) = prm
        .as_ref()
        .map(|p| &p.scopes_supported)
        .filter(|s| !s.is_empty())
    {
        prm_scopes.clone()
    } else {
        meta.scopes_supported.clone()
    };

    Ok((resource_indicator, meta, scopes))
}

/// Performs RFC 7591 Dynamic Client Registration if no static `client_id` is configured.
async fn resolve_or_register_client_id(
    client: &Client,
    meta: &AuthorizationServerMetadata,
    oauth_cfg: Option<&McpOAuthConfig>,
    redirect_uri: &str,
) -> DcResult<String> {
    if let Some(static_id) = oauth_cfg
        .and_then(|c| c.client_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(static_id.to_string());
    }

    let reg_url = meta.registration_endpoint.as_deref().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "OAuth server does not advertise dynamic client registration; configure a static OAuth clientId",
        )
    })?;
    validate_mcp_url(reg_url)?;

    let body = json!({
        "client_name": "Dev Commander IDE",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });

    let resp = client
        .post(reg_url)
        .json(&body)
        .send()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "OAuth Dynamic Client Registration failed: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            )
        })?;
    let status = resp.status();
    let bytes = read_bounded_response_bytes(resp, MAX_OAUTH_RESPONSE_BYTES).await?;
    if !status.is_success() {
        let txt = String::from_utf8_lossy(&bytes);
        return Err(DcError::new(
            DcErrorCode::Internal,
            format!(
                "OAuth Dynamic Client Registration returned HTTP {}: {}",
                status.as_u16(),
                redact_secrets_in_text(&txt)
            ),
        ));
    }
    let val: Value = serde_json::from_slice(&bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid OAuth DCR response JSON: {err}"),
        )
    })?;
    let client_id = val
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "OAuth DCR response missing client_id",
            )
        })?;
    Ok(client_id.to_string())
}

/// Starts a full MCP OAuth 2.1 + PKCE (`S256`) flow:
/// 1. Discovers Protected Resource Metadata & Authorization Server Metadata
/// 2. Binds an ephemeral local loopback listener (`127.0.0.1:0`) for `/callback`
/// 3. Resolves static `client_id` or runs RFC 7591 Dynamic Client Registration
/// 4. Returns the `authorizationUrl` to open in the user's browser + a background task that
///    completes the callback, exchanges the auth code with PKCE `code_verifier`, and stores the
///    token record securely in `secret_store` (OS Keychain).
pub async fn start_oauth_pkce_flow(
    server_id: &str,
    server_url: &str,
    explicit_resource_metadata_url: Option<&str>,
    oauth_cfg: Option<&McpOAuthConfig>,
    secret_store: Arc<dyn McpSecretStore>,
) -> DcResult<PendingOAuthFlow> {
    let (resource, meta, scopes) =
        discover_oauth_metadata(server_url, explicit_resource_metadata_url, oauth_cfg).await?;

    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to bind OAuth loopback callback listener: {err}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let client = build_oauth_http_client()?;
    let client_id = resolve_or_register_client_id(&client, &meta, oauth_cfg, &redirect_uri).await?;

    let code_verifier = generate_random_base64url(32)?;
    let code_challenge = compute_pkce_s256_challenge(&code_verifier);
    let state = generate_random_base64url(24)?;

    let mut auth_url = validate_mcp_url(&meta.authorization_endpoint)?;
    {
        let mut qp = auth_url.query_pairs_mut();
        qp.append_pair("response_type", "code");
        qp.append_pair("client_id", &client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("code_challenge", &code_challenge);
        qp.append_pair("code_challenge_method", "S256");
        qp.append_pair("state", &state);
        qp.append_pair("resource", &resource);
        if !scopes.is_empty() {
            qp.append_pair("scope", &scopes.join(" "));
        }
    }

    let authorization_url = auth_url.to_string();
    let start_result = McpOAuthStartResult {
        server_id: server_id.to_string(),
        authorization_url: authorization_url.clone(),
        callback_port: port,
        completed: false,
        message: Some(format!(
            "Complete OAuth authorization in your browser (callback on 127.0.0.1:{port})."
        )),
    };

    let account = oauth_keychain_account(server_id, server_url);
    let token_endpoint = meta.token_endpoint.clone();
    let expected_state = state;
    let completion = tokio::spawn(async move {
        let code = tokio::time::timeout(
            Duration::from_secs(OAUTH_CALLBACK_TIMEOUT_SECS),
            await_loopback_oauth_callback(listener, &expected_state),
        )
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Cancelled,
                "Timed out waiting for OAuth browser callback",
            )
        })??;

        let record = exchange_authorization_code(
            &client,
            &token_endpoint,
            &client_id,
            &code,
            &redirect_uri,
            &code_verifier,
            &resource,
        )
        .await?;

        save_oauth_token_record(secret_store.as_ref(), &account, &record)?;
        Ok(record)
    });

    Ok(PendingOAuthFlow {
        start_result,
        completion,
    })
}

async fn await_loopback_oauth_callback(
    listener: TcpListener,
    expected_state: &str,
) -> DcResult<String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("OAuth callback accept failed: {err}"),
            )
        })?;
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            continue;
        }
        let req_text = String::from_utf8_lossy(&buf[..n]);
        let first_line = req_text.lines().next().unwrap_or("");
        let mut parts = first_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        if method != "GET" || !target.starts_with("/callback") {
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found")
                .await;
            continue;
        }
        let parsed = Url::parse(&format!("http://127.0.0.1{target}")).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Malformed OAuth callback query: {err}"),
            )
        })?;
        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

        if let Some(oauth_err) = params.get("error") {
            let desc = params
                .get("error_description")
                .map(String::as_str)
                .unwrap_or(oauth_err);
            let body = "<html><body><h3>Authorization declined</h3><p>You can close this tab and return to Dev Commander.</p></body></html>";
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "OAuth authorization failed: {}",
                    redact_secrets_in_text(desc)
                ),
            ));
        }

        let got_state = params.get("state").map(String::as_str).unwrap_or("");
        if !crate::security::constant_time_eq(got_state.as_bytes(), expected_state.as_bytes()) {
            let body = "<html><body><h3>Invalid OAuth state</h3></body></html>";
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "OAuth callback state mismatch (possible CSRF)",
            ));
        }

        let code = params
            .get("code")
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "OAuth callback missing authorization code",
                )
            })?
            .to_string();

        let body = "<html><body><h3>Dev Commander MCP Authorized</h3><p>Authentication complete. You can close this window.</p></body></html>";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes()).await;
        return Ok(code);
    }
}

async fn exchange_authorization_code(
    client: &Client,
    token_endpoint: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: &str,
) -> DcResult<OAuthTokenRecord> {
    validate_mcp_url(token_endpoint)?;
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("code_verifier", code_verifier),
        ("resource", resource),
    ];
    let resp = client
        .post(token_endpoint)
        .form(&form)
        .send()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "OAuth token exchange failed: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            )
        })?;
    parse_token_response(resp, client_id, token_endpoint, resource, None).await
}

/// Refreshes an expired OAuth access token using its `refresh_token` and persists the new record.
pub async fn refresh_oauth_token(
    secret_store: &dyn McpSecretStore,
    server_id: &str,
    server_url: &str,
    existing: &OAuthTokenRecord,
) -> DcResult<OAuthTokenRecord> {
    let refresh_token = existing.refresh_token.as_deref().ok_or_else(|| {
        DcError::new(
            DcErrorCode::PermissionDenied,
            "OAuth token expired and no refresh_token is available; re-authenticate",
        )
    })?;
    validate_mcp_url(&existing.token_endpoint)?;
    let client = build_oauth_http_client()?;
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", existing.client_id.as_str()),
        ("refresh_token", refresh_token),
        ("resource", existing.resource.as_str()),
    ];
    let resp = client
        .post(&existing.token_endpoint)
        .form(&form)
        .send()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "OAuth token refresh failed: {}",
                    redact_secrets_in_text(&err.to_string())
                ),
            )
        })?;
    let updated = parse_token_response(
        resp,
        &existing.client_id,
        &existing.token_endpoint,
        &existing.resource,
        existing.refresh_token.clone(),
    )
    .await?;
    let account = oauth_keychain_account(server_id, server_url);
    save_oauth_token_record(secret_store, &account, &updated)?;
    Ok(updated)
}

async fn parse_token_response(
    resp: reqwest::Response,
    client_id: &str,
    token_endpoint: &str,
    resource: &str,
    fallback_refresh_token: Option<String>,
) -> DcResult<OAuthTokenRecord> {
    let status = resp.status();
    let bytes = read_bounded_response_bytes(resp, MAX_OAUTH_RESPONSE_BYTES).await?;
    if !status.is_success() {
        let body = String::from_utf8_lossy(&bytes);
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "OAuth token endpoint returned HTTP {}: {}",
                status.as_u16(),
                redact_secrets_in_text(&body)
            ),
        ));
    }
    let val: Value = serde_json::from_slice(&bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid OAuth token JSON: {err}"),
        )
    })?;
    let access_token = val
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "OAuth token response missing access_token",
            )
        })?
        .to_string();
    let refresh_token = val
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or(fallback_refresh_token);
    let token_type = val
        .get("token_type")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let scope = val
        .get("scope")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let now_secs = current_epoch_ms() / 1000;
    let expires_at_epoch_secs = val
        .get("expires_in")
        .and_then(Value::as_u64)
        .map(|secs| now_secs.saturating_add(secs));

    Ok(OAuthTokenRecord {
        access_token,
        refresh_token,
        token_type,
        scope,
        expires_at_epoch_secs,
        client_id: client_id.to_string(),
        token_endpoint: token_endpoint.to_string(),
        resource: resource.to_string(),
    })
}

/// Loads a stored OAuth token record from the OS Keychain (`McpSecretStore`).
pub fn load_oauth_token_record(
    secret_store: &dyn McpSecretStore,
    server_id: &str,
    server_url: &str,
) -> DcResult<Option<OAuthTokenRecord>> {
    let account = oauth_keychain_account(server_id, server_url);
    let Some(raw) = secret_store.get_secret(&account)? else {
        return Ok(None);
    };
    let parsed: OAuthTokenRecord = serde_json::from_str(&raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Corrupted OAuth token record in keychain: {err}"),
        )
    })?;
    Ok(Some(parsed))
}

/// Stores an OAuth token record compactly (no newlines) into the OS Keychain (`McpSecretStore`).
pub fn save_oauth_token_record(
    secret_store: &dyn McpSecretStore,
    account: &str,
    record: &OAuthTokenRecord,
) -> DcResult<()> {
    let serialized = serde_json::to_string(record).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize OAuth token record: {err}"),
        )
    })?;
    secret_store.set_secret(account, &serialized)
}

/// Deletes stored OAuth tokens for a server from the OS Keychain.
pub fn delete_oauth_token_record(
    secret_store: &dyn McpSecretStore,
    server_id: &str,
    server_url: &str,
) -> DcResult<bool> {
    let account = oauth_keychain_account(server_id, server_url);
    secret_store.delete_secret(&account)
}
