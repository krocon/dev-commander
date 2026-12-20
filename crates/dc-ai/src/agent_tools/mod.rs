//! Agent-Loop v2 tool specifications, exact string-replacement file edits, fast regex `grep`
//! and `glob`, sandboxed foreground/background command execution, scoped directory rule loading,
//! and the Tauri-free [`AgentToolHost`] trait for IDE-native LSP/Test/Git tools (`crates/dc-ai`).

mod fs_tools;
mod search_exec;

pub use fs_tools::{
    execute_glob, execute_glob_in_workspace, execute_grep, execute_grep_in_workspace,
    execute_list_files, execute_list_files_in_workspace, execute_read_file,
    execute_read_file_in_workspace, prepare_edit_file, prepare_write_file,
};
pub use search_exec::{
    ensure_confined_workspace_path, execute_codebase_search, execute_get_command_output,
    execute_sandboxed_command_v2, execute_search_workspace, execute_stop_command,
};
pub(crate) use search_exec::{parse_line_col_args, truncate_tool_output};

use crate::agent::{AgentToolKind, AiFilePatch, redact_agent_secrets};
use crate::agent_session::AgentMode;
use crate::models::{ContextBundle, ContextItem, ContextItemKind, LlmToolSpec};
use crate::providers::PROJECT_RULE_FILES;
use crate::transport::CancellationHandle;
use dc_core::read_text_preview;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

pub(crate) const MAX_TOOL_OUTPUT_CHARS: usize = 16_000;
pub(super) const MAX_GREP_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub(super) const MAX_GREP_REGEX_SIZE: usize = 4 * 1024 * 1024;
pub(super) const MAX_RULE_FILE_BYTES: usize = 64 * 1024;
pub(super) const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 30;
pub(super) const MAX_COMMAND_TIMEOUT_SECS: u64 = 300;
pub(super) const MAX_DIFF_PREVIEW_CHARS: usize = 4_000;

/// Boxed future helper keeping [`AgentToolHost`] object-safe without external proc-macros.
pub type HostFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Single file modification returned by an IDE-native tool such as `rename_symbol`,
/// staged directly into the AI Diff Review queue rather than bypassing review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostFileEdit {
    pub file_path: String,
    pub original_content: String,
    pub proposed_content: String,
}

/// Tauri-free host bridge allowing `crates/dc-ai` to invoke native IDE subsystems
/// (LSP, `dc-test`, `dc-git`) implemented by `apps/ide/src-tauri` or test doubles.
pub trait AgentToolHost: Send + Sync {
    fn get_diagnostics<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err("IDE diagnostics host is not connected in this environment.".to_string())
        })
    }

    fn find_references<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: &'a str,
        _line: u32,
        _column: u32,
        _include_declaration: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err("IDE LSP find_references host is not connected in this environment.".to_string())
        })
    }

    fn go_to_definition<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: &'a str,
        _line: u32,
        _column: u32,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err("IDE LSP go_to_definition host is not connected in this environment.".to_string())
        })
    }

    fn rename_symbol<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: &'a str,
        _line: u32,
        _column: u32,
        _new_name: &'a str,
    ) -> HostFuture<'a, Result<Vec<HostFileEdit>, String>> {
        Box::pin(async {
            Err("IDE LSP rename_symbol host is not connected in this environment.".to_string())
        })
    }

    fn run_tests<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _args: &crate::agent_test_args::AgentRunTestsArgs<'a>,
        _cancel: &'a CancellationHandle,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err("IDE test runner host (dc-test) is not connected in this environment.".to_string())
        })
    }

    fn git_status<'a>(
        &'a self,
        _workspace_root: &'a Path,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err("IDE Git host (dc-git) is not connected in this environment.".to_string())
        })
    }

    fn git_diff<'a>(
        &'a self,
        _workspace_root: &'a Path,
        _rel_path: Option<&'a str>,
        _staged: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async {
            Err("IDE Git host (dc-git) is not connected in this environment.".to_string())
        })
    }

    fn execute_remote_tool<'a>(
        &'a self,
        _tool_name: &'a str,
        _arguments: &'a Value,
        _staged_patches: &'a BTreeMap<String, AiFilePatch>,
    ) -> Option<HostFuture<'a, Result<crate::remote_tools::RemoteToolOutput, String>>> {
        None
    }
}

/// Default no-op host used when no IDE runtime is attached.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopAgentToolHost;

impl AgentToolHost for NoopAgentToolHost {}

