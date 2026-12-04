//! Cross-platform CLI argument parser for `git-browser [repo-path]`.

use std::fmt;
use std::path::PathBuf;

/// Parsed CLI action for `git-browser`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run(GitBrowserCliArgs),
    ShowHelp,
    ShowVersion,
}

/// Launch arguments for `git-browser`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitBrowserCliArgs {
    pub repo_path: Option<PathBuf>,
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
            Self::TooManyArguments => write!(f, "expected at most one [repo-path] argument"),
            Self::UnknownFlag(flag) => write!(f, "unknown option `{flag}`"),
        }
    }
}

impl std::error::Error for CliError {}

pub const USAGE_TEXT: &str = "\
Usage: git-browser [OPTIONS] [REPO_PATH]

Options:
  -C, --repo <PATH>   Path to the Git repository (defaults to current working directory)
  -h, --help          Print help information
  -V, --version       Print version information";

/// Parses arguments excluding argv[0].
pub fn parse_args<I, S>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut repo_path: Option<PathBuf> = None;
    let mut positional_only = false;
    let mut iter = args.into_iter();

    while let Some(raw_arg) = iter.next() {
        let arg = raw_arg.as_ref();
        if positional_only {
            if repo_path.is_some() {
                return Err(CliError::TooManyArguments);
            }
            repo_path = Some(PathBuf::from(arg));
            continue;
        }
        match arg {
            "--" => {
                positional_only = true;
            }
            "-h" | "--help" => return Ok(CliAction::ShowHelp),
            "-V" | "--version" => return Ok(CliAction::ShowVersion),
            "-C" | "--repo" => {
                let Some(val) = iter.next() else {
                    return Err(CliError::MissingValue("--repo"));
                };
                repo_path = Some(PathBuf::from(val.as_ref()));
            }
            other if other.starts_with("--repo=") => {
                repo_path = Some(PathBuf::from(&other["--repo=".len()..]));
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(CliError::UnknownFlag(other.to_string()));
            }
            path => {
                if repo_path.is_some() {
                    return Err(CliError::TooManyArguments);
                }
                repo_path = Some(PathBuf::from(path));
            }
        }
    }

    Ok(CliAction::Run(GitBrowserCliArgs { repo_path }))
}

/// Resolves the effective repository path, defaulting to the process current working directory.
pub fn resolve_repo_path(args: &GitBrowserCliArgs) -> PathBuf {
    if let Some(path) = &args.repo_path {
        return path.clone();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_optional_positional_repo_path() {
        assert_eq!(
            parse_args([] as [&str; 0]).unwrap(),
            CliAction::Run(GitBrowserCliArgs { repo_path: None })
        );
        assert_eq!(
            parse_args(["/tmp/my-repo"]).unwrap(),
            CliAction::Run(GitBrowserCliArgs {
                repo_path: Some(PathBuf::from("/tmp/my-repo")),
            })
        );
    }

    #[test]
    fn parses_repo_flags_and_rejects_extra_args() {
        assert_eq!(
            parse_args(["-C", "./project"]).unwrap(),
            CliAction::Run(GitBrowserCliArgs {
                repo_path: Some(PathBuf::from("./project")),
            })
        );
        assert_eq!(
            parse_args(["--repo=/opt/repo"]).unwrap(),
            CliAction::Run(GitBrowserCliArgs {
                repo_path: Some(PathBuf::from("/opt/repo")),
            })
        );
        assert_eq!(parse_args(["one", "two"]), Err(CliError::TooManyArguments));
        assert_eq!(parse_args(["-C"]), Err(CliError::MissingValue("--repo")));
    }

    #[test]
    fn handles_help_and_version() {
        assert_eq!(parse_args(["-h"]).unwrap(), CliAction::ShowHelp);
        assert_eq!(parse_args(["--version"]).unwrap(), CliAction::ShowVersion);
    }
}
