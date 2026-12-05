//! Consolidated Wave-4 Security, UTF-8 Panic Safety & Cross-Platform Regression Suite (Prompt 060).
//!
//! Covers:
//! - Path confinement & symlink traversal rejection (`resolve_confined_path`, `resolve_confined_relative_path`)
//! - Windows external terminal command-injection hardening (`build_external_terminal_command`)
//! - Multibyte UTF-8 / Emoji / German umlaut / CJK search & replace panic safety (`search_workspace`)
//! - Workspace Trust normalization (POSIX/Windows slashes, trailing separators, case-insensitivity) & revocation
//! - Secret detection & redaction (`scan_text_for_secrets`, `redact_secrets_in_text`)
//! - Keymap `+`-key normalization & zero-conflict verification (`normalize_chord`, `detect_keymap_conflicts`)
//! - Crash recovery PID liveness check (`is_process_alive`)
//! - Security-sensitive setting scope protection (`is_security_sensitive_setting_key`)

use dc_core::{
    ExternalTerminalProfile, KeyBindingEntry, SearchScope, WorkspaceSearchOptions,
    build_external_terminal_command, detect_keymap_conflicts, is_path_trusted, is_process_alive,
    is_security_sensitive_setting_key, load_workspace_trust, normalize_chord,
    normalize_trust_path_str, redact_secrets_in_text, resolve_confined_path,
    resolve_confined_relative_path, revoke_trust, scan_text_for_secrets, search_workspace,
    trust_folder,
};
use std::path::Path;
use tempfile::TempDir;

#[test]
fn path_confinement_blocks_parent_traversal_and_outside_symlinks() {
    let root = TempDir::new().expect("root temp dir");
    let outside = TempDir::new().expect("outside temp dir");
    let secret = outside.path().join("secret.txt");
    std::fs::write(&secret, "top-secret").expect("write secret");

    // Direct `..` traversal must be rejected.
    assert!(resolve_confined_relative_path(root.path(), Path::new("../secret.txt")).is_err());
    assert!(resolve_confined_path(root.path(), &root.path().join("sub/../../secret.txt")).is_err());

    // Valid nested path inside root must succeed.
    let nested = root.path().join("src/app.ts");
    let resolved = resolve_confined_path(root.path(), &nested).expect("valid confined path");
    assert!(resolved.ends_with(Path::new("src/app.ts")));

    // Symlink escaping outside workspace root must be rejected (Unix).
    #[cfg(unix)]
    {
        let link = root.path().join("escape_link");
        std::os::unix::fs::symlink(&secret, &link).expect("create symlink");
        assert!(
            resolve_confined_path(root.path(), &link).is_err(),
            "symlink pointing outside workspace root must be blocked"
        );
    }
}

