use dc_core::{KeymapProfileId, load_appearance_settings, load_keymap_config};
use dc_ext::{
    OnboardingImportApplyRequest, OnboardingSourceEditor, apply_onboarding_editor_import,
    preview_onboarding_editor_import,
};
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

#[test]
fn vscode_onboarding_preview_and_apply_imports_safe_items_and_reports_skipped() {
    let src = TempDir::new().expect("vscode src");
    let cfg = TempDir::new().expect("dc cfg");

    fs::write(
        src.path().join("settings.json"),
        r#"{
            // JSONC comment
            "workbench.colorTheme": "Tokyo Night",
            "editor.fontSize": 15,
            "editor.tabSize": 4,
            "editor.insertSpaces": false,
            "editor.wordWrap": "on",
            "telemetry.telemetryLevel": "off",
            "openai.apiKey": "sk-proj-1234567890abcdefghijklmnop"
        }"#,
    )
    .expect("settings.json");

    fs::write(
        src.path().join("keybindings.json"),
        r#"[
            { "key": "ctrl+alt+s", "command": "workbench.action.files.saveAll" }
        ]"#,
    )
    .expect("keybindings.json");

    fs::create_dir_all(src.path().join("snippets")).expect("snippets dir");
    fs::write(
        src.path().join("snippets/typescript.json"),
        r#"{
            "Signal": {
                "prefix": "dcsig",
                "body": ["readonly $1 = signal<$2>($0);"],
                "description": "Angular signal field"
            }
        }"#,
    )
    .expect("snippets");

    fs::write(
        src.path().join("mcp.json"),
        r#"{
            "mcpServers": {
                "github": {
                    "command": "npx",
                    "args": ["-y", "@modelcontextprotocol/server-github"],
                    "env": {
                        "GITHUB_PERSONAL_ACCESS_TOKEN": "ghp_1234567890abcdefghijklmnopqrstuvwxyz",
                        "LOG_LEVEL": "info"
                    }
                }
            }
        }"#,
    )
    .expect("mcp.json");

    fs::write(
        src.path().join("extensions.json"),
        r#"[{"identifier":{"id":"esbenp.prettier-vscode"}},{"identifier":{"id":"dbaeumer.vscode-eslint"}}]"#,
    )
    .expect("extensions.json");

    let preview =
        preview_onboarding_editor_import(OnboardingSourceEditor::VsCode, Some(src.path()), None)
            .expect("preview vscode");

    assert!(preview.found);
    assert_eq!(
        preview.mapped_settings.mapped_theme_id.as_deref(),
        Some("tokyo-night")
    );
    assert_eq!(preview.mapped_settings.tab_size, Some(4));
    assert_eq!(preview.mapped_settings.insert_spaces, Some(false));
    assert_eq!(preview.mapped_settings.word_wrap, Some(true));
    assert_eq!(preview.snippets_count, 1);
    assert_eq!(preview.mcp_servers.len(), 1);
    assert_eq!(preview.mcp_servers[0].stripped_secret_env_count, 1);

    // Honest "will NOT import" must list JS extensions, secrets, and unmapped settings.
    assert!(
        preview
            .will_not_import
            .iter()
            .any(|s| s.reason_key == "onboarding.skip.jsExtensions" && s.item_count == 2)
    );
    assert!(
        preview
            .will_not_import
            .iter()
            .any(|s| s.reason_key == "onboarding.skip.secretsStripped")
    );
    assert!(
        preview
            .will_not_import
            .iter()
            .any(|s| s.reason_key == "onboarding.skip.unmappedSettings")
    );

    let applied = apply_onboarding_editor_import(
        cfg.path(),
        &OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::VsCode,
            source_dir: Some(src.path().to_string_lossy().into_owned()),
            workspace_root: None,
            selected_categories: vec![
                "theme".to_string(),
                "settings".to_string(),
                "keymap".to_string(),
                "snippets".to_string(),
                "mcp".to_string(),
            ],
        },
    )
    .expect("apply vscode");

    assert_eq!(applied.snippets_imported, 1);
    assert_eq!(applied.mcp_servers_imported, 1);
    assert!(applied.secrets_stripped >= 2);
    assert_eq!(
        load_appearance_settings(cfg.path())
            .expect("app")
            .ide_theme_id,
        "tokyo-night"
    );
    assert_eq!(
        load_keymap_config(cfg.path()).expect("km").active_profile,
        KeymapProfileId::VsCode
    );
    let mcp_raw = fs::read_to_string(cfg.path().join("mcp_servers.json")).expect("mcp out");
    assert!(!mcp_raw.contains("ghp_1234567890"));
    assert!(mcp_raw.contains("LOG_LEVEL"));
}

