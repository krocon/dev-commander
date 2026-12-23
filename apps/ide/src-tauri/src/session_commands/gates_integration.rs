use super::runtime::{hub_store_dir, join_err, now_epoch_ms, persist_and_emit};
use crate::acp_commands::{paths_match, reload_open_buffers_for_path};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_ai::{
    AgentSessionHubEvent, GateCheckResult, MultiSessionStore, SessionCreatePrRequest,
    SessionGateConfig, SessionGateKind, SessionGateStatus, SessionGateSuiteResult,
    SessionIntegrationResult, SessionIntegrationStrategy, integrate_session_branch,
    run_sandboxed_gate,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::{CreatePullRequestRequest, CreatePullRequestResult, GitRepo, create_pull_request};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tauri::State;

struct TempWorktreeNodeModulesGuard {
    link_path: Option<PathBuf>,
}

impl TempWorktreeNodeModulesGuard {
    fn link_if_needed(effective_root: &Path, source_workspace_root: &Path) -> Self {
        if paths_match(effective_root, source_workspace_root) {
            return Self { link_path: None };
        }
        let target_nm = effective_root.join("node_modules");
        if target_nm.exists() || std::fs::symlink_metadata(&target_nm).is_ok() {
            return Self { link_path: None };
        }
        let source_nm = source_workspace_root.join("node_modules");
        if !source_nm.exists() {
            return Self { link_path: None };
        }
        let resolved_source = dc_core::canonicalize(&source_nm).unwrap_or(source_nm);
        if create_dir_symlink(&resolved_source, &target_nm).is_ok() {
            Self {
                link_path: Some(target_nm),
            }
        } else {
            Self { link_path: None }
        }
    }
}

impl Drop for TempWorktreeNodeModulesGuard {
    fn drop(&mut self) {
        if let Some(ref link) = self.link_path {
            #[cfg(windows)]
            let _ = std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link));
            #[cfg(unix)]
            let _ = std::fs::remove_file(link);
        }
    }
}

