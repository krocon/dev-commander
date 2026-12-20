use super::{SftpEntry, is_safe_ssh_arg, normalize_remote_path, sftp_executable};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Lists a remote directory over real SFTP (`sftp -o BatchMode=yes -b - -- <host_alias>`).
pub async fn list_sftp_dir_live(
    host_alias: &str,
    remote_path: &str,
    timeout: Duration,
) -> DcResult<Vec<SftpEntry>> {
    let alias = host_alias.trim();
    if !is_safe_ssh_arg(alias) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid SSH host alias for SFTP: '{host_alias}'"),
        ));
    }
    let clean_path = sanitize_sftp_path(remote_path)?;
    let escaped_path = clean_path.replace('"', "\\\"");
    let batch = format!("ls -la \"{escaped_path}\"\n");

    let mut child = Command::new(sftp_executable())
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=8",
            "-b",
            "-",
            "--",
            alias,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to start sftp client: {err}"),
            )
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(batch.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let output = tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| {
            DcError::new(
                DcErrorCode::Cancelled,
                format!("SFTP directory listing timed out for {alias}:{clean_path}"),
            )
        })?
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("SFTP execution failed for {alias}: {err}"),
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(DcError::new(
            DcErrorCode::IoError,
            if stderr.is_empty() {
                format!(
                    "SFTP failed for {alias}:{clean_path} (exit {:?})",
                    output.status.code()
                )
            } else {
                format!("SFTP failed for {alias}:{clean_path}: {stderr}")
            },
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_sftp_ls_output(&stdout, &clean_path))
}

/// Parses POSIX `sftp> ls -la` stdout lines into structured [`SftpEntry`] rows.
pub fn parse_sftp_ls_output(stdout: &str, base_dir: &str) -> Vec<SftpEntry> {
    let base = normalize_remote_path(base_dir);
    let mut entries = Vec::new();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with("sftp>")
            || line.starts_with("total ")
            || line.len() < 10
        {
            continue;
        }
        let first = line.as_bytes()[0] as char;
        if !matches!(first, '-' | 'd' | 'l') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        let permissions = parts[0].to_string();
        let is_dir = permissions.starts_with('d');
        let size_bytes = parts[4].parse::<u64>().unwrap_or(0);
        let name = parts[8..].join(" ");
        if name == "." || name == ".." {
            continue;
        }
        let path = if base == "/" {
            format!("/{name}")
        } else {
            format!("{base}/{name}")
        };
        entries.push(SftpEntry {
            name,
            path,
            is_dir,
            size_bytes,
            permissions,
            modified_ms: 0,
        });
    }
    entries
}

fn sanitize_sftp_path(raw: &str) -> DcResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("/".to_string());
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "SFTP path must not contain control characters",
        ));
    }
    Ok(normalize_remote_path(trimmed))
}
