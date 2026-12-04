//! Plugin Marketplace registry client, SHA-256 integrity verifier, lifecycle manager,
//! and workspace extension recommendations parser (`crates/dc-ext`, Prompt 041).

use crate::importer::strip_jsonc;
use crate::models::{CURRENT_ENGINE_VERSION, ExtensionPermission};
use crate::registry::{parse_semver, version_satisfies_requirement};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Persisted marketplace package lockfile name inside an extensions directory.
pub const MARKETPLACE_LOCK_FILE_NAME: &str = "marketplace-lock.json";

// ---------------------------------------------------------------------------
// Pure-Rust FIPS 180-4 SHA-256 Checksum Engine (zero external dependencies)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Computes the lowercase 64-character hex SHA-256 digest of `data`.
pub fn compute_sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let (blocks, _) = padded.as_chunks::<64>();
    for block in blocks {
        let mut w = [0u32; 64];
        let (words, _) = block.as_chunks::<4>();
        for (i, word) in words.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

/// Verifies `bytes` against an expected 64-character hex SHA-256 checksum.
pub fn verify_package_sha256(bytes: &[u8], expected_sha256: &str) -> DcResult<()> {
    let expected = expected_sha256.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Expected SHA-256 digest must be a 64-character hex string",
        ));
    }

    let actual = compute_sha256_hex(bytes);
    let mut diff = 0u8;
    for (&lhs, &rhs) in actual.as_bytes().iter().zip(expected.as_bytes().iter()) {
        diff |= lhs ^ rhs;
    }
    if diff != 0 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Package SHA-256 checksum mismatch: expected {expected}, computed {actual}"),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Marketplace Registry Models
// ---------------------------------------------------------------------------

/// Supported plugin registry source kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSearchResult {
    pub items: Vec<MarketplaceListing>,
    pub total_count: usize,
    pub page: usize,
    pub page_size: usize,
    pub has_more: bool,
}

/// Lock record for an installed marketplace package supporting version pinning and rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRecommendations {
    pub recommendations: Vec<String>,
    pub unwanted_recommendations: Vec<String>,
    pub sources: Vec<String>,
}

/// Returns `true` if `permission` grants elevated workspace/process/network capabilities
/// that must be blocked in Restricted Mode (`workspace_trusted == false`).
pub fn is_elevated_permission(permission: ExtensionPermission) -> bool {
    matches!(
        permission,
        ExtensionPermission::WorkspaceWrite
            | ExtensionPermission::SpawnLanguageServer
            | ExtensionPermission::McpServer
            | ExtensionPermission::Network
            | ExtensionPermission::SettingsWrite
    )
}

#[derive(Debug, Clone)]
struct CatalogEntry {
    listing: MarketplaceListing,
    versions: Vec<MarketplaceVersionRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LockfileDoc {
    packages: BTreeMap<String, InstalledPackageLock>,
}

/// Offline-capable Marketplace Registry Client supporting Open VSX, Dev Commander Registry,
/// private enterprise registries, SHA-256 verification, Workspace Trust, pinning, update, and rollback.
#[derive(Debug, Clone)]
pub struct MarketplaceClient {
    sources: Vec<RegistrySourceConfig>,
    catalog: BTreeMap<String, CatalogEntry>,
    installed: BTreeMap<String, InstalledPackageLock>,
    storage_dir: Option<PathBuf>,
    host_engine_version: String,
}

impl Default for MarketplaceClient {
    fn default() -> Self {
        Self::new_offline_mock()
    }
}

impl MarketplaceClient {
    /// Creates an offline/mock [`MarketplaceClient`] preloaded with curated packages across
    /// themes, icons, languages, LSP, linters, Git, AI/MCP, snippets, keymaps, and tools.
    pub fn new_offline_mock() -> Self {
        let sources = vec![
            RegistrySourceConfig {
                id: "dev-commander-official".to_string(),
                name: "Dev Commander Extension Registry".to_string(),
                kind: RegistryKind::DevCommander,
                base_url: "https://registry.devcommander.dev/v1".to_string(),
                enabled: true,
                auth_keyring_key: None,
            },
            RegistrySourceConfig {
                id: "open-vsx".to_string(),
                name: "Open VSX Registry".to_string(),
                kind: RegistryKind::OpenVsx,
                base_url: "https://open-vsx.org/api".to_string(),
                enabled: true,
                auth_keyring_key: None,
            },
            RegistrySourceConfig {
                id: "enterprise-private".to_string(),
                name: "Team Private Registry".to_string(),
                kind: RegistryKind::Private,
                base_url: "https://extensions.internal.example/registry".to_string(),
                enabled: true,
                auth_keyring_key: Some("DC_TEAM_REGISTRY_TOKEN".to_string()),
            },
        ];

        let mut client = Self {
            sources,
            catalog: BTreeMap::new(),
            installed: BTreeMap::new(),
            storage_dir: None,
            host_engine_version: CURRENT_ENGINE_VERSION.to_string(),
        };

        client.seed_mock_catalog();
        client
    }

