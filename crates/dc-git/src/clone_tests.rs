//! Unit tests for the pure clone helpers (`clone.rs`).

use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::clone::*;

fn url_key(url: &str) -> Option<String> {
    validate_clone_url(url).err().and_then(|e| e.message_key)
}

#[test]
fn validate_clone_url_accepts_every_supported_form() {
    for url in [
        "https://github.com/owner/repo.git",
        "  https://gitlab.com/group/sub/repo  ",
        "http://127.0.0.1:8080/repo.git",
        "ssh://git@host.example.com:2222/owner/repo.git",
        "git://host.example.com/repo.git",
        "git+ssh://git@host/repo.git",
        "file:///tmp/repo.git",
        "file:///C:/repos/repo.git",
        "git@github.com:owner/repo.git",
        "host.example.com:owner/repo.git",
        "/srv/git/repo.git",
        "C:\\repos\\repo.git",
        "C:/repos/repo.git",
        "\\\\server\\share\\repo.git",
    ] {
        let info = validate_clone_url(url).unwrap_or_else(|e| panic!("{url}: {e:?}"));
        assert_eq!(info.url, url.trim());
    }
}

#[test]
fn validate_clone_url_rejects_options_transport_helpers_and_garbage() {
    assert_eq!(url_key("").as_deref(), Some("errors.clone.url.empty"));
    assert_eq!(url_key("   ").as_deref(), Some("errors.clone.url.empty"));
    assert_eq!(
        url_key("-uecho${IFS}pwned").as_deref(),
        Some("errors.clone.url.option")
    );
    assert_eq!(
        url_key("--upload-pack=touch /tmp/x").as_deref(),
        Some("errors.clone.url.option")
    );
    assert_eq!(
        url_key("ext::sh -c touch% /tmp/pwned").as_deref(),
        Some("errors.clone.url.transport")
    );
    assert_eq!(
        url_key("fd::17").as_deref(),
        Some("errors.clone.url.transport")
    );
    assert_eq!(
        url_key("foo::https://host/repo").as_deref(),
        Some("errors.clone.url.transport")
    );
    assert_eq!(
        url_key("https://host/repo\0.git").as_deref(),
        Some("errors.clone.url.control")
    );
    assert_eq!(
        url_key("https://host/re\npo").as_deref(),
        Some("errors.clone.url.control")
    );
    assert_eq!(
        url_key("ftp://host/repo.git").as_deref(),
        Some("errors.clone.url.scheme")
    );
    assert_eq!(
        url_key("javascript://alert(1)").as_deref(),
        Some("errors.clone.url.scheme")
    );
    assert_eq!(
        url_key("https:///repo").as_deref(),
        Some("errors.clone.url.invalid")
    );
    assert_eq!(
        url_key("relative/repo").as_deref(),
        Some("errors.clone.url.invalid")
    );
    assert_eq!(url_key("repo").as_deref(), Some("errors.clone.url.invalid"));
    assert_eq!(
        url_key(&format!("https://host/{}", "a".repeat(MAX_CLONE_URL_LEN))).as_deref(),
        Some("errors.clone.url.tooLong")
    );
}

#[test]
fn validate_clone_url_strips_credentials_and_warns() {
    let info = validate_clone_url("https://user:s3cret@github.com/o/r.git").expect("valid");
    assert_eq!(info.display_url, "https://github.com/o/r.git");
    assert_eq!(info.userinfo.as_deref(), Some("user:s3cret"));
    assert_eq!(info.warnings, vec![CloneUrlWarning::CredentialsInUrl]);

    let token = validate_clone_url("https://ghp_abcdef123456@github.com/o/r.git").expect("valid");
    assert_eq!(token.display_url, "https://github.com/o/r.git");
    assert!(token.warnings.contains(&CloneUrlWarning::CredentialsInUrl));

    let plain_http = validate_clone_url("http://host/r.git").expect("valid");
    assert_eq!(plain_http.warnings, vec![CloneUrlWarning::Unencrypted]);
    let git = validate_clone_url("git://host/r.git").expect("valid");
    assert_eq!(git.warnings, vec![CloneUrlWarning::Unencrypted]);

    // An SSH user name is not a credential and stays.
    let ssh = validate_clone_url("ssh://git@host/r.git").expect("valid");
    assert_eq!(ssh.display_url, "ssh://git@host/r.git");
    assert!(ssh.userinfo.is_none());
    assert!(ssh.warnings.is_empty());
    let scp = validate_clone_url("git@github.com:o/r.git").expect("valid");
    assert_eq!(scp.display_url, "git@github.com:o/r.git");
}

