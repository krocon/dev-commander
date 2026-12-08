//! Real Open VSX Registry HTTP client (`reqwest` + `rustls`), SHA-256 verification (`sha2`),
//! zip-slip-safe `.vsix` extraction (`zip`), and on-disk lockfile management (`crates/dc-ext`).

use crate::marketplace::{
    InstalledPackageLock, MARKETPLACE_LOCK_FILE_NAME, MarketplaceCategory, MarketplaceListing,
    MarketplaceSearchQuery, MarketplaceSearchResult, MarketplaceSortOrder, RegistryKind,
    compute_sha256_hex, is_elevated_permission, verify_package_sha256,
};
use crate::models::{CURRENT_ENGINE_VERSION, ExtensionPermission};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use zip::ZipArchive;

/// Default public Open VSX Registry origin.
pub const DEFAULT_OPEN_VSX_BASE_URL: &str = "https://open-vsx.org";

/// Maximum downloadable `.vsix` size (64 MiB).
pub const MAX_VSIX_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;
/// Maximum extracted file count per `.vsix` archive (zip-bomb guard).
pub const MAX_VSIX_EXTRACT_FILES: usize = 2_048;
/// Maximum total uncompressed bytes per `.vsix` archive (zip-bomb guard, 128 MiB).
pub const MAX_VSIX_EXTRACT_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenVsxLockfileDoc {
    packages: BTreeMap<String, InstalledPackageLock>,
}

/// Detailed metadata fetched from Open VSX (`GET /api/{namespace}/{name}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenVsxExtensionDetails {
    pub listing: MarketplaceListing,
    pub download_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readme_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

/// Request to download, SHA-256 verify, and extract a real `.vsix` extension package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VsixInstallRequest {
    pub package_id: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub expected_sha256: Option<String>,
    pub workspace_trusted: bool,
    #[serde(default)]
    pub approved_permissions: Vec<ExtensionPermission>,
}

/// Result of downloading, verifying, and extracting a `.vsix` extension on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVsixResult {
    pub lock: InstalledPackageLock,
    pub install_dir: String,
    pub extracted_files: Vec<String>,
    pub bytes_downloaded: usize,
}

#[derive(Debug, Deserialize)]
struct OpenVsxSearchPayload {
    #[serde(default)]
    extensions: Vec<OpenVsxExtensionRaw>,
    #[serde(default, rename = "totalSize")]
    total_size: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct OpenVsxExtensionRaw {
    #[serde(default)]
    namespace: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "displayName")]
    display_name: Option<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    verified: Option<bool>,
    #[serde(default, rename = "downloadCount")]
    download_count: Option<u64>,
    #[serde(default, rename = "averageRating")]
    average_rating: Option<f64>,
    #[serde(default)]
    categories: Option<Vec<String>>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    files: Option<BTreeMap<String, String>>,
    #[serde(default, rename = "allVersions")]
    all_versions: Option<BTreeMap<String, String>>,
    #[serde(default)]
    sha256: Option<String>,
}

/// Production HTTP client for the Open VSX Registry API.
#[derive(Debug, Clone)]
pub struct OpenVsxClient {
    base_url: String,
    http: reqwest::Client,
}

impl OpenVsxClient {
    /// Creates an [`OpenVsxClient`] pointing at `https://open-vsx.org`.
    pub fn new() -> DcResult<Self> {
        Self::with_base_url(DEFAULT_OPEN_VSX_BASE_URL)
    }

