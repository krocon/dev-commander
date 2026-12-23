//! Canonical live tool catalog exposed by Dev Commander's IDE MCP Server.

use crate::models::McpIdeToolDescriptor;
use serde_json::{Value, json};

/// Full tool specification including JSON Schema for `tools/list`.
#[derive(Debug, Clone)]
pub struct IdeMcpToolSpec {
    pub descriptor: McpIdeToolDescriptor,
    pub input_schema: Value,
}

/// Canonical live tool catalog exposed by Dev Commander's IDE MCP Server.
///
/// Read-only tools (18) are active by default; write/execute tools (6) require explicit opt-in,
/// a trusted workspace, and interactive user approval per call.
pub fn ide_mcp_tool_catalog() -> Vec<IdeMcpToolSpec> {
    vec![
        // --- Editor (read-only) ---
        tool_spec(
            "ide_get_open_files",
            "List Open Editor Files",
            "Lists currently open editor tabs with paths, languages, dirty state, and line counts.",
            "editor",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_get_active_file",
            "Get Active Editor File",
            "Returns metadata, 1-based caret position, and selection range for the active editor buffer.",
            "editor",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_get_selection",
            "Read Active Selection",
            "Returns the currently selected text and 1-based line/column range in the active editor.",
            "editor",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_get_buffer_content",
            "Read Live Editor Buffer",
            "Reads the live (including unsaved) buffer content for an open or confined workspace file.",
            "editor",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative or absolute path inside the workspace. Defaults to active editor." },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                }
            }),
        ),
        tool_spec(
            "ide_open_file",
            "Open File in Editor",
            "Opens or focuses a confined workspace file in Dev Commander at an optional 1-based line and column.",
            "editor",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative or confined file path" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        ),
        tool_spec(
            "ide_show_diff",
            "Show Diff Preview",
            "Opens a non-destructive side-by-side diff preview in Dev Commander without modifying disk files.",
            "editor",
            true,
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "path": { "type": "string", "description": "Optional workspace file whose current content is used as left side" },
                    "leftContent": { "type": "string" },
                    "rightContent": { "type": "string" },
                    "leftLabel": { "type": "string" },
                    "rightLabel": { "type": "string" }
                },
                "required": ["rightContent"]
            }),
        ),
        // --- Language / LSP (read-only) ---
        tool_spec(
            "ide_get_diagnostics",
            "Get Live LSP Diagnostics",
            "Returns live LSP compiler/linter diagnostics for a specific file or the entire workspace.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional workspace-relative file path; omit for workspace diagnostics" }
                }
            }),
        ),
        tool_spec(
            "ide_go_to_definition",
            "Go to Definition (LSP)",
            "Resolves symbol definition locations via live LSP at 1-based line and column.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "line", "column"]
            }),
        ),
        tool_spec(
            "ide_find_references",
            "Find References (LSP)",
            "Finds all references to the symbol at 1-based line and column via live LSP.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 },
                    "includeDeclaration": { "type": "boolean", "default": true }
                },
                "required": ["path", "line", "column"]
            }),
        ),
        tool_spec(
            "ide_get_symbols",
            "Get Document or Workspace Symbols",
            "Returns outline symbols for a file (LSP / Tree-sitter) or searches workspace symbols by query.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path for document outline symbols" },
                    "query": { "type": "string", "description": "Optional query for workspace symbol search" }
                }
            }),
        ),
        tool_spec(
            "ide_get_hover",
            "Get Hover Type & Docs (LSP)",
            "Returns live LSP hover documentation and type signature at 1-based line and column.",
            "language",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "line", "column"]
            }),
        ),
        // --- Project (read-only) ---
        tool_spec(
            "ide_search_workspace",
            "Search Workspace (FTS5 & Symbols)",
            "Runs fast indexed full-text and symbol search via dc-index respecting .dcaiignore.",
            "project",
            true,
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 30 }
                },
                "required": ["query"]
            }),
        ),
        tool_spec(
            "codebase_search",
            "Hybrid Semantic Codebase Search",
            "Hybrid retrieval (FTS5 + local/consented vector embeddings + import/symbol graph) over Tree-sitter code chunks respecting .dcaiignore.",
            "project",
            true,
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Natural-language or code concept query" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 30, "default": 10 },
                    "pathPrefix": { "type": "string", "description": "Optional workspace-relative path prefix" },
                    "contextFiles": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional workspace-relative files for import-graph boost"
                    }
                },
                "required": ["query"]
            }),
        ),
        tool_spec(
            "ide_list_run_configs",
            "List Run Configurations & Scripts",
            "Lists configured IDE run configurations and discovered workspace package scripts.",
            "project",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        // --- Git (read-only) ---
        tool_spec(
            "ide_git_status",
            "Git Status",
            "Returns current branch, ahead/behind counts, and staged/unstaged/untracked paths.",
            "git",
            true,
            json!({ "type": "object", "properties": {} }),
        ),
        tool_spec(
            "ide_git_diff",
            "Git Diff",
            "Returns unified git diff for the working tree or a specific confined file.",
            "git",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "staged": { "type": "boolean", "default": false }
                }
            }),
        ),
        tool_spec(
            "ide_git_log",
            "Git Commit Log",
            "Returns recent git commits (hash, author, date, subject).",
            "git",
            true,
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }),
        ),
        tool_spec(
            "ide_git_blame",
            "Git Blame",
            "Returns line-by-line git blame metadata for a confined workspace file.",
            "git",
            true,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        ),
        // --- Debug (read-only) ---
        tool_spec(
            "ide_debug_get_state",
            "Inspect Active Debugger State",
            "Returns live DAP debug sessions, breakpoints, call stack frames, and local variables.",
            "debug",
            true,
            json!({
                "type": "object",
                "properties": {
                    "sessionId": { "type": "string", "description": "Optional specific debug session id" },
                    "frameId": { "type": "integer", "description": "Optional stack frame id to inspect variables" }
                }
            }),
        ),
        // --- Write / Execute Tools (disabled by default; require opt-in + Trust + User Approval) ---
        tool_spec(
            "ide_rename_symbol",
            "Rename Symbol (LSP)",
            "Performs cross-file LSP symbol rename across confined workspace files (requires approval).",
            "language",
            false,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "line": { "type": "integer", "minimum": 1 },
                    "column": { "type": "integer", "minimum": 1 },
                    "newName": { "type": "string" }
                },
                "required": ["path", "line", "column", "newName"]
            }),
        ),
        tool_spec(
            "ide_format_document",
            "Format Document (LSP)",
            "Formats a confined workspace document via live LSP and updates the buffer/file (requires approval).",
            "language",
            false,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }),
        ),
        tool_spec(
            "ide_run_tests",
            "Run Workspace Tests",
            "Executes workspace tests via dc-test (Vitest, Jest, Playwright, Node, Cargo, Nextest, pytest, unittest, JUnit 5 Maven/Gradle, Go, .NET, PHPUnit) and returns structured failures (message, Expected/Actual diff, truncated stack trace) (requires approval).",
            "project",
            false,
            json!({
                "type": "object",
                "properties": {
                    "filter": { "type": "string" }, "filePath": { "type": "string" }, "framework": { "type": "string" },
                    "affected": { "type": "boolean" }, "changedFiles": { "type": "array", "items": { "type": "string" } }, "failedOnly": { "type": "boolean" }
                }
            }),
        ),
        tool_spec(
            "ide_git_stage",
            "Git Stage File",
            "Stages a confined workspace file for commit via dc-git (requires approval).",
            "git",
            false,
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }),
        ),
        tool_spec(
            "ide_git_commit",
            "Git Commit Staged Changes",
            "Creates a git commit from currently staged changes (requires approval).",
            "git",
            false,
            json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" }
                },
                "required": ["message"]
            }),
        ),
        tool_spec(
            "ide_debug_evaluate",
            "Evaluate Debug Expression",
            "Evaluates an expression in the active DAP debug session frame (requires approval).",
            "debug",
            false,
            json!({
                "type": "object",
                "properties": {
                    "expression": { "type": "string" },
                    "sessionId": { "type": "string" },
                    "frameId": { "type": "integer" }
                },
                "required": ["expression"]
            }),
        ),
    ]
}

