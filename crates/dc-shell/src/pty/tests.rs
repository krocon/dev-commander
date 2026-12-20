use super::io::drain_valid_utf8;
use super::*;
#[cfg(unix)]
use std::sync::mpsc;
#[cfg(unix)]
use std::time::{Duration, Instant};
#[cfg(unix)]
use tempfile::TempDir;

#[test]
fn handles_split_multibyte_utf8_without_corruption() {
    let mut buf = Vec::new();
    // Euro sign '€' is 3 bytes: [0xE2, 0x82, 0xAC]
    buf.extend_from_slice(&[b'o', b'k', 0xE2, 0x82]);
    let part1 = drain_valid_utf8(&mut buf);
    assert_eq!(part1, "ok");
    assert_eq!(buf, vec![0xE2, 0x82]);

    buf.extend_from_slice(&[0xAC, b'!']);
    let part2 = drain_valid_utf8(&mut buf);
    assert_eq!(part2, "€!");
    assert!(buf.is_empty());
}

#[test]
fn rejects_nonexistent_cwd_and_zero_resize() {
    let manager = PtyManager::new();
    let req = SpawnShellRequest {
        cwd: Some("/nonexistent-dev-commander-dir-99999".to_string()),
        ..SpawnShellRequest::default()
    };
    let err = manager
        .spawn_session(req, |_| {})
        .expect_err("nonexistent cwd should fail");
    assert_eq!(err.code, DcErrorCode::NotFound);

    let resize_err = manager
        .resize("pty-missing", 0, 24)
        .expect_err("zero cols should fail");
    assert_eq!(resize_err.code, DcErrorCode::InvalidInput);
}

#[cfg(unix)]
#[test]
fn real_pty_echo_pwd_resize_exit_and_zero_zombies() {
    let temp = TempDir::new().expect("temp dir");
    let canonical_temp = dc_core::canonicalize(temp.path()).expect("canonicalize temp");
    let manager = PtyManager::new();
    let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

    let req = SpawnShellRequest {
        profile_id: Some("sh".to_string()),
        command: Some("/bin/sh".to_string()),
        args: Vec::new(),
        cwd: Some(canonical_temp.to_string_lossy().into_owned()),
        cols: 100,
        rows: 30,
        env: BTreeMap::new(),
        env_remove: None,
    };

    let info = manager
        .spawn_session(req, move |chunk| {
            let _ = tx.send(chunk);
        })
        .expect("spawn /bin/sh in PTY");

    assert_eq!(info.command, "/bin/sh");
    assert_eq!(manager.session_count(), 1);

    manager
        .resize(&info.session_id, 132, 40)
        .expect("resize PTY");
    manager
        .write_input(
            &info.session_id,
            b"echo DC_PTY_MARKER_OK && pwd && exit 0\n",
        )
        .expect("write commands");

    let mut combined_output = String::new();
    let mut saw_exit = false;
    let mut exit_code = None;
    let deadline = Instant::now() + Duration::from_secs(10);

    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(chunk) => {
                for span in &chunk.spans {
                    combined_output.push_str(&span.text);
                }
                if chunk.exited {
                    saw_exit = true;
                    exit_code = chunk.exit_code;
                    break;
                }
            }
            Err(_) => break,
        }
    }

    assert!(saw_exit, "PTY session should emit exit chunk");
    assert_eq!(exit_code, Some(0));
    assert!(
        combined_output.contains("DC_PTY_MARKER_OK"),
        "expected marker in output, got: {combined_output}"
    );
    let dir_name = canonical_temp
        .file_name()
        .and_then(|s| s.to_str())
        .expect("temp dir name");
    assert!(
        combined_output.contains(dir_name),
        "expected pwd '{dir_name}' in output, got: {combined_output}"
    );

    let closed_code = manager
        .close_session(&info.session_id)
        .expect("close session");
    assert_eq!(closed_code, Some(0));
    assert_eq!(manager.session_count(), 0);

    if let Some(pid) = info.pid {
        assert_unix_process_reaped(pid);
    }
}

#[cfg(unix)]
#[test]
fn closing_running_pty_and_drop_reaps_child_with_zero_zombies() {
    let mut pids = Vec::new();
    {
        let manager = PtyManager::new();

        // Session 1: explicitly closed via close_session()
        let info1 = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("/bin/sh".to_string()),
                    args: vec!["-c".to_string(), "sleep 30".to_string()],
                    ..SpawnShellRequest::default()
                },
                |_| {},
            )
            .expect("spawn session 1");
        if let Some(pid) = info1.pid {
            pids.push(pid);
        }

        // Session 2: cleaned up automatically by Drop for PtyManager
        let info2 = manager
            .spawn_session(
                SpawnShellRequest {
                    command: Some("/bin/sh".to_string()),
                    args: vec!["-c".to_string(), "sleep 30".to_string()],
                    ..SpawnShellRequest::default()
                },
                |_| {},
            )
            .expect("spawn session 2");
        if let Some(pid) = info2.pid {
            pids.push(pid);
        }

        assert_eq!(manager.session_count(), 2);
        manager
            .close_session(&info1.session_id)
            .expect("close session 1");
        assert_eq!(manager.session_count(), 1);
        // manager drops here and must cleanly reap session 2
    }

    for pid in pids {
        assert_unix_process_reaped(pid);
    }
}

