use super::host::{IdeMcpHostImpl, load_ai_ignore, rel_display_path};
use super::join_err;
use crate::trust::require_trusted_workspace;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::DebugEvaluateContext;
use dc_git::{CommitFilter, GitRepo};
use serde_json::{Value, json};

impl IdeMcpHostImpl {
    pub(super) async fn tool_git_status(&self) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let ws_clone = ws_root.clone();
        let mut status = tokio::task::spawn_blocking(move || GitRepo::new(ws_clone).status())
            .await
            .map_err(join_err)??;
        let rules = load_ai_ignore(&ws_root);
        status.files.retain(|e| !rules.is_ignored(&e.path));
        Ok(serde_json::to_value(status).unwrap_or(Value::Null))
    }

    pub(super) async fn tool_git_diff(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let staged = arguments
            .get("staged")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if let Some(p_str) = req_path {
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let rel = rel_display_path(&ws_root, &confined);
            let ws_clone = ws_root.clone();
            let rel_clone = rel.clone();
            let diff = tokio::task::spawn_blocking(move || {
                GitRepo::new(ws_clone).diff_file_unified(&rel_clone, staged)
            })
            .await
            .map_err(join_err)??;
            return Ok(json!({ "path": rel, "staged": staged, "diff": diff }));
        }

        let ws_clone = ws_root.clone();
        let patch = tokio::task::spawn_blocking(move || {
            let repo = GitRepo::new(ws_clone.clone());
            let status = repo.status()?;
            let rules = load_ai_ignore(&ws_clone);
            let mut combined = String::new();
            for entry in status.files.iter().take(40) {
                if rules.is_ignored(&entry.path) {
                    continue;
                }
                if let Ok(d) = repo.diff_file_unified(&entry.path, staged)
                    && !d.trim().is_empty()
                {
                    combined.push_str(&d);
                    if !combined.ends_with('\n') {
                        combined.push('\n');
                    }
                }
            }
            Ok::<String, DcError>(combined)
        })
        .await
        .map_err(join_err)??;
        Ok(json!({ "staged": staged, "diff": patch }))
    }

    pub(super) async fn tool_git_log(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 100) as usize;
        let ws_clone = ws_root.clone();
        let rows = tokio::task::spawn_blocking(move || {
            let filter = CommitFilter {
                limit: Some(limit),
                ..CommitFilter::default()
            };
            GitRepo::new(ws_clone).log_commits(&filter)
        })
        .await
        .map_err(join_err)??;
        Ok(json!({ "commits": rows }))
    }

    pub(super) async fn tool_git_blame(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        require_trusted_workspace(&ws_root)?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        let rel = rel_display_path(&ws_root, &confined);
        let start_line = arguments
            .get("startLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);
        let end_line = arguments
            .get("endLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);

        let ws_clone = ws_root.clone();
        let rel_clone = rel.clone();
        let lines = tokio::task::spawn_blocking(move || {
            GitRepo::new(ws_clone).blame_file(&rel_clone, None)
        })
        .await
        .map_err(join_err)??;

        let filtered: Vec<_> = lines
            .into_iter()
            .filter(|b| {
                let ln = b.line_number;
                start_line.is_none_or(|s| ln >= s) && end_line.is_none_or(|e| ln <= e)
            })
            .take(500)
            .collect();
        Ok(json!({ "path": rel, "blame": filtered }))
    }

    pub(super) async fn tool_debug_get_state(&self, arguments: &Value) -> DcResult<Value> {
        let requested_sid = arguments
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let requested_frame = arguments.get("frameId").and_then(Value::as_u64);

        let sessions = self.debug_manager.list_sessions().await;
        let target_sid = requested_sid
            .map(ToOwned::to_owned)
            .or_else(|| sessions.first().map(|s| s.session_id.clone()));

        let mut scopes_json = Vec::new();
        if let Some(ref sid) = target_sid
            && let Ok(client) = self.debug_manager.get_client(sid).await
        {
            let snap = client.snapshot();
            let frame_id = requested_frame.or_else(|| snap.stack_frames.first().map(|f| f.id));
            if let Some(fid) = frame_id
                && let Ok(scopes) = client.scopes(fid).await
            {
                for scope in scopes {
                    let vars = if scope.variables_reference > 0 {
                        client
                            .variables(scope.variables_reference)
                            .await
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    scopes_json.push(json!({
                        "name": scope.name,
                        "variablesReference": scope.variables_reference,
                        "variables": vars,
                    }));
                }
            }
        }

        Ok(json!({
            "sessions": sessions,
            "activeSessionId": target_sid,
            "scopes": scopes_json,
        }))
    }

    pub(super) async fn tool_run_tests(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let ws_trust = ws_root.clone();
        tokio::task::spawn_blocking(move || require_trusted_workspace(&ws_trust))
            .await
            .map_err(join_err)??;
        crate::test_runner_helpers::execute_mcp_run_tests(&ws_root, arguments).await
    }

    pub(super) async fn tool_git_stage(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        let rel = rel_display_path(&ws_root, &confined);
        let ws_clone = ws_root.clone();
        let rel_clone = rel.clone();
        tokio::task::spawn_blocking(move || GitRepo::new(ws_clone).stage_file(&rel_clone))
            .await
            .map_err(join_err)??;
        Ok(json!({ "staged": true, "path": rel }))
    }

    pub(super) async fn tool_git_commit(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let message = arguments
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'message'"))?
            .to_string();
        let ws_clone = ws_root.clone();
        let commit_hash =
            tokio::task::spawn_blocking(move || GitRepo::new(ws_clone).commit(&message, false))
                .await
                .map_err(join_err)??;
        Ok(json!({ "committed": true, "hash": commit_hash }))
    }

    pub(super) async fn tool_debug_evaluate(&self, arguments: &Value) -> DcResult<Value> {
        let expression = arguments
            .get("expression")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "Missing required 'expression'")
            })?;
        let requested_sid = arguments
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let requested_frame = arguments.get("frameId").and_then(Value::as_u64);

        let sessions = self.debug_manager.list_sessions().await;
        let sid = requested_sid
            .map(ToOwned::to_owned)
            .or_else(|| sessions.first().map(|s| s.session_id.clone()))
            .ok_or_else(|| DcError::new(DcErrorCode::NotFound, "No active debug session"))?;
        let client = self.debug_manager.get_client(&sid).await?;
        let frame_id =
            requested_frame.or_else(|| client.snapshot().stack_frames.first().map(|f| f.id));
        let eval = client
            .evaluate(expression, frame_id, DebugEvaluateContext::Repl)
            .await?;
        Ok(json!({
            "sessionId": sid,
            "expression": expression,
            "result": eval,
        }))
    }
}
