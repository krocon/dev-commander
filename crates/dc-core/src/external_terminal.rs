use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const EXTERNAL_TERMINAL_CONFIG_FILE_NAME: &str = "external-terminal.json";

/// Detected or custom external OS terminal emulator profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTerminalProfile {
    pub id: String,
    pub name: String,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub is_custom: bool,
}

/// Persistent configuration for `Open in External Terminal` and per-project default directories.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExternalTerminalConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_profile_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_command: Option<String>,
    pub custom_args: Vec<String>,
    pub project_default_dirs: BTreeMap<String, String>,
}

/// Pure, testable command specification to spawn an external OS terminal in `working_dir`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTerminalCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub working_dir: String,
    pub profile_id: String,
}

/// Detects available external OS terminal emulators for the active target operating system.
pub fn detect_external_terminals() -> Vec<ExternalTerminalProfile> {
    platform_detect_external_terminals()
}

#[cfg(target_os = "macos")]
fn platform_detect_external_terminals() -> Vec<ExternalTerminalProfile> {
    let candidates = [
        (
            "macos-terminal",
            "Terminal.app",
            "Terminal",
            &[
                "/System/Applications/Utilities/Terminal.app",
                "/Applications/Utilities/Terminal.app",
            ][..],
            None,
        ),
        (
            "iterm2",
            "iTerm2",
            "iTerm",
            &["/Applications/iTerm.app"][..],
            None,
        ),
        (
            "warp",
            "Warp",
            "Warp",
            &["/Applications/Warp.app"][..],
            None,
        ),
        (
            "ghostty",
            "Ghostty",
            "Ghostty",
            &["/Applications/Ghostty.app"][..],
            Some("ghostty"),
        ),
        (
            "wezterm",
            "WezTerm",
            "WezTerm",
            &["/Applications/WezTerm.app"][..],
            Some("wezterm"),
        ),
        (
            "alacritty",
            "Alacritty",
            "Alacritty",
            &["/Applications/Alacritty.app"][..],
            Some("alacritty"),
        ),
        (
            "kitty",
            "Kitty",
            "kitty",
            &["/Applications/kitty.app"][..],
            Some("kitty"),
        ),
    ];

    candidates
        .into_iter()
        .map(|(id, name, app_name, app_paths, bin_name)| {
            let found_app =
                app_paths.iter().any(|p| Path::new(p).exists()) || user_macos_app_exists(app_name);
            let found_bin = bin_name.is_some_and(executable_in_path);
            ExternalTerminalProfile {
                id: id.to_string(),
                name: name.to_string(),
                executable: app_name.to_string(),
                args: Vec::new(),
                available: found_app || found_bin,
                is_custom: false,
            }
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn user_macos_app_exists(app_name: &str) -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    Path::new(&home)
        .join("Applications")
        .join(format!("{app_name}.app"))
        .exists()
}

#[cfg(target_os = "linux")]
fn platform_detect_external_terminals() -> Vec<ExternalTerminalProfile> {
    let candidates = [
        (
            "x-terminal-emulator",
            "System Terminal (x-terminal-emulator)",
            "x-terminal-emulator",
        ),
        ("gnome-terminal", "GNOME Terminal", "gnome-terminal"),
        ("konsole", "Konsole", "konsole"),
        ("alacritty", "Alacritty", "alacritty"),
        ("kitty", "Kitty", "kitty"),
        ("wezterm", "WezTerm", "wezterm"),
        ("xfce4-terminal", "Xfce Terminal", "xfce4-terminal"),
    ];

    candidates
        .into_iter()
        .map(|(id, name, exe)| ExternalTerminalProfile {
            id: id.to_string(),
            name: name.to_string(),
            executable: exe.to_string(),
            args: Vec::new(),
            available: executable_in_path(exe),
            is_custom: false,
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn platform_detect_external_terminals() -> Vec<ExternalTerminalProfile> {
    let candidates = [
        ("windows-terminal", "Windows Terminal", "wt.exe"),
        ("pwsh", "PowerShell 7 (pwsh)", "pwsh.exe"),
        ("powershell", "Windows PowerShell", "powershell.exe"),
        ("cmd", "Command Prompt (cmd)", "cmd.exe"),
    ];

    candidates
        .into_iter()
        .map(|(id, name, exe)| ExternalTerminalProfile {
            id: id.to_string(),
            name: name.to_string(),
            executable: exe.to_string(),
            args: Vec::new(),
            available: executable_in_path(exe),
            is_custom: false,
        })
        .collect()
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn platform_detect_external_terminals() -> Vec<ExternalTerminalProfile> {
    Vec::new()
}

fn executable_in_path(binary: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(binary).is_file())
}

/// Builds a deterministic OS launch command specification for `profile` targeting `working_dir`.
pub fn build_external_terminal_command(
    profile: &ExternalTerminalProfile,
    working_dir: &Path,
) -> ExternalTerminalCommandSpec {
    let dir_str = working_dir.to_string_lossy().into_owned();

    if profile.is_custom {
        let mut args: Vec<String> = profile
            .args
            .iter()
            .map(|arg| arg.replace("{dir}", &dir_str))
            .collect();
        if args.is_empty() && !profile.executable.is_empty() {
            args.push(dir_str.clone());
        }
        return ExternalTerminalCommandSpec {
            program: profile.executable.clone(),
            args,
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        };
    }

    match profile.id.as_str() {
        "macos-terminal" | "iterm2" | "warp" | "ghostty" => ExternalTerminalCommandSpec {
            program: "open".to_string(),
            args: vec![
                "-a".to_string(),
                profile.executable.clone(),
                "--".to_string(),
                dir_str.clone(),
            ],
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        },
        "gnome-terminal" | "xfce4-terminal" => ExternalTerminalCommandSpec {
            program: profile.executable.clone(),
            args: vec![format!("--working-directory={dir_str}")],
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        },
        "konsole" => ExternalTerminalCommandSpec {
            program: profile.executable.clone(),
            args: vec!["--workdir".to_string(), dir_str.clone()],
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        },
        "alacritty" => {
            if is_macos_app_executable(&profile.executable) {
                ExternalTerminalCommandSpec {
                    program: "open".to_string(),
                    args: vec![
                        "-a".to_string(),
                        profile.executable.clone(),
                        "--args".to_string(),
                        "--working-directory".to_string(),
                        dir_str.clone(),
                    ],
                    working_dir: dir_str,
                    profile_id: profile.id.clone(),
                }
            } else {
                ExternalTerminalCommandSpec {
                    program: profile.executable.clone(),
                    args: vec!["--working-directory".to_string(), dir_str.clone()],
                    working_dir: dir_str,
                    profile_id: profile.id.clone(),
                }
            }
        }
        "kitty" => {
            if is_macos_app_executable(&profile.executable) {
                ExternalTerminalCommandSpec {
                    program: "open".to_string(),
                    args: vec![
                        "-a".to_string(),
                        profile.executable.clone(),
                        "--args".to_string(),
                        "--directory".to_string(),
                        dir_str.clone(),
                    ],
                    working_dir: dir_str,
                    profile_id: profile.id.clone(),
                }
            } else {
                ExternalTerminalCommandSpec {
                    program: profile.executable.clone(),
                    args: vec!["--directory".to_string(), dir_str.clone()],
                    working_dir: dir_str,
                    profile_id: profile.id.clone(),
                }
            }
        }
        "wezterm" => {
            if is_macos_app_executable(&profile.executable) {
                ExternalTerminalCommandSpec {
                    program: "open".to_string(),
                    args: vec![
                        "-a".to_string(),
                        profile.executable.clone(),
                        "--args".to_string(),
                        "start".to_string(),
                        "--cwd".to_string(),
                        dir_str.clone(),
                    ],
                    working_dir: dir_str,
                    profile_id: profile.id.clone(),
                }
            } else {
                ExternalTerminalCommandSpec {
                    program: profile.executable.clone(),
                    args: vec!["start".to_string(), "--cwd".to_string(), dir_str.clone()],
                    working_dir: dir_str,
                    profile_id: profile.id.clone(),
                }
            }
        }
        "x-terminal-emulator" => ExternalTerminalCommandSpec {
            program: profile.executable.clone(),
            args: Vec::new(),
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        },
        "windows-terminal" => ExternalTerminalCommandSpec {
            program: profile.executable.clone(),
            args: vec!["-d".to_string(), dir_str.clone()],
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        },
        "pwsh" | "powershell" => {
            // Never pass untrusted working directory paths into `-Command`: spawn with
            // `Command::current_dir(&spec.working_dir)` instead to prevent shell injection
            // via ASCII or Unicode curly single quotes.
            ExternalTerminalCommandSpec {
                program: profile.executable.clone(),
                args: vec!["-NoExit".to_string()],
                working_dir: dir_str,
                profile_id: profile.id.clone(),
            }
        }
        "cmd" => {
            // Never concatenate `cd /d <dir>` into `cmd.exe /K`: metacharacters like `&`, `|`,
            // or `%VAR%` would execute arbitrary commands. Callers set `Command::current_dir`.
            ExternalTerminalCommandSpec {
                program: profile.executable.clone(),
                args: vec!["/K".to_string()],
                working_dir: dir_str,
                profile_id: profile.id.clone(),
            }
        }
        _ => ExternalTerminalCommandSpec {
            program: profile.executable.clone(),
            args: profile
                .args
                .iter()
                .map(|arg| arg.replace("{dir}", &dir_str))
                .collect(),
            working_dir: dir_str,
            profile_id: profile.id.clone(),
        },
    }
}

fn is_macos_app_executable(exe: &str) -> bool {
    let trimmed = exe.trim();
    if trimmed.ends_with(".app") {
        return true;
    }
    if cfg!(target_os = "macos")
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "terminal" | "iterm" | "warp" | "ghostty" | "wezterm" | "alacritty" | "kitty"
        )
    {
        return true;
    }
    trimmed.chars().next().is_some_and(char::is_uppercase)
}

/// Loads `ExternalTerminalConfig` from `config_dir/external-terminal.json`.
pub fn load_external_terminal_config(config_dir: &Path) -> DcResult<ExternalTerminalConfig> {
    let path = config_dir.join(EXTERNAL_TERMINAL_CONFIG_FILE_NAME);
    Ok(read_json_optional::<ExternalTerminalConfig>(&path)?.unwrap_or_default())
}

/// Persists `ExternalTerminalConfig` atomically to `config_dir/external-terminal.json`.
pub fn save_external_terminal_config(
    config_dir: &Path,
    config: &ExternalTerminalConfig,
) -> DcResult<()> {
    let path = config_dir.join(EXTERNAL_TERMINAL_CONFIG_FILE_NAME);
    atomic_write_json(&path, config)
}

/// Sets a project-specific default directory for `Open in External Terminal`.
pub fn set_default_terminal_dir(
    config_dir: &Path,
    project_root: &Path,
    dir: &Path,
) -> DcResult<ExternalTerminalConfig> {
    let project_key = normalize_dir_key(project_root)?;
    let dir_val = normalize_dir_key(dir)?;

    let mut config = load_external_terminal_config(config_dir)?;
    config.project_default_dirs.insert(project_key, dir_val);
    save_external_terminal_config(config_dir, &config)?;
    Ok(config)
}

/// Resets (removes) the project-specific default directory for `Open in External Terminal`.
pub fn reset_default_terminal_dir(
    config_dir: &Path,
    project_root: &Path,
) -> DcResult<ExternalTerminalConfig> {
    let project_key = normalize_dir_key(project_root)?;

    let mut config = load_external_terminal_config(config_dir)?;
    config.project_default_dirs.remove(&project_key);
    save_external_terminal_config(config_dir, &config)?;
    Ok(config)
}

/// Resolves the target working directory (using parent directory when a file path is provided)
/// and builds the launch spec for the requested (or default available) external terminal profile.
pub fn resolve_external_terminal_launch(
    target_path: &Path,
    profile_id: Option<&str>,
    config_dir: &Path,
) -> DcResult<ExternalTerminalCommandSpec> {
    let working_dir = if target_path.is_dir() {
        target_path.to_path_buf()
    } else if target_path.is_file() {
        target_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| target_path.to_path_buf())
    } else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!(
                "External terminal directory does not exist: {}",
                target_path.display()
            ),
        ));
    };

    let config = load_external_terminal_config(config_dir).unwrap_or_default();
    let detected = detect_external_terminals();
    let requested_id = profile_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or(config.selected_profile_id.as_deref());

    let profile = if let Some(custom_exe) = config
        .custom_command
        .as_deref()
        .map(str::trim)
        .filter(|exe| !exe.is_empty())
        && requested_id.is_none_or(|id| id == "custom")
    {
        ExternalTerminalProfile {
            id: "custom".to_string(),
            name: "Custom Terminal".to_string(),
            executable: custom_exe.to_string(),
            args: config.custom_args.clone(),
            available: true,
            is_custom: true,
        }
    } else if let Some(id) = requested_id {
        detected
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Unknown external terminal profile '{id}'"),
                )
            })?
    } else {
        detected
            .iter()
            .find(|p| p.available)
            .or_else(|| detected.first())
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    "No external terminal emulator detected on this system",
                )
            })?
    };

    Ok(build_external_terminal_command(&profile, &working_dir))
}

