//! Automatic `dc-server` bootstrap, platform detection, SHA-256 verification, and
//! client/server version-conflict detection + upgrade across SSH, Dev Container, WSL, and stdio.

use crate::protocol::{REMOTE_SERVER_VERSION, RemoteBootstrapReport, RemoteTargetSpec};
use crate::transport::{
    build_docker_exec_argv, build_ssh_exec_argv, docker_bin, resolve_local_dc_server_binary,
    shell_single_quote, validate_container_id,
};
use crate::wsl::build_wsl_exec_argv;
use dc_core::{DcError, DcErrorCode, DcResult};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const BOOTSTRAP_CMD_TIMEOUT: Duration = Duration::from_secs(60);

/// Normalized `(os, arch)` pair identifying a target platform for `dc-server` binaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePlatform {
    pub os: String,
    pub arch: String,
}

impl RemotePlatform {
    pub fn current_host() -> Self {
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let arch = std::env::consts::ARCH;
        Self {
            os: os.to_string(),
            arch: arch.to_string(),
        }
    }

    pub fn canonical_triple(&self) -> String {
        format!("{}-{}", self.os, self.arch)
    }

    pub fn is_windows(&self) -> bool {
        self.os == "windows"
    }
}

/// Maps raw `uname -s` and `uname -m` strings to a canonical [`RemotePlatform`].
pub fn parse_uname_platform(uname_s: &str, uname_m: &str) -> DcResult<RemotePlatform> {
    let os = match uname_s.trim().to_ascii_lowercase().as_str() {
        "linux" => "linux",
        "darwin" => "darwin",
        s if s.starts_with("mingw") || s.starts_with("msys") || s.starts_with("cygwin") => {
            "windows"
        }
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported remote OS from uname -s: '{other}'"),
            ));
        }
    };
    let arch = match uname_m.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => "x86_64",
        "aarch64" | "arm64" => "aarch64",
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported remote CPU architecture from uname -m: '{other}'"),
            ));
        }
    };
    Ok(RemotePlatform {
        os: os.to_string(),
        arch: arch.to_string(),
    })
}

/// Computes lowercase hex SHA-256 over a byte slice.
pub fn compute_sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Streams a file and computes its lowercase hex SHA-256 digest.
pub fn compute_sha256_file(path: &Path) -> DcResult<String> {
    let mut file = std::fs::File::open(path).map_err(|err| DcError::from_io(err, path))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|err| DcError::from_io(err, path))?;
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    Ok(hex)
}

/// Verifies that `actual_hex` matches `expected_hex` (case-insensitive, 64 hex chars).
pub fn verify_sha256_hex(expected_hex: &str, actual_hex: &str) -> DcResult<()> {
    let exp = expected_hex.trim().to_ascii_lowercase();
    let act = actual_hex.trim().to_ascii_lowercase();
    if exp.len() != 64 || !exp.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid expected SHA-256 checksum '{expected_hex}'"),
        ));
    }
    if exp != act {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("dc-server SHA-256 checksum mismatch (expected {exp}, got {act})"),
        ));
    }
    Ok(())
}

/// Resolves the local `dc-server` binary artifact matching `platform`.
///
/// Search order:
/// 1. Explicit override path (when provided).
/// 2. Platform-specific env var `DC_REMOTE_SERVER_BIN_<OS>_<ARCH>` (e.g. `DC_REMOTE_SERVER_BIN_LINUX_AARCH64`).
/// 3. `config_dir/remote-servers/<version>/<os>-<arch>/dc-server[.exe]`.
/// 4. Same-platform fallback (`DC_REMOTE_SERVER_BIN` or sibling `dc-server` next to current exe).
pub fn resolve_local_server_binary_for_platform(
    config_dir: &Path,
    platform: &RemotePlatform,
    explicit_override: Option<&Path>,
) -> DcResult<PathBuf> {
    if let Some(p) = explicit_override {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Explicit dc-server binary override does not exist",
            p,
        ));
    }

    let env_key = format!(
        "DC_REMOTE_SERVER_BIN_{}_{}",
        platform.os.to_ascii_uppercase(),
        platform.arch.to_ascii_uppercase()
    );
    if let Some(val) = std::env::var_os(&env_key).filter(|v| !v.is_empty()) {
        let p = PathBuf::from(val);
        if p.is_file() {
            return Ok(p);
        }
    }

    let exe_name = if platform.is_windows() {
        "dc-server.exe"
    } else {
        "dc-server"
    };
    let cached = config_dir
        .join("remote-servers")
        .join(REMOTE_SERVER_VERSION)
        .join(platform.canonical_triple())
        .join(exe_name);
    if cached.is_file() {
        return Ok(cached);
    }

    if *platform == RemotePlatform::current_host() {
        return resolve_local_dc_server_binary(None);
    }

    Err(DcError::new(
        DcErrorCode::NotFound,
        format!(
            "No local dc-server binary found for target platform '{}' (checked {env_key} and {})",
            platform.canonical_triple(),
            cached.display()
        ),
    ))
}

