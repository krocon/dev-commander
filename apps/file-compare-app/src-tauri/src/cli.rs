//! Cross-platform CLI argument parser and file I/O helpers for `file-compare`.
//!
//! Supports direct `git difftool` and `git mergetool` invocations:
//! - 2-way diff:  `file-compare <left> <right>`
//! - 3-way merge: `file-compare <left> <right> <base> [output]`

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Effective comparison mode derived from CLI arguments and filesystem inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareCliMode {
    SideBySide,
    Unified,
    Merge,
    Folder,
}

impl CompareCliMode {
    pub fn as_frontend_mode(self) -> &'static str {
        match self {
            Self::SideBySide => "sideBySide",
            Self::Unified => "unified",
            Self::Merge => "merge",
            Self::Folder => "folder",
        }
    }
}

/// Parsed CLI invocation for `file-compare`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run(FileCompareCliArgs),
    ShowHelp,
    ShowVersion,
}

/// Resolved launch arguments for `file-compare <left> <right> [base] [output]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCompareCliArgs {
    pub left: Option<PathBuf>,
    pub right: Option<PathBuf>,
    pub base: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub mode: CompareCliMode,
    pub auto_merge: bool,
}

/// Loaded file contents prepared for diff or 3-way merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedCompareInputs {
    pub mode: CompareCliMode,
    pub left_path: Option<PathBuf>,
    pub right_path: Option<PathBuf>,
    pub base_path: Option<PathBuf>,
    pub output_path: Option<PathBuf>,
    pub left_content: Option<String>,
    pub right_content: Option<String>,
    pub base_content: Option<String>,
}