    /// Creates an [`OpenVsxClient`] targeting a custom registry base URL (e.g. private Open VSX
    /// mirror or local loopback mock server in tests).
    pub fn with_base_url(base_url: impl Into<String>) -> DcResult<Self> {
        let trimmed = base_url.into().trim().trim_end_matches('/').to_string();
        validate_registry_url(&trimmed)?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .user_agent(format!("DevCommander/{CURRENT_ENGINE_VERSION}"))
            .build()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Failed to build Open VSX HTTP client: {err}"),
                )
            })?;
        Ok(Self {
            base_url: trimmed,
            http,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Searches the live Open VSX Registry (`/api/-/search`).
    pub async fn search(
        &self,
        query: &MarketplaceSearchQuery,
    ) -> DcResult<MarketplaceSearchResult> {
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);
        let offset = page.saturating_sub(1).saturating_mul(page_size);

        let sort_by = match query.sort_by {
            MarketplaceSortOrder::Relevance => "relevance",
            MarketplaceSortOrder::Downloads => "downloadCount",
            MarketplaceSortOrder::Rating => "averageRating",
            MarketplaceSortOrder::RecentlyUpdated => "timestamp",
        };

        let mut url = format!("{}/api/-/search", self.base_url);
        let mut params: Vec<(&str, String)> = vec![
            ("size", page_size.to_string()),
            ("offset", offset.to_string()),
            ("sortBy", sort_by.to_string()),
            ("sortOrder", "desc".to_string()),
        ];
        if !query.query.trim().is_empty() {
            params.push(("query", query.query.trim().to_string()));
        }
        if let Some(category) = query.category {
            params.push(("category", open_vsx_category_param(category).to_string()));
        }

        let resp = self
            .http
            .get(&url)
            .query(&params)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!(
                        "Open VSX registry unreachable at {url} (offline or network error): {err}"
                    ),
                )
            })?;

        let status = resp.status();
        if !status.is_success() {
            url.push_str("?...");
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Open VSX search returned HTTP {status} from {url}"),
            ));
        }

        let payload: OpenVsxSearchPayload = resp.json().await.map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to decode Open VSX search JSON: {err}"),
            )
        })?;

        let items: Vec<MarketplaceListing> = payload
            .extensions
            .into_iter()
            .map(map_raw_extension_to_listing)
            .collect();
        let total_count = payload.total_size.unwrap_or(items.len());
        let has_more = offset.saturating_add(items.len()) < total_count;

        Ok(MarketplaceSearchResult {
            items,
            total_count,
            page,
            page_size,
            has_more,
        })
    }

    /// Fetches full metadata for `{namespace}.{name}` from Open VSX (`GET /api/{namespace}/{name}`).
    pub async fn get_extension(
        &self,
        namespace: &str,
        name: &str,
        version: Option<&str>,
    ) -> DcResult<OpenVsxExtensionDetails> {
        let ns = validate_identifier_segment(namespace, "namespace")?;
        let nm = validate_identifier_segment(name, "name")?;

        let url = match version.map(str::trim).filter(|v| !v.is_empty()) {
            Some(ver) => format!(
                "{}/api/{}/{}/{}",
                self.base_url,
                ns,
                nm,
                validate_identifier_segment(ver, "version")?
            ),
            None => format!("{}/api/{}/{}", self.base_url, ns, nm),
        };

        let resp = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Open VSX metadata request failed ({url}): {err}"),
                )
            })?;

        let status = resp.status();
        if status.as_u16() == 404 {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Extension '{ns}.{nm}' not found on Open VSX"),
            ));
        }
        if !status.is_success() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Open VSX metadata request returned HTTP {status} from {url}"),
            ));
        }

        let raw: OpenVsxExtensionRaw = resp.json().await.map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to decode Open VSX extension metadata JSON: {err}"),
            )
        })?;

        let files = raw.files.clone().unwrap_or_default();
        let download_url = files.get("download").cloned().ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Open VSX extension '{ns}.{nm}' response lacks a files.download URL"),
            )
        })?;
        let sha256_url = files.get("sha256").cloned();
        let readme_url = files.get("readme").cloned();
        let license = raw.license.clone();
        let listing = map_raw_extension_to_listing(raw);

        Ok(OpenVsxExtensionDetails {
            listing,
            download_url,
            sha256_url,
            readme_url,
            license,
        })
    }

    /// Downloads a `.vsix` extension archive from Open VSX, verifies SHA-256, extracts it safely
    /// into `storage_dir`, and updates `marketplace-lock.json`.
    pub async fn download_and_install_vsix(
        &self,
        req: &VsixInstallRequest,
        storage_dir: &Path,
    ) -> DcResult<InstalledVsixResult> {
        let (namespace, name) = split_package_id(&req.package_id)?;

        // Enforce Workspace Trust for any elevated permissions requested by the package.
        if !req.workspace_trusted {
            let elevated: Vec<ExtensionPermission> = req
                .approved_permissions
                .iter()
                .copied()
                .filter(|&p| is_elevated_permission(p))
                .collect();
            if !elevated.is_empty() {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "Cannot install '{}' with elevated permissions {:?} in Restricted Mode",
                        req.package_id, elevated
                    ),
                ));
            }
        }

        let (resolved_version, download_url, mut expected_sha256, sha256_url) = if let Some(url) =
            req.download_url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
        {
            let version = req
                .version
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "0.0.0".to_string());
            (
                version,
                url.to_string(),
                req.expected_sha256.clone(),
                None::<String>,
            )
        } else {
            let details = self
                .get_extension(namespace, name, req.version.as_deref())
                .await?;
            let sha = req
                .expected_sha256
                .clone()
                .or_else(|| (!details.listing.sha256.is_empty()).then_some(details.listing.sha256));
            (
                details.listing.version,
                details.download_url,
                sha,
                details.sha256_url,
            )
        };

        validate_registry_url(&download_url)?;

        // If Open VSX published a separate `.sha256` file and caller did not pin one, fetch it.
        if expected_sha256.is_none()
            && let Some(sha_url) = sha256_url.as_deref()
            && validate_registry_url(sha_url).is_ok()
            && let Ok(sha_resp) = self.http.get(sha_url).send().await
            && sha_resp.status().is_success()
            && let Ok(text) = sha_resp.text().await
        {
            let token = text.split_whitespace().next().unwrap_or("").trim();
            if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
                expected_sha256 = Some(token.to_ascii_lowercase());
            }
        }

        let resp = self.http.get(&download_url).send().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to download VSIX from {download_url}: {err}"),
            )
        })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("VSIX download returned HTTP {status} from {download_url}"),
            ));
        }

        if let Some(content_len) = resp.content_length()
            && content_len > MAX_VSIX_DOWNLOAD_BYTES as u64
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "VSIX download size ({content_len} bytes) exceeds maximum allowed ({MAX_VSIX_DOWNLOAD_BYTES} bytes)"
                ),
            ));
        }

        let bytes = resp.bytes().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed reading VSIX body from {download_url}: {err}"),
            )
        })?;
        if bytes.len() > MAX_VSIX_DOWNLOAD_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "VSIX payload ({} bytes) exceeds maximum allowed ({MAX_VSIX_DOWNLOAD_BYTES} bytes)",
                    bytes.len()
                ),
            ));
        }

        let actual_sha256 = compute_sha256_hex(&bytes);
        if let Some(expected) = expected_sha256.as_deref() {
            verify_package_sha256(&bytes, expected)?;
        }

        let safe_id = format!("{namespace}.{name}");
        let safe_ver = validate_identifier_segment(&resolved_version, "version")?;
        let install_dir = storage_dir.join("packages").join(&safe_id).join(safe_ver);
        let extracted_files = extract_vsix_safely(&bytes, &install_dir)?;

        let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
        let mut doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
        let existing = doc.packages.get(&safe_id);
        let (previous_version, previous_sha256, pinned) = match existing {
            Some(prev) if prev.version != resolved_version => (
                Some(prev.version.clone()),
                Some(prev.sha256.clone()),
                prev.pinned,
            ),
            Some(prev) => (
                prev.previous_version.clone(),
                prev.previous_sha256.clone(),
                prev.pinned,
            ),
            None => (None, None, false),
        };

        let lock = InstalledPackageLock {
            id: safe_id.clone(),
            version: resolved_version,
            pinned,
            sha256: actual_sha256,
            previous_version,
            previous_sha256,
            approved_permissions: req.approved_permissions.clone(),
        };
        doc.packages.insert(safe_id, lock.clone());
        atomic_write_json(&lock_path, &doc)?;

        Ok(InstalledVsixResult {
            lock,
            install_dir: install_dir.to_string_lossy().into_owned(),
            extracted_files,
            bytes_downloaded: bytes.len(),
        })
    }
}