#[test]
fn validate_clone_depth_bounds() {
    assert!(validate_clone_depth(None).is_ok());
    assert!(validate_clone_depth(Some(1)).is_ok());
    assert!(validate_clone_depth(Some(MAX_CLONE_DEPTH)).is_ok());
    assert!(validate_clone_depth(Some(0)).is_err());
    assert!(validate_clone_depth(Some(MAX_CLONE_DEPTH + 1)).is_err());
}

#[test]
fn derive_repo_directory_name_covers_all_url_forms() {
    let cases = [
        ("https://github.com/owner/repo.git", "repo"),
        ("https://github.com/owner/repo", "repo"),
        ("https://github.com/owner/repo/", "repo"),
        ("https://github.com/owner/repo.git/", "repo"),
        ("https://github.com/owner/repo.git?ref=main#readme", "repo"),
        (
            "https://user:token@github.com/owner/My%20Repo.git",
            "My Repo",
        ),
        ("ssh://git@host.example.com:2222/owner/repo.git", "repo"),
        ("git@github.com:owner/repo.git", "repo"),
        ("git@gitlab.com:group/sub/deeper/project.git", "project"),
        ("https://gitlab.com/group/sub/deeper/project", "project"),
        ("git://host/repo.GIT", "repo"),
        ("file:///tmp/clone src/Repo Ü#&.git", "Repo Ü#&"),
        ("/srv/git/repo.git", "repo"),
        ("/srv/git/repo/.git", "repo"),
        ("C:\\Users\\me\\repos\\tool.git", "tool"),
        ("\\\\server\\share\\tool", "tool"),
        ("https://host/owner/con.git", "con_"),
        ("https://host/owner/what%3Fnot.git", "what_not"),
        ("https://host/owner/-dash", "_dash"),
        ("https://host/owner/trailing.", "trailing"),
    ];
    for (url, expected) in cases {
        assert_eq!(
            derive_repo_directory_name(url).as_deref(),
            Some(expected),
            "{url}"
        );
    }
    assert_eq!(derive_repo_directory_name(""), None);
    assert_eq!(derive_repo_directory_name("https://host/.git"), None);
    assert_eq!(derive_repo_directory_name("https://host/"), None);
}

#[test]
fn directory_names_valid_on_all_platforms() {
    assert_eq!(directory_name_problem("repo"), None);
    assert_eq!(directory_name_problem("Klon Ü#&"), None);
    assert!(directory_name_problem("").is_some());
    assert!(directory_name_problem("..").is_some());
    assert!(directory_name_problem("a:b").is_some());
    assert!(directory_name_problem("a*b").is_some());
    assert!(directory_name_problem("trailing.").is_some());
    assert!(directory_name_problem("trailing ").is_some());
    assert!(directory_name_problem("-x").is_some());
    assert!(directory_name_problem("NUL").is_some());
    assert!(directory_name_problem("com1.txt").is_some());
    assert!(directory_name_problem("lpt9").is_some());
    assert_eq!(directory_name_problem("console"), None);
}

#[test]
fn parse_clone_progress_line_recognizes_every_phase() {
    let cases = [
        (
            "Cloning into 'repo'...",
            CloneProgressPhase::Connecting,
            None,
        ),
        (
            "remote: Enumerating objects: 12, done.",
            CloneProgressPhase::Counting,
            None,
        ),
        (
            "remote: Counting objects:  42% (5/12)",
            CloneProgressPhase::Counting,
            Some(42),
        ),
        (
            "remote: Compressing objects: 100% (8/8), done.",
            CloneProgressPhase::Compressing,
            Some(100),
        ),
        (
            "Receiving objects:   7% (1/12), 1.20 MiB | 2.00 MiB/s",
            CloneProgressPhase::Receiving,
            Some(7),
        ),
        (
            "Resolving deltas:  50% (2/4)",
            CloneProgressPhase::Resolving,
            Some(50),
        ),
        (
            "Updating files:  99% (990/1000)",
            CloneProgressPhase::CheckingOut,
            Some(99),
        ),
        (
            "Checking out files: 100% (3/3), done.",
            CloneProgressPhase::CheckingOut,
            Some(100),
        ),
    ];
    for (line, phase, percent) in cases {
        let event = parse_clone_progress_line(line).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(event.phase, phase, "{line}");
        assert_eq!(event.percent, percent, "{line}");
        assert_eq!(event.message, line.trim());
    }
    assert!(parse_clone_progress_line("remote: Total 12 (delta 2), reused 0").is_none());
    assert!(parse_clone_progress_line("warning: redirecting to https://x").is_none());
}

