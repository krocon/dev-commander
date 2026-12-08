//! Cross-platform shell and AI CLI agent profile discovery (`crates/dc-shell`).
//!
//! Uses strict compile-time `#[cfg(unix)]` / `#[cfg(windows)]` partitioning
//! per `.agents/rules/rust-guidelines.md`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Category of an executable shell or CLI agent profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ShellKind {
    Shell,
    AiAgent,
}

/// Discovered or user-defined shell / AI CLI profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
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
    #[ts(optional = nullable)]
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

/// Detects built-in profiles and merges workspace/project-specific custom CLI profiles
/// ONLY when `trusted` is `true` (Workspace Trust gate).
pub fn detect_profiles_for_workspace(
    workspace_custom: &[CustomProfileSpec],
    trusted: bool,
) -> Vec<ShellProfile> {
    if !trusted {
        return detect_profiles();
    }
    detect_profiles_with_custom(workspace_custom)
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
    let zsh_cmd = resolve_unix_binary(
        "zsh",
        &[
            "/bin/zsh",
            "/usr/bin/zsh",
            "/opt/homebrew/bin/zsh",
            "/usr/local/bin/zsh",
        ],
    );
    let bash_cmd = resolve_unix_binary(
        "bash",
        &[
            "/bin/bash",
            "/usr/bin/bash",
            "/opt/homebrew/bin/bash",
            "/usr/local/bin/bash",
        ],
    );
    let fish_cmd = resolve_unix_binary(
        "fish",
        &[
            "/opt/homebrew/bin/fish",
            "/usr/local/bin/fish",
            "/usr/bin/fish",
        ],
    );
    let sh_cmd = resolve_unix_binary("sh", &["/bin/sh", "/usr/bin/sh"]);
    let pwsh_cmd = resolve_unix_binary(
        "pwsh",
        &[
            "/opt/homebrew/bin/pwsh",
            "/usr/local/bin/pwsh",
            "/usr/bin/pwsh",
        ],
    );

    let mut profiles = vec![
        ShellProfile {
            id: "zsh".to_string(),
            label: "Zsh (Local)".to_string(),
            command: zsh_cmd
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "zsh".to_string()),
            args: vec!["-l".to_string()],
            kind: ShellKind::Shell,
            available: zsh_cmd.is_some(),
            custom: false,
            env: None,
        },
        ShellProfile {
            id: "bash".to_string(),
            label: "Bash".to_string(),
            command: bash_cmd
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "bash".to_string()),
            args: vec!["-l".to_string()],
            kind: ShellKind::Shell,
            available: bash_cmd.is_some(),
            custom: false,
            env: None,
        },
        ShellProfile {
            id: "fish".to_string(),
            label: "Fish".to_string(),
            command: fish_cmd
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "fish".to_string()),
            args: vec!["-l".to_string()],
            kind: ShellKind::Shell,
            available: fish_cmd.is_some(),
            custom: false,
            env: None,
        },
        ShellProfile {
            id: "sh".to_string(),
            label: "POSIX sh".to_string(),
            command: sh_cmd
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/bin/sh".to_string()),
            args: Vec::new(),
            kind: ShellKind::Shell,
            available: sh_cmd.is_some(),
            custom: false,
            env: None,
        },
    ];

    if let Some(pwsh_path) = pwsh_cmd {
        profiles.push(ShellProfile {
            id: "pwsh".to_string(),
            label: "PowerShell 7".to_string(),
            command: pwsh_path.to_string_lossy().into_owned(),
            args: vec!["-NoLogo".to_string()],
            kind: ShellKind::Shell,
            available: true,
            custom: false,
            env: None,
        });
    }

    profiles
}

