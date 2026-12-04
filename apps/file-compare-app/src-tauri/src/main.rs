#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::path::PathBuf;
use std::sync::Arc;

use dc_core::{DcError, DcErrorCode, atomic_write_bytes};
use dc_diff::{
    DiffOptions, DirDiffEntry, DirDiffFilter, FullDiffResult, MergeChunkKind, MergeResult,
    compare_directories, compute_diff, merge_three_way,
};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileCompareCliContext {
    mode: String,
    left_path: Option<String>,
    right_path: Option<String>,
    base_path: Option<String>,
    output_path: Option<String>,
    left_content: Option<String>,
    right_content: Option<String>,
    base_content: Option<String>,
}

struct LaunchState(Arc<FileCompareCliContext>);

fn render_auto_merge_output(result: &MergeResult) -> String {
    let mut lines: Vec<String> = Vec::new();
    for chunk in &result.chunks {
        match chunk.kind {
            MergeChunkKind::Clean
            | MergeChunkKind::AutoMergedLeft
            | MergeChunkKind::AutoMergedRight => {
                if let Some(resolved) = chunk.resolved_lines.as_ref() {
                    lines.extend(resolved.iter().cloned());
                } else {
                    lines.extend(chunk.base_lines.iter().cloned());
                }
            }
            MergeChunkKind::Conflict => {
                lines.push("<<<<<<< LOCAL".to_string());
                lines.extend(chunk.left_lines.iter().cloned());
                lines.push("||||||| BASE".to_string());
                lines.extend(chunk.base_lines.iter().cloned());
                lines.push("=======".to_string());
                lines.extend(chunk.right_lines.iter().cloned());
                lines.push(">>>>>>> REMOTE".to_string());
            }
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

#[tauri::command]
async fn get_cli_launch_context(
    state: tauri::State<'_, LaunchState>,
) -> Result<FileCompareCliContext, DcError> {
    Ok((*state.0).clone())
}

#[tauri::command]
async fn save_merge_output(output_path: String, content: String) -> Result<(), DcError> {
    tokio::task::spawn_blocking(move || {
        let path = PathBuf::from(&output_path);
        atomic_write_bytes(&path, content.as_bytes())
    })
    .await
    .map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("merge write join error: {err}"),
        )
    })?
}

#[tauri::command]
async fn diff_compute(
    left: String,
    right: String,
    options: DiffOptions,
) -> Result<FullDiffResult, DcError> {
    tokio::task::spawn_blocking(move || compute_diff(&left, &right, &options))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("diff task failed: {err}")))
}

#[tauri::command]
async fn diff_merge_three_way(
    base: String,
    left: String,
    right: String,
) -> Result<MergeResult, DcError> {
    tokio::task::spawn_blocking(move || merge_three_way(&base, &left, &right))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("merge task failed: {err}")))
}

#[tauri::command]
async fn diff_compare_directories(
    left_dir: String,
    right_dir: String,
    use_sha256: bool,
    filter: Option<DirDiffFilter>,
) -> Result<Vec<DirDiffEntry>, DcError> {
    tokio::task::spawn_blocking(move || {
        compare_directories(
            PathBuf::from(left_dir).as_path(),
            PathBuf::from(right_dir).as_path(),
            use_sha256,
            filter.unwrap_or_default(),
        )
    })
    .await
    .map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("dir diff task failed: {err}"),
        )
    })?
}

fn main() {
    let action = match cli::parse_args(std::env::args().skip(1)) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("file-compare: {err}\n\n{}", cli::USAGE_TEXT);
            std::process::exit(2);
        }
    };

    let args = match action {
        cli::CliAction::ShowHelp => {
            println!("{}", cli::USAGE_TEXT);
            return;
        }
        cli::CliAction::ShowVersion => {
            println!("file-compare {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        cli::CliAction::Run(args) => args,
    };

    let loaded = match cli::load_compare_inputs(&args) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("file-compare: {err}");
            std::process::exit(2);
        }
    };

    if args.auto_merge {
        let base = loaded.base_content.as_deref().unwrap_or_default();
        let left = loaded.left_content.as_deref().unwrap_or_default();
        let right = loaded.right_content.as_deref().unwrap_or_default();
        let merged = merge_three_way(base, left, right);
        let rendered = render_auto_merge_output(&merged);

        if let Some(output_path) = loaded.output_path.as_deref()
            && let Err(err) = cli::write_resolved_output(output_path, &rendered)
        {
            eprintln!("file-compare: {err}");
            std::process::exit(2);
        }

        if merged.has_conflicts {
            std::process::exit(1);
        }
        return;
    }

    let context = FileCompareCliContext {
        mode: loaded.mode.as_frontend_mode().to_string(),
        left_path: loaded.left_path.map(|p| p.to_string_lossy().into_owned()),
        right_path: loaded.right_path.map(|p| p.to_string_lossy().into_owned()),
        base_path: loaded.base_path.map(|p| p.to_string_lossy().into_owned()),
        output_path: loaded.output_path.map(|p| p.to_string_lossy().into_owned()),
        left_content: loaded.left_content,
        right_content: loaded.right_content,
        base_content: loaded.base_content,
    };

    tauri::Builder::default()
        .manage(LaunchState(Arc::new(context)))
        .invoke_handler(tauri::generate_handler![
            get_cli_launch_context,
            save_merge_output,
            diff_compute,
            diff_merge_three_way,
            diff_compare_directories,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running File-Compare: {err}"));
}