#[test]
fn multibyte_utf8_umlauts_cjk_and_emoji_search_never_panics() {
    let dir = TempDir::new().expect("temp dir");
    let sample = dir.path().join("unicode.ts");
    std::fs::write(
        &sample,
        "const gruss = 'Grüße aus München — äöüß 🚀🔥';\n// 日本語コメントとテスト\nconst café = 'naïve';\n",
    )
    .expect("write unicode file");

    for query in ["Grüße", "äöü", "🚀", "日本語", "café", "München"] {
        let opts = WorkspaceSearchOptions {
            query: query.to_string(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            file_masks: vec![],
            scope: SearchScope::Project,
            max_results: 50,
        };
        let hits = std::sync::Mutex::new(Vec::new());
        let _stats = search_workspace(dir.path(), &opts, None, |hit| {
            hits.lock().expect("lock").push(hit);
        })
        .expect("search succeeds");
        assert!(
            !hits.lock().expect("lock").is_empty(),
            "expected UTF-8 hit for query '{query}' without panic"
        );
    }
}

#[test]
fn workspace_trust_normalizes_separators_case_and_enforces_revocation() {
    let cfg = TempDir::new().expect("cfg dir");
    let ws = TempDir::new().expect("ws dir");

    // Path normalization strips trailing slashes and normalizes Windows separators.
    assert_eq!(
        normalize_trust_path_str("C:\\Users\\Dev\\Repo\\", true),
        "c:/users/dev/repo"
    );
    assert_eq!(
        normalize_trust_path_str("/Users/Dev/Repo///", false),
        "/Users/Dev/Repo"
    );

    // Untrusted by default.
    let initial = load_workspace_trust(cfg.path()).expect("load trust");
    assert!(!is_path_trusted(&initial, ws.path()));

    // Trusting grants access to workspace and nested subdirectories.
    let trusted = trust_folder(cfg.path(), ws.path()).expect("trust folder");
    assert!(is_path_trusted(&trusted, ws.path()));
    assert!(is_path_trusted(&trusted, &ws.path().join("crates/dc-core")));

    // Revoking immediately removes trust.
    let revoked = revoke_trust(cfg.path(), ws.path()).expect("revoke trust");
    assert!(!is_path_trusted(&revoked, ws.path()));
}

#[test]
fn secret_scanner_and_redactor_scrub_tokens_without_leaking_plaintext() {
    let fake_github = ["ghp_", "1234567890abcdefghijklmnopqrstuvwxyzABCD"].concat();
    let fake_aws = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
    let sample = format!("GITHUB_TOKEN={fake_github}\nAWS_ACCESS_KEY_ID={fake_aws}\n");

    let findings = scan_text_for_secrets(".env", &sample);
    assert!(
        findings.len() >= 2,
        "expected both GitHub and AWS secrets to be detected, got: {findings:?}"
    );

    let redacted = redact_secrets_in_text(&sample);
    assert!(!redacted.contains(&fake_github));
    assert!(!redacted.contains(&fake_aws));
}

#[test]
fn keymap_plus_key_normalization_preserves_plus_and_detects_collisions() {
    assert_eq!(normalize_chord("Cmd++"), "Cmd++");
    assert_eq!(normalize_chord("Ctrl+Shift++"), "Ctrl+Shift++");
    assert_eq!(normalize_chord("Cmd+Alt+P"), "Alt+Cmd+P");

    let bindings = vec![
        KeyBindingEntry {
            action_id: "editor.zoomIn".to_string(),
            shortcut: "Cmd++".to_string(),
            when: "global".to_string(),
        },
        KeyBindingEntry {
            action_id: "editor.duplicateZoom".to_string(),
            shortcut: "Cmd++".to_string(),
            when: "global".to_string(),
        },
    ];
    let conflicts = detect_keymap_conflicts(&bindings);
    assert!(
        conflicts.iter().any(|c| c.shortcut == "Cmd++"),
        "expected collision on Cmd++, got: {conflicts:?}"
    );
}

#[test]
fn windows_external_terminal_args_do_not_allow_cmd_shell_injection() {
    let malicious_dir = Path::new("C:\\repo&calc.exe|whoami");
    let wt_profile = ExternalTerminalProfile {
        id: "windows-terminal".to_string(),
        name: "Windows Terminal".to_string(),
        executable: "wt.exe".to_string(),
        args: vec![],
        available: true,
        is_custom: false,
    };
    let spec = build_external_terminal_command(&wt_profile, malicious_dir);
    assert_eq!(spec.program, "wt.exe");
    // Must pass directory as a discrete argv item (never concatenated into `cmd /C ...`).
    assert!(!spec.args.iter().any(|a| a.eq_ignore_ascii_case("/C")));
    assert!(
        spec.args
            .contains(&malicious_dir.to_string_lossy().into_owned())
    );
}

#[test]
fn recovery_pid_liveness_and_security_sensitive_settings_are_enforced() {
    let my_pid = std::process::id();
    assert!(is_process_alive(my_pid), "current process must be alive");
    assert!(
        !is_process_alive(u32::MAX),
        "sentinel invalid PID must not report alive"
    );

    assert!(is_security_sensitive_setting_key(
        "terminal.integrated.shell"
    ));
    assert!(is_security_sensitive_setting_key("lsp.serverPath"));
    assert!(is_security_sensitive_setting_key("mcp.servers"));
    assert!(!is_security_sensitive_setting_key("editor.fontSize"));
}
