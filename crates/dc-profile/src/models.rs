use serde::{Deserialize, Serialize};

/// Semantic category for flamegraph coloring using IDE theme tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameCategory {
    App,
    Framework,
    Runtime,
    Native,
    Idle,
    Gc,
    Other,
}

/// Source format from which a [`CpuProfileReport`] was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CpuProfileSourceKind {
    V8CpuProfile,
    CollapsedStacks,
    Mock,
}

/// Normalized node in a flamegraph tree with precomputed horizontal layout ratios (`0.0..=1.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlameFrameNode {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub category: FrameCategory,
    pub self_us: u64,
    pub total_us: u64,
    pub sample_count: u64,
    pub depth: u32,
    pub start_ratio: f64,
    pub width_ratio: f64,
    #[serde(default)]
    pub children: Vec<FlameFrameNode>,
}

/// Top-Down Call Tree row for tabular rendering in GuiExpert Table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallTreeRow {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
    pub depth: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub category: FrameCategory,
    pub self_us: u64,
    pub total_us: u64,
    pub self_pct: f64,
    pub total_pct: f64,
    pub sample_count: u64,
}

/// Bottom-Up Hotspot row aggregated per function and sorted descending by self time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotspotRow {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub category: FrameCategory,
    pub self_us: u64,
    pub total_us: u64,
    pub self_pct: f64,
    pub total_pct: f64,
    pub sample_count: u64,
}

/// Per-file/line CPU heat annotation displayed inline in the Super-Editor gutter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineHeatAnnotation {
    pub file_path: String,
    pub line: u32,
    pub function_name: String,
    pub self_us: u64,
    pub total_us: u64,
    pub self_pct: f64,
    pub total_pct: f64,
}

/// Differential flamegraph entry comparing a function between two CPU profiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffFlameNode {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub before_us: u64,
    pub after_us: u64,
    pub delta_us: i64,
    pub delta_pct: f64,
    #[serde(default)]
    pub before_pct: f64,
    #[serde(default)]
    pub after_pct: f64,
}

/// Complete aggregated CPU profiling report including flamegraph, call tree, hotspots, and heat map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuProfileReport {
    pub source_kind: CpuProfileSourceKind,
    pub title: String,
    pub total_us: u64,
    pub total_samples: u64,
    pub max_depth: u32,
    pub frame_count: usize,
    pub root: FlameFrameNode,
    pub call_tree: Vec<CallTreeRow>,
    pub hotspots: Vec<HotspotRow>,
    pub inline_heat: Vec<InlineHeatAnnotation>,
}

/// Heap allocation summary row aggregated by constructor / V8 node type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeapConstructorRow {
    pub constructor_name: String,
    pub shallow_bytes: u64,
    pub retained_bytes: u64,
    pub object_count: u64,
}

/// Delta row comparing two heap snapshots (`after - before`) with leak heuristic flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HeapSnapshotDeltaRow {
    pub constructor_name: String,
    pub delta_objects: i64,
    pub delta_shallow_bytes: i64,
    pub delta_retained_bytes: i64,
    pub is_suspected_leak: bool,
}

/// Parsed and aggregated V8 `.heapsnapshot` summary report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeapSnapshotReport {
    pub title: String,
    pub total_nodes: u64,
    pub total_shallow_bytes: u64,
    pub total_retained_bytes: u64,
    pub constructors: Vec<HeapConstructorRow>,
}

/// Cold-start phase timing recorded by the IDE self-profiler.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeStartupPhaseMetric {
    pub phase: String,
    pub start_ms: f64,
    pub duration_ms: f64,
    pub budget_ms: f64,
    pub within_budget: bool,
}

/// Per-command Tauri IPC latency percentile summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IpcLatencySummary {
    pub command: String,
    pub call_count: u64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

/// Super-Editor render frame budget statistics (default target `< 16ms` for 60 FPS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EditorFrameBudgetSummary {
    pub sample_count: u64,
    pub budget_ms: f64,
    pub avg_frame_ms: f64,
    pub p95_frame_ms: f64,
    pub p99_frame_ms: f64,
    pub max_frame_ms: f64,
    pub dropped_frames: u64,
    pub within_budget_pct: f64,
}

/// Combined IDE self-profiling report (startup phases, IPC percentiles, editor frame budget).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeSelfProfileReport {
    pub total_cold_start_ms: f64,
    pub startup_phases: Vec<IdeStartupPhaseMetric>,
    pub ipc_latencies: Vec<IpcLatencySummary>,
    pub overall_ipc_p50_ms: f64,
    pub overall_ipc_p95_ms: f64,
    pub overall_ipc_p99_ms: f64,
    pub editor_frame_budget: EditorFrameBudgetSummary,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_profile_dtos_as_camel_case() {
        let diff = DiffFlameNode {
            name: "parse_file".to_owned(),
            file_path: Some("src/parser.rs".to_owned()),
            before_us: 1_000,
            after_us: 1_500,
            delta_us: 500,
            delta_pct: 50.0,
            before_pct: 20.0,
            after_pct: 30.0,
        };
        let json = serde_json::to_string(&diff).expect("serialize DiffFlameNode");
        assert!(json.contains("\"filePath\":\"src/parser.rs\""));
        assert!(json.contains("\"beforeUs\":1000"));
        assert!(json.contains("\"deltaPct\":50.0"));

        let delta = HeapSnapshotDeltaRow {
            constructor_name: "DetachedElement".to_owned(),
            delta_objects: 12,
            delta_shallow_bytes: 1024,
            delta_retained_bytes: 8192,
            is_suspected_leak: true,
        };
        let heap_json = serde_json::to_string(&delta).expect("serialize HeapSnapshotDeltaRow");
        assert!(heap_json.contains("\"constructorName\":\"DetachedElement\""));
        assert!(heap_json.contains("\"isSuspectedLeak\":true"));
    }
}
