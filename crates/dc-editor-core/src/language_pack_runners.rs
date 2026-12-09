//! Declarative editor config, query paths, and test-runner descriptors embedded in
//! Dev Commander language pack manifests (`019` + `025`).

use serde::{Deserialize, Serialize};

/// Relative paths to Tree-sitter `.scm` query files in a language pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageQueryPaths {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub highlights: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub folds: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub indents: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub injections: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub outline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub textobjects: Option<String>,
}

/// Editor configuration contributed by a language pack (comments, brackets, indentation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageEditorConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line_comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub block_comment: Option<[String; 2]>,
    #[serde(default)]
    pub brackets: Vec<[String; 2]>,
    #[serde(default)]
    pub auto_closing_pairs: Vec<[String; 2]>,
    #[serde(default = "default_tab_size")]
    pub tab_size: usize,
    #[serde(default)]
    pub use_tabs: bool,
}

fn default_tab_size() -> usize {
    4
}

impl Default for LanguageEditorConfig {
    fn default() -> Self {
        Self {
            line_comment: Some("//".to_owned()),
            block_comment: Some(["/*".to_owned(), "*/".to_owned()]),
            brackets: vec![
                ["{".to_owned(), "}".to_owned()],
                ["[".to_owned(), "]".to_owned()],
                ["(".to_owned(), ")".to_owned()],
            ],
            auto_closing_pairs: vec![
                ["{".to_owned(), "}".to_owned()],
                ["[".to_owned(), "]".to_owned()],
                ["(".to_owned(), ")".to_owned()],
                ["\"".to_owned(), "\"".to_owned()],
            ],
            tab_size: 4,
            use_tabs: false,
        }
    }
}

/// Declarative test runner descriptor contributed by a Prompt `019` language pack manifest so
/// additional languages can register test runners purely as JSON data without recompiling Rust.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePackTestRunnerSpec {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub config_markers: Vec<String>,
    #[serde(default)]
    pub file_patterns: Vec<String>,
    pub program: String,
    #[serde(default)]
    pub run_args: Vec<String>,
    #[serde(default)]
    pub discover_args: Vec<String>,
    #[serde(default)]
    pub single_test_args: Vec<String>,
    #[serde(default)]
    pub failed_only_args: Vec<String>,
    #[serde(default)]
    pub watch_args: Vec<String>,
    #[serde(default)]
    pub coverage_args: Vec<String>,
    #[serde(default)]
    pub supports_watch: bool,
    #[serde(default)]
    pub supports_coverage: bool,
    #[serde(default)]
    pub supports_debug: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub debug_adapter_id: Option<String>,
    /// Output format hint (`junitXml`, `goTestJson`, `dotnetTrx`, `pytestText`, `unittestText`, `genericLine`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub test_fn_regex: Option<String>,
}

const MAX_RUNNER_ID_LEN: usize = 64;
const MAX_RUNNER_PROGRAM_LEN: usize = 128;
const MAX_RUNNER_ARG_LEN: usize = 512;
const MAX_RUNNER_REGEX_BYTES: usize = 64 * 1024;

const DISALLOWED_SHELL_PROGRAMS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "csh",
    "tcsh",
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
];

/// Validates a declarative test runner ID (`[a-zA-Z0-9_-]`, 1..=64 chars).
pub fn validate_declarative_runner_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_RUNNER_ID_LEN || trimmed != id {
        return Err(format!("invalid declarative test runner id '{id}'"));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "declarative test runner id '{id}' must contain only ASCII letters, digits, '_' or '-'"
        ));
    }
    Ok(())
}

/// Validates a declarative test runner `program` value so language pack manifests can NEVER inject
/// shell commands, path traversals (`..`), workspace-local relative executables (`./...`),
/// absolute binary paths, or raw shell interpreters.
pub fn validate_declarative_runner_program(program: &str) -> Result<(), String> {
    let trimmed = program.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_RUNNER_PROGRAM_LEN || trimmed != program {
        return Err(format!(
            "invalid declarative test runner program '{program}': must be a non-empty bare executable name"
        ));
    }
    if trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.starts_with('.')
    {
        return Err(format!(
            "unsafe declarative test runner program '{program}': path separators and relative paths are forbidden"
        ));
    }
    if trimmed.chars().any(|c| {
        c.is_whitespace()
            || c == '\0'
            || matches!(
                c,
                ';' | '|'
                    | '&'
                    | '$'
                    | '`'
                    | '>'
                    | '<'
                    | '('
                    | ')'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '*'
                    | '?'
                    | '\''
                    | '"'
                    | '!'
                    | '~'
            )
    }) {
        return Err(format!(
            "unsafe declarative test runner program '{program}': shell metacharacters and whitespace are forbidden"
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
    {
        return Err(format!(
            "unsafe declarative test runner program '{program}': contains disallowed characters"
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if DISALLOWED_SHELL_PROGRAMS.contains(&lower.as_str()) {
        return Err(format!(
            "unsafe declarative test runner program '{program}': shell interpreters are forbidden"
        ));
    }
    Ok(())
}

/// Validates a complete [`LanguagePackTestRunnerSpec`] at install/load time and before registration.
pub fn validate_language_pack_test_runner(spec: &LanguagePackTestRunnerSpec) -> Result<(), String> {
    validate_declarative_runner_id(&spec.id)?;
    if spec.display_name.trim().is_empty() {
        return Err(format!(
            "declarative test runner '{}' requires a non-empty displayName",
            spec.id
        ));
    }
    validate_declarative_runner_program(&spec.program)?;

    for arg in spec
        .run_args
        .iter()
        .chain(&spec.discover_args)
        .chain(&spec.single_test_args)
        .chain(&spec.failed_only_args)
        .chain(&spec.watch_args)
        .chain(&spec.coverage_args)
    {
        if arg.len() > MAX_RUNNER_ARG_LEN || arg.contains('\0') {
            return Err(format!(
                "declarative test runner '{}' contains an invalid or oversized argument",
                spec.id
            ));
        }
    }

    if let Some(ref pat) = spec.test_fn_regex {
        let trimmed = pat.trim();
        if !trimmed.is_empty() {
            regex::RegexBuilder::new(trimmed)
                .size_limit(MAX_RUNNER_REGEX_BYTES)
                .build()
                .map_err(|err| {
                    format!(
                        "declarative test runner '{}' has invalid testFnRegex: {err}",
                        spec.id
                    )
                })?;
        }
    }
    Ok(())
}
