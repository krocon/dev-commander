//! Hardened transport command builders for launching `dc-server` over:
//! - OpenSSH stdio (`ssh -T ... -- <host> <quoted-cmd>`)
//! - Dev Container (`docker exec -i ... <container_id> <cmd...>`)
//! - WSL (`wsl.exe -d <distro> -- <cmd...>`)
//! - Direct local stdio (`dc-server --stdio ...` for local process integration tests)
//!
//! Security invariant: EVERY argument originating from user input or `~/.ssh/config` is strictly
//! validated against leading-`-` option injection, control characters, and shell injection.

use crate::protocol::RemoteTargetSpec;
use crate::wsl::build_wsl_exec_argv;
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};

/// Environment variable overriding the local `dc-server` binary path for bootstrap/direct stdio.
pub const ENV_REMOTE_SERVER_BIN: &str = "DC_REMOTE_SERVER_BIN";

/// POSIX single-quote escaping (`'foo'"'"'bar'`) safe for remote `sh` execution over SSH.
pub fn shell_single_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\'' {
            out.push_str("'\"'\"'");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Validates a non-flag SSH argument (host alias, hostname, user, ProxyJump).
pub fn validate_ssh_token(value: &str, field: &str) -> DcResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("SSH {field} must not be empty"),
        ));
    }
    if trimmed.starts_with('-')
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Invalid SSH {field} '{trimmed}': leading '-' or whitespace/control chars rejected"
            ),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validates a file path passed to `-i` or `-F` for OpenSSH.
pub fn validate_ssh_file_path(value: &str, field: &str) -> DcResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.chars().any(|ch| ch.is_control()) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid SSH {field} path '{trimmed}'"),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validates a Docker container ID or name against flag injection.
pub fn validate_container_id(container_id: &str) -> DcResult<String> {
    let trimmed = container_id.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Docker container identifier '{trimmed}'"),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validates a remote path passed to `dc-server` (rejects NUL/control bytes).
pub fn validate_remote_path(path: &str) -> DcResult<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Ok("/".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(|ch| ch.is_control()) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Remote path must not contain control characters",
        ));
    }
    Ok(trimmed.to_string())
}

#[cfg(windows)]
pub fn ssh_bin() -> &'static str {
    "ssh.exe"
}

#[cfg(not(windows))]
pub fn ssh_bin() -> &'static str {
    "ssh"
}

#[cfg(windows)]
pub fn docker_bin() -> &'static str {
    "docker.exe"
}

#[cfg(not(windows))]
pub fn docker_bin() -> &'static str {
    "docker"
}

#[cfg(windows)]
pub fn server_exe_name() -> &'static str {
    "dc-server.exe"
}

#[cfg(not(windows))]
pub fn server_exe_name() -> &'static str {
    "dc-server"
}

/// Builds a strict, option-injection-safe OpenSSH argv vector executing `remote_shell_cmd`
/// over non-interactive stdio (`ssh -T -o BatchMode=yes ... -- <dest> <cmd>`).
#[allow(clippy::too_many_arguments)]
pub fn build_ssh_exec_argv(
    host_alias: &str,
    host_name: Option<&str>,
    user: Option<&str>,
    port: Option<u16>,
    identity_file: Option<&str>,
    proxy_jump: Option<&str>,
    forward_agent: bool,
    ssh_config_file: Option<&str>,
    remote_shell_cmd: &str,
) -> DcResult<Vec<String>> {
    let alias = validate_ssh_token(host_alias, "hostAlias")?;
    let mut argv = vec![
        ssh_bin().to_string(),
        "-T".to_string(),
        "-o".to_string(),
        "BatchMode=yes".to_string(),
        "-o".to_string(),
        "ConnectTimeout=15".to_string(),
        "-o".to_string(),
        "ServerAliveInterval=15".to_string(),
        "-o".to_string(),
        "ServerAliveCountMax=3".to_string(),
    ];

    if let Some(cfg) = ssh_config_file.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_cfg = validate_ssh_file_path(cfg, "sshConfigFile")?;
        argv.push("-F".to_string());
        argv.push(valid_cfg);
    }
    if let Some(p) = port.filter(|&p| p > 0) {
        argv.push("-p".to_string());
        argv.push(p.to_string());
    }
    if let Some(id_file) = identity_file.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_id = validate_ssh_file_path(id_file, "identityFile")?;
        argv.push("-i".to_string());
        argv.push(valid_id);
    }
    if let Some(jump) = proxy_jump.map(str::trim).filter(|s| !s.is_empty()) {
        let valid_jump = validate_ssh_token(jump, "proxyJump")?;
        argv.push("-J".to_string());
        argv.push(valid_jump);
    }
    if forward_agent {
        argv.push("-A".to_string());
    }

    // When `ssh_config_file` is explicitly provided, prefer `alias` so OpenSSH honors
    // HostName/User/ProxyCommand/IdentityAgent from that config. Otherwise honor `host_name`
    // even when `user` is `None` (falling back to `alias`).
    let target_host = if ssh_config_file.is_some() {
        alias
    } else if let Some(hn) = host_name.map(str::trim).filter(|s| !s.is_empty()) {
        validate_ssh_token(hn, "hostName")?
    } else {
        alias
    };
    let destination = if let Some(explicit_user) = user.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_user = validate_ssh_token(explicit_user, "user")?;
        if target_host.contains('@') {
            target_host
        } else {
            format!("{clean_user}@{target_host}")
        }
    } else {
        target_host
    };

    argv.push("--".to_string());
    argv.push(destination);
    argv.push(remote_shell_cmd.to_string());
    Ok(argv)
}

