use crate::models::{
    CallTreeRow, CpuProfileReport, CpuProfileSourceKind, DiffFlameNode, FlameFrameNode,
    FrameCategory, HotspotRow, InlineHeatAnnotation,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Default microseconds represented by a single sample unit in collapsed stack (`.folded`) files
/// (~1 kHz sampling frequency, matching `samply` / `cargo-flamegraph` defaults).
pub const DEFAULT_FOLDED_SAMPLE_US: u64 = 1_000;

const MAX_STACK_DEPTH: usize = 512;

/// Fast non-cryptographic 64-bit FNV-1a hasher used strictly for internal transient aggregation maps.
#[derive(Default)]
struct Fnv1aHasher {
    state: u64,
}

impl Hasher for Fnv1aHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.state == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.state
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.state = h;
    }

    fn finish(&self) -> u64 {
        self.state
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<Fnv1aHasher>>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawV8CpuProfile {
    #[serde(default)]
    nodes: Vec<RawV8ProfileNode>,
    #[serde(default)]
    samples: Vec<u64>,
    #[serde(default)]
    time_deltas: Vec<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawV8ProfileNode {
    id: u64,
    call_frame: RawV8CallFrame,
    #[serde(default)]
    hit_count: u64,
    #[serde(default)]
    children: Vec<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawV8CallFrame {
    #[serde(default)]
    function_name: String,
    #[serde(default)]
    url: String,
    #[serde(default = "default_neg_one")]
    line_number: i64,
}

fn default_neg_one() -> i64 {
    -1
}

#[derive(Debug, Clone)]
struct ParsedFrameMeta {
    name: String,
    file_path: Option<String>,
    line: Option<u32>,
    category: FrameCategory,
}

#[derive(Debug)]
struct ArenaNode {
    meta_id: usize,
    self_us: u64,
    total_us: u64,
    sample_count: u64,
    children: Vec<(usize, usize)>, // (meta_id, child_arena_idx)
}

impl ArenaNode {
    fn new(meta_id: usize) -> Self {
        Self {
            meta_id,
            self_us: 0,
            total_us: 0,
            sample_count: 0,
            children: Vec::new(),
        }
    }
}

/// Parses a V8 Inspector `.cpuprofile` JSON string into a full [`CpuProfileReport`].
pub fn parse_v8_cpuprofile(json: &str) -> DcResult<CpuProfileReport> {
    let raw: RawV8CpuProfile = serde_json::from_str(json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid V8 .cpuprofile JSON: {err}"),
        )
    })?;

    if raw.nodes.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "V8 .cpuprofile contains no nodes",
        ));
    }

    let mut id_to_idx: FastMap<u64, usize> = FastMap::default();
    id_to_idx.reserve(raw.nodes.len());
    let mut has_parent: HashSet<u64, BuildHasherDefault<Fnv1aHasher>> = HashSet::default();
    has_parent.reserve(raw.nodes.len());

    for (idx, node) in raw.nodes.iter().enumerate() {
        id_to_idx.insert(node.id, idx);
        for &child_id in &node.children {
            has_parent.insert(child_id);
        }
    }

    let mut self_us_by_idx = vec![0u64; raw.nodes.len()];
    let mut samples_by_idx = vec![0u64; raw.nodes.len()];

    if !raw.samples.is_empty() {
        let default_delta = raw
            .time_deltas
            .iter()
            .copied()
            .find(|&d| d > 0)
            .unwrap_or(DEFAULT_FOLDED_SAMPLE_US as i64) as u64;
        for (i, &node_id) in raw.samples.iter().enumerate() {
            if let Some(&idx) = id_to_idx.get(&node_id) {
                let delta = raw
                    .time_deltas
                    .get(i)
                    .copied()
                    .map_or(default_delta, |d| d.max(0) as u64);
                self_us_by_idx[idx] = self_us_by_idx[idx].saturating_add(delta);
                samples_by_idx[idx] = samples_by_idx[idx].saturating_add(1);
            }
        }
    } else {
        for (idx, node) in raw.nodes.iter().enumerate() {
            if node.hit_count > 0 {
                samples_by_idx[idx] = node.hit_count;
                self_us_by_idx[idx] = node.hit_count.saturating_mul(DEFAULT_FOLDED_SAMPLE_US);
            }
        }
    }

    let root_idx = raw
        .nodes
        .iter()
        .enumerate()
        .find(|(_, n)| !has_parent.contains(&n.id) && n.call_frame.function_name == "(root)")
        .or_else(|| {
            raw.nodes
                .iter()
                .enumerate()
                .find(|(_, n)| !has_parent.contains(&n.id))
        })
        .map_or(0, |(idx, _)| idx);

    let mut metas: Vec<ParsedFrameMeta> = Vec::with_capacity(raw.nodes.len());
    let mut meta_dedup: FastMap<(String, Option<String>, Option<u32>), usize> = FastMap::default();
    meta_dedup.reserve(raw.nodes.len());

    let mut arena: Vec<ArenaNode> = Vec::with_capacity(raw.nodes.len());
    let mut visited: HashSet<u64, BuildHasherDefault<Fnv1aHasher>> = HashSet::default();
    visited.reserve(raw.nodes.len());

    let root_arena_idx = build_v8_arena(
        root_idx,
        0,
        &raw.nodes,
        &id_to_idx,
        &self_us_by_idx,
        &samples_by_idx,
        &mut metas,
        &mut meta_dedup,
        &mut arena,
        &mut visited,
    );

    Ok(finalize_report(
        CpuProfileSourceKind::V8CpuProfile,
        "V8 CPU Profile".to_owned(),
        root_arena_idx,
        &metas,
        &mut arena,
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_v8_arena(
    raw_idx: usize,
    depth: usize,
    nodes: &[RawV8ProfileNode],
    id_to_idx: &FastMap<u64, usize>,
    self_us_by_idx: &[u64],
    samples_by_idx: &[u64],
    metas: &mut Vec<ParsedFrameMeta>,
    meta_dedup: &mut FastMap<(String, Option<String>, Option<u32>), usize>,
    arena: &mut Vec<ArenaNode>,
    visited: &mut HashSet<u64, BuildHasherDefault<Fnv1aHasher>>,
) -> usize {
    let raw_node = &nodes[raw_idx];
    visited.insert(raw_node.id);

    let name = if raw_node.call_frame.function_name.trim().is_empty() {
        "(anonymous)".to_owned()
    } else {
        raw_node.call_frame.function_name.clone()
    };
    let file_path = if raw_node.call_frame.url.trim().is_empty() {
        None
    } else {
        Some(raw_node.call_frame.url.clone())
    };
    let line = if raw_node.call_frame.line_number >= 0 {
        Some((raw_node.call_frame.line_number + 1) as u32)
    } else {
        None
    };

    let key = (name.clone(), file_path.clone(), line);
    let meta_id = if let Some(&existing) = meta_dedup.get(&key) {
        existing
    } else {
        let id = metas.len();
        let category = classify_frame_category(&name, file_path.as_deref());
        metas.push(ParsedFrameMeta {
            name,
            file_path,
            line,
            category,
        });
        meta_dedup.insert(key, id);
        id
    };

    let arena_idx = arena.len();
    let mut node = ArenaNode::new(meta_id);
    node.self_us = self_us_by_idx[raw_idx];
    node.sample_count = samples_by_idx[raw_idx];
    arena.push(node);

    if depth < MAX_STACK_DEPTH {
        let mut child_links = Vec::with_capacity(raw_node.children.len());
        for &child_id in &raw_node.children {
            if visited.contains(&child_id) {
                continue;
            }
            if let Some(&child_raw_idx) = id_to_idx.get(&child_id) {
                let child_arena_idx = build_v8_arena(
                    child_raw_idx,
                    depth + 1,
                    nodes,
                    id_to_idx,
                    self_us_by_idx,
                    samples_by_idx,
                    metas,
                    meta_dedup,
                    arena,
                    visited,
                );
                let child_meta = arena[child_arena_idx].meta_id;
                child_links.push((child_meta, child_arena_idx));
            }
        }
        arena[arena_idx].children = child_links;
    }

    visited.remove(&raw_node.id);
    arena_idx
}

/// Parses collapsed stacks (`.folded` format produced by `samply`, `cargo-flamegraph`, `perf`)
/// using [`DEFAULT_FOLDED_SAMPLE_US`] per sample count.
pub fn parse_collapsed_stacks(folded: &str) -> DcResult<CpuProfileReport> {
    parse_collapsed_stacks_with_sample_us(folded, DEFAULT_FOLDED_SAMPLE_US)
}

/// Parses collapsed stacks (`.folded`) with an explicit microseconds-per-sample multiplier.
pub fn parse_collapsed_stacks_with_sample_us(
    folded: &str,
    us_per_sample: u64,
) -> DcResult<CpuProfileReport> {
    let unit_us = us_per_sample.max(1);
    let (metas, mut arena) = aggregate_folded_into_arena(folded, unit_us)?;
    Ok(finalize_report(
        CpuProfileSourceKind::CollapsedStacks,
        "Collapsed Stacks Profile".to_owned(),
        0,
        &metas,
        &mut arena,
    ))
}

/// High-throughput helper that aggregates and lays out collapsed stack frames into a
/// [`FlameFrameNode`] tree (useful for rapid zoom/filter re-layout and benchmarks).
pub fn aggregate_and_layout_folded_stacks(
    folded: &str,
    us_per_sample: u64,
) -> DcResult<FlameFrameNode> {
    let unit_us = us_per_sample.max(1);
    let (metas, mut arena) = aggregate_folded_into_arena(folded, unit_us)?;
    compute_totals_iterative(&mut arena);
    let root_total = arena[0].total_us;
    let mut next_id = 1u64;
    let mut max_depth = 0u32;
    Ok(materialize_flame_tree(
        0,
        0,
        0.0,
        root_total,
        &metas,
        &arena,
        &mut next_id,
        &mut max_depth,
    ))
}

fn aggregate_folded_into_arena(
    folded: &str,
    unit_us: u64,
) -> DcResult<(Vec<ParsedFrameMeta>, Vec<ArenaNode>)> {
    let mut label_to_meta: FastMap<&str, usize> = FastMap::default();
    let mut metas: Vec<ParsedFrameMeta> = Vec::with_capacity(256);
    metas.push(ParsedFrameMeta {
        name: "(root)".to_owned(),
        file_path: None,
        line: None,
        category: FrameCategory::Idle,
    });

    let mut arena: Vec<ArenaNode> = Vec::with_capacity(512);
    arena.push(ArenaNode::new(0));
    let mut edge_index: FastMap<(usize, usize), usize> = FastMap::default();

    let mut parsed_lines = 0usize;

    for (line_idx, raw_line) in folded.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((stack_part, weight_str)) = trimmed.rsplit_once(|c: char| c.is_ascii_whitespace())
        else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Malformed collapsed stack line {}: expected '<frames> <count>'",
                    line_idx + 1
                ),
            ));
        };
        let weight: u64 = weight_str.trim().parse().map_err(|_| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Invalid sample weight '{}' on line {}",
                    weight_str.trim(),
                    line_idx + 1
                ),
            )
        })?;
        if weight == 0 {
            continue;
        }

        let mut curr = 0usize;
        let mut depth = 0usize;
        for raw_frame in stack_part.split(';') {
            let label = raw_frame.trim();
            if label.is_empty() {
                continue;
            }
            depth += 1;
            if depth > MAX_STACK_DEPTH {
                break;
            }

            let meta_id = if let Some(&id) = label_to_meta.get(label) {
                id
            } else {
                let id = metas.len();
                metas.push(parse_folded_frame_label(label));
                label_to_meta.insert(label, id);
                id
            };

            let child_idx = if arena[curr].children.len() <= 8 {
                if let Some(&(_, existing)) =
                    arena[curr].children.iter().find(|&&(m, _)| m == meta_id)
                {
                    existing
                } else {
                    let next_idx = arena.len();
                    arena.push(ArenaNode::new(meta_id));
                    arena[curr].children.push((meta_id, next_idx));
                    if arena[curr].children.len() > 8 {
                        for &(cm, ci) in &arena[curr].children {
                            edge_index.insert((curr, cm), ci);
                        }
                    }
                    next_idx
                }
            } else if let Some(&existing) = edge_index.get(&(curr, meta_id)) {
                existing
            } else {
                let next_idx = arena.len();
                arena.push(ArenaNode::new(meta_id));
                arena[curr].children.push((meta_id, next_idx));
                edge_index.insert((curr, meta_id), next_idx);
                next_idx
            };

            curr = child_idx;
        }

        if curr != 0 {
            parsed_lines += 1;
            arena[curr].sample_count = arena[curr].sample_count.saturating_add(weight);
            arena[curr].self_us = arena[curr]
                .self_us
                .saturating_add(weight.saturating_mul(unit_us));
        }
    }

    if parsed_lines == 0 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Collapsed stacks input contains no valid stack samples",
        ));
    }

    Ok((metas, arena))
}