#[test]
fn classify_clone_failure_maps_every_kind() {
    let cases = [
        (
            "fatal: Authentication failed for 'https://github.com/o/r.git/'",
            CloneFailureKind::AuthenticationFailed,
        ),
        (
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            CloneFailureKind::AuthenticationFailed,
        ),
        (
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            CloneFailureKind::AuthenticationFailed,
        ),
        (
            "Host key verification failed.\nfatal: Could not read from remote repository.",
            CloneFailureKind::HostKeyVerificationFailed,
        ),
        (
            "remote: Repository not found.\nfatal: repository 'https://github.com/o/x.git/' not found",
            CloneFailureKind::RepositoryNotFound,
        ),
        (
            "fatal: '/tmp/nothing.git' does not appear to be a git repository",
            CloneFailureKind::RepositoryNotFound,
        ),
        (
            "fatal: unable to access 'https://nohost.invalid/r.git/': Could not resolve host: nohost.invalid",
            CloneFailureKind::NetworkUnreachable,
        ),
        (
            "fatal: unable to access 'http://127.0.0.1:9/r.git/': Failed to connect to 127.0.0.1 port 9: Connection refused",
            CloneFailureKind::NetworkUnreachable,
        ),
        (
            "fatal: destination path 'repo' already exists and is not an empty directory.",
            CloneFailureKind::DestinationNotEmpty,
        ),
        (
            "fatal: transport 'ext' not allowed",
            CloneFailureKind::InvalidUrl,
        ),
        (
            "git: 'remote-foo' is not a git command.\nfatal: unable to find remote helper for 'foo'",
            CloneFailureKind::InvalidUrl,
        ),
        ("fatal: something odd", CloneFailureKind::Other),
    ];
    for (stderr, kind) in cases {
        assert_eq!(classify_clone_failure(stderr), kind, "{stderr}");
    }
    assert_eq!(
        CloneFailureKind::AuthenticationFailed.message_key(),
        "errors.clone.authenticationFailed"
    );
    assert_eq!(
        CloneFailureKind::Cancelled.to_error("x").code,
        dc_core::DcErrorCode::Cancelled
    );
}

#[test]
fn redaction_removes_url_credentials_from_every_line() {
    let info = validate_clone_url("https://alice:S3CRET-pw@host/r.git").expect("valid");
    let line = "fatal: unable to access 'https://alice:S3CRET-pw@host/r.git/': nope S3CRET-pw";
    let out = redact_clone_line(line, Some(&info));
    assert!(!out.contains("S3CRET-pw"), "{out}");
    let token = validate_clone_url("https://tok_123456789@host/r.git").expect("valid");
    let out = redact_clone_line("Cloning https://tok_123456789@host/r.git", Some(&token));
    assert!(!out.contains("tok_123456789"), "{out}");
}

fn canon(path: &Path) -> PathBuf {
    dc_core::canonicalize(path).expect("canonicalize")
}

#[test]
fn resolve_clone_destination_rules() {
    let tmp = TempDir::new().expect("tmp");
    let base = canon(tmp.path());
    let home = base.join("home");
    std::fs::create_dir_all(&home).expect("home");

    let resolved = resolve_clone_destination("~/repo", Some(&home)).expect("tilde");
    assert_eq!(resolved.destination, home.join("repo"));
    assert!(!resolved.parent_missing);

    let one_missing =
        resolve_clone_destination(&base.join("new").join("repo").to_string_lossy(), None)
            .expect("one missing level");
    assert!(one_missing.parent_missing);
    assert_eq!(one_missing.parent, base.join("new"));

    assert_eq!(
        resolve_clone_destination(
            &base.join("a").join("b").join("repo").to_string_lossy(),
            None
        ),
        Err(CloneDestinationProblem::ParentMissing)
    );
    let invalid = |raw: &str| match resolve_clone_destination(raw, Some(&home)) {
        Err(CloneDestinationProblem::Invalid(key)) => key,
        other => panic!("{raw}: {other:?}"),
    };
    assert_eq!(
        invalid("relative/repo"),
        "errors.clone.destination.relative"
    );
    assert_eq!(invalid(""), "errors.clone.destination.empty");
    assert_eq!(invalid("-rf"), "errors.clone.destination.option");
    assert_eq!(
        invalid(&base.join("x").join("..").join("repo").to_string_lossy()),
        "errors.clone.destination.traversal"
    );
    assert_eq!(
        invalid(&base.join("con").to_string_lossy()),
        "errors.clone.destination.reserved"
    );
    assert_eq!(
        invalid(&base.join("repo.").to_string_lossy()),
        "errors.clone.destination.trailing"
    );
    std::fs::write(base.join("file.txt"), "x").expect("file");
    assert_eq!(
        invalid(&base.join("file.txt").join("repo").to_string_lossy()),
        "errors.clone.destination.parentIsFile"
    );
}

