//! Cross-platform CLI argument parser for `shell-app [cwd]`.

use std::fmt;
use std::path::PathBuf;

/// Parsed CLI action for `shell-app`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run(ShellCliArgs),
    ShowHelp,
    ShowVersion,
}

/// Launch arguments for `shell-app`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShellCliArgs {
    pub cwd: Option<PathBuf>,
    pub profile: Option<String>,
}

/// CLI parsing error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    MissingValue(&'static str),
    TooManyArguments,
    UnknownFlag(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(flag) => write!(f, "missing value for option `{flag}`"),
            Self::TooManyArguments => write!(f, "expected at most one [cwd] directory argument"),
            Self::UnknownFlag(flag) => write!(f, "unknown option `{flag}`"),
        }
    }
}

impl std::error::Error for CliError {}

pub const USAGE_TEXT: &str = "\
Usage: shell-app [OPTIONS] [CWD]

Options:
  -C, --cwd <DIR>         Starting working directory (defaults to current directory)
  -p, --profile <NAME>    Initial shell or AI agent profile id
  -h, --help              Print help information
  -V, --version           Print version information";

/// Parses arguments excluding argv[0].
pub fn parse_args<I, S>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut parsed = ShellCliArgs::default();
    let mut positional_only = false;
    let mut iter = args.into_iter();

    while let Some(raw_arg) = iter.next() {
        let arg = raw_arg.as_ref();
        if positional_only {
            if parsed.cwd.is_some() {
                return Err(CliError::TooManyArguments);
            }
            parsed.cwd = Some(PathBuf::from(arg));
            continue;
        }
        match arg {
            "--" => {
                positional_only = true;
            }
            "-h" | "--help" => return Ok(CliAction::ShowHelp),
            "-V" | "--version" => return Ok(CliAction::ShowVersion),
            "-C" | "--cwd" => {
                let Some(val) = iter.next() else {
                    return Err(CliError::MissingValue("--cwd"));
                };
                parsed.cwd = Some(PathBuf::from(val.as_ref()));
            }
            other if other.starts_with("--cwd=") => {
                parsed.cwd = Some(PathBuf::from(&other["--cwd=".len()..]));
            }
            "-p" | "--profile" => {
                let Some(val) = iter.next() else {
                    return Err(CliError::MissingValue("--profile"));
                };
                parsed.profile = Some(val.as_ref().to_string());
            }
            other if other.starts_with("--profile=") => {
                parsed.profile = Some(other["--profile=".len()..].to_string());
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(CliError::UnknownFlag(other.to_string()));
            }
            path => {
                if parsed.cwd.is_some() {
                    return Err(CliError::TooManyArguments);
                }
                parsed.cwd = Some(PathBuf::from(path));
            }
        }
    }

    Ok(CliAction::Run(parsed))
}

/// Resolves the effective working directory, defaulting to the process current working directory.
pub fn resolve_cwd(args: &ShellCliArgs) -> PathBuf {
    if let Some(path) = &args.cwd {
        return path.clone();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_optional_cwd_and_profile() {
        assert_eq!(
            parse_args(["/workspace", "--profile", "zsh"]).unwrap(),
            CliAction::Run(ShellCliArgs {
                cwd: Some(PathBuf::from("/workspace")),
                profile: Some("zsh".to_string()),
            })
        );
        assert_eq!(
            parse_args(["--cwd=/tmp", "--profile=claude-code"]).unwrap(),
            CliAction::Run(ShellCliArgs {
                cwd: Some(PathBuf::from("/tmp")),
                profile: Some("claude-code".to_string()),
            })
        );
    }

    #[test]
    fn rejects_invalid_flags_and_missing_values() {
        assert_eq!(parse_args(["a", "b"]), Err(CliError::TooManyArguments));
        assert_eq!(parse_args(["-C"]), Err(CliError::MissingValue("--cwd")));
        assert_eq!(parse_args(["-p"]), Err(CliError::MissingValue("--profile")));
        assert_eq!(
            parse_args(["--nope"]),
            Err(CliError::UnknownFlag("--nope".to_string()))
        );
    }

    #[test]
    fn handles_help_and_version() {
        assert_eq!(parse_args(["--help"]).unwrap(), CliAction::ShowHelp);
        assert_eq!(parse_args(["-V"]).unwrap(), CliAction::ShowVersion);
    }
}