/// Safely extracts a `.vsix` (ZIP) payload into `dest_dir` with zip-slip and zip-bomb guards.
pub fn extract_vsix_safely(vsix_bytes: &[u8], dest_dir: &Path) -> DcResult<Vec<String>> {
    let cursor = Cursor::new(vsix_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Downloaded payload is not a valid VSIX/ZIP archive: {err}"),
        )
    })?;

    if archive.len() > MAX_VSIX_EXTRACT_FILES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "VSIX archive contains {} entries exceeding maximum {}",
                archive.len(),
                MAX_VSIX_EXTRACT_FILES
            ),
        ));
    }

    fs::create_dir_all(dest_dir).map_err(|err| DcError::from_io(err, dest_dir))?;
    let mut extracted = Vec::new();
    let mut total_uncompressed = 0u64;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to read VSIX archive entry #{idx}: {err}"),
            )
        })?;
        let raw_name = entry
            .name()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Invalid UTF-8 entry name in VSIX archive #{idx}: {err}"),
                )
            })?
            .into_owned();
        let rel_path = sanitize_zip_entry_path(&raw_name)?;
        let out_path = dest_dir.join(&rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
            continue;
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }

        let mut buf = Vec::new();
        let mut limited =
            (&mut entry).take(MAX_VSIX_EXTRACT_BYTES.saturating_sub(total_uncompressed) + 1);
        limited.read_to_end(&mut buf).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to decompress VSIX entry '{raw_name}': {err}"),
            )
        })?;

        total_uncompressed = total_uncompressed.saturating_add(buf.len() as u64);
        if total_uncompressed > MAX_VSIX_EXTRACT_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "VSIX uncompressed size exceeds security limit ({MAX_VSIX_EXTRACT_BYTES} bytes)"
                ),
            ));
        }

        fs::write(&out_path, &buf).map_err(|err| DcError::from_io(err, &out_path))?;
        extracted.push(rel_path.to_string_lossy().replace('\\', "/"));
    }

    Ok(extracted)
}

