//! Declarative extension registry and VS Code / WebStorm configuration importer (`crates/dc-ext`).

pub mod host;
pub mod importer;
pub mod language_packs;
pub mod marketplace;
pub mod models;
pub mod open_vsx;
pub mod registry;
pub mod wasm_runtime;

pub use host::{
    EXTENSION_ARCHIVE_FORMAT, EXTENSION_HOST_API_VERSION, EditorDecorationState, ExtensionOp,
    HostCapability, PackedExtensionArchive, RegisteredHostCommand, SandboxExecutionError,
    SandboxHostState, SandboxLimits, SandboxedExtensionHost, SandboxedExtensionPackage,
    StatusBarItemState, WASM_MAGIC_HEADER, WASM_MINIMAL_MODULE, pack_extension_manifest_archive,
    sample_wasm_extension_package, scaffold_extension_template,
};
pub use importer::{
    check_theme_tokens_contrast, import_vscode_keybindings_json, import_vscode_launch_json,
    import_vscode_snippets_json, import_vscode_tasks_json, import_vscode_theme_json,
    import_webstorm_live_templates_xml, normalize_hex_color, preview_vscode_migration,
    run_migration_import, strip_jsonc,
};
pub use language_packs::{
    InstalledLanguagePackResult, LANGUAGE_PACK_FALLBACK_MANIFEST_FILE, LANGUAGE_PACK_MANIFEST_FILE,
    LANGUAGE_PACKS_STATE_FILE, LanguagePacksStateFile, install_language_pack_extension,
    is_valid_language_pack_id, language_packs_root, language_packs_state_path,
    set_language_pack_enabled, sync_language_packs_into_registry,
    uninstall_language_pack_extension,
};
pub use marketplace::{
    InstallPackageRequest, InstalledPackageLock, MARKETPLACE_LOCK_FILE_NAME, MarketplaceCategory,
    MarketplaceClient, MarketplaceListing, MarketplaceSearchQuery, MarketplaceSearchResult,
    MarketplaceSortOrder, MarketplaceUpdateInfo, MarketplaceVersionRecord, RegistryKind,
    RegistrySourceConfig, WorkspaceRecommendations, compute_sha256_hex, is_elevated_permission,
    parse_workspace_recommendations, verify_package_sha256,
};
pub use models::{
    ActiveContributions, AutoClosingPair, CURRENT_ENGINE_VERSION, CommandContribution,
    DEFAULT_PROFILE_ID, EXTENSION_MANIFEST_FILE_NAME, EXTENSIONS_STATE_FILE_NAME,
    ExtensionContributes, ExtensionEngines, ExtensionManifest, ExtensionPermission,
    ExtensionRegistryState, ExtensionSource, ExtensionValidationIssue, IconThemeContribution,
    ImportItemKind, ImportPreviewItem, ImportSourceIde, ImportedKeybinding, ImportedLaunchConfig,
    ImportedSnippet, ImportedTaskConfig, ImportedThemeTokens, InstalledExtension,
    KeybindingImportResult, KeymapBindingContribution, KeymapContribution, LanguageContribution,
    LanguageServerContribution, McpServerContribution, MigrationImportReport, PanelContribution,
    PanelLocation, SnippetContribution, ThemeContrastCheck, ThemeContribution, ValidationSeverity,
};
pub use open_vsx::{
    DEFAULT_OPEN_VSX_BASE_URL, InstalledVsixResult, MAX_VSIX_DOWNLOAD_BYTES,
    MAX_VSIX_EXTRACT_BYTES, MAX_VSIX_EXTRACT_FILES, OpenVsxClient, OpenVsxExtensionDetails,
    VsixInstallRequest, extract_vsix_safely, list_installed_marketplace_locks,
    pin_installed_marketplace_package, uninstall_marketplace_package,
};
pub use registry::{
    SAMPLE_LANGUAGE_PACK_ID, SemVer, builtin_extensions, collect_active_contributions,
    collect_active_contributions_for_profile, discover_extensions, install_extension_from_dir,
    is_extension_enabled, is_valid_extension_id, is_validation_passing, load_extension_from_dir,
    load_manifest_from_dir, load_registry_state, parse_semver, save_registry_state,
    set_extension_enabled, uninstall_extension, validate_manifest, validate_manifest_with_engine,
    version_satisfies_requirement,
};
pub use wasm_runtime::{
    INFINITE_LOOP_WASM_BINARY, SAMPLE_TODO_LENS_WAT, execute_wasm_in_wasmi, run_wasm_security_probe,
};

#[cfg(test)]
mod tests {
    use super::*;
    use dc_core::{ConflictKind, DcErrorCode, KeyBindingEntry, ThemeMode};
    use std::collections::BTreeMap;
    use std::fs;
    use tempfile::TempDir;

    fn minimal_valid_manifest(id: &str) -> ExtensionManifest {
        ExtensionManifest {
            id: id.to_string(),
            name: "Demo Extension".to_string(),
            version: "1.2.3".to_string(),
            publisher: "acme".to_string(),
            description: "A test extension".to_string(),
            license: "MIT".to_string(),
            icon: None,
            readme_path: None,
            categories: vec!["Snippets".to_string()],
            engines: ExtensionEngines {
                dev_commander: ">=0.1.0".to_string(),
            },
            permissions: Vec::new(),
            contributes: ExtensionContributes::default(),
        }
    }

