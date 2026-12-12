use super::*;

#[tauri::command]
pub async fn diff_compute(
    left: String,
    right: String,
    options: Option<DiffOptions>,
) -> DcResult<FullDiffResult> {
    tokio::task::spawn_blocking(move || compute_diff(&left, &right, &options.unwrap_or_default()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn diff_merge_three_way(
    base: String,
    left: String,
    right: String,
) -> DcResult<MergeResult> {
    tokio::task::spawn_blocking(move || merge_three_way(&base, &left, &right))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

// --- Prompt 015: Docker & Registry Explorer ---

#[tauri::command]
pub async fn git_status(repo_path: String) -> DcResult<GitStatusSummary> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(&conn, "git.status", serde_json::json!({}))
            .await;
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).status()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_log_graph(
    repo_path: String,
    filter: Option<CommitFilter>,
) -> DcResult<Vec<CommitGraphRow>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.log_graph",
            serde_json::json!({ "filter": filter }),
        )
        .await;
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).log_commits(&filter.unwrap_or_default())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_branches(repo_path: String) -> DcResult<Vec<BranchRef>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.branches",
            serde_json::json!({}),
        )
        .await;
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_branches_and_tags()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_commit_detail(repo_path: String, hash: String) -> DcResult<CommitDetail> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).commit_detail(&hash)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_worktrees(repo_path: String) -> DcResult<Vec<WorktreeInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_worktrees()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 012: npm/pnpm & Frameworks ---

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileDiffPairDto {
    pub path: String,
    pub left_label: String,
    pub right_label: String,
    pub left_content: String,
    pub right_content: String,
}

#[tauri::command]
pub async fn git_checkout_branch(repo_path: String, name: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).checkout_branch(&name)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_create_branch(
    repo_path: String,
    name: String,
    start_point: Option<String>,
    checkout: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).create_branch(&name, start_point.as_deref(), checkout.unwrap_or(true))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_delete_branch(
    repo_path: String,
    name: String,
    force: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).delete_branch(&name, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_merge_branch(repo_path: String, branch: String) -> DcResult<MergeBranchResult> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).merge_branch(&branch)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stage_file(repo_path: String, file_path: String) -> DcResult<()> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call_conn(
            &conn,
            "git.stage",
            serde_json::json!({ "paths": [file_path] }),
        )
        .await?;
        return Ok(());
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stage_file(&file_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_unstage_file(repo_path: String, file_path: String) -> DcResult<()> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call_conn(
            &conn,
            "git.unstage",
            serde_json::json!({ "paths": [file_path] }),
        )
        .await?;
        return Ok(());
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).unstage_file(&file_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_commit(
    repo_path: String,
    message: String,
    amend: Option<bool>,
    sign: Option<bool>,
) -> DcResult<String> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.commit",
            serde_json::json!({
                "message": message,
                "amend": amend.unwrap_or(false),
                "sign": sign.unwrap_or(false),
            }),
        )
        .await;
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).commit_with_options(
            &message,
            amend.unwrap_or(false),
            sign.unwrap_or(false),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_add_worktree(
    repo_path: String,
    worktree_path: String,
    branch: String,
    create_branch: bool,
) -> DcResult<WorktreeInfo> {
    let path = PathBuf::from(repo_path);
    let wt = PathBuf::from(worktree_path);
    tokio::task::spawn_blocking(move || {
        let wt_resolved = if wt.is_absolute() { wt } else { path.join(&wt) };
        require_trusted_workspace(&path)?;
        require_trusted_workspace(&wt_resolved)?;
        GitRepo::new(path).add_worktree(&wt_resolved, &branch, create_branch)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_remove_worktree(
    repo_path: String,
    worktree_path: String,
    force: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    let wt = PathBuf::from(worktree_path);
    tokio::task::spawn_blocking(move || {
        let wt_resolved = if wt.is_absolute() { wt } else { path.join(&wt) };
        require_trusted_workspace(&path)?;
        require_trusted_workspace(&wt_resolved)?;
        GitRepo::new(path).remove_worktree(&wt_resolved, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_push(
    repo_path: String,
    message: Option<String>,
    include_untracked: Option<bool>,
    keep_index: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_push_with_options(
            message.as_deref(),
            include_untracked.unwrap_or(false),
            keep_index.unwrap_or(false),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_list(repo_path: String) -> DcResult<Vec<StashEntry>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_list()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_pop(repo_path: String, index: usize) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_pop(index)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_create_patch(
    repo_path: String,
    commit_or_range: Option<String>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).create_patch(commit_or_range.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_blame_file(
    repo_path: String,
    file_path: String,
    revision: Option<String>,
) -> DcResult<Vec<BlameLine>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.blame",
            serde_json::json!({ "filePath": file_path, "revision": revision }),
        )
        .await;
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).blame_file(&file_path, revision.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_file_history(
    repo_path: String,
    file_path: String,
    limit: Option<usize>,
    branch: Option<String>,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).file_history_with_options(
            &file_path,
            branch.as_deref(),
            start_line,
            end_line,
            limit,
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_gutter_diff_hunks(
    repo_path: String,
    file_path: String,
) -> DcResult<Vec<GutterDiffHunk>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.gutter_hunks",
            serde_json::json!({ "filePath": file_path }),
        )
        .await;
    }
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).gutter_diff_hunks(&file_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_list_remotes(repo_path: String) -> DcResult<Vec<RemoteInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_remotes()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_file_diff_pair(
    repo_path: String,
    file_path: String,
    commit_hash: Option<String>,
    base_commit_hash: Option<String>,
    compare_with_local: Option<bool>,
) -> DcResult<GitFileDiffPairDto> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.file_diff_pair",
            serde_json::json!({
                "filePath": file_path,
                "commitHash": commit_hash,
                "baseCommitHash": base_commit_hash,
                "compareWithLocal": compare_with_local.unwrap_or(false),
            }),
        )
        .await;
    }
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let repo = GitRepo::new(&root);
        if let Some(hash) = commit_hash {
            let short: String = hash.chars().take(8).collect();
            if compare_with_local.unwrap_or(false) {
                let (left_content, right_content) =
                    repo.compare_revision_with_local(&file_path, &hash)?;
                return Ok(GitFileDiffPairDto {
                    path: file_path.clone(),
                    left_label: format!("{short} {file_path}"),
                    right_label: format!("{file_path} (Current)"),
                    left_content,
                    right_content,
                });
            }
            if let Some(base) = base_commit_hash
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
            {
                let base_short: String = base.chars().take(8).collect();
                let (left_content, right_content) =
                    repo.compare_file_revisions(&file_path, base, Some(&hash))?;
                return Ok(GitFileDiffPairDto {
                    path: file_path.clone(),
                    left_label: format!("{base_short} {file_path}"),
                    right_label: format!("{short} {file_path}"),
                    left_content,
                    right_content,
                });
            }
            let (left_content, right_content) =
                repo.compare_file_revisions(&file_path, &format!("{hash}^"), Some(&hash))?;
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{short}^ {file_path}"),
                right_label: format!("{short} {file_path}"),
                left_content,
                right_content,
            })
        } else {
            let (left_content, right_content) =
                repo.compare_file_revisions(&file_path, "HEAD", None)?;
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{file_path} (HEAD)"),
                right_label: format!("{file_path} (Working Tree)"),
                left_content,
                right_content,
            })
        }
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}