/// Reads all installed marketplace package locks from `storage_dir/marketplace-lock.json`.
pub fn list_installed_marketplace_locks(storage_dir: &Path) -> DcResult<Vec<InstalledPackageLock>> {
    let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
    let doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
    Ok(doc.packages.into_values().collect())
}

/// Pins or unpins an installed marketplace package in `storage_dir/marketplace-lock.json`.
pub fn pin_installed_marketplace_package(
    storage_dir: &Path,
    package_id: &str,
    pinned: bool,
) -> DcResult<InstalledPackageLock> {
    let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
    let mut doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
    let lock = doc.packages.get_mut(package_id).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("Installed marketplace package not found: {package_id}"),
        )
    })?;
    lock.pinned = pinned;
    let cloned = lock.clone();
    atomic_write_json(&lock_path, &doc)?;
    Ok(cloned)
}

/// Uninstalls an installed marketplace package from disk and removes it from `marketplace-lock.json`.
pub fn uninstall_marketplace_package(
    storage_dir: &Path,
    package_id: &str,
) -> DcResult<InstalledPackageLock> {
    let (ns, name) = split_package_id(package_id)?;
    let safe_id = format!("{ns}.{name}");
    let lock_path = storage_dir.join(MARKETPLACE_LOCK_FILE_NAME);
    let mut doc = read_json_optional::<OpenVsxLockfileDoc>(&lock_path)?.unwrap_or_default();
    let removed = doc.packages.remove(&safe_id).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("Installed marketplace package not found: {package_id}"),
        )
    })?;
    let pkg_dir = storage_dir.join("packages").join(&safe_id);
    if pkg_dir.exists() {
        fs::remove_dir_all(&pkg_dir).map_err(|err| DcError::from_io(err, &pkg_dir))?;
    }
    atomic_write_json(&lock_path, &doc)?;
    Ok(removed)
}