/// Parses `dc-server 1.0.0` version output into the bare semantic version string.
pub fn parse_server_version_output(raw: &str) -> Option<String> {
    let line = raw.lines().find(|l| !l.trim().is_empty())?.trim();
    let token = line
        .strip_prefix("dc-server")
        .map(str::trim)
        .unwrap_or(line)
        .split_whitespace()
        .next()?;
    (!token.is_empty()).then(|| token.to_string())
}

/// Checks remote platform, installed server version + SHA-256 checksum, and uploads or upgrades
/// `dc-server` when missing, corrupted, or version-mismatched.
pub async fn bootstrap_remote_server<F>(
    target: &RemoteTargetSpec,
    config_dir: &Path,
    force_upgrade: bool,
    mut on_progress: F,
) -> DcResult<RemoteBootstrapReport>
where
    F: FnMut(&str, String),
{
    match target {
        RemoteTargetSpec::DirectStdio { server_binary, .. } => {
            on_progress("detect", "Resolving local dc-server binary...".to_string());
            let bin_override = server_binary.clone();
            let bin = tokio::task::spawn_blocking(move || {
                resolve_local_dc_server_binary(bin_override.as_deref())
            })
            .await
            .map_err(|err| DcError::new(DcErrorCode::Internal, err.to_string()))??;
            let bin_clone = bin.clone();
            let sha256 = tokio::task::spawn_blocking(move || compute_sha256_file(&bin_clone))
                .await
                .map_err(|err| DcError::new(DcErrorCode::Internal, err.to_string()))??;
            let version_out = run_argv_output(
                &[bin.to_string_lossy().into_owned(), "--version".to_string()],
                None,
            )
            .await?;
            let server_version = parse_server_version_output(&version_out)
                .unwrap_or_else(|| REMOTE_SERVER_VERSION.to_string());
            let platform = RemotePlatform::current_host();
            Ok(RemoteBootstrapReport {
                target_platform: platform.canonical_triple(),
                remote_binary_path: bin.to_string_lossy().into_owned(),
                client_version: REMOTE_SERVER_VERSION.to_string(),
                server_version,
                sha256,
                uploaded: false,
                upgraded_from_version: None,
            })
        }
        RemoteTargetSpec::Ssh {
            remote_server_path, ..
        }
        | RemoteTargetSpec::DevContainer {
            remote_server_path, ..
        }
        | RemoteTargetSpec::Wsl {
            remote_server_path, ..
        } => {
            on_progress(
                "detect",
                "Detecting remote OS and CPU architecture...".to_string(),
            );
            let uname_out = run_target_shell(
                target,
                "uname -s && uname -m && printf '%s\\n' \"$HOME\"",
                None,
            )
            .await?;
            let lines: Vec<&str> = uname_out
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if lines.len() < 2 {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to detect remote platform via uname (output: '{uname_out}')"),
                ));
            }
            let platform = parse_uname_platform(lines[0], lines[1])?;
            let remote_home = lines
                .get(2)
                .copied()
                .filter(|h| !h.is_empty() && !h.contains('\0'))
                .unwrap_or("/tmp");

            let remote_dir = format!("{remote_home}/.dev-commander/server/{REMOTE_SERVER_VERSION}");
            let default_bin_path = format!("{remote_dir}/dc-server");
            let dest_bin_path = match remote_server_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(custom) => crate::transport::validate_remote_path(custom)?,
                None => default_bin_path,
            };
            let sha_sidecar_path = format!("{dest_bin_path}.sha256");

            // Check existing installed binary version & SHA-256 on target.
            on_progress(
                "verify",
                format!(
                    "Checking remote dc-server at {dest_bin_path} ({})...",
                    platform.canonical_triple()
                ),
            );
            let probe_script = format!(
                "if [ -x {bin} ]; then \
                   VER=$({bin} --version 2>/dev/null | head -n 1 || true); \
                   HASH=$( (sha256sum {bin} 2>/dev/null || shasum -a 256 {bin} 2>/dev/null) | awk '{{print $1}}'); \
                   printf 'PRESENT\\n%s\\n%s\\n' \"$VER\" \"$HASH\"; \
                 else printf 'ABSENT\\n'; fi",
                bin = shell_single_quote(&dest_bin_path)
            );
            let probe_out = run_target_shell(target, &probe_script, None).await?;
            let probe_lines: Vec<&str> = probe_out.lines().map(str::trim).collect();
            let mut upgraded_from: Option<String> = None;

            let cfg_clone = config_dir.to_path_buf();
            let plat_clone = platform.clone();
            let local_bin_res = tokio::task::spawn_blocking(move || {
                resolve_local_server_binary_for_platform(&cfg_clone, &plat_clone, None)
            })
            .await
            .map_err(|err| DcError::new(DcErrorCode::Internal, err.to_string()))?;
            if !force_upgrade && probe_lines.first().copied() == Some("PRESENT") {
                let remote_ver = probe_lines
                    .get(1)
                    .and_then(|v| parse_server_version_output(v));
                let remote_hash = probe_lines.get(2).copied().unwrap_or("");
                if remote_ver.as_deref() == Some(REMOTE_SERVER_VERSION) {
                    // If we also have the local binary, verify exact SHA-256 match!
                    if let Ok(ref local_bin) = local_bin_res {
                        let lb = local_bin.clone();
                        let expected_sha =
                            tokio::task::spawn_blocking(move || compute_sha256_file(&lb))
                                .await
                                .map_err(|e| {
                                    DcError::new(DcErrorCode::Internal, e.to_string())
                                })??;
                        if verify_sha256_hex(&expected_sha, remote_hash).is_ok() {
                            return Ok(RemoteBootstrapReport {
                                target_platform: platform.canonical_triple(),
                                remote_binary_path: dest_bin_path,
                                client_version: REMOTE_SERVER_VERSION.to_string(),
                                server_version: REMOTE_SERVER_VERSION.to_string(),
                                sha256: expected_sha,
                                uploaded: false,
                                upgraded_from_version: None,
                            });
                        }
                        on_progress(
                            "upgrade",
                            "Remote dc-server checksum mismatch; re-uploading verified binary..."
                                .to_string(),
                        );
                    } else if remote_hash.len() == 64 {
                        // Pre-installed matching version on target (no local cross-arch binary required).
                        return Ok(RemoteBootstrapReport {
                            target_platform: platform.canonical_triple(),
                            remote_binary_path: dest_bin_path,
                            client_version: REMOTE_SERVER_VERSION.to_string(),
                            server_version: REMOTE_SERVER_VERSION.to_string(),
                            sha256: remote_hash.to_string(),
                            uploaded: false,
                            upgraded_from_version: None,
                        });
                    }
                } else if let Some(old_ver) = remote_ver {
                    on_progress(
                        "upgrade",
                        format!(
                            "Version conflict detected (remote {old_ver} != client {REMOTE_SERVER_VERSION}); upgrading dc-server..."
                        ),
                    );
                    upgraded_from = Some(old_ver);
                }
            }

            // Upload local matching binary + verify remote SHA-256 atomically.
            let local_bin = local_bin_res?;
            let lb_read = local_bin.clone();
            let (binary_bytes, expected_sha) = tokio::task::spawn_blocking(move || {
                let bytes =
                    std::fs::read(&lb_read).map_err(|err| DcError::from_io(err, &lb_read))?;
                let sha = compute_sha256_bytes(&bytes);
                Ok::<_, DcError>((bytes, sha))
            })
            .await
            .map_err(|err| DcError::new(DcErrorCode::Internal, err.to_string()))??;

            on_progress(
                "upload",
                format!(
                    "Uploading dc-server ({} KiB, sha256 {}...) to {dest_bin_path}...",
                    binary_bytes.len() / 1024,
                    &expected_sha[..12]
                ),
            );

            upload_verified_binary(
                target,
                &local_bin,
                &binary_bytes,
                &dest_bin_path,
                &sha_sidecar_path,
                &expected_sha,
            )
            .await?;

            on_progress(
                "ready",
                "dc-server verified and installed on target.".to_string(),
            );
            Ok(RemoteBootstrapReport {
                target_platform: platform.canonical_triple(),
                remote_binary_path: dest_bin_path,
                client_version: REMOTE_SERVER_VERSION.to_string(),
                server_version: REMOTE_SERVER_VERSION.to_string(),
                sha256: expected_sha,
                uploaded: true,
                upgraded_from_version: upgraded_from,
            })
        }
    }
}

