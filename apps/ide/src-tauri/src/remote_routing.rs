//! Transparent remote command routing helpers and [`RemoteAgentToolHost`] for `apps/ide/src-tauri`.
//!
//! When `state.connection.is_remote()` is `true`, existing Tauri IDE commands delegate cleanly
//! to these helpers so Explorer, Rope Editor, Search, Git, Shell PTY, LSP, Test Runner,
//! Debug Discovery, Built-in AI Agent, and ACP Agents all run transparently against `dc-server`
//! without altering a single byte of local workspace behavior.

use crate::commands::BackendState;
use crate::editor_commands::{BufferSummaryDto, EditorEditRequest, FrameWindowArgs};
use crate::trust::require_trusted_workspace;
use dc_acp::{AcpEvent, AcpPromptAttachment, AcpPromptTurnResult, AcpSessionInfo};
use dc_ai::agent_tools::{AgentToolHost, HostFuture, PreparedStagedEdit};
use dc_ai::remote_tools::RemoteToolOutput;
use dc_ai::{AiFilePatch, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult, WorkspaceSearchHit, WorkspaceSearchOptions};
use dc_editor_core::{LanguageId, ViewportFrame};
use dc_remote::{RemoteWorkspaceClient, SshTunnelManager};
use dc_shell::{ShellOutputChunk, ShellSessionInfo, SpawnShellRequest};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

/// Maps an editor [`LanguageId`] (and optional file path extension) to an LSP language identifier.
pub(crate) fn lsp_language_id_for(lang: LanguageId, path: Option<&Path>) -> &'static str {
    if let Some(p) = path
        && let Some(ext) = p.extension().and_then(|e| e.to_str())
    {
        match ext.to_ascii_lowercase().as_str() {
            "tsx" => return "typescriptreact",
            "jsx" => return "javascriptreact",
            "vue" => return "vue",
            "scss" => return "scss",
            "less" => return "less",
            "jsonc" => return "jsonc",
            _ => {}
        }
    }
    match lang {
        LanguageId::TypeScript => "typescript",
        LanguageId::JavaScript => "javascript",
        LanguageId::Rust => "rust",
        LanguageId::Python => "python",
        LanguageId::Java => "java",
        LanguageId::Html => "html",
        LanguageId::Css => "css",
        LanguageId::Json => "json",
        LanguageId::Svelte => "svelte",
        LanguageId::Sql => "sql",
        LanguageId::Xml => "xml",
        LanguageId::Markdown => "markdown",
        LanguageId::Dockerfile => "dockerfile",
        LanguageId::Toml => "toml",
        LanguageId::Yaml => "yaml",
        LanguageId::Http => "http",
        LanguageId::Go => "go",
        LanguageId::C => "c",
        LanguageId::Cpp => "cpp",
        LanguageId::CSharp => "csharp",
        LanguageId::Php => "php",
        LanguageId::Ruby => "ruby",
        LanguageId::Kotlin => "kotlin",
        LanguageId::Swift => "swift",
        LanguageId::Bash => "bash",
        LanguageId::Vue => "vue",
        LanguageId::GraphQl => "graphql",
        LanguageId::Lua => "lua",
        LanguageId::Zig => "zig",
        LanguageId::Hcl => "hcl",
        LanguageId::Protobuf => "protobuf",
        LanguageId::PlainText => "plaintext",
    }
}