#[cfg(unix)]
#[test]
fn resolve_clone_destination_canonicalizes_a_symlinked_parent() {
    let tmp = TempDir::new().expect("tmp");
    let base = canon(tmp.path());
    let real = base.join("real");
    std::fs::create_dir_all(&real).expect("real");
    std::os::unix::fs::symlink(&real, base.join("link")).expect("link");
    let resolved =
        resolve_clone_destination(&base.join("link").join("repo").to_string_lossy(), None)
            .expect("resolved");
    assert_eq!(resolved.parent, real);
    assert_eq!(resolved.destination, real.join("repo"));

    // The target itself being a symlink is refused by the inspection.
    std::os::unix::fs::symlink(&real, base.join("dest-link")).expect("dest link");
    let target = resolve_clone_destination(&base.join("dest-link").to_string_lossy(), None)
        .expect("resolved");
    assert_eq!(
        inspect_clone_destination(&target),
        CloneDestinationState::Invalid
    );
}

#[test]
fn inspect_and_validate_target_report_only_inside_released_folders() {
    let tmp = TempDir::new().expect("tmp");
    let base = canon(tmp.path());
    std::fs::create_dir_all(base.join("full")).expect("full");
    std::fs::write(base.join("full").join("a.txt"), "x").expect("a");
    std::fs::create_dir_all(base.join("empty")).expect("empty");
    let base_str = base.to_string_lossy().into_owned();
    let url = "https://github.com/owner/full.git";

    let allowed = |p: &Path| p.starts_with(&base);
    let denied = |_: &Path| false;

    let auto = validate_clone_target(url, None, Some(&base_str), None, allowed);
    assert!(auto.url_valid);
    assert_eq!(auto.suggested_directory_name.as_deref(), Some("full"));
    assert_eq!(
        auto.destination.as_deref().map(PathBuf::from),
        Some(base.join("full"))
    );
    assert_eq!(
        auto.destination_state,
        CloneDestinationState::ExistsNotEmpty
    );
    assert!(auto.parent_authorized);

    let hidden = validate_clone_target(url, None, Some(&base_str), None, denied);
    assert_eq!(hidden.destination_state, CloneDestinationState::Unchecked);
    assert!(!hidden.parent_authorized);
    assert_eq!(
        hidden.parent_to_authorize.as_deref().map(PathBuf::from),
        Some(base.clone())
    );

    let empty = base.join("empty").to_string_lossy().into_owned();
    let manual = validate_clone_target(url, Some(&empty), Some(&base_str), None, allowed);
    assert_eq!(manual.destination_state, CloneDestinationState::ExistsEmpty);
    let free = base.join("free").to_string_lossy().into_owned();
    assert_eq!(
        validate_clone_target(url, Some(&free), None, None, allowed).destination_state,
        CloneDestinationState::Free
    );
    let deep = base
        .join("x")
        .join("y")
        .join("z")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        validate_clone_target(url, Some(&deep), None, None, allowed).destination_state,
        CloneDestinationState::ParentMissing
    );
    assert_eq!(
        validate_clone_target(url, Some(&deep), None, None, denied).destination_state,
        CloneDestinationState::Unchecked
    );
    let bad = validate_clone_target("ext::sh", Some("relative"), None, None, allowed);
    assert!(!bad.url_valid);
    assert_eq!(bad.url_error.as_deref(), Some("errors.clone.url.transport"));
    assert_eq!(bad.destination_state, CloneDestinationState::Invalid);
    assert_eq!(
        bad.destination_error.as_deref(),
        Some("errors.clone.destination.relative")
    );
    // No URL yet in automatic mode: nothing derived, nothing reported.
    let none = validate_clone_target("", None, Some(&base_str), None, allowed);
    assert!(none.destination.is_none());
    assert_eq!(none.destination_state, CloneDestinationState::Unchecked);
}