/// Builds a safe `docker exec -i [-u <user>] [-w <workdir>] <container_id> <cmd...>` argv vector.
pub fn build_docker_exec_argv(
    container_id: &str,
    remote_user: Option<&str>,
    workdir: Option<&str>,
    remote_cmd: &[String],
) -> DcResult<Vec<String>> {
    let cid = validate_container_id(container_id)?;
    if remote_cmd.is_empty() || remote_cmd[0].trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Docker exec command must not be empty",
        ));
    }
    let mut argv = vec![
        docker_bin().to_string(),
        "exec".to_string(),
        "-i".to_string(),
    ];
    if let Some(user) = remote_user.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_user = validate_ssh_token(user, "remoteUser")?;
        argv.push("-u".to_string());
        argv.push(clean_user);
    }
    if let Some(dir) = workdir.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_dir = validate_remote_path(dir)?;
        argv.push("-w".to_string());
        argv.push(clean_dir);
    }
    argv.push(cid);
    argv.extend(remote_cmd.iter().cloned());
    Ok(argv)
}

/// Resolves the local `dc-server` executable path for `DirectStdio` or same-platform bootstrap.
pub fn resolve_local_dc_server_binary(explicit: Option<&str>) -> DcResult<PathBuf> {
    if let Some(path) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Ok(p);
        }
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Specified dc-server binary does not exist",
            &p,
        ));
    }

    if let Some(env_bin) = std::env::var_os(ENV_REMOTE_SERVER_BIN).filter(|v| !v.is_empty()) {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return Ok(p);
        }
    }

    let exe_name = server_exe_name();
    if let Ok(cur_exe) = std::env::current_exe()
        && let Some(dir) = cur_exe.parent()
    {
        let sibling = dir.join(exe_name);
        if sibling.is_file() {
            return Ok(sibling);
        }
        // Integration test binaries live in `target/debug/deps/`; check parent `target/debug/`.
        if let Some(parent_dir) = dir.parent() {
            let parent_sibling = parent_dir.join(exe_name);
            if parent_sibling.is_file() {
                return Ok(parent_sibling);
            }
        }
    }

    Err(DcError::new(
        DcErrorCode::NotFound,
        format!(
            "Could not locate '{exe_name}' binary next to executable or via {ENV_REMOTE_SERVER_BIN}"
        ),
    ))
}

/// Extracts a safe relative suffix from `$HOME/<suffix>` or `~/<suffix>` so remote
/// shells can expand `$HOME` safely without shell injection or literal `'$HOME'`.
fn extract_home_relative_suffix(path: &str) -> DcResult<Option<String>> {
    let suffix = path
        .strip_prefix("$HOME/")
        .or_else(|| path.strip_prefix("~/"));
    let Some(raw) = suffix else {
        return Ok(None);
    };
    let clean = validate_remote_path(raw)?;
    if clean.starts_with('/')
        || clean
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Unsafe home-relative remote server path '{path}'"),
        ));
    }
    Ok(Some(clean))
}

