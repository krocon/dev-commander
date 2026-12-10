use dc_core::{
    AppearanceSettings, KeymapConfig, KeymapProfileId, SettingsSyncConfig, SyncBackendMode,
    SyncConflictResolution, SyncOutcomeStatus, atomic_write_json, export_sync_profile_bundle,
    export_sync_profile_to_file, import_sync_profile_from_file, load_appearance_settings,
    load_keymap_config, preview_sync_profile_import, resolve_sync_conflict,
    save_appearance_settings, save_keymap_config, save_settings_sync_config, sync_settings_now,
    validate_sync_git_branch, validate_sync_git_remote,
};
use serde_json::json;
use std::process::Command;
use tempfile::TempDir;

fn seed_rich_config_with_secrets(dir: &std::path::Path) {
    let appearance = AppearanceSettings {
        ide_theme_id: "islands-dark".to_string(),
        editor_scheme_id: "tokyo-night".to_string(),
        link_editor_to_ide_theme: false,
        ui_zoom: 110,
        locale: "de".to_string(),
        onboarding_completed: true,
        ..AppearanceSettings::default()
    };
    save_appearance_settings(dir, appearance).expect("save appearance");

    let mut keymap = KeymapConfig {
        active_profile: KeymapProfileId::VsCode,
        ..KeymapConfig::default()
    };
    keymap
        .overrides
        .insert("file.saveAll".to_string(), "Cmd+Shift+Alt+S".to_string());
    save_keymap_config(dir, keymap).expect("save keymap");

    // Seed ide_settings.json containing normal settings PLUS every kind of secret.
    atomic_write_json(
        &dir.join("ide_settings.json"),
        &json!({
            "version": 1,
            "appearance": { "ideThemeId": "islands-dark", "locale": "de" },
            "editorGeneral": { "tabSize": 4, "vimModeEnabled": true },
            "collab": {
                "relayUrl": "wss://relay.example.org",
                "relayAuthToken": "relay-top-secret-token-123456"
            },
            "database": {
                "dbPassword": "super-secret-db-password",
                "connectionString": "postgres://admin:secretPass123@db.local:5432/prod"
            },
            "ssh": {
                "sshPassphrase": "ssh-passphrase-value",
                "privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA...\n-----END OPENSSH PRIVATE KEY-----"
            },
            "oauth": {
                "oauthToken": "ya29.a0AfH6SMBxOAuthTokenValue",
                "refreshToken": "1//0gRefreshTokenSecret123456",
                "clientSecret": "client-secret-xyz-999"
            },
            "keychain": {
                "keychainAccount": "dev-commander:openai",
                "secretAccount": "dc-anthropic-key"
            }
        }),
    )
    .expect("write ide_settings");

    // Seed live-templates.json (snippets)
    atomic_write_json(
        &dir.join("live-templates.json"),
        &json!([
            {
                "trigger": "dclog",
                "description": "Structured debug log",
                "languages": ["typescript", "javascript"],
                "body": "console.debug('$1', $0);",
                "source": "user",
                "enabled": true
            }
        ]),
    )
    .expect("write live templates");

    // Seed extensions-state.json
    atomic_write_json(
        &dir.join("extensions-state.json"),
        &json!({
            "schemaVersion": 1,
            "activeProfileId": "default",
            "enabledByProfile": { "default": ["dc.lang.go", "dc.todo.linter"] },
            "disabledByProfile": { "default": ["dc.legacy.ext"] },
            "disabledByWorkspace": { "/Users/alice/secret-repo": ["dc.todo.linter"] },
            "localDevPaths": ["/Users/alice/dev/ext"]
        }),
    )
    .expect("write extensions state");

    // Seed ai_providers.json with safe fields + sensitive fields that MUST be stripped.
    atomic_write_json(
        &dir.join("ai_providers.json"),
        &json!([
            {
                "id": "anthropic",
                "kind": "anthropic",
                "displayName": "Anthropic Claude",
                "baseUrl": "https://api.anthropic.com",
                "defaultModel": "claude-sonnet-4-6",
                "enabled": true,
                "maxTokens": 8192,
                "promptCaching": true,
                "apiKey": "sk-ant-api03-1234567890abcdefghijklmnop",
                "secretAccount": "anthropic:default",
                "headers": { "x-api-key": "sk-ant-header-secret-999999" }
            },
            {
                "id": "ollama",
                "kind": "localOpenAi",
                "displayName": "Local Ollama",
                "baseUrl": "http://127.0.0.1:11434/v1",
                "defaultModel": "qwen2.5-coder:7b",
                "enabled": true
            }
        ]),
    )
    .expect("write ai providers");
}

