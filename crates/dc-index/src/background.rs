//! Asynchronous background workspace indexer with `tokio` worker, cooperative cancellation,
//! streaming progress events, and live incremental file-watcher updates (`crates/dc-index`).

use crate::embeddings::{EmbeddingConfig, EmbeddingProviderKind};
use crate::models::{IndexProgressEvent, IndexStats};
use crate::parser::to_rel_path;
use crate::store::{WorkspaceIndexStore, embed_pending_chunks_async};
use dc_core::{DcError, DcErrorCode, DcResult, WorkspaceWatcher, is_ignored_watch_path};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Handle controlling a running asynchronous background workspace indexer + live file watcher.
pub struct BackgroundIndexerHandle {
    cancel_flag: Arc<AtomicBool>,
    join_handle: Option<tokio::task::JoinHandle<DcResult<IndexStats>>>,
}

impl BackgroundIndexerHandle {
    /// Signals cooperative cancellation to both the initial streaming indexer and the live watcher loop.
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    /// Returns `true` if cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::SeqCst)
    }

    /// Awaits completion of the background task (normally returns once cancelled).
    pub async fn join(mut self) -> DcResult<IndexStats> {
        if let Some(handle) = self.join_handle.take() {
            handle.await.map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("Background indexer task panicked or aborted: {err}"),
                )
            })?
        } else {
            Ok(IndexStats {
                indexed_files: 0,
                skipped_files: 0,
                removed_files: 0,
                total_symbols: 0,
                total_imports: 0,
                total_css_variables: 0,
                elapsed_ms: 0,
                db_size_bytes: 0,
            })
        }
    }
}

impl Drop for BackgroundIndexerHandle {
    fn drop(&mut self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }
}

/// Starts a background indexing task that:
/// 1. Runs an initial streaming-batch `index_workspace_cancellable` pass (bounded RAM).
/// 2. Keeps a filtered `WorkspaceWatcher` (skipping `node_modules`, `target`, `.git`, `dist`, `.angular`)
///    active and incrementally calls `store.reindex_file` as files change on disk.
/// 3. Emits live `IndexProgressEvent` callbacks and stops cleanly when `cancel()` is called.
pub fn start_background_indexer(
    workspace_root: PathBuf,
    db_path: PathBuf,
    watch_after_initial: bool,
    on_progress: Arc<dyn Fn(IndexProgressEvent) + Send + Sync>,
) -> DcResult<BackgroundIndexerHandle> {
    start_background_indexer_with_embeddings(
        workspace_root,
        db_path,
        watch_after_initial,
        None,
        None,
        on_progress,
    )
}

/// Starts a background indexing task with optional incremental semantic embedding updates
/// whenever the initial scan or the live `WorkspaceWatcher` updates files on disk.
pub fn start_background_indexer_with_embeddings(
    workspace_root: PathBuf,
    db_path: PathBuf,
    watch_after_initial: bool,
    embed_config: Option<EmbeddingConfig>,
    embed_api_key: Option<String>,
    on_progress: Arc<dyn Fn(IndexProgressEvent) + Send + Sync>,
) -> DcResult<BackgroundIndexerHandle> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            &workspace_root,
        ));
    }

    let canonical_root = std::fs::canonicalize(&workspace_root).unwrap_or(workspace_root);
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancel_for_task = Arc::clone(&cancel_flag);
    let rt_handle = tokio::runtime::Handle::current();

    let join_handle = tokio::task::spawn_blocking(move || -> DcResult<IndexStats> {
        let mut store = WorkspaceIndexStore::open(&db_path)?;
        let progress_cb = |ev: IndexProgressEvent| on_progress(ev);
        let stats = store.index_workspace_cancellable(
            &canonical_root,
            Some(cancel_for_task.as_ref()),
            Some(&progress_cb),
        )?;

        let run_incremental_embed = |phase: &str| {
            let Some(ref cfg) = embed_config else {
                return;
            };
            if cfg.provider == EmbeddingProviderKind::Disabled || cfg.validate().is_err() {
                return;
            }
            if cancel_for_task.load(Ordering::SeqCst) {
                return;
            }
            let embed_started = Instant::now();
            if let Ok((embedded_new, _)) = rt_handle.block_on(embed_pending_chunks_async(
                &db_path,
                cfg,
                embed_api_key.as_deref(),
                Some(2_000),
            )) && embedded_new > 0
            {
                on_progress(IndexProgressEvent {
                    phase: phase.to_string(),
                    processed_files: u64::try_from(embedded_new).unwrap_or(u64::MAX),
                    total_files: u64::try_from(embedded_new).unwrap_or(u64::MAX),
                    current_file: Some(cfg.model.clone()),
                    elapsed_ms: u64::try_from(embed_started.elapsed().as_millis())
                        .unwrap_or(u64::MAX),
                });
            }
        };

        run_incremental_embed("embedding");

        if !watch_after_initial || cancel_for_task.load(Ordering::SeqCst) {
            return Ok(stats);
        }

        let Ok((_watcher, rx)) = WorkspaceWatcher::new(&canonical_root, Duration::from_millis(120))
        else {
            return Ok(stats);
        };

        let started = Instant::now();
        on_progress(IndexProgressEvent {
            phase: "watching".to_string(),
            processed_files: stats.indexed_files,
            total_files: stats.indexed_files,
            current_file: None,
            elapsed_ms: 0,
        });

        while !cancel_for_task.load(Ordering::SeqCst) {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(batch) => {
                    let mut updated = 0u64;
                    let mut last_rel: Option<String> = None;
                    for ev in batch {
                        if cancel_for_task.load(Ordering::SeqCst) {
                            break;
                        }
                        let raw_abs = Path::new(&ev.path);
                        let canon_abs = std::fs::canonicalize(raw_abs)
                            .unwrap_or_else(|_| raw_abs.to_path_buf());
                        if is_ignored_watch_path(&canonical_root, &canon_abs) {
                            continue;
                        }
                        let Some(rel) = to_rel_path(&canonical_root, &canon_abs)
                            .or_else(|| to_rel_path(&canonical_root, raw_abs))
                        else {
                            continue;
                        };
                        if let Ok(true) = store.reindex_file(&canonical_root, &rel) {
                            updated += 1;
                            last_rel = Some(rel);
                        }
                    }
                    if updated > 0 {
                        on_progress(IndexProgressEvent {
                            phase: "incremental".to_string(),
                            processed_files: updated,
                            total_files: updated,
                            current_file: last_rel,
                            elapsed_ms: u64::try_from(started.elapsed().as_millis())
                                .unwrap_or(u64::MAX),
                        });
                        run_incremental_embed("embedding");
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        store.stats()
    });

    Ok(BackgroundIndexerHandle {
        cancel_flag,
        join_handle: Some(join_handle),
    })
}