    #[test]
    fn builtin_sample_language_pack_is_valid_and_passes_wcag_aa() {
        let builtins = builtin_extensions();
        let pack = builtins
            .iter()
            .find(|ext| ext.manifest.id == SAMPLE_LANGUAGE_PACK_ID)
            .expect("built-in sample language pack present");

        assert!(pack.valid);
        assert!(pack.enabled);
        assert_eq!(pack.source, ExtensionSource::BuiltIn);
        assert!(
            pack.issues.is_empty(),
            "built-in sample pack should have zero issues/warnings, got: {:?}",
            pack.issues
        );
        assert_eq!(pack.manifest.contributes.themes.len(), 1);
        assert_eq!(pack.manifest.contributes.themes[0].id, "nordic-aurora");
        assert_eq!(pack.manifest.contributes.languages.len(), 1);
        assert_eq!(pack.manifest.contributes.languages[0].id, "dclang");
        assert!(pack.manifest.contributes.snippets.len() >= 2);
        assert!(!pack.manifest.contributes.live_templates.is_empty());
        assert!(!pack.manifest.contributes.commands.is_empty());
        assert!(
            pack.readme_markdown
                .as_deref()
                .is_some_and(|md| md.contains("Nordic Aurora"))
        );

        let (checks, warnings) =
            check_theme_tokens_contrast(&pack.manifest.contributes.themes[0].tokens);
        assert_eq!(checks.len(), 6);
        assert!(warnings.is_empty());
        assert!(checks.iter().all(|c| c.passes_wcag_aa));
    }

    #[test]
    fn semver_parser_and_engine_range_checks_work_accurately() {
        let v010 = parse_semver("0.1.0").expect("0.1.0");
        assert_eq!(
            v010,
            SemVer {
                major: 0,
                minor: 1,
                patch: 0
            }
        );
        assert!(parse_semver("1.2.3-beta.1+build42").is_some());
        assert!(parse_semver("1.2").is_none());
        assert!(parse_semver("abc").is_none());

        assert_eq!(version_satisfies_requirement(v010, "*"), Some(true));
        assert_eq!(version_satisfies_requirement(v010, ">=0.1.0"), Some(true));
        assert_eq!(version_satisfies_requirement(v010, "^0.1.0"), Some(true));
        assert_eq!(version_satisfies_requirement(v010, "~0.1.0"), Some(true));
        assert_eq!(
            version_satisfies_requirement(v010, ">=0.1.0 <1.0.0"),
            Some(true)
        );
        assert_eq!(version_satisfies_requirement(v010, ">=0.2.0"), Some(false));
        assert_eq!(version_satisfies_requirement(v010, "^1.0.0"), Some(false));
        assert_eq!(version_satisfies_requirement(v010, "invalid"), None);
    }

    #[test]
    fn manifest_validation_catches_bad_id_version_engine_permissions_csp_and_secrets() {
        let mut bad = minimal_valid_manifest("Invalid/ID");
        bad.version = "not-semver".to_string();
        bad.engines.dev_commander = ">=9.0.0".to_string();
        bad.readme_path = Some("../secret.md".to_string());
        bad.contributes
            .language_servers
            .push(LanguageServerContribution {
                id: "pyright".to_string(),
                name: "Pyright".to_string(),
                languages: vec!["python".to_string()],
                command: "pyright-langserver".to_string(),
                args: vec!["--stdio".to_string()],
                initialization_options: None,
            });
        bad.contributes.mcp_servers.push(McpServerContribution {
            id: "leaky-mcp".to_string(),
            name: "Leaky".to_string(),
            command: "node".to_string(),
            args: vec!["--key".to_string(), "sk-ant-api03-leak".to_string()],
            description: None,
            expose_ide_context_opt_in: false,
        });
        bad.contributes.panels.push(PanelContribution {
            id: "bad-panel".to_string(),
            title: "Bad Panel".to_string(),
            icon: None,
            location: PanelLocation::Right,
            entry_html: "../escape.html".to_string(),
            csp: "default-src 'self' 'unsafe-eval'".to_string(),
        });

        let issues = validate_manifest_with_engine(&bad, "0.1.0");
        assert!(!is_validation_passing(&issues));

        let codes: Vec<&str> = issues.iter().map(|i| i.code.as_str()).collect();
        assert!(codes.contains(&"invalidId"));
        assert!(codes.contains(&"invalidVersion"));
        assert!(codes.contains(&"incompatibleEngine"));
        assert!(codes.contains(&"unsafePath"));
        assert!(codes.contains(&"missingPermission"));
        assert!(codes.contains(&"secretInArgs"));
        assert!(codes.contains(&"unsafeCsp"));

        // Granting required permissions and fixing fields makes it pass cleanly.
        let mut fixed = minimal_valid_manifest("acme.full-stack-pack");
        fixed.permissions = vec![
            ExtensionPermission::SpawnLanguageServer,
            ExtensionPermission::McpServer,
            ExtensionPermission::WebviewPanel,
        ];
        fixed
            .contributes
            .language_servers
            .push(LanguageServerContribution {
                id: "gopls".to_string(),
                name: "gopls".to_string(),
                languages: vec!["go".to_string()],
                command: "gopls".to_string(),
                args: vec!["serve".to_string()],
                initialization_options: None,
            });
        fixed.contributes.mcp_servers.push(McpServerContribution {
            id: "docs-mcp".to_string(),
            name: "Docs MCP".to_string(),
            command: "npx".to_string(),
            args: vec!["-y".to_string(), "@acme/docs-mcp".to_string()],
            description: Some("Local docs lookup".to_string()),
            expose_ide_context_opt_in: false,
        });
        fixed.contributes.panels.push(PanelContribution {
            id: "metrics-panel".to_string(),
            title: "Metrics".to_string(),
            icon: Some("activity".to_string()),
            location: PanelLocation::Bottom,
            entry_html: "panel/index.html".to_string(),
            csp: "default-src 'none'; style-src 'self'; script-src 'self'".to_string(),
        });

        let fixed_issues = validate_manifest_with_engine(&fixed, "0.1.0");
        assert!(fixed_issues.is_empty(), "got issues: {fixed_issues:?}");
    }