async fn upload_verified_binary(
    target: &RemoteTargetSpec,
    local_bin: &Path,
    binary_bytes: &[u8],
    dest_bin_path: &str,
    sha_sidecar_path: &str,
    expected_sha: &str,
) -> DcResult<()> {
    let dest_dir = dest_bin_path
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .filter(|d| !d.is_empty())
        .unwrap_or("/tmp");
    let tmp_path = format!("{dest_bin_path}.tmp.{}", std::process::id());

    match target {
        RemoteTargetSpec::DevContainer {
            container_id: Some(cid),
            ..
        } => {
            let clean_cid = validate_container_id(cid)?;
            let mkdir_cmd = format!("mkdir -p {}", shell_single_quote(dest_dir));
            run_target_shell(target, &mkdir_cmd, None).await?;
            let cp_argv = vec![
                docker_bin().to_string(),
                "cp".to_string(),
                local_bin.to_string_lossy().into_owned(),
                format!("{clean_cid}:{tmp_path}"),
            ];
            run_argv_output(&cp_argv, None).await?;
            let verify_script = format!(
                "ACTUAL=$( (sha256sum {tmp} 2>/dev/null || shasum -a 256 {tmp} 2>/dev/null) | awk '{{print $1}}'); \
                 if [ \"$ACTUAL\" != {exp} ]; then rm -f {tmp}; echo \"SHA256_MISMATCH:$ACTUAL\" >&2; exit 42; fi; \
                 chmod 700 {tmp} && mv -f {tmp} {dst} && printf '%s\\n' {exp} > {sidecar}",
                tmp = shell_single_quote(&tmp_path),
                exp = shell_single_quote(expected_sha),
                dst = shell_single_quote(dest_bin_path),
                sidecar = shell_single_quote(sha_sidecar_path),
            );
            run_target_shell(target, &verify_script, None).await?;
            Ok(())
        }
        _ => {
            let install_script = format!(
                "set -e; mkdir -p {dir}; cat > {tmp}; \
                 ACTUAL=$( (sha256sum {tmp} 2>/dev/null || shasum -a 256 {tmp} 2>/dev/null) | awk '{{print $1}}'); \
                 if [ \"$ACTUAL\" != {exp} ]; then rm -f {tmp}; echo \"SHA256_MISMATCH:$ACTUAL\" >&2; exit 42; fi; \
                 chmod 700 {tmp}; mv -f {tmp} {dst}; printf '%s\\n' {exp} > {sidecar}",
                dir = shell_single_quote(dest_dir),
                tmp = shell_single_quote(&tmp_path),
                exp = shell_single_quote(expected_sha),
                dst = shell_single_quote(dest_bin_path),
                sidecar = shell_single_quote(sha_sidecar_path),
            );
            run_target_shell(target, &install_script, Some(binary_bytes)).await?;
            Ok(())
        }
    }
}