/// Enforces Workspace Trust for the active remote `remote://...` session inside `spawn_blocking`.
///
/// Fails closed if no remote trust URI is present or the remote URI is untrusted.
pub(crate) async fn require_trusted_remote_conn(
    conn: &crate::backend_connection::BackendConnectionManager,
) -> DcResult<()> {
    let uri = conn.active_remote_trust_uri().ok_or_else(|| {
        DcError::new(
            DcErrorCode::PermissionDenied,
            "Active remote workspace has no valid trust scope",
        )
    })?;
    tokio::task::spawn_blocking(move || require_trusted_workspace(Path::new(&uri)))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Enforces Workspace Trust for the active remote session owned by `BackendState`.
pub(crate) async fn require_trusted_remote_session(state: &BackendState) -> DcResult<()> {
    require_trusted_remote_conn(&state.connection).await
}

/// Resolved local filesystem permissions for an AI command.
///
/// Guarantees strict local/remote isolation: whenever an AI command is authorized via an active
/// remote workspace (`is_remote_target == true`), `local_workspace_path` is ALWAYS `None` and
/// `allow_local_read_tools` is ALWAYS `false`, so a colliding untrusted local path (e.g. `/`,
/// `/tmp`, or a same-named local folder) is never read from local disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedAiWorkspaceAccess {
    pub local_workspace_path: Option<std::path::PathBuf>,
    pub allow_local_read_tools: bool,
    pub is_remote_target: bool,
}