/// CLI parsing or file I/O error.
#[derive(Debug)]
pub enum CliError {
    MissingValue(&'static str),
    MissingRightArgument,
    TooManyArguments(usize),
    AutoMergeRequiresThreeWay,
    UnknownFlag(String),
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(flag) => write!(f, "missing value for option `{flag}`"),
            Self::MissingRightArgument => {
                write!(f, "expected at least <left> and <right> paths")
            }
            Self::TooManyArguments(count) => {
                write!(
                    f,
                    "expected at most 4 positional paths (<left> <right> [base] [output]), got {count}"
                )
            }
            Self::AutoMergeRequiresThreeWay => {
                write!(
                    f,
                    "--auto-merge requires <left>, <right>, <base>, and <output> paths"
                )
            }
            Self::UnknownFlag(flag) => write!(f, "unknown option `{flag}`"),
            Self::Io { path, source } => {
                write!(f, "I/O error for `{}`: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for CliError {}

pub const USAGE_TEXT: &str = "\
Usage: file-compare [OPTIONS] [<LEFT> <RIGHT> [BASE] [OUTPUT]]

Git integration:
  git config --global diff.tool dc-file-compare
  git config --global difftool.dc-file-compare.cmd 'file-compare \"$LOCAL\" \"$REMOTE\"'
  git config --global merge.tool dc-file-compare
  git config --global mergetool.dc-file-compare.cmd 'file-compare \"$LOCAL\" \"$REMOTE\" \"$BASE\" \"$MERGED\"'

Options:
  -b, --base <FILE>     Common ancestor file (enables 3-way merge)
  -o, --output <FILE>   Destination file for resolved merge output
  -m, --merge           Force 3-way merge mode
  -u, --unified         Open in unified diff mode
  -d, --dir             Open in directory compare mode
      --auto-merge      Perform non-interactive 3-way merge to <OUTPUT> and exit (0=clean, 1=conflicts)
  -h, --help            Print help information
  -V, --version         Print version information";

/// Parses CLI arguments excluding argv[0].
pub fn parse_args<I, S>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut positional: Vec<PathBuf> = Vec::new();
    let mut base_flag: Option<PathBuf> = None;
    let mut output_flag: Option<PathBuf> = None;
    let mut explicit_mode: Option<CompareCliMode> = None;
    let mut auto_merge = false;
    let mut positional_only = false;

    let mut iter = args.into_iter();
    while let Some(raw_arg) = iter.next() {
        let arg = raw_arg.as_ref();
        if positional_only {
            positional.push(PathBuf::from(arg));
            continue;
        }
        match arg {
            "--" => {
                positional_only = true;
            }
            "-h" | "--help" => return Ok(CliAction::ShowHelp),
            "-V" | "--version" => return Ok(CliAction::ShowVersion),
            "-m" | "--merge" => explicit_mode = Some(CompareCliMode::Merge),
            "-u" | "--unified" => explicit_mode = Some(CompareCliMode::Unified),
            "-d" | "--dir" => explicit_mode = Some(CompareCliMode::Folder),
            "--auto-merge" => {
                auto_merge = true;
                explicit_mode = Some(CompareCliMode::Merge);
            }
            "-b" | "--base" => {
                let Some(val) = iter.next() else {
                    return Err(CliError::MissingValue("--base"));
                };
                base_flag = Some(PathBuf::from(val.as_ref()));
            }
            "-o" | "--output" => {
                let Some(val) = iter.next() else {
                    return Err(CliError::MissingValue("--output"));
                };
                output_flag = Some(PathBuf::from(val.as_ref()));
            }
            other if other.starts_with("--base=") => {
                base_flag = Some(PathBuf::from(&other["--base=".len()..]));
            }
            other if other.starts_with("--output=") => {
                output_flag = Some(PathBuf::from(&other["--output=".len()..]));
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(CliError::UnknownFlag(other.to_string()));
            }
            path => positional.push(PathBuf::from(path)),
        }
    }

    if positional.len() == 1 {
        return Err(CliError::MissingRightArgument);
    }
    if positional.len() > 4 {
        return Err(CliError::TooManyArguments(positional.len()));
    }

    let mut pos_iter = positional.into_iter();
    let left = pos_iter.next();
    let right = pos_iter.next();
    let base = base_flag.or_else(|| pos_iter.next());
    let output = output_flag.or_else(|| pos_iter.next());

    if auto_merge && (left.is_none() || right.is_none() || base.is_none() || output.is_none()) {
        return Err(CliError::AutoMergeRequiresThreeWay);
    }

    let mode = explicit_mode.unwrap_or_else(|| {
        if base.is_some() || output.is_some() {
            CompareCliMode::Merge
        } else if left.as_deref().is_some_and(Path::is_dir)
            && right.as_deref().is_some_and(Path::is_dir)
        {
            CompareCliMode::Folder
        } else {
            CompareCliMode::SideBySide
        }
    });

    Ok(CliAction::Run(FileCompareCliArgs {
        left,
        right,
        base,
        output,
        mode,
        auto_merge,
    }))
}

fn read_text_file(path: &Path) -> Result<String, CliError> {
    fs::read_to_string(path).map_err(|source| CliError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Reads the left, right, and optional base files referenced by CLI arguments.
pub fn load_compare_inputs(args: &FileCompareCliArgs) -> Result<LoadedCompareInputs, CliError> {
    let is_folder = args.mode == CompareCliMode::Folder
        || (args.left.as_deref().is_some_and(Path::is_dir)
            && args.right.as_deref().is_some_and(Path::is_dir));

    if is_folder {
        return Ok(LoadedCompareInputs {
            mode: CompareCliMode::Folder,
            left_path: args.left.clone(),
            right_path: args.right.clone(),
            base_path: None,
            output_path: None,
            left_content: None,
            right_content: None,
            base_content: None,
        });
    }

    let left_content = match args.left.as_deref() {
        Some(path) => Some(read_text_file(path)?),
        None => None,
    };
    let right_content = match args.right.as_deref() {
        Some(path) => Some(read_text_file(path)?),
        None => None,
    };
    let base_content = match args.base.as_deref() {
        Some(path) => Some(read_text_file(path)?),
        None => None,
    };

    Ok(LoadedCompareInputs {
        mode: args.mode,
        left_path: args.left.clone(),
        right_path: args.right.clone(),
        base_path: args.base.clone(),
        output_path: args.output.clone(),
        left_content,
        right_content,
        base_content,
    })
}

/// Writes resolved merge output to the requested destination path.
pub fn write_resolved_output(output_path: &Path, content: &str) -> Result<(), CliError> {
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| CliError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(output_path, content.as_bytes()).map_err(|source| CliError::Io {
        path: output_path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dc-file-compare-cli-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_two_way_difftool_arguments() {
        let action = parse_args(["left.ts", "right.ts"]).unwrap();
        assert_eq!(
            action,
            CliAction::Run(FileCompareCliArgs {
                left: Some(PathBuf::from("left.ts")),
                right: Some(PathBuf::from("right.ts")),
                base: None,
                output: None,
                mode: CompareCliMode::SideBySide,
                auto_merge: false,
            })
        );
    }

    #[test]
    fn parses_four_argument_git_mergetool_invocation() {
        let action = parse_args(["local.rs", "remote.rs", "base.rs", "merged.rs"]).unwrap();
        assert_eq!(
            action,
            CliAction::Run(FileCompareCliArgs {
                left: Some(PathBuf::from("local.rs")),
                right: Some(PathBuf::from("remote.rs")),
                base: Some(PathBuf::from("base.rs")),
                output: Some(PathBuf::from("merged.rs")),
                mode: CompareCliMode::Merge,
                auto_merge: false,
            })
        );
    }

    #[test]
    fn parses_flag_overrides_and_auto_merge() {
        let action = parse_args([
            "--auto-merge",
            "--base",
            "ancestor.txt",
            "--output=result.txt",
            "ours.txt",
            "theirs.txt",
        ])
        .unwrap();
        assert_eq!(
            action,
            CliAction::Run(FileCompareCliArgs {
                left: Some(PathBuf::from("ours.txt")),
                right: Some(PathBuf::from("theirs.txt")),
                base: Some(PathBuf::from("ancestor.txt")),
                output: Some(PathBuf::from("result.txt")),
                mode: CompareCliMode::Merge,
                auto_merge: true,
            })
        );
    }

    #[test]
    fn rejects_invalid_argument_counts_and_incomplete_auto_merge() {
        assert!(matches!(
            parse_args(["only-one.txt"]),
            Err(CliError::MissingRightArgument)
        ));
        assert!(matches!(
            parse_args(["a", "b", "c", "d", "e"]),
            Err(CliError::TooManyArguments(5))
        ));
        assert!(matches!(
            parse_args(["--auto-merge", "left.txt", "right.txt"]),
            Err(CliError::AutoMergeRequiresThreeWay)
        ));
    }

    #[test]
    fn loads_inputs_and_writes_resolved_merge_output_roundtrip() {
        let dir = unique_temp_dir("roundtrip");
        let left = dir.join("left.txt");
        let right = dir.join("right.txt");
        let base = dir.join("base.txt");
        let output = dir.join("nested").join("merged.txt");

        fs::write(&left, "alpha\nbeta-left\n").unwrap();
        fs::write(&right, "alpha\nbeta-right\n").unwrap();
        fs::write(&base, "alpha\nbeta\n").unwrap();

        let action = parse_args([
            left.to_str().unwrap(),
            right.to_str().unwrap(),
            base.to_str().unwrap(),
            output.to_str().unwrap(),
        ])
        .unwrap();
        let CliAction::Run(cli_args) = action else {
            panic!("expected Run action");
        };

        let loaded = load_compare_inputs(&cli_args).unwrap();
        assert_eq!(loaded.mode, CompareCliMode::Merge);
        assert_eq!(loaded.left_content.as_deref(), Some("alpha\nbeta-left\n"));
        assert_eq!(loaded.right_content.as_deref(), Some("alpha\nbeta-right\n"));
        assert_eq!(loaded.base_content.as_deref(), Some("alpha\nbeta\n"));

        write_resolved_output(&output, "alpha\nbeta-resolved\n").unwrap();
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            "alpha\nbeta-resolved\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_directory_compare_mode_when_both_paths_are_dirs() {
        let dir = unique_temp_dir("dirs");
        let left_dir = dir.join("left");
        let right_dir = dir.join("right");
        fs::create_dir_all(&left_dir).unwrap();
        fs::create_dir_all(&right_dir).unwrap();

        let action = parse_args([left_dir.to_str().unwrap(), right_dir.to_str().unwrap()]).unwrap();
        let CliAction::Run(cli_args) = action else {
            panic!("expected Run action");
        };
        assert_eq!(cli_args.mode, CompareCliMode::Folder);

        let loaded = load_compare_inputs(&cli_args).unwrap();
        assert_eq!(loaded.mode, CompareCliMode::Folder);
        assert!(loaded.left_content.is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
