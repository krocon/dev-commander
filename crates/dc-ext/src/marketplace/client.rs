use super::models::{
    CatalogEntry, InstallPackageRequest, InstalledPackageLock, LockfileDoc, MarketplaceListing,
    MarketplaceSearchQuery, MarketplaceSearchResult, MarketplaceSortOrder, MarketplaceUpdateInfo,
    MarketplaceVersionRecord, RegistryKind, RegistrySourceConfig,
};
use super::{MARKETPLACE_LOCK_FILE_NAME, is_elevated_permission, verify_package_sha256};
use crate::models::{CURRENT_ENGINE_VERSION, ExtensionPermission};
use crate::registry::{parse_semver, version_satisfies_requirement};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Offline-capable Marketplace Registry Client supporting Open VSX, Dev Commander Registry,
/// private enterprise registries, SHA-256 verification, Workspace Trust, pinning, update, and rollback.
#[derive(Debug, Clone)]
pub struct MarketplaceClient {
    pub(super) sources: Vec<RegistrySourceConfig>,
    pub(super) catalog: BTreeMap<String, CatalogEntry>,
    pub(super) installed: BTreeMap<String, InstalledPackageLock>,
    pub(super) storage_dir: Option<PathBuf>,
    pub(super) host_engine_version: String,
}

impl Default for MarketplaceClient {
    fn default() -> Self {
        Self::new()
    }
}

impl MarketplaceClient {
    /// Creates an honest empty [`MarketplaceClient`] configured only with the real Open VSX
    /// registry source and no fictitious catalog entries.
    pub fn new() -> Self {
        Self {
            sources: vec![RegistrySourceConfig {
                id: "open-vsx".to_string(),
                name: "Open VSX Registry".to_string(),
                kind: RegistryKind::OpenVsx,
                base_url: "https://open-vsx.org/api".to_string(),
                enabled: true,
                auth_keyring_key: None,
            }],
            catalog: BTreeMap::new(),
            installed: BTreeMap::new(),
            storage_dir: None,
            host_engine_version: CURRENT_ENGINE_VERSION.to_string(),
        }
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
}