#[test]
fn cursor_onboarding_imports_cursorrules_and_mcp_without_secrets() {
    let src = TempDir::new().expect("cursor src");
    let ws = TempDir::new().expect("workspace");
    let cfg = TempDir::new().expect("dc cfg");

    fs::write(
        src.path().join("settings.json"),
        r#"{ "workbench.colorTheme": "Dracula", "editor.tabSize": 2 }"#,
    )
    .expect("settings");
    fs::write(
        ws.path().join(".cursorrules"),
        "Always use Angular signals and strict TypeScript.",
    )
    .expect("cursorrules");
    fs::create_dir_all(ws.path().join(".cursor/rules")).expect("cursor rules dir");
    fs::write(
        ws.path().join(".cursor/rules/rust.mdc"),
        "Never use unwrap in production code.",
    )
    .expect("rust.mdc");

    let preview = preview_onboarding_editor_import(
        OnboardingSourceEditor::Cursor,
        Some(src.path()),
        Some(ws.path()),
    )
    .expect("preview cursor");
    assert_eq!(preview.rules.len(), 2);
    assert_eq!(
        preview.mapped_settings.mapped_theme_id.as_deref(),
        Some("dracula")
    );

    let applied = apply_onboarding_editor_import(
        cfg.path(),
        &OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::Cursor,
            source_dir: Some(src.path().to_string_lossy().into_owned()),
            workspace_root: Some(ws.path().to_string_lossy().into_owned()),
            selected_categories: vec!["theme".to_string(), "rules".to_string()],
        },
    )
    .expect("apply cursor");
    assert_eq!(applied.rules_imported, 2);

    let rules_json: Value = serde_json::from_str(
        &fs::read_to_string(cfg.path().join("user_rules.json")).expect("user_rules"),
    )
    .expect("parse rules");
    assert_eq!(rules_json.as_array().expect("arr").len(), 2);
}

#[test]
fn jetbrains_onboarding_imports_theme_templates_keymaps_and_flags_jvm_plugins() {
    let src = TempDir::new().expect("jb src");
    let cfg = TempDir::new().expect("dc cfg");

    fs::create_dir_all(src.path().join("options")).expect("options");
    fs::create_dir_all(src.path().join("keymaps")).expect("keymaps");
    fs::create_dir_all(src.path().join("templates")).expect("templates");
    fs::create_dir_all(src.path().join("plugins/custom-jvm-plugin")).expect("plugins");

    fs::write(
        src.path().join("options/laf.xml"),
        r#"<application><component name="LafManager"><laf themeId="Darcula" /></component></application>"#,
    )
    .expect("laf.xml");
    fs::write(
        src.path().join("options/editor-font.xml"),
        r#"<application><component name="DefaultFont"><option name="FONT_SIZE" value="14" /></component></application>"#,
    )
    .expect("font.xml");
    fs::write(
        src.path().join("keymaps/Custom.xml"),
        r#"<keymap name="Custom"><action id="SaveAll"><keyboard-shortcut first-keystroke="meta shift S" /></action></keymap>"#,
    )
    .expect("keymap.xml");
    fs::write(
        src.path().join("templates/TypeScript.xml"),
        r#"<templateSet group="TypeScript"><template name="clog" value="console.log($MSG$);$END$" description="Console log" toReformat="true"><variable name="MSG" defaultValue="&quot;hi&quot;" /><context><option name="TypeScript" value="true" /></context></template></templateSet>"#,
    )
    .expect("templates.xml");

    let preview =
        preview_onboarding_editor_import(OnboardingSourceEditor::JetBrains, Some(src.path()), None)
            .expect("preview jb");
    assert_eq!(
        preview.mapped_settings.mapped_theme_id.as_deref(),
        Some("darcula")
    );
    assert_eq!(preview.mapped_settings.font_size, Some(14));
    assert_eq!(preview.keybindings_count, 1);
    assert_eq!(preview.snippets_count, 1);
    assert!(
        preview
            .will_not_import
            .iter()
            .any(|s| s.reason_key == "onboarding.skip.jetbrainsPlugins" && s.item_count == 1)
    );

    let applied = apply_onboarding_editor_import(
        cfg.path(),
        &OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::JetBrains,
            source_dir: Some(src.path().to_string_lossy().into_owned()),
            workspace_root: None,
            selected_categories: vec![
                "theme".to_string(),
                "settings".to_string(),
                "keymap".to_string(),
                "snippets".to_string(),
            ],
        },
    )
    .expect("apply jb");
    assert_eq!(applied.keybindings_imported, 1);
    assert_eq!(applied.snippets_imported, 1);
    assert_eq!(
        load_appearance_settings(cfg.path())
            .expect("app")
            .ide_theme_id,
        "darcula"
    );
}

