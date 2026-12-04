//! Cross-platform shell profile and AI CLI agent discovery (`crates/dc-shell`).
//!
//! Uses strict compile-time `#[cfg(...)]` partitioning per `.agents/rules/rust-guidelines.md`.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShellKind {
    Shell,
    AiAgent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellProfile {
    pub id: String,
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    pub kind: ShellKind,
    pub available: bool,
}

/// Detects available local shells and AI CLI agents (Claude Code, Gemini CLI, Codex/ChatGPT).
pub fn detect_profiles() -> Vec<ShellProfile> {
    let mut profiles = detect_platform_shells();
    profiles.extend(detect_ai_agent_profiles());
    profiles
}

#[cfg(unix)]
fn detect_platform_shells() -> Vec<ShellProfile> {
    let candidates = [
        ("zsh", "Zsh (Local)", "/bin/zsh", vec!["-l".to_string()]),
        ("bash", "Bash", "/bin/bash", vec!["-l".to_string()]),
        ("sh", "POSIX sh", "/bin/sh", Vec::new()),
    ];

    candidates
        .into_iter()
        .map(|(id, label, command, args)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command: command.to_string(),
            args,
            kind: ShellKind::Shell,
            available: Path::new(command).exists(),
        })
        .collect()
}

#[cfg(windows)]
fn detect_platform_shells() -> Vec<ShellProfile> {
    let candidates = [
        (
            "pwsh",
            "PowerShell 7",
            "pwsh.exe",
            vec!["-NoLogo".to_string()],
        ),
        (
            "powershell",
            "Windows PowerShell",
            "powershell.exe",
            vec!["-NoLogo".to_string()],
        ),
        ("cmd", "Command Prompt", "cmd.exe", Vec::new()),
    ];

    candidates
        .into_iter()
        .map(|(id, label, command, args)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command: command.to_string(),
            args,
            kind: ShellKind::Shell,
            available: command_in_path(command),
        })
        .collect()
}

fn detect_ai_agent_profiles() -> Vec<ShellProfile> {
    let agents = [
        ("claude-code", "Claude Code", "claude"),
        ("gemini-cli", "Gemini CLI", "gemini"),
        ("codex-cli", "ChatGPT / Codex CLI", "codex"),
    ];

    agents
        .into_iter()
        .map(|(id, label, bin)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command: bin.to_string(),
            args: Vec::new(),
            kind: ShellKind::AiAgent,
            available: command_in_path(bin),
        })
        .collect()
}

fn command_in_path(binary: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join(binary);
        candidate.is_file() || has_windows_exe_variant(&dir, binary)
    })
}

#[cfg(windows)]
fn has_windows_exe_variant(dir: &Path, binary: &str) -> bool {
    dir.join(format!("{binary}.exe")).is_file() || dir.join(format!("{binary}.cmd")).is_file()
}

#[cfg(not(windows))]
fn has_windows_exe_variant(_dir: &Path, _binary: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_shell_and_ai_agent_profiles() {
        let profiles = detect_profiles();
        assert!(profiles.iter().any(|p| p.kind == ShellKind::Shell));
        assert!(profiles.iter().any(|p| p.id == "claude-code"));
        assert!(profiles.iter().any(|p| p.id == "gemini-cli"));
        assert!(profiles.iter().any(|p| p.id == "codex-cli"));
    }
}
