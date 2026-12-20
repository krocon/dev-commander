use super::*;
use std::fs;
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
fn default_marketplace_client_is_empty_and_has_no_fictitious_registries() {
    let client = MarketplaceClient::default();
    assert!(
        client
            .search(&MarketplaceSearchQuery::default())
            .items
            .is_empty(),
        "default MarketplaceClient must not preload fictitious catalog entries"
    );
    assert!(
        client
            .sources()
            .iter()
            .all(|s| !s.base_url.contains("devcommander.dev")
                && !s.base_url.contains("internal.example")),
        "default MarketplaceClient must not reference fictitious registry hosts"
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
