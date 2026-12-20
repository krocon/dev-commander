use super::to_workspace_rel_path;
use crate::models::LiveTestingPlan;
use dc_core::{DcError, DcErrorCode, DcResult};
use notify::{Event as NotifyEvent, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

fn is_ignored_watch_path(path: &Path) -> bool {
    path.components().any(|comp| {
        matches!(comp, Component::Normal(seg) if seg.to_str().is_some_and(crate::declarative_runner::is_ignored_polyglot_watch_dir))
    })
}

/// Real filesystem watcher for Live Unit Testing powered by `notify::RecommendedWatcher`
/// and [`IncrementalImportGraph`]. Debounces file edits and emits [`LiveTestingPlan`] updates.
pub struct LiveTestWatcher {
    _watcher: RecommendedWatcher,
    stop_flag: Arc<AtomicBool>,
}

impl LiveTestWatcher {
    /// Starts watching `workspace_root` recursively (trusted workspace).
    pub fn start(
        workspace_root: PathBuf,
        debounce_ms: u64,
    ) -> DcResult<(Self, mpsc::UnboundedReceiver<LiveTestingPlan>)> {
        Self::start_with_trust(workspace_root, debounce_ms, true)
    }

    /// Starts watching `workspace_root` recursively with explicit Workspace Trust status.
    pub fn start_with_trust(
        workspace_root: PathBuf,
        debounce_ms: u64,
        workspace_trusted: bool,
    ) -> DcResult<(Self, mpsc::UnboundedReceiver<LiveTestingPlan>)> {
        if !workspace_root.is_dir() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "workspace root does not exist or is not a directory",
                &workspace_root,
            ));
        }
        let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<Vec<PathBuf>>();
        let (plan_tx, plan_rx) = mpsc::unbounded_channel::<LiveTestingPlan>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop_flag);

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<NotifyEvent>| {
            if let Ok(event) = res {
                let paths: Vec<PathBuf> = event
                    .paths
                    .into_iter()
                    .filter(|p| !is_ignored_watch_path(p))
                    .collect();
                if !paths.is_empty() {
                    let _ = raw_tx.send(paths);
                }
            }
        })
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to initialize live test watcher: {err}"),
            )
        })?;

        watcher
            .watch(&workspace_root, RecursiveMode::Recursive)
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!(
                        "failed to watch workspace '{}': {err}",
                        workspace_root.display()
                    ),
                )
            })?;

        let debounce = Duration::from_millis(debounce_ms.clamp(50, 2_000));
        tokio::spawn(async move {
            let ws_init = workspace_root.clone();
            let opts = crate::discovery_ext::DiscoveryOptions {
                workspace_trusted,
                allow_live_collect: false,
                explicit_python_path: None,
            };
            let opts_init = opts.clone();
            let init_res = tokio::task::spawn_blocking(move || {
                crate::discovery_ext::discover_workspace_tests_with_options(&ws_init, &opts_init)
                    .map(|d| d.roots)
                    .unwrap_or_default()
            })
            .await;
            let Ok(mut discovered_roots) = init_res else {
                return;
            };

            let mut pending: BTreeSet<String> = BTreeSet::new();
            let push_paths = |paths: Vec<PathBuf>, dst: &mut BTreeSet<String>| {
                for p in paths {
                    let rel = to_workspace_rel_path(&p.to_string_lossy(), &workspace_root);
                    if !rel.is_empty() {
                        dst.insert(rel);
                    }
                }
            };
            while !stop_bg.load(Ordering::Relaxed) {
                if pending.is_empty() {
                    match raw_rx.recv().await {
                        Some(paths) => push_paths(paths, &mut pending),
                        None => break,
                    }
                } else {
                    match tokio::time::timeout(debounce, raw_rx.recv()).await {
                        Ok(Some(paths)) => push_paths(paths, &mut pending),
                        Ok(None) => break,
                        Err(_) => {
                            let batch: Vec<String> =
                                std::mem::take(&mut pending).into_iter().collect();
                            let ws = workspace_root.clone();
                            let need_rediscover = batch
                                .iter()
                                .any(|f| crate::declarative_runner::should_rediscover_on_change(f));
                            let mut moved_roots = discovered_roots;
                            let opts_loop = opts.clone();
                            let plan_res = tokio::task::spawn_blocking(move || {
                                if need_rediscover
                                    && let Ok(d) =
                                        crate::discovery_ext::discover_workspace_tests_with_options(
                                            &ws, &opts_loop,
                                        )
                                {
                                    moved_roots = d.roots;
                                }
                                let plan = crate::structured::plan_affected_tests_with_arch(
                                    &batch,
                                    &ws,
                                    &moved_roots,
                                );
                                (plan, moved_roots)
                            })
                            .await;
                            match plan_res {
                                Ok((Ok(plan), next_roots)) => {
                                    discovered_roots = next_roots;
                                    if !plan.affected_files.is_empty()
                                        && plan_tx.send(plan).is_err()
                                    {
                                        break;
                                    }
                                }
                                Ok((Err(_), next_roots)) => {
                                    discovered_roots = next_roots;
                                }
                                Err(_) => break,
                            }
                        }
                    }
                }
            }
        });

        Ok((
            Self {
                _watcher: watcher,
                stop_flag,
            },
            plan_rx,
        ))
    }

    /// Signals the background debounce loop to terminate cleanly.
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

impl Drop for LiveTestWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}
