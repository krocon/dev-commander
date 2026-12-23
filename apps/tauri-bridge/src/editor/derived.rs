//! Per-buffer broadcast channel and debounced background worker coordinator for derived
//! viewport updates (Tree-sitter highlights, sampled minimap, viewport folds).

use dc_editor_core::{
    EditorDerivedEvent, EditorSessionStore, compute_fold_ranges, compute_fold_ranges_windowed,
    minimap_slice_from_rope, parse_rope_snapshot_cancellable,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

struct RelayTaskGuard(Arc<AtomicUsize>);

impl Drop for RelayTaskGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Per-buffer broadcast channel and debounced worker coordinator for derived viewport pushes.
#[derive(Default)]
pub struct EditorDerivedHub {
    senders: Mutex<HashMap<String, broadcast::Sender<EditorDerivedEvent>>>,
    windows: Mutex<HashMap<String, (usize, usize, usize, usize)>>,
    generations: Mutex<HashMap<String, Arc<AtomicU64>>>,
    active_relays: Mutex<HashMap<String, (u64, oneshot::Sender<()>)>>,
    next_subscription_id: AtomicU64,
    active_relay_count: Arc<AtomicUsize>,
}

impl EditorDerivedHub {
    pub fn subscribe(&self, buffer_id: &str) -> broadcast::Receiver<EditorDerivedEvent> {
        let mut guard = self
            .senders
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = guard
            .entry(buffer_id.to_owned())
            .or_insert_with(|| broadcast::channel(64).0);
        tx.subscribe()
    }

    pub fn spawn_relay<F>(&self, pane_key: &str, buffer_id: &str, mut send_fn: F) -> u64
    where
        F: FnMut(EditorDerivedEvent) -> bool + Send + 'static,
    {
        let mut rx = self.subscribe(buffer_id);
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
        let sub_id = self
            .next_subscription_id
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        {
            let mut relays = self
                .active_relays
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some((_, prev_cancel)) = relays.insert(pane_key.to_owned(), (sub_id, cancel_tx))
            {
                let _ = prev_cancel.send(());
            }
        }
        self.active_relay_count.fetch_add(1, Ordering::AcqRel);
        let guard = RelayTaskGuard(Arc::clone(&self.active_relay_count));
        tokio::spawn(async move {
            let _guard = guard;
            loop {
                tokio::select! {
                    biased;
                    _ = &mut cancel_rx => break,
                    recv = rx.recv() => match recv {
                        Ok(event) => {
                            if !send_fn(event) {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        });
        sub_id
    }

    pub fn unsubscribe_pane(&self, pane_key: &str, expected_subscription_id: Option<u64>) -> bool {
        if let Ok(mut relays) = self.active_relays.lock() {
            if let Some(expected) = expected_subscription_id
                && relays
                    .get(pane_key)
                    .is_some_and(|(active_id, _)| *active_id != expected)
            {
                return false;
            }
            if let Some((_, cancel_tx)) = relays.remove(pane_key) {
                let _ = cancel_tx.send(());
                return true;
            }
        }
        false
    }

    #[cfg(test)]
    pub fn active_relay_count(&self) -> usize {
        self.active_relay_count.load(Ordering::Acquire)
    }

    pub fn has_subscribers(&self, buffer_id: &str) -> bool {
        self.senders
            .lock()
            .ok()
            .and_then(|g| g.get(buffer_id).map(|tx| tx.receiver_count() > 0))
            .unwrap_or(false)
    }

    pub fn send(&self, buffer_id: &str, event: EditorDerivedEvent) {
        if let Ok(guard) = self.senders.lock()
            && let Some(tx) = guard.get(buffer_id)
        {
            let _ = tx.send(event);
        }
    }

    pub fn update_window(
        &self,
        buffer_id: &str,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) {
        if let Ok(mut guard) = self.windows.lock() {
            guard.insert(
                buffer_id.to_owned(),
                (first_line, visible_rows, first_col, visible_cols),
            );
        }
    }

    pub fn window_for(&self, buffer_id: &str) -> (usize, usize, usize, usize) {
        self.windows
            .lock()
            .ok()
            .and_then(|g| g.get(buffer_id).copied())
            .unwrap_or((1, 60, 0, 240))
    }

    pub fn bump_generation(&self, buffer_id: &str) -> (Arc<AtomicU64>, u64) {
        let mut guard = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let counter = Arc::clone(
            guard
                .entry(buffer_id.to_owned())
                .or_insert_with(|| Arc::new(AtomicU64::new(0))),
        );
        let next = counter.fetch_add(1, Ordering::AcqRel).saturating_add(1);
        (counter, next)
    }

    pub fn remove_buffer(&self, buffer_id: &str) {
        if let Ok(mut g) = self.senders.lock() {
            g.remove(buffer_id);
        }
        if let Ok(mut g) = self.windows.lock() {
            g.remove(buffer_id);
        }
        if let Ok(mut g) = self.generations.lock()
            && let Some(counter) = g.remove(buffer_id)
        {
            counter.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Schedules cancellable background Tree-sitter parsing and debounced derived viewport pushes
/// (sampled minimap + viewport folds) completely outside the interactive edit lock.
pub fn schedule_derived_and_reparse(
    editors: Arc<EditorSessionStore>,
    hub: Arc<EditorDerivedHub>,
    buffer_id: String,
    immediate: bool,
) {
    let (gen_counter, expected_gen) = hub.bump_generation(&buffer_id);

    // 1. Inspect session once to decide whether async Tree-sitter or derived pushes are needed.
    //    For Extreme / 50 MB single-line buffers where minimap, folding, and Tree-sitter are all
    //    disabled, return immediately with zero background tasks and zero lock contention.
    let (bg_job, needs_derived) = {
        let Some(handle) = editors.get(&buffer_id) else {
            return;
        };
        let Ok(session) = handle.lock() else {
            return;
        };
        let profile = session.large_file_profile();
        (
            session.prepare_background_parse(),
            !profile.disable_minimap || !profile.disable_folding,
        )
    };

    if let Some(job) = bg_job {
        let editors_ts = Arc::clone(&editors);
        let hub_ts = Arc::clone(&hub);
        let buf_id_ts = buffer_id.clone();
        let gen_ts = Arc::clone(&gen_counter);
        tokio::spawn(async move {
            if !immediate {
                tokio::time::sleep(Duration::from_millis(60)).await;
                if gen_ts.load(Ordering::Acquire) != expected_gen {
                    return;
                }
            }
            let parsed = tokio::task::spawn_blocking(move || {
                let res = parse_rope_snapshot_cancellable(&job);
                (job.expected_generation, job.document_revision, res)
            })
            .await;

            if let Ok((parse_gen, rev, Some((pack, tree)))) = parsed
                && let Some(h) = editors_ts.get(&buf_id_ts)
                && let Ok(mut session) = h.lock()
                && session.install_background_tree(parse_gen, pack, tree)
            {
                let (fl, vr, fc, vc) = hub_ts.window_for(&buf_id_ts);
                let frame = session.viewport_frame(fl, vr, fc, vc);
                hub_ts.send(
                    &buf_id_ts,
                    EditorDerivedEvent::HighlightsRefreshed {
                        buffer_id: buf_id_ts.clone(),
                        document_revision: rev,
                        first_line: frame.first_line,
                        spans: frame.spans,
                    },
                );
            }
        });
    }

    // 2. Debounced derived data push (folds + sampled minimap) only when needed & subscribed.
    if !needs_derived || !hub.has_subscribers(&buffer_id) {
        return;
    }
    tokio::spawn(async move {
        if !immediate {
            tokio::time::sleep(Duration::from_millis(90)).await;
        }
        if gen_counter.load(Ordering::Acquire) != expected_gen {
            return;
        }
        let snapshot = {
            let Some(handle) = editors.get(&buffer_id) else {
                return;
            };
            let Ok(session) = handle.lock() else {
                return;
            };
            (
                session.document().rope().clone(),
                session.language(),
                session.large_file_profile(),
                session.document().revision(),
            )
        };
        let (rope, lang, profile, revision) = snapshot;
        let (first_line, visible_rows, _, _) = hub.window_for(&buffer_id);
        let gen_for_work = Arc::clone(&gen_counter);
        let buf_for_work = buffer_id.clone();
        let hub_for_work = Arc::clone(&hub);

        let _ = tokio::task::spawn_blocking(move || {
            if gen_for_work.load(Ordering::Acquire) != expected_gen {
                return;
            }
            if !profile.disable_minimap {
                let lines = minimap_slice_from_rope(&rope, 600);
                if gen_for_work.load(Ordering::Acquire) != expected_gen {
                    return;
                }
                hub_for_work.send(
                    &buf_for_work,
                    EditorDerivedEvent::MinimapUpdated {
                        buffer_id: buf_for_work.clone(),
                        document_revision: revision,
                        lines,
                    },
                );
            }
            if !profile.disable_folding {
                let folds = if profile.viewport_folds_only {
                    compute_fold_ranges_windowed(&rope, lang, first_line, visible_rows)
                } else {
                    compute_fold_ranges(&rope.to_string(), lang)
                };
                if gen_for_work.load(Ordering::Acquire) != expected_gen {
                    return;
                }
                hub_for_work.send(
                    &buf_for_work,
                    EditorDerivedEvent::FoldsUpdated {
                        buffer_id: buf_for_work.clone(),
                        document_revision: revision,
                        folds,
                    },
                );
            }
        })
        .await;
    });
}