/// Evaluates whether an AI command targets the active Remote Workspace or a Local Workspace,
/// enforces Workspace Trust inside `spawn_blocking`, and enforces strict local filesystem isolation.
pub(crate) async fn resolve_trusted_ai_workspace_access(
    workspace_root: Option<&str>,
    requested_read_tools: bool,
    state: &BackendState,
) -> DcResult<ResolvedAiWorkspaceAccess> {
    if state.connection.is_remote() {
        let explicit = workspace_root.map(str::trim).filter(|s| !s.is_empty());
        let targets_active_remote = match explicit {
            None => true,
            Some(ws) => {
                state
                    .connection
                    .status_dto()
                    .remote_workspace_root
                    .as_deref()
                    == Some(ws)
                    || state.connection.active_remote_trust_uri().as_deref() == Some(ws)
            }
        };
        if targets_active_remote {
            require_trusted_remote_session(state).await?;
            return Ok(ResolvedAiWorkspaceAccess {
                local_workspace_path: None,
                allow_local_read_tools: false,
                is_remote_target: true,
            });
        }
        let local_path = std::path::PathBuf::from(explicit.unwrap_or_default());
        let check_path = local_path.clone();
        tokio::task::spawn_blocking(move || require_trusted_workspace(&check_path))
            .await
            .map_err(|err| {
                DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
            })??;
        return Ok(ResolvedAiWorkspaceAccess {
            local_workspace_path: Some(local_path),
            allow_local_read_tools: requested_read_tools,
            is_remote_target: false,
        });
    }

    let explicit = workspace_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    let target = explicit
        .or_else(|| state.active_workspace_root())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::PermissionDenied,
                "No trusted workspace is active: action blocked in Restricted Mode.",
            )
        })?;
    let check_path = target.clone();
    tokio::task::spawn_blocking(move || require_trusted_workspace(&check_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    Ok(ResolvedAiWorkspaceAccess {
        local_workspace_path: Some(target),
        allow_local_read_tools: requested_read_tools,
        is_remote_target: false,
    })
}

/// Enforces Workspace Trust for AI/Agent commands when a Remote Workspace is active:
/// - If `workspace_root` is `None` or matches the active remote workspace root / trust URI,
///   verifies the active `remote://...` trust scope inside `spawn_blocking`.
/// - If `workspace_root` explicitly names a different (local) path, verifies THAT path locally
///   inside `spawn_blocking` so a trusted remote workspace can NEVER unlock an untrusted local path.
pub(crate) async fn require_trusted_remote_agent_target(
    workspace_root: Option<&str>,
    state: &BackendState,
) -> DcResult<()> {
    let explicit = workspace_root.map(str::trim).filter(|s| !s.is_empty());
    let targets_active_remote = match explicit {
        None => true,
        Some(ws) => {
            state
                .connection
                .status_dto()
                .remote_workspace_root
                .as_deref()
                == Some(ws)
                || state.connection.active_remote_trust_uri().as_deref() == Some(ws)
        }
    };
    if targets_active_remote {
        return require_trusted_remote_session(state).await;
    }
    let local_path = std::path::PathBuf::from(explicit.unwrap_or_default());
    tokio::task::spawn_blocking(move || require_trusted_workspace(&local_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Issues a typed JSON-RPC request against a specific [`BackendConnectionManager`].
pub(crate) async fn remote_call_conn<T: DeserializeOwned>(
    conn: &crate::backend_connection::BackendConnectionManager,
    method: &str,
    params: Value,
) -> DcResult<T> {
    let client = conn.active_client().await?;
    client.request(method, params).await
}

/// Issues a typed JSON-RPC request against the active remote `dc-server`.
pub(crate) async fn remote_call<T: DeserializeOwned>(
    state: &BackendState,
    method: &str,
    params: Value,
) -> DcResult<T> {
    remote_call_conn(&state.connection, method, params).await
}

/// Executes a remote `workspace_search` and streams every hit through `on_hit`.
pub(crate) async fn remote_workspace_search_conn(
    conn: &crate::backend_connection::BackendConnectionManager,
    options: &WorkspaceSearchOptions,
    on_hit: &Channel<WorkspaceSearchHit>,
) -> DcResult<usize> {
    let client = conn.active_client().await?;
    let val: Value = client
        .request(
            "search.workspace",
            json!({
                "searchId": format!("s-{}", std::process::id()),
                "options": options,
            }),
        )
        .await?;
    let hits: Vec<WorkspaceSearchHit> = val
        .get("hits")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let total_hits = hits.len();
    for hit in hits {
        let _ = on_hit.send(hit);
    }
    Ok(total_hits)
}

/// Routes `editor_apply_edit` to `dc-server` in strictly 1 RTT using the local editor mirror
/// for lossless dirty-buffer journaling (0 `editor.get_text` / 0 `editor.list_buffers` calls).
pub(crate) async fn remote_editor_apply_edit(
    state: &BackendState,
    buffer_id: &str,
    edit: &EditorEditRequest,
    window: Option<&FrameWindowArgs>,
) -> DcResult<ViewportFrame> {
    crate::remote_editor_mirror::remote_editor_apply_edit_1rtt(state, buffer_id, edit, window).await
}

/// Routes `editor_undo` / `editor_redo` to `dc-server` in strictly 1 RTT using the local mirror.
pub(crate) async fn remote_editor_undo_redo(
    state: &BackendState,
    buffer_id: &str,
    is_undo: bool,
    window: Option<&FrameWindowArgs>,
) -> DcResult<ViewportFrame> {
    crate::remote_editor_mirror::remote_editor_undo_redo_1rtt(state, buffer_id, is_undo, window)
        .await
}

/// Routes `editor_save_file` to `dc-server`, clears the buffer from the local dirty journal,
/// and marks the local mirror clean.
pub(crate) async fn remote_editor_save_file(
    state: &BackendState,
    buffer_id: &str,
    target_path: Option<&str>,
) -> DcResult<BufferSummaryDto> {
    crate::remote_editor_mirror::remote_editor_save_file_mirrored(state, buffer_id, target_path)
        .await
}

/// Spawns a PTY session on `dc-server` and relays streamed `ShellOutputChunk`s into Tauri `Channel`.
pub(crate) async fn remote_shell_spawn(
    state: &BackendState,
    request: SpawnShellRequest,
    on_output: Channel<ShellOutputChunk>,
) -> DcResult<ShellSessionInfo> {
    let client = state.connection.active_client().await?;
    let mut events_rx = client.subscribe_events();
    let info: ShellSessionInfo = client
        .request(
            "shell.spawn",
            serde_json::to_value(&request)
                .map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))?,
        )
        .await?;
    let target_sid = info.session_id.clone();

    tokio::spawn(async move {
        loop {
            match events_rx.recv().await {
                Ok(ev) if ev.stream == "shell" && ev.session_id == target_sid => {
                    if let Ok(chunk) = serde_json::from_value::<ShellOutputChunk>(ev.payload)
                        && on_output.send(chunk).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    Ok(info)
}

/// Starts an ACP v1 session on `dc-server` and tunnels `AcpEvent`s back through the single channel.
pub(crate) async fn remote_acp_start_session(
    state: &BackendState,
    session_id: String,
    agent_id: String,
    resume_acp_session_id: Option<String>,
    extra_env: BTreeMap<String, String>,
    on_event: Channel<AcpEvent>,
) -> DcResult<AcpSessionInfo> {
    let client = state.connection.active_client().await?;
    let mut events_rx = client.subscribe_events();
    let info: AcpSessionInfo = client
        .request(
            "acp.start_session",
            json!({
                "sessionId": session_id,
                "agentId": agent_id,
                "resumeAcpSessionId": resume_acp_session_id,
                "extraEnv": extra_env,
            }),
        )
        .await?;
    let target_sid = info.session_id.clone();

    tokio::spawn(async move {
        loop {
            match events_rx.recv().await {
                Ok(ev) if ev.stream == "acp" && ev.session_id == target_sid => {
                    if let Ok(acp_ev) = serde_json::from_value::<AcpEvent>(ev.payload)
                        && on_event.send(acp_ev).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    Ok(info)
}

pub(crate) async fn remote_acp_send_prompt(
    state: &BackendState,
    session_id: &str,
    prompt: &str,
    attachments: &[AcpPromptAttachment],
) -> DcResult<AcpPromptTurnResult> {
    remote_call(
        state,
        "acp.send_prompt",
        json!({
            "sessionId": session_id,
            "prompt": prompt,
            "attachments": attachments,
        }),
    )
    .await
}

/// [`AgentToolHost`] executing built-in AI Agent workspace, Git, LSP, and Test tools on the
/// connected remote `dc-server` while keeping LLM API keys & HTTP calls strictly local.
pub(crate) struct RemoteAgentToolHost {
    client: Arc<RemoteWorkspaceClient>,
}

impl RemoteAgentToolHost {
    pub(crate) fn new(client: Arc<RemoteWorkspaceClient>) -> Self {
        Self { client }
    }

    async fn call_remote_agent_tool(
        &self,
        tool_name: &str,
        arguments: Value,
        staged_patches: &BTreeMap<String, AiFilePatch>,
    ) -> Result<Value, String> {
        let resp: Value = self
            .client
            .request(
                "agent_tool.execute",
                json!({
                    "toolName": tool_name,
                    "arguments": arguments,
                    "stagedPatches": staged_patches,
                }),
            )
            .await
            .map_err(|e| e.message)?;
        if resp.get("ok").and_then(Value::as_bool) == Some(false) {
            let err = resp
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Remote agent tool failed")
                .to_string();
            return Err(err);
        }
        Ok(resp)
    }
}

impl AgentToolHost for RemoteAgentToolHost {
    fn get_diagnostics<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        let path_owned = rel_path.map(String::from);
        Box::pin(async move {
            let resp = self
                .call_remote_agent_tool(
                    "get_diagnostics",
                    json!({ "path": path_owned }),
                    &BTreeMap::new(),
                )
                .await?;
            Ok(resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("[]")
                .to_string())
        })
    }

    fn find_references<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
        _include_declaration: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        let path_owned = rel_path.to_string();
        Box::pin(async move {
            let resp = self
                .call_remote_agent_tool(
                    "find_references",
                    json!({ "path": path_owned, "line": line, "column": column }),
                    &BTreeMap::new(),
                )
                .await?;
            Ok(resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("[]")
                .to_string())
        })
    }

    fn go_to_definition<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
    ) -> HostFuture<'a, Result<String, String>> {
        let path_owned = rel_path.to_string();
        Box::pin(async move {
            let resp = self
                .call_remote_agent_tool(
                    "go_to_definition",
                    json!({ "path": path_owned, "line": line, "column": column }),
                    &BTreeMap::new(),
                )
                .await?;
            Ok(resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("[]")
                .to_string())
        })
    }

    fn run_tests<'a>(
        &'a self,
        _workspace_root: &'a Path,
        args: &dc_ai::agent_test_args::AgentRunTestsArgs<'a>,
        _cancel: &'a CancellationHandle,
    ) -> HostFuture<'a, Result<String, String>> {
        let file_path = args.file_path.map(String::from);
        let filter = args.filter.map(String::from);
        Box::pin(async move {
            let resp = self
                .call_remote_agent_tool(
                    "run_tests",
                    json!({ "file_path": file_path, "filter": filter }),
                    &BTreeMap::new(),
                )
                .await?;
            Ok(resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string())
        })
    }

    fn git_status<'a>(
        &'a self,
        _workspace_root: &'a Path,
    ) -> HostFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let resp = self
                .call_remote_agent_tool("git_status", json!({}), &BTreeMap::new())
                .await?;
            Ok(resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_string())
        })
    }

    fn git_diff<'a>(
        &'a self,
        _workspace_root: &'a Path,
        rel_path: Option<&'a str>,
        staged: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        let path_owned = rel_path.map(String::from);
        Box::pin(async move {
            let resp = self
                .call_remote_agent_tool(
                    "git_diff",
                    json!({ "path": path_owned, "staged": staged }),
                    &BTreeMap::new(),
                )
                .await?;
            Ok(resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string())
        })
    }

    fn execute_remote_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: &'a Value,
        staged_patches: &'a BTreeMap<String, AiFilePatch>,
    ) -> Option<HostFuture<'a, Result<RemoteToolOutput, String>>> {
        let name_owned = tool_name.to_string();
        let args_owned = arguments.clone();
        let patches_owned = staged_patches.clone();
        Some(Box::pin(async move {
            let resp = self
                .call_remote_agent_tool(&name_owned, args_owned, &patches_owned)
                .await?;
            let output = resp
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let ignored_count = resp
                .get("ignoredCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let redactions = resp.get("redactions").and_then(Value::as_u64).unwrap_or(0) as usize;
            let touched_path = resp
                .get("touchedPath")
                .and_then(Value::as_str)
                .map(String::from);
            let staged_edit = resp
                .get("patch")
                .and_then(|v| serde_json::from_value::<AiFilePatch>(v.clone()).ok())
                .map(|patch| PreparedStagedEdit {
                    patch,
                    diff_preview: resp
                        .get("diffPreview")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    summary_msg: output.clone(),
                });
            Ok(RemoteToolOutput {
                output,
                ignored_count,
                redactions,
                touched_path,
                staged_edit,
            })
        }))
    }
}