    /// Configures a storage directory for persisting `marketplace-lock.json` and loads existing locks.
    pub fn with_storage_dir(mut self, storage_dir: impl Into<PathBuf>) -> DcResult<Self> {
        let dir = storage_dir.into();
        let lock_path = dir.join(MARKETPLACE_LOCK_FILE_NAME);
        if let Some(doc) = read_json_optional::<LockfileDoc>(&lock_path)? {
            self.installed = doc.packages;
        }
        self.storage_dir = Some(dir);
        Ok(self)
    }

    /// Overrides the simulated host engine version (useful for engine compatibility tests).
    pub fn with_host_engine_version(mut self, version: impl Into<String>) -> Self {
        self.host_engine_version = version.into();
        self
    }

    pub fn sources(&self) -> &[RegistrySourceConfig] {
        &self.sources
    }

    /// Validates and adds a registry source configuration (rejects plaintext tokens!).
    pub fn add_source(&mut self, config: RegistrySourceConfig) -> DcResult<()> {
        config.validate()?;
        if let Some(existing) = self.sources.iter_mut().find(|s| s.id == config.id) {
            *existing = config;
        } else {
            self.sources.push(config);
        }
        Ok(())
    }

    /// Registers or replaces a package entry in the catalog.
    pub fn register_catalog_entry(
        &mut self,
        listing: MarketplaceListing,
        versions: Vec<MarketplaceVersionRecord>,
    ) {
        self.catalog
            .insert(listing.id.clone(), CatalogEntry { listing, versions });
    }

    pub fn get_listing(&self, package_id: &str) -> Option<&MarketplaceListing> {
        self.catalog.get(package_id).map(|entry| &entry.listing)
    }

    /// Searches, filters, sorts, and paginates the Marketplace catalog.
    pub fn search(&self, query: &MarketplaceSearchQuery) -> MarketplaceSearchResult {
        let enabled_kinds: BTreeSet<RegistryKind> = self
            .sources
            .iter()
            .filter(|s| s.enabled)
            .map(|s| s.kind)
            .collect();

        let needle = query.query.trim().to_ascii_lowercase();
        let mut scored: Vec<(i32, &MarketplaceListing)> = Vec::new();

        for entry in self.catalog.values() {
            let listing = &entry.listing;
            if !enabled_kinds.contains(&listing.registry) {
                continue;
            }
            if let Some(cat) = query.category
                && !listing.categories.contains(&cat)
            {
                continue;
            }
            if let Some(reg) = query.registry
                && listing.registry != reg
            {
                continue;
            }

            let score = if needle.is_empty() {
                10
            } else {
                let mut s = 0i32;
                if listing.id.to_ascii_lowercase().contains(&needle) {
                    s += 100;
                }
                if listing.name.to_ascii_lowercase().contains(&needle) {
                    s += 80;
                }
                if listing.publisher.to_ascii_lowercase().contains(&needle) {
                    s += 40;
                }
                if listing.description.to_ascii_lowercase().contains(&needle) {
                    s += 30;
                }
                if listing
                    .readme_markdown
                    .to_ascii_lowercase()
                    .contains(&needle)
                {
                    s += 10;
                }
                s
            };

            if score > 0 {
                scored.push((score, listing));
            }
        }

        match query.sort_by {
            MarketplaceSortOrder::Relevance => {
                scored.sort_by(|(sa, a), (sb, b)| {
                    sb.cmp(sa)
                        .then_with(|| b.downloads.cmp(&a.downloads))
                        .then_with(|| a.id.cmp(&b.id))
                });
            }
            MarketplaceSortOrder::Downloads => {
                scored.sort_by(|(_, a), (_, b)| {
                    b.downloads.cmp(&a.downloads).then_with(|| a.id.cmp(&b.id))
                });
            }
            MarketplaceSortOrder::Rating => {
                scored.sort_by(|(_, a), (_, b)| {
                    b.rating
                        .total_cmp(&a.rating)
                        .then_with(|| b.downloads.cmp(&a.downloads))
                        .then_with(|| a.id.cmp(&b.id))
                });
            }
            MarketplaceSortOrder::RecentlyUpdated => {
                scored.sort_by(|(_, a), (_, b)| {
                    b.updated_at
                        .cmp(&a.updated_at)
                        .then_with(|| a.id.cmp(&b.id))
                });
            }
        }

        let total_count = scored.len();
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, 100);
        let start = page.saturating_sub(1).saturating_mul(page_size);
        let items: Vec<MarketplaceListing> = scored
            .into_iter()
            .skip(start)
            .take(page_size)
            .map(|(_, listing)| listing.clone())
            .collect();
        let has_more = start.saturating_add(items.len()) < total_count;

