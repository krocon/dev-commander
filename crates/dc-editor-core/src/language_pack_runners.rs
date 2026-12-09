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