fn sanitize_zip_entry_path(raw_name: &str) -> DcResult<PathBuf> {
    if raw_name.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VSIX archive entry contains null byte",
        ));
    }
    let normalized = raw_name.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("VSIX zip-slip rejected absolute entry path: {raw_name}"),
        ));
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("VSIX zip-slip rejected traversal entry path: {raw_name}"),
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("VSIX entry resolved to empty path: {raw_name}"),
        ));
    }
    Ok(clean)
}

fn validate_registry_url(url: &str) -> DcResult<()> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry URL must not be empty",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_https = lower.starts_with("https://");
    let is_loopback_http = lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://[::1]");
    if !is_https && !is_loopback_http {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Registry URL must use https:// (or loopback http:// for local tests): {trimmed}"
            ),
        ));
    }
    if let Some((_, after_scheme)) = trimmed.split_once("://") {
        let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
        if authority.contains('@') {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Registry URL must not contain embedded credentials",
            ));
        }
    }
    Ok(())
}

fn split_package_id(package_id: &str) -> DcResult<(&str, &str)> {
    let trimmed = package_id.trim();
    let (ns, name) = trimmed.split_once('.').ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Extension package id must be in 'namespace.name' format: '{package_id}'"),
        )
    })?;
    Ok((
        validate_identifier_segment(ns, "namespace")?,
        validate_identifier_segment(name, "name")?,
    ))
}

fn validate_identifier_segment<'a>(seg: &'a str, label: &str) -> DcResult<&'a str> {
    let trimmed = seg.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Open VSX {label} identifier: '{seg}'"),
        ));
    }
    Ok(trimmed)
}

fn open_vsx_category_param(cat: MarketplaceCategory) -> &'static str {
    match cat {
        MarketplaceCategory::Themes => "Themes",
        MarketplaceCategory::Icons => "Themes",
        MarketplaceCategory::Languages => "Programming Languages",
        MarketplaceCategory::Lsp => "Programming Languages",
        MarketplaceCategory::LintersAndFormatters => "Linters",
        MarketplaceCategory::Snippets => "Snippets",
        MarketplaceCategory::Git => "SCM Providers",
        MarketplaceCategory::AiAndMcp => "Machine Learning",
        MarketplaceCategory::Tools => "Other",
        MarketplaceCategory::Keymaps => "Keymaps",
    }
}

fn map_open_vsx_categories(raw: Option<Vec<String>>) -> Vec<MarketplaceCategory> {
    let mut out = Vec::new();
    for item in raw.unwrap_or_default() {
        let mapped = match item.to_ascii_lowercase().as_str() {
            "themes" => MarketplaceCategory::Themes,
            "programming languages" | "languages" => MarketplaceCategory::Languages,
            "linters" | "formatters" => MarketplaceCategory::LintersAndFormatters,
            "snippets" => MarketplaceCategory::Snippets,
            "scm providers" | "git" => MarketplaceCategory::Git,
            "machine learning" | "ai" => MarketplaceCategory::AiAndMcp,
            "keymaps" => MarketplaceCategory::Keymaps,
            _ => MarketplaceCategory::Tools,
        };
        if !out.contains(&mapped) {
            out.push(mapped);
        }
    }
    if out.is_empty() {
        out.push(MarketplaceCategory::Tools);
    }
    out
}

