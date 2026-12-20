use super::*;
use crate::error::DcErrorCode;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

#[test]
fn trust_prompt_state_separates_undecided_from_explicit_decisions() {
    let config_dir = TempDir::new().expect("config dir");
    let root = TempDir::new().expect("workspace root");
    let child = root.path().join("packages").join("app");
    fs::create_dir_all(&child).expect("create child");
    let other = TempDir::new().expect("other root");

    let initial = load_workspace_trust(config_dir.path()).expect("load initial");
    assert_eq!(
        workspace_trust_prompt_state(&initial, root.path()),
        TrustPromptState::Undecided
    );

    let trusted = trust_folder(config_dir.path(), root.path()).expect("trust root");
    assert_eq!(
        workspace_trust_prompt_state(&trusted, &child),
        TrustPromptState::Trusted
    );
    assert_eq!(
        workspace_trust_prompt_state(&trusted, other.path()),
        TrustPromptState::Undecided
    );

    // "Stay in Restricted Mode" is remembered, also for folders below the decision.
    let restricted = revoke_trust(config_dir.path(), root.path()).expect("restrict root");
    assert_eq!(
        workspace_trust_prompt_state(&restricted, root.path()),
        TrustPromptState::Restricted
    );
    assert_eq!(
        workspace_trust_prompt_state(&restricted, &child),
        TrustPromptState::Restricted
    );

    let trust_all = WorkspaceTrustState {
        trust_all: true,
        ..WorkspaceTrustState::default()
    };
    assert_eq!(
        workspace_trust_prompt_state(&trust_all, other.path()),
        TrustPromptState::Trusted
    );
}

#[test]
fn workspace_trust_supports_parent_inheritance_revocation_and_capability_gate() {
    let config_dir = TempDir::new().expect("config dir");
    let root = TempDir::new().expect("root dir");
    let child = root.path().join("packages").join("app");
    let sibling = TempDir::new().expect("sibling dir");
    fs::create_dir_all(&child).expect("create child");

    let initial = load_workspace_trust(config_dir.path()).expect("load initial");
    assert!(!is_path_trusted(&initial, &child));
    assert!(!is_workspace_capability_allowed(
        &initial,
        &child,
        TrustCapability::RunWorkspaceTasks
    ));

    // Trust parent -> child inherits trust, unrelated sibling stays restricted.
    let trusted_state = trust_folder(config_dir.path(), root.path()).expect("trust parent");
    assert!(is_path_trusted(&trusted_state, root.path()));
    assert!(is_path_trusted(&trusted_state, &child));
    assert!(!is_path_trusted(&trusted_state, sibling.path()));

    // Every security-sensitive capability is allowed in Trusted mode and blocked in Restricted mode.
    let all_caps = [
        TrustCapability::RunWorkspaceTasks,
        TrustCapability::SpawnWorkspaceLsp,
        TrustCapability::LoadWorkspaceExtensions,
        TrustCapability::RunGitHooks,
        TrustCapability::RunHttpScripts,
        TrustCapability::RunMcpServers,
        TrustCapability::RunAiShellCommands,
        TrustCapability::RunDevContainerPostCreate,
    ];
    for cap in all_caps {
        assert!(is_capability_allowed(TrustDecision::Trusted, cap));
        assert!(!is_capability_allowed(TrustDecision::Restricted, cap));
        assert!(is_workspace_capability_allowed(&trusted_state, &child, cap));
        assert!(!is_workspace_capability_allowed(
            &trusted_state,
            sibling.path(),
            cap
        ));
    }

    // Explicitly revoking trust on child overrides parent trust for child while keeping parent trusted.
    let revoked_child = revoke_trust(config_dir.path(), &child).expect("revoke child");
    assert!(is_path_trusted(&revoked_child, root.path()));
    assert!(!is_path_trusted(&revoked_child, &child));

    // Sibling directory with shared string prefix (`/app` vs `/app2`) must NOT inherit trust.
    // Real paths under the temp root keep this portable: on Windows a POSIX-style
    // `/workspace/app` resolves against the current drive and would never match.
    let app = root.path().join("app");
    let prefix_state = WorkspaceTrustState {
        trusted_folders: vec![normalize_trust_path(&app).expect("normalize app")],
        restricted_folders: Vec::new(),
        trust_all: false,
    };
    assert!(is_path_trusted(&prefix_state, &app.join("src")));
    assert!(!is_path_trusted(&prefix_state, &root.path().join("app2")));
}

