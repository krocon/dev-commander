//! Agent-Loop v2 tool specifications, exact string-replacement file edits, fast regex `grep`
//! and `glob`, sandboxed foreground/background command execution, scoped directory rule loading,
//! and the Tauri-free [`AgentToolHost`] trait for IDE-native LSP/Test/Git tools (`crates/dc-ai`).

use crate::agent::{
    AgentSessionEngine, AgentToolKind, AiFilePatch, AiIgnoreRules, glob_match, redact_agent_secrets,
};
use crate::agent_session::AgentMode;
use crate::models::{ContextBundle, ContextItem, ContextItemKind, LlmToolSpec};
use crate::providers::PROJECT_RULE_FILES;
use crate::sandbox::{BackgroundJobManager, SandboxPolicy, execute_in_sandbox};
use crate::transport::CancellationHandle;
use dc_core::{DcError, DcErrorCode, DcResult, read_text_preview};
use dc_index::WorkspaceIndexStore;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

pub(crate) const MAX_TOOL_OUTPUT_CHARS: usize = 16_000;
const MAX_GREP_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_GREP_REGEX_SIZE: usize = 4 * 1024 * 1024;
const MAX_RULE_FILE_BYTES: usize = 64 * 1024;
const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 30;
const MAX_COMMAND_TIMEOUT_SECS: u64 = 300;
const MAX_DIFF_PREVIEW_CHARS: usize = 4_000;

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
        _filter: Option<&'a str>,
        _file_path: Option<&'a str>,
        _framework: Option<&'a str>,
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
                LlmToolSpec {
                    name: "run_tests".to_string(),
                    description: "Runs workspace unit/integration tests via dc-test (Vitest, Jest, Cargo, Node test) and returns structured pass/fail results.".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "filter": { "type": "string", "description": "Optional test name filter" },
                            "file_path": { "type": "string", "description": "Optional workspace-relative test file path" },
                            "framework": { "type": "string", "description": "Optional framework hint (vitest, cargo, jest, nodeTest)" }
                        }
                    }),
                },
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

