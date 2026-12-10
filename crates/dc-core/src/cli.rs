use crate::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

/// A single positional file target with optional 1-based line and column coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliFileTarget {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}

/// Extension authoring CLI subcommand (`dc ext new|init|build|test|publish|pack`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "subcommand", rename_all = "camelCase")]
pub enum CliExtSubcommand {
    Init {
        name: String,
        template: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        dir: Option<String>,
    },
    New {
        name: String,
        template: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        dir: Option<String>,
    },
    Build {
        source_dir: String,
        release: bool,
    },
    Test {
        source_dir: String,
    },
    Publish {
        source_dir: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_file: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        registry_dir: Option<String>,
    },
    Pack {
        source_dir: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_file: Option<String>,
    },
}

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
    OpenFiles {
        targets: Vec<CliFileTarget>,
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
    Ext(CliExtSubcommand),
    Mcp {
        #[serde(skip_serializing_if = "Option::is_none")]
        lockfile: Option<String>,
    },
    ShowHelp,
    ShowVersion,
}

/// Full structured CLI invocation returned by [`parse_cli_args_strict`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCliInvocation {
    pub action: CliLaunchAction,
    pub wait: bool,
    pub new_window: bool,
    pub print_plan: bool,
}

/// Strictly parses CLI arguments (excluding `argv[0]`), rejecting unknown flags with a clear
/// error and preserving multiple positional file targets (`dc file1.ts:42:5 file2.rs`).
pub fn parse_cli_args_strict(args: &[String]) -> DcResult<ParsedCliInvocation> {
    if args.is_empty() {
        return Ok(ParsedCliInvocation {
            action: CliLaunchAction::OpenWorkspace { path: None },
            wait: false,
            new_window: false,
            print_plan: false,
        });
    }

    // Handle `dc ext init|pack ...` and `dc mcp [--lockfile <PATH>]` subcommands first.
    if args[0] == "ext" {
        return parse_ext_subcommand(&args[1..]);
    }
    if args[0] == "mcp" {
        return parse_mcp_subcommand(&args[1..]);
    }

    let mut wait = false;
    let mut new_window = false;
    let mut print_plan = false;
    let mut force_positional = false;
    let mut explicit_action: Option<CliLaunchAction> = None;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        if !force_positional {
            match arg {
                "--" => {
                    force_positional = true;
                    i += 1;
                    continue;
                }
                "-h" | "--help" => {
                    return Ok(ParsedCliInvocation {
                        action: CliLaunchAction::ShowHelp,
                        wait,
                        new_window,
                        print_plan,
                    });
                }
                "-v" | "--version" => {
                    return Ok(ParsedCliInvocation {
                        action: CliLaunchAction::ShowVersion,
                        wait,
                        new_window,
                        print_plan,
                    });
                }
                "-w" | "--wait" => {
                    wait = true;
                    i += 1;
                    continue;
                }
                "-n" | "--new-window" => {
                    new_window = true;
                    i += 1;
                    continue;
                }
                "--print-plan" => {
                    print_plan = true;
                    i += 1;
                    continue;
                }
                "-d" | "--diff" => {
                    let Some(left) = args.get(i + 1) else {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "--diff requires <left> <right> file or folder arguments",
                        ));
                    };
                    let Some(right) = args.get(i + 2) else {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "--diff requires two paths: --diff <left> <right>",
                        ));
                    };
                    explicit_action = Some(CliLaunchAction::Diff {
                        left: left.clone(),
                        right: right.clone(),
                    });
                    i += 3;
                    continue;
                }
                "-m" | "--merge" => {
                    let (Some(base), Some(left), Some(right)) =
                        (args.get(i + 1), args.get(i + 2), args.get(i + 3))
                    else {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "--merge requires <base> <left> <right> [-o <output>]",
                        ));
                    };
                    let mut next_idx = i + 4;
                    let output = if let Some(opt) = args.get(next_idx) {
                        if opt == "-o" || opt == "--output" {
                            let Some(out) = args.get(next_idx + 1) else {
                                return Err(DcError::new(
                                    DcErrorCode::InvalidInput,
                                    "--output requires a file path",
                                ));
                            };
                            next_idx += 2;
                            out.clone()
                        } else if let Some(out) = opt.strip_prefix("--output=") {
                            if out.is_empty() {
                                return Err(DcError::new(
                                    DcErrorCode::InvalidInput,
                                    "--output= requires a non-empty file path",
                                ));
                            }
                            next_idx += 1;
                            out.to_string()
                        } else if !opt.starts_with('-') {
                            next_idx += 1;
                            opt.clone()
                        } else {
                            left.clone()
                        }
                    } else {
                        left.clone()
                    };
                    explicit_action = Some(CliLaunchAction::Merge {
                        base: base.clone(),
                        left: left.clone(),
                        right: right.clone(),
                        output,
                    });
                    i = next_idx;
                    continue;
                }
                "-e" | "--light-edit" => {
                    let Some(path) = args.get(i + 1) else {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "--light-edit requires a file path",
                        ));
                    };
                    explicit_action = Some(CliLaunchAction::LightEdit { path: path.clone() });
                    i += 2;
                    continue;
                }
                "-g" | "--goto" => {
                    let Some(target) = args.get(i + 1) else {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "--goto requires <file[:line[:col]]>",
                        ));
                    };
                    let (path, line, column) =
                        parse_file_location(target).unwrap_or_else(|| (target.clone(), 1, 1));
                    explicit_action = Some(CliLaunchAction::OpenFileAt { path, line, column });
                    i += 2;
                    continue;
                }
                _ => {
                    if let Some(path) = arg.strip_prefix("--light-edit=") {
                        if path.is_empty() {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--light-edit= requires a non-empty file path",
                            ));
                        }
                        explicit_action = Some(CliLaunchAction::LightEdit {
                            path: path.to_string(),
                        });
                        i += 1;
                        continue;
                    }
                    if let Some(target) = arg.strip_prefix("--goto=") {
                        if target.is_empty() {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--goto= requires a non-empty target",
                            ));
                        }
                        let (path, line, column) = parse_file_location(target)
                            .unwrap_or_else(|| (target.to_string(), 1, 1));
                        explicit_action = Some(CliLaunchAction::OpenFileAt { path, line, column });
                        i += 1;
                        continue;
                    }
                    if arg.starts_with('-') {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Unknown CLI flag: '{arg}'. Run `dc --help` for usage."),
                        ));
                    }
                }
            }
        }

        positionals.push(arg.to_string());
        i += 1;
    }

    if let Some(action) = explicit_action {
        if !positionals.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Unexpected extra positional argument(s): {}",
                    positionals.join(", ")
                ),
            ));
        }
        return Ok(ParsedCliInvocation {
            action,
            wait,
            new_window,
            print_plan,
        });
    }

    if positionals.is_empty() {
        return Ok(ParsedCliInvocation {
            action: CliLaunchAction::OpenWorkspace { path: None },
            wait,
            new_window,
            print_plan,
        });
    }

    if positionals.len() == 1 {
        let single = &positionals[0];
        if let Some((path, line, column)) = parse_file_location(single) {
            return Ok(ParsedCliInvocation {
                action: CliLaunchAction::OpenFileAt { path, line, column },
                wait,
                new_window,
                print_plan,
            });
        }
        return Ok(ParsedCliInvocation {
            action: CliLaunchAction::OpenWorkspace {
                path: Some(single.clone()),
            },
            wait,
            new_window,
            print_plan,
        });
    }

    // Multiple positional targets: preserve EVERY file and optional :line[:col] coordinate!
    let targets = positionals
        .into_iter()
        .map(|raw| match parse_file_location(&raw) {
            Some((path, line, column)) => CliFileTarget {
                path,
                line: Some(line),
                column: Some(column),
            },
            None => CliFileTarget {
                path: raw,
                line: None,
                column: None,
            },
        })
        .collect();

    Ok(ParsedCliInvocation {
        action: CliLaunchAction::OpenFiles { targets },
        wait,
        new_window,
        print_plan,
    })
}

