//! Tauri-free CPU Flamegraph, Heap Snapshot Delta, Differential Profiler & IDE Self-Profiler.
//!
//! Provides:
//! - [`models`]: CamelCase serializable DTOs for flamegraph trees, call trees, hotspots,
//!   differential flamegraphs, heap constructors/deltas, and IDE self-profile metrics.
//! - [`cpu`]: V8 `.cpuprofile` & collapsed-stacks (`.folded`) parsers, normalized layout builder,
//!   recursion-safe Bottom-Up hotspots, inline heat annotations, and differential comparison.
//! - [`heap`]: V8 `.heapsnapshot` parser with Cooper-Harvey-Kennedy dominator retained-size
//!   computation and suspected memory-leak delta comparison.
//! - [`self_profiler`]: [`IdeSelfProfiler`] measuring cold-start phases, Tauri IPC latency
//!   percentiles (`p50`/`p95`/`p99`), and Super-Editor `< 16ms` frame budget compliance.

pub mod cpu;
pub mod heap;
pub mod models;
pub mod self_profiler;
pub mod v8_capture;

pub use cpu::{
    DEFAULT_FOLDED_SAMPLE_US, aggregate_and_layout_folded_stacks, classify_frame_category,
    compare_cpu_profiles, compare_cpu_profiles_with_mode, mock_cpu_profile_report,
    parse_collapsed_stacks, parse_collapsed_stacks_with_sample_us, parse_v8_cpuprofile,
};
pub use heap::{compare_heap_snapshots, mock_heap_snapshot_pair, parse_v8_heapsnapshot};
pub use models::{
    CallTreeRow, CpuProfileReport, CpuProfileSourceKind, DiffFlameNode, EditorFrameBudgetSummary,
    FlameFrameNode, FrameCategory, HeapConstructorRow, HeapSnapshotDeltaRow, HeapSnapshotReport,
    HotspotRow, IdeSelfProfileReport, IdeStartupPhaseMetric, InlineHeatAnnotation,
    IpcLatencySummary,
};
pub use self_profiler::{
    DEFAULT_EDITOR_FRAME_BUDGET_MS, DEFAULT_MAX_RING_SAMPLES, IdeSelfProfiler,
    mock_ide_self_profile, percentile,
};
pub use v8_capture::{
    NativeProfilerTool, capture_v8_cpu_profile, capture_v8_heap_snapshot, detect_native_profilers,
    load_cpu_profile_file, load_heap_snapshot_file, validate_inspector_ws_url,
};
