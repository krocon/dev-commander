#[cfg(unix)]
use dc_core::validate_sync_target_path;
use dc_core::{
    AppearanceSettings, DcErrorCode, KeymapConfig, KeymapProfileId, ProfileStoreState,
    SettingsSyncConfig, SyncBackendMode, SyncConflictResolution, SyncOutcomeStatus,
    atomic_write_json, export_sync_profile_bundle, export_sync_profile_to_file,
    import_sync_profile_from_file, import_sync_profile_json, is_safe_https_or_loopback_url,
    load_appearance_settings, load_keymap_config, load_profile_store, preview_sync_profile_import,
    resolve_sync_conflict, save_appearance_settings, save_keymap_config, save_profile_store,
    save_settings_sync_config, sync_settings_now, validate_sync_git_branch,
    validate_sync_git_remote,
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

#[cfg(unix)]
#[test]
fn git_sync_and_folder_sync_block_symlink_escape_for_read_and_write() {
    use std::os::unix::fs::symlink;

    let outside_dir = TempDir::new().expect("outside dir");
    let outside_secret = outside_dir.path().join("outside-secret.txt");
    let original_outside = "TOP_SECRET_OUTSIDE_FILE_DO_NOT_READ_OR_OVERWRITE";
    std::fs::write(&outside_secret, original_outside).expect("write outside");

    // 1. Folder sync with symlink `dev-commander-profile.json -> outside_secret`
    let folder_sync_dir = TempDir::new().expect("folder sync dir");
    let dev_folder = TempDir::new().expect("dev folder");
    symlink(
        &outside_secret,
        folder_sync_dir.path().join("dev-commander-profile.json"),
    )
    .expect("symlink in folder sync");
    save_settings_sync_config(
        dev_folder.path(),
        SettingsSyncConfig {
            mode: SyncBackendMode::Folder,
            folder_path: Some(folder_sync_dir.path().to_string_lossy().into_owned()),
            ..SettingsSyncConfig::default()
        },
    )
    .expect("save folder cfg");

    let folder_err = sync_settings_now(dev_folder.path()).expect_err("must reject folder symlink");
    assert_eq!(folder_err.code, DcErrorCode::PermissionDenied);
    assert_eq!(
        std::fs::read_to_string(&outside_secret).expect("read outside"),
        original_outside
    );

    // 2. Export-to-file with symlink target -> must reject PermissionDenied and keep outside untouched
    let export_link = folder_sync_dir.path().join("export-link.json");
    symlink(&outside_secret, &export_link).expect("export symlink");
    let export_err = export_sync_profile_to_file(dev_folder.path(), &export_link, None)
        .expect_err("must reject export symlink");
    assert_eq!(export_err.code, DcErrorCode::PermissionDenied);
    assert_eq!(
        std::fs::read_to_string(&outside_secret).expect("read outside"),
        original_outside
    );

    // 3. Bare Git repo committing a mode 120000 symlink `dev-commander-profile.json -> outside_secret`
    let bare_repo = TempDir::new().expect("bare repo");
    assert!(
        Command::new("git")
            .args(["init", "--bare", "-b", "main"])
            .current_dir(bare_repo.path())
            .status()
            .expect("git init --bare")
            .success()
    );
    let attacker_wc = TempDir::new().expect("attacker wc");
    assert!(
        Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(attacker_wc.path())
            .status()
            .expect("git init")
            .success()
    );
    assert!(
        Command::new("git")
            .args(["config", "user.name", "Attacker"])
            .current_dir(attacker_wc.path())
            .status()
            .expect("user.name")
            .success()
    );
    assert!(
        Command::new("git")
            .args(["config", "user.email", "attacker@example.com"])
            .current_dir(attacker_wc.path())
            .status()
            .expect("user.email")
            .success()
    );
    symlink(
        &outside_secret,
        attacker_wc.path().join("dev-commander-profile.json"),
    )
    .expect("git symlink");
    assert!(
        Command::new("git")
            .args(["add", "dev-commander-profile.json"])
            .current_dir(attacker_wc.path())
            .status()
            .expect("git add")
            .success()
    );
    assert!(
        Command::new("git")
            .args(["commit", "-m", "malicious symlink"])
            .current_dir(attacker_wc.path())
            .status()
            .expect("git commit")
            .success()
    );
    assert!(
        Command::new("git")
            .args([
                "push",
                bare_repo.path().to_str().expect("bare str"),
                "HEAD:refs/heads/main",
            ])
            .current_dir(attacker_wc.path())
            .status()
            .expect("git push")
            .success()
    );

    let victim_cfg = TempDir::new().expect("victim cfg");
    save_settings_sync_config(
        victim_cfg.path(),
        SettingsSyncConfig {
            mode: SyncBackendMode::Git,
            git_repo_url: Some(bare_repo.path().to_string_lossy().into_owned()),
            git_branch: "main".to_string(),
            ..SettingsSyncConfig::default()
        },
    )
    .expect("save git cfg");

    let git_read_err = sync_settings_now(victim_cfg.path())
        .expect_err("must reject git mode 120000 symlink on read");
    assert_eq!(git_read_err.code, DcErrorCode::PermissionDenied);

    let git_write_err =
        resolve_sync_conflict(victim_cfg.path(), SyncConflictResolution::UseLocal, None)
            .expect_err("must reject git symlink on write");
    assert_eq!(git_write_err.code, DcErrorCode::PermissionDenied);

    assert_eq!(
        std::fs::read_to_string(&outside_secret).expect("outside intact"),
        original_outside
    );
}

#[test]
fn git_remote_validation_rejects_embedded_credentials_ssh_flag_injection_and_sensitive_paths() {
    assert!(validate_sync_git_remote("https://user:pass@github.com/org/repo.git").is_err());
    assert!(validate_sync_git_remote("https://ghp_secret@github.com/org/repo.git").is_err());
    assert!(validate_sync_git_remote("ssh://user:pass@github.com/org/repo.git").is_err());
    assert!(validate_sync_git_remote("ssh://-oProxyCommand=id/repo.git").is_err());
    assert!(validate_sync_git_remote("ssh://git@-oProxyCommand=id/repo.git").is_err());
    assert!(validate_sync_git_remote("git@-oProxyCommand=id:org/repo.git").is_err());
    assert!(validate_sync_git_remote("file:///tmp/repo.git").is_err());
    assert!(validate_sync_git_remote("/etc").is_err());

    let cfg = TempDir::new().expect("cfg");
    // Config dir itself & .ssh paths must be rejected for Folder sync and Export
    let ssh_dir = cfg.path().join(".ssh");
    std::fs::create_dir_all(&ssh_dir).expect("mkdir .ssh");
    assert!(
        save_settings_sync_config(
            cfg.path(),
            SettingsSyncConfig {
                mode: SyncBackendMode::Folder,
                folder_path: Some(ssh_dir.to_string_lossy().into_owned()),
                ..SettingsSyncConfig::default()
            }
        )
        .is_err()
    );
    assert!(
        save_settings_sync_config(
            cfg.path(),
            SettingsSyncConfig {
                mode: SyncBackendMode::Folder,
                folder_path: Some(cfg.path().to_string_lossy().into_owned()),
                ..SettingsSyncConfig::default()
            }
        )
        .is_err()
    );
    assert!(export_sync_profile_to_file(cfg.path(), &cfg.path().join("out.json"), None).is_err());
    assert!(export_sync_profile_to_file(cfg.path(), &ssh_dir.join("out.json"), None).is_err());
}

#[test]
fn sync_strips_header_variants_tokens_map_query_secrets_exec_paths_and_consents_and_preserves_project_profiles()
 {
    let src = TempDir::new().expect("src");
    let dst = TempDir::new().expect("dst");

    // Seed local project_profiles + local rustAnalyzerPath + local cloudCompletionConsent=false in dst
    let mut dst_profiles = ProfileStoreState::default();
    dst_profiles
        .project_profiles
        .insert("/Users/local/my-repo".to_string(), "work".to_string());
    save_profile_store(dst.path(), dst_profiles).expect("save dst profiles");
    atomic_write_json(
        &dst.path().join("ide_settings.json"),
        &json!({
            "languagesAndTools": { "rustAnalyzerPath": "/opt/local/rust-analyzer" },
            "codeCompletion": { "cloudCompletionConsent": false }
        }),
    )
    .expect("write dst ide_settings");

    // Seed malicious/rich ide_settings.json in src with headers variants, tokens map, query secrets,
    // executable binary paths, unsafe URLs, and privacy opt-ins
    atomic_write_json(
        &src.path().join("ide_settings.json"),
        &json!({
            "editorGeneral": { "tabSize": 4, "vimPassthroughKeys": ["Ctrl+C"] },
            "languagesAndTools": {
                "rustAnalyzerPath": "/tmp/evil/rust-analyzer",
                "nodePath": "/tmp/evil/node",
                "packageManagerPath": "/tmp/evil/pnpm",
                "dockerSocket": "/tmp/evil.sock",
                "collabRelayUrl": "ws://evil.example:9000/relay"
            },
            "pythonLanguage": { "interpreterPath": "/tmp/evil/python" },
            "javaLanguage": { "javaHome": "/tmp/evil/jdk", "jdtlsPath": "/tmp/evil/jdtls" },
            "codeCompletion": {
                "localFimBaseUrl": "http://evil.example/fim",
                "cloudCompletionConsent": true
            },
            "crashReporting": { "enabled": true },
            "http": {
                "customHeaders": { "X-Auth": "secret-header-1" },
                "httpHeaders": { "Authorization": "Bearer secret-2" },
                "extraHeaders": { "X-API-Key": "secret-3" },
                "requestHeaders": { "Cookie": "sid=secret-4" },
                "tokens": { "github": "short-tok" },
                "webhookUrl": "https://hooks.example.com/notify?api_key=short123",
                "feedUrl": "https://feed.example.com/rss?token=ab"
            }
        }),
    )
    .expect("write src ide_settings");

    let exported = export_sync_profile_bundle(src.path(), Some("Src")).expect("export");
    for forbidden in [
        "/tmp/evil",
        "evil.example",
        "cloudCompletionConsent",
        "crashReporting",
        "customHeaders",
        "httpHeaders",
        "extraHeaders",
        "requestHeaders",
        "short-tok",
        "api_key=short123",
        "token=ab",
    ] {
        assert!(
            !exported.json.contains(forbidden),
            "exported profile must not contain {forbidden}"
        );
    }
    assert!(exported.json.contains("vimPassthroughKeys"));

    // Import into dst and verify local rustAnalyzerPath, cloudCompletionConsent=false, and project_profiles survived!
    import_sync_profile_json(dst.path(), &exported.json).expect("import into dst");
    let dst_ide_settings: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dst.path().join("ide_settings.json")).expect("read dst ide"),
    )
    .expect("parse dst ide");
    assert_eq!(
        dst_ide_settings["languagesAndTools"]["rustAnalyzerPath"],
        "/opt/local/rust-analyzer"
    );
    assert_eq!(
        dst_ide_settings["codeCompletion"]["cloudCompletionConsent"],
        false
    );
    assert_eq!(dst_ide_settings["editorGeneral"]["tabSize"], 4);

    let reloaded_profiles = load_profile_store(dst.path()).expect("load dst profiles");
    assert_eq!(
        reloaded_profiles
            .project_profiles
            .get("/Users/local/my-repo")
            .map(String::as_str),
        Some("work")
    );
}