fn parse_mcp_subcommand(args: &[String]) -> DcResult<ParsedCliInvocation> {
    let mut lockfile: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                return Ok(ParsedCliInvocation {
                    action: CliLaunchAction::ShowHelp,
                    wait: false,
                    new_window: false,
                    print_plan: false,
                });
            }
            "--lockfile" => {
                let Some(val) = args.get(i + 1) else {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        "--lockfile requires a path to ide-mcp-server.json",
                    ));
                };
                lockfile = Some(val.clone());
                i += 2;
            }
            other if other.starts_with("--lockfile=") => {
                let val = other.trim_start_matches("--lockfile=");
                if val.is_empty() {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        "--lockfile requires a non-empty path",
                    ));
                }
                lockfile = Some(val.to_string());
                i += 1;
            }
            other => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Unknown argument for `dc mcp`: '{other}'"),
                ));
            }
        }
    }
    Ok(ParsedCliInvocation {
        action: CliLaunchAction::Mcp { lockfile },
        wait: false,
        new_window: false,
        print_plan: false,
    })
}

fn parse_ext_subcommand(args: &[String]) -> DcResult<ParsedCliInvocation> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Usage: dc ext <new|init|build|test|publish|pack> ...",
        ));
    };
    match sub {
        "init" | "new" => {
            let mut name: Option<String> = None;
            let mut template = if sub == "new" {
                "wasm".to_string()
            } else {
                "wasm-plugin".to_string()
            };
            let mut dir: Option<String> = None;
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "-t" | "--template" => {
                        let Some(val) = args.get(i + 1) else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--template requires one of: wasm, language-pack, theme, language, wasm-plugin",
                            ));
                        };
                        template = val.clone();
                        i += 2;
                    }
                    "--dir" => {
                        let Some(val) = args.get(i + 1) else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--dir requires a target directory path",
                            ));
                        };
                        dir = Some(val.clone());
                        i += 2;
                    }
                    flag if flag.starts_with('-') => {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Unknown flag for `dc ext {sub}`: '{flag}'"),
                        ));
                    }
                    pos => {
                        if name.is_none() {
                            name = Some(pos.to_string());
                        } else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                format!("Unexpected argument for `dc ext {sub}`: '{pos}'"),
                            ));
                        }
                        i += 1;
                    }
                }
            }
            let name = name.ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "Usage: dc ext new <name> [--template wasm|language-pack|theme] [--dir <path>]",
                )
            })?;
            let ext_cmd = if sub == "new" {
                CliExtSubcommand::New {
                    name,
                    template,
                    dir,
                }
            } else {
                CliExtSubcommand::Init {
                    name,
                    template,
                    dir,
                }
            };
            Ok(ParsedCliInvocation {
                action: CliLaunchAction::Ext(ext_cmd),
                wait: false,
                new_window: false,
                print_plan: false,
            })
        }
        "build" => {
            let mut source_dir: Option<String> = None;
            let mut release = true;
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "--release" => {
                        release = true;
                        i += 1;
                    }
                    "--debug" => {
                        release = false;
                        i += 1;
                    }
                    flag if flag.starts_with('-') => {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Unknown flag for `dc ext build`: '{flag}'"),
                        ));
                    }
                    pos => {
                        if source_dir.is_none() {
                            source_dir = Some(pos.to_string());
                        } else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                format!("Unexpected argument for `dc ext build`: '{pos}'"),
                            ));
                        }
                        i += 1;
                    }
                }
            }
            Ok(ParsedCliInvocation {
                action: CliLaunchAction::Ext(CliExtSubcommand::Build {
                    source_dir: source_dir.unwrap_or_else(|| ".".to_string()),
                    release,
                }),
                wait: false,
                new_window: false,
                print_plan: false,
            })
        }
        "test" => {
            let mut source_dir: Option<String> = None;
            for arg in &args[1..] {
                if arg.starts_with('-') {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("Unknown flag for `dc ext test`: '{arg}'"),
                    ));
                }
                if source_dir.is_none() {
                    source_dir = Some(arg.clone());
                } else {
                    return Err(DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("Unexpected argument for `dc ext test`: '{arg}'"),
                    ));
                }
            }
            Ok(ParsedCliInvocation {
                action: CliLaunchAction::Ext(CliExtSubcommand::Test {
                    source_dir: source_dir.unwrap_or_else(|| ".".to_string()),
                }),
                wait: false,
                new_window: false,
                print_plan: false,
            })
        }
        "publish" => {
            let mut source_dir: Option<String> = None;
            let mut output_file: Option<String> = None;
            let mut registry_dir: Option<String> = None;
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "-o" | "--out" | "--output" => {
                        let Some(val) = args.get(i + 1) else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--out requires an archive file path",
                            ));
                        };
                        output_file = Some(val.clone());
                        i += 2;
                    }
                    "--registry-dir" => {
                        let Some(val) = args.get(i + 1) else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--registry-dir requires a directory path",
                            ));
                        };
                        registry_dir = Some(val.clone());
                        i += 2;
                    }
                    flag if flag.starts_with('-') => {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Unknown flag for `dc ext publish`: '{flag}'"),
                        ));
                    }
                    pos => {
                        if source_dir.is_none() {
                            source_dir = Some(pos.to_string());
                        } else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                format!("Unexpected argument for `dc ext publish`: '{pos}'"),
                            ));
                        }
                        i += 1;
                    }
                }
            }
            Ok(ParsedCliInvocation {
                action: CliLaunchAction::Ext(CliExtSubcommand::Publish {
                    source_dir: source_dir.unwrap_or_else(|| ".".to_string()),
                    output_file,
                    registry_dir,
                }),
                wait: false,
                new_window: false,
                print_plan: false,
            })
        }
        "pack" => {
            let mut source_dir: Option<String> = None;
            let mut output_file: Option<String> = None;
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "-o" | "--out" | "--output" => {
                        let Some(val) = args.get(i + 1) else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                "--out requires an archive file path",
                            ));
                        };
                        output_file = Some(val.clone());
                        i += 2;
                    }
                    flag if flag.starts_with('-') => {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Unknown flag for `dc ext pack`: '{flag}'"),
                        ));
                    }
                    pos => {
                        if source_dir.is_none() {
                            source_dir = Some(pos.to_string());
                        } else {
                            return Err(DcError::new(
                                DcErrorCode::InvalidInput,
                                format!("Unexpected argument for `dc ext pack`: '{pos}'"),
                            ));
                        }
                        i += 1;
                    }
                }
            }
            Ok(ParsedCliInvocation {
                action: CliLaunchAction::Ext(CliExtSubcommand::Pack {
                    source_dir: source_dir.unwrap_or_else(|| ".".to_string()),
                    output_file,
                }),
                wait: false,
                new_window: false,
                print_plan: false,
            })
        }
        other => Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Unknown `dc ext` subcommand '{other}'; expected new, init, build, test, publish, or pack"
            ),
        )),
    }
}