fn validate_direct_stdio_binary_name(bin: &Path) -> DcResult<()> {
    let raw = bin.to_string_lossy();
    let name = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name == "dc-server" || name == "dc-server.exe" {
        Ok(())
    } else {
        Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "DirectStdio only permits executing the bundled 'dc-server' binary",
            bin,
        ))
    }
}

/// Verifies that `bin` not only carries the `dc-server` filename, but also resolves to either
/// the locally resolved bundled `dc-server` binary or the same directory as `current_exe`.
fn validate_direct_stdio_binary_strict(bin: &Path, exe_dir: Option<&Path>) -> DcResult<()> {
    validate_direct_stdio_binary_name(bin)?;
    let canon_bin = dc_core::canonicalize(bin).unwrap_or_else(|_| bin.to_path_buf());
    let bin_parent = canon_bin.parent();

    if let Some(dir) = exe_dir {
        let canon_dir = dc_core::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if bin_parent == Some(canon_dir.as_path()) {
            return Ok(());
        }
    }
    if let Ok(resolved) = resolve_local_dc_server_binary(None) {
        let canon_resolved = dc_core::canonicalize(&resolved).unwrap_or(resolved);
        if canon_bin == canon_resolved {
            return Ok(());
        }
    }

    Err(DcError::with_path(
        DcErrorCode::PermissionDenied,
        "DirectStdio only permits executing the bundled 'dc-server' binary from the IDE executable directory",
        bin,
    ))
}

