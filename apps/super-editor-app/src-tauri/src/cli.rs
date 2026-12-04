//! Cross-platform CLI argument parser for `super-editor [file...]`.

use std::fmt;
use std::path::PathBuf;

/// Structured editor mode requested via `--mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedMode {
    Source,
    Json,
    Xml,
    Html,
    Markdown,
}

impl RequestedMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Json => "json",
            Self::Xml => "xml",
            Self::Html => "html",
            Self::Markdown => "markdown",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "source" | "code" => Some(Self::Source),
            "json" => Some(Self::Json),
            "xml" => Some(Self::Xml),
            "html" => Some(Self::Html),
            "markdown" | "md" => Some(Self::Markdown),
            _ => None,
        }
    }
}

/// Parsed CLI action for `super-editor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run(SuperEditorCliArgs),
    ShowHelp,
    ShowVersion,
}

/// Launch arguments passed to `super-editor`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SuperEditorCliArgs {
    pub files: Vec<PathBuf>,
    pub mode: Option<RequestedMode>,
}

/// Error returned when CLI arguments are invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    MissingValue(&'static str),
    InvalidMode(String),
    UnknownFlag(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(flag) => write!(f, "missing value for option `{flag}`"),
            Self::InvalidMode(val) => {
                write!(
                    f,
                    "invalid mode `{val}` (expected source, json, xml, html, or markdown)"
                )
            }
            Self::UnknownFlag(flag) => write!(f, "unknown option `{flag}`"),
        }
    }
}

impl std::error::Error for CliError {}

pub const USAGE_TEXT: &str = "\
Usage: super-editor [OPTIONS] [FILE...]

Options:
  -m, --mode <MODE>   Open in mode: source, json, xml, html, markdown
  -h, --help          Print help information
  -V, --version       Print version information";

/// Parses arguments excluding argv[0].
pub fn parse_args<I, S>(args: I) -> Result<CliAction, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut parsed = SuperEditorCliArgs::default();
    let mut iter = args.into_iter();
    let mut positional_only = false;

    while let Some(raw_arg) = iter.next() {
        let arg = raw_arg.as_ref();
        if positional_only {
            parsed.files.push(PathBuf::from(arg));
            continue;
        }
        match arg {
            "--" => {
                positional_only = true;
            }
            "-h" | "--help" => return Ok(CliAction::ShowHelp),
            "-V" | "--version" => return Ok(CliAction::ShowVersion),
            "-m" | "--mode" => {
                let Some(value) = iter.next() else {
                    return Err(CliError::MissingValue("--mode"));
                };
                let mode = RequestedMode::parse(value.as_ref())
                    .ok_or_else(|| CliError::InvalidMode(value.as_ref().to_string()))?;
                parsed.mode = Some(mode);
            }
            other if other.starts_with("--mode=") => {
                let value = &other["--mode=".len()..];
                let mode = RequestedMode::parse(value)
                    .ok_or_else(|| CliError::InvalidMode(value.to_string()))?;
                parsed.mode = Some(mode);
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(CliError::UnknownFlag(other.to_string()));
            }
            path => {
                parsed.files.push(PathBuf::from(path));
            }
        }
    }

    Ok(CliAction::Run(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_files_and_mode() {
        let action = parse_args(["--mode", "json", "config.json", "notes.md"]).unwrap();
        assert_eq!(
            action,
            CliAction::Run(SuperEditorCliArgs {
                files: vec![PathBuf::from("config.json"), PathBuf::from("notes.md")],
                mode: Some(RequestedMode::Json),
            })
        );
    }

    #[test]
    fn supports_double_dash_for_leading_hyphen_filenames() {
        let action = parse_args(["--", "-weird-file.txt"]).unwrap();
        assert_eq!(
            action,
            CliAction::Run(SuperEditorCliArgs {
                files: vec![PathBuf::from("-weird-file.txt")],
                mode: None,
            })
        );
    }

    #[test]
    fn rejects_invalid_mode_and_unknown_flags() {
        assert_eq!(
            parse_args(["--mode", "yaml"]),
            Err(CliError::InvalidMode("yaml".to_string()))
        );
        assert_eq!(
            parse_args(["--unknown"]),
            Err(CliError::UnknownFlag("--unknown".to_string()))
        );
        assert_eq!(parse_args(["-m"]), Err(CliError::MissingValue("--mode")));
    }

    #[test]
    fn handles_help_and_version_flags() {
        assert_eq!(parse_args(["--help"]).unwrap(), CliAction::ShowHelp);
        assert_eq!(parse_args(["-V"]).unwrap(), CliAction::ShowVersion);
    }
}