#[test]
fn redacts_multiline_pem_private_key_blocks_and_honors_prev_line_ignore() {
    let pem_block = [
        "-----BEGIN ",
        "PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n-----END ",
        "PRIVATE KEY-----",
    ]
    .concat();
    let redacted = redact_secrets_in_text(&format!("key:\n{pem_block}\nend"));
    assert!(!redacted.contains("MIIEvQIBADAN"));
    assert!(redacted.contains("[REDACTED:PRIVATE_KEY]"));
    assert!(scan_text_for_secrets("key.pem", &redacted).is_empty());

    let ignored_next_line = format!(
        "// dc-secret-ignore\nconst k = \"{}\";\n",
        ["AKIA", "IOSFODNN7EXAMPLE"].concat()
    );
    assert!(scan_text_for_secrets("fixture.ts", &ignored_next_line).is_empty());
}

#[test]
fn detects_all_secret_patterns_honors_ignore_directive_and_never_leaks_raw_secrets() {
    let fake_aws = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
    let fake_gh = ["ghp_", "aBcDeFgHiJkLmNoPqRsTuVwXyZ123456"].concat();
    let fake_openai = ["sk-", "proj-AbCdEfGhIjKlMnOpQrStUvWxYz123456"].concat();
    let fake_anthropic = ["sk-ant-", "api03-AbCdEfGhIjKlMnOpQrStUvWxYz"].concat();
    let fake_google = ["AIza", "SyDaBcDeFgHiJkLmNoPqRsTuVwXyZ123456"].concat();
    let fake_stripe = ["sk_live_", "51AbCdEfGhIjKlMnOpQrStUv"].concat();
    let fake_slack = ["xoxb-", "1234567890-abcdefGHIJKL"].concat();
    let fake_pem = ["-----BEGIN ", "RSA PRIVATE KEY-----"].concat();
    let fake_basic = "https://admin:Sup3rS3cr3tPass@db.internal.local/prod";
    let fake_entropy = "MY_SERVICE_SECRET = \"9fK2mP8qR4vW7xZ1bN6cT3yL5jH0dG\"";
    let ignored_aws = ["AKIA", "IGNOREDKEY1234567890"].concat();

    let sample = format!(
        concat!(
            "aws={}\n",
            "gh={}\n",
            "openai={}\n",
            "anthropic={}\n",
            "google={}\n",
            "stripe={}\n",
            "slack={}\n",
            "{}\n",
            "url={}\n",
            "{}\n",
            "ignored={} # dc-secret-ignore\n",
        ),
        fake_aws,
        fake_gh,
        fake_openai,
        fake_anthropic,
        fake_google,
        fake_stripe,
        fake_slack,
        fake_pem,
        fake_basic,
        fake_entropy,
        ignored_aws
    );

    let findings = scan_text_for_secrets("src/config.ts", &sample);
    let rule_ids: Vec<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(rule_ids.contains(&"aws-access-key"));
    assert!(rule_ids.contains(&"github-pat"));
    assert!(rule_ids.contains(&"openai-api-key"));
    assert!(rule_ids.contains(&"anthropic-api-key"));
    assert!(rule_ids.contains(&"google-api-key"));
    assert!(rule_ids.contains(&"stripe-live-key"));
    assert!(rule_ids.contains(&"slack-token"));
    assert!(rule_ids.contains(&"pem-private-key"));
    assert!(rule_ids.contains(&"basic-auth-url"));
    assert!(rule_ids.contains(&"high-entropy-secret"));
    // Line 11 had `# dc-secret-ignore`, so only 10 findings must exist.
    assert_eq!(findings.len(), 10);

    // Verify ZERO raw secret values ever appear in `redacted_preview`.
    let raw_secrets = [
        fake_aws.as_str(),
        fake_gh.as_str(),
        fake_openai.as_str(),
        fake_anthropic.as_str(),
        fake_google.as_str(),
        fake_stripe.as_str(),
        fake_slack.as_str(),
        "Sup3rS3cr3tPass",
        "9fK2mP8qR4vW7xZ1bN6cT3yL5jH0dG",
    ];
    for finding in &findings {
        for secret in &raw_secrets {
            assert!(
                !finding.redacted_preview.contains(secret),
                "raw secret leaked in redacted_preview: {}",
                finding.redacted_preview
            );
        }
    }

    // Verify full redaction strips every single secret cleanly.
    let redacted = redact_secrets_in_text(&sample);
    for secret in &raw_secrets {
        assert!(
            !redacted.contains(secret),
            "raw secret survived redact_secrets_in_text"
        );
    }
    assert!(scan_text_for_secrets("redacted.log", &redacted).is_empty());
}