fn parse_folded_frame_label(label: &str) -> ParsedFrameMeta {
    // Support optional `func_name (path/to/file.rs:42)` location annotations.
    if let Some(open_idx) = label.rfind(" (")
        && label.ends_with(')')
    {
        let inner = &label[open_idx + 2..label.len() - 1];
        if let Some((path, line_str)) = inner.rsplit_once(':')
            && let Ok(line_num) = line_str.parse::<u32>()
            && !path.is_empty()
        {
            let name = label[..open_idx].trim().to_owned();
            let file_path = Some(path.to_owned());
            let category = classify_frame_category(&name, file_path.as_deref());
            return ParsedFrameMeta {
                name,
                file_path,
                line: Some(line_num),
                category,
            };
        }
    }
    let name = label.to_owned();
    let category = classify_frame_category(&name, None);
    ParsedFrameMeta {
        name,
        file_path: None,
        line: None,
        category,
    }
}

fn compute_totals_iterative(arena: &mut [ArenaNode]) {
    // Arena nodes are always pushed after their parent, so reverse order is a valid postorder!
    for idx in (0..arena.len()).rev() {
        let mut total = arena[idx].self_us;
        for &(_, child_idx) in &arena[idx].children {
            total = total.saturating_add(arena[child_idx].total_us);
        }
        arena[idx].total_us = total;
    }
}

