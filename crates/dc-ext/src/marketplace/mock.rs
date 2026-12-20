use super::client::MarketplaceClient;
use super::compute_sha256_hex;
use super::models::{
    MarketplaceCategory, MarketplaceListing, MarketplaceVersionRecord, RegistryKind,
    RegistrySourceConfig,
};
use crate::models::{CURRENT_ENGINE_VERSION, ExtensionPermission};
use std::collections::BTreeMap;

impl MarketplaceClient {
    /// Creates an offline/mock [`MarketplaceClient`] preloaded with curated packages for unit tests.
    pub fn new_offline_mock() -> Self {
        let sources = vec![
            RegistrySourceConfig {
                id: "static-test-registry".to_string(),
                name: "Static Test Registry".to_string(),
                kind: RegistryKind::DevCommander,
                base_url: "https://static-registry.example.invalid/v1".to_string(),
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