/// Maps an LLM tool name to its canonical [`AgentToolKind`].
pub fn map_tool_name_to_kind(name: &str) -> AgentToolKind {
    match name {
        "read_file" => AgentToolKind::ReadFile,
        "search_workspace" | "codebase_search" => AgentToolKind::SearchWorkspace,
        "list_files" | "list_symbols" => AgentToolKind::ListSymbols,
        "grep" => AgentToolKind::Grep,
        "glob" => AgentToolKind::Glob,
        "get_diagnostics" => AgentToolKind::GetDiagnostics,
        "find_references" => AgentToolKind::FindReferences,
        "go_to_definition" => AgentToolKind::GoToDefinition,
        "rename_symbol" => AgentToolKind::RenameSymbol,
        "git_status" => AgentToolKind::GitStatus,
        "git_diff" => AgentToolKind::GitDiff,
        "edit_file" => AgentToolKind::EditFile,
        "write_file" => AgentToolKind::WriteFile,
        "propose_edit" => AgentToolKind::ProposeEdit,
        "run_tests" => AgentToolKind::RunTests,
        "run_command" => AgentToolKind::RunShellCommand,
        "get_command_output" => AgentToolKind::GetCommandOutput,
        "stop_command" => AgentToolKind::StopCommand,
        "task" => AgentToolKind::SubagentTask,
        "submit_plan" => AgentToolKind::SubmitPlan,
        "propose_memory" => AgentToolKind::ProposeMemory,
        _ if name.starts_with("mcp__") => AgentToolKind::McpTool,
        _ => AgentToolKind::RunShellCommand,
    }
}