#[cfg(unix)]
fn create_dir_symlink(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

#[cfg(windows)]
fn create_dir_symlink(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(src, dst)
}

async fn run_dc_test_gate(effective_root: &Path, source_workspace_root: &Path) -> GateCheckResult {
    // Link `node_modules` into isolated JS/TS worktrees on a blocking thread (cleaned up below
    // on a blocking thread, with `Drop` kept as a panic/cancellation safety net).
    let eff_clone = effective_root.to_path_buf();
    let src_clone = source_workspace_root.to_path_buf();
    let mut nm_guard = tokio::task::spawn_blocking(move || {
        if eff_clone.join("package.json").is_file() {
            TempWorktreeNodeModulesGuard::link_if_needed(&eff_clone, &src_clone)
        } else {
            TempWorktreeNodeModulesGuard { link_path: None }
        }
    })
    .await
    .unwrap_or(TempWorktreeNodeModulesGuard { link_path: None });
    let result = crate::test_runner_helpers::run_structured_session_tests_gate(
        effective_root,
        source_workspace_root,
    )
    .await;
    if let Some(link) = nm_guard.link_path.take() {
        let _ = tokio::task::spawn_blocking(move || {
            #[cfg(windows)]
            let _ = std::fs::remove_dir(&link).or_else(|_| std::fs::remove_file(&link));
            #[cfg(unix)]
            let _ = std::fs::remove_file(&link);
        })
        .await;
    }
    result
}

fn detect_default_gate_command(root: &Path, kind: SessionGateKind) -> Option<String> {
    if root.join("package.json").is_file() {
        let raw = std::fs::read_to_string(root.join("package.json")).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let scripts = val.get("scripts")?.as_object()?;
        let runner = if root.join("pnpm-lock.yaml").is_file() {
            "pnpm"
        } else {
            "npm run"
        };
        match kind {
            SessionGateKind::Lint => {
                if scripts.contains_key("lint") {
                    return Some(format!("{runner} lint"));
                }
                if scripts.contains_key("format:check") {
                    return Some(format!("{runner} format:check"));
                }
            }
            SessionGateKind::Build => {
                if scripts.contains_key("build") {
                    return Some(format!("{runner} build"));
                }
                if scripts.contains_key("typecheck") {
                    return Some(format!("{runner} typecheck"));
                }
            }
            SessionGateKind::Tests => {}
        }
    }
    if root.join("Cargo.toml").is_file() {
        match kind {
            SessionGateKind::Lint => {
                return Some("cargo clippy --all-targets -- -D warnings".to_string());
            }
            SessionGateKind::Build => return Some("cargo check --all-targets".to_string()),
            SessionGateKind::Tests => {}
        }
    }
    None
}

#[tauri::command]
pub async fn agent_session_run_gates(
    workspace_root: String,
    session_id: String,
    gates: SessionGateConfig,
    state: State<'_, BackendState>,
) -> DcResult<SessionGateSuiteResult> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let sid_load = session_id.clone();
    let dir_load = dir.clone();
    let ws_load = ws.clone();
    let mut session = tokio::task::spawn_blocking(move || {
        MultiSessionStore::new(dir_load).load_session(&ws_load, &sid_load)
    })
    .await
    .map_err(join_err)??;

    let eff_root = PathBuf::from(&session.effective_root);
    // Serialize gate execution & temporary `node_modules` symlink management per worktree
    // so overlapping `agent_session_run_gates` calls never delete the symlink under a live run.
    let wt_lock = state.session_hub.worktree_gate_lock(&eff_root);
    let _wt_guard = wt_lock.lock().await;

    let mut suite = SessionGateSuiteResult::from_config(&gates);

    // Emit initial Running states for enabled gates.
    if gates.run_tests {
        suite.tests.status = SessionGateStatus::Running;
        suite.tests.summary = "Running tests...".to_string();
    }
    if gates.run_lint {
        suite.lint.status = SessionGateStatus::Running;
        suite.lint.summary = "Running lint...".to_string();
    }
    if gates.run_build {
        suite.build.status = SessionGateStatus::Running;
        suite.build.summary = "Running build...".to_string();
    }
    state.session_hub.emit(AgentSessionHubEvent::GatesUpdated {
        session_id: session_id.clone(),
        gates: suite.clone(),
    });

    // 1. Tests Gate (`dc-test` or custom sandboxed command)
    if gates.run_tests {
        suite.tests = if let Some(cmd) = gates
            .tests_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            run_sandboxed_gate(
                SessionGateKind::Tests,
                &eff_root,
                cmd,
                Duration::from_secs(180),
            )
            .await
        } else {
            run_dc_test_gate(&eff_root, &ws).await
        };
    }

    // 2. Lint / Format Gate (OS-sandboxed)
    if gates.run_lint {
        let eff_for_detect = eff_root.clone();
        let cmd = match gates
            .lint_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
        {
            Some(c) => Some(c),
            None => tokio::task::spawn_blocking(move || {
                detect_default_gate_command(&eff_for_detect, SessionGateKind::Lint)
            })
            .await
            .ok()
            .flatten(),
        };
        suite.lint = match cmd {
            Some(c) => {
                run_sandboxed_gate(
                    SessionGateKind::Lint,
                    &eff_root,
                    &c,
                    Duration::from_secs(180),
                )
                .await
            }
            None => GateCheckResult {
                kind: SessionGateKind::Lint,
                enabled: true,
                status: SessionGateStatus::Skipped,
                duration_ms: 0,
                summary: "No lint command configured or detected".to_string(),
                output_tail: String::new(),
                ran_at_ms: Some(now_epoch_ms()),
                test_report: None,
            },
        };
    }

    // 3. Build Gate (OS-sandboxed)
    if gates.run_build {
        let eff_for_detect = eff_root.clone();
        let cmd = match gates
            .build_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
        {
            Some(c) => Some(c),
            None => tokio::task::spawn_blocking(move || {
                detect_default_gate_command(&eff_for_detect, SessionGateKind::Build)
            })
            .await
            .ok()
            .flatten(),
        };
        suite.build = match cmd {
            Some(c) => {
                run_sandboxed_gate(
                    SessionGateKind::Build,
                    &eff_root,
                    &c,
                    Duration::from_secs(240),
                )
                .await
            }
            None => GateCheckResult {
                kind: SessionGateKind::Build,
                enabled: true,
                status: SessionGateStatus::Skipped,
                duration_ms: 0,
                summary: "No build command configured or detected".to_string(),
                output_tail: String::new(),
                ran_at_ms: Some(now_epoch_ms()),
                test_report: None,
            },
        };
    }

    suite.recompute_passed();
    session.gate_config = gates;
    session.gates = suite.clone();

    let hub = Arc::clone(&state.session_hub);
    let suite_out = suite.clone();
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        persist_and_emit(&store, &hub, &mut session);
        hub.emit(AgentSessionHubEvent::GatesUpdated {
            session_id,
            gates: suite,
        });
    })
    .await
    .map_err(join_err)?;

    Ok(suite_out)
}