#[test]
fn parses_pnpm_npm_and_cargo_audit_json_fixtures() {
    let pnpm_json = r#"{
      "advisories": {
        "1098": {
          "module_name": "lodash",
          "title": "Prototype Pollution",
          "severity": "high",
          "github_advisory_id": "GHSA-jf85-cpcp-j695",
          "patched_versions": ">=4.17.21",
          "url": "https://github.com/advisories/GHSA-jf85-cpcp-j695",
          "findings": [{ "version": "4.17.19" }]
        }
      }
    }"#;
    let pnpm = parse_pnpm_audit_json(pnpm_json).expect("parse pnpm audit");
    assert_eq!(pnpm.len(), 1);
    assert_eq!(pnpm[0].package_name, "lodash");
    assert_eq!(pnpm[0].severity, VulnerabilitySeverity::High);
    assert_eq!(pnpm[0].fixed_version.as_deref(), Some(">=4.17.21"));

    let npm_json = r#"{
      "vulnerabilities": {
        "axios": {
          "name": "axios",
          "severity": "critical",
          "range": "<1.6.0",
          "via": [
            {
              "source": 1094521,
              "title": "Axios CSRF vulnerability",
              "severity": "critical",
              "url": "https://github.com/advisories/GHSA-wf5p-g6vw-rhxx"
            }
          ],
          "fixAvailable": { "name": "axios", "version": "1.6.0" }
        }
      }
    }"#;
    let npm = parse_npm_audit_json(npm_json).expect("parse npm audit");
    assert_eq!(npm.len(), 1);
    assert_eq!(npm[0].package_name, "axios");
    assert_eq!(npm[0].severity, VulnerabilitySeverity::Critical);
    assert_eq!(npm[0].fixed_version.as_deref(), Some(">=1.6.0"));

    let cargo_json = r#"{
      "vulnerabilities": {
        "list": [
          {
            "advisory": {
              "id": "RUSTSEC-2023-0071",
              "title": "Marvin Attack in rsa",
              "url": "https://rustsec.org/advisories/RUSTSEC-2023-0071",
              "cvss": "CVSS:3.1/AV:N/AC:H/PR:N/UI:N/S:U/C:H/I:N/A:N"
            },
            "versions": { "patched": [">=0.9.6"] },
            "package": { "name": "rsa", "version": "0.9.2" }
          }
        ]
      }
    }"#;
    let cargo = parse_cargo_audit_json(cargo_json).expect("parse cargo audit");
    assert_eq!(cargo.len(), 1);
    assert_eq!(cargo[0].package_name, "rsa");
    assert_eq!(cargo[0].advisory_id, "RUSTSEC-2023-0071");
    assert_eq!(cargo[0].severity, VulnerabilitySeverity::High);
    assert_eq!(cargo[0].fixed_version.as_deref(), Some(">=0.9.6"));

    let mocks = mock_dependency_vulnerabilities();
    assert_eq!(mocks.len(), 4);
}

#[test]
fn require_trusted_workspace_in_rejects_empty_untrusted_and_revoked_paths() {
    let cfg = TempDir::new().expect("cfg tempdir");
    let ws = TempDir::new().expect("ws tempdir");
    let nested = ws.path().join("src").join("main.rs");

    // Empty path fails closed.
    let empty_err = require_trusted_workspace_in(cfg.path(), Path::new(""))
        .expect_err("empty target must fail closed");
    assert_eq!(empty_err.code, DcErrorCode::PermissionDenied);

    // Untrusted workspace and nested file both fail closed.
    let untrusted_err = require_trusted_workspace_in(cfg.path(), ws.path())
        .expect_err("untrusted workspace must fail");
    assert_eq!(untrusted_err.code, DcErrorCode::PermissionDenied);
    let nested_err = require_trusted_workspace_in(cfg.path(), &nested)
        .expect_err("untrusted nested file must fail");
    assert_eq!(nested_err.code, DcErrorCode::PermissionDenied);

    // Trusting the workspace allows both root and nested files.
    trust_folder(cfg.path(), ws.path()).expect("trust folder");
    require_trusted_workspace_in(cfg.path(), ws.path()).expect("trusted root allowed");
    require_trusted_workspace_in(cfg.path(), &nested).expect("trusted nested allowed");

    // Revoking trust blocks access again.
    revoke_trust(cfg.path(), ws.path()).expect("revoke trust");
    let revoked_err = require_trusted_workspace_in(cfg.path(), &nested)
        .expect_err("revoked workspace must fail again");
    assert_eq!(revoked_err.code, DcErrorCode::PermissionDenied);
}

