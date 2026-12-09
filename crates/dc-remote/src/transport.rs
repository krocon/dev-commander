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

    // When `ssh_config_file` or a concrete `alias` is provided, prefer `alias` so OpenSSH
    // honors HostName/User/ProxyCommand/IdentityAgent from config; only qualify with user@
    // when an explicit user was provided and alias isn't already qualified.
    let destination = if let Some(explicit_user) = user.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_user = validate_ssh_token(explicit_user, "user")?;
        let target = if ssh_config_file.is_some() {
            alias
        } else if let Some(hn) = host_name.map(str::trim).filter(|s| !s.is_empty()) {
            validate_ssh_token(hn, "hostName")?
        } else {
            alias
        };
        if target.contains('@') {
            target
        } else {
            format!("{clean_user}@{target}")
        }
    } else {
        alias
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

/// Builds the full `(program, args)` launch command to start `dc-server --stdio` for any target.
pub fn build_server_launch_argv(
    target: &RemoteTargetSpec,
    remote_server_binary: &str,
    workspace_root: &str,
    trusted: bool,
) -> DcResult<Vec<String>> {
    let clean_ws = validate_remote_path(workspace_root)?;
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
            let remote_cmd = format!(
                "{} --stdio --workspace {} --trusted {}",
                shell_single_quote(remote_server_binary),
                shell_single_quote(&clean_ws),
                trust_flag
            );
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
            let cmd = vec![
                remote_server_binary.to_string(),
                "--stdio".to_string(),
                "--workspace".to_string(),
                clean_ws.clone(),
                "--trusted".to_string(),
                trust_flag.to_string(),
            ];
            build_docker_exec_argv(cid, remote_user.as_deref(), Some(&clean_ws), &cmd)
        }
        RemoteTargetSpec::Wsl { distro, user, .. } => {
            let cmd = vec![
                remote_server_binary.to_string(),
                "--stdio".to_string(),
                "--workspace".to_string(),
                clean_ws,
                "--trusted".to_string(),
                trust_flag.to_string(),
            ];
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
            let mut argv = vec![
                bin.to_string_lossy().into_owned(),
                "--stdio".to_string(),
                "--workspace".to_string(),
                clean_ws,
                "--trusted".to_string(),
                trust_flag.to_string(),
            ];
            for arg in extra_args {
                if arg.chars().any(|ch| ch.is_control()) {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        "DirectStdio extra_args must not contain control characters",
                    ));
                }
                argv.push(arg.clone());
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
}