async fn run_target_shell(
    target: &RemoteTargetSpec,
    posix_script: &str,
    stdin_bytes: Option<&[u8]>,
) -> DcResult<String> {
    let argv = match target {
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
            let remote_cmd = format!("sh -c {}", shell_single_quote(posix_script));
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
            )?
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
                        "Dev Container requires containerId for bootstrap",
                    )
                })?;
            build_docker_exec_argv(
                cid,
                remote_user.as_deref(),
                None,
                &["sh".to_string(), "-c".to_string(), posix_script.to_string()],
            )?
        }
        RemoteTargetSpec::Wsl { distro, user, .. } => build_wsl_exec_argv(
            distro,
            user.as_deref(),
            &["sh".to_string(), "-c".to_string(), posix_script.to_string()],
        )?,
        RemoteTargetSpec::DirectStdio { .. } => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "run_target_shell is not used for DirectStdio targets",
            ));
        }
    };
    run_argv_output(&argv, stdin_bytes).await
}

async fn run_argv_output(argv: &[String], stdin_bytes: Option<&[u8]>) -> DcResult<String> {
    if argv.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Empty command argv",
        ));
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to start '{}': {err}", argv[0]),
        )
    })?;

    if let Some(payload) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        tokio::time::timeout(BOOTSTRAP_CMD_TIMEOUT, async {
            stdin.write_all(payload).await?;
            stdin.shutdown().await
        })
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Cancelled,
                format!("Timed out uploading bootstrap payload to '{}'", argv[0]),
            )
        })?
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed writing bootstrap payload to '{}': {err}", argv[0]),
            )
        })?;
    }

    let output = tokio::time::timeout(BOOTSTRAP_CMD_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Cancelled,
                format!("Remote bootstrap command '{}' timed out", argv[0]),
            )
        })?
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Remote bootstrap command '{}' failed: {err}", argv[0]),
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Remote bootstrap command failed (exit {:?}): {stderr}",
                output.status.code()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_uname_platforms_and_rejects_unknown_arch() {
        let linux_arm = parse_uname_platform("Linux", "aarch64").expect("linux arm64");
        assert_eq!(linux_arm.canonical_triple(), "linux-aarch64");
        let mac_arm = parse_uname_platform("Darwin", "arm64").expect("darwin arm64");
        assert_eq!(mac_arm.canonical_triple(), "darwin-aarch64");
        let linux_x64 = parse_uname_platform("Linux", "x86_64").expect("linux x64");
        assert_eq!(linux_x64.canonical_triple(), "linux-x86_64");
        assert!(parse_uname_platform("Linux", "mips64").is_err());
        assert!(parse_uname_platform("Plan9", "x86_64").is_err());
    }

    #[test]
    fn verifies_sha256_and_detects_tampering() {
        let dir = TempDir::new().expect("tempdir");
        let file = dir.path().join("dc-server");
        std::fs::write(&file, b"authentic-dc-server-binary-bytes").expect("write");
        let sha = compute_sha256_file(&file).expect("sha256");
        assert_eq!(sha.len(), 64);
        verify_sha256_hex(&sha, &sha).expect("matching sha256");

        let mut tampered = sha.clone();
        tampered.replace_range(0..1, if sha.starts_with('0') { "1" } else { "0" });
        assert!(verify_sha256_hex(&sha, &tampered).is_err());
    }

    #[test]
    fn parses_server_version_output_and_resolves_cached_platform_binary() {
        assert_eq!(
            parse_server_version_output("dc-server 1.0.0\n").as_deref(),
            Some("1.0.0")
        );
        assert_eq!(
            parse_server_version_output("0.9.5").as_deref(),
            Some("0.9.5")
        );

        let cfg = TempDir::new().expect("cfg");
        let platform = RemotePlatform {
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
        };
        let cached = cfg
            .path()
            .join("remote-servers")
            .join(REMOTE_SERVER_VERSION)
            .join("linux-x86_64")
            .join("dc-server");
        std::fs::create_dir_all(cached.parent().expect("parent")).expect("mkdir");
        std::fs::write(&cached, b"elf-bytes").expect("write");

        let resolved =
            resolve_local_server_binary_for_platform(cfg.path(), &platform, None).expect("found");
        assert_eq!(resolved, cached);
    }
}