fn tool_spec(
    name: &str,
    title: &str,
    description: &str,
    category: &str,
    read_only: bool,
    input_schema: Value,
) -> IdeMcpToolSpec {
    IdeMcpToolSpec {
        descriptor: McpIdeToolDescriptor {
            name: name.to_string(),
            title: title.to_string(),
            description: description.to_string(),
            category: category.to_string(),
            read_only,
            requires_opt_in: !read_only,
        },
        input_schema,
    }
}

/// Returns descriptors of IDE MCP tools. When `opt_in` is false, returns empty (legacy opt-in API).
pub fn list_exposed_ide_tools(opt_in: bool) -> Vec<McpIdeToolDescriptor> {
    if !opt_in {
        return Vec::new();
    }
    ide_mcp_tool_catalog()
        .into_iter()
        .filter(|spec| spec.descriptor.read_only)
        .map(|spec| spec.descriptor)
        .collect()
}

/// Returns the active IDE MCP tools for the running server (`allow_write_tools == false` -> read-only only).
pub fn list_active_ide_tools(allow_write_tools: bool) -> Vec<McpIdeToolDescriptor> {
    ide_mcp_tool_catalog()
        .into_iter()
        .filter(|spec| allow_write_tools || spec.descriptor.read_only)
        .map(|spec| spec.descriptor)
        .collect()
}