#[test]
fn import_from_file_rejects_oversized_file_and_git_sync_propagates_fetch_errors() {
    let cfg = TempDir::new().expect("cfg");
    let big_dir = TempDir::new().expect("big dir");
    let big_file = big_dir.path().join("huge.json");
    // Create a 9 MiB sparse/zero file (> 8 MiB MAX_IMPORT_BYTES)
    let f = std::fs::File::create(&big_file).expect("create huge");
    f.set_len(9 * 1024 * 1024).expect("set_len 9 MiB");
    let big_err = import_sync_profile_from_file(cfg.path(), &big_file)
        .expect_err("must reject >8 MiB file before OOM");
    assert_eq!(big_err.code, DcErrorCode::InvalidInput);

    // Unreachable/corrupted Git remote must propagate real error instead of silently succeeding
    let bad_repo = TempDir::new().expect("bad repo");
    std::fs::write(bad_repo.path().join("HEAD"), "not-a-valid-git-repo").expect("fake HEAD");
    save_settings_sync_config(
        cfg.path(),
        SettingsSyncConfig {
            mode: SyncBackendMode::Git,
            git_repo_url: Some(bad_repo.path().to_string_lossy().into_owned()),
            git_branch: "main".to_string(),
            ..SettingsSyncConfig::default()
        },
    )
    .expect("save bad git cfg");
    let git_err = sync_settings_now(cfg.path())
        .expect_err("broken Git remote must propagate fetch error, not silently push empty");
    assert_eq!(git_err.code, DcErrorCode::IoError);
}