/// Reads a file slice (`read_file`), checking staged overlay first, then disk, while enforcing
/// `.dcaiignore`, path confinement, and secret redaction.
pub fn execute_read_file(
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<(String, usize, usize, Option<String>), String> {
    execute_read_file_in_workspace(
        engine.workspace_root(),
        engine.ignore_rules(),
        staged_patches,
        args,
    )
}

/// Owned-path variant of [`execute_read_file`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_read_file_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<(String, usize, usize, Option<String>), String> {
    let rel_raw = args
        .get("path")
        .or_else(|| args.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if rel_raw.is_empty() {
        return Err("read_file requires a non-empty path".to_string());
    }
    let rel = normalize_rel_path(rel_raw);
    if ignore_rules.is_ignored(&rel) {
        return Err("File excluded by .dcaiignore / .aiignore".to_string());
    }

    let (raw, redactions) = if let Some(patch) = staged_patches.get(&rel) {
        let (clean, red) = redact_agent_secrets(&patch.proposed_content);
        (clean, red)
    } else {
        let confined = dc_core::resolve_confined_path(workspace_root, Path::new(&rel))
            .map_err(|e| e.message)?;
        let text =
            fs::read_to_string(&confined).map_err(|e| DcError::from_io(e, &confined).message)?;
        redact_agent_secrets(&text)
    };

    let start_line = args
        .get("start_line")
        .or_else(|| args.get("startLine"))
        .and_then(Value::as_u64)
        .map(|v| v.max(1) as usize);
    let end_line = args
        .get("end_line")
        .or_else(|| args.get("endLine"))
        .and_then(Value::as_u64)
        .map(|v| v.max(1) as usize);

    let total_lines = raw.lines().count();
    let content = if start_line.is_some() || end_line.is_some() {
        let start = start_line.unwrap_or(1);
        let end = end_line.unwrap_or(total_lines.max(start));
        if start > end {
            return Err(format!(
                "Invalid line range: start_line ({start}) > end_line ({end})"
            ));
        }
        let body = raw
            .lines()
            .enumerate()
            .filter_map(|(idx, line)| {
                let line_no = idx + 1;
                (line_no >= start && line_no <= end).then(|| format!("{line_no}: {line}"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("[{rel} lines {start}..={end} of {total_lines}]\n{body}")
    } else {
        raw
    };

    Ok((truncate_tool_output(&content), 0, redactions, Some(rel)))
}

/// Prepares an exact string-replacement edit (`edit_file`) against the staged overlay (or disk)
/// without writing directly to disk. Enforces uniqueness unless `replace_all: true`.
pub fn prepare_edit_file(
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<PreparedStagedEdit, String> {
    let file_path_raw = args
        .get("file_path")
        .or_else(|| args.get("filePath"))
        .or_else(|| args.get("path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if file_path_raw.is_empty() {
        return Err("edit_file requires a non-empty file_path".to_string());
    }
    let rel = normalize_rel_path(file_path_raw);
    if engine.is_path_ignored(&rel) {
        return Err("Refusing to edit file excluded by .dcaiignore / .aiignore".to_string());
    }
    let old_string = args
        .get("old_string")
        .or_else(|| args.get("oldString"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let new_string = args
        .get("new_string")
        .or_else(|| args.get("newString"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let replace_all = args
        .get("replace_all")
        .or_else(|| args.get("replaceAll"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if old_string.is_empty() {
        return Err(
            "edit_file requires a non-empty old_string (use write_file to create a new file)"
                .to_string(),
        );
    }
    if old_string == new_string {
        return Err("edit_file old_string and new_string are identical (no-op)".to_string());
    }

    let abs = engine.resolve_confined_path(&rel).map_err(|e| e.message)?;
    let (original_disk, current_base) = if let Some(existing_patch) = staged_patches.get(&rel) {
        (
            existing_patch.original_content.clone(),
            existing_patch.proposed_content.clone(),
        )
    } else {
        if !abs.is_file() {
            return Err(format!(
                "File '{rel}' does not exist (use write_file to create a new file)"
            ));
        }
        let disk = fs::read_to_string(&abs)
            .map_err(|err| format!("Failed to read '{rel}' for edit_file: {err}"))?;
        (disk.clone(), disk)
    };

    let match_count = current_base.matches(old_string).count();
    if match_count == 0 {
        return Err(format!(
            "edit_file failed: old_string was not found in '{rel}'. Read the file with read_file and provide the exact target text."
        ));
    }
    if !replace_all && match_count > 1 {
        return Err(format!(
            "edit_file failed: old_string matched {match_count} locations in '{rel}'. Provide more surrounding context for a unique match or set replace_all: true."
        ));
    }

    let updated = if replace_all {
        current_base.replace(old_string, new_string)
    } else {
        current_base.replacen(old_string, new_string, 1)
    };

    let patch = AiFilePatch::from_contents(rel.clone(), original_disk, updated);
    let diff_preview = format_unified_diff_preview(&patch);
    let summary_msg = format!(
        "Staged edit_file for {} ({} replacement(s), +{} / -{}, {} hunk(s)) in Diff Review queue",
        patch.file_path,
        match_count,
        patch.added_lines,
        patch.removed_lines,
        patch.hunks.len()
    );

    Ok(PreparedStagedEdit {
        patch,
        diff_preview,
        summary_msg,
    })
}

/// Prepares a new file creation (or explicit overwrite) (`write_file`) staged into the Review-Queue.
pub fn prepare_write_file(
    engine: &AgentSessionEngine,
    staged_patches: &BTreeMap<String, AiFilePatch>,
    args: &Value,
) -> Result<PreparedStagedEdit, String> {
    let file_path_raw = args
        .get("file_path")
        .or_else(|| args.get("filePath"))
        .or_else(|| args.get("path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if file_path_raw.is_empty() {
        return Err("write_file requires a non-empty file_path".to_string());
    }
    let rel = normalize_rel_path(file_path_raw);
    if engine.is_path_ignored(&rel) {
        return Err("Refusing to write file excluded by .dcaiignore / .aiignore".to_string());
    }
    let content = args
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| "write_file requires a string 'content' parameter".to_string())?;
    let overwrite = args
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let abs = engine.resolve_confined_path(&rel).map_err(|e| e.message)?;
    let exists_on_disk = abs.is_file();
    let exists_staged = staged_patches.contains_key(&rel);
    if (exists_on_disk || exists_staged) && !overwrite {
        return Err(format!(
            "write_file refused: '{rel}' already exists. Use edit_file for surgical edits or set overwrite: true."
        ));
    }

    let original_disk = if let Some(existing_patch) = staged_patches.get(&rel) {
        existing_patch.original_content.clone()
    } else if exists_on_disk {
        fs::read_to_string(&abs).unwrap_or_default()
    } else {
        String::new()
    };

    let patch = AiFilePatch::from_contents(rel.clone(), original_disk, content.to_string());
    let diff_preview = format_unified_diff_preview(&patch);
    let summary_msg = format!(
        "Staged write_file for {} (+{} / -{}, {} hunk(s)) in Diff Review queue",
        patch.file_path,
        patch.added_lines,
        patch.removed_lines,
        patch.hunks.len()
    );

    Ok(PreparedStagedEdit {
        patch,
        diff_preview,
        summary_msg,
    })
}

/// Fast regex workspace search (`grep`) with optional path and glob filtering, `.dcaiignore`
/// enforcement, binary skipping, and secret redaction.
pub fn execute_grep(
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    execute_grep_in_workspace(engine.workspace_root(), engine.ignore_rules(), args)
}

/// Owned-path variant of [`execute_grep`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_grep_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if pattern.is_empty() {
        return Err("grep requires a non-empty regex pattern".to_string());
    }
    let case_insensitive = args
        .get("case_insensitive")
        .or_else(|| args.get("caseInsensitive"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .size_limit(MAX_GREP_REGEX_SIZE)
        .build()
        .map_err(|err| format!("Invalid regex pattern '{pattern}': {err}"))?;

    let subpath = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".");
    let glob_filter = args
        .get("glob")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\\', "/"));
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, 200) as usize;

    let search_root = match subpath {
        Some(sub) => {
            dc_core::resolve_confined_path(workspace_root, Path::new(sub)).map_err(|e| e.message)?
        }
        None => workspace_root.to_path_buf(),
    };
    if !search_root.exists() {
        return Err(format!(
            "grep target path does not exist: {}",
            search_root.display()
        ));
    }

    let mut hits = Vec::new();
    let mut ignored_count = 0usize;
    let mut redactions = 0usize;

    let files = collect_walk_files(
        workspace_root,
        &search_root,
        ignore_rules,
        glob_filter.as_deref(),
        5_000,
        &mut ignored_count,
    );

    'outer: for (rel, abs) in files {
        let Ok(meta) = fs::metadata(&abs) else {
            continue;
        };
        if meta.len() > MAX_GREP_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&abs) else {
            continue;
        };
        // Skip binary files containing NUL bytes.
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                let (clean_line, red) = redact_agent_secrets(line.trim());
                redactions = redactions.saturating_add(red);
                let clipped: String = clean_line.chars().take(240).collect();
                hits.push(format!("{rel}:{}: {clipped}", idx + 1));
                if hits.len() >= limit {
                    break 'outer;
                }
            }
        }
    }

    let output = if hits.is_empty() {
        format!("No grep matches for /{pattern}/.")
    } else {
        hits.join("\n")
    };
    Ok((truncate_tool_output(&output), ignored_count, redactions))
}

/// Workspace file finder (`glob`) matching paths with our ReDoS-free O(P*T) glob matcher.
pub fn execute_glob(engine: &AgentSessionEngine, args: &Value) -> Result<(String, usize), String> {
    execute_glob_in_workspace(engine.workspace_root(), engine.ignore_rules(), args)
}

/// Owned-path variant of [`execute_glob`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_glob_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    args: &Value,
) -> Result<(String, usize), String> {
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if pattern.is_empty() {
        return Err("glob requires a non-empty pattern".to_string());
    }
    let normalized_pat = pattern.trim_start_matches("./").replace('\\', "/");
    let subpath = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 500) as usize;

    let base = match subpath {
        Some(sub) => {
            dc_core::resolve_confined_path(workspace_root, Path::new(sub)).map_err(|e| e.message)?
        }
        None => workspace_root.to_path_buf(),
    };
    if !base.exists() {
        return Err(format!("glob base path does not exist: {}", base.display()));
    }

    let mut ignored = 0usize;
    let files = collect_walk_files(
        workspace_root,
        &base,
        ignore_rules,
        Some(&normalized_pat),
        limit,
        &mut ignored,
    );

    if files.is_empty() {
        Ok((format!("No files matched glob '{pattern}'."), ignored))
    } else {
        let lines: Vec<String> = files.into_iter().map(|(rel, _)| rel).collect();
        Ok((lines.join("\n"), ignored))
    }
}

/// Lists non-ignored files in a directory (`list_files`).
pub fn execute_list_files(
    engine: &AgentSessionEngine,
    args: &Value,
) -> Result<(String, usize), String> {
    execute_list_files_in_workspace(engine.workspace_root(), engine.ignore_rules(), args)
}

/// Owned-path variant of [`execute_list_files`] safe to run inside `tokio::task::spawn_blocking`.
pub fn execute_list_files_in_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    args: &Value,
) -> Result<(String, usize), String> {
    let subpath = args
        .get("path")
        .or_else(|| args.get("subpath"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 200) as usize;
    let base = match subpath {
        Some(sub) => {
            dc_core::resolve_confined_path(workspace_root, Path::new(sub)).map_err(|e| e.message)?
        }
        None => workspace_root.to_path_buf(),
    };
    if !base.is_dir() {
        return Err(format!(
            "Target directory does not exist: {}",
            base.display()
        ));
    }
    let mut ignored = 0usize;
    let files = collect_walk_files(
        workspace_root,
        &base,
        ignore_rules,
        None,
        limit,
        &mut ignored,
    );
    let lines: Vec<String> = files.into_iter().map(|(rel, _)| rel).collect();
    Ok((lines.join("\n"), ignored))
}

/// Hybrid semantic + FTS5 + import-graph codebase search (`codebase_search`).
///
/// Respects `.dcaiignore`/`.aiignore`, redacts secrets, and reports honestly whether
/// vector embeddings (`hybrid`) or `fts5Only` retrieval was used.
pub async fn execute_codebase_search(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    embed_config: Option<&dc_index::EmbeddingConfig>,
    embed_api_key: Option<&str>,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if query.is_empty() {
        return Err("codebase_search requires a non-empty query".to_string());
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(10)
        .clamp(1, 30) as usize;
    let path_prefix = args
        .get("path_prefix")
        .or_else(|| args.get("pathPrefix"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let context_files: Vec<String> = args
        .get("context_files")
        .or_else(|| args.get("contextFiles"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let options = dc_index::HybridSearchOptions {
        limit,
        context_files,
        path_prefix,
    };

    let result = if let Some(db) = index_db_path {
        // Ensure index has been populated at least once.
        let db_init = db.to_path_buf();
        let ws_init = workspace_root.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(mut store) = WorkspaceIndexStore::open(&db_init)
                && store.stats().map(|s| s.indexed_files == 0).unwrap_or(false)
            {
                let _ = store.index_workspace(&ws_init, None);
            }
        })
        .await;

        let default_disabled = dc_index::EmbeddingConfig {
            provider: dc_index::EmbeddingProviderKind::Disabled,
            ..dc_index::EmbeddingConfig::default()
        };
        let cfg = embed_config.unwrap_or(&default_disabled);
        let owned_ignore = ignore_rules.clone();
        dc_index::hybrid_search_async(db, query, cfg, embed_api_key, options, move |rel| {
            owned_ignore.is_ignored(rel)
        })
        .await
        .map_err(|e| e.message)?
    } else {
        let ws_owned = workspace_root.to_path_buf();
        let q_owned = query.to_string();
        let owned_ignore = ignore_rules.clone();
        tokio::task::spawn_blocking(move || {
            let mut store = WorkspaceIndexStore::open_in_memory().map_err(|e| e.message)?;
            let _ = store.index_workspace(&ws_owned, None);
            dc_index::hybrid_search_with_vector(&store, &q_owned, "", None, &options, |rel| {
                owned_ignore.is_ignored(rel)
            })
            .map_err(|e| e.message)
        })
        .await
        .map_err(|e| format!("codebase_search task failed: {e}"))??
    };

    let mut redactions = 0usize;
    let mode_label = match result.mode {
        dc_index::SemanticIndexMode::Hybrid => "hybrid (FTS5 + vector + import-graph)",
        dc_index::SemanticIndexMode::Fts5Only => "fts5Only (FTS5 + symbol + import-graph)",
    };

    let mut out = format!(
        "codebase_search mode={mode_label} chunks={}/{} elapsed={}ms\n",
        result.embedded_chunks, result.total_chunks, result.elapsed_ms
    );
    if let Some(notice) = &result.notice {
        out.push_str(&format!("note: {notice}\n"));
    }
    if result.hits.is_empty() {
        out.push_str(&format!("No matches for '{query}'."));
    } else {
        for (idx, hit) in result.hits.iter().enumerate() {
            let (clean_snip, red) = redact_agent_secrets(&hit.snippet);
            redactions = redactions.saturating_add(red);
            let sym = hit.symbol_name.as_deref().unwrap_or("(block)");
            let vec_part = hit
                .vector_score
                .map(|v| format!(" vec={v:.3}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "\n[{}] {}:{}-{} {} (score={:.4}{vec_part}, reasons={})\n{}\n",
                idx + 1,
                hit.rel_path,
                hit.start_line,
                hit.end_line,
                sym,
                hit.score,
                hit.match_reasons.join(", "),
                clean_snip
            ));
        }
    }

    Ok((
        truncate_tool_output(&out),
        result.ignored_filtered as usize,
        redactions,
    ))
}

/// Searches workspace index (`dc-index` FTS5 + symbols).
pub fn execute_search_workspace(
    workspace_root: &Path,
    ignore_rules: &AiIgnoreRules,
    index_db_path: Option<&Path>,
    args: &Value,
) -> Result<(String, usize, usize), String> {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if query.is_empty() {
        return Err("search_workspace requires a non-empty query".to_string());
    }
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 50) as usize;
    let mut store = match index_db_path {
        Some(path) => WorkspaceIndexStore::open(path).map_err(|e| e.message)?,
        None => WorkspaceIndexStore::open_in_memory().map_err(|e| e.message)?,
    };
    if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 {
        let _ = store.index_workspace(workspace_root, None);
    }

    let mut excluded = 0usize;
    let mut redactions = 0usize;
    let mut lines = Vec::new();
    if let Ok(syms) = store.search_symbols(query, limit) {
        for sym in syms {
            if ignore_rules.is_ignored(&sym.rel_path) {
                excluded = excluded.saturating_add(1);
                continue;
            }
            lines.push(format!(
                "[symbol] {}:{} {} ({:?})",
                sym.rel_path, sym.line, sym.name, sym.kind
            ));
        }
    }
    if let Ok(hits) = store.search_fulltext(query, limit) {
        for hit in hits {
            if ignore_rules.is_ignored(&hit.rel_path) {
                excluded = excluded.saturating_add(1);
                continue;
            }
            let (clean_snip, red) = redact_agent_secrets(&hit.snippet);
            redactions = redactions.saturating_add(red);
            lines.push(format!("[match] {}: {}", hit.rel_path, clean_snip));
        }
    }
    let text = if lines.is_empty() {
        format!("No workspace index matches for '{query}'.")
    } else {
        truncate_tool_output(&lines.join("\n"))
    };
    Ok((text, excluded, redactions))
}

/// Executes `run_command` **exclusively** through the OS sandbox from Prompt 009
/// (`execute_in_sandbox` for foreground, [`BackgroundJobManager::spawn`] for `background: true`).
/// Never falls back to an unsandboxed `Command::new`.
pub async fn execute_sandboxed_command_v2(
    engine: &AgentSessionEngine,
    bg_jobs: &BackgroundJobManager,
    args: &Value,
) -> Result<String, String> {
    let program = args
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if program.is_empty() || program.contains('\0') {
        return Err("run_command requires a non-empty command program".to_string());
    }
    let cmd_args: Vec<String> = args
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let timeout_secs = args
        .get("timeout_secs")
        .or_else(|| args.get("timeoutSecs"))
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_COMMAND_TIMEOUT_SECS)
        .clamp(1, MAX_COMMAND_TIMEOUT_SECS);
    let background = args
        .get("background")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let policy = SandboxPolicy::new(engine.workspace_root(), Duration::from_secs(timeout_secs));
    if background {
        let snap = bg_jobs.spawn(&policy, program, &cmd_args).await?;
        let text = serde_json::to_string_pretty(&json!({
            "jobId": snap.job_id,
            "command": snap.command,
            "running": snap.running,
            "sandboxed": snap.sandboxed,
            "backend": snap.backend,
            "message": format!("Started sandboxed background job {}. Poll with get_command_output(job_id=\"{}\") or stop with stop_command.", snap.job_id, snap.job_id),
        }))
        .unwrap_or_else(|_| format!("Started background job {}", snap.job_id));
        return Ok(text);
    }

    let result = execute_in_sandbox(&policy, program, &cmd_args).await?;
    let combined = if result.stderr.trim().is_empty() {
        format!(
            "exit_code={} (sandboxed={}, backend={:?})\n{}",
            result.exit_code, result.sandboxed, result.backend, result.stdout
        )
    } else {
        format!(
            "exit_code={} (sandboxed={}, backend={:?})\nstdout:\n{}\nstderr:\n{}",
            result.exit_code, result.sandboxed, result.backend, result.stdout, result.stderr
        )
    };
    let (clean, _) = redact_agent_secrets(&combined);
    Ok(truncate_tool_output(&clean))
}

/// Polls output of a running or finished sandboxed background job (`get_command_output`).
pub async fn execute_get_command_output(
    bg_jobs: &BackgroundJobManager,
    args: &Value,
) -> Result<String, String> {
    let job_id = args
        .get("job_id")
        .or_else(|| args.get("jobId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if job_id.is_empty() {
        return Err("get_command_output requires a non-empty job_id".to_string());
    }
    let wait_ms = args
        .get("wait_ms")
        .or_else(|| args.get("waitMs"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(10_000);
    let snap = bg_jobs.get_output(job_id, wait_ms).await?;
    let (clean_stdout, _) = redact_agent_secrets(&snap.stdout);
    let (clean_stderr, _) = redact_agent_secrets(&snap.stderr);
    let mut out = format!(
        "job_id={} running={} exit_code={:?} killed={} sandboxed={}\n",
        snap.job_id, snap.running, snap.exit_code, snap.killed, snap.sandboxed
    );
    if !clean_stdout.is_empty() {
        out.push_str("stdout:\n");
        out.push_str(&clean_stdout);
        if !clean_stdout.ends_with('\n') {
            out.push('\n');
        }
    }
    if !clean_stderr.is_empty() {
        out.push_str("stderr:\n");
        out.push_str(&clean_stderr);
        if !clean_stderr.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(truncate_tool_output(&out))
}

/// Terminates a sandboxed background job (`stop_command`).
pub async fn execute_stop_command(
    bg_jobs: &BackgroundJobManager,
    args: &Value,
) -> Result<String, String> {
    let job_id = args
        .get("job_id")
        .or_else(|| args.get("jobId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if job_id.is_empty() {
        return Err("stop_command requires a non-empty job_id".to_string());
    }
    let snap = bg_jobs.kill(job_id).await?;
    Ok(format!(
        "Stopped background job {} (running={}, killed={}, exit_code={:?})",
        snap.job_id, snap.running, snap.killed, snap.exit_code
    ))
}

fn collect_walk_files(
    workspace_root: &Path,
    start: &Path,
    ignore_rules: &AiIgnoreRules,
    glob_filter: Option<&str>,
    limit: usize,
    ignored_count: &mut usize,
) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if start.is_file() {
        if let Ok(rel) = start.strip_prefix(workspace_root) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ignore_rules.is_ignored(&rel_str) {
                *ignored_count = ignored_count.saturating_add(1);
            } else if matches_optional_glob(glob_filter, &rel_str) {
                out.push((rel_str, start.to_path_buf()));
            }
        }
        return out;
    }

    let mut stack = vec![start.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        // Push directories in reverse so popping visits them in deterministic sorted order.
        let mut subdirs = Vec::new();
        for child in children {
            if out.len() >= limit {
                break;
            }
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular" | ".venv"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Ok(rel) = child.strip_prefix(workspace_root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ignore_rules.is_ignored(&rel_str) {
                *ignored_count = ignored_count.saturating_add(1);
                continue;
            }
            if meta.is_dir() {
                subdirs.push(child);
            } else if meta.is_file() && matches_optional_glob(glob_filter, &rel_str) {
                out.push((rel_str, child));
            }
        }
        for sub in subdirs.into_iter().rev() {
            stack.push(sub);
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn matches_optional_glob(glob_filter: Option<&str>, rel_path: &str) -> bool {
    let Some(pat) = glob_filter else {
        return true;
    };
    if glob_match(pat, rel_path) {
        return true;
    }
    if !pat.contains('/')
        && let Some(base) = rel_path.rsplit('/').next()
    {
        return glob_match(pat, base);
    }
    false
}

pub(crate) fn truncate_tool_output(text: &str) -> String {
    if text.chars().count() <= MAX_TOOL_OUTPUT_CHARS {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
        format!("{truncated}\n... [truncated]")
    }
}

/// Helper to validate 1-based LSP coordinates from tool arguments.
pub(crate) fn parse_line_col_args(args: &Value) -> Result<(String, u32, u32), String> {
    let path = args
        .get("path")
        .or_else(|| args.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if path.is_empty() {
        return Err("Tool requires a non-empty workspace-relative 'path'".to_string());
    }
    let line = args
        .get("line")
        .and_then(Value::as_u64)
        .filter(|&v| v >= 1)
        .ok_or_else(|| "Tool requires a 1-based integer 'line'".to_string())? as u32;
    let column =
        args.get("column")
            .and_then(Value::as_u64)
            .filter(|&v| v >= 1)
            .ok_or_else(|| "Tool requires a 1-based integer 'column'".to_string())? as u32;
    Ok((normalize_rel_path(path), line, column))
}

/// Helper returning a `DcError` when an invalid path escapes the workspace.
pub fn ensure_confined_workspace_path(workspace_root: &Path, rel: &str) -> DcResult<PathBuf> {
    let norm = normalize_rel_path(rel);
    if norm.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Relative workspace path must not be empty",
        ));
    }
    dc_core::resolve_confined_relative_path(workspace_root, Path::new(&norm))
}
