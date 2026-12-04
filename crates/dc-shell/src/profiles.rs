//! Cross-platform shell and AI CLI agent profile discovery (`crates/dc-shell`).
//!
//! Uses strict compile-time `#[cfg(unix)]` / `#[cfg(windows)]` partitioning
//! per `.agents/rules/rust-guidelines.md`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Category of an executable shell or CLI agent profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShellKind {
    Shell,
    AiAgent,
}

/// Discovered or user-defined shell / AI CLI profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellProfile {
    pub id: String,
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    pub kind: ShellKind,
    pub available: bool,
    #[serde(default)]
    pub custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
}

/// Specification for a user-configured custom shell or AI CLI profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomProfileSpec {
    pub id: String,
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub kind: ShellKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
}

/// Detects available local shells and AI CLI agents (`claude`, `gemini`, `codex`, `gh copilot`).
pub fn detect_profiles() -> Vec<ShellProfile> {
    let mut profiles = detect_platform_shells();
    profiles.extend(detect_ai_agent_profiles());
    profiles
}

/// Detects built-in profiles and merges user-defined custom CLI profiles.
///
/// If a custom profile shares an `id` with a built-in profile, the custom definition
/// replaces the built-in entry in place; otherwise it is appended.
pub fn detect_profiles_with_custom(custom: &[CustomProfileSpec]) -> Vec<ShellProfile> {
    let mut profiles = detect_profiles();
    for spec in custom {
        let trimmed_id = spec.id.trim();
        let trimmed_cmd = spec.command.trim();
        if trimmed_id.is_empty() || trimmed_cmd.is_empty() {
            continue;
        }
        let profile = ShellProfile {
            id: trimmed_id.to_string(),
            label: if spec.label.trim().is_empty() {
                trimmed_id.to_string()
            } else {
                spec.label.trim().to_string()
            },
            command: trimmed_cmd.to_string(),
            args: spec.args.clone(),
            kind: spec.kind,
            available: command_exists(trimmed_cmd),
            custom: true,
            env: spec.env.clone(),
        };
        if let Some(existing) = profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            profiles.push(profile);
        }
    }
    profiles
}

/// Returns the preferred default local shell profile for the current OS.
pub fn default_shell_profile() -> ShellProfile {
    let shells = detect_platform_shells();
    default_shell_from_candidates(&shells)
}

#[cfg(unix)]
fn default_shell_from_candidates(shells: &[ShellProfile]) -> ShellProfile {
    if let Ok(env_shell) = std::env::var("SHELL") {
        let trimmed = env_shell.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            if let Some(matching) = shells.iter().find(|p| p.command == trimmed && p.available) {
                return matching.clone();
            }
            let name = Path::new(trimmed)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("shell");
            return ShellProfile {
                id: name.to_string(),
                label: format!("{name} (Local)"),
                command: trimmed.to_string(),
                args: vec!["-l".to_string()],
                kind: ShellKind::Shell,
                available: true,
                custom: false,
                env: None,
            };
        }
    }

    shells
        .iter()
        .find(|p| p.available)
        .cloned()
        .unwrap_or_else(|| ShellProfile {
            id: "sh".to_string(),
            label: "POSIX sh".to_string(),
            command: "/bin/sh".to_string(),
            args: Vec::new(),
            kind: ShellKind::Shell,
            available: Path::new("/bin/sh").is_file(),
            custom: false,
            env: None,
        })
}

#[cfg(windows)]
fn default_shell_from_candidates(shells: &[ShellProfile]) -> ShellProfile {
    shells
        .iter()
        .find(|p| p.available)
        .cloned()
        .unwrap_or_else(|| ShellProfile {
            id: "cmd".to_string(),
            label: "Command Prompt".to_string(),
            command: "cmd.exe".to_string(),
            args: Vec::new(),
            kind: ShellKind::Shell,
            available: true,
            custom: false,
            env: None,
        })
}