#[tauri::command]
pub async fn agent_session_integrate(
    workspace_root: String,
    session_id: String,
    strategy: SessionIntegrationStrategy,
    commit_message: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<SessionIntegrationResult> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);

    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        let Some(wt_path) = sess.worktree_path.clone() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Cannot merge/rebase/cherry-pick a workspace-mode session without a worktree branch",
            ));
        };
        let Some(branch) = sess.branch_name.clone() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Session has no associated Git branch",
            ));
        };
        let base_commit = sess
            .base_commit
            .clone()
            .unwrap_or_else(|| "HEAD".to_string());

        let result = integrate_session_branch(
            &ws,
            Path::new(&wt_path),
            &branch,
            &base_commit,
            strategy,
            commit_message.as_deref(),
        )?;

        if result.integrated {
            sess.integrated_at_ms = Some(now_epoch_ms());
            sess.integration_strategy = Some(strategy);
            sess.status_detail = Some(format!("Integrated via {:?}", strategy));
            persist_and_emit(&store, &hub, &mut sess);

            // Refresh open editor buffers in the main workspace that were touched by the merge.
            if let Ok(changed) = GitRepo::new(&ws).list_changed_paths_against_rev(&base_commit) {
                for rel in changed {
                    reload_open_buffers_for_path(&editors, &lsp, &ws.join(&rel), None);
                }
            }
        }

        Ok(result)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_create_pr(
    request: SessionCreatePrRequest,
    state: State<'_, BackendState>,
) -> DcResult<CreatePullRequestResult> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&request.workspace_root);
    let hub = Arc::clone(&state.session_hub);

    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &request.session_id)?;
        let Some(branch) = sess.branch_name.clone() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Session has no associated Git branch for Pull Request creation",
            ));
        };
        if let Some(wt_path) = sess.worktree_path.as_deref() {
            let wt_repo = GitRepo::new(wt_path);
            let _ = wt_repo.stage_all_and_commit(&format!("feat(agent): {}", sess.title))?;
        }

        let pr_req = CreatePullRequestRequest {
            title: request.title,
            body: request.body,
            head_branch: branch,
            base_branch: request.base_branch.or_else(|| sess.base_branch.clone()),
            draft: request.draft,
            push_branch: request.push_branch,
        };
        let pr_res = create_pull_request(&ws, &pr_req)?;
        sess.pull_request_url = Some(pr_res.url.clone());
        sess.status_detail = Some(format!("PR created: {}", pr_res.url));
        persist_and_emit(&store, &hub, &mut sess);
        Ok(pr_res)
    })
    .await
    .map_err(join_err)?
}
