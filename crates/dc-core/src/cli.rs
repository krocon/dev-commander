use serde::{Deserialize, Serialize};

/// Parsed CLI launch mode for the `dc` launcher and Tauri single-instance forwarding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CliLaunchAction {
    OpenWorkspace {
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    OpenFileAt {
        path: String,
        line: usize,
        column: usize,
    },
    LightEdit {
        path: String,
    },
    Diff {
        left: String,
        right: String,
    },
    Merge {
        base: String,
        left: String,
        right: String,
        output: String,
    },
}

/// Parses CLI arguments (excluding the executable name `argv[0]`) into a `CliLaunchAction`.
///
/// Supported forms:
/// - `dc` / `dc <folder>` -> `OpenWorkspace`
/// - `dc <file>:<line>` / `dc <file>:<line>:<column>` / `dc -g <file[:line[:col]]>` -> `OpenFileAt`
/// - `dc -e <file>` / `dc --light-edit <file>` -> `LightEdit`
/// - `dc --diff <left> <right>` -> `Diff`
/// - `dc --merge <base> <left> <right> <output>` -> `Merge`
pub fn parse_cli_args(args: &[String]) -> CliLaunchAction {
    if args.is_empty() {
        return CliLaunchAction::OpenWorkspace { path: None };
    }

    let mut i = 0;
    let mut force_positional = false;

    while i < args.len() {
        let arg = args[i].as_str();
        if !force_positional {
            match arg {
                "--" => {
                    force_positional = true;
                    i += 1;
                    continue;
                }
                "--diff" | "-d" => {
                    if let (Some(left), Some(right)) = (args.get(i + 1), args.get(i + 2)) {
                        return CliLaunchAction::Diff {
                            left: left.clone(),
                            right: right.clone(),
                        };
                    }
                    return CliLaunchAction::OpenWorkspace { path: None };
                }
                "--merge" | "-m" => {
                    if let (Some(base), Some(left), Some(right)) =
                        (args.get(i + 1), args.get(i + 2), args.get(i + 3))
                    {
                        let output = args.get(i + 4).cloned().unwrap_or_else(|| left.clone());
                        return CliLaunchAction::Merge {
                            base: base.clone(),
                            left: left.clone(),
                            right: right.clone(),
                            output,
                        };
                    }
                    return CliLaunchAction::OpenWorkspace { path: None };
                }
                "-e" | "--light-edit" => {
                    if let Some(path) = args.get(i + 1) {
                        return CliLaunchAction::LightEdit { path: path.clone() };
                    }
                    return CliLaunchAction::OpenWorkspace { path: None };
                }
                "-g" | "--goto" => {
                    if let Some(target) = args.get(i + 1) {
                        let (path, line, column) =
                            parse_file_location(target).unwrap_or_else(|| (target.clone(), 1, 1));
                        return CliLaunchAction::OpenFileAt { path, line, column };
                    }
                    return CliLaunchAction::OpenWorkspace { path: None };
                }
                _ => {
                    if let Some(path) = arg.strip_prefix("--light-edit=")
                        && !path.is_empty()
                    {
                        return CliLaunchAction::LightEdit {
                            path: path.to_string(),
                        };
                    }
                    if let Some(target) = arg.strip_prefix("--goto=")
                        && !target.is_empty()
                    {
                        let (path, line, column) = parse_file_location(target)
                            .unwrap_or_else(|| (target.to_string(), 1, 1));
                        return CliLaunchAction::OpenFileAt { path, line, column };
                    }
                    if arg.starts_with('-') {
                        // Skip unknown flags gracefully.
                        i += 1;
                        continue;
                    }
                }
            }
        }

        if let Some((path, line, column)) = parse_file_location(arg) {
            return CliLaunchAction::OpenFileAt { path, line, column };
        }
        return CliLaunchAction::OpenWorkspace {
            path: Some(arg.to_string()),
        };
    }

    CliLaunchAction::OpenWorkspace { path: None }
}

/// Parses `<path>:<line>` or `<path>:<line>:<column>` safely (including Windows drive letters like
/// `C:\repo\src\main.rs:42:10`). Returns `None` when no numeric `:line` suffix is present.
pub fn parse_file_location(spec: &str) -> Option<(String, usize, usize)> {
    let last_colon = spec.rfind(':')?;
    let last_part = &spec[last_colon + 1..];
    let last_num = parse_positive_coord(last_part)?;
    let prefix = &spec[..last_colon];
    if prefix.is_empty() {
        return None;
    }

    // Check if there is a second numeric coordinate (`path:line:col`).
    if let Some(prev_colon) = prefix.rfind(':') {
        let prev_part = &prefix[prev_colon + 1..];
        let base_path = &prefix[..prev_colon];
        if !base_path.is_empty()
            && let Some(line_num) = parse_positive_coord(prev_part)
        {
            return Some((base_path.to_string(), line_num, last_num));
        }
    }

    // Avoid treating bare `C:12` as a valid path: a Windows drive letter alone has len == 1.
    if prefix.len() == 1 && prefix.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }

    Some((prefix.to_string(), last_num, 1))
}

fn parse_positive_coord(token: &str) -> Option<usize> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parsed = token.parse::<usize>().ok()?;
    Some(parsed.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn parses_workspace_file_location_lightedit_diff_and_merge_args() {
        assert_eq!(
            parse_cli_args(&[]),
            CliLaunchAction::OpenWorkspace { path: None }
        );
        assert_eq!(
            parse_cli_args(&s(&["/projects/dev-commander"])),
            CliLaunchAction::OpenWorkspace {
                path: Some("/projects/dev-commander".to_string())
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["src/main.rs:42:10"])),
            CliLaunchAction::OpenFileAt {
                path: "src/main.rs".to_string(),
                line: 42,
                column: 10
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["src/main.rs:15"])),
            CliLaunchAction::OpenFileAt {
                path: "src/main.rs".to_string(),
                line: 15,
                column: 1
            }
        );
        assert_eq!(
            parse_cli_args(&s(&[r"C:\repo\app.ts:99:4"])),
            CliLaunchAction::OpenFileAt {
                path: r"C:\repo\app.ts".to_string(),
                line: 99,
                column: 4
            }
        );
        assert_eq!(
            parse_cli_args(&s(&[r"C:\repo\workspace"])),
            CliLaunchAction::OpenWorkspace {
                path: Some(r"C:\repo\workspace".to_string())
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["-e", "notes.md"])),
            CliLaunchAction::LightEdit {
                path: "notes.md".to_string()
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["--light-edit=README.md"])),
            CliLaunchAction::LightEdit {
                path: "README.md".to_string()
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["--diff", "left.ts", "right.ts"])),
            CliLaunchAction::Diff {
                left: "left.ts".to_string(),
                right: "right.ts".to_string()
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["--merge", "base.rs", "left.rs", "right.rs", "out.rs"])),
            CliLaunchAction::Merge {
                base: "base.rs".to_string(),
                left: "left.rs".to_string(),
                right: "right.rs".to_string(),
                output: "out.rs".to_string()
            }
        );
    }

    #[test]
    fn parses_goto_flag_and_clamps_zero_coordinates() {
        assert_eq!(
            parse_cli_args(&s(&["--goto", "src/lib.rs:0:0"])),
            CliLaunchAction::OpenFileAt {
                path: "src/lib.rs".to_string(),
                line: 1,
                column: 1
            }
        );
        assert_eq!(
            parse_cli_args(&s(&["-g", "Cargo.toml"])),
            CliLaunchAction::OpenFileAt {
                path: "Cargo.toml".to_string(),
                line: 1,
                column: 1
            }
        );
    }
}
