//! Cross-platform unit tests and real OS integration tests (macOS Seatbelt, Linux Bubblewrap /
//! Landlock, Windows AppContainer) for `crates/dc-ai/src/sandbox`.

use super::*;

#[test]
fn sbpl_escaping_rejects_control_characters_and_escapes_quotes() {
    assert!(escape_sbpl_string("").is_err());
    assert!(escape_sbpl_string("/tmp/bad\n(allow default)").is_err());
    assert!(escape_sbpl_string("/tmp/bad\rpath").is_err());
    assert!(escape_sbpl_string("/tmp/bad\0path").is_err());

    let escaped = escape_sbpl_string(r#"/tmp/dir "quoted"\sub"#).expect("valid escape");
    assert_eq!(escaped, r#"/tmp/dir \"quoted\"\\sub"#);
}

#[test]
fn sbpl_profile_denies_network_by_default_and_confines_writes() {
    let profile = build_macos_seatbelt_profile(Path::new("/tmp/workspace"), false).expect("sbpl");
    assert!(profile.contains("(deny default)"));
    assert!(profile.contains("(subpath \"/tmp/workspace\")"));
    assert!(profile.contains("(deny network*)"));
    assert!(!profile.contains("(allow network*)"));
    assert!(!profile.contains("(allow mach-lookup)\n"));
    assert!(profile.contains("com.apple.system.logger"));
}

#[test]
fn appcontainer_profile_name_is_bounded_sanitized_and_unique() {
    let ws_a = Path::new(r"C:\Users\dev\workspace-alpha");
    let ws_b = Path::new(r"C:\Users\dev\workspace-beta");

    let name_1 =
        format_appcontainer_profile_name("DevCommander.Sb", 4242, 1, Some(ws_a)).expect("name_1");
    let name_2 =
        format_appcontainer_profile_name("DevCommander.Sb", 4242, 2, Some(ws_a)).expect("name_2");
    let name_b =
        format_appcontainer_profile_name("DevCommander.Sb", 4242, 1, Some(ws_b)).expect("name_b");
    let probe = format_appcontainer_profile_name("DevCommander.Probe", u32::MAX, u64::MAX, None)
        .expect("max probe");
    let max_run =
        format_appcontainer_profile_name("DevCommander.Sb", u32::MAX, u64::MAX, Some(ws_a))
            .expect("max run");

    for candidate in [&name_1, &name_2, &name_b, &probe, &max_run] {
        assert!(
            candidate.len() <= APPCONTAINER_MAX_NAME_LEN,
            "profile name '{}' exceeded 64 chars ({})",
            candidate,
            candidate.len()
        );
        assert!(
            candidate
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')),
            "profile name '{}' has invalid chars",
            candidate
        );
        assert!(
            candidate.starts_with(|c: char| c.is_ascii_alphabetic()),
            "profile name '{}' must start with ASCII letter",
            candidate
        );
    }

    assert_ne!(name_1, name_2, "sequence number must make names unique");
    assert_ne!(name_1, name_b, "workspace hash must distinguish roots");

    // Case-insensitive Windows path hashing yields the same hash suffix.
    let upper_a = Path::new(r"C:\USERS\DEV\WORKSPACE-ALPHA");
    let name_upper =
        format_appcontainer_profile_name("DevCommander.Sb", 4242, 1, Some(upper_a)).expect("upper");
    assert_eq!(name_1, name_upper);

    // Reject invalid prefixes and overlong prefixes.
    assert!(format_appcontainer_profile_name("", 1, 1, None).is_err());
    assert!(format_appcontainer_profile_name("123bad", 1, 1, None).is_err());
    assert!(format_appcontainer_profile_name("bad/slash", 1, 1, None).is_err());
    assert!(format_appcontainer_profile_name("bad space", 1, 1, None).is_err());
    let huge_prefix = "A".repeat(60);
    assert!(format_appcontainer_profile_name(&huge_prefix, 1, 1, Some(ws_a)).is_err());
}

#[test]
fn windows_capability_plan_denies_network_by_default_and_enables_explicitly() {
    assert!(plan_windows_capabilities(false).is_empty());
    assert_eq!(
        plan_windows_capabilities(true),
        vec![
            WindowsCapabilityKind::InternetClient,
            WindowsCapabilityKind::PrivateNetworkClientServer,
        ]
    );
}

#[test]
fn windows_acl_target_validation_rejects_roots_and_control_chars() {
    assert!(validate_windows_acl_target("").is_err());
    assert!(validate_windows_acl_target("C:\\ws\0bad").is_err());
    assert!(validate_windows_acl_target("C:\\ws\nbad").is_err());
    assert!(validate_windows_acl_target(r"C:\").is_err());
    assert!(validate_windows_acl_target("C:").is_err());
    assert!(validate_windows_acl_target(r"C:\.").is_err());
    assert!(validate_windows_acl_target(r"\\?\C:\").is_err());
    assert!(validate_windows_acl_target(r"\\server\share").is_err());
    assert!(validate_windows_acl_target(r"\\server\share\").is_err());
    assert!(validate_windows_acl_target(r"\\?\UNC\server\share\").is_err());

    assert!(validate_windows_acl_target(r"C:\Users\dev\repo").is_ok());
    assert!(validate_windows_acl_target(r"\\?\C:\Users\dev\repo").is_ok());
    assert!(validate_windows_acl_target(r"\\server\share\workspace").is_ok());
}

#[test]
fn windows_environment_block_redirects_temp_case_insensitively_and_sorts() {
    let temp = r"C:\Users\host\AppData\Local\Packages\DevCommander.Sb.1\AC\Temp";
    let entries = build_windows_environment_entries(
        vec![
            ("zeta".to_string(), "1".to_string()),
            (
                "Temp".to_string(),
                r"C:\Users\host\AppData\Local\Temp".to_string(),
            ),
            (
                "tmp".to_string(),
                r"C:\Users\host\AppData\Local\Temp".to_string(),
            ),
            ("UserProfile".to_string(), r"C:\Users\host".to_string()),
            (
                "LOCALAPPDATA".to_string(),
                r"C:\Users\host\AppData\Local".to_string(),
            ),
            ("node_preserve_symlinks".to_string(), "0".to_string()),
            ("PATH".to_string(), r"C:\Windows\System32".to_string()),
            ("=C:".to_string(), r"C:\".to_string()),
            ("bad\0key".to_string(), "x".to_string()),
        ],
        temp,
    )
    .expect("env entries");

    assert_eq!(
        entries,
        vec![
            ("APPDATA".to_string(), format!(r"{temp}\appdata-roaming")),
            ("HOME".to_string(), format!(r"{temp}\home")),
            (
                "LOCALAPPDATA".to_string(),
                r"C:\Users\host\AppData\Local".to_string(),
            ),
            ("NODE_PRESERVE_SYMLINKS".to_string(), "1".to_string()),
            ("NODE_PRESERVE_SYMLINKS_MAIN".to_string(), "1".to_string()),
            ("npm_config_cache".to_string(), format!(r"{temp}\npm-cache")),
            (
                "npm_config_update_notifier".to_string(),
                "false".to_string(),
            ),
            ("PATH".to_string(), r"C:\Windows\System32".to_string()),
            ("TEMP".to_string(), temp.to_string()),
            ("TMP".to_string(), temp.to_string()),
            ("USERPROFILE".to_string(), format!(r"{temp}\home")),
            ("zeta".to_string(), "1".to_string()),
        ]
    );

    let encoded = encode_windows_env_block(&entries);
    assert!(
        encoded.ends_with(&[0, 0]),
        "env block must end with double NUL"
    );
    assert_eq!(encode_windows_env_block(&[]), vec![0, 0]);
    assert!(build_windows_environment_entries(Vec::new(), "").is_err());
}

#[test]
fn windows_cmd_quoting_and_toolchain_readonly_guards_work_cross_platform() {
    assert_eq!(
        build_windows_command_line_str(
            "cmd.exe",
            &["/C".to_string(), r#"node -e "process.exit(0)""#.to_string(),],
        ),
        r##"cmd.exe /S /C "node -e "process.exit(0)"""##
    );
    assert_eq!(
        extract_windows_command_executables(
            "cmd.exe",
            &["/C".to_string(), "npm run lint".to_string()],
        ),
        vec!["npm".to_string(), "node".to_string()]
    );
    assert!(
        extract_windows_command_executables("cmd.exe", &["/C".to_string(), "echo ok".to_string()],)
            .is_empty()
    );
    assert!(is_safe_windows_readonly_toolchain_dir(
        r"C:\hostedtoolcache\windows\node\24.15.0\x64",
        Some(r"C:\Users\runneradmin"),
        Some(r"C:\Users\runneradmin\AppData\Local\Temp"),
    ));
    assert!(!is_safe_windows_readonly_toolchain_dir(
        r"C:\Windows\System32",
        Some(r"C:\Users\runneradmin"),
        Some(r"C:\Users\runneradmin\AppData\Local\Temp"),
    ));
    assert!(!is_safe_windows_readonly_toolchain_dir(
        r"C:\Users\runneradmin",
        Some(r"C:\Users\runneradmin"),
        Some(r"C:\Users\runneradmin\AppData\Local\Temp"),
    ));
    assert!(!is_safe_windows_readonly_toolchain_dir(
        r"C:\Users\runneradmin\AppData\Local\Temp\sibling-123",
        Some(r"C:\Users\runneradmin"),
        Some(r"C:\Users\runneradmin\AppData\Local\Temp"),
    ));
}

#[test]
fn windows_sandbox_status_distinguishes_appcontainer_from_fail_closed_downgrade() {
    let ac = windows_appcontainer_status();
    assert!(ac.available);
    assert_eq!(ac.backend, SandboxBackendKind::WindowsAppContainer);
    assert!(ac.isolates_filesystem);
    assert!(ac.isolates_network);

    let fallback =
        windows_restricted_job_status("CreateAppContainerProfile returned E_ACCESSDENIED");
    assert!(!fallback.available);
    assert_eq!(fallback.backend, SandboxBackendKind::WindowsRestrictedJob);
    assert!(!fallback.isolates_filesystem);
    assert!(!fallback.isolates_network);
    assert!(fallback.detail.contains("E_ACCESSDENIED"));
    assert!(fallback.detail.contains("downgraded to ask"));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn macos_seatbelt_allows_workspace_write_and_blocks_outside_write_and_network() {
    let status = detect_sandbox_status();
    assert!(status.available, "macOS sandbox-exec must be available");
    assert_eq!(status.backend, SandboxBackendKind::MacOsSeatbelt);
    assert!(status.isolates_filesystem);
    assert!(status.isolates_network);

    let ws = tempfile::TempDir::new().expect("workspace tempdir");
    let outside = tempfile::TempDir::new().expect("outside tempdir");
    let inside_file = ws.path().join("inside.txt");
    let outside_file = outside.path().join("escape.txt");

    let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(10));

    // 1. Writing inside the canonical workspace root MUST succeed.
    let inside_res = execute_in_sandbox(
        &policy,
        "/bin/sh",
        &[
            "-c".to_string(),
            format!("echo ok > '{}'", inside_file.display()),
        ],
    )
    .await
    .expect("inside write invocation");
    assert_eq!(
        inside_res.exit_code, 0,
        "inside write failed: stderr={}",
        inside_res.stderr
    );
    assert!(inside_res.sandboxed);
    assert_eq!(
        std::fs::read_to_string(&inside_file)
            .expect("read inside")
            .trim(),
        "ok"
    );

    // 2. Writing outside the workspace root MUST be blocked by macOS Seatbelt.
    let outside_res = execute_in_sandbox(
        &policy,
        "/bin/sh",
        &[
            "-c".to_string(),
            format!("echo pwned > '{}'", outside_file.display()),
        ],
    )
    .await
    .expect("outside write invocation");
    assert_ne!(
        outside_res.exit_code, 0,
        "write outside workspace must fail under Seatbelt"
    );
    assert!(
        !outside_file.exists(),
        "outside file must not be created under Seatbelt"
    );

    // 3. Outbound TCP network connection MUST be blocked when allow_network == false.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local test listener");
    let port = listener.local_addr().expect("listener addr").port();
    let net_res = execute_in_sandbox(
        &policy,
        "/usr/bin/python3",
        &[
            "-c".to_string(),
            format!("import socket; s = socket.create_connection(('127.0.0.1', {port}), 2)"),
        ],
    )
    .await
    .expect("network test invocation");
    assert_ne!(
        net_res.exit_code, 0,
        "network connect must be blocked by Seatbelt (stdout={}, stderr={})",
        net_res.stdout, net_res.stderr
    );
    drop(listener);

    // 4. Tightened mach-lookup still runs core dev tools cleanly while blocking clipboard/Keychain IPC.
    let git_res = execute_in_sandbox(&policy, "/usr/bin/git", &["--version".to_string()])
        .await
        .expect("git version inside seatbelt");
    assert_eq!(
        git_res.exit_code, 0,
        "git --version stderr={}",
        git_res.stderr
    );

    let pb_res = execute_in_sandbox(&policy, "/usr/bin/pbcopy", &[])
        .await
        .expect("pbcopy probe inside seatbelt");
    assert_ne!(
        pb_res.exit_code, 0,
        "pbcopy mach-lookup must be blocked by narrowed Seatbelt profile"
    );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn linux_sandbox_enforces_workspace_confinement_or_downgrades_to_ask() {
    let status = detect_sandbox_status();
    let ws = tempfile::TempDir::new().expect("workspace tempdir");
    let outside = tempfile::TempDir::new().expect("outside tempdir");
    let inside_file = ws.path().join("inside.txt");
    let outside_file = outside.path().join("escape.txt");
    let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(10));

    if !status.available {
        // Honest reporting: without bwrap or Landlock ABI v4+, auto policy MUST downgrade to ask.
        assert!(!status.isolates_network || !status.isolates_filesystem);
        return;
    }

    let inside_res = execute_in_sandbox(
        &policy,
        "/bin/sh",
        &[
            "-c".to_string(),
            format!("echo ok > '{}'", inside_file.display()),
        ],
    )
    .await
    .expect("inside write under linux sandbox");
    assert_eq!(inside_res.exit_code, 0, "stderr={}", inside_res.stderr);
    assert!(inside_res.sandboxed);
    assert_eq!(
        std::fs::read_to_string(&inside_file)
            .expect("read inside")
            .trim(),
        "ok"
    );

    let outside_res = execute_in_sandbox(
        &policy,
        "/bin/sh",
        &[
            "-c".to_string(),
            format!("echo pwn > '{}'", outside_file.display()),
        ],
    )
    .await
    .expect("outside write under linux sandbox");
    assert_ne!(outside_res.exit_code, 0);
    assert!(!outside_file.exists());
}

#[cfg(target_os = "windows")]
#[tokio::test]
async fn windows_appcontainer_detects_available_and_enforces_fs_and_network_isolation() {
    let status = detect_sandbox_status();
    assert!(
        status.available,
        "Windows AppContainer must be available on Windows 10/11/Server hosts (detail={})",
        status.detail
    );
    assert_eq!(status.backend, SandboxBackendKind::WindowsAppContainer);
    assert!(status.isolates_filesystem);
    assert!(status.isolates_network);

    let ws = tempfile::TempDir::new().expect("workspace tempdir");
    let outside = tempfile::TempDir::new().expect("outside tempdir");
    let inside_file = ws.path().join("inside.txt");
    let outside_file = outside.path().join("escape.txt");
    let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(15));

    // 1. Writing inside `writable_root` MUST succeed under AppContainer.
    let inside_res = execute_in_sandbox(
        &policy,
        r"C:\Windows\System32\cmd.exe",
        &[
            "/C".to_string(),
            "echo".to_string(),
            "ok".to_string(),
            ">".to_string(),
            inside_file.display().to_string(),
        ],
    )
    .await
    .expect("windows appcontainer inside write");
    assert_eq!(
        inside_res.exit_code, 0,
        "inside write failed: stdout={}, stderr={}",
        inside_res.stdout, inside_res.stderr
    );
    assert!(inside_res.sandboxed);
    assert_eq!(inside_res.backend, SandboxBackendKind::WindowsAppContainer);
    assert_eq!(
        std::fs::read_to_string(&inside_file)
            .expect("read inside file")
            .trim(),
        "ok"
    );

    // 2. Writing to a sibling directory outside `writable_root` MUST be blocked by AppContainer.
    let outside_res = execute_in_sandbox(
        &policy,
        r"C:\Windows\System32\cmd.exe",
        &[
            "/C".to_string(),
            "echo".to_string(),
            "pwned".to_string(),
            ">".to_string(),
            outside_file.display().to_string(),
        ],
    )
    .await
    .expect("windows appcontainer outside write attempt");
    assert_ne!(
        outside_res.exit_code, 0,
        "outside write must fail under Windows AppContainer (stdout={}, stderr={})",
        outside_res.stdout, outside_res.stderr
    );
    assert!(
        !outside_file.exists(),
        "outside file must not be created under Windows AppContainer"
    );

    // 3. Outbound TCP connect (including loopback) MUST be blocked when allow_network == false.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local tcp listener");
    let port = listener.local_addr().expect("listener addr").port();
    let accepted = Arc::new(AtomicBool::new(false));
    let accepted_bg = Arc::clone(&accepted);
    listener
        .set_nonblocking(true)
        .expect("set listener nonblocking");
    let stop_accept = Arc::new(AtomicBool::new(false));
    let stop_accept_bg = Arc::clone(&stop_accept);
    let accept_thread = std::thread::spawn(move || {
        while !stop_accept_bg.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    accepted_bg.store(true, Ordering::SeqCst);
                    let _ = std::io::Write::write_all(
                        &mut stream,
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK",
                    );
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let curl_bin = r"C:\Windows\System32\curl.exe";
    assert!(
        Path::new(curl_bin).is_file(),
        "Expected Windows built-in curl.exe at {curl_bin}"
    );
    // Sanity check: curl.exe executes cleanly inside AppContainer when not using sockets.
    let curl_ver = execute_in_sandbox(&policy, curl_bin, &["--version".to_string()])
        .await
        .expect("curl --version inside appcontainer");
    assert_eq!(
        curl_ver.exit_code, 0,
        "curl --version must run cleanly inside AppContainer: stderr={}",
        curl_ver.stderr
    );

    let net_res = execute_in_sandbox(
        &policy,
        curl_bin,
        &[
            "--silent".to_string(),
            "--show-error".to_string(),
            "--noproxy".to_string(),
            "*".to_string(),
            "--connect-timeout".to_string(),
            "2".to_string(),
            "--max-time".to_string(),
            "3".to_string(),
            format!("http://127.0.0.1:{port}/"),
        ],
    )
    .await
    .expect("windows appcontainer network connect probe");
    stop_accept.store(true, Ordering::Relaxed);
    let _ = accept_thread.join();

    assert_ne!(
        net_res.exit_code, 0,
        "TCP connect must fail inside AppContainer with allow_network=false (stdout={}, stderr={})",
        net_res.stdout, net_res.stderr
    );
    assert!(
        !accepted.load(Ordering::SeqCst),
        "Local TCP listener must NOT receive any connection from network-isolated AppContainer"
    );

    // 4. Isolated TEMP/TMP must point outside the host %TEMP% and remain writable inside AppContainer.
    let temp_probe = execute_in_sandbox(
        &policy,
        r"C:\Windows\System32\cmd.exe",
        &[
            "/C".to_string(),
            "echo".to_string(),
            "%TEMP%".to_string(),
            "&&".to_string(),
            "echo".to_string(),
            "tmp-ok".to_string(),
            ">".to_string(),
            r"%TEMP%\dc_ac_probe.txt".to_string(),
        ],
    )
    .await
    .expect("windows appcontainer temp probe");
    assert_eq!(
        temp_probe.exit_code, 0,
        "isolated TEMP write failed: stdout={}, stderr={}",
        temp_probe.stdout, temp_probe.stderr
    );
    let reported_temp = temp_probe.stdout.trim();
    assert!(
        !reported_temp.is_empty(),
        "TEMP must be set in AppContainer"
    );
    if let Ok(host_temp) = std::env::var("TEMP") {
        assert!(
            !reported_temp.eq_ignore_ascii_case(host_temp.trim()),
            "AppContainer TEMP ({reported_temp}) must not equal host TEMP ({host_temp})"
        );
    }

    // 5. allow_network = true populates SECURITY_CAPABILITIES (non-empty capability SID array) cleanly.
    let mut net_policy = SandboxPolicy::new(ws.path(), Duration::from_secs(15));
    net_policy.allow_network = true;
    let net_enabled_res = execute_in_sandbox(
        &net_policy,
        r"C:\Windows\System32\cmd.exe",
        &[
            "/C".to_string(),
            "echo".to_string(),
            "net-cap-ok".to_string(),
        ],
    )
    .await
    .expect("windows appcontainer with network capability");
    assert_eq!(
        net_enabled_res.exit_code, 0,
        "allow_network=true launch failed: stdout={}, stderr={}",
        net_enabled_res.stdout, net_enabled_res.stderr
    );
    assert!(net_enabled_res.stdout.contains("net-cap-ok"));

    // 6. Real Node/npm shell invocation (`cmd.exe /S /C`) succeeds inside AppContainer using
    // isolated profile env vars + temporary read-only toolchain RX access.
    if std::process::Command::new("cmd.exe")
        .args(["/C", "where", "npm"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        let node_res = execute_in_sandbox(
            &policy,
            "cmd.exe",
            &[
                "/C".to_string(),
                r#"node -e "console.log('ac-node-ok')""#.to_string(),
            ],
        )
        .await
        .expect("node inside appcontainer");
        assert_eq!(
            node_res.exit_code, 0,
            "node inside AppContainer failed: stdout={}, stderr={}",
            node_res.stdout, node_res.stderr
        );
        assert!(node_res.stdout.contains("ac-node-ok"));

        let npm_res = execute_in_sandbox(
            &policy,
            "cmd.exe",
            &["/C".to_string(), "npm --version".to_string()],
        )
        .await
        .expect("npm --version inside appcontainer");
        assert_eq!(
            npm_res.exit_code, 0,
            "npm --version inside AppContainer failed: stdout={}, stderr={}",
            npm_res.stdout, npm_res.stderr
        );

        std::fs::write(
            ws.path().join("package.json"),
            r#"{"name":"ac-npm-probe","version":"1.0.0","scripts":{"lint":"node -e \"console.log('ac-lint-ok')\""}}"#,
        )
        .expect("write probe package.json");
        let npm_lint = execute_in_sandbox(
            &policy,
            "cmd.exe",
            &["/C".to_string(), "npm run lint".to_string()],
        )
        .await
        .expect("npm run lint inside appcontainer");
        assert_eq!(
            npm_lint.exit_code, 0,
            "npm run lint inside AppContainer failed: stdout={}, stderr={}",
            npm_lint.stdout, npm_lint.stderr
        );
        assert!(
            npm_lint.stdout.contains("ac-lint-ok"),
            "expected ac-lint-ok in stdout={}, stderr={}",
            npm_lint.stdout,
            npm_lint.stderr
        );
    }

    // 7. Verify ephemeral AppContainer SID ACE was revoked from workspace DACL on drop.
    let icacls_out = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
        .arg(ws.path())
        .output()
        .expect("run icacls on workspace");
    assert!(icacls_out.status.success(), "icacls failed");
    let acl_text = String::from_utf8_lossy(&icacls_out.stdout);
    assert!(
        !acl_text.contains("S-1-15-2-"),
        "ephemeral AppContainer SID must be revoked after sandbox drop, got:\n{acl_text}"
    );
}

#[cfg(target_os = "windows")]
#[tokio::test]
async fn windows_appcontainer_background_job_streams_and_cleans_up_on_kill_and_exit() {
    let ws = tempfile::TempDir::new().expect("workspace tempdir");
    let policy = SandboxPolicy::new(ws.path(), Duration::from_secs(15));
    let manager = BackgroundJobManager::new();

    // 1. Short-lived background job completes cleanly under WindowsAppContainer.
    let started = manager
        .spawn(
            &policy,
            r"C:\Windows\System32\cmd.exe",
            &["/C".to_string(), "echo".to_string(), "bg-ok".to_string()],
        )
        .await
        .expect("spawn short bg job");
    assert!(started.sandboxed);
    assert_eq!(started.backend, SandboxBackendKind::WindowsAppContainer);

    let finished = manager
        .get_output(&started.job_id, 5_000)
        .await
        .expect("wait for bg job");
    assert!(!finished.running);
    assert_eq!(finished.exit_code, Some(0));
    assert!(
        finished.stdout.contains("bg-ok"),
        "stdout={}",
        finished.stdout
    );

    // 2. Long-running background job is cleanly terminated via Job Object on `kill()`.
    let sleeper = manager
        .spawn(
            &policy,
            r"C:\Windows\System32\cmd.exe",
            &[
                "/C".to_string(),
                "for".to_string(),
                "/L".to_string(),
                "%i".to_string(),
                "in".to_string(),
                "(1,1,50000000)".to_string(),
                "do".to_string(),
                "@rem".to_string(),
            ],
        )
        .await
        .expect("spawn long bg job");
    assert!(sleeper.sandboxed);
    assert_eq!(sleeper.backend, SandboxBackendKind::WindowsAppContainer);

    let killed = manager.kill(&sleeper.job_id).await.expect("kill bg job");
    assert!(!killed.running);
    assert!(killed.killed);
}