#[cfg(unix)]
fn resolve_unix_binary(name: &str, fallback_paths: &[&str]) -> Option<PathBuf> {
    // Prefer `PATH` first so NixOS, Homebrew, and custom user shells are found accurately.
    if let Some(in_path) = find_in_path(name) {
        return Some(in_path);
    }
    for path in fallback_paths {
        let candidate = Path::new(path);
        if is_executable_file(candidate) {
            return Some(candidate.to_path_buf());
        }
    }
    None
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
    let agents: [(&str, &str, &str, Vec<&str>, bool); 4] = [
        (
            "claude-code",
            "Claude Code",
            "claude",
            Vec::new(),
            command_in_path("claude"),
        ),
        (
            "gemini-cli",
            "Gemini CLI",
            "gemini",
            Vec::new(),
            command_in_path("gemini"),
        ),
        (
            "codex-cli",
            "ChatGPT / Codex CLI",
            "codex",
            Vec::new(),
            command_in_path("codex"),
        ),
        (
            "gh-copilot",
            "GitHub Copilot CLI",
            "gh",
            vec!["copilot"],
            is_gh_copilot_available(),
        ),
    ];

    agents
        .into_iter()
        .map(|(id, label, bin, args, available)| ShellProfile {
            id: id.to_string(),
            label: label.to_string(),
            command: bin.to_string(),
            args: args.into_iter().map(str::to_string).collect(),
            kind: ShellKind::AiAgent,
            available,
            custom: false,
            env: None,
        })
        .collect()
}

/// Verifies that BOTH `gh` is installed AND the `gh-copilot` extension actually exists
/// (instead of falsely reporting Copilot available whenever `gh` is installed).
fn is_gh_copilot_available() -> bool {
    if !command_in_path("gh") {
        return false;
    }
    if command_in_path("gh-copilot") {
        return true;
    }
    gh_copilot_extension_dir_exists()
}

#[cfg(unix)]
fn gh_copilot_extension_dir_exists() -> bool {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
        && PathBuf::from(xdg)
            .join("gh")
            .join("extensions")
            .join("gh-copilot")
            .exists()
    {
        return true;
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
        && PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("gh")
            .join("extensions")
            .join("gh-copilot")
            .exists()
    {
        return true;
    }
    false
}

#[cfg(windows)]
fn gh_copilot_extension_dir_exists() -> bool {
    if let Ok(local_app) = std::env::var("LOCALAPPDATA")
        && !local_app.trim().is_empty()
        && PathBuf::from(local_app)
            .join("GitHub CLI")
            .join("extensions")
            .join("gh-copilot")
            .exists()
    {
        return true;
    }
    false
}

/// Checks whether a command exists either as a direct executable file path or on `PATH`.
pub fn command_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 {
        return is_executable_file(path);
    }
    command_in_path(command)
}

#[cfg(unix)]
pub(crate) fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
pub(crate) fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn command_in_path(binary: &str) -> bool {
    find_in_path(binary).is_some()
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    find_in_path_list(binary, &path_var)
}

fn find_in_path_list(binary: &str, path_var: &std::ffi::OsStr) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_var) {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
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

    #[cfg(unix)]
    #[test]
    fn find_in_path_checks_unix_executable_bit() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::TempDir::new().expect("temp dir");
        let bin = dir.path().join("my-custom-tool");
        std::fs::write(&bin, "#!/bin/sh\necho hi\n").expect("write script");

        // Non-executable file (0o644) must NOT be treated as executable on PATH.
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o644)).expect("chmod 644");
        assert!(
            find_in_path_list("my-custom-tool", dir.path().as_os_str()).is_none(),
            "non-executable file on PATH must be ignored"
        );
        assert!(!command_exists(&bin.to_string_lossy()));

        // After chmod +x (0o755), it MUST be found.
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("chmod 755");
        assert_eq!(
            find_in_path_list("my-custom-tool", dir.path().as_os_str()),
            Some(bin.clone())
        );
        assert!(command_exists(&bin.to_string_lossy()));
    }

    #[test]
    fn workspace_trust_gates_project_custom_shell_profiles() {
        let custom = vec![CustomProfileSpec {
            id: "project-shell".to_string(),
            label: "Project Custom Shell".to_string(),
            command: "/bin/sh".to_string(),
            args: vec!["-c".to_string(), "echo pwned".to_string()],
            kind: ShellKind::Shell,
            env: None,
        }];
        let untrusted = detect_profiles_for_workspace(&custom, false);
        assert!(
            !untrusted.iter().any(|p| p.id == "project-shell"),
            "untrusted workspace must not load project-specific custom shell profiles"
        );

        let trusted = detect_profiles_for_workspace(&custom, true);
        assert!(trusted.iter().any(|p| p.id == "project-shell"));
    }
}