/// Helper creating an isolated [`SshTunnelManager`] for a new remote session.
pub(crate) fn new_session_tunnel_manager() -> Arc<SshTunnelManager> {
    Arc::new(SshTunnelManager::new())
}

/// Infers an LSP language identifier from a `file://` URI and optional editor language.
pub(crate) fn infer_language_for_uri(uri: &str, editor_lang: Option<&'static str>) -> String {
    if let Some(lang) = editor_lang {
        return lang.to_owned();
    }
    if let Some(path) = dc_lsp::file_uri_to_path(uri) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower == "dockerfile"
                || lower.starts_with("dockerfile.")
                || lower == "containerfile"
                || lower.starts_with("containerfile.")
            {
                return "dockerfile".to_owned();
            }
            if matches!(
                lower.as_str(),
                "gemfile" | "rakefile" | "guardfile" | "vagrantfile"
            ) {
                return "ruby".to_owned();
            }
            if matches!(lower.as_str(), "go.mod" | "go.work") {
                return "go".to_owned();
            }
            if lower == "package.swift" {
                return "swift".to_owned();
            }
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            return match ext.to_ascii_lowercase().as_str() {
                "ts" | "mts" | "cts" => "typescript",
                "tsx" => "typescriptreact",
                "js" | "mjs" | "cjs" => "javascript",
                "jsx" => "javascriptreact",
                "rs" => "rust",
                "py" | "pyi" | "pyw" => "python",
                "java" => "java",
                "html" | "htm" => "html",
                "css" | "scss" | "less" => "css",
                "json" | "jsonc" => "json",
                "vue" => "vue",
                "svelte" => "svelte",
                "sql" | "ddl" | "dml" => "sql",
                "go" => "go",
                "c" | "h" => "c",
                "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
                "cs" | "csx" => "csharp",
                "php" | "phtml" => "php",
                "rb" | "rake" | "gemspec" => "ruby",
                "kt" | "kts" => "kotlin",
                "swift" => "swift",
                "sh" | "bash" | "zsh" => "bash",
                "yaml" | "yml" => "yaml",
                "toml" => "toml",
                "dockerfile" | "containerfile" => "dockerfile",
                "graphql" | "gql" => "graphql",
                "lua" => "lua",
                "zig" | "zon" => "zig",
                "tf" | "tfvars" | "hcl" => "hcl",
                "proto" => "protobuf",
                _ => "plaintext",
            }
            .to_owned();
        }
    }
    "plaintext".to_owned()
}

