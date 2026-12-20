use super::{ArenaNode, FastMap, Fnv1aHasher, ParsedFrameMeta, compute_totals_iterative};
use crate::models::{
    CallTreeRow, CpuProfileReport, CpuProfileSourceKind, DiffFlameNode, FlameFrameNode,
    FrameCategory, HotspotRow, InlineHeatAnnotation,
};
use std::collections::HashSet;
use std::hash::BuildHasherDefault;

pub(super) fn finalize_report(
    source_kind: CpuProfileSourceKind,
    title: String,
    root_arena_idx: usize,
    metas: &[ParsedFrameMeta],
    arena: &mut [ArenaNode],
) -> CpuProfileReport {
    compute_totals_iterative(arena);

    let root_total_us = arena[root_arena_idx].total_us;
    let total_samples: u64 = arena.iter().map(|n| n.sample_count).sum();

    let mut next_id = 1u64;
    let mut max_depth = 0u32;
    let root = materialize_flame_tree(
        root_arena_idx,
        0,
        0.0,
        root_total_us,
        metas,
        arena,
        &mut next_id,
        &mut max_depth,
    );
    let frame_count = (next_id - 1) as usize;

    let mut call_tree = Vec::with_capacity(frame_count);
    collect_call_tree_rows(&root, None, root_total_us, &mut call_tree);

    let mut hs_self = vec![0u64; metas.len()];
    let mut hs_total = vec![0u64; metas.len()];
    let mut hs_samples = vec![0u64; metas.len()];
    let mut active_counts = vec![0u32; metas.len()];
    accumulate_hotspots(
        root_arena_idx,
        arena,
        &mut active_counts,
        &mut hs_self,
        &mut hs_total,
        &mut hs_samples,
    );

    let mut hotspots: Vec<HotspotRow> = Vec::new();
    for (meta_id, meta) in metas.iter().enumerate() {
        if meta.name == "(root)" {
            continue;
        }
        let self_us = hs_self[meta_id];
        let total_us = hs_total[meta_id];
        let sample_count = hs_samples[meta_id];
        if self_us == 0 && total_us == 0 {
            continue;
        }
        hotspots.push(HotspotRow {
            name: meta.name.clone(),
            file_path: meta.file_path.clone(),
            line: meta.line,
            category: meta.category,
            self_us,
            total_us,
            self_pct: ratio_pct(self_us, root_total_us),
            total_pct: ratio_pct(total_us, root_total_us),
            sample_count,
        });
    }
    hotspots.sort_by(|a, b| {
        b.self_us
            .cmp(&a.self_us)
            .then_with(|| b.total_us.cmp(&a.total_us))
            .then_with(|| a.name.cmp(&b.name))
    });

    let inline_heat = build_inline_heat_annotations(&hotspots);

    CpuProfileReport {
        source_kind,
        title,
        total_us: root_total_us,
        total_samples,
        max_depth,
        frame_count,
        root,
        call_tree,
        hotspots,
        inline_heat,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn materialize_flame_tree(
    arena_idx: usize,
    depth: u32,
    start_ratio: f64,
    root_total_us: u64,
    metas: &[ParsedFrameMeta],
    arena: &[ArenaNode],
    next_id: &mut u64,
    max_depth: &mut u32,
) -> FlameFrameNode {
    if depth > *max_depth {
        *max_depth = depth;
    }
    let id = *next_id;
    *next_id += 1;

    let node = &arena[arena_idx];
    let meta = &metas[node.meta_id];
    let width_ratio = if root_total_us > 0 {
        node.total_us as f64 / root_total_us as f64
    } else {
        0.0
    };

    let mut child_indices: Vec<usize> = node.children.iter().map(|&(_, ci)| ci).collect();
    child_indices.sort_by(|&a, &b| {
        arena[b].total_us.cmp(&arena[a].total_us).then_with(|| {
            metas[arena[a].meta_id]
                .name
                .cmp(&metas[arena[b].meta_id].name)
        })
    });

    let mut cursor = start_ratio;
    let mut children = Vec::with_capacity(child_indices.len());
    for ci in child_indices {
        let child = materialize_flame_tree(
            ci,
            depth + 1,
            cursor,
            root_total_us,
            metas,
            arena,
            next_id,
            max_depth,
        );
        cursor += child.width_ratio;
        children.push(child);
    }

    FlameFrameNode {
        id,
        name: meta.name.clone(),
        file_path: meta.file_path.clone(),
        line: meta.line,
        category: meta.category,
        self_us: node.self_us,
        total_us: node.total_us,
        sample_count: node.sample_count,
        depth,
        start_ratio,
        width_ratio,
        children,
    }
}

fn collect_call_tree_rows(
    node: &FlameFrameNode,
    parent_id: Option<u64>,
    root_total_us: u64,
    out: &mut Vec<CallTreeRow>,
) {
    out.push(CallTreeRow {
        id: node.id,
        parent_id,
        depth: node.depth,
        name: node.name.clone(),
        file_path: node.file_path.clone(),
        line: node.line,
        category: node.category,
        self_us: node.self_us,
        total_us: node.total_us,
        self_pct: ratio_pct(node.self_us, root_total_us),
        total_pct: ratio_pct(node.total_us, root_total_us),
        sample_count: node.sample_count,
    });
    for child in &node.children {
        collect_call_tree_rows(child, Some(node.id), root_total_us, out);
    }
}

fn accumulate_hotspots(
    arena_idx: usize,
    arena: &[ArenaNode],
    active_counts: &mut [u32],
    hs_self: &mut [u64],
    hs_total: &mut [u64],
    hs_samples: &mut [u64],
) {
    let node = &arena[arena_idx];
    let meta_id = node.meta_id;
    hs_self[meta_id] = hs_self[meta_id].saturating_add(node.self_us);
    hs_samples[meta_id] = hs_samples[meta_id].saturating_add(node.sample_count);

    // Recursion-safe total time: only count inclusive time once per active call path.
    if active_counts[meta_id] == 0 {
        hs_total[meta_id] = hs_total[meta_id].saturating_add(node.total_us);
    }
    active_counts[meta_id] += 1;

    for &(_, child_idx) in &node.children {
        accumulate_hotspots(
            child_idx,
            arena,
            active_counts,
            hs_self,
            hs_total,
            hs_samples,
        );
    }

    active_counts[meta_id] -= 1;
}

fn build_inline_heat_annotations(hotspots: &[HotspotRow]) -> Vec<InlineHeatAnnotation> {
    let mut annotations: Vec<InlineHeatAnnotation> = hotspots
        .iter()
        .filter_map(|row| {
            let file_path = row.file_path.as_ref()?.clone();
            let line = row.line?;
            if row.total_us == 0 {
                return None;
            }
            Some(InlineHeatAnnotation {
                file_path,
                line,
                function_name: row.name.clone(),
                self_us: row.self_us,
                total_us: row.total_us,
                self_pct: row.self_pct,
                total_pct: row.total_pct,
            })
        })
        .collect();
    annotations.sort_by(|a, b| {
        b.self_us
            .cmp(&a.self_us)
            .then_with(|| b.total_us.cmp(&a.total_us))
            .then_with(|| a.file_path.cmp(&b.file_path))
            .then_with(|| a.line.cmp(&b.line))
    });
    annotations
}

/// Computes a share-normalized differential flamegraph comparing `before` vs. `after` CPU profiles.
///
/// Normalizes each function by its share of total profile duration so comparing captures of
/// different lengths (e.g. 10s vs 20s) never flags identical hot ratios as false regressions.
#[must_use]
pub fn compare_cpu_profiles(
    before: &CpuProfileReport,
    after: &CpuProfileReport,
) -> Vec<DiffFlameNode> {
    compare_cpu_profiles_with_mode(before, after, true)
}

/// Computes a differential flamegraph comparing `before` vs. `after` CPU profiles in either
/// share-normalized mode (`normalized = true`, default) or absolute microsecond mode (`normalized = false`).
#[must_use]
pub fn compare_cpu_profiles_with_mode(
    before: &CpuProfileReport,
    after: &CpuProfileReport,
    normalized: bool,
) -> Vec<DiffFlameNode> {
    let before_map = collect_function_totals(&before.root);
    let after_map = collect_function_totals(&after.root);
    let before_total = before.total_us.max(1) as f64;
    let after_total = after.total_us.max(1) as f64;

    let mut all_keys: Vec<(String, Option<String>)> =
        before_map.keys().chain(after_map.keys()).cloned().collect();
    all_keys.sort();
    all_keys.dedup();

    let mut diffs: Vec<DiffFlameNode> = all_keys
        .into_iter()
        .filter(|(name, _)| name != "(root)")
        .map(|(name, file_path)| {
            let before_us = before_map
                .get(&(name.clone(), file_path.clone()))
                .copied()
                .unwrap_or(0);
            let after_us = after_map
                .get(&(name.clone(), file_path.clone()))
                .copied()
                .unwrap_or(0);
            let before_pct = (before_us as f64 / before_total) * 100.0;
            let after_pct = (after_us as f64 / after_total) * 100.0;

            let (delta_us, delta_pct) = if normalized {
                let expected_after_us = ((before_us as f64 / before_total) * after_total).round();
                let norm_delta_us = (after_us as f64 - expected_after_us).round() as i64;
                let norm_delta_pct = after_pct - before_pct;
                (norm_delta_us, norm_delta_pct)
            } else {
                let raw_delta_us = after_us as i64 - before_us as i64;
                let raw_delta_pct = if before_us > 0 {
                    (raw_delta_us as f64 / before_us as f64) * 100.0
                } else if after_us > 0 {
                    100.0
                } else {
                    0.0
                };
                (raw_delta_us, raw_delta_pct)
            };

            DiffFlameNode {
                name,
                file_path,
                before_us,
                after_us,
                delta_us,
                delta_pct,
                before_pct,
                after_pct,
            }
        })
        .collect();

    diffs.sort_by(|a, b| {
        b.delta_pct
            .abs()
            .total_cmp(&a.delta_pct.abs())
            .then_with(|| b.delta_us.unsigned_abs().cmp(&a.delta_us.unsigned_abs()))
            .then_with(|| a.name.cmp(&b.name))
    });
    diffs
}

fn collect_function_totals(root: &FlameFrameNode) -> FastMap<(String, Option<String>), u64> {
    let mut totals: FastMap<(String, Option<String>), u64> = FastMap::default();
    let mut active: HashSet<(String, Option<String>), BuildHasherDefault<Fnv1aHasher>> =
        HashSet::default();
    collect_function_totals_dfs(root, &mut active, &mut totals);
    totals
}

fn collect_function_totals_dfs(
    node: &FlameFrameNode,
    active: &mut HashSet<(String, Option<String>), BuildHasherDefault<Fnv1aHasher>>,
    totals: &mut FastMap<(String, Option<String>), u64>,
) {
    let key = (node.name.clone(), node.file_path.clone());
    let inserted = active.insert(key.clone());
    if inserted {
        *totals.entry(key.clone()).or_insert(0) += node.total_us;
    }
    for child in &node.children {
        collect_function_totals_dfs(child, active, totals);
    }
    if inserted {
        active.remove(&key);
    }
}

/// Classifies a stack frame into a semantic category for theme-token flamegraph coloring.
#[must_use]
pub fn classify_frame_category(name: &str, file_path: Option<&str>) -> FrameCategory {
    let lower_name = name.to_ascii_lowercase();
    let lower_path = file_path.map(str::to_ascii_lowercase).unwrap_or_default();

    if matches!(lower_name.as_str(), "(root)" | "(idle)" | "(program)") {
        return FrameCategory::Idle;
    }
    if lower_name.contains("garbage collector")
        || lower_name.contains("::gc::")
        || lower_name.starts_with("gc_")
    {
        return FrameCategory::Gc;
    }
    if lower_name.starts_with("v8::")
        || lower_name.starts_with("std::")
        || lower_name.starts_with("core::")
        || lower_name.starts_with("alloc::")
        || lower_name.contains("(native)")
        || lower_path.starts_with("node:")
        || lower_path.starts_with("internal/")
    {
        return FrameCategory::Runtime;
    }
    if lower_path.contains("node_modules/")
        || lower_name.starts_with("@angular/")
        || lower_name.starts_with("rxjs")
        || lower_name.starts_with("tokio::")
        || lower_name.starts_with("serde")
        || lower_name.starts_with("tauri::")
    {
        return FrameCategory::Framework;
    }
    if lower_path.ends_with(".c")
        || lower_path.ends_with(".cpp")
        || lower_path.ends_with(".cc")
        || lower_path.ends_with(".so")
        || lower_path.ends_with(".dylib")
        || lower_name.contains("[native]")
    {
        return FrameCategory::Native;
    }
    if !lower_path.is_empty() || !lower_name.starts_with('(') {
        return FrameCategory::App;
    }
    FrameCategory::Other
}

fn ratio_pct(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64) * 100.0
    }
}