/// Spawns the configured external OS terminal in `target_path` (or its parent directory if it is a
/// file) using argv-only `Command::spawn` without any shell interpolation.
pub fn spawn_external_terminal(
    target_path: &Path,
    profile_id: Option<&str>,
    config_dir: &Path,
) -> DcResult<ExternalTerminalCommandSpec> {
    let spec = resolve_external_terminal_launch(target_path, profile_id, config_dir)?;
    std::process::Command::new(&spec.program)
        .args(&spec.args)
        .current_dir(&spec.working_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Failed to launch external terminal '{}' ({}): {err}",
                    spec.profile_id, spec.program
                ),
            )
        })?;
    Ok(spec)
}

fn normalize_dir_key(path: &Path) -> DcResult<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Directory path must not be empty",
        ));
    }
    Ok(trimmed.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn detects_platform_terminals_without_panicking() {
        let profiles = detect_external_terminals();
        #[cfg(target_os = "macos")]
        {
            assert!(profiles.iter().any(|p| p.id == "macos-terminal"));
            assert!(profiles.iter().any(|p| p.id == "iterm2"));
            assert!(profiles.iter().any(|p| p.id == "ghostty"));
        }
        #[cfg(target_os = "linux")]
        {
            assert!(profiles.iter().any(|p| p.id == "gnome-terminal"));
            assert!(profiles.iter().any(|p| p.id == "konsole"));
        }
        #[cfg(target_os = "windows")]
        {
            assert!(profiles.iter().any(|p| p.id == "windows-terminal"));
            assert!(profiles.iter().any(|p| p.id == "pwsh"));
        }
    }

    #[test]
    fn builds_command_specs_for_macos_linux_windows_and_custom_profiles() {
        let work_dir = Path::new("/workspace/dev-commander/apps/ide");

        let mac_term = ExternalTerminalProfile {
            id: "macos-terminal".to_string(),
            name: "Terminal.app".to_string(),
            executable: "Terminal".to_string(),
            args: Vec::new(),
            available: true,
            is_custom: false,
        };
        let mac_spec = build_external_terminal_command(&mac_term, work_dir);
        assert_eq!(mac_spec.program, "open");
        assert_eq!(
            mac_spec.args,
            vec!["-a", "Terminal", "--", "/workspace/dev-commander/apps/ide"]
        );

        let gnome = ExternalTerminalProfile {
            id: "gnome-terminal".to_string(),
            name: "GNOME Terminal".to_string(),
            executable: "gnome-terminal".to_string(),
            args: Vec::new(),
            available: true,
            is_custom: false,
        };
        let gnome_spec = build_external_terminal_command(&gnome, work_dir);
        assert_eq!(gnome_spec.program, "gnome-terminal");
        assert_eq!(
            gnome_spec.args,
            vec!["--working-directory=/workspace/dev-commander/apps/ide"]
        );

        let wt = ExternalTerminalProfile {
            id: "windows-terminal".to_string(),
            name: "Windows Terminal".to_string(),
            executable: "wt.exe".to_string(),
            args: Vec::new(),
            available: true,
            is_custom: false,
        };
        let wt_spec = build_external_terminal_command(&wt, work_dir);
        assert_eq!(wt_spec.program, "wt.exe");
        assert_eq!(
            wt_spec.args,
            vec!["-d", "/workspace/dev-commander/apps/ide"]
        );

        let custom = ExternalTerminalProfile {
            id: "custom".to_string(),
            name: "Custom Term".to_string(),
            executable: "/usr/local/bin/my-term".to_string(),
            args: vec!["--cwd".to_string(), "{dir}".to_string()],
            available: true,
            is_custom: true,
        };
        let custom_spec = build_external_terminal_command(&custom, work_dir);
        assert_eq!(custom_spec.program, "/usr/local/bin/my-term");
        assert_eq!(
            custom_spec.args,
            vec!["--cwd", "/workspace/dev-commander/apps/ide"]
        );
    }

    #[test]
    fn persists_sets_and_resets_default_terminal_directory() {
        let config_dir = TempDir::new().expect("config dir");
        let project = Path::new("/workspace/dev-commander");
        let subdir = Path::new("/workspace/dev-commander/apps/ide");

        let updated =
            set_default_terminal_dir(config_dir.path(), project, subdir).expect("set default dir");
        assert_eq!(
            updated
                .project_default_dirs
                .get("/workspace/dev-commander")
                .map(String::as_str),
            Some("/workspace/dev-commander/apps/ide")
        );

        let reloaded = load_external_terminal_config(config_dir.path()).expect("reload config");
        assert_eq!(reloaded, updated);

        let after_reset =
            reset_default_terminal_dir(config_dir.path(), project).expect("reset default dir");
        assert!(after_reset.project_default_dirs.is_empty());
    }

    #[test]
    fn prevents_shell_injection_in_cmd_powershell_and_leading_dash_dirs() {
        let evil_dir = Path::new("/tmp/-evil & calc.exe | 'test'\u{2019}; whoami");

        let cmd_profile = ExternalTerminalProfile {
            id: "cmd".to_string(),
            name: "Command Prompt".to_string(),
            executable: "cmd.exe".to_string(),
            args: Vec::new(),
            available: true,
            is_custom: false,
        };
        let cmd_spec = build_external_terminal_command(&cmd_profile, evil_dir);
        assert_eq!(cmd_spec.program, "cmd.exe");
        assert_eq!(cmd_spec.args, vec!["/K"]);
        assert_eq!(cmd_spec.working_dir, evil_dir.to_string_lossy());

        let pwsh_profile = ExternalTerminalProfile {
            id: "pwsh".to_string(),
            name: "PowerShell 7".to_string(),
            executable: "pwsh.exe".to_string(),
            args: Vec::new(),
            available: true,
            is_custom: false,
        };
        let pwsh_spec = build_external_terminal_command(&pwsh_profile, evil_dir);
        assert_eq!(pwsh_spec.args, vec!["-NoExit"]);
        assert!(
            !pwsh_spec
                .args
                .iter()
                .any(|a| a.contains("Set-Location") || a.contains("whoami"))
        );

        let mac_term = ExternalTerminalProfile {
            id: "macos-terminal".to_string(),
            name: "Terminal.app".to_string(),
            executable: "Terminal".to_string(),
            args: Vec::new(),
            available: true,
            is_custom: false,
        };
        let mac_spec = build_external_terminal_command(&mac_term, evil_dir);
        assert_eq!(mac_spec.args[0], "-a");
        assert_eq!(mac_spec.args[2], "--");
    }

    #[test]
    fn resolves_external_terminal_for_file_parent_and_rejects_missing_path() {
        let dir = TempDir::new().expect("temp dir");
        let cfg = TempDir::new().expect("cfg dir");
        let file = dir.path().join("hello.ts");
        std::fs::write(&file, "export const x = 1;\n").expect("write file");

        let spec = resolve_external_terminal_launch(&file, None, cfg.path())
            .expect("resolve launch for file");
        assert_eq!(spec.working_dir, dir.path().to_string_lossy());
        assert!(!spec.program.is_empty());

        let missing = dir.path().join("does-not-exist-subdir");
        let err = resolve_external_terminal_launch(&missing, None, cfg.path())
            .expect_err("missing path must fail");
        assert_eq!(err.code, DcErrorCode::NotFound);
    }
}