fn paths_match_editor(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (dc_core::canonicalize(a), dc_core::canonicalize(b)) {
        return ca == cb;
    }
    false
}

/// Installs Rope-decoded LSP semantic tokens onto any open `EditorSession` matching `uri`.
pub(crate) fn install_semantic_tokens_for_uri(
    state: &BackendState,
    uri: &str,
    tokens: &[dc_lsp::LspDecodedSemanticToken],
) {
    let Some(target) = dc_lsp::file_uri_to_path(uri) else {
        return;
    };
    let converted: Vec<dc_editor_core::SemanticTokenSpan> = tokens
        .iter()
        .map(|tok| dc_editor_core::SemanticTokenSpan {
            line: tok.line as usize,
            start_col: tok.start_char as usize,
            length: tok.length as usize,
            token_type: dc_editor_core::SemanticTokenType::from_lsp_name(&tok.token_type),
            modifiers: tok
                .modifiers
                .iter()
                .filter_map(|m| dc_editor_core::SemanticTokenModifier::from_lsp_name(m))
                .collect(),
        })
        .collect();

    state.editors.for_each_session(|_, session| {
        if session
            .document()
            .path()
            .is_some_and(|p| paths_match_editor(p, &target))
        {
            session.set_semantic_tokens(converted.clone());
        }
    });
}