#[cfg(unix)]
#[test]
fn real_pty_streams_ansi_colors_osc7_cwd_and_signals() {
    let manager = PtyManager::new();
    let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

    let info = manager
        .spawn_session(
            SpawnShellRequest {
                command: Some("/bin/sh".to_string()),
                args: vec![
                    "-c".to_string(),
                    "printf '\\033]7;file://localhost/tmp/dc-test\\007\\033[32mOK\\033[0m crates/dc-shell/src/lib.rs:12:4\\n'; sleep 10"
                        .to_string(),
                ],
                ..SpawnShellRequest::default()
            },
            move |chunk| {
                let _ = tx.send(chunk);
            },
        )
        .expect("spawn ansi test shell");

    let mut saw_cwd = None;
    let mut saw_green_span = false;
    let mut saw_file_link = false;
    let deadline = Instant::now() + Duration::from_secs(5);

    while Instant::now() < deadline && !(saw_cwd.is_some() && saw_green_span && saw_file_link) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining.min(Duration::from_millis(500))) {
            Ok(chunk) => {
                if chunk.detected_cwd.is_some() {
                    saw_cwd = chunk.detected_cwd;
                }
                if chunk.spans.iter().any(|s| {
                    s.text.contains("OK")
                        && s.fg == Some(crate::ansi::AnsiColor::Palette { index: 2 })
                }) {
                    saw_green_span = true;
                }
                if chunk
                    .links
                    .iter()
                    .any(|l| l.target == "crates/dc-shell/src/lib.rs" && l.line == Some(12))
                {
                    saw_file_link = true;
                }
            }
            Err(_) => break,
        }
    }

    assert_eq!(saw_cwd.as_deref(), Some("/tmp/dc-test"));
    assert!(saw_green_span, "expected green ANSI span from live PTY");
    assert!(saw_file_link, "expected clickable file link from live PTY");

    manager
        .send_signal(&info.session_id, ShellSignal::Terminate)
        .expect("send terminate signal");
    let _ = manager
        .close_session(&info.session_id)
        .expect("close terminated session");

    if let Some(pid) = info.pid {
        assert_unix_process_reaped(pid);
    }
}

#[cfg(unix)]
#[test]
fn closing_pty_kills_entire_unix_process_group_without_orphans() {
    let manager = PtyManager::new();
    let (tx, rx) = mpsc::channel::<ShellOutputChunk>();

    let info = manager
        .spawn_session(
            SpawnShellRequest {
                command: Some("/bin/sh".to_string()),
                args: vec![
                    "-c".to_string(),
                    "sleep 60 & echo CHILD_PID=$!; wait".to_string(),
                ],
                ..SpawnShellRequest::default()
            },
            move |chunk| {
                let _ = tx.send(chunk);
            },
        )
        .expect("spawn shell with background child");

    let mut output = String::new();
    let mut grandchild_pid: Option<u32> = None;
    let deadline = Instant::now() + Duration::from_secs(5);

    while Instant::now() < deadline && grandchild_pid.is_none() {
        if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(250)) {
            output.push_str(&chunk.raw);
            for line in output.lines() {
                if let Some(rest) = line.trim().strip_prefix("CHILD_PID=")
                    && let Ok(parsed) = rest.trim().parse::<u32>()
                {
                    grandchild_pid = Some(parsed);
                    break;
                }
            }
        }
    }

    let child_pid = grandchild_pid.expect("should observe spawned grandchild PID");
    let _ = manager
        .close_session(&info.session_id)
        .expect("close session");

    if let Some(pid) = info.pid {
        assert_unix_process_reaped(pid);
    }
    assert_unix_process_reaped(child_pid);
}

#[cfg(unix)]
fn assert_unix_process_reaped(pid: u32) {
    // Give the OS kernel a brief moment to clear the reaped PID table entry.
    for _ in 0..20 {
        let output = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .expect("run ps");
        let stat = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if stat.is_empty() {
            return;
        }
        assert!(
            !stat.starts_with('Z'),
            "process {pid} became a zombie (stat={stat})"
        );
        thread::sleep(Duration::from_millis(25));
    }

    let output = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .expect("run ps final");
    let stat = String::from_utf8_lossy(&output.stdout).trim().to_string();
    assert!(
        stat.is_empty(),
        "process {pid} is still alive or zombie (stat={stat})"
    );
}

#[cfg(unix)]
#[test]
fn env_remove_unsets_inherited_environment_variable() {
    let manager = PtyManager::new();
    let (tx, rx) = mpsc::channel::<ShellOutputChunk>();
    // `HOME` is always present in Unix test environments; verify `env_remove` unsets it
    // while keeping explicitly provided `env` variables.
    let mut env = BTreeMap::new();
    env.insert("DC_KEEP_ME".to_string(), "kept".to_string());
    let info = manager
        .spawn_session(
            SpawnShellRequest {
                command: Some("/bin/sh".to_string()),
                args: vec![
                    "-c".to_string(),
                    "printf 'HOME=<%s>|KEEP=<%s>\\n' \"${HOME:-UNSET}\" \"${DC_KEEP_ME:-UNSET}\""
                        .to_string(),
                ],
                env,
                env_remove: Some(vec!["HOME".to_string()]),
                ..SpawnShellRequest::default()
            },
            move |chunk| {
                let _ = tx.send(chunk);
            },
        )
        .expect("spawn env_remove check");

    let mut out = String::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !out.contains("KEEP=<kept>") {
        if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(200)) {
            out.push_str(&chunk.raw);
        } else {
            break;
        }
    }
    let _ = manager.close_session(&info.session_id);
    assert!(
        out.contains("HOME=<UNSET>") && out.contains("KEEP=<kept>"),
        "expected HOME unset and DC_KEEP_ME kept, got: {out:?}"
    );
}