fn map_raw_extension_to_listing(raw: OpenVsxExtensionRaw) -> MarketplaceListing {
    let id = format!("{}.{}", raw.namespace, raw.name);
    let display_name = raw
        .display_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| raw.name.clone());
    let description = raw.description.unwrap_or_default();
    let available_versions: Vec<String> = raw
        .all_versions
        .map(|map| {
            map.keys()
                .filter(|k| *k != "latest" && *k != "pre-release")
                .cloned()
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec![raw.version.clone()]);
    let updated_at = raw
        .timestamp
        .as_deref()
        .and_then(|ts| ts.get(..10))
        .unwrap_or("")
        .to_string();

    MarketplaceListing {
        id,
        name: display_name.clone(),
        publisher: raw.namespace,
        verified_publisher: raw.verified.unwrap_or(false),
        version: raw.version,
        available_versions,
        description: description.clone(),
        readme_markdown: format!("# {display_name}\n\n{description}\n"),
        changelog_markdown: String::new(),
        categories: map_open_vsx_categories(raw.categories),
        registry: RegistryKind::OpenVsx,
        downloads: raw.download_count.unwrap_or(0),
        rating: raw.average_rating.unwrap_or(0.0),
        updated_at,
        engine_requirement: ">=0.1.0".to_string(),
        sha256: raw.sha256.unwrap_or_default(),
        permissions: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn build_test_vsix(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            let options = SimpleFileOptions::default();
            for (name, data) in entries {
                writer.start_file(*name, options).expect("start zip file");
                writer.write_all(data).expect("write zip entry");
            }
            writer.finish().expect("finish zip");
        }
        cursor.into_inner()
    }

    async fn start_mock_open_vsx_server(vsix_bytes: Vec<u8>, vsix_sha256: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock open-vsx server");
        let addr = listener.local_addr().expect("local addr");
        let base_url = format!("http://127.0.0.1:{}", addr.port());
        let base_clone = base_url.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let vsix = vsix_bytes.clone();
                let sha = vsix_sha256.clone();
                let origin = base_clone.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let (status, content_type, body): (&str, &str, Vec<u8>) = if path
                        .starts_with("/api/-/search")
                    {
                        let json = serde_json::json!({
                            "offset": 0,
                            "totalSize": 1,
                            "extensions": [{
                                "namespace": "rust-lang",
                                "name": "rust-analyzer",
                                "displayName": "rust-analyzer",
                                "version": "0.4.2100",
                                "description": "Rust language support for Dev Commander",
                                "timestamp": "2026-12-01T12:00:00Z",
                                "verified": true,
                                "downloadCount": 1250000,
                                "averageRating": 4.9,
                                "categories": ["Programming Languages"],
                                "sha256": sha
                            }]
                        });
                        (
                            "200 OK",
                            "application/json",
                            serde_json::to_vec(&json).unwrap_or_default(),
                        )
                    } else if path == "/api/rust-lang/rust-analyzer" {
                        let json = serde_json::json!({
                            "namespace": "rust-lang",
                            "name": "rust-analyzer",
                            "displayName": "rust-analyzer",
                            "version": "0.4.2100",
                            "description": "Rust language support for Dev Commander",
                            "timestamp": "2026-12-01T12:00:00Z",
                            "verified": true,
                            "downloadCount": 1250000,
                            "averageRating": 4.9,
                            "categories": ["Programming Languages"],
                            "license": "MIT",
                            "files": {
                                "download": format!("{origin}/files/rust-analyzer.vsix"),
                                "sha256": format!("{origin}/files/rust-analyzer.vsix.sha256")
                            },
                            "allVersions": {
                                "latest": format!("{origin}/api/rust-lang/rust-analyzer/0.4.2100"),
                                "0.4.2100": format!("{origin}/api/rust-lang/rust-analyzer/0.4.2100")
                            }
                        });
                        (
                            "200 OK",
                            "application/json",
                            serde_json::to_vec(&json).unwrap_or_default(),
                        )
                    } else if path == "/files/rust-analyzer.vsix" {
                        ("200 OK", "application/octet-stream", vsix)
                    } else if path == "/files/rust-analyzer.vsix.sha256" {
                        (
                            "200 OK",
                            "text/plain",
                            format!("{sha}  rust-analyzer.vsix\n").into_bytes(),
                        )
                    } else {
                        ("404 Not Found", "text/plain", b"not found".to_vec())
                    };

                    let headers = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(headers.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                });
            }
        });

        base_url
    }

    #[tokio::test]
    async fn open_vsx_search_download_sha256_extract_and_uninstall_roundtrip() {
        let vsix = build_test_vsix(&[
            (
                "extension/package.json",
                br#"{"name":"rust-analyzer","version":"0.4.2100"}"#,
            ),
            ("extension/README.md", b"# rust-analyzer\n"),
        ]);
        let sha = compute_sha256_hex(&vsix);
        let base_url = start_mock_open_vsx_server(vsix, sha.clone()).await;

        let client = OpenVsxClient::with_base_url(base_url).expect("create OpenVsxClient");

        // 1. Live search
        let results = client
            .search(&MarketplaceSearchQuery {
                query: "rust".to_string(),
                page: 1,
                page_size: 10,
                ..MarketplaceSearchQuery::default()
            })
            .await
            .expect("live open-vsx search");
        assert_eq!(results.total_count, 1);
        assert_eq!(results.items[0].id, "rust-lang.rust-analyzer");
        assert_eq!(results.items[0].version, "0.4.2100");
        assert!(results.items[0].verified_publisher);

        // 2. Download, SHA-256 verify (via .sha256 endpoint), extract & lockfile
        let storage = TempDir::new().expect("storage temp dir");
        let installed = client
            .download_and_install_vsix(
                &VsixInstallRequest {
                    package_id: "rust-lang.rust-analyzer".to_string(),
                    version: None,
                    download_url: None,
                    expected_sha256: None,
                    workspace_trusted: true,
                    approved_permissions: vec![],
                },
                storage.path(),
            )
            .await
            .expect("download and install vsix");

        assert_eq!(installed.lock.id, "rust-lang.rust-analyzer");
        assert_eq!(installed.lock.version, "0.4.2100");
        assert_eq!(installed.lock.sha256, sha);
        assert!(
            installed
                .extracted_files
                .iter()
                .any(|p| p == "extension/package.json")
        );
        assert!(
            Path::new(&installed.install_dir)
                .join("extension/package.json")
                .is_file()
        );

        // 3. Tampered expected SHA-256 MUST fail cleanly
        let bad_sha = "0".repeat(64);
        let err = client
            .download_and_install_vsix(
                &VsixInstallRequest {
                    package_id: "rust-lang.rust-analyzer".to_string(),
                    version: None,
                    download_url: None,
                    expected_sha256: Some(bad_sha),
                    workspace_trusted: true,
                    approved_permissions: vec![],
                },
                storage.path(),
            )
            .await
            .expect_err("checksum mismatch must fail");
        assert_eq!(err.code, DcErrorCode::InvalidInput);

        // 4. Pin and uninstall
        let pinned =
            pin_installed_marketplace_package(storage.path(), "rust-lang.rust-analyzer", true)
                .expect("pin");
        assert!(pinned.pinned);
        assert_eq!(
            list_installed_marketplace_locks(storage.path())
                .expect("locks")
                .len(),
            1
        );

        uninstall_marketplace_package(storage.path(), "rust-lang.rust-analyzer")
            .expect("uninstall");
        assert!(
            list_installed_marketplace_locks(storage.path())
                .expect("locks")
                .is_empty()
        );
        assert!(!Path::new(&installed.install_dir).exists());
    }

    #[test]
    fn extract_vsix_rejects_zip_slip_traversal() {
        let evil_vsix = build_test_vsix(&[("../../pwn.txt", b"escape")]);
        let dest = TempDir::new().expect("dest");
        let err = extract_vsix_safely(&evil_vsix, dest.path()).expect_err("zip-slip must fail");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }

    #[tokio::test]
    async fn open_vsx_reports_offline_error_honestly_without_mock_fallback() {
        let client =
            OpenVsxClient::with_base_url("http://127.0.0.1:9").expect("loopback unreachable url");
        let err = client
            .search(&MarketplaceSearchQuery::default())
            .await
            .expect_err("unreachable registry must return error");
        assert_eq!(err.code, DcErrorCode::IoError);
        assert!(err.message.contains("unreachable"));
    }
}