/// Resolves the command, arguments, and effective profile ID for a spawn request.
pub fn resolve_spawn_command(
    profile_id: Option<&str>,
    explicit_command: Option<&str>,
    explicit_args: &[String],
) -> (String, String, Vec<String>) {
    if let Some(cmd) = explicit_command.map(str::trim).filter(|c| !c.is_empty()) {
        let resolved_id = profile_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .unwrap_or("custom")
            .to_string();
        return (resolved_id, cmd.to_string(), explicit_args.to_vec());
    }

    if let Some(pid) = profile_id.map(str::trim).filter(|id| !id.is_empty()) {
        let profiles = detect_profiles();
        if let Some(found) = profiles.into_iter().find(|p| p.id == pid) {
            let args = if explicit_args.is_empty() {
                found.args
            } else {
                explicit_args.to_vec()
            };
            return (found.id, found.command, args);
        }
    }

    let fallback = default_shell_profile();
    let args = if explicit_args.is_empty() {
        fallback.args
    } else {
        explicit_args.to_vec()
    };
    (fallback.id, fallback.command, args)
}

#[cfg(unix)]
fn detect_platform_shells() -> Vec<ShellProfile> {
    let fish_cmd = resolve_unix_binary(
        "fish",
        &[
            "/opt/homebrew/bin/fish",
            "/usr/local/bin/fish",
            "/usr/bin/fish",
        ],
    );
    let fish_available = fish_cmd.is_some();

    let candidates: [(&str, &str, String, Vec<String>, bool); 4] = [
        (
            "zsh",
            "Zsh (Local)",
            "/bin/zsh".to_string(),
            vec!["-l".to_string()],
            Path::new("/bin/zsh").is_file(),
        ),
        (
            "bash",
            "Bash",
            "/bin/bash".to_string(),
            vec!["-l".to_string()],
            Path::new("/bin/bash").is_file(),
        ),
        (
            "fish",
            "Fish",
            fish_cmd
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "fish".to_string()),
            vec!["-l".to_string()],
            fish_available,
        ),
        (
            "sh",
            "POSIX sh",
            "/bin/sh".to_string(),
            Vec::new(),
            Path::new("/bin/sh").is_file(),
        ),
    ];

    candidates
        .into_iter()
        .map(|(id, label, command, args, available)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command,
            args,
            kind: ShellKind::Shell,
            available,
            custom: false,
            env: None,
        })
        .collect()
}

#[cfg(unix)]
fn resolve_unix_binary(name: &str, known_paths: &[&str]) -> Option<PathBuf> {
    for path in known_paths {
        let candidate = Path::new(path);
        if candidate.is_file() {
            return Some(candidate.to_path_buf());
        }
    }
    find_in_path(name)
}

#[cfg(windows)]
fn detect_platform_shells() -> Vec<ShellProfile> {
    let git_bash = resolve_windows_git_bash();
    let git_bash_available = git_bash.is_some();

    let candidates: [(&str, &str, String, Vec<String>, bool); 4] = [
        (
            "pwsh",
            "PowerShell 7",
            "pwsh.exe".to_string(),
            vec!["-NoLogo".to_string()],
            command_in_path("pwsh.exe"),
        ),
        (
            "powershell",
            "Windows PowerShell",
            "powershell.exe".to_string(),
            vec!["-NoLogo".to_string()],
            command_in_path("powershell.exe"),
        ),
        (
            "cmd",
            "Command Prompt",
            "cmd.exe".to_string(),
            Vec::new(),
            command_in_path("cmd.exe"),
        ),
        (
            "git-bash",
            "Git Bash",
            git_bash
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "bash.exe".to_string()),
            vec!["--login".to_string(), "-i".to_string()],
            git_bash_available,
        ),
    ];

    candidates
        .into_iter()
        .map(|(id, label, command, args, available)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command,
            args,
            kind: ShellKind::Shell,
            available,
            custom: false,
            env: None,
        })
        .collect()
}