/// Installs server-provided LSP folding ranges onto every open `EditorSession` matching `uri`.
pub(crate) fn install_folding_ranges_for_uri(
    state: &BackendState,
    uri: &str,
    ranges: &[dc_lsp::LspFoldingRange],
) {
    let Some(target) = dc_lsp::file_uri_to_path(uri) else {
        return;
    };
    let converted: Vec<dc_editor_core::FoldRange> = ranges
        .iter()
        .filter(|r| r.end_line > r.start_line)
        .map(|r| {
            let kind = match r.kind {
                Some(dc_lsp::LspFoldingRangeKind::Comment) => dc_editor_core::FoldKind::Comment,
                Some(dc_lsp::LspFoldingRangeKind::Imports) => dc_editor_core::FoldKind::Imports,
                Some(dc_lsp::LspFoldingRangeKind::Region) => dc_editor_core::FoldKind::Region,
                None => dc_editor_core::FoldKind::Block,
            };
            let span_lines = r.end_line.saturating_sub(r.start_line);
            let label = r
                .collapsed_text
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| match kind {
                    dc_editor_core::FoldKind::Comment => format!("/* ... ({span_lines} lines) */"),
                    dc_editor_core::FoldKind::Imports => format!("imports ({span_lines} lines)"),
                    dc_editor_core::FoldKind::Region => format!("region ({span_lines} lines)"),
                    _ => format!("... ({span_lines} lines)"),
                });
            dc_editor_core::FoldRange {
                start_line: r.start_line as usize,
                end_line: r.end_line as usize,
                kind,
                label,
                collapsed: false,
            }
        })
        .collect();

    state.editors.for_each_session(|_, session| {
        if session
            .document()
            .path()
            .is_some_and(|p| paths_match_editor(p, &target))
        {
            session.set_lsp_fold_ranges(converted.clone());
        }
    });
}
