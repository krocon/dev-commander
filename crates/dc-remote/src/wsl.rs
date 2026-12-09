//! Windows Subsystem for Linux (WSL) distribution discovery, strict argument validation,
//! and safe `wsl.exe -d <distro> -- <cmd>` command builders.

use crate::protocol::WslDistroInfo;
use dc_core::{DcError, DcErrorCode, DcResult};

/// Validates a WSL distribution name against CLI option/argument injection.
pub fn validate_wsl_distro_name(distro: &str) -> DcResult<&str> {
    let trimmed = distro.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "WSL distribution name must not be empty",
        ));
    }
    if trimmed.starts_with('-')
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | ';' | '|'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid WSL distribution name '{trimmed}'"),
        ));
    }
    Ok(trimmed)
}

/// Validates an optional WSL Linux username.
pub fn validate_wsl_user(user: &str) -> DcResult<&str> {
    let trimmed = user.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid WSL username '{trimmed}'"),
        ));
    }
    Ok(trimmed)
}

/// Decodes raw stdout from `wsl.exe --list --verbose`, which Windows emits as UTF-16LE
/// (with or without a BOM), while also tolerating standard UTF-8 output.
pub fn decode_wsl_list_output(raw: &[u8]) -> String {
    if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xFE {
        return decode_utf16le(&raw[2..]);
    }
    // Heuristic: UTF-16LE ASCII text from `wsl.exe` contains NUL bytes at odd indices.
    let nul_count = raw.iter().filter(|&&b| b == 0).count();
    if raw.len() >= 4 && raw.len().is_multiple_of(2) && nul_count > raw.len() / 4 {
        return decode_utf16le(raw);
    }
    String::from_utf8_lossy(raw)
        .trim_start_matches('\u{feff}')
        .to_string()
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_start_matches('\u{feff}')
        .to_string()
}

/// Parses decoded `wsl --list --verbose` tabular text into structured [`WslDistroInfo`] rows.
pub fn parse_wsl_list_verbose(text: &str) -> Vec<WslDistroInfo> {
    let mut distros = Vec::new();
    for raw_line in text.lines() {
        let cleaned = raw_line.replace('\0', "");
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let is_default = trimmed.starts_with('*');
        let body = trimmed.trim_start_matches('*').trim();
        let cols: Vec<&str> = body.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        if cols[0].eq_ignore_ascii_case("NAME") && cols[1].eq_ignore_ascii_case("STATE") {
            continue;
        }
        let Ok(wsl_version) = cols[cols.len() - 1].parse::<u8>() else {
            continue;
        };
        let state = cols[cols.len() - 2].to_string();
        let name = cols[..cols.len() - 2].join(" ");
        if validate_wsl_distro_name(&name).is_err() {
            continue;
        }
        distros.push(WslDistroInfo {
            name,
            state,
            wsl_version,
            is_default,
        });
    }
    distros
}

/// Builds a safe `wsl.exe -d <distro> [-u <user>] -- <command...>` argv vector.
pub fn build_wsl_exec_argv(
    distro: &str,
    user: Option<&str>,
    remote_cmd: &[String],
) -> DcResult<Vec<String>> {
    let clean_distro = validate_wsl_distro_name(distro)?;
    if remote_cmd.is_empty() || remote_cmd[0].trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "WSL remote command must not be empty",
        ));
    }
    let mut argv = vec![
        wsl_executable().to_string(),
        "-d".to_string(),
        clean_distro.to_string(),
    ];
    if let Some(u) = user.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_user = validate_wsl_user(u)?;
        argv.push("-u".to_string());
        argv.push(clean_user.to_string());
    }
    argv.push("--".to_string());
    argv.extend(remote_cmd.iter().cloned());
    Ok(argv)
}

#[cfg(windows)]
pub fn wsl_executable() -> &'static str {
    "wsl.exe"
}

#[cfg(not(windows))]
pub fn wsl_executable() -> &'static str {
    "wsl"
}

/// Lists installed WSL distributions on Windows; honestly returns an empty list on macOS/Linux.
#[cfg(windows)]
pub async fn list_wsl_distros_live() -> DcResult<Vec<WslDistroInfo>> {
    let output = tokio::process::Command::new(wsl_executable())
        .args(["--list", "--verbose"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await;
    match output {
        Ok(out) if out.status.success() => {
            let text = decode_wsl_list_output(&out.stdout);
            Ok(parse_wsl_list_verbose(&text))
        }
        Ok(_) => Ok(Vec::new()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(DcError::new(
            DcErrorCode::IoError,
            format!("Failed to query WSL distributions: {err}"),
        )),
    }
}

/// Lists installed WSL distributions on non-Windows platforms (always empty).
#[cfg(not(windows))]
pub async fn list_wsl_distros_live() -> DcResult<Vec<WslDistroInfo>> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16le_wsl_list_output_and_parses_distros() {
        let sample = "  NAME            STATE           VERSION\r\n* Ubuntu-24.04    Running         2\r\n  Debian          Stopped         2\r\n";
        let mut utf16le = vec![0xFFu8, 0xFEu8];
        for unit in sample.encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode_wsl_list_output(&utf16le);
        let distros = parse_wsl_list_verbose(&decoded);
        assert_eq!(distros.len(), 2);
        assert_eq!(distros[0].name, "Ubuntu-24.04");
        assert_eq!(distros[0].state, "Running");
        assert_eq!(distros[0].wsl_version, 2);
        assert!(distros[0].is_default);
        assert_eq!(distros[1].name, "Debian");
        assert_eq!(distros[1].state, "Stopped");
        assert!(!distros[1].is_default);
    }

    #[test]
    fn rejects_wsl_argument_injection_and_builds_safe_argv() {
        assert!(validate_wsl_distro_name("--exec").is_err());
        assert!(validate_wsl_distro_name("Ubuntu;rm -rf /").is_err());
        assert!(validate_wsl_user("-u").is_err());

        let argv = build_wsl_exec_argv(
            "Ubuntu-24.04",
            Some("dev"),
            &[
                "/home/dev/.dev-commander/server/dc-server".to_string(),
                "--stdio".to_string(),
            ],
        )
        .expect("safe wsl argv");
        assert_eq!(argv[1..6], ["-d", "Ubuntu-24.04", "-u", "dev", "--"]);
    }
}