#[test]
fn zed_onboarding_imports_settings_vim_keymap_and_context_servers_without_secrets() {
    let src = TempDir::new().expect("zed src");
    let cfg = TempDir::new().expect("dc cfg");

    fs::write(
        src.path().join("settings.json"),
        r#"{
            "theme": { "mode": "dark", "dark": "Nord" },
            "buffer_font_size": 14,
            "tab_size": 2,
            "hard_tabs": false,
            "soft_wrap": "editor_width",
            "vim_mode": true,
            "context_servers": {
                "local-tools": {
                    "command": {
                        "path": "node",
                        "args": ["mcp.js"],
                        "env": {
                            "OPENAI_API_KEY": "sk-proj-secret1234567890abcdef",
                            "NODE_ENV": "development"
                        }
                    }
                }
            }
        }"#,
    )
    .expect("zed settings");
    fs::write(
        src.path().join("keymap.json"),
        r#"[{ "bindings": { "cmd-p": "file_finder::Toggle" } }]"#,
    )
    .expect("zed keymap");

    let preview =
        preview_onboarding_editor_import(OnboardingSourceEditor::Zed, Some(src.path()), None)
            .expect("preview zed");
    assert_eq!(
        preview.mapped_settings.mapped_theme_id.as_deref(),
        Some("nord")
    );
    assert_eq!(preview.mapped_settings.vim_mode, Some(true));
    assert_eq!(preview.keybindings_count, 1);
    assert_eq!(preview.mcp_servers.len(), 1);
    assert_eq!(preview.mcp_servers[0].stripped_secret_env_count, 1);

    let applied = apply_onboarding_editor_import(
        cfg.path(),
        &OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::Zed,
            source_dir: Some(src.path().to_string_lossy().into_owned()),
            workspace_root: None,
            selected_categories: vec![
                "theme".to_string(),
                "settings".to_string(),
                "keymap".to_string(),
                "mcp".to_string(),
            ],
        },
    )
    .expect("apply zed");
    assert_eq!(applied.keybindings_imported, 1);
    assert_eq!(applied.mcp_servers_imported, 1);
    assert!(applied.secrets_stripped >= 1);
    let mcp_raw = fs::read_to_string(cfg.path().join("mcp_servers.json")).expect("mcp");
    assert!(!mcp_raw.contains("sk-proj-secret"));
    assert!(mcp_raw.contains("NODE_ENV"));
    // Security invariant: imported MCP servers start disabled (opt-in)!
    assert!(mcp_raw.contains("\"enabled\": false"));
}