fn finalize_report(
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
fn materialize_flame_tree(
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

/// Returns a deterministic realistic [`CpuProfileReport`] for tests and browser preview mode.
#[must_use]
pub fn mock_cpu_profile_report() -> CpuProfileReport {
    let folded = "\
renderViewport (packages/super-editor/src/viewport.ts:42);tokenizeVisibleLines (crates/dc-editor-core/src/syntax.rs:118);treeSitterQuery (crates/dc-editor-core/src/syntax.rs:204) 48
renderViewport (packages/super-editor/src/viewport.ts:42);tokenizeVisibleLines (crates/dc-editor-core/src/syntax.rs:118);mergeSemanticTokens (crates/dc-editor-core/src/semantic.rs:76) 24
renderViewport (packages/super-editor/src/viewport.ts:42);computeRopeFrame (crates/dc-editor-core/src/frame.rs:64) 18
renderViewport (packages/super-editor/src/viewport.ts:42);@angular/core/detectChanges (node_modules/@angular/core/fesm2022/core.mjs:812) 14
workspaceIndexTick (crates/dc-index/src/indexer.rs:95);parseSymbols (crates/dc-index/src/symbols.rs:51) 31
workspaceIndexTick (crates/dc-index/src/indexer.rs:95);writeSqliteBatch (crates/dc-index/src/store.rs:142) 19
(garbage collector) 6
";
    match parse_collapsed_stacks_with_sample_us(folded, DEFAULT_FOLDED_SAMPLE_US) {
        Ok(mut report) => {
            report.source_kind = CpuProfileSourceKind::Mock;
            report.title = "Dev Commander Sample CPU Profile".to_owned();
            report
        }
        Err(_) => CpuProfileReport {
            source_kind: CpuProfileSourceKind::Mock,
            title: "Dev Commander Sample CPU Profile".to_owned(),
            total_us: 0,
            total_samples: 0,
            max_depth: 0,
            frame_count: 1,
            root: FlameFrameNode {
                id: 1,
                name: "(root)".to_owned(),
                file_path: None,
                line: None,
                category: FrameCategory::Idle,
                self_us: 0,
                total_us: 0,
                sample_count: 0,
                depth: 0,
                start_ratio: 0.0,
                width_ratio: 0.0,
                children: Vec::new(),
            },
            call_tree: Vec::new(),
            hotspots: Vec::new(),
            inline_heat: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_V8_CPUPROFILE: &str = r#"{
        "nodes": [
            {
                "id": 1,
                "callFrame": { "functionName": "(root)", "scriptId": "0", "url": "", "lineNumber": -1, "columnNumber": -1 },
                "hitCount": 0,
                "children": [2, 5]
            },
            {
                "id": 2,
                "callFrame": { "functionName": "renderApp", "scriptId": "10", "url": "src/app.ts", "lineNumber": 9, "columnNumber": 0 },
                "hitCount": 1,
                "children": [3, 4]
            },
            {
                "id": 3,
                "callFrame": { "functionName": "tokenizeLine", "scriptId": "11", "url": "src/lexer.ts", "lineNumber": 41, "columnNumber": 4 },
                "hitCount": 3,
                "children": []
            },
            {
                "id": 4,
                "callFrame": { "functionName": "detectChanges", "scriptId": "12", "url": "node_modules/@angular/core/core.mjs", "lineNumber": 120, "columnNumber": 2 },
                "hitCount": 1,
                "children": []
            },
            {
                "id": 5,
                "callFrame": { "functionName": "(garbage collector)", "scriptId": "0", "url": "", "lineNumber": -1, "columnNumber": -1 },
                "hitCount": 1,
                "children": []
            }
        ],
        "startTime": 1000000,
        "endTime": 1010000,
        "samples": [2, 3, 3, 3, 4, 5],
        "timeDeltas": [1000, 2000, 2500, 1500, 2000, 1000]
    }"#;

    #[test]
    fn parses_v8_cpuprofile_with_normalized_flamegraph_call_tree_hotspots_and_heat() {
        let report = parse_v8_cpuprofile(SAMPLE_V8_CPUPROFILE).expect("parse v8 cpuprofile");
        assert_eq!(report.source_kind, CpuProfileSourceKind::V8CpuProfile);
        assert_eq!(report.total_us, 10_000);
        assert_eq!(report.total_samples, 6);
        assert_eq!(report.root.width_ratio, 1.0);
        assert_eq!(report.root.children.len(), 2);

        // Top hotspot by self_us must be tokenizeLine (6000 us = 60%)
        assert_eq!(report.hotspots[0].name, "tokenizeLine");
        assert_eq!(report.hotspots[0].self_us, 6_000);
        assert_eq!(report.hotspots[0].total_us, 6_000);
        assert_eq!(report.hotspots[0].line, Some(42)); // 0-based 41 -> 1-based 42
        assert!((report.hotspots[0].self_pct - 60.0).abs() < 1e-6);

        // Call tree has root + 4 frames
        assert_eq!(report.call_tree.len(), 5);
        assert_eq!(report.call_tree[0].name, "(root)");
        assert_eq!(report.call_tree[1].name, "renderApp");
        assert_eq!(report.call_tree[1].total_us, 9_000);

        // Inline heat annotations contain source file locations only (excludes GC/root)
        assert!(
            report
                .inline_heat
                .iter()
                .any(|h| { h.file_path == "src/lexer.ts" && h.line == 42 && h.self_us == 6_000 })
        );
        assert!(
            report
                .hotspots
                .iter()
                .any(|h| h.name == "detectChanges" && h.category == FrameCategory::Framework)
        );
        assert!(
            report
                .hotspots
                .iter()
                .any(|h| h.name == "(garbage collector)" && h.category == FrameCategory::Gc)
        );
    }

    #[test]
    fn parses_collapsed_stacks_and_handles_recursion_without_double_counting() {
        let folded = "\
# samply collapsed stacks
main;parse;lex 42
main;parse;parse;lex 18
main;emit 40
";
        let report = parse_collapsed_stacks(folded).expect("parse folded stacks");
        assert_eq!(report.total_samples, 100);
        assert_eq!(report.total_us, 100_000);

        // lex appears at two call paths -> self_us = (42 + 18) * 1000 = 60_000
        let lex = report
            .hotspots
            .iter()
            .find(|h| h.name == "lex")
            .expect("lex hotspot");
        assert_eq!(lex.self_us, 60_000);
        assert_eq!(lex.total_us, 60_000);

        // Recursive `parse` must NOT double-count total_us (must equal 60_000, not 78_000)
        let parse = report
            .hotspots
            .iter()
            .find(|h| h.name == "parse")
            .expect("parse hotspot");
        assert_eq!(parse.total_us, 60_000);
    }

    #[test]
    fn compares_cpu_profiles_identifying_regressions_and_improvements() {
        let before = parse_collapsed_stacks("main;lex 100\nmain;parse 200\n").expect("before");
        let after = parse_collapsed_stacks("main;lex 150\nmain;parse 120\n").expect("after");

        // Normalized mode (default): lex grew from 33.33% -> 55.56% (+22.22pp), parse dropped from 66.67% -> 44.44% (-22.22pp).
        let norm_diffs = compare_cpu_profiles(&before, &after);
        let norm_lex = norm_diffs
            .iter()
            .find(|d| d.name == "lex")
            .expect("lex diff");
        assert!(norm_lex.delta_pct > 20.0);
        assert!(norm_lex.delta_us > 0);
        let norm_parse = norm_diffs
            .iter()
            .find(|d| d.name == "parse")
            .expect("parse diff");
        assert!(norm_parse.delta_pct < -20.0);
        assert!(norm_parse.delta_us < 0);

        // Comparing a 20s capture vs 10s capture with identical CPU share distribution MUST report 0% regression!
        let double_len =
            parse_collapsed_stacks("main;lex 200\nmain;parse 400\n").expect("double_len");
        let zero_diffs = compare_cpu_profiles(&before, &double_len);
        for row in &zero_diffs {
            assert!(
                row.delta_pct.abs() < 1e-6 && row.delta_us == 0,
                "Expected zero normalized regression for 2x duration capture, got {row:?}"
            );
        }

        // Absolute mode still reports raw microsecond differences.
        let abs_diffs = compare_cpu_profiles_with_mode(&before, &after, false);
        let abs_lex = abs_diffs.iter().find(|d| d.name == "lex").expect("abs lex");
        assert_eq!(abs_lex.before_us, 100_000);
        assert_eq!(abs_lex.after_us, 150_000);
        assert_eq!(abs_lex.delta_us, 50_000);
        assert!((abs_lex.delta_pct - 50.0).abs() < 1e-6);

        let abs_parse = abs_diffs
            .iter()
            .find(|d| d.name == "parse")
            .expect("abs parse");
        assert_eq!(abs_parse.before_us, 200_000);
        assert_eq!(abs_parse.after_us, 120_000);
        assert_eq!(abs_parse.delta_us, -80_000);
        assert!((abs_parse.delta_pct - (-40.0)).abs() < 1e-6);
    }

    #[test]
    fn mock_cpu_profile_report_is_deterministic_and_non_empty() {
        let report = mock_cpu_profile_report();
        assert_eq!(report.source_kind, CpuProfileSourceKind::Mock);
        assert!(report.total_us > 0);
        assert!(!report.hotspots.is_empty());
        assert!(!report.inline_heat.is_empty());
        assert_eq!(report, mock_cpu_profile_report());
    }

    #[test]
    fn guards_against_cyclic_v8_nodes_and_hit_count_fallback() {
        let cyclic = r#"{
            "nodes": [
                { "id": 1, "callFrame": { "functionName": "(root)" }, "hitCount": 0, "children": [2] },
                { "id": 2, "callFrame": { "functionName": "a", "url": "src/a.ts", "lineNumber": 0 }, "hitCount": 3, "children": [3] },
                { "id": 3, "callFrame": { "functionName": "b", "url": "src/b.ts", "lineNumber": 5 }, "hitCount": 2, "children": [2] }
            ]
        }"#;
        let report = parse_v8_cpuprofile(cyclic).expect("parse cyclic v8 profile without panic");
        assert_eq!(report.total_samples, 5);
        assert_eq!(report.total_us, 5_000);
        assert_eq!(report.hotspots[0].name, "a");
        assert_eq!(report.hotspots[0].self_us, 3_000);
    }

    #[test]
    fn rejects_invalid_v8_and_collapsed_stack_inputs() {
        assert!(parse_v8_cpuprofile("{invalid").is_err());
        assert!(parse_v8_cpuprofile(r#"{"nodes":[]}"#).is_err());
        assert!(parse_collapsed_stacks("# only comment\n\n").is_err());
        assert!(parse_collapsed_stacks("main;lex not_a_number").is_err());
    }
}