        MarketplaceSearchResult {
            items,
            total_count,
            page,
            page_size,
            has_more,
        }
    }

    /// Installs a specific or latest version of a package after strictly verifying:
    /// 1. Engine version compatibility (`engines.devCommander`),
    /// 2. Workspace Trust for elevated permissions,
    /// 3. Explicit user approval of all declared permissions,
    /// 4. Mandatory SHA-256 checksum integrity.
    pub fn install_package(
        &mut self,
        req: &InstallPackageRequest,
    ) -> DcResult<InstalledPackageLock> {
        let entry = self.catalog.get(&req.package_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Marketplace package not found: {}", req.package_id),
            )
        })?;

        let target_version = req
            .version
            .as_deref()
            .unwrap_or(entry.listing.version.as_str());
        let ver_record = entry
            .versions
            .iter()
            .find(|v| v.version == target_version)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!(
                        "Version '{}' not found for package '{}'",
                        target_version, req.package_id
                    ),
                )
            })?;

        // 1. Engine compatibility check
        let host_ver = parse_semver(&self.host_engine_version).ok_or_else(|| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Invalid host engine version: {}", self.host_engine_version),
            )
        })?;
        match version_satisfies_requirement(host_ver, &ver_record.engine_requirement) {
            Some(true) => {}
            Some(false) => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "Package '{}' v{} requires engine '{}', current engine is '{}'",
                        req.package_id,
                        ver_record.version,
                        ver_record.engine_requirement,
                        self.host_engine_version
                    ),
                ));
            }
            None => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "Package '{}' declares invalid engine requirement '{}'",
                        req.package_id, ver_record.engine_requirement
                    ),
                ));
            }
        }

        // 2. Workspace Trust check for elevated permissions
        if !req.workspace_trusted {
            let elevated: Vec<ExtensionPermission> = entry
                .listing
                .permissions
                .iter()
                .copied()
                .filter(|&p| is_elevated_permission(p))
                .collect();
            if !elevated.is_empty() {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!(
                        "Cannot install '{}' in Restricted Mode (untrusted workspace): requires elevated permissions {:?}",
                        req.package_id, elevated
                    ),
                ));
            }
        }

        // 3. Explicit permission approval check
        let approved_set: BTreeSet<ExtensionPermission> =
            req.approved_permissions.iter().copied().collect();
        let unapproved: Vec<ExtensionPermission> = entry
            .listing
            .permissions
            .iter()
            .copied()
            .filter(|p| !approved_set.contains(p))
            .collect();
        if !unapproved.is_empty() {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Installation of '{}' requires user approval for permissions {:?}",
                    req.package_id, unapproved
                ),
            ));
        }

        // 4. Mandatory SHA-256 verification
        let payload = req
            .payload_override
            .as_deref()
            .unwrap_or(ver_record.payload_bytes.as_slice());
        verify_package_sha256(payload, &ver_record.sha256)?;

        let existing = self.installed.get(&req.package_id);
        let (previous_version, previous_sha256, pinned) = match existing {
            Some(prev) if prev.version != ver_record.version => (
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
            id: req.package_id.clone(),
            version: ver_record.version.clone(),
            pinned,
            sha256: ver_record.sha256.clone(),
            previous_version,
            previous_sha256,
            approved_permissions: entry.listing.permissions.clone(),
        };

        self.installed.insert(lock.id.clone(), lock.clone());
        self.persist_locks()?;
        Ok(lock)
    }

    /// Pins or unpins an installed package version so automatic/manual updates will not overwrite it.
    pub fn pin_version(
        &mut self,
        package_id: &str,
        pinned: bool,
    ) -> DcResult<InstalledPackageLock> {
        let lock = self.installed.get_mut(package_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Installed package not found: {package_id}"),
            )
        })?;
        lock.pinned = pinned;
        let cloned = lock.clone();
        self.persist_locks()?;
        Ok(cloned)
    }

    /// Checks installed packages against the latest catalog versions.
    pub fn check_updates(&self) -> Vec<MarketplaceUpdateInfo> {
        let mut updates = Vec::new();
        for lock in self.installed.values() {
            let Some(entry) = self.catalog.get(&lock.id) else {
                continue;
            };
            let current_sv = parse_semver(&lock.version);
            let latest_sv = parse_semver(&entry.listing.version);
            let newer = match (current_sv, latest_sv) {
                (Some(cur), Some(lat)) => lat > cur,
                _ => entry.listing.version != lock.version,
            };
            if newer {
                updates.push(MarketplaceUpdateInfo {
                    package_id: lock.id.clone(),
                    current_version: lock.version.clone(),
                    latest_version: entry.listing.version.clone(),
                    pinned: lock.pinned,
                    changelog: entry.listing.changelog_markdown.clone(),
                });
            }
        }
        updates
    }

    /// Updates an installed unpinned package to the latest verified catalog version.
    pub fn update_package(
        &mut self,
        package_id: &str,
        workspace_trusted: bool,
        approved_permissions: &[ExtensionPermission],
    ) -> DcResult<InstalledPackageLock> {
        let current = self.installed.get(package_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Installed package not found: {package_id}"),
            )
        })?;
        if current.pinned {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Package '{}' is pinned to version {}; unpin before updating",
                    package_id, current.version
                ),
            ));
        }

        let latest_version = self
            .catalog
            .get(package_id)
            .map(|entry| entry.listing.version.clone())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Marketplace package not found: {package_id}"),
                )
            })?;

        self.install_package(&InstallPackageRequest {
            package_id: package_id.to_string(),
            version: Some(latest_version),
            workspace_trusted,
            approved_permissions: approved_permissions.to_vec(),
            payload_override: None,
        })
    }

    /// Rolls an installed package back to its recorded `previous_version`, re-verifying SHA-256.
    pub fn rollback_package(&mut self, package_id: &str) -> DcResult<InstalledPackageLock> {
        let current = self.installed.get(package_id).cloned().ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Installed package not found: {package_id}"),
            )
        })?;

        let prev_ver = current.previous_version.ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Package '{package_id}' has no previous version to roll back to"),
            )
        })?;

        let entry = self.catalog.get(package_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Marketplace package not found: {package_id}"),
            )
        })?;
        let ver_record = entry
            .versions
            .iter()
            .find(|v| v.version == prev_ver)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Previous version '{prev_ver}' is unavailable for rollback"),
                )
            })?;

        verify_package_sha256(&ver_record.payload_bytes, &ver_record.sha256)?;

        let rolled_back = InstalledPackageLock {
            id: current.id,
            version: ver_record.version.clone(),
            pinned: current.pinned,
            sha256: ver_record.sha256.clone(),
            previous_version: Some(current.version),
            previous_sha256: Some(current.sha256),
            approved_permissions: current.approved_permissions,
        };

        self.installed
            .insert(rolled_back.id.clone(), rolled_back.clone());
        self.persist_locks()?;
        Ok(rolled_back)
    }

    /// Uninstalls a package and removes it from the lockfile.
    pub fn uninstall_package(&mut self, package_id: &str) -> DcResult<InstalledPackageLock> {
        let removed = self.installed.remove(package_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Installed package not found: {package_id}"),
            )
        })?;
        self.persist_locks()?;
        Ok(removed)
    }

    pub fn installed_locks(&self) -> Vec<InstalledPackageLock> {
        self.installed.values().cloned().collect()
    }

    pub fn get_installed_lock(&self, package_id: &str) -> Option<&InstalledPackageLock> {
        self.installed.get(package_id)
    }

    fn persist_locks(&self) -> DcResult<()> {
        let Some(dir) = &self.storage_dir else {
            return Ok(());
        };
        let doc = LockfileDoc {
            packages: self.installed.clone(),
        };
        atomic_write_json(&dir.join(MARKETPLACE_LOCK_FILE_NAME), &doc)
    }

    fn seed_mock_catalog(&mut self) {
        let make_ver = |pkg_id: &str, ver: &str, engine: &str, released: &str, log: &str| {
            let payload = format!("dc-ext-pkg:{pkg_id}:{ver}:verified").into_bytes();
            let sha256 = compute_sha256_hex(&payload);
            MarketplaceVersionRecord {
                version: ver.to_string(),
                engine_requirement: engine.to_string(),
                sha256,
                released_at: released.to_string(),
                changelog: log.to_string(),
                payload_bytes: payload,
            }
        };

        let mut add = |id: &str,
                       name: &str,
                       publisher: &str,
                       verified: bool,
                       desc: &str,
                       categories: Vec<MarketplaceCategory>,
                       registry: RegistryKind,
                       downloads: u64,
                       rating: f64,
                       permissions: Vec<ExtensionPermission>,
                       versions: Vec<MarketplaceVersionRecord>| {
            let Some(latest) = versions.last() else {
                return;
            };
            let available_versions = versions.iter().map(|v| v.version.clone()).collect();
            let listing = MarketplaceListing {
                id: id.to_string(),
                name: name.to_string(),
                publisher: publisher.to_string(),
                verified_publisher: verified,
                version: latest.version.clone(),
                available_versions,
                description: desc.to_string(),
                readme_markdown: format!("# {name}\n\n{desc}\n"),
                changelog_markdown: latest.changelog.clone(),
                categories,
                registry,
                downloads,
                rating,
                updated_at: latest.released_at.clone(),
                engine_requirement: latest.engine_requirement.clone(),
                sha256: latest.sha256.clone(),
                permissions,
            };
            self.register_catalog_entry(listing, versions);
        };

        add(
            "dev-commander.catppuccin-pro-themes",
            "Catppuccin Pro Theme Suite",
            "dev-commander",
            true,
            "WCAG-AA audited Mocha, Macchiato, Frappe, and Latte themes for IDE UI and Super-Editor.",
            vec![MarketplaceCategory::Themes],
            RegistryKind::OpenVsx,
            482_100,
            4.9,
            vec![],
            vec![
                make_ver(
                    "dev-commander.catppuccin-pro-themes",
                    "1.1.0",
                    ">=0.1.0",
                    "2026-09-10",
                    "Initial Latte & Mocha token pack.",
                ),
                make_ver(
                    "dev-commander.catppuccin-pro-themes",
                    "1.2.0",
                    ">=0.1.0",
                    "2026-11-28",
                    "Added high-contrast diff gutter and terminal ANSI palette.",
                ),
            ],
        );

        add(
            "dev-commander.material-icons-pack",
            "Material File & Folder Icons",
            "open-vsx-community",
            true,
            "Crisp SVG file-type and folder icon theme tuned for Angular, Rust, Docker, and SQL workspaces.",
            vec![MarketplaceCategory::Icons],
            RegistryKind::OpenVsx,
            915_400,
            4.8,
            vec![],
            vec![make_ver(
                "dev-commander.material-icons-pack",
                "2.4.1",
                ">=0.1.0",
                "2026-11-15",
                "Added Angular 22 standalone and Tauri 2 manifest icons.",
            )],
        );

        add(
            "dev-commander.rust-syntax-plus",
            "Rust & Cargo Language Pack",
            "dev-commander",
            true,
            "Enhanced Rust Edition 2024 grammar, Cargo.toml snippets, and doc-test live templates.",
            vec![
                MarketplaceCategory::Languages,
                MarketplaceCategory::Snippets,
            ],
            RegistryKind::DevCommander,
            310_000,
            4.95,
            vec![ExtensionPermission::WorkspaceRead],
            vec![make_ver(
                "dev-commander.rust-syntax-plus",
                "1.5.0",
                ">=0.1.0",
                "2026-11-22",
                "Edition 2024 let-chains and async closure templates.",
            )],
        );

        add(
            "dev-commander.biome-lsp",
            "Biome LSP & Formatter",
            "biomejs",
            true,
            "Ultra-fast Biome language server, diagnostics, and format-on-save for TypeScript, JSON, and CSS.",
            vec![
                MarketplaceCategory::Lsp,
                MarketplaceCategory::LintersAndFormatters,
            ],
            RegistryKind::DevCommander,
            274_500,
            4.85,
            vec![
                ExtensionPermission::WorkspaceRead,
                ExtensionPermission::WorkspaceWrite,
                ExtensionPermission::SpawnLanguageServer,
            ],
            vec![
                make_ver(
                    "dev-commander.biome-lsp",
                    "1.9.0",
                    ">=0.1.0",
                    "2026-10-02",
                    "Added CSS lint rules.",
                ),
                make_ver(
                    "dev-commander.biome-lsp",
                    "2.0.0",
                    ">=0.1.0",
                    "2026-12-01",
                    "Biome 2.0 type-aware linting and multi-file organize imports.",
                ),
            ],
        );

        add(
            "dev-commander.git-lens-pro",
            "Git Graph & Blame Insights",
            "dev-commander",
            true,
            "Inline blame heatmaps, branch compare actions, and worktree quick switcher.",
            vec![MarketplaceCategory::Git],
            RegistryKind::DevCommander,
            520_800,
            4.7,
            vec![ExtensionPermission::WorkspaceRead],
            vec![make_ver(
                "dev-commander.git-lens-pro",
                "3.1.2",
                ">=0.1.0",
                "2026-11-29",
                "Improved multi-root repository graph filters.",
            )],
        );

        add(
            "dev-commander.mcp-postgres-assistant",
            "MCP Postgres & SQL AI Bridge",
            "enterprise-team",
            true,
            "Read-only schema introspection and query explanation over MCP for PostgreSQL databases.",
            vec![MarketplaceCategory::AiAndMcp, MarketplaceCategory::Tools],
            RegistryKind::Private,
            42_300,
            4.9,
            vec![ExtensionPermission::McpServer, ExtensionPermission::Network],
            vec![make_ver(
                "dev-commander.mcp-postgres-assistant",
                "1.0.4",
                ">=0.1.0",
                "2026-12-02",
                "Enforced read-only transaction default and secret scrubbing.",
            )],
        );

        add(
            "dev-commander.webstorm-keymap-plus",
            "WebStorm & IntelliJ Keymap Extras",
            "dev-commander",
            true,
            "Extended JetBrains-style navigation, refactoring, and tool-window shortcut bindings.",
            vec![MarketplaceCategory::Keymaps],
            RegistryKind::DevCommander,
            198_200,
            4.75,
            vec![],
            vec![make_ver(
                "dev-commander.webstorm-keymap-plus",
                "1.3.0",
                ">=0.1.0",
                "2026-10-18",
                "Added macOS and Windows split-editor chords.",
            )],
        );
    }
}

