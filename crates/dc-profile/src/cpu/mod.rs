mod report;
#[cfg(test)]
mod tests;

pub use report::{classify_frame_category, compare_cpu_profiles, compare_cpu_profiles_with_mode};
#[cfg(test)]
pub use tests::mock_cpu_profile_report;

use crate::models::{CpuProfileReport, CpuProfileSourceKind, FlameFrameNode, FrameCategory};
use dc_core::{DcError, DcErrorCode, DcResult};
use report::{finalize_report, materialize_flame_tree};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Default microseconds represented by a single sample unit in collapsed stack (`.folded`) files
/// (~1 kHz sampling frequency, matching `samply` / `cargo-flamegraph` defaults).
pub const DEFAULT_FOLDED_SAMPLE_US: u64 = 1_000;

const MAX_STACK_DEPTH: usize = 512;

/// Fast non-cryptographic 64-bit FNV-1a hasher used strictly for internal transient aggregation maps.
#[derive(Default)]
pub(super) struct Fnv1aHasher {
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

pub(super) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<Fnv1aHasher>>;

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
pub(super) struct ParsedFrameMeta {
    pub(super) name: String,
    pub(super) file_path: Option<String>,
    pub(super) line: Option<u32>,
    pub(super) category: FrameCategory,
}

#[derive(Debug)]
pub(super) struct ArenaNode {
    pub(super) meta_id: usize,
    pub(super) self_us: u64,
    pub(super) total_us: u64,
    pub(super) sample_count: u64,
    pub(super) children: Vec<(usize, usize)>, // (meta_id, child_arena_idx)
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

pub(super) fn compute_totals_iterative(arena: &mut [ArenaNode]) {
    // Arena nodes are always pushed after their parent, so reverse order is a valid postorder!
    for idx in (0..arena.len()).rev() {
        let mut total = arena[idx].self_us;
        for &(_, child_idx) in &arena[idx].children {
            total = total.saturating_add(arena[child_idx].total_us);
        }
        arena[idx].total_us = total;
    }
}