/// Returns the deterministic, sorted tool schema list exposed to the LLM for the current [`AgentMode`].
///
/// - In [`AgentMode::Plan`], ONLY read-only tools + `submit_plan` (and optional read-only `task`)
///   are exposed; write and execution tools are omitted AND hard-blocked in the dispatcher.
/// - In [`AgentMode::Execute`], full IDE, edit (`edit_file`, `write_file`), sandbox command
///   (`run_command`, `get_command_output`, `stop_command`), and subagent (`task`) tools are exposed.
pub fn builtin_agent_tool_specs_v2(mode: AgentMode, allow_subagents: bool) -> Vec<LlmToolSpec> {
    let mut specs = vec![
        LlmToolSpec {
            name: "read_file".to_string(),
            description: "Reads a workspace-relative file (respects .dcaiignore/.aiignore and redacts secrets). Supports optional 1-based start_line and end_line for targeted slices of large files.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative file path" },
                    "start_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based inclusive start line" },
                    "end_line": { "type": "integer", "minimum": 1, "description": "Optional 1-based inclusive end line" }
                },
                "required": ["path"]
            }),
        },
        LlmToolSpec {
            name: "grep".to_string(),
            description: "Searches workspace files using a regular expression with optional path and glob filters (respects .dcaiignore/.aiignore and redacts secrets).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Regular expression pattern" },
                    "path": { "type": "string", "description": "Optional workspace-relative directory or file filter" },
                    "glob": { "type": "string", "description": "Optional glob pattern (e.g. \"**/*.rs\", \"src/*.ts\")" },
                    "case_insensitive": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                },
                "required": ["pattern"]
            }),
        },
        LlmToolSpec {
            name: "glob".to_string(),
            description: "Finds non-ignored workspace files matching a glob pattern (e.g. \"**/*.ts\", \"crates/**/src/*.rs\").".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob pattern matched against workspace-relative paths" },
                    "path": { "type": "string", "description": "Optional workspace-relative subdirectory" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500 }
                },
                "required": ["pattern"]
            }),
        },
        LlmToolSpec {
            name: "codebase_search".to_string(),
            description: "Hybrid semantic + FTS5 + import-graph code search across Tree-sitter chunks (respects .dcaiignore/.aiignore and redacts secrets). Reports honest mode (hybrid vs fts5Only).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Natural-language or symbol query" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 30 },
                    "path_prefix": { "type": "string", "description": "Optional workspace-relative path prefix filter" },
                    "context_files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional workspace-relative files for import-graph proximity boost"
                    }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "search_workspace".to_string(),
            description: "Searches indexed workspace files and Tree-sitter symbols via dc-index FTS5 & symbol index.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                },
                "required": ["query"]
            }),
        },
        LlmToolSpec {
            name: "list_files".to_string(),
            description: "Lists non-ignored files inside a workspace-relative directory.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }),
        },
        LlmToolSpec {
            name: "get_diagnostics".to_string(),
            description: "Returns live LSP compiler/linter diagnostics for a file or the entire workspace.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional workspace-relative file path" }
                }
            }),
        },
        LlmToolSpec {
            name: "find_references".to_string(),
            description: "Finds all LSP symbol references at a 1-based line and column in a workspace file.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 },
                    "include_declaration": { "type": "boolean" }
                },
                "required": ["path", "line", "column"]
            }),
        },
        LlmToolSpec {
            name: "go_to_definition".to_string(),
            description: "Resolves LSP symbol definition location(s) at a 1-based line and column in a workspace file.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "line", "column"]
            }),
        },
        LlmToolSpec {
            name: "git_status".to_string(),
            description: "Returns the workspace Git branch, ahead/behind counts, and staged/unstaged/untracked file statuses.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        LlmToolSpec {
            name: "git_diff".to_string(),
            description: "Returns the unified Git diff for the workspace or a specific workspace-relative file.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional workspace-relative file path" },
                    "staged": { "type": "boolean", "description": "Inspect staged (--cached) diff instead of working tree" }
                }
            }),
        },
    ];

    if allow_subagents {
        specs.push(LlmToolSpec {
            name: "task".to_string(),
            description: "Launches an isolated read-only subagent with its own context window to investigate a focused question and return a concise summary.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Focused read-only research or analysis prompt for the subagent" },
                    "max_tokens": { "type": "integer", "minimum": 2000, "maximum": 120000 }
                },
                "required": ["prompt"]
            }),
        });
    }

    specs.push(LlmToolSpec {
        name: "propose_memory".to_string(),
        description: "Proposes a project memory note (to be saved under .dc/memory/ ONLY after explicit user confirmation in the UI). NEVER writes to disk directly.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "Concise memory title" },
                "content": { "type": "string", "description": "Markdown body capturing the durable project rule or decision" },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional short tags"
                },
                "reason": { "type": "string", "description": "Why this note is useful across future sessions" }
            },
            "required": ["title", "content"]
        }),
    });

    match mode {
        AgentMode::Plan => {
            specs.push(LlmToolSpec {
                name: "submit_plan".to_string(),
                description: "Submits your finalized implementation plan for explicit user review and approval before any file edits or commands may run.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "summary": { "type": "string", "description": "Concise executive summary of the plan" },
                        "steps": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "title": { "type": "string" },
                                    "detail": { "type": "string" },
                                    "tool": { "type": "string" }
                                },
                                "required": ["title"]
                            }
                        }
                    },
                    "required": ["summary", "steps"]
                }),
            });
        }
        AgentMode::Execute => {
            specs.extend([
                LlmToolSpec {
                    name: "edit_file".to_string(),
                    description: "Applies an exact string replacement (`old_string` -> `new_string`) to an existing workspace file and stages the resulting unified diff hunk(s) into the IDE Diff Review queue. Must match uniquely unless `replace_all: true` is set.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Workspace-relative file path" },
                            "old_string": { "type": "string", "description": "Exact existing substring to replace" },
                            "new_string": { "type": "string", "description": "Replacement substring" },
                            "replace_all": { "type": "boolean", "description": "Replace every occurrence of old_string instead of requiring a single unique match" }
                        },
                        "required": ["file_path", "old_string", "new_string"]
                    }),
                },
                LlmToolSpec {
                    name: "write_file".to_string(),
                    description: "Stages a newly created workspace file (or full overwrite when `overwrite: true`) into the IDE Diff Review queue.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Workspace-relative path for the new file" },
                            "content": { "type": "string", "description": "Full text content for the new file" },
                            "overwrite": { "type": "boolean", "description": "Set true only if intentionally replacing an existing file" }
                        },
                        "required": ["file_path", "content"]
                    }),
                },
                LlmToolSpec {
                    name: "rename_symbol".to_string(),
                    description: "Performs a semantic LSP cross-file rename at a 1-based line and column and stages all resulting edits into the IDE Diff Review queue.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" },
                            "line": { "type": "integer", "minimum": 1 },
                            "column": { "type": "integer", "minimum": 1 },
                            "new_name": { "type": "string" }
                        },
                        "required": ["path", "line", "column", "new_name"]
                    }),
                },
                crate::agent_test_args::run_tests_tool_spec(),
                LlmToolSpec {
                    name: "run_command".to_string(),
                    description: "Executes a command strictly inside the host OS sandbox (writes confined to workspace, network disabled). Set `background: true` for long-running commands and inspect via `get_command_output`.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "command": { "type": "string" },
                            "args": { "type": "array", "items": { "type": "string" } },
                            "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 300 },
                            "background": { "type": "boolean", "description": "Run in background and return a job_id for get_command_output / stop_command" }
                        },
                        "required": ["command"]
                    }),
                },
                LlmToolSpec {
                    name: "get_command_output".to_string(),
                    description: "Fetches current stdout/stderr and exit status of a sandboxed background command started with `run_command(background: true)`.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "job_id": { "type": "string" },
                            "wait_ms": { "type": "integer", "minimum": 0, "maximum": 10000 }
                        },
                        "required": ["job_id"]
                    }),
                },
                LlmToolSpec {
                    name: "stop_command".to_string(),
                    description: "Terminates a running sandboxed background command by job_id.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "job_id": { "type": "string" }
                        },
                        "required": ["job_id"]
                    }),
                },
            ]);
        }
    }

    specs
}