/// Parses and merges workspace extension recommendations from `.dev-commander/extensions.json`
/// and `.vscode/extensions.json` (JSONC-safe).
pub fn parse_workspace_recommendations(
    workspace_root: &Path,
) -> DcResult<WorkspaceRecommendations> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let candidates = [
        (
            workspace_root
                .join(".dev-commander")
                .join("extensions.json"),
            ".dev-commander/extensions.json",
        ),
        (
            workspace_root.join(".vscode").join("extensions.json"),
            ".vscode/extensions.json",
        ),
    ];

    let mut raw_recommended: Vec<String> = Vec::new();
    let mut unwanted_set: BTreeSet<String> = BTreeSet::new();
    let mut sources: Vec<String> = Vec::new();

    for (path, label) in candidates {
        if !path.is_file() {
            continue;
        }
        let content = fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
        let cleaned = strip_jsonc(&content);
        let parsed: serde_json::Value = serde_json::from_str(&cleaned).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid JSONC in {label}: {err}"),
                &path,
            )
        })?;

        sources.push(label.to_string());

        if let Some(arr) = parsed.get("recommendations").and_then(|v| v.as_array()) {
            for item in arr.iter().filter_map(|v| v.as_str()) {
                let id = item.trim();
                if !id.is_empty() {
                    raw_recommended.push(id.to_string());
                }
            }
        }
        if let Some(arr) = parsed
            .get("unwantedRecommendations")
            .and_then(|v| v.as_array())
        {
            for item in arr.iter().filter_map(|v| v.as_str()) {
                let id = item.trim();
                if !id.is_empty() {
                    unwanted_set.insert(id.to_string());
                }
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut recommendations = Vec::new();
    for id in raw_recommended {
        let lower = id.to_ascii_lowercase();
        let is_unwanted = unwanted_set.iter().any(|u| u.eq_ignore_ascii_case(&id));
        if !is_unwanted && seen.insert(lower) {
            recommendations.push(id);
        }
    }

    Ok(WorkspaceRecommendations {
        recommendations,
        unwanted_recommendations: unwanted_set.into_iter().collect(),
        sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn pure_rust_sha256_matches_nist_vectors_and_rejects_tampering() {
        // Official FIPS 180-4 / NIST test vectors
        assert_eq!(
            compute_sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            compute_sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            compute_sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let payload = b"valid-package-archive";
        let digest = compute_sha256_hex(payload);
        verify_package_sha256(payload, &digest).expect("valid digest passes");

        let err = verify_package_sha256(b"tampered-package-archive", &digest)
            .expect_err("tampered payload must fail");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
    }

    #[test]
    fn registry_source_config_rejects_plaintext_tokens_and_url_credentials() {
        let bad_token = RegistrySourceConfig {
            id: "corp".to_string(),
            name: "Corp".to_string(),
            kind: RegistryKind::Private,
            base_url: "https://registry.corp.example".to_string(),
            enabled: true,
            auth_keyring_key: Some("ghp_plainSecretToken123456".to_string()),
        };
        assert!(bad_token.validate().is_err());
        let dbg = format!("{bad_token:?}");
        assert!(!dbg.contains("ghp_plainSecretToken123456"));

        let bad_url = RegistrySourceConfig {
            id: "corp2".to_string(),
            name: "Corp 2".to_string(),
            kind: RegistryKind::Private,
            base_url: "https://user:secretpass@registry.corp.example".to_string(),
            enabled: true,
            auth_keyring_key: None,
        };
        assert!(bad_url.validate().is_err());

        let valid = RegistrySourceConfig {
            id: "corp-ok".to_string(),
            name: "Corp OK".to_string(),
            kind: RegistryKind::Private,
            base_url: "https://registry.corp.example/api".to_string(),
            enabled: true,
            auth_keyring_key: Some("CORP_EXT_KEYRING_REF".to_string()),
        };
        valid.validate().expect("valid keyring ref passes");
    }

    #[test]
    fn search_filters_sorts_and_paginates_mock_catalog() {
        let client = MarketplaceClient::new_offline_mock();

        let all = client.search(&MarketplaceSearchQuery {
            page: 1,
            page_size: 3,
            sort_by: MarketplaceSortOrder::Downloads,
            ..MarketplaceSearchQuery::default()
        });
        assert_eq!(all.items.len(), 3);
        assert!(all.total_count >= 7);
        assert!(all.has_more);
        assert!(all.items[0].downloads >= all.items[1].downloads);

        let lsp_only = client.search(&MarketplaceSearchQuery {
            category: Some(MarketplaceCategory::Lsp),
            ..MarketplaceSearchQuery::default()
        });
        assert_eq!(lsp_only.items.len(), 1);
        assert_eq!(lsp_only.items[0].id, "dev-commander.biome-lsp");

        let ai_only = client.search(&MarketplaceSearchQuery {
            category: Some(MarketplaceCategory::AiAndMcp),
            registry: Some(RegistryKind::Private),
            ..MarketplaceSearchQuery::default()
        });
        assert_eq!(ai_only.items.len(), 1);
        assert_eq!(ai_only.items[0].id, "dev-commander.mcp-postgres-assistant");
    }

    #[test]
    fn install_rejects_sha256_tampering_untrusted_workspace_and_unapproved_permissions() {
        let dir = TempDir::new().expect("storage temp dir");
        let mut client = MarketplaceClient::new_offline_mock()
            .with_storage_dir(dir.path())
            .expect("client with storage");

        // 1. Tampered bytes MUST be rejected
        let tamper_err = client
            .install_package(&InstallPackageRequest {
                package_id: "dev-commander.catppuccin-pro-themes".to_string(),
                version: Some("1.2.0".to_string()),
                workspace_trusted: true,
                approved_permissions: vec![],
                payload_override: Some(b"malicious-tampered-bytes".to_vec()),
            })
            .expect_err("tampered package must fail");
        assert_eq!(tamper_err.code, DcErrorCode::InvalidInput);
        assert!(client.installed_locks().is_empty());

        // 2. Elevated permissions MUST be rejected in untrusted workspace (Restricted Mode)
        let untrusted_err = client
            .install_package(&InstallPackageRequest {
                package_id: "dev-commander.mcp-postgres-assistant".to_string(),
                version: None,
                workspace_trusted: false,
                approved_permissions: vec![
                    ExtensionPermission::McpServer,
                    ExtensionPermission::Network,
                ],
                payload_override: None,
            })
            .expect_err("untrusted workspace must reject elevated extension");
        assert_eq!(untrusted_err.code, DcErrorCode::PermissionDenied);

        // 3. Missing permission approval MUST be rejected even in trusted workspace
        let unapproved_err = client
            .install_package(&InstallPackageRequest {
                package_id: "dev-commander.biome-lsp".to_string(),
                version: None,
                workspace_trusted: true,
                approved_permissions: vec![ExtensionPermission::WorkspaceRead],
                payload_override: None,
            })
            .expect_err("missing permissions must fail");
        assert_eq!(unapproved_err.code, DcErrorCode::PermissionDenied);

        // 4. Incompatible engine version MUST be rejected
        let mut future_client = MarketplaceClient::new_offline_mock();
        let mut future_listing = future_client
            .get_listing("dev-commander.catppuccin-pro-themes")
            .expect("theme listing")
            .clone();
        future_listing.id = "acme.future-only".to_string();
        future_listing.version = "1.0.0".to_string();
        future_listing.engine_requirement = ">=99.0.0".to_string();
        let bytes = b"future".to_vec();
        let sha = compute_sha256_hex(&bytes);
        future_listing.sha256 = sha.clone();
        future_client.register_catalog_entry(
            future_listing,
            vec![MarketplaceVersionRecord {
                version: "1.0.0".to_string(),
                engine_requirement: ">=99.0.0".to_string(),
                sha256: sha,
                released_at: "2026-12-01".to_string(),
                changelog: "Future".to_string(),
                payload_bytes: bytes,
            }],
        );
        let engine_err = future_client
            .install_package(&InstallPackageRequest {
                package_id: "acme.future-only".to_string(),
                version: None,
                workspace_trusted: true,
                approved_permissions: vec![],
                payload_override: None,
            })
            .expect_err("incompatible engine must fail");
        assert_eq!(engine_err.code, DcErrorCode::InvalidInput);
    }

    #[test]
    fn install_pin_update_rollback_and_persist_lockfile_roundtrip() {
        let dir = TempDir::new().expect("storage temp dir");
        let mut client = MarketplaceClient::new_offline_mock()
            .with_storage_dir(dir.path())
            .expect("client with storage");

        let pkg_id = "dev-commander.catppuccin-pro-themes";
        let installed = client
            .install_package(&InstallPackageRequest {
                package_id: pkg_id.to_string(),
                version: Some("1.1.0".to_string()),
                workspace_trusted: false, // Zero elevated permissions, safe in Restricted Mode
                approved_permissions: vec![],
                payload_override: None,
            })
            .expect("install 1.1.0");
        assert_eq!(installed.version, "1.1.0");

        let updates = client.check_updates();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].latest_version, "1.2.0");

        // Pinning blocks updates
        client.pin_version(pkg_id, true).expect("pin");
        let pin_err = client
            .update_package(pkg_id, true, &[])
            .expect_err("pinned package must refuse update");
        assert_eq!(pin_err.code, DcErrorCode::PermissionDenied);

        // Unpin, update to 1.2.0, then roll back to 1.1.0
        client.pin_version(pkg_id, false).expect("unpin");
        let updated = client
            .update_package(pkg_id, true, &[])
            .expect("update to 1.2.0");
        assert_eq!(updated.version, "1.2.0");
        assert_eq!(updated.previous_version.as_deref(), Some("1.1.0"));

        let rolled = client.rollback_package(pkg_id).expect("rollback to 1.1.0");
        assert_eq!(rolled.version, "1.1.0");
        assert_eq!(rolled.previous_version.as_deref(), Some("1.2.0"));

        // Lockfile persisted to disk and reloads cleanly
        let reloaded = MarketplaceClient::new_offline_mock()
            .with_storage_dir(dir.path())
            .expect("reload client");
        assert_eq!(
            reloaded
                .get_installed_lock(pkg_id)
                .map(|l| l.version.as_str()),
            Some("1.1.0")
        );
    }

    #[test]
    fn parses_workspace_recommendations_from_dev_commander_and_vscode_jsonc() {
        let ws = TempDir::new().expect("ws temp dir");
        fs::create_dir_all(ws.path().join(".dev-commander")).expect("mkdir .dev-commander");
        fs::create_dir_all(ws.path().join(".vscode")).expect("mkdir .vscode");

        fs::write(
            ws.path().join(".dev-commander/extensions.json"),
            r#"{
              // Dev Commander native recommendations
              "recommendations": [
                "dev-commander.biome-lsp",
                "dev-commander.rust-syntax-plus",
              ],
              "unwantedRecommendations": ["legacy.deprecated-linter"]
            }"#,
        )
        .expect("write dc extensions.json");

        fs::write(
            ws.path().join(".vscode/extensions.json"),
            r#"{
              "recommendations": [
                "dev-commander.rust-syntax-plus",
                "dev-commander.material-icons-pack",
                "legacy.deprecated-linter"
              ]
            }"#,
        )
        .expect("write vscode extensions.json");

        let recs = parse_workspace_recommendations(ws.path()).expect("parse recommendations");
        assert_eq!(recs.sources.len(), 2);
        assert_eq!(
            recs.recommendations,
            vec![
                "dev-commander.biome-lsp".to_string(),
                "dev-commander.rust-syntax-plus".to_string(),
                "dev-commander.material-icons-pack".to_string(),
            ]
        );
        assert_eq!(
            recs.unwanted_recommendations,
            vec!["legacy.deprecated-linter".to_string()]
        );
    }
}
