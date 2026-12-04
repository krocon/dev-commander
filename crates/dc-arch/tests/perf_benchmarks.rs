use dc_arch::{
    ArchEdge, ArchEdgeKind, ArchNode, ArchNodeKind, compute_coupling_metrics,
    compute_layered_positions, detect_cycles,
};
use std::collections::BTreeMap;
use std::time::Instant;

#[test]
#[ignore = "Release performance benchmark (Prompt 045): run with cargo test --release -- --ignored --nocapture"]
fn measure_arch_1k_nodes() {
    let node_count = 1_000usize;
    let mut nodes = Vec::with_capacity(node_count);
    for i in 0..node_count {
        let pkg = i / 50;
        nodes.push(ArchNode {
            id: format!("packages/pkg-{pkg:02}/src/mod_{i:04}.ts"),
            label: format!("mod_{i:04}.ts"),
            kind: ArchNodeKind::File,
            group: format!("packages/pkg-{pkg:02}"),
            path: Some(format!("packages/pkg-{pkg:02}/src/mod_{i:04}.ts")),
            line: Some(1),
            language: Some("typescript".to_string()),
            is_external: false,
            is_test: i % 10 == 0,
            in_cycle: false,
            x: 0.0,
            y: 0.0,
            layer: 0,
            metadata: BTreeMap::new(),
        });
    }

    let mut edges = Vec::with_capacity(node_count * 3);
    for i in 0..node_count {
        // Layered forward edges across modules.
        if i + 1 < node_count {
            edges.push(ArchEdge {
                id: format!("e-fwd1-{i}"),
                source: nodes[i].id.clone(),
                target: nodes[i + 1].id.clone(),
                kind: ArchEdgeKind::Import,
                label: None,
                source_file: nodes[i].path.clone(),
                line: Some(1),
                is_cycle: false,
                is_violation: false,
            });
        }
        if i + 7 < node_count {
            edges.push(ArchEdge {
                id: format!("e-fwd7-{i}"),
                source: nodes[i].id.clone(),
                target: nodes[i + 7].id.clone(),
                kind: ArchEdgeKind::Import,
                label: None,
                source_file: nodes[i].path.clone(),
                line: Some(2),
                is_cycle: false,
                is_violation: false,
            });
        }
        // Deterministic localized 4-node cycles every 100 nodes.
        if i % 100 == 3 {
            edges.push(ArchEdge {
                id: format!("e-cyc-{i}"),
                source: nodes[i].id.clone(),
                target: nodes[i - 3].id.clone(),
                kind: ArchEdgeKind::Import,
                label: None,
                source_file: nodes[i].path.clone(),
                line: Some(3),
                is_cycle: false,
                is_violation: false,
            });
        }
    }

    let t_total = Instant::now();

    let t_tarjan = Instant::now();
    let cycles = detect_cycles(&nodes, &edges);
    let tarjan_ms = t_tarjan.elapsed().as_millis();

    let t_coupling = Instant::now();
    let coupling = compute_coupling_metrics(&nodes, &edges);
    let coupling_ms = t_coupling.elapsed().as_millis();

    let t_layout = Instant::now();
    compute_layered_positions(&mut nodes, &edges);
    let layout_ms = t_layout.elapsed().as_millis();

    let total_ms = t_total.elapsed().as_millis();

    println!(
        "[bench] dc-arch nodes={node_count} edges={} total={total_ms}ms tarjan={tarjan_ms}ms coupling={coupling_ms}ms layout={layout_ms}ms cycles={}",
        edges.len(),
        cycles.len()
    );

    assert_eq!(coupling.len(), node_count);
    assert_eq!(cycles.len(), 10);
    assert!(
        total_ms < 150,
        "Architecture graph 1k-node benchmark exceeded 150ms budget: {total_ms}ms"
    );
}