/// Discovers `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md` in parent directories of `touched_rel_paths`
/// (excluding the workspace root itself, which is collected once into the stable cacheable prefix).
///
/// Entries are sorted deterministically by `(directory_depth, relative_path)` so prompt prefixes
/// remain stable across turns for provider prompt caching.
pub fn collect_scoped_rule_files(
    workspace_root: &Path,
    touched_rel_paths: &[String],
) -> ContextBundle {
    let mut candidate_dirs: BTreeSet<(usize, PathBuf)> = BTreeSet::new();
    for raw_rel in touched_rel_paths {
        let normalized = raw_rel.trim().replace('\\', "/");
        let clean = normalized.trim_start_matches("./").trim_start_matches('/');
        if clean.is_empty() {
            continue;
        }
        let mut rel_path = PathBuf::from(clean);
        while let Some(parent) = rel_path.parent() {
            if parent.as_os_str().is_empty() {
                break;
            }
            let depth = parent.components().count();
            candidate_dirs.insert((depth, parent.to_path_buf()));
            rel_path = parent.to_path_buf();
        }
    }

    let mut bundle = ContextBundle::default();
    let mut seen_files: BTreeSet<String> = BTreeSet::new();

    for (_depth, rel_dir) in candidate_dirs {
        for rule_name in PROJECT_RULE_FILES {
            let rel_file = rel_dir.join(rule_name);
            let rel_key = rel_file.to_string_lossy().replace('\\', "/");
            if !seen_files.insert(rel_key.clone()) {
                continue;
            }
            let Ok(abs) = dc_core::resolve_confined_relative_path(workspace_root, &rel_file) else {
                continue;
            };
            if !abs.is_file() {
                continue;
            }
            let Ok(preview) = read_text_preview(&abs, Some(MAX_RULE_FILE_BYTES)) else {
                continue;
            };
            if preview.is_binary {
                continue;
            }
            let (clean_content, _) = redact_agent_secrets(&preview.content);
            let id = format!(
                "scoped-rule-{}",
                rel_key.to_ascii_lowercase().replace(['/', '.'], "-")
            );
            bundle.add_item(ContextItem::new(
                id,
                ContextItemKind::ProjectRules,
                format!("@{rel_key}"),
                Some(rel_key),
                clean_content,
                true,
            ));
        }
    }

    bundle
}

/// Output of preparing a staged file edit (`edit_file`, `write_file`, or legacy `propose_edit`)
/// BEFORE user approval so the approval UI can display the exact unified diff.
#[derive(Debug, Clone)]
pub struct PreparedStagedEdit {
    pub patch: AiFilePatch,
    pub diff_preview: String,
    pub summary_msg: String,
}

/// Formats a compact, human-readable unified diff preview for an [`AiFilePatch`].
pub fn format_unified_diff_preview(patch: &AiFilePatch) -> String {
    let mut out = format!("--- a/{}\n+++ b/{}\n", patch.file_path, patch.file_path);
    for hunk in &patch.hunks {
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        ));
        for line in hunk.old_text.lines() {
            out.push('-');
            out.push_str(line);
            out.push('\n');
        }
        for line in hunk.new_text.lines() {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
        if out.chars().count() >= MAX_DIFF_PREVIEW_CHARS {
            let truncated: String = out.chars().take(MAX_DIFF_PREVIEW_CHARS).collect();
            return format!("{truncated}\n... [diff preview truncated]");
        }
    }
    out
}

/// Formats the concrete command invocation shown in the approval gate for `run_command`.
pub fn format_command_approval_preview(
    program: &str,
    args: &[String],
    background: bool,
    sandbox_label: &str,
) -> String {
    let mut line = String::from("$ ");
    line.push_str(program);
    for arg in args {
        line.push(' ');
        if arg.contains(' ') || arg.is_empty() {
            line.push('"');
            line.push_str(&arg.replace('"', "\\\""));
            line.push('"');
        } else {
            line.push_str(arg);
        }
    }
    if background {
        line.push_str("  [background]");
    }
    line.push_str(&format!("  (sandbox: {sandbox_label})"));
    line
}

/// Normalizes a workspace-relative path string consistently with forward slashes.
pub(crate) fn normalize_rel_path(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("./")
        .trim_start_matches('/')
        .replace('\\', "/")
}
