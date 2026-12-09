//! Typed arguments and JSON tool schema for the structured `run_tests` agent tool (`025`).

use crate::models::LlmToolSpec;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Structured arguments passed to [`crate::agent_tools::AgentToolHost::run_tests`].
#[derive(Debug, Clone, Default)]
pub struct AgentRunTestsArgs<'a> {
    pub filter: Option<&'a str>,
    pub file_path: Option<&'a str>,
    pub framework: Option<&'a str>,
    pub affected: bool,
    pub changed_files: &'a [String],
    pub failed_only: bool,
}

/// Owned parsed arguments extracted from an LLM `run_tests` tool call.
#[derive(Debug, Clone, Default)]
pub struct OwnedAgentRunTestsArgs {
    pub filter: Option<String>,
    pub file_path: Option<String>,
    pub framework: Option<String>,
    pub affected: bool,
    pub changed_files: Vec<String>,
    pub failed_only: bool,
}

impl OwnedAgentRunTestsArgs {
    pub fn as_borrowed(&self) -> AgentRunTestsArgs<'_> {
        AgentRunTestsArgs {
            filter: self.filter.as_deref(),
            file_path: self.file_path.as_deref(),
            framework: self.framework.as_deref(),
            affected: self.affected,
            changed_files: &self.changed_files,
            failed_only: self.failed_only,
        }
    }
}

/// Parses LLM tool arguments for `run_tests`, defaulting `changed_files` to `touched_files`
/// whenever `affected: true` is requested without explicit paths.
pub fn parse_run_tests_tool_args(
    arguments: &Value,
    touched_files: &BTreeSet<String>,
) -> OwnedAgentRunTestsArgs {
    let filter = arguments
        .get("filter")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let file_path = arguments
        .get("file_path")
        .or_else(|| arguments.get("filePath"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let framework = arguments
        .get("framework")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let affected = arguments
        .get("affected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let failed_only = arguments
        .get("failed_only")
        .or_else(|| arguments.get("failedOnly"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut changed_files: Vec<String> = arguments
        .get("changed_files")
        .or_else(|| arguments.get("changedFiles"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    if affected && changed_files.is_empty() && !touched_files.is_empty() {
        changed_files = touched_files.iter().cloned().collect();
    }
    OwnedAgentRunTestsArgs {
        filter,
        file_path,
        framework,
        affected,
        changed_files,
        failed_only,
    }
}

/// Tool schema exposed to the LLM for structured, multi-language workspace test execution.
pub fn run_tests_tool_spec() -> LlmToolSpec {
    LlmToolSpec {
        name: "run_tests".to_string(),
        description: "Runs workspace tests via dc-test (Vitest, Jest, Playwright, Node, Cargo, Nextest, pytest, unittest, JUnit 5 Maven/Gradle, Go, .NET, PHPUnit) and returns structured JSON results (failed tests with message, Expected/Actual diff, and truncated stack trace instead of raw console dumps). Set `affected: true` after editing files to run only dc-arch impacted tests.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "filter": { "type": "string", "description": "Optional test name/subtest/benchmark filter" },
                "file_path": { "type": "string", "description": "Optional workspace-relative test file path" },
                "framework": { "type": "string", "description": "Optional runner hint (vitest, jest, playwright, node, cargo, nextest, pytest, unittest, junitMaven, junitGradle, goTest, dotnet, phpunit)" },
                "affected": { "type": "boolean", "description": "If true, uses dc-arch impact analysis to run only tests affected by changed_files (defaults to files edited in this session)" },
                "changed_files": { "type": "array", "items": { "type": "string" }, "description": "Workspace-relative modified files used when affected=true" },
                "failed_only": { "type": "boolean", "description": "If true, re-runs only previously failed tests when supported by the runner" }
            }
        }),
    }
}