#[test]
fn default_clone_directory_prefers_settings_then_project_then_home() {
    let cfg = TempDir::new().expect("cfg");
    let home = Path::new(if cfg!(windows) {
        "C:\\Users\\me"
    } else {
        "/home/me"
    });
    let project = if cfg!(windows) {
        PathBuf::from("C:\\work\\proj")
    } else {
        PathBuf::from("/work/proj")
    };
    assert_eq!(
        default_clone_directory(cfg.path(), None, Some(home)),
        Some(home.join(DEFAULT_CLONE_DIRECTORY_NAME))
    );
    assert_eq!(
        default_clone_directory(cfg.path(), Some(&project), Some(home)),
        project.parent().map(Path::to_path_buf)
    );
    assert_eq!(
        default_clone_directory(cfg.path(), Some(Path::new("remote://host/x")), Some(home)),
        Some(home.join(DEFAULT_CLONE_DIRECTORY_NAME))
    );
    std::fs::write(
        cfg.path().join("ide_settings.json"),
        r#"{"versionControl":{"defaultCloneDirectory":"~/src"}}"#,
    )
    .expect("settings");
    assert_eq!(
        default_clone_directory(cfg.path(), Some(&project), Some(home)),
        Some(home.join("src"))
    );
    std::fs::write(
        cfg.path().join("ide_settings.json"),
        r#"{"versionControl":{"defaultCloneDirectory":"  "}}"#,
    )
    .expect("settings");
    assert_eq!(configured_clone_directory(cfg.path()), None);
}

#[test]
fn resolve_clone_parent_for_grant_accepts_existing_or_one_missing_level() {
    let tmp = TempDir::new().expect("tmp");
    let base = canon(tmp.path());
    assert_eq!(
        resolve_clone_parent_for_grant(&base.to_string_lossy(), None).expect("existing"),
        base
    );
    assert_eq!(
        resolve_clone_parent_for_grant(&base.join("DevCommanderProjects").to_string_lossy(), None)
            .expect("missing leaf"),
        base.join("DevCommanderProjects")
    );
    assert!(
        resolve_clone_parent_for_grant(&base.join("a").join("b").to_string_lossy(), None).is_err()
    );
    assert!(resolve_clone_parent_for_grant("relative", None).is_err());
}

#[test]
fn query_strings_never_reach_the_history_progress_or_errors() {
    let info =
        validate_clone_url("https://gitlab.example.com/g/r.git?private_token=glpat-SECRET123#frag")
            .expect("valid");
    assert_eq!(info.display_url, "https://gitlab.example.com/g/r.git");
    let line = "fatal: unable to access 'https://gitlab.example.com/g/r.git?private_token=glpat-SECRET123#frag/'";
    let out = redact_clone_line(line, Some(&info));
    assert!(!out.contains("SECRET123"), "{out}");
    let creds = validate_clone_url("https://u:pw@h/r.git?access_token=abc").expect("valid");
    assert_eq!(creds.display_url, "https://h/r.git");
}

#[test]
fn hidden_destination_names_are_refused_and_never_derived() {
    assert_eq!(
        directory_name_problem(".config"),
        Some("errors.clone.destination.hidden")
    );
    assert_eq!(
        derive_repo_directory_name("https://github.com/o/.github.git").as_deref(),
        Some("github")
    );
    assert_eq!(
        derive_repo_directory_name("https://github.com/o/...git"),
        None
    );
}