/// Backward-compatible lenient CLI argument parser for GUI launch wrappers.
pub fn parse_cli_args(args: &[String]) -> CliLaunchAction {
    parse_cli_args_strict(args)
        .map(|inv| inv.action)
        .unwrap_or(CliLaunchAction::OpenWorkspace { path: None })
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
        assert_eq!(
            parse_cli_args(&s(&[
                "--merge",
                "base.rs",
                "left.rs",
                "right.rs",
                "-o",
                "merged.rs"
            ])),
            CliLaunchAction::Merge {
                base: "base.rs".to_string(),
                left: "left.rs".to_string(),
                right: "right.rs".to_string(),
                output: "merged.rs".to_string()
            }
        );
    }

    #[test]
    fn strict_parser_rejects_unknown_flags_and_preserves_multiple_files() {
        let unknown = parse_cli_args_strict(&s(&["--bogus-flag", "some-value"]))
            .expect_err("unknown flag must fail instead of misparsing its value as workspace");
        assert_eq!(unknown.code, DcErrorCode::InvalidInput);
        assert!(unknown.message.contains("--bogus-flag"));

        let multi = parse_cli_args_strict(&s(&["--wait", "file1.ts:42:5", "file2.rs"]))
            .expect("multi-file positional args");
        assert!(multi.wait);
        assert_eq!(
            multi.action,
            CliLaunchAction::OpenFiles {
                targets: vec![
                    CliFileTarget {
                        path: "file1.ts".to_string(),
                        line: Some(42),
                        column: Some(5),
                    },
                    CliFileTarget {
                        path: "file2.rs".to_string(),
                        line: None,
                        column: None,
                    },
                ]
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

    #[test]
    fn parses_ext_init_and_pack_subcommands() {
        let init = parse_cli_args_strict(&s(&[
            "ext",
            "init",
            "My Theme",
            "--template",
            "theme",
            "--dir",
            "./out",
        ]))
        .expect("parse ext init");
        assert_eq!(
            init.action,
            CliLaunchAction::Ext(CliExtSubcommand::Init {
                name: "My Theme".to_string(),
                template: "theme".to_string(),
                dir: Some("./out".to_string()),
            })
        );

        let pack = parse_cli_args_strict(&s(&["ext", "pack", "./my-ext", "-o", "pkg.dc-ext"]))
            .expect("parse ext pack");
        assert_eq!(
            pack.action,
            CliLaunchAction::Ext(CliExtSubcommand::Pack {
                source_dir: "./my-ext".to_string(),
                output_file: Some("pkg.dc-ext".to_string()),
            })
        );
    }
}