    #[test]
    fn low_contrast_theme_emits_wcag_warning_without_blocking_load() {
        let mut manifest = minimal_valid_manifest("acme.low-contrast");
        let mut tokens = BTreeMap::new();
        tokens.insert("--dc-bg-surface".to_string(), "#222222".to_string());
        tokens.insert("--dc-text".to_string(), "#3a3a3a".to_string());
        tokens.insert("--ed-bg".to_string(), "#ffffff".to_string());
        tokens.insert("--ed-text".to_string(), "#dddddd".to_string());
        manifest.contributes.themes.push(ThemeContribution {
            id: "washed-out".to_string(),
            label: "Washed Out".to_string(),
            mode: ThemeMode::Dark,
            path: None,
            tokens,
            description: None,
        });

        let issues = validate_manifest(&manifest);
        assert!(
            is_validation_passing(&issues),
            "WCAG warning must not block extension validity"
        );
        assert_eq!(issues.len(), 2);
        assert!(
            issues
                .iter()
                .all(|i| i.severity == ValidationSeverity::Warning
                    && i.code == "wcagContrastWarning")
        );
    }

    #[test]
    fn discovers_global_workspace_duplicates_malformed_and_file_backed_themes() {
        let dir = TempDir::new().expect("temp dir");
        let global_dir = dir.path().join("global-ext");
        let workspace_dir = dir.path().join("ws-ext");

        // 1. Valid global extension with file-backed VS Code theme & README
        let ext_a_dir = global_dir.join("acme.theme-pack");
        fs::create_dir_all(ext_a_dir.join("themes")).expect("create ext_a");
        let mut ext_a = minimal_valid_manifest("acme.theme-pack");
        ext_a.contributes.themes.push(ThemeContribution {
            id: "midnight-file".to_string(),
            label: "Midnight File".to_string(),
            mode: ThemeMode::Dark,
            path: Some("themes/midnight.json".to_string()),
            tokens: BTreeMap::new(),
            description: None,
        });
        fs::write(
            ext_a_dir.join(EXTENSION_MANIFEST_FILE_NAME),
            serde_json::to_string_pretty(&ext_a).expect("serialize ext_a"),
        )
        .expect("write ext_a manifest");
        fs::write(
            ext_a_dir.join("themes/midnight.json"),
            r##"{
              "name": "Midnight File",
              "type": "dark",
              "colors": {
                "editor.background": "#10141f",
                "editor.foreground": "#eef2ff",
                "sideBar.background": "#151a28",
                "foreground": "#eef2ff",
                "focusBorder": "#60a5fa"
              }
            }"##,
        )
        .expect("write theme file");
        fs::write(ext_a_dir.join("README.md"), "# Midnight Theme Pack").expect("write readme");

        // 2. Malformed extension in global dir (must not crash sibling loading)
        let broken_dir = global_dir.join("broken-ext");
        fs::create_dir_all(&broken_dir).expect("create broken_dir");
        fs::write(broken_dir.join(EXTENSION_MANIFEST_FILE_NAME), "{ not valid")
            .expect("write broken manifest");

        // 3. Duplicate ID in workspace dir shadowing acme.theme-pack
        let dup_dir = workspace_dir.join("acme.theme-pack-dup");
        fs::create_dir_all(&dup_dir).expect("create dup_dir");
        fs::write(
            dup_dir.join(EXTENSION_MANIFEST_FILE_NAME),
            serde_json::to_string_pretty(&minimal_valid_manifest("acme.theme-pack"))
                .expect("serialize dup"),
        )
        .expect("write dup manifest");

        let state = ExtensionRegistryState::default();
        let loaded = discover_extensions(
            Some(&global_dir),
            Some(&workspace_dir),
            &[],
            &state,
            Some("default"),
        )
        .expect("discover extensions");