#[cfg(windows)]
fn resolve_windows_git_bash() -> Option<PathBuf> {
    let env_roots = ["ProgramFiles", "ProgramFiles(x86)"];
    for key in env_roots {
        if let Ok(root) = std::env::var(key) {
            let candidate = PathBuf::from(root).join("Git").join("bin").join("bash.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_in_path("bash.exe")
}

fn detect_ai_agent_profiles() -> Vec<ShellProfile> {
    let agents: [(&str, &str, &str, Vec<&str>); 4] = [
        ("claude-code", "Claude Code", "claude", Vec::new()),
        ("gemini-cli", "Gemini CLI", "gemini", Vec::new()),
        ("codex-cli", "ChatGPT / Codex CLI", "codex", Vec::new()),
        ("gh-copilot", "GitHub Copilot CLI", "gh", vec!["copilot"]),
    ];

    agents
        .into_iter()
        .map(|(id, label, bin, args)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command: bin.to_string(),
            args: args.into_iter().map(str::to_string).collect(),
            kind: ShellKind::AiAgent,
            available: command_in_path(bin),
            custom: false,
            env: None,
        })
        .collect()
}

/// Checks whether a command exists either as a direct file path or on `PATH`.
pub fn command_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 {
        return path.is_file();
    }
    command_in_path(command)
}

fn command_in_path(binary: &str) -> bool {
    find_in_path(binary).is_some()
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
        if let Some(variant) = find_windows_exe_variant(&dir, binary) {
            return Some(variant);
        }
    }
    None
}

#[cfg(windows)]
fn find_windows_exe_variant(dir: &Path, binary: &str) -> Option<PathBuf> {
    for ext in ["exe", "cmd", "bat"] {
        let candidate = dir.join(format!("{binary}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(windows))]
fn find_windows_exe_variant(_dir: &Path, _binary: &str) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_shell_and_all_ai_agent_profiles() {
        let profiles = detect_profiles();
        assert!(profiles.iter().any(|p| p.kind == ShellKind::Shell));
        assert!(profiles.iter().any(|p| p.id == "claude-code"));
        assert!(profiles.iter().any(|p| p.id == "gemini-cli"));
        assert!(profiles.iter().any(|p| p.id == "codex-cli"));
        let copilot = profiles
            .iter()
            .find(|p| p.id == "gh-copilot")
            .expect("gh-copilot profile");
        assert_eq!(copilot.command, "gh");
        assert_eq!(copilot.args, vec!["copilot"]);
        assert_eq!(copilot.kind, ShellKind::AiAgent);
    }

    #[cfg(unix)]
    #[test]
    fn unix_includes_zsh_bash_fish_and_sh() {
        let profiles = detect_profiles();
        let ids: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
        assert!(ids.contains(&"zsh"));
        assert!(ids.contains(&"bash"));
        assert!(ids.contains(&"fish"));
        assert!(ids.contains(&"sh"));
    }

    #[test]
    fn merges_and_overrides_custom_cli_profiles() {
        let mut custom_env = BTreeMap::new();
        custom_env.insert("DC_AGENT_MODE".to_string(), "1".to_string());

        let specs = vec![
            CustomProfileSpec {
                id: "aider-cli".to_string(),
                label: "Aider CLI".to_string(),
                command: "aider".to_string(),
                args: vec!["--model".to_string(), "sonnet".to_string()],
                kind: ShellKind::AiAgent,
                env: Some(custom_env),
            },
            CustomProfileSpec {
                id: "claude-code".to_string(),
                label: "Claude Code (Custom)".to_string(),
                command: "claude".to_string(),
                args: vec!["--verbose".to_string()],
                kind: ShellKind::AiAgent,
                env: None,
            },
            CustomProfileSpec {
                id: "   ".to_string(),
                label: "Ignored Empty".to_string(),
                command: "noop".to_string(),
                args: Vec::new(),
                kind: ShellKind::Shell,
                env: None,
            },
        ];

        let profiles = detect_profiles_with_custom(&specs);
        let aider = profiles
            .iter()
            .find(|p| p.id == "aider-cli")
            .expect("custom aider profile");
        assert!(aider.custom);
        assert_eq!(aider.args, vec!["--model", "sonnet"]);

        let claude = profiles
            .iter()
            .find(|p| p.id == "claude-code")
            .expect("overridden claude profile");
        assert!(claude.custom);
        assert_eq!(claude.label, "Claude Code (Custom)");
        assert_eq!(claude.args, vec!["--verbose"]);
    }

    #[test]
    fn resolves_explicit_and_default_spawn_commands() {
        let (id, cmd, args) = resolve_spawn_command(
            Some("custom-run"),
            Some("/bin/echo"),
            &["hello".to_string()],
        );
        assert_eq!(id, "custom-run");
        assert_eq!(cmd, "/bin/echo");
        assert_eq!(args, vec!["hello"]);

        let default_profile = default_shell_profile();
        assert!(!default_profile.command.is_empty());
        assert_eq!(default_profile.kind, ShellKind::Shell);
    }
}