#[test]
fn normalize_trust_path_blocks_dotdot_and_symlink_traversal_escapes() {
    let cfg = TempDir::new().expect("cfg tempdir");
    let parent = TempDir::new().expect("parent tempdir");
    let trusted_ws = parent.path().join("trusted-ws");
    let outside_dir = parent.path().join("outside");
    std::fs::create_dir_all(&trusted_ws).expect("create trusted ws");
    std::fs::create_dir_all(&outside_dir).expect("create outside dir");

    trust_folder(cfg.path(), &trusted_ws).expect("trust workspace");

    // Critical regression: non-existent child followed by `..` escaping trusted root.
    let escape_outside = trusted_ws
        .join("nonexistent")
        .join("..")
        .join("..")
        .join("outside")
        .join("pwn.txt");
    let err1 = require_trusted_workspace_in(cfg.path(), &escape_outside)
        .expect_err("nonexistent/../.. traversal outside trusted root must be denied");
    assert_eq!(err1.code, DcErrorCode::PermissionDenied);

    let escape_trust_store = trusted_ws
        .join("ghost")
        .join("..")
        .join("..")
        .join("workspace-trust.json");
    let err2 = require_trusted_workspace_in(cfg.path(), &escape_trust_store)
        .expect_err("ghost/../../workspace-trust.json traversal must be denied");
    assert_eq!(err2.code, DcErrorCode::PermissionDenied);

    let escape_deep = trusted_ws
        .join("ghost")
        .join("..")
        .join("..")
        .join("..")
        .join("outside")
        .join("pwn.txt");
    let err3 = require_trusted_workspace_in(cfg.path(), &escape_deep)
        .expect_err("deep dotdot escape must be denied");
    assert_eq!(err3.code, DcErrorCode::PermissionDenied);

    // Internal `..` that legitimately stays inside the trusted workspace is still allowed.
    let internal_ok = trusted_ws.join("src").join("..").join("README.md");
    require_trusted_workspace_in(cfg.path(), &internal_ok)
        .expect("internal path remaining inside trusted root should be allowed");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = trusted_ws.join("escape-link");
        symlink(&outside_dir, &link).expect("create escape symlink");
        let via_symlink = link.join("secret.txt");
        let err4 = require_trusted_workspace_in(cfg.path(), &via_symlink)
            .expect_err("symlink pointing outside trusted root must be denied");
        assert_eq!(err4.code, DcErrorCode::PermissionDenied);

        let via_symlink_dotdot = link.join("sub").join("..").join("..").join("secret.txt");
        let err5 = require_trusted_workspace_in(cfg.path(), &via_symlink_dotdot)
            .expect_err("symlink + dotdot escaping trusted root must be denied");
        assert_eq!(err5.code, DcErrorCode::PermissionDenied);

        // Dangling symlink pointing to a non-existent file outside the trusted workspace.
        let dangling = trusted_ws.join("dangling-escape");
        symlink(outside_dir.join("new-pwn.txt"), &dangling).expect("create dangling symlink");
        let err6 = require_trusted_workspace_in(cfg.path(), &dangling)
            .expect_err("dangling symlink targeting outside workspace must be denied");
        assert_eq!(err6.code, DcErrorCode::PermissionDenied);

        // Relative dangling symlink escaping via `..`.
        let rel_dangling = trusted_ws.join("rel-dangling");
        symlink(Path::new("../outside/future.txt"), &rel_dangling)
            .expect("create relative dangling symlink");
        let err7 = require_trusted_workspace_in(cfg.path(), &rel_dangling)
            .expect_err("relative dangling symlink escaping trusted root must be denied");
        assert_eq!(err7.code, DcErrorCode::PermissionDenied);

        // Symlink cycle must fail closed with PermissionDenied (not infinite recursion).
        let loop_a = trusted_ws.join("loop-a");
        let loop_b = trusted_ws.join("loop-b");
        symlink(&loop_b, &loop_a).expect("loop a");
        symlink(&loop_a, &loop_b).expect("loop b");
        let err8 = require_trusted_workspace_in(cfg.path(), &loop_a)
            .expect_err("symlink cycle must fail closed");
        assert_eq!(err8.code, DcErrorCode::PermissionDenied);
    }
}
