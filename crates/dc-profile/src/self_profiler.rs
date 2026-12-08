use crate::models::{
    EditorFrameBudgetSummary, IdeSelfProfileReport, IdeStartupPhaseMetric, IpcLatencySummary,
};
use std::collections::{BTreeMap, VecDeque};

/// Target Super-Editor frame budget in milliseconds (`< 16ms` for 60 FPS interaction).
pub const DEFAULT_EDITOR_FRAME_BUDGET_MS: f64 = 16.0;
/// Maximum retained samples per IPC command and for editor frame history (bounded O(1) memory).
pub const DEFAULT_MAX_RING_SAMPLES: usize = 4_096;
/// Maximum retained cold-start phase records.
const MAX_STARTUP_PHASES: usize = 256;

#[derive(Debug, Clone, Default)]
struct RingSampleSeries {
    samples: VecDeque<f64>,
    total_recorded: u64,
}

impl RingSampleSeries {
    fn push(&mut self, value: f64, max_len: usize) {
        self.total_recorded = self.total_recorded.saturating_add(1);
        if self.samples.len() >= max_len {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }
}

/// Built-in IDE Self-Profiler tracking Cold-Start phases, Tauri IPC latency percentiles
/// (`p50`/`p95`/`p99`), and Super-Editor frame times in bounded `VecDeque` ring buffers.
#[derive(Debug, Clone)]
pub struct IdeSelfProfiler {
    frame_budget_ms: f64,
    max_ring_samples: usize,
    startup_phases: Vec<IdeStartupPhaseMetric>,
    ipc_samples: BTreeMap<String, RingSampleSeries>,
    editor_frames_ms: VecDeque<f64>,
    total_editor_frames: u64,
}

impl Default for IdeSelfProfiler {
    fn default() -> Self {
        Self::new()
    }
}

impl IdeSelfProfiler {
    #[must_use]
    pub fn new() -> Self {
        Self::with_frame_budget_ms(DEFAULT_EDITOR_FRAME_BUDGET_MS)
    }

    #[must_use]
    pub fn with_frame_budget_ms(budget_ms: f64) -> Self {
        Self::with_capacity(budget_ms, DEFAULT_MAX_RING_SAMPLES)
    }

    #[must_use]
    pub fn with_capacity(budget_ms: f64, max_ring_samples: usize) -> Self {
        let valid_budget = if budget_ms.is_finite() && budget_ms > 0.0 {
            budget_ms
        } else {
            DEFAULT_EDITOR_FRAME_BUDGET_MS
        };
        let cap = max_ring_samples.max(1);
        Self {
            frame_budget_ms: valid_budget,
            max_ring_samples: cap,
            startup_phases: Vec::new(),
            ipc_samples: BTreeMap::new(),
            editor_frames_ms: VecDeque::with_capacity(cap.min(256)),
            total_editor_frames: 0,
        }
    }

    /// Returns the number of currently retained samples `(retained_editor_frames, max_ipc_bucket_len)`.
    #[must_use]
    pub fn retained_sample_counts(&self) -> (usize, usize) {
        let max_ipc = self
            .ipc_samples
            .values()
            .map(|s| s.samples.len())
            .max()
            .unwrap_or(0);
        (self.editor_frames_ms.len(), max_ipc)
    }

    /// Records a cold-start phase measurement (e.g., `Tauri Boot`, `Theme Init`, `Index Warmup`).
    pub fn record_startup_phase(
        &mut self,
        phase: impl Into<String>,
        start_ms: f64,
        duration_ms: f64,
        budget_ms: f64,
    ) {
        let clean_start = sanitize_ms(start_ms);
        let clean_duration = sanitize_ms(duration_ms);
        let clean_budget = sanitize_ms(budget_ms);
        let within_budget = clean_budget == 0.0 || clean_duration <= clean_budget;
        if self.startup_phases.len() >= MAX_STARTUP_PHASES {
            self.startup_phases.remove(0);
        }
        self.startup_phases.push(IdeStartupPhaseMetric {
            phase: phase.into(),
            start_ms: clean_start,
            duration_ms: clean_duration,
            budget_ms: clean_budget,
            within_budget,
        });
    }

