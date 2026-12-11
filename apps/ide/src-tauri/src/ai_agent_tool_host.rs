//! Real IDE subsystem host bridging `dc-ai` Agent-Loop v2 tools to live LSP (`dc-lsp`),
//! native test runner (`dc-test`), Git (`dc-git`), and active remote `dc-server` sessions.

use crate::commands::BackendState;
use crate::editor_commands::sync_session_mutations_to_lsp;
use crate::remote_routing::lsp_language_id_for;
use dc_ai::{AgentToolHost, CancellationHandle, HostFileEdit, HostFuture};
use dc_core::resolve_confined_path;
use dc_git::GitRepo;
use dc_lsp::{
    LocationQueryKind, LspDocumentChangeStep, LspOrchestrator, LspPosition,
    apply_editor_text_edits, effective_ordered_steps, file_uri_to_path, path_to_file_uri,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

fn paths_match_host(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (dc_core::canonicalize(a), dc_core::canonicalize(b)) {
        return ca == cb;
    }
    false
}

/// Real IDE subsystem host bridging `dc-ai` Agent-Loop v2 tools to live LSP (`dc-lsp`),
/// native test runner (`dc-test`), and Git (`dc-git`) inside `apps/ide/src-tauri`.
pub(crate) struct IdeAgentToolHost {
    lsp: Arc<LspOrchestrator>,
    editors: Arc<dc_editor_core::EditorSessionStore>,
    connection: Arc<crate::backend_connection::BackendConnectionManager>,
}

impl IdeAgentToolHost {
    pub(crate) fn from_state(state: &BackendState) -> Self {
        Self {
            lsp: Arc::clone(&state.lsp),
            editors: Arc::clone(&state.editors),
            connection: Arc::clone(&state.connection),
        }
    }

    fn sync_abs_path_to_lsp(&self, abs_path: &Path) -> (String, Option<&'static str>) {
        let uri = path_to_file_uri(abs_path);
        let mut detected_lang: Option<&'static str> = None;

        for (_, handle) in self.editors.snapshot_handles() {
            if let Ok(mut session) = handle.lock()
                && session
                    .document()
                    .path()
                    .is_some_and(|p| paths_match_host(p, abs_path))
            {
                let lang = lsp_language_id_for(session.language(), Some(abs_path));
                detected_lang = Some(lang);
                sync_session_mutations_to_lsp(&mut session, &self.lsp);
                if !session.large_file_profile().disable_lsp_sync
                    && self.lsp.ropes().get_open(&uri).is_none()
                {
                    let _ =
                        self.lsp
                            .sync_open_document(&uri, lang, session.document().rope().clone());
                }
                break;
            }
        }

        self.lsp.ensure_document_synced(&uri, detected_lang);
        (uri, detected_lang)
    }

    fn rel_display_path(workspace_root: &Path, target: &Path) -> String {
        let root_canon =
            dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let target_canon = dc_core::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
        target_canon
            .strip_prefix(&root_canon)
            .unwrap_or(&target_canon)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

impl AgentToolHost for IdeAgentToolHost {
    fn get_diagnostics<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: Option<&'a str>,
    ) -> HostFuture<'a, Result<String, String>> {
        if self.connection.is_remote() {
            let conn = Arc::clone(&self.connection);
            let rel_owned = rel_path.map(String::from);
            let ws_owned = workspace_root.to_path_buf();
            return Box::pin(async move {
                let client = conn.active_client().await.map_err(|e| e.message)?;
                let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
                remote
                    .get_diagnostics(&ws_owned, rel_owned.as_deref())
                    .await
            });
        }
        Box::pin(async move {
            let mut diagnostics =
                if let Some(rel) = rel_path.map(str::trim).filter(|s| !s.is_empty()) {
                    let confined = resolve_confined_path(workspace_root, Path::new(rel))
                        .map_err(|e| e.message)?;
                    let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
                    let mut diags = self.lsp.diagnostics_for_uri(&uri);
                    if diags.is_empty()
                        && let Ok(pulled) = self.lsp.pull_document_diagnostics(&uri, lang).await
                    {
                        diags = pulled.diagnostics;
                    }
                    diags
                } else {
                    let root_canon = dc_core::canonicalize(workspace_root)
                        .unwrap_or_else(|_| workspace_root.to_path_buf());
                    self.lsp
                        .all_diagnostics()
                        .into_iter()
                        .filter(|d| {
                            file_uri_to_path(&d.uri).is_some_and(|p| {
                                let canon = dc_core::canonicalize(&p).unwrap_or(p);
                                canon.starts_with(&root_canon)
                            })
                        })
                        .collect()
                };

            if diagnostics.is_empty() {
                return Ok("No LSP diagnostics reported.".to_string());
            }

            diagnostics.sort_by(|a, b| {
                a.uri
                    .cmp(&b.uri)
                    .then_with(|| a.range.start.line.cmp(&b.range.start.line))
                    .then_with(|| a.range.start.column.cmp(&b.range.start.column))
            });

            let mut lines = Vec::new();
            for d in diagnostics.iter().take(200) {
                let path_str = file_uri_to_path(&d.uri)
                    .map(|p| Self::rel_display_path(workspace_root, &p))
                    .unwrap_or_else(|| d.uri.clone());
                let code = d
                    .code
                    .as_deref()
                    .map(|c| format!(" ({c})"))
                    .unwrap_or_default();
                let source = d
                    .source
                    .as_deref()
                    .map(|s| format!("[{s}] "))
                    .unwrap_or_default();
                lines.push(format!(
                    "{}:{}:{} [{:?}]{} {}{}",
                    path_str,
                    d.range.start.line,
                    d.range.start.column,
                    d.severity,
                    code,
                    source,
                    d.message.replace('\n', " ")
                ));
            }
            if diagnostics.len() > 200 {
                lines.push(format!("... ({} total diagnostics)", diagnostics.len()));
            }
            Ok(lines.join("\n"))
        })
    }

    fn find_references<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
        include_declaration: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        if self.connection.is_remote() {
            return Box::pin(crate::remote_dev_routing::remote_agent_find_references(
                Arc::clone(&self.connection),
                workspace_root.to_path_buf(),
                rel_path.to_string(),
                line,
                column,
                include_declaration,
            ));
        }
        Box::pin(async move {
            let confined = resolve_confined_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let locations = self
                .lsp
                .merged_locations(
                    &uri,
                    lang,
                    LocationQueryKind::References {
                        include_declaration,
                    },
                    LspPosition {
                        line: line.max(1),
                        column: column.max(1),
                    },
                )
                .await
                .map_err(|e| e.message)?;

            if locations.is_empty() {
                return Ok("No references found.".to_string());
            }
            let lines: Vec<String> = locations
                .iter()
                .take(200)
                .map(|loc| {
                    let display = file_uri_to_path(&loc.uri)
                        .map(|p| Self::rel_display_path(workspace_root, &p))
                        .unwrap_or_else(|| loc.uri.clone());
                    format!(
                        "{}:{}:{}",
                        display, loc.range.start.line, loc.range.start.column
                    )
                })
                .collect();
            Ok(lines.join("\n"))
        })
    }

    fn go_to_definition<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
    ) -> HostFuture<'a, Result<String, String>> {
        if self.connection.is_remote() {
            return Box::pin(crate::remote_dev_routing::remote_agent_go_to_definition(
                Arc::clone(&self.connection),
                workspace_root.to_path_buf(),
                rel_path.to_string(),
                line,
                column,
            ));
        }
        Box::pin(async move {
            let confined = resolve_confined_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let locations = self
                .lsp
                .merged_locations(
                    &uri,
                    lang,
                    LocationQueryKind::Definition,
                    LspPosition {
                        line: line.max(1),
                        column: column.max(1),
                    },
                )
                .await
                .map_err(|e| e.message)?;

            if locations.is_empty() {
                return Ok("No definition found.".to_string());
            }
            let lines: Vec<String> = locations
                .iter()
                .take(100)
                .map(|loc| {
                    let display = file_uri_to_path(&loc.uri)
                        .map(|p| Self::rel_display_path(workspace_root, &p))
                        .unwrap_or_else(|| loc.uri.clone());
                    format!(
                        "{}:{}:{}",
                        display, loc.range.start.line, loc.range.start.column
                    )
                })
                .collect();
            Ok(lines.join("\n"))
        })
    }

    fn rename_symbol<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: &'a str,
        line: u32,
        column: u32,
        new_name: &'a str,
    ) -> HostFuture<'a, Result<Vec<HostFileEdit>, String>> {
        if self.connection.is_remote() {
            return Box::pin(crate::remote_dev_routing::remote_agent_rename_symbol(
                Arc::clone(&self.connection),
                rel_path.to_string(),
                line,
                column,
                new_name.to_string(),
            ));
        }
        Box::pin(async move {
            let confined = resolve_confined_path(workspace_root, Path::new(rel_path))
                .map_err(|e| e.message)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let Some(ws_edit) = self
                .lsp
                .rename(
                    &uri,
                    lang,
                    LspPosition {
                        line: line.max(1),
                        column: column.max(1),
                    },
                    new_name,
                )
                .await
                .map_err(|e| e.message)?
            else {
                return Ok(Vec::new());
            };

            let steps = effective_ordered_steps(&ws_edit);
            let mut per_file: BTreeMap<String, (String, String)> = BTreeMap::new();
            for step in steps {
                if let LspDocumentChangeStep::TextEdits {
                    uri: edit_uri,
                    edits,
                } = step
                {
                    let Some(target) = file_uri_to_path(&edit_uri) else {
                        continue;
                    };
                    let confined_target =
                        resolve_confined_path(workspace_root, &target).map_err(|e| e.message)?;
                    let rel_key = Self::rel_display_path(workspace_root, &confined_target);
                    let (original, current) = if let Some((orig, cur)) = per_file.get(&rel_key) {
                        (orig.clone(), cur.clone())
                    } else {
                        let initial = self
                            .lsp
                            .ropes()
                            .get_open(&edit_uri)
                            .map(|r| r.to_string())
                            .or_else(|| std::fs::read_to_string(&confined_target).ok())
                            .unwrap_or_default();
                        (initial.clone(), initial)
                    };
                    let updated = apply_editor_text_edits(&current, &edits);
                    per_file.insert(rel_key, (original, updated));
                }
            }

            let out = per_file
                .into_iter()
                .filter(|(_, (orig, proposed))| orig != proposed)
                .map(
                    |(file_path, (original_content, proposed_content))| HostFileEdit {
                        file_path,
                        original_content,
                        proposed_content,
                    },
                )
                .collect();
            Ok(out)
        })
    }

    fn run_tests<'a>(
        &'a self,
        workspace_root: &'a Path,
        args: &dc_ai::agent_test_args::AgentRunTestsArgs<'a>,
        cancel: &'a CancellationHandle,
    ) -> HostFuture<'a, Result<String, String>> {
        let owned = dc_ai::agent_test_args::OwnedAgentRunTestsArgs {
            filter: args.filter.map(ToString::to_string),
            file_path: args.file_path.map(ToString::to_string),
            framework: args.framework.map(ToString::to_string),
            affected: args.affected,
            changed_files: args.changed_files.to_vec(),
            failed_only: args.failed_only,
        };
        if self.connection.is_remote() {
            let conn = Arc::clone(&self.connection);
            let ws_owned = workspace_root.to_path_buf();
            return Box::pin(async move {
                crate::remote_dev_routing::remote_agent_run_tests(conn, ws_owned, owned, cancel)
                    .await
            });
        }
        Box::pin(async move {
            crate::test_runner_helpers::execute_agent_run_tests(
                workspace_root,
                &owned.as_borrowed(),
                cancel,
            )
            .await
        })
    }

    fn git_status<'a>(
        &'a self,
        workspace_root: &'a Path,
    ) -> HostFuture<'a, Result<String, String>> {
        if self.connection.is_remote() {
            return Box::pin(crate::remote_dev_routing::remote_agent_git_status(
                Arc::clone(&self.connection),
                workspace_root.to_path_buf(),
            ));
        }
        Box::pin(async move {
            let ws = workspace_root.to_path_buf();
            tokio::task::spawn_blocking(move || {
                let status = GitRepo::new(ws).status().map_err(|e| e.message)?;
                let branch = status.branch.as_deref().unwrap_or("(detached)");
                let mut lines = vec![format!(
                    "Branch: {branch} (ahead {}, behind {}, conflicts={})",
                    status.ahead, status.behind, status.has_conflicts
                )];
                if status.files.is_empty() {
                    lines.push("Working tree clean.".to_string());
                } else {
                    for f in status.files.iter().take(200) {
                        lines.push(format!(
                            "{:?} [staged={}, unstaged={}] {}",
                            f.status, f.staged, f.unstaged, f.path
                        ));
                    }
                }
                Ok(lines.join("\n"))
            })
            .await
            .map_err(|e| format!("git_status task join error: {e}"))?
        })
    }

    fn git_diff<'a>(
        &'a self,
        workspace_root: &'a Path,
        rel_path: Option<&'a str>,
        staged: bool,
    ) -> HostFuture<'a, Result<String, String>> {
        if self.connection.is_remote() {
            return Box::pin(crate::remote_dev_routing::remote_agent_git_diff(
                Arc::clone(&self.connection),
                workspace_root.to_path_buf(),
                rel_path.map(String::from),
                staged,
            ));
        }
        Box::pin(async move {
            let ws = workspace_root.to_path_buf();
            let confined_rel = if let Some(rp) = rel_path.map(str::trim).filter(|s| !s.is_empty()) {
                let confined =
                    resolve_confined_path(workspace_root, Path::new(rp)).map_err(|e| e.message)?;
                Some(Self::rel_display_path(workspace_root, &confined))
            } else {
                None
            };
            tokio::task::spawn_blocking(move || {
                let mut args: Vec<String> = vec!["diff".to_string()];
                if staged {
                    args.push("--cached".to_string());
                }
                if let Some(rel) = confined_rel {
                    args.push("--".to_string());
                    args.push(rel);
                }
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let mut cmd = std::process::Command::new("git");
                dc_git::apply_hardened_git_args(&mut cmd, &arg_refs);
                let out = cmd
                    .current_dir(&ws)
                    .env("LC_ALL", "C")
                    .env("GIT_TERMINAL_PROMPT", "0")
                    .output()
                    .map_err(|e| format!("Failed to invoke git diff: {e}"))?;
                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(format!("git diff failed: {}", stderr.trim()));
                }
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                if text.trim().is_empty() {
                    Ok("No diff output.".to_string())
                } else {
                    Ok(text)
                }
            })
            .await
            .map_err(|e| format!("git_diff task join error: {e}"))?
        })
    }

    fn execute_remote_tool<'a>(
        &'a self,
        tool_name: &'a str,
        arguments: &'a serde_json::Value,
        staged_patches: &'a BTreeMap<String, dc_ai::AiFilePatch>,
    ) -> Option<HostFuture<'a, Result<dc_ai::remote_tools::RemoteToolOutput, String>>> {
        if !self.connection.is_remote() {
            return None;
        }
        let conn = Arc::clone(&self.connection);
        let tool_owned = tool_name.to_string();
        let args_owned = arguments.clone();
        let patches_owned = staged_patches.clone();
        Some(Box::pin(async move {
            let client = conn.active_client().await.map_err(|e| e.message)?;
            let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
            match remote.execute_remote_tool(&tool_owned, &args_owned, &patches_owned) {
                Some(fut) => fut.await,
                None => Err(format!("Remote tool '{tool_owned}' unavailable")),
            }
        }))
    }
}