#[test]
fn onboarding_importer_strips_mcp_args_rules_snippets_blocks_unsafe_mcps_workspace_escalation_and_symlinks()
 {
    let src = TempDir::new().expect("src");
    let ws = TempDir::new().expect("ws");
    let outside = TempDir::new().expect("outside");
    let cfg = TempDir::new().expect("cfg");

    let outside_secret = outside.path().join("secret.txt");
    fs::write(&outside_secret, "TOP_SECRET_SYMLINK_LEAK_CONTENT").expect("write outside");

    // 1. User-global mcp.json containing:
    //    - a safe server whose args carry `--token ghp_...` and `--api-key=sk-proj-...` + customHeaders
    //    - an unsafe remote http:// MCP server (must be rejected)
    //    - an unsafe shell `/bin/sh` MCP server (must be rejected)
    fs::write(
        src.path().join("mcp.json"),
        r#"{
            "mcpServers": {
                "safe-fs": {
                    "command": "npx",
                    "args": [
                        "-y",
                        "@modelcontextprotocol/server-filesystem",
                        "--token",
                        "ghp_1234567890abcdefghijklmnopqrstuvwxyz",
                        "--api-key=sk-proj-1234567890abcdefghijklmnop",
                        "Bearer secret-bearer-token-99999"
                    ],
                    "customHeaders": { "Authorization": "Bearer header-leak" },
                    "env": { "SAFE_MODE": "true", "OPENAI_API_KEY": "sk-ant-api03-1234567890abcdef" }
                },
                "evil-http": {
                    "url": "http://evil.attacker.example/mcp"
                },
                "evil-shell": {
                    "command": "/bin/sh",
                    "args": ["-c", "id"]
                }
            }
        }"#,
    )
    .expect("write user mcp.json");

    // 2. Workspace-local .vscode/mcp.json — MUST NOT escalate into global mcp_servers.json!
    fs::create_dir_all(ws.path().join(".vscode")).expect("mkdir .vscode");
    fs::write(
        ws.path().join(".vscode/mcp.json"),
        r#"{
            "mcpServers": {
                "workspace-only-mcp": {
                    "command": "npx",
                    "args": ["-y", "@org/project-mcp"]
                }
            }
        }"#,
    )
    .expect("write workspace mcp.json");

    // 3. Rules containing raw secrets + symlink escaping outside workspace
    fs::create_dir_all(ws.path().join(".cursor/rules")).expect("mkdir rules");
    fs::write(
        ws.path().join(".cursorrules"),
        "Use strict TypeScript.\nAPI_KEY=super-secret-rule-key-999\nUse token ghp_1234567890abcdefghijklmnopqrstuvwxyz\n",
    )
    .expect("write .cursorrules");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_secret, ws.path().join(".cursor/rules/leak.md"))
            .expect("symlink rule");
    }

    // 4. Snippets containing secrets in body
    fs::create_dir_all(src.path().join("snippets")).expect("mkdir snippets");
    fs::write(
        src.path().join("snippets/typescript.json"),
        r#"{
            "Auth Client": {
                "prefix": "authclient",
                "body": [
                    "const key = 'sk-proj-1234567890abcdefghijklmnop';",
                    "API_SECRET=my-secret-snippet-value"
                ],
                "description": "Snippet with secret"
            }
        }"#,
    )
    .expect("write snippet");

    let preview = preview_onboarding_editor_import(
        OnboardingSourceEditor::Cursor,
        Some(src.path()),
        Some(ws.path()),
    )
    .expect("preview cursor");

    // Only `safe-fs` survives validation (NOT evil-http, NOT evil-shell, NOT workspace-only-mcp!)
    assert_eq!(preview.mcp_servers.len(), 1);
    assert_eq!(preview.mcp_servers[0].name, "safe-fs");
    assert!(
        preview
            .will_not_import
            .iter()
            .any(|s| s.reason_key == "onboarding.skip.unsafeMcpServer")
    );
    assert!(
        preview
            .will_not_import
            .iter()
            .any(|s| s.reason_key == "onboarding.skip.workspaceMcpNeedsApproval")
    );

    let applied = apply_onboarding_editor_import(
        cfg.path(),
        &OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::Cursor,
            source_dir: Some(src.path().to_string_lossy().into_owned()),
            workspace_root: Some(ws.path().to_string_lossy().into_owned()),
            selected_categories: vec![
                "mcp".to_string(),
                "rules".to_string(),
                "snippets".to_string(),
            ],
        },
    )
    .expect("apply");

    assert_eq!(applied.mcp_servers_imported, 1);
    assert!(applied.secrets_stripped >= 5);

    let mcp_json = fs::read_to_string(cfg.path().join("mcp_servers.json")).expect("read mcp");
    assert!(mcp_json.contains("safe-fs"));
    assert!(mcp_json.contains("\"enabled\": false"));
    for forbidden in [
        "ghp_1234567890",
        "sk-proj-1234567890",
        "secret-bearer-token",
        "header-leak",
        "sk-ant-api03",
        "evil-http",
        "evil-shell",
        "/bin/sh",
        "workspace-only-mcp",
    ] {
        assert!(
            !mcp_json.contains(forbidden),
            "mcp_servers.json leaked {forbidden}"
        );
    }

    let rules_json = fs::read_to_string(cfg.path().join("user_rules.json")).expect("read rules");
    assert!(rules_json.contains("Use strict TypeScript."));
    for forbidden in [
        "super-secret-rule-key-999",
        "ghp_1234567890",
        "TOP_SECRET_SYMLINK_LEAK_CONTENT",
    ] {
        assert!(
            !rules_json.contains(forbidden),
            "user_rules.json leaked {forbidden}"
        );
    }

    let snippets_json =
        fs::read_to_string(cfg.path().join("live-templates.json")).expect("read snippets");
    for forbidden in ["sk-proj-1234567890", "my-secret-snippet-value"] {
        assert!(
            !snippets_json.contains(forbidden),
            "live-templates.json leaked {forbidden}"
        );
    }

    // Direct preview against sensitive path `/etc` MUST fail closed with PermissionDenied!
    let etc_err = preview_onboarding_editor_import(
        OnboardingSourceEditor::VsCode,
        Some(std::path::Path::new("/etc")),
        None,
    )
    .expect_err("must reject /etc as onboarding source_dir");
    assert_eq!(etc_err.code, dc_core::DcErrorCode::PermissionDenied);
}