    /// Records a single Tauri IPC command latency observation (in milliseconds) in a bounded ring buffer.
    pub fn record_ipc_latency(&mut self, command: impl Into<String>, duration_ms: f64) {
        let clean = sanitize_ms(duration_ms);
        let cap = self.max_ring_samples;
        self.ipc_samples
            .entry(command.into())
            .or_default()
            .push(clean, cap);
    }

    /// Records a single Super-Editor render frame duration (in milliseconds) in a bounded ring buffer.
    pub fn record_editor_frame(&mut self, frame_ms: f64) {
        self.total_editor_frames = self.total_editor_frames.saturating_add(1);
        if self.editor_frames_ms.len() >= self.max_ring_samples {
            self.editor_frames_ms.pop_front();
        }
        self.editor_frames_ms.push_back(sanitize_ms(frame_ms));
    }

    /// Clears all recorded startup, IPC, and frame samples.
    pub fn reset(&mut self) {
        self.startup_phases.clear();
        self.ipc_samples.clear();
        self.editor_frames_ms.clear();
        self.total_editor_frames = 0;
    }

    /// Computes the structured [`IdeSelfProfileReport`] with startup totals, IPC percentiles,
    /// and editor frame budget compliance.
    #[must_use]
    pub fn report(&self) -> IdeSelfProfileReport {
        let total_cold_start_ms = self
            .startup_phases
            .iter()
            .map(|p| p.start_ms + p.duration_ms)
            .fold(0.0_f64, f64::max);

        let mut all_ipc: Vec<f64> = Vec::new();
        let mut ipc_latencies: Vec<IpcLatencySummary> = Vec::with_capacity(self.ipc_samples.len());

        for (command, series) in &self.ipc_samples {
            if series.samples.is_empty() {
                continue;
            }
            all_ipc.extend(series.samples.iter().copied());
            let mut sorted: Vec<f64> = series.samples.iter().copied().collect();
            sort_f64_asc(&mut sorted);
            ipc_latencies.push(IpcLatencySummary {
                command: command.clone(),
                call_count: series.total_recorded,
                p50_ms: percentile(&sorted, 50.0),
                p95_ms: percentile(&sorted, 95.0),
                p99_ms: percentile(&sorted, 99.0),
                max_ms: sorted.last().copied().unwrap_or(0.0),
            });
        }
        ipc_latencies.sort_by(|a, b| {
            b.p95_ms
                .total_cmp(&a.p95_ms)
                .then_with(|| a.command.cmp(&b.command))
        });

        sort_f64_asc(&mut all_ipc);
        let overall_ipc_p50_ms = percentile(&all_ipc, 50.0);
        let overall_ipc_p95_ms = percentile(&all_ipc, 95.0);
        let overall_ipc_p99_ms = percentile(&all_ipc, 99.0);

        let frames_vec: Vec<f64> = self.editor_frames_ms.iter().copied().collect();
        let editor_frame_budget = compute_frame_budget(&frames_vec, self.frame_budget_ms);

        IdeSelfProfileReport {
            total_cold_start_ms,
            startup_phases: self.startup_phases.clone(),
            ipc_latencies,
            overall_ipc_p50_ms,
            overall_ipc_p95_ms,
            overall_ipc_p99_ms,
            editor_frame_budget,
        }
    }
}

/// Computes the nearest-rank percentile (`0.0..=100.0`) on a pre-sorted ascending slice.
#[must_use]
pub fn percentile(sorted_values: &[f64], p: f64) -> f64 {
    if sorted_values.is_empty() {
        return 0.0;
    }
    let clamped = p.clamp(0.0, 100.0);
    if clamped == 0.0 {
        return sorted_values[0];
    }
    let rank = ((clamped / 100.0) * sorted_values.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted_values.len() - 1);
    sorted_values[idx]
}

/// Returns a deterministic realistic [`IdeSelfProfileReport`] for unit tests only.
#[cfg(test)]
#[must_use]
pub fn mock_ide_self_profile() -> IdeSelfProfileReport {
    let mut profiler = IdeSelfProfiler::new();

    profiler.record_startup_phase("Tauri Boot", 0.0, 92.0, 150.0);
    profiler.record_startup_phase("Config Load", 92.0, 18.5, 40.0);
    profiler.record_startup_phase("Theme Init", 110.5, 11.0, 25.0);
    profiler.record_startup_phase("Workspace Open", 121.5, 64.0, 120.0);
    profiler.record_startup_phase("Index Warmup", 185.5, 148.0, 250.0);

    for ms in [1.1, 1.4, 1.5, 1.8, 2.0, 2.1, 2.4, 2.6, 3.1, 4.2] {
        profiler.record_ipc_latency("editor_viewport_frame", ms);
    }
    for ms in [3.2, 4.0, 4.8, 5.1, 5.9, 6.4, 7.2, 8.5, 9.1, 11.4] {
        profiler.record_ipc_latency("workspace_search", ms);
    }
    for ms in [2.0, 2.4, 2.9, 3.3, 3.8, 4.1, 4.5, 5.2, 6.0, 7.8] {
        profiler.record_ipc_latency("git_log_page", ms);
    }
    for ms in [4.5, 5.0, 5.4, 6.2, 6.8, 7.5, 8.9, 10.2, 12.1, 15.8] {
        profiler.record_ipc_latency("lsp_hover", ms);
    }

    for ms in [
        3.2, 3.5, 3.8, 4.1, 4.0, 4.6, 5.1, 3.9, 4.2, 4.8, 5.4, 6.2, 3.7, 4.3, 4.9, 7.8, 4.1, 5.0,
        14.2, 17.4,
    ] {
        profiler.record_editor_frame(ms);
    }

    profiler.report()
}

fn compute_frame_budget(frames: &[f64], budget_ms: f64) -> EditorFrameBudgetSummary {
    if frames.is_empty() {
        return EditorFrameBudgetSummary {
            sample_count: 0,
            budget_ms,
            avg_frame_ms: 0.0,
            p95_frame_ms: 0.0,
            p99_frame_ms: 0.0,
            max_frame_ms: 0.0,
            dropped_frames: 0,
            within_budget_pct: 100.0,
        };
    }

    let mut sorted = frames.to_vec();
    sort_f64_asc(&mut sorted);

    let sum: f64 = sorted.iter().sum();
    let count = sorted.len() as u64;
    let avg_frame_ms = sum / count as f64;
    let dropped_frames = sorted.iter().filter(|&&ms| ms > budget_ms).count() as u64;
    let within_budget_pct = ((count - dropped_frames) as f64 / count as f64) * 100.0;

    EditorFrameBudgetSummary {
        sample_count: count,
        budget_ms,
        avg_frame_ms,
        p95_frame_ms: percentile(&sorted, 95.0),
        p99_frame_ms: percentile(&sorted, 99.0),
        max_frame_ms: sorted.last().copied().unwrap_or(0.0),
        dropped_frames,
        within_budget_pct,
    }
}

fn sanitize_ms(val: f64) -> f64 {
    if val.is_finite() && val >= 0.0 {
        val
    } else {
        0.0
    }
}

fn sort_f64_asc(values: &mut [f64]) {
    values.sort_by(f64::total_cmp);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_cold_start_ipc_percentiles_and_editor_frame_budget() {
        let mut profiler = IdeSelfProfiler::new();
        profiler.record_startup_phase("Tauri Boot", 0.0, 80.0, 120.0);
        profiler.record_startup_phase("Workspace Open", 80.0, 140.0, 100.0);

        for i in 1..=100 {
            profiler.record_ipc_latency("editor_frame", i as f64 * 0.1);
        }
        for ms in [4.0, 5.0, 6.0, 15.5, 18.0] {
            profiler.record_editor_frame(ms);
        }

        let report = profiler.report();
        assert!((report.total_cold_start_ms - 220.0).abs() < 1e-6);
        assert!(report.startup_phases[0].within_budget);
        assert!(!report.startup_phases[1].within_budget);

        assert_eq!(report.ipc_latencies.len(), 1);
        let ipc = &report.ipc_latencies[0];
        assert_eq!(ipc.call_count, 100);
        assert!((ipc.p50_ms - 5.0).abs() < 1e-6);
        assert!((ipc.p95_ms - 9.5).abs() < 1e-6);
        assert!((ipc.p99_ms - 9.9).abs() < 1e-6);
        assert!((ipc.max_ms - 10.0).abs() < 1e-6);

        assert_eq!(report.editor_frame_budget.sample_count, 5);
        assert_eq!(report.editor_frame_budget.dropped_frames, 1);
        assert!((report.editor_frame_budget.within_budget_pct - 80.0).abs() < 1e-6);
        assert!((report.editor_frame_budget.budget_ms - 16.0).abs() < 1e-6);
    }

    #[test]
    fn handles_empty_and_reset_profiler_without_nan_or_panics() {
        let mut profiler = IdeSelfProfiler::with_frame_budget_ms(f64::NAN);
        let empty = profiler.report();
        assert_eq!(empty.total_cold_start_ms, 0.0);
        assert_eq!(empty.overall_ipc_p50_ms, 0.0);
        assert_eq!(
            empty.editor_frame_budget.budget_ms,
            DEFAULT_EDITOR_FRAME_BUDGET_MS
        );
        assert_eq!(empty.editor_frame_budget.within_budget_pct, 100.0);

        profiler.record_ipc_latency("bad_val", f64::NAN);
        profiler.record_editor_frame(-5.0);
        assert_eq!(profiler.report().editor_frame_budget.sample_count, 1);

        profiler.reset();
        assert_eq!(profiler.report().editor_frame_budget.sample_count, 0);
        assert!(profiler.report().ipc_latencies.is_empty());
    }

    #[test]
    fn mock_ide_self_profile_is_consistent_and_within_target_p95_frame_budget() {
        let report = mock_ide_self_profile();
        assert_eq!(report.startup_phases.len(), 5);
        assert_eq!(report.ipc_latencies.len(), 4);
        assert!(report.overall_ipc_p50_ms <= report.overall_ipc_p95_ms);
        assert!(report.overall_ipc_p95_ms <= report.overall_ipc_p99_ms);
        assert!(report.editor_frame_budget.p95_frame_ms < DEFAULT_EDITOR_FRAME_BUDGET_MS);
        assert_eq!(report.editor_frame_budget.dropped_frames, 1);
    }

    #[test]
    fn bounds_ring_buffers_under_sustained_load_without_unbounded_growth() {
        let mut profiler = IdeSelfProfiler::new();
        for i in 0..25_000u64 {
            profiler.record_ipc_latency("editor_get_frame", (i % 12) as f64 + 0.5);
            profiler.record_editor_frame((i % 15) as f64 + 1.0);
        }
        let (retained_frames, retained_ipc) = profiler.retained_sample_counts();
        assert_eq!(retained_frames, DEFAULT_MAX_RING_SAMPLES);
        assert_eq!(retained_ipc, DEFAULT_MAX_RING_SAMPLES);
        let report = profiler.report();
        assert_eq!(report.ipc_latencies[0].call_count, 25_000);
        assert_eq!(
            report.editor_frame_budget.sample_count,
            DEFAULT_MAX_RING_SAMPLES as u64
        );
    }
}