#[test]
fn profile_export_strips_all_secrets_and_roundtrips_losslessly() {
    let source_dir = TempDir::new().expect("source dir");
    let target_dir = TempDir::new().expect("target dir");
    let export_file = TempDir::new().expect("export file dir");
    seed_rich_config_with_secrets(source_dir.path());

    let out_path = export_file.path().join("profile-export.json");
    let exported = export_sync_profile_to_file(source_dir.path(), &out_path, Some("Workstation"))
        .expect("export profile");

    assert!(exported.secret_audit.stripped_count >= 9);
    assert_eq!(exported.snippet_count, 1);
    assert_eq!(exported.ai_provider_count, 2);

    let disk_json = std::fs::read_to_string(&out_path).expect("read exported file");
    for secret in [
        "relay-top-secret-token",
        "super-secret-db-password",
        "secretPass123",
        "ssh-passphrase-value",
        "OPENSSH PRIVATE KEY",
        "ya29.a0AfH6SMBx",
        "RefreshTokenSecret",
        "client-secret-xyz",
        "dev-commander:openai",
        "dc-anthropic-key",
        "sk-ant-api03",
        "sk-ant-header-secret",
        "anthropic:default",
        "/Users/alice/secret-repo",
    ] {
        assert!(
            !disk_json.contains(secret),
            "exported profile must never contain secret/private value: {secret}"
        );
    }

    // Preview & lossless import into clean target_dir
    let preview = preview_sync_profile_import(target_dir.path(), &disk_json).expect("preview");
    assert_eq!(preview.locale, "de");
    assert_eq!(preview.snippet_count, 1);
    assert_eq!(preview.ai_provider_count, 2);
    assert!(preview.changed_sections.contains(&"appearance".to_string()));
    assert!(preview.changed_sections.contains(&"keymap".to_string()));

    let imported = import_sync_profile_from_file(target_dir.path(), &out_path).expect("import");
    assert_eq!(imported.effective_locale, "de");
    assert_eq!(imported.snippet_count, 1);
    assert_eq!(imported.ai_provider_count, 2);

    let loaded_app = load_appearance_settings(target_dir.path()).expect("appearance");
    assert_eq!(loaded_app.ide_theme_id, "islands-dark");
    assert_eq!(loaded_app.editor_scheme_id, "tokyo-night");
    assert_eq!(loaded_app.locale, "de");
    assert_eq!(loaded_app.ui_zoom, 110);

    let loaded_km = load_keymap_config(target_dir.path()).expect("keymap");
    assert_eq!(loaded_km.active_profile, KeymapProfileId::VsCode);
    assert_eq!(loaded_km.overrides.len(), 1);
    assert_eq!(
        loaded_km.overrides.get("file.saveAll").map(String::as_str),
        Some("Alt+Shift+Cmd+S")
    );

    let re_export = export_sync_profile_bundle(target_dir.path(), None).expect("re-export");
    assert_eq!(re_export.content_hash, exported.content_hash);
}

#[test]
fn folder_sync_push_pull_conflict_and_resolution_work_end_to_end() {
    let device_a = TempDir::new().expect("device a");
    let device_b = TempDir::new().expect("device b");
    let shared_folder = TempDir::new().expect("shared folder");

    save_appearance_settings(
        device_a.path(),
        AppearanceSettings {
            ide_theme_id: "dracula".to_string(),
            locale: "de".to_string(),
            ..AppearanceSettings::default()
        },
    )
    .expect("save a");

    let cfg = SettingsSyncConfig {
        mode: SyncBackendMode::Folder,
        folder_path: Some(shared_folder.path().to_string_lossy().into_owned()),
        device_label: Some("MacBook".to_string()),
        ..SettingsSyncConfig::default()
    };
    save_settings_sync_config(device_a.path(), cfg.clone()).expect("cfg a");
    save_settings_sync_config(
        device_b.path(),
        SettingsSyncConfig {
            device_label: Some("Linux Desktop".to_string()),
            ..cfg
        },
    )
    .expect("cfg b");

    // 1. Device A pushes initial profile
    let push_res = sync_settings_now(device_a.path()).expect("push a");
    assert_eq!(push_res.status, SyncOutcomeStatus::Pushed);

    // 2. Device B has never synced before and differs -> conflict detected -> resolve with Remote
    let b_first = sync_settings_now(device_b.path()).expect("sync b first");
    assert_eq!(b_first.status, SyncOutcomeStatus::Conflict);
    assert!(b_first.conflict.is_some());
    let b_resolved =
        resolve_sync_conflict(device_b.path(), SyncConflictResolution::UseRemote, None)
            .expect("resolve remote");
    assert_eq!(b_resolved.status, SyncOutcomeStatus::Pulled);
    assert_eq!(
        load_appearance_settings(device_b.path())
            .expect("b app")
            .ide_theme_id,
        "dracula"
    );

    // 3. Both Device A and Device B diverge -> conflict with baseJson -> resolve with UseMerged
    save_appearance_settings(
        device_a.path(),
        AppearanceSettings {
            ide_theme_id: "nord".to_string(),
            locale: "de".to_string(),
            ..AppearanceSettings::default()
        },
    )
    .expect("update a");
    let a_push = sync_settings_now(device_a.path()).expect("push a2");
    assert_eq!(a_push.status, SyncOutcomeStatus::Pushed);

    save_appearance_settings(
        device_b.path(),
        AppearanceSettings {
            ide_theme_id: "one-dark".to_string(),
            locale: "en".to_string(),
            ..AppearanceSettings::default()
        },
    )
    .expect("update b");
    let b_conflict = sync_settings_now(device_b.path()).expect("conflict b");
    assert_eq!(b_conflict.status, SyncOutcomeStatus::Conflict);
    let payload = b_conflict.conflict.expect("conflict payload");
    assert!(payload.base_json.is_some());
    assert!(payload.local_json.contains("one-dark"));
    assert!(payload.remote_json.contains("nord"));

    // Resolve with merged JSON (nord theme + en locale)
    let merged_json = payload
        .remote_json
        .replace("\"locale\": \"de\"", "\"locale\": \"en\"");
    let merged_res = resolve_sync_conflict(
        device_b.path(),
        SyncConflictResolution::UseMerged,
        Some(&merged_json),
    )
    .expect("resolve merged");
    assert_eq!(merged_res.status, SyncOutcomeStatus::Pushed);
    let final_b = load_appearance_settings(device_b.path()).expect("final b");
    assert_eq!(final_b.ide_theme_id, "nord");
    assert_eq!(final_b.locale, "en");

    // Device A pulls merged update cleanly without conflict
    let a_pull = sync_settings_now(device_a.path()).expect("pull a");
    assert_eq!(a_pull.status, SyncOutcomeStatus::Pulled);
    assert_eq!(
        load_appearance_settings(device_a.path())
            .expect("a final")
            .locale,
        "en"
    );
}

