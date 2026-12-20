use crate::models::ExtensionPermission;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Supported plugin registry source kinds.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[ts(rename = "MarketplaceRegistryKind")]
#[serde(rename_all = "camelCase")]
pub enum RegistryKind {
    OpenVsx,
    DevCommander,
    Private,
}

/// Configuration for a plugin registry source.
///
/// Never stores plaintext authentication tokens; only an OS-keyring / env reference key
/// (`auth_keyring_key`) may be serialized.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistrySourceConfig {
    pub id: String,
    pub name: String,
    pub kind: RegistryKind,
    pub base_url: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_keyring_key: Option<String>,
}

impl fmt::Debug for RegistrySourceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let safe_key = self.auth_keyring_key.as_deref().map(|key| {
            if looks_like_plaintext_token(key) {
                "[REDACTED]"
            } else {
                key
            }
        });
        f.debug_struct("RegistrySourceConfig")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("base_url", &self.base_url)
            .field("enabled", &self.enabled)
            .field("auth_keyring_key", &safe_key)
            .finish()
    }
}

impl RegistrySourceConfig {
    /// Validates that no plaintext token or inline URL credentials are stored in config.
    pub fn validate(&self) -> DcResult<()> {
        if self.id.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Registry source id must not be empty",
            ));
        }
        if self.name.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Registry source name must not be empty",
            ));
        }
        let url = self.base_url.trim();
        if url.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Registry source base_url must not be empty",
            ));
        }
        if has_embedded_url_credentials(url) || looks_like_plaintext_token(url) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Registry base_url must not embed plaintext credentials or tokens",
            ));
        }
        if let Some(key) = &self.auth_keyring_key {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "auth_keyring_key must be omitted or non-empty",
                ));
            }
            if looks_like_plaintext_token(trimmed) || !is_valid_keyring_key_ref(trimmed) {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "auth_keyring_key must be a keyring/env reference name (e.g. DC_PRIVATE_REGISTRY_TOKEN), never a plaintext secret",
                ));
            }
        }
        Ok(())
    }
}

fn has_embedded_url_credentials(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if lower.contains("token=") || lower.contains("apikey=") || lower.contains("api_key=") {
        return true;
    }
    if let Some((_, after_scheme)) = url.split_once("://") {
        let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
        if authority.contains('@') {
            return true;
        }
    }
    false
}

fn looks_like_plaintext_token(value: &str) -> bool {
    let trimmed = value.trim();
    let lower = trimmed.to_ascii_lowercase();
    trimmed.starts_with("ghp_")
        || trimmed.starts_with("github_pat_")
        || trimmed.starts_with("sk-")
        || trimmed.starts_with("AIza")
        || trimmed.starts_with("glpat-")
        || trimmed.starts_with("npm_")
        || lower.starts_with("bearer ")
        || lower.starts_with("basic ")
}

fn is_valid_keyring_key_ref(value: &str) -> bool {
    value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        && !value.starts_with('-')
}

/// Marketplace category filter pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum MarketplaceCategory {
    Themes,
    Icons,
    Languages,
    Lsp,
    LintersAndFormatters,
    Snippets,
    Git,
    AiAndMcp,
    Tools,
    Keymaps,
}

/// Marketplace search sort order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarketplaceSortOrder {
    #[default]
    Relevance,
    Downloads,
    Rating,
    RecentlyUpdated,
}

/// Individual downloadable release version of a marketplace package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceVersionRecord {
    pub version: String,
    pub engine_requirement: String,
    pub sha256: String,
    pub released_at: String,
    pub changelog: String,
    #[serde(skip)]
    pub payload_bytes: Vec<u8>,
}

/// Public catalog listing displayed in the Marketplace Discover / Details UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceListing {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub verified_publisher: bool,
    pub version: String,
    pub available_versions: Vec<String>,
    pub description: String,
    pub readme_markdown: String,
    pub changelog_markdown: String,
    pub categories: Vec<MarketplaceCategory>,
    pub registry: RegistryKind,
    pub downloads: u64,
    pub rating: f64,
    pub updated_at: String,
    pub engine_requirement: String,
    pub sha256: String,
    pub permissions: Vec<ExtensionPermission>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    20
}

/// Search, filter, sort, and pagination query for [`MarketplaceClient::search`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSearchQuery {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub category: Option<MarketplaceCategory>,
    #[serde(default)]
    pub registry: Option<RegistryKind>,
    #[serde(default)]
    pub sort_by: MarketplaceSortOrder,
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

impl Default for MarketplaceSearchQuery {
    fn default() -> Self {
        Self {
            query: String::new(),
            category: None,
            registry: None,
            sort_by: MarketplaceSortOrder::Relevance,
            page: 1,
            page_size: 20,
        }
    }
}

/// Paginated response returned by [`MarketplaceClient::search`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSearchResult {
    pub items: Vec<MarketplaceListing>,
    pub total_count: usize,
    pub page: usize,
    pub page_size: usize,
    pub has_more: bool,
}

/// Lock record for an installed marketplace package supporting version pinning and rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPackageLock {
    pub id: String,
    pub version: String,
    pub pinned: bool,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_sha256: Option<String>,
    #[serde(default)]
    pub approved_permissions: Vec<ExtensionPermission>,
}

/// Available update summary for an installed marketplace package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceUpdateInfo {
    pub package_id: String,
    pub current_version: String,
    pub latest_version: String,
    pub pinned: bool,
    pub changelog: String,
}

/// Parameters required to verify and install a package from the Marketplace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPackageRequest {
    pub package_id: String,
    #[serde(default)]
    pub version: Option<String>,
    pub workspace_trusted: bool,
    #[serde(default)]
    pub approved_permissions: Vec<ExtensionPermission>,
    /// Optional downloaded bytes override (useful for checksum tampering verification in tests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_override: Option<Vec<u8>>,
}

/// Merged workspace extension recommendations from `.dev-commander/extensions.json`
/// and `.vscode/extensions.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRecommendations {
    pub recommendations: Vec<String>,
    pub unwanted_recommendations: Vec<String>,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone)]
pub(super) struct CatalogEntry {
    pub(super) listing: MarketplaceListing,
    pub(super) versions: Vec<MarketplaceVersionRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LockfileDoc {
    pub(super) packages: BTreeMap<String, InstalledPackageLock>,
}