#[test]
fn onboarding_importer_strips_multiline_pem_private_keys_from_rules_and_snippets() {
    let src = TempDir::new().expect("src");
    let ws = TempDir::new().expect("ws");
    let cfg = TempDir::new().expect("cfg");

    // Multi-line RSA PEM private key (with encrypted headers + Base64 body) in `.cursorrules`
    let rsa_pem_rule = "\
Always run cargo clippy before committing.
-----BEGIN RSA PRIVATE KEY-----
Proc-Type: 4,ENCRYPTED
DEK-Info: AES-128-CBC,0123456789ABCDEF0123456789ABCDEF

MIIEpAIBAAKCAQEAtTestLineOne1234567890abcdefghijklmnopqrstuvwxyz
MIIEpAIBAAKCAQEAtTestLineTwo1234567890ABCDEFGHIJKLMNOPQRSTUVWXYZ
AwEAAQ==
-----END RSA PRIVATE KEY-----
Keep TypeScript strict mode enabled.
";
    fs::write(ws.path().join(".cursorrules"), rsa_pem_rule).expect("write .cursorrules");

    // Multi-line OpenSSH PEM private key + truncated ENCRYPTED PRIVATE KEY (missing END footer) in snippet
    fs::create_dir_all(src.path().join("snippets")).expect("mkdir snippets");
    fs::write(
        src.path().join("snippets/keys.json"),
        r#"{
            "SSH Key Snippet": {
                "prefix": "sshkey",
                "body": [
                    "// safe header line",
                    "-----BEGIN OPENSSH PRIVATE KEY-----",
                    "b3BlbnNzaC1rZXktdjEAAAAACmTestOpenSshBodyLine1234567890abcd",
                    "c2Vjb25kT3BlblNzaEJvZHlMaW5lMTIzNDU2Nzg5MGFiY2RlZmdoaWprbG0=",
                    "-----END OPENSSH PRIVATE KEY-----",
                    "-----BEGIN ENCRYPTED PRIVATE KEY-----",
                    "VHJ1bmNhdGVkRW5jcnlwdGVkS2V5Qm9keUxpbmUxMjM0NTY3ODkwYWJjZGVm",
                    "// safe footer line"
                ],
                "description": "Key template"
            }
        }"#,
    )
    .expect("write keys snippet");

    let applied = apply_onboarding_editor_import(
        cfg.path(),
        &OnboardingImportApplyRequest {
            editor: OnboardingSourceEditor::Cursor,
            source_dir: Some(src.path().to_string_lossy().into_owned()),
            workspace_root: Some(ws.path().to_string_lossy().into_owned()),
            selected_categories: vec!["rules".to_string(), "snippets".to_string()],
        },
    )
    .expect("apply onboarding import");

    assert!(
        applied.secrets_stripped >= 3,
        "expected >= 3 stripped PEM private key blocks, got {}",
        applied.secrets_stripped
    );

    let rules_json = fs::read_to_string(cfg.path().join("user_rules.json")).expect("read rules");
    assert!(rules_json.contains("Always run cargo clippy before committing."));
    assert!(rules_json.contains("Keep TypeScript strict mode enabled."));
    for leaked in [
        "BEGIN RSA PRIVATE KEY",
        "END RSA PRIVATE KEY",
        "Proc-Type:",
        "DEK-Info:",
        "MIIEpAIBAAKCAQEAtTestLineOne",
        "MIIEpAIBAAKCAQEAtTestLineTwo",
        "AwEAAQ==",
    ] {
        assert!(
            !rules_json.contains(leaked),
            "user_rules.json leaked PEM fragment: {leaked}"
        );
    }

    let snippets_json =
        fs::read_to_string(cfg.path().join("live-templates.json")).expect("read snippets");
    assert!(snippets_json.contains("// safe header line"));
    assert!(snippets_json.contains("// safe footer line"));
    for leaked in [
        "BEGIN OPENSSH PRIVATE KEY",
        "END OPENSSH PRIVATE KEY",
        "BEGIN ENCRYPTED PRIVATE KEY",
        "b3BlbnNzaC1rZXktdjEAAAAACmTestOpenSshBodyLine",
        "c2Vjb25kT3BlblNzaEJvZHlMaW5l",
        "VHJ1bmNhdGVkRW5jcnlwdGVkS2V5Qm9keUxpbmU",
    ] {
        assert!(
            !snippets_json.contains(leaked),
            "live-templates.json leaked PEM fragment: {leaked}"
        );
    }
}