#[test]
fn git_sync_against_real_bare_repo_handles_push_pull_conflict_and_rejects_option_injection() {
    // Option injection and unsafe schemes must be rejected fail-closed.
    assert!(validate_sync_git_remote("--upload-pack=sh").is_err());
    assert!(validate_sync_git_remote("ext::sh -c id").is_err());
    assert!(validate_sync_git_remote("http://insecure.example/repo.git").is_err());
    assert!(validate_sync_git_branch("--force").is_err());
    assert!(validate_sync_git_branch("main..evil").is_err());
    assert!(validate_sync_git_remote("https://github.com/krocon/dotfiles.git").is_ok());
    assert!(validate_sync_git_remote("git@github.com:krocon/dotfiles.git").is_ok());
    assert!(validate_sync_git_branch("main").is_ok());

    let bare_repo = TempDir::new().expect("bare repo");
    let status = Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .current_dir(bare_repo.path())
        .status()
        .expect("git init --bare");
    assert!(status.success(), "git init --bare must succeed");

    let dev_a = TempDir::new().expect("dev a");
    let dev_b = TempDir::new().expect("dev b");
    seed_rich_config_with_secrets(dev_a.path());

    let git_cfg = SettingsSyncConfig {
        mode: SyncBackendMode::Git,
        git_repo_url: Some(bare_repo.path().to_string_lossy().into_owned()),
        git_branch: "main".to_string(),
        device_label: Some("Mac".to_string()),
        ..SettingsSyncConfig::default()
    };
    save_settings_sync_config(dev_a.path(), git_cfg.clone()).expect("save git cfg a");
    save_settings_sync_config(dev_b.path(), git_cfg).expect("save git cfg b");

    // Device A pushes secret-free profile to bare Git repo
    let pushed = sync_settings_now(dev_a.path()).expect("git push a");
    assert_eq!(pushed.status, SyncOutcomeStatus::Pushed);
    assert!(pushed.secret_audit.stripped_count >= 9);

    // Verify commit in bare repo contains zero secrets
    let show_out = Command::new("git")
        .args(["show", "main:dev-commander-profile.json"])
        .current_dir(bare_repo.path())
        .output()
        .expect("git show");
    assert!(show_out.status.success());
    let committed_json = String::from_utf8_lossy(&show_out.stdout);
    assert!(!committed_json.contains("sk-ant-api03"));
    assert!(!committed_json.contains("super-secret-db-password"));
    assert!(committed_json.contains("islands-dark"));

    // Device B syncs -> Conflict -> Resolve Remote -> UpToDate
    let b_sync = sync_settings_now(dev_b.path()).expect("git sync b");
    assert_eq!(b_sync.status, SyncOutcomeStatus::Conflict);
    let b_resolved = resolve_sync_conflict(dev_b.path(), SyncConflictResolution::UseRemote, None)
        .expect("git resolve remote");
    assert_eq!(b_resolved.status, SyncOutcomeStatus::Pulled);
    assert_eq!(
        load_appearance_settings(dev_b.path())
            .expect("b appearance")
            .locale,
        "de"
    );

    let b_again = sync_settings_now(dev_b.path()).expect("git sync b2");
    assert_eq!(b_again.status, SyncOutcomeStatus::UpToDate);
}