        // Built-in + acme.theme-pack + broken-ext + workspace duplicate
        assert_eq!(loaded.len(), 4);

        let global_pack = loaded
            .iter()
            .find(|e| e.manifest.id == "acme.theme-pack" && e.source == ExtensionSource::Global)
            .expect("global pack");
        assert!(global_pack.valid);
        assert!(global_pack.enabled);
        assert_eq!(
            global_pack.readme_markdown.as_deref(),
            Some("# Midnight Theme Pack")
        );
        assert_eq!(
            global_pack.manifest.contributes.themes[0]
                .tokens
                .get("--ed-bg")
                .map(String::as_str),
            Some("#10141f")
        );

        let broken = loaded
            .iter()
            .find(|e| e.issues.iter().any(|i| i.code == "malformedManifest"))
            .expect("broken manifest diagnostic");
        assert!(!broken.valid);
        assert!(!broken.enabled);

        let duplicate = loaded
            .iter()
            .find(|e| e.source == ExtensionSource::Workspace)
            .expect("duplicate workspace entry");
        assert!(!duplicate.valid);
        assert!(!duplicate.enabled);
        assert!(
            duplicate
                .issues
                .iter()
                .any(|i| i.code == "duplicateExtensionId")
        );
    }

    #[test]
    fn profile_enable_disable_roundtrip_and_active_contributions() {
        let dir = TempDir::new().expect("temp dir");
        let config_dir = dir.path().join("config");

        let initial = load_registry_state(&config_dir).expect("load default state");
        assert!(is_extension_enabled(
            &initial,
            "default",
            SAMPLE_LANGUAGE_PACK_ID
        ));

        // Disable sample pack only in the "minimal" profile.
        let updated = set_extension_enabled(&config_dir, "minimal", SAMPLE_LANGUAGE_PACK_ID, false)
            .expect("disable in minimal profile");
        assert!(!is_extension_enabled(
            &updated,
            "minimal",
            SAMPLE_LANGUAGE_PACK_ID
        ));
        assert!(is_extension_enabled(
            &updated,
            "default",
            SAMPLE_LANGUAGE_PACK_ID
        ));

        // Reload from disk to verify atomic persistence.
        let reloaded = load_registry_state(&config_dir).expect("reload state");
        assert_eq!(reloaded, updated);

        let default_exts =
            discover_extensions(None, None, &[], &reloaded, Some("default")).expect("default");
        let default_contrib = collect_active_contributions(&default_exts, "default");
        assert!(
            default_contrib
                .active_extension_ids
                .contains(&SAMPLE_LANGUAGE_PACK_ID.to_string())
        );
        assert_eq!(default_contrib.themes.len(), 1);
        assert_eq!(default_contrib.languages.len(), 1);

        let minimal_contrib =
            collect_active_contributions_for_profile(&default_exts, &reloaded, "minimal");
        assert!(minimal_contrib.active_extension_ids.is_empty());
        assert!(minimal_contrib.themes.is_empty());

        // Re-enable in "minimal" profile.
        let reenabled =
            set_extension_enabled(&config_dir, "minimal", SAMPLE_LANGUAGE_PACK_ID, true)
                .expect("re-enable");
        assert!(is_extension_enabled(
            &reenabled,
            "minimal",
            SAMPLE_LANGUAGE_PACK_ID
        ));
    }

    #[test]
    fn installs_and_uninstalls_local_extension_folder_and_protects_builtins() {
        let dir = TempDir::new().expect("temp dir");
        let src_dir = dir.path().join("local-plugin");
        let global_dir = dir.path().join("global-ext");
        let config_dir = dir.path().join("config");
        fs::create_dir_all(&src_dir).expect("create src_dir");

        let mut manifest = minimal_valid_manifest("acme.custom-snippets");
        manifest.contributes.snippets.push(SnippetContribution {
            id: "rust-test".to_string(),
            language: "rust".to_string(),
            prefix: "rtest".to_string(),
            body: vec!["#[test]".to_string(), "fn ${1:name}() { $0 }".to_string()],
            description: "Rust unit test".to_string(),
            is_postfix: false,
            reformat: true,
            path: None,
        });
        fs::write(
            src_dir.join(EXTENSION_MANIFEST_FILE_NAME),
            serde_json::to_string_pretty(&manifest).expect("serialize"),
        )
        .expect("write manifest");
        fs::write(src_dir.join("README.md"), "# Custom Snippets").expect("write readme");

        let installed = install_extension_from_dir(&src_dir, &global_dir).expect("install folder");
        assert!(installed.valid);
        assert_eq!(installed.manifest.id, "acme.custom-snippets");
        assert!(
            global_dir
                .join("acme.custom-snippets/dc-extension.json")
                .is_file()
        );

        // Disable then uninstall and ensure state is cleaned up too.
        set_extension_enabled(&config_dir, "default", "acme.custom-snippets", false)
            .expect("disable installed ext");
        let removed = uninstall_extension("acme.custom-snippets", &global_dir, &config_dir)
            .expect("uninstall");
        assert!(removed);
        assert!(!global_dir.join("acme.custom-snippets").exists());
        let state_after = load_registry_state(&config_dir).expect("reload state");
        assert!(is_extension_enabled(
            &state_after,
            "default",
            "acme.custom-snippets"
        ));

        // Uninstalling a built-in extension must fail with PermissionDenied.
        let builtin_err = uninstall_extension(SAMPLE_LANGUAGE_PACK_ID, &global_dir, &config_dir)
            .expect_err("built-in uninstall rejected");
        assert_eq!(builtin_err.code, DcErrorCode::PermissionDenied);

        // Installing an invalid manifest must fail with InvalidInput.
        let invalid_src = dir.path().join("bad-plugin");
        fs::create_dir_all(&invalid_src).expect("create bad dir");
        fs::write(
            invalid_src.join(EXTENSION_MANIFEST_FILE_NAME),
            serde_json::to_string(&minimal_valid_manifest("BAD_ID")).expect("serialize bad"),
        )
        .expect("write bad manifest");
        let install_err = install_extension_from_dir(&invalid_src, &global_dir)
            .expect_err("invalid manifest rejected");
        assert_eq!(install_err.code, DcErrorCode::InvalidInput);
    }

    #[test]
    fn converts_vscode_color_theme_json_to_dev_commander_tokens_with_wcag_check() {
        let fixture = r##"{
          // One Dark Pro style VS Code theme fixture
          "name": "One Dark Pro",
          "type": "dark",
          "colors": {
            "activityBar.background": "#1b1e24",
            "sideBar.background": "#21252b",
            "panel.background": "#21252b",
            "foreground": "#dfe3ec",
            "descriptionForeground": "#9da6b7",
            "focusBorder": "#61afef",
            "editor.background": "#282c34",
            "editor.foreground": "#dce1e8",
            "editorCursor.foreground": "#61afef",
            "editor.selectionBackground": "#3e445180",
            "editor.lineHighlightBackground": "#2c313c",
            "editorLineNumber.foreground": "#7d8799",
            "custom.unmapped.key": "#123456",
          },
          "tokenColors": [
            { "scope": "comment", "settings": { "foreground": "#7f848e" } },
            { "scope": ["keyword", "storage.type"], "settings": { "foreground": "#c678dd" } },
            { "scope": "keyword.operator", "settings": { "foreground": "#56b6c2" } },
            { "scope": "string, string.quoted", "settings": { "foreground": "#98c379" } },
            { "scope": "constant.numeric", "settings": { "foreground": "#d19a66" } },
            { "scope": "entity.name.function", "settings": { "foreground": "#61afef" } },
            { "scope": "entity.name.type", "settings": { "foreground": "#e5c07b" } },
            { "scope": "variable.other.property", "settings": { "foreground": "#e06c75" } }
          ]
        }"##;

        let imported = import_vscode_theme_json(fixture, None).expect("import vscode theme");
        assert_eq!(imported.id, "vscode-one-dark-pro");
        assert_eq!(imported.name, "One Dark Pro");
        assert_eq!(imported.mode, ThemeMode::Dark);
        assert_eq!(
            imported
                .ui_tokens
                .get("--dc-bg-surface")
                .map(String::as_str),
            Some("#21252b")
        );
        assert_eq!(
            imported.ui_tokens.get("--dc-accent").map(String::as_str),
            Some("#61afef")
        );
        assert_eq!(
            imported.editor_tokens.get("--ed-bg").map(String::as_str),
            Some("#282c34")
        );
        assert_eq!(
            imported
                .editor_tokens
                .get("--ed-selection")
                .map(String::as_str),
            Some("#3e445180")
        );
        assert_eq!(
            imported
                .syntax_tokens
                .get("--syn-keyword")
                .map(String::as_str),
            Some("#c678dd")
        );
        assert_eq!(
            imported
                .syntax_tokens
                .get("--syn-operator")
                .map(String::as_str),
            Some("#56b6c2")
        );
        assert_eq!(
            imported
                .syntax_tokens
                .get("--syn-string")
                .map(String::as_str),
            Some("#98c379")
        );
        assert_eq!(
            imported
                .syntax_tokens
                .get("--syn-function")
                .map(String::as_str),
            Some("#61afef")
        );
        assert_eq!(
            imported.syntax_tokens.get("--syn-type").map(String::as_str),
            Some("#e5c07b")
        );
        assert_eq!(
            imported
                .syntax_tokens
                .get("--syn-number")
                .map(String::as_str),
            Some("#d19a66")
        );
        assert_eq!(
            imported
                .syntax_tokens
                .get("--syn-comment")
                .map(String::as_str),
            Some("#7f848e")
        );
        assert!(
            imported.wcag_aa_warnings.is_empty(),
            "unexpected contrast warnings: {:?}",
            imported.wcag_aa_warnings
        );
        assert_eq!(imported.unmapped_keys, vec!["custom.unmapped.key"]);

        // Low-contrast light theme (auto-detected mode when `type` omitted) emits WCAG AA warning.
        let low_contrast = r##"{
          "name": "Pale Mist",
          "colors": {
            "editor.background": "#ffffff",
            "editor.foreground": "#cccccc",
            "sideBar.background": "#f8f8f8",
            "foreground": "#bbbbbb"
          }
        }"##;
        let pale = import_vscode_theme_json(low_contrast, None).expect("import pale theme");
        assert_eq!(pale.mode, ThemeMode::Light);
        assert!(!pale.wcag_aa_warnings.is_empty());
    }

    #[test]
    fn parses_vscode_code_snippets_with_jsonc_comments_and_trailing_commas() {
        let jsonc = r#"{
          // Single-line comment
          /* Multi-line
             block comment */
          "Console Log": {
            "scope": "typescript, javascript",
            "prefix": ["clog", "cl"],
            "body": [
              "console.log('https://dev-commander.dev', ${1:value});",
              "$0",
            ],
            "description": "Log value with URL intact",
          },
          "Rust Result": {
            "prefix": "dcres",
            "body": "pub fn ${1:run}() -> DcResult<${2:()}> {\n    $0\n}",
          },
        }"#;

        let snippets =
            import_vscode_snippets_json(jsonc, Some("rust")).expect("parse jsonc snippets");
        assert_eq!(snippets.len(), 3);

        let clog = snippets
            .iter()
            .find(|s| s.prefix == "clog")
            .expect("clog snippet");
        assert_eq!(clog.language, "typescript,javascript");
        assert_eq!(
            clog.body[0],
            "console.log('https://dev-commander.dev', ${1:value});"
        );
        assert_eq!(clog.placeholders, vec!["value"]);
        assert_eq!(clog.source_ide, ImportSourceIde::VsCode);

        let dcres = snippets
            .iter()
            .find(|s| s.prefix == "dcres")
            .expect("dcres snippet");
        assert_eq!(dcres.language, "rust");
        assert_eq!(dcres.body.len(), 3);
        assert_eq!(dcres.placeholders, vec!["run", "()"]);
    }

    #[test]
    fn parses_webstorm_live_templates_xml_and_converts_placeholders() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <!-- Exported from WebStorm -->
        <templateSet group="TypeScript">
          <template name="comp" value="export function $NAME$($PROPS$) {&#10;  const tag = &quot;$NAME$&quot;;&#10;  const price = $$100;&#10;  return ($SELECTION$$END$);&#10;}" description="Create component" toReformat="true" toShortenFQNames="true">
            <variable name="NAME" expression="" defaultValue="&quot;MyComponent&quot;" alwaysStopAt="true" />
            <variable name="PROPS" expression="" defaultValue="" alwaysStopAt="true" />
            <context>
              <option name="TypeScript" value="true" />
              <option name="TSX" value="true" />
              <option name="HTML" value="false" />
            </context>
          </template>
          <template name="todo" value="// TODO($USER$): $END$" description="Insert TODO comment" toReformat="false" />
        </templateSet>"#;

        let snippets = import_webstorm_live_templates_xml(xml, None).expect("parse webstorm xml");
        assert_eq!(snippets.len(), 2);

        let comp = &snippets[0];
        assert_eq!(comp.prefix, "comp");
        assert_eq!(comp.language, "typescript");
        assert_eq!(comp.description, "Create component");
        assert!(comp.reformat);
        assert_eq!(comp.source_ide, ImportSourceIde::WebStorm);
        assert_eq!(comp.placeholders, vec!["NAME", "PROPS"]);
        assert_eq!(
            comp.body,
            vec![
                "export function ${1:MyComponent}(${2:PROPS}) {",
                "  const tag = \"$1\";",
                "  const price = \\$100;",
                "  return ($TM_SELECTED_TEXT$0);",
                "}",
            ]
        );

        let todo = &snippets[1];
        assert_eq!(todo.prefix, "todo");
        assert_eq!(todo.language, "typescript");
        assert!(!todo.reformat);
        assert_eq!(todo.body, vec!["// TODO(${1:USER}): $0"]);

        assert!(import_webstorm_live_templates_xml("plain text not xml", None).is_err());
    }

    #[test]
    fn imports_vscode_keybindings_with_mapping_removals_and_conflict_report() {
        let jsonc = r#"[
          // Custom overrides
          { "key": "shift+cmd+p", "command": "workbench.action.showCommands" },
          { "key": "cmd+s", "command": "editor.action.formatDocument", "when": "editorTextFocus" },
          { "key": "cmd+space", "command": "editor.action.triggerSuggest", "when": "editorTextFocus" },
          { "key": "win+k", "command": "myExtension.customCommand" },
          { "key": "alt+shift+down", "command": "-editor.action.copyLinesDownAction" },
        ]"#;

        let existing = vec![KeyBindingEntry {
            action_id: "file.save".to_string(),
            shortcut: "Cmd+S".to_string(),
            when: "global".to_string(),
        }];

        let res = import_vscode_keybindings_json(jsonc, &existing).expect("import keybindings");
        assert_eq!(res.bindings.len(), 5);
        assert_eq!(res.bindings[0].action_id, "navigation.commandPalette");
        assert_eq!(res.bindings[0].shortcut, "Shift+Cmd+P");
        assert!(res.bindings[0].mapped);

        assert_eq!(
            res.bindings[3].action_id,
            "vscode.myExtension.customCommand"
        );
        assert_eq!(res.bindings[3].shortcut, "Cmd+K");
        assert!(!res.bindings[3].mapped);

        assert!(res.bindings[4].is_removal);
        assert_eq!(res.bindings[4].action_id, "edit.duplicateLine");

        // Cmd+S collides with existing `file.save` on every OS.
        assert!(res.conflicts.iter().any(|c| {
            c.kind == ConflictKind::ActionCollision
                && c.shortcut == "Cmd+S"
                && c.action_ids == vec!["code.reformat", "file.save"]
        }));
        // Cmd+Space collides with macOS Spotlight; the importer reports system shortcuts
        // for the host OS only, so other platforms must stay free of that false alarm.
        assert_eq!(
            res.conflicts
                .iter()
                .any(|c| c.kind == ConflictKind::SystemShortcut && c.shortcut == "Cmd+Space"),
            cfg!(target_os = "macos")
        );
        assert!(
            res.warnings
                .iter()
                .any(|w| w.contains("myExtension.customCommand"))
        );
    }

    #[test]
    fn preview_and_run_migration_import_only_reads_selected_directory() {
        let dir = TempDir::new().expect("temp migration dir");
        fs::create_dir_all(dir.path().join(".vscode")).expect("create .vscode");
        fs::create_dir_all(dir.path().join("themes")).expect("create themes");
        fs::create_dir_all(dir.path().join("templates")).expect("create templates");

        fs::write(
            dir.path().join("themes/nord-custom.json"),
            r##"{
              "name": "Nord Custom",
              "type": "dark",
              "colors": {
                "editor.background": "#2e3440",
                "editor.foreground": "#eceff4",
                "sideBar.background": "#242933",
                "foreground": "#eceff4",
                "focusBorder": "#88c0d0"
              },
              "tokenColors": [
                { "scope": "keyword", "settings": { "foreground": "#81a1c1" } }
              ]
            }"##,
        )
        .expect("write theme");
        fs::write(
            dir.path().join("ts.code-snippets"),
            r#"{ "Log": { "prefix": "lg", "body": ["console.log($1);"] } }"#,
        )
        .expect("write snippets");
        fs::write(
            dir.path().join("keybindings.json"),
            r#"[{ "key": "cmd+b", "command": "workbench.action.toggleSidebarVisibility" }]"#,
        )
        .expect("write keybindings");
        fs::write(
            dir.path().join(".vscode/launch.json"),
            r#"{
              "version": "0.2.0",
              "configurations": [
                { "name": "Run API", "type": "node", "request": "launch", "program": "${workspaceFolder}/dist/main.js" }
              ]
            }"#,
        )
        .expect("write launch.json");
        fs::write(
            dir.path().join(".vscode/tasks.json"),
            r#"{
              "version": "2.0.0",
              "tasks": [
                { "label": "build", "type": "shell", "command": "pnpm build", "group": { "kind": "build" } }
              ]
            }"#,
        )
        .expect("write tasks.json");
        fs::write(
            dir.path().join("templates/rust.xml"),
            r#"<templateSet group="Rust"><template name="pfn" value="pub fn $NAME$() { $END$ }" description="Pub fn" toReformat="true" /></templateSet>"#,
        )
        .expect("write webstorm xml");

        let previews = preview_vscode_migration(dir.path()).expect("preview migration");
        assert_eq!(previews.len(), 6);
        assert!(
            previews
                .iter()
                .any(|p| p.kind == ImportItemKind::VscodeTheme)
        );
        assert!(
            previews
                .iter()
                .any(|p| p.kind == ImportItemKind::VscodeSnippets)
        );
        assert!(
            previews
                .iter()
                .any(|p| p.kind == ImportItemKind::VscodeKeybindings)
        );
        assert!(
            previews
                .iter()
                .any(|p| p.kind == ImportItemKind::VscodeLaunch)
        );
        assert!(
            previews
                .iter()
                .any(|p| p.kind == ImportItemKind::VscodeTasks)
        );
        assert!(
            previews
                .iter()
                .any(|p| p.kind == ImportItemKind::WebstormLiveTemplates)
        );

        let full_report = run_migration_import(dir.path(), None, &[]).expect("full migration");
        assert!(full_report.errors.is_empty());
        assert_eq!(full_report.themes.len(), 1);
        assert_eq!(full_report.snippets.len(), 2);
        assert_eq!(full_report.keybindings.len(), 1);
        assert_eq!(full_report.launch_configs.len(), 1);
        assert_eq!(full_report.task_configs.len(), 1);

        // Selective import imports only chosen preview IDs.
        let theme_id = previews
            .iter()
            .find(|p| p.kind == ImportItemKind::VscodeTheme)
            .expect("theme preview")
            .id
            .clone();
        let partial =
            run_migration_import(dir.path(), Some(&[theme_id]), &[]).expect("selective migration");
        assert_eq!(partial.themes.len(), 1);
        assert!(partial.snippets.is_empty());
        assert!(partial.keybindings.is_empty());

        // Non-existent path returns NotFound.
        let missing_err =
            preview_vscode_migration(&dir.path().join("does-not-exist")).expect_err("missing dir");
        assert_eq!(missing_err.code, DcErrorCode::NotFound);
    }

    #[test]
    fn dtos_serialize_with_camel_case_keys() {
        let pack = &builtin_extensions()[0];
        let json = serde_json::to_string(pack).expect("serialize InstalledExtension");
        assert!(json.contains("\"devCommander\""));
        assert!(json.contains("\"liveTemplates\""));
        assert!(json.contains("\"autoClosingPairs\""));
        assert!(json.contains("\"readmeMarkdown\""));
        assert!(!json.contains("\"dev_commander\""));
        assert!(!json.contains("\"live_templates\""));

        let state_json =
            serde_json::to_string(&ExtensionRegistryState::default()).expect("serialize state");
        assert!(state_json.contains("\"schemaVersion\""));
        assert!(state_json.contains("\"activeProfileId\""));
        assert!(state_json.contains("\"disabledByProfile\""));
    }

    #[test]
    fn strip_jsonc_handles_bom_escaped_quotes_urls_and_trailing_commas() {
        let raw = "\u{FEFF}{\n  // comment with \"quote\n  \"url\": \"https://example.com//path\",\n  \"escaped\": \"say \\\"hi\\\" /* keep */\",\n  \"list\": [1, 2, /* trailing */ ],\n}";
        let cleaned = strip_jsonc(raw);
        let parsed: serde_json::Value = serde_json::from_str(&cleaned).expect("valid json");
        assert_eq!(parsed["url"], "https://example.com//path");
        assert_eq!(parsed["escaped"], "say \"hi\" /* keep */");
        assert_eq!(parsed["list"], serde_json::json!([1, 2]));
    }

    #[test]
    fn normalize_hex_color_expands_shorthand_and_rejects_invalid_strings() {
        assert_eq!(normalize_hex_color("#AbC"), Some("#aabbcc".to_string()));
        assert_eq!(normalize_hex_color("#0f8a"), Some("#00ff88aa".to_string()));
        assert_eq!(
            normalize_hex_color("  #1E2026  "),
            Some("#1e2026".to_string())
        );
        assert_eq!(
            normalize_hex_color("#1E202680"),
            Some("#1e202680".to_string())
        );
        assert_eq!(normalize_hex_color("1e2026"), None);
        assert_eq!(normalize_hex_color("#12345"), None);
        assert_eq!(normalize_hex_color("#zzzzzz"), None);
    }

    #[test]
    fn imported_theme_and_snippet_convert_to_valid_extension_contributions() {
        let theme = import_vscode_theme_json(
            r##"{
              "name": "Nordic Import",
              "type": "dark",
              "colors": {
                "editor.background": "#1a202c",
                "editor.foreground": "#edf2f7",
                "sideBar.background": "#171c26",
                "foreground": "#edf2f7",
                "focusBorder": "#63b3ed"
              }
            }"##,
            None,
        )
        .expect("import theme");
        let snippets = import_vscode_snippets_json(
            r#"{ "Fn": { "prefix": "fnx", "body": ["fn ${1:run}() { $0 }"] } }"#,
            Some("rust"),
        )
        .expect("import snippets");

        let mut manifest = minimal_valid_manifest("acme.imported-pack");
        manifest.contributes.themes.push(theme.to_contribution());
        manifest
            .contributes
            .snippets
            .extend(snippets.iter().map(ImportedSnippet::to_contribution));

        let issues = validate_manifest(&manifest);
        assert!(issues.is_empty(), "expected zero issues, got: {issues:?}");
    }

    #[test]
    fn loads_local_dev_extensions_and_warns_on_duplicate_contribution_ids() {
        let dir = TempDir::new().expect("temp dir");
        let dev_ext_dir = dir.path().join("my-dev-ext");
        fs::create_dir_all(&dev_ext_dir).expect("create dev ext");

        let mut manifest = minimal_valid_manifest("acme.dev-override");
        manifest.contributes.themes.push(ThemeContribution {
            // Deliberately reuses built-in sample pack theme id "nordic-aurora"
            id: "nordic-aurora".to_string(),
            label: "Nordic Aurora Clone".to_string(),
            mode: ThemeMode::Dark,
            path: None,
            tokens: BTreeMap::new(),
            description: None,
        });
        fs::write(
            dev_ext_dir.join(EXTENSION_MANIFEST_FILE_NAME),
            serde_json::to_string_pretty(&manifest).expect("serialize dev manifest"),
        )
        .expect("write dev manifest");

        let state = ExtensionRegistryState::default();
        let exts = discover_extensions(None, None, &[dev_ext_dir], &state, Some("default"))
            .expect("discover with local dev");
        let dev = exts
            .iter()
            .find(|e| e.manifest.id == "acme.dev-override")
            .expect("local dev ext");
        assert_eq!(dev.source, ExtensionSource::LocalDev);
        assert!(dev.valid);
        assert!(dev.enabled);
        assert!(
            dev.issues
                .iter()
                .any(|i| i.severity == ValidationSeverity::Warning
                    && i.code == "duplicateContributionId")
        );
    }
}
