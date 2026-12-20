//! Plugin Marketplace registry client, SHA-256 integrity verifier, lifecycle manager,
//! and workspace extension recommendations parser (`crates/dc-ext`, Prompt 041).

mod client;
mod models;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

pub use client::MarketplaceClient;
pub use models::{
    InstallPackageRequest, InstalledPackageLock, MarketplaceCategory, MarketplaceListing,
    MarketplaceSearchQuery, MarketplaceSearchResult, MarketplaceSortOrder, MarketplaceUpdateInfo,
    MarketplaceVersionRecord, RegistryKind, RegistrySourceConfig, WorkspaceRecommendations,
};

use crate::models::ExtensionPermission;
use dc_core::{DcError, DcErrorCode, DcResult};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Persisted marketplace package lockfile name inside an extensions directory.
pub const MARKETPLACE_LOCK_FILE_NAME: &str = "marketplace-lock.json";

/// Computes the lowercase 64-character hex SHA-256 digest of `data` using workspace crate `sha2`.
pub fn compute_sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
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
            | ExtensionPermission::ProcessSpawn
            | ExtensionPermission::DebugAdapter
            | ExtensionPermission::TestRunner
            | ExtensionPermission::AcpAgent
            | ExtensionPermission::WasmExecution
    )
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
    crate::static_registry::parse_workspace_recommendations_unified(workspace_root)
}