/// Validates that a DirectStdio server executable is genuinely the bundled `dc-server`
/// in production builds, blocking arbitrary executable or untrusted-directory invocation via IPC.
fn validate_direct_stdio_binary(bin: &Path) -> DcResult<()> {
    if cfg!(test)
        || std::env::var_os("DC_REMOTE_ALLOW_CUSTOM_SERVER_BIN")
            .and_then(|v| v.into_string().ok())
            .as_deref()
            == Some("1")
    {
        return Ok(());
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    validate_direct_stdio_binary_strict(bin, exe_dir.as_deref())
}

/// Builds the full `(program, args)` launch command to start `dc-server --stdio` for any target.
pub fn build_server_launch_argv(
    target: &RemoteTargetSpec,
    remote_server_binary: &str,
    workspace_root: &str,
    trusted: bool,
) -> DcResult<Vec<String>> {
    let clean_ws = validate_remote_path(workspace_root)?;
    let clean_bin = validate_remote_path(remote_server_binary)?;
    let trust_flag = if trusted { "true" } else { "false" };

    match target {
        RemoteTargetSpec::Ssh {
            host_alias,
            host_name,
            user,
            port,
            identity_file,
            proxy_jump,
            forward_agent,
            ssh_config_file,
            ..
        } => {
            let remote_cmd = if let Some(home_suffix) = extract_home_relative_suffix(&clean_bin)? {
                format!(
                    "exec \"$HOME\"/{} --stdio --workspace {} --trusted {}",
                    shell_single_quote(&home_suffix),
                    shell_single_quote(&clean_ws),
                    trust_flag
                )
            } else {
                format!(
                    "exec {} --stdio --workspace {} --trusted {}",
                    shell_single_quote(&clean_bin),
                    shell_single_quote(&clean_ws),
                    trust_flag
                )
            };
            build_ssh_exec_argv(
                host_alias,
                host_name.as_deref(),
                user.as_deref(),
                *port,
                identity_file.as_deref(),
                proxy_jump.as_deref(),
                *forward_agent,
                ssh_config_file.as_deref(),
                &remote_cmd,
            )
        }
        RemoteTargetSpec::DevContainer {
            container_id,
            remote_user,
            ..
        } => {
            let cid = container_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        "Dev Container requires an active containerId before starting dc-server",
                    )
                })?;
            let cmd = if let Some(home_suffix) = extract_home_relative_suffix(&clean_bin)? {
                vec![
                    "sh".to_string(),
                    "-c".to_string(),
                    "exec \"$HOME/$1\" --stdio --workspace \"$2\" --trusted \"$3\"".to_string(),
                    "_".to_string(),
                    home_suffix,
                    clean_ws.clone(),
                    trust_flag.to_string(),
                ]
            } else {
                vec![
                    clean_bin,
                    "--stdio".to_string(),
                    "--workspace".to_string(),
                    clean_ws.clone(),
                    "--trusted".to_string(),
                    trust_flag.to_string(),
                ]
            };
            build_docker_exec_argv(cid, remote_user.as_deref(), Some(&clean_ws), &cmd)
        }
        RemoteTargetSpec::Wsl { distro, user, .. } => {
            let cmd = if let Some(home_suffix) = extract_home_relative_suffix(&clean_bin)? {
                vec![
                    "sh".to_string(),
                    "-c".to_string(),
                    "exec \"$HOME/$1\" --stdio --workspace \"$2\" --trusted \"$3\"".to_string(),
                    "_".to_string(),
                    home_suffix,
                    clean_ws,
                    trust_flag.to_string(),
                ]
            } else {
                vec![
                    clean_bin,
                    "--stdio".to_string(),
                    "--workspace".to_string(),
                    clean_ws,
                    "--trusted".to_string(),
                    trust_flag.to_string(),
                ]
            };
            build_wsl_exec_argv(distro, user.as_deref(), &cmd)
        }
        RemoteTargetSpec::DirectStdio {
            server_binary,
            extra_args,
            ..
        } => {
            let bin = if !remote_server_binary.trim().is_empty()
                && Path::new(remote_server_binary).is_file()
            {
                PathBuf::from(remote_server_binary)
            } else {
                resolve_local_dc_server_binary(server_binary.as_deref())?
            };
            validate_direct_stdio_binary(&bin)?;
            let mut argv = vec![
                bin.to_string_lossy().into_owned(),
                "--stdio".to_string(),
                "--workspace".to_string(),
                clean_ws,
                "--trusted".to_string(),
                trust_flag.to_string(),
            ];
            if !extra_args.is_empty() {
                let allow_extra = cfg!(test)
                    || std::env::var_os("DC_REMOTE_ALLOW_CUSTOM_SERVER_BIN")
                        .and_then(|v| v.into_string().ok())
                        .as_deref()
                        == Some("1");
                if !allow_extra {
                    return Err(DcError::new(
                        DcErrorCode::PermissionDenied,
                        "DirectStdio extra_args are restricted in production builds",
                    ));
                }
                for arg in extra_args {
                    if arg.chars().any(|ch| ch.is_control()) {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "DirectStdio extra_args must not contain control characters",
                        ));
                    }
                    argv.push(arg.clone());
                }
            }
            Ok(argv)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_ssh_option_injection_in_all_fields_and_uses_double_dash() {
        assert!(
            build_ssh_exec_argv(
                "-oProxyCommand=id",
                None,
                None,
                None,
                None,
                None,
                false,
                None,
                "dc-server --stdio",
            )
            .is_err()
        );
        assert!(
            build_ssh_exec_argv(
                "devbox",
                None,
                Some("-oUser=bad"),
                None,
                None,
                None,
                false,
                None,
                "dc-server --stdio",
            )
            .is_err()
        );
        assert!(
            build_ssh_exec_argv(
                "devbox",
                None,
                None,
                None,
                Some("-oIdentityFile=/tmp/x"),
                None,
                false,
                None,
                "dc-server --stdio",
            )
            .is_err()
        );
        assert!(
            build_ssh_exec_argv(
                "devbox",
                None,
                None,
                None,
                None,
                Some("-oJump=evil"),
                false,
                None,
                "dc-server --stdio",
            )
            .is_err()
        );

        let argv = build_ssh_exec_argv(
            "devbox",
            Some("10.0.0.4"),
            Some("deploy"),
            Some(2222),
            Some("~/.ssh/id_ed25519"),
            Some("bastion"),
            true,
            None,
            "'/home/deploy/dc-server' --stdio --workspace '/srv/my app'",
        )
        .expect("safe ssh argv");
        let dd_idx = argv.iter().position(|a| a == "--").expect("-- separator");
        assert_eq!(argv[dd_idx + 1], "deploy@10.0.0.4");
        assert!(argv.windows(2).any(|w| w == ["-J", "bastion"]));
        assert!(argv.windows(2).any(|w| w == ["-p", "2222"]));
        assert!(argv.contains(&"-T".to_string()));
        assert!(argv.contains(&"-A".to_string()));
    }

    #[test]
    fn validates_docker_container_id_and_single_quotes_remote_paths() {
        assert!(validate_container_id("--privileged").is_err());
        assert!(validate_container_id("abc;rm -rf /").is_err());
        assert_eq!(
            validate_container_id("dc_app-1.2").expect("ok"),
            "dc_app-1.2"
        );
        assert_eq!(shell_single_quote("it's/a path"), "'it'\"'\"'s/a path'");
    }

    #[test]
    fn expands_home_relative_server_path_safely_and_uses_hostname_without_user() {
        // Niedrig-17: host_name honored even when user is None (and ssh_config_file is None)
        let ssh_argv = build_ssh_exec_argv(
            "my-alias",
            Some("192.168.10.20"),
            None,
            Some(2222),
            None,
            None,
            false,
            None,
            "echo ok",
        )
        .expect("ssh argv");
        let dd_idx = ssh_argv.iter().position(|a| a == "--").expect("--");
        assert_eq!(ssh_argv[dd_idx + 1], "192.168.10.20");

        // Hoch-6: `$HOME/.dev-commander/server/...` expands "$HOME" safely without literal `'$HOME'`
        let ssh_target = RemoteTargetSpec::Ssh {
            host_alias: "devbox".to_string(),
            host_name: Some("10.0.0.5".to_string()),
            user: None,
            port: Some(22),
            identity_file: None,
            proxy_jump: None,
            forward_agent: false,
            ssh_config_file: None,
            remote_server_path: None,
        };
        let launch_ssh = build_server_launch_argv(
            &ssh_target,
            "$HOME/.dev-commander/server/1.0.0/dc-server",
            "/srv/app",
            true,
        )
        .expect("ssh launch");
        let remote_cmd = launch_ssh.last().expect("remote cmd");
        assert!(remote_cmd.starts_with("exec \"$HOME\"/'.dev-commander/server/1.0.0/dc-server'"));
        assert!(!remote_cmd.contains("'$HOME"));

        let dc_target = RemoteTargetSpec::DevContainer {
            name: "dev".to_string(),
            container_id: Some("ctr-1".to_string()),
            config_path: None,
            local_workspace_root: None,
            image: None,
            remote_user: None,
            remote_server_path: None,
        };
        let launch_dc = build_server_launch_argv(
            &dc_target,
            "$HOME/.dev-commander/server/1.0.0/dc-server",
            "/workspaces/app",
            true,
        )
        .expect("dc launch");
        assert!(launch_dc.contains(&"sh".to_string()));
        assert!(launch_dc.contains(&".dev-commander/server/1.0.0/dc-server".to_string()));
        assert!(!launch_dc.iter().any(|a| a.starts_with("'$HOME")));

        // Traversal inside home-relative path MUST be rejected
        assert!(
            build_server_launch_argv(&ssh_target, "$HOME/../../etc/passwd", "/srv/app", true)
                .is_err()
        );

        // Niedrig-16 & Niedrig-A: DirectStdio binary strict check verifies BOTH basename AND directory
        assert!(validate_direct_stdio_binary_name(Path::new("/usr/local/bin/dc-server")).is_ok());
        assert!(validate_direct_stdio_binary_name(Path::new("C:\\bin\\dc-server.exe")).is_ok());
        assert!(validate_direct_stdio_binary_name(Path::new("/bin/sh")).is_err());
        assert!(validate_direct_stdio_binary_name(Path::new("/usr/bin/python3")).is_err());

        let allowed_dir = tempfile::TempDir::new().expect("allowed_dir");
        let untrusted_dir = tempfile::TempDir::new().expect("untrusted_dir");
        let bundled = allowed_dir.path().join("dc-server");
        let planted = untrusted_dir.path().join("dc-server");
        std::fs::write(&bundled, b"bin").expect("write bundled");
        std::fs::write(&planted, b"evil").expect("write planted");
        assert!(validate_direct_stdio_binary_strict(&bundled, Some(allowed_dir.path())).is_ok());
        let err_planted = validate_direct_stdio_binary_strict(&planted, Some(allowed_dir.path()))
            .expect_err("attacker-planted dc-server outside IDE exe dir MUST be denied");
        assert_eq!(err_planted.code, DcErrorCode::PermissionDenied);
    }
}