#[test]
fn validation_of_unreleased_folders_is_uniform_and_unresolved() {
    let tmp = TempDir::new().expect("tmp");
    let base = canon(tmp.path());
    std::fs::create_dir_all(base.join("real")).expect("real");
    std::fs::write(base.join("a-file"), "x").expect("file");
    let denied = |_: &Path| false;
    let url = "https://h/o/r.git";
    let probe = |dest: PathBuf| {
        validate_clone_target(url, Some(&dest.to_string_lossy()), None, None, denied)
    };
    let answers = [
        probe(base.join("real").join("x")),
        probe(base.join("missing").join("x")),
        probe(base.join("missing").join("deeper").join("x")),
        probe(base.join("a-file").join("x")),
    ];
    for (answer, dest) in answers.iter().zip([
        base.join("real").join("x"),
        base.join("missing").join("x"),
        base.join("missing").join("deeper").join("x"),
        base.join("a-file").join("x"),
    ]) {
        assert_eq!(
            answer.destination_state,
            CloneDestinationState::Unchecked,
            "{dest:?}"
        );
        assert!(answer.destination_error.is_none());
        assert!(!answer.parent_authorized);
        assert_eq!(
            answer.parent_to_authorize.as_deref().map(PathBuf::from),
            dest.parent().map(Path::to_path_buf),
            "the parent as typed, never resolved"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("real"), base.join("innocent-link")).expect("link");
        let linked = probe(base.join("innocent-link").join("x"));
        assert_eq!(
            linked.parent_to_authorize.as_deref().map(PathBuf::from),
            Some(base.join("innocent-link"))
        );
    }
}

#[test]
fn the_clone_guard_discloses_nothing_about_unreleased_folders() {
    let tmp = TempDir::new().expect("tmp");
    let base = canon(tmp.path());
    std::fs::create_dir_all(base.join("secret-real")).expect("real");
    std::fs::write(base.join("a-file"), "x").expect("file");
    let denied = |_: &Path| false;
    let targets = vec![
        base.join("secret-real").join("x"),
        base.join("missing").join("x"),
        base.join("missing").join("deeper").join("x"),
        base.join("a-file").join("x"),
    ];
    // Unix also checks a symlink (no `mut` on Windows, where this block does not exist).
    #[cfg(unix)]
    let targets = {
        std::os::unix::fs::symlink(base.join("secret-real"), base.join("innocent-link"))
            .expect("link");
        let mut targets = targets;
        targets.push(base.join("innocent-link").join("x"));
        targets
    };
    for target in targets {
        let err = authorize_clone_target(&target.to_string_lossy(), None, denied)
            .expect_err("not released");
        assert_eq!(
            err.code,
            dc_core::DcErrorCode::PermissionDenied,
            "{target:?}"
        );
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.clone.destinationNotAuthorized")
        );
        assert_eq!(
            err.params.get("path").map(PathBuf::from),
            target.parent().map(Path::to_path_buf),
            "the parent as typed, never resolved"
        );
    }
    // Inside a released folder the real reason is reported.
    let allowed = |p: &Path| p.starts_with(&base);
    let err = authorize_clone_target(
        &base.join("a-file").join("x").to_string_lossy(),
        None,
        allowed,
    )
    .expect_err("file as parent");
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.clone.destination.parentIsFile")
    );
    assert!(authorize_clone_target(&base.join("ok").to_string_lossy(), None, allowed).is_ok());
    // Lexical problems need no filesystem and are always reported.
    let err = authorize_clone_target("relative/x", None, denied).expect_err("relative");
    assert_eq!(
        err.message_key.as_deref(),
        Some("errors.clone.destination.relative")
    );
    // Releasing a folder: missing levels or a file give one uniform answer.
    for raw in [base.join("a").join("b"), base.join("a-file").join("x")] {
        let err = resolve_clone_parent_for_grant(&raw.to_string_lossy(), None).expect_err("no");
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.clone.grant.unavailable")
        );
    }
}

#[test]
fn release_warnings_cover_home_its_ancestors_and_hidden_folders() {
    // No hidden segment in the temp path itself (`TempDir` defaults to `.tmpXXXX`).
    let tmp = tempfile::Builder::new()
        .prefix("cg")
        .tempdir()
        .expect("tmp");
    let base = canon(tmp.path());
    let home = base.join("users").join("me");
    std::fs::create_dir_all(home.join("projects")).expect("home");
    std::fs::create_dir_all(home.join(".config")).expect("config");
    assert!(clone_grant_warning(&home, Some(&home)).is_some());
    let above = clone_grant_warning(&base.join("users"), Some(&home)).expect("ancestor");
    assert!(above.contains("contains your home folder"));
    assert!(clone_grant_warning(&home.join(".config"), Some(&home)).is_some());
    assert!(clone_grant_warning(&home.join("projects"), Some(&home)).is_none());
}