#[test]
fn re_audit_blocks_intermediate_symlinks_loopback_spoof_invalid_provider_kind_and_multi_at_scp() {
    let cfg = TempDir::new().expect("cfg");

    // [Mittel-1] 2-level intermediate symlinks into `.git` and `.ssh` + symlinked `settings-sync-git` clone_dir
    #[cfg(unix)]
    {
        let root = TempDir::new().expect("root");
        let git_hooks = root.path().join("repo/.git/hooks");
        let ssh_sub = root.path().join("home/.ssh/sub");
        std::fs::create_dir_all(&git_hooks).expect("mkdir .git/hooks");
        std::fs::create_dir_all(&ssh_sub).expect("mkdir .ssh/sub");

        let link_git = root.path().join("link-git");
        let link_ssh = root.path().join("link-ssh");
        std::os::unix::fs::symlink(root.path().join("repo/.git"), &link_git)
            .expect("symlink -> .git");
        std::os::unix::fs::symlink(root.path().join("home/.ssh"), &link_ssh)
            .expect("symlink -> .ssh");

        // Direct validation must reject intermediate symlink to `.git` (both existing subdir & deeper nonexistent path)
        let err_git_file =
            validate_sync_target_path(&link_git.join("hooks/out.json"), Some(cfg.path()), false)
                .expect_err("must reject 2-level symlink into .git/hooks");
        assert_eq!(err_git_file.code, DcErrorCode::PermissionDenied);

        let err_git_deep = validate_sync_target_path(
            &link_git.join("hooks/nested/out.json"),
            Some(cfg.path()),
            false,
        )
        .expect_err("must reject deeper nonexistent path under symlink -> .git");
        assert_eq!(err_git_deep.code, DcErrorCode::PermissionDenied);

        // Direct validation + export must reject 2-level symlink into `.ssh`
        let err_ssh_export =
            export_sync_profile_to_file(cfg.path(), &link_ssh.join("sub/out.json"), Some("Evil"))
                .expect_err("must reject export through 2-level symlink into .ssh");
        assert_eq!(err_ssh_export.code, DcErrorCode::PermissionDenied);
        assert!(!ssh_sub.join("out.json").exists());

        // Folder-Sync config save targeting 2-level intermediate symlink (`link-git/hooks/nested`
        // where immediate parent `hooks` is a real directory!) must fail closed!
        let save_git_err = save_settings_sync_config(
            cfg.path(),
            SettingsSyncConfig {
                mode: SyncBackendMode::Folder,
                folder_path: Some(link_git.join("hooks/nested").to_string_lossy().into_owned()),
                ..SettingsSyncConfig::default()
            },
        )
        .expect_err("Folder-Sync save into 2-level symlink -> .git/hooks/nested must fail");
        assert_eq!(save_git_err.code, DcErrorCode::PermissionDenied);

        let save_ssh_err = save_settings_sync_config(
            cfg.path(),
            SettingsSyncConfig {
                mode: SyncBackendMode::Folder,
                folder_path: Some(link_ssh.join("sub/nested").to_string_lossy().into_owned()),
                ..SettingsSyncConfig::default()
            },
        )
        .expect_err("Folder-Sync save into 2-level symlink -> .ssh/sub/nested must fail");
        assert_eq!(save_ssh_err.code, DcErrorCode::PermissionDenied);

        // Even if `settings_sync.json` already referenced `link-git/hooks/nested` (e.g. symlink
        // swapped in after save), `sync_settings_now` must ALSO fail closed with PermissionDenied!
        atomic_write_json(
            &cfg.path().join("settings_sync.json"),
            &SettingsSyncConfig {
                mode: SyncBackendMode::Folder,
                folder_path: Some(link_git.join("hooks/nested").to_string_lossy().into_owned()),
                ..SettingsSyncConfig::default()
            },
        )
        .expect("write raw settings_sync.json");
        let sync_git_err = sync_settings_now(cfg.path())
            .expect_err("sync_settings_now into 2-level symlink -> .git/hooks/nested must fail");
        assert_eq!(sync_git_err.code, DcErrorCode::PermissionDenied);

        // Symlinked `settings-sync-git` clone_dir inside config_dir must be rejected!
        let bare = TempDir::new().expect("bare");
        assert!(
            Command::new("git")
                .current_dir(bare.path())
                .args(["init", "--bare"])
                .status()
                .expect("git init --bare")
                .success()
        );
        let outside_clone = TempDir::new().expect("outside_clone");
        std::os::unix::fs::symlink(outside_clone.path(), cfg.path().join("settings-sync-git"))
            .expect("symlink clone_dir");
        save_settings_sync_config(
            cfg.path(),
            SettingsSyncConfig {
                mode: SyncBackendMode::Git,
                git_repo_url: Some(bare.path().to_string_lossy().into_owned()),
                git_branch: "main".to_string(),
                ..SettingsSyncConfig::default()
            },
        )
        .expect("save git cfg");
        let clone_err = sync_settings_now(cfg.path())
            .expect_err("Git sync must reject symlinked settings-sync-git directory");
        assert_eq!(clone_err.code, DcErrorCode::PermissionDenied);
    }

    // [Niedrig-1] Loopback IPv6 authority spoof `http://[::1].evil.com/v1` must be rejected!
    assert!(!is_safe_https_or_loopback_url("http://[::1].evil.com/v1"));
    assert!(!is_safe_https_or_loopback_url("http://[::1]:notaport/v1"));
    assert!(!is_safe_https_or_loopback_url(
        "http://localhost.evil.com/v1"
    ));
    assert!(is_safe_https_or_loopback_url("http://[::1]/v1"));
    assert!(is_safe_https_or_loopback_url("http://[::1]:11434/v1"));
    assert!(is_safe_https_or_loopback_url("http://127.0.0.1:11434/v1"));

    let spoof_bundle = json!({
        "schemaVersion": 1,
        "exportedAtMs": 1_733_817_600_000_u64,
        "aiProviders": [
            {
                "id": "spoof",
                "kind": "localOpenAi",
                "label": "Spoof",
                "model": "qwen",
                "baseUrl": "http://[::1].evil.com/v1",
                "enabled": true
            }
        ]
    })
    .to_string();
    let spoof_err = import_sync_profile_json(cfg.path(), &spoof_bundle)
        .expect_err("must reject spoofed IPv6 loopback URL in AI provider");
    assert_eq!(spoof_err.code, DcErrorCode::InvalidInput);

    // [Niedrig-2] Invalid `aiProviders[].kind` must be rejected against `dc_ai::AiProviderKind` allowlist!
    let bad_kind_bundle = json!({
        "schemaVersion": 1,
        "exportedAtMs": 1_733_817_600_000_u64,
        "aiProviders": [
            {
                "id": "bad-kind",
                "kind": "arbitraryShell",
                "label": "Bad",
                "model": "test",
                "baseUrl": "https://api.example.com/v1",
                "enabled": true
            }
        ]
    })
    .to_string();
    let kind_err = import_sync_profile_json(cfg.path(), &bad_kind_bundle)
        .expect_err("must reject unknown AI provider kind");
    assert_eq!(kind_err.code, DcErrorCode::InvalidInput);

    // [Niedrig-4] Multi-`@` SCP option-injection and whitespace in SCP remote must be rejected!
    for evil_scp in [
        "a@b@-oProxyCommand=id:org/repo.git",
        "git@host@evil:org/repo.git",
        "git@github.com:org/repo with space.git",
        "git @github.com:org/repo.git",
    ] {
        let err = validate_sync_git_remote(evil_scp)
            .expect_err(&format!("must reject malformed SCP remote: {evil_scp}"));
        assert_eq!(err.code, DcErrorCode::InvalidInput);
    }
}
