use super::*;
use crate::models::{ArchEdgeKind, ArchNodeKind};
use std::collections::BTreeMap;
use tempfile::TempDir;

fn make_node(id: &str, group: &str, is_test: bool) -> ArchNode {
    ArchNode {
        id: id.to_string(),
        label: id.to_string(),
        kind: ArchNodeKind::File,
        group: group.to_string(),
        path: Some(id.to_string()),
        line: None,
        language: Some("typescript".to_string()),
        is_external: false,
        is_test,
        in_cycle: false,
        x: 0.0,
        y: 0.0,
        layer: 0,
        metadata: BTreeMap::new(),
    }
}

fn make_edge(src: &str, dst: &str) -> ArchEdge {
    ArchEdge {
        id: format!("{src}->{dst}"),
        source: src.to_string(),
        target: dst.to_string(),
        kind: ArchEdgeKind::Import,
        label: None,
        source_file: Some(src.to_string()),
        line: Some(1),
        is_cycle: false,
        is_violation: false,
    }
}

#[test]
fn detects_tarjan_scc_cycles_and_shortest_cycle_paths() {
    let nodes = vec![
        make_node("a.ts", "pkg", false),
        make_node("b.ts", "pkg", false),
        make_node("c.ts", "pkg", false),
        make_node("d.ts", "pkg", false),
        make_node("self.ts", "pkg", false),
    ];
    let edges = vec![
        make_edge("a.ts", "b.ts"),
        make_edge("b.ts", "c.ts"),
        make_edge("c.ts", "a.ts"),
        make_edge("c.ts", "d.ts"),
        make_edge("self.ts", "self.ts"),
    ];

    let cycles = detect_cycles(&nodes, &edges);
    assert_eq!(cycles.len(), 2);

    let self_cycle = cycles.iter().find(|c| c.length == 1).expect("self loop");
    assert_eq!(self_cycle.path, vec!["self.ts", "self.ts"]);

    let tri_cycle = cycles.iter().find(|c| c.length == 3).expect("3-node cycle");
    assert_eq!(tri_cycle.nodes, vec!["a.ts", "b.ts", "c.ts"]);
    assert_eq!(tri_cycle.path, vec!["a.ts", "b.ts", "c.ts", "a.ts"]);
}

#[test]
fn computes_coupling_instability_and_impact_with_tests() {
    let nodes = vec![
        make_node("core.ts", "core", false),
        make_node("svc.ts", "svc", false),
        make_node("ui.ts", "ui", false),
        make_node("ui.spec.ts", "ui", true),
        make_node("svc.spec.ts", "svc", true),
    ];
    let edges = vec![
        make_edge("svc.ts", "core.ts"),
        make_edge("ui.ts", "svc.ts"),
        make_edge("ui.spec.ts", "ui.ts"),
        make_edge("svc.spec.ts", "svc.ts"),
    ];

    let metrics = compute_coupling_metrics(&nodes, &edges);
    let core = metrics
        .iter()
        .find(|m| m.node_id == "core.ts")
        .expect("core metric");
    assert_eq!(core.fan_in, 1);
    assert_eq!(core.fan_out, 0);
    assert!((core.instability - 0.0).abs() < 1e-6);

    let ui_spec = metrics
        .iter()
        .find(|m| m.node_id == "ui.spec.ts")
        .expect("spec metric");
    assert_eq!(ui_spec.fan_in, 0);
    assert_eq!(ui_spec.fan_out, 1);
    assert!((ui_spec.instability - 1.0).abs() < 1e-6);

    let impact = compute_impact_analysis("core.ts", &nodes, &edges);
    assert_eq!(impact.direct_dependents, vec!["svc.ts"]);
    assert_eq!(
        impact.transitive_dependents,
        vec!["svc.spec.ts", "svc.ts", "ui.spec.ts", "ui.ts"]
    );
    assert_eq!(impact.affected_tests, vec!["svc.spec.ts", "ui.spec.ts"]);
    assert_eq!(impact.affected_packages, vec!["core", "svc", "ui"]);
    assert!((impact.impact_score - 100.0).abs() < 1e-6);
}

#[test]
fn loads_and_validates_arch_boundary_rules() {
    let tmp = TempDir::new().expect("tempdir");
    let rules_dir = tmp.path().join(".dev-commander");
    std::fs::create_dir_all(&rules_dir).expect("mkdir .dev-commander");
    std::fs::write(
        rules_dir.join("arch-rules.json"),
        r#"{
  "rules": [
    {
      "id": "no-editor-to-workbench",
      "name": "Super-Editor must not import IDE Workbench",
      "fromPattern": "packages/super-editor/**",
      "toPattern": "packages/ide-workbench/**",
      "allow": false,
      "severity": "error"
    },
    {
      "id": "no-core-tauri",
      "name": "Core crates must be Tauri-free",
      "fromPattern": "crates/dc-*",
      "toPattern": "external:tauri",
      "allow": false,
      "severity": "error"
    }
  ]
}"#,
    )
    .expect("write rules");

    let rules = load_arch_rules(tmp.path()).expect("load rules");
    assert_eq!(rules.len(), 2);

    let nodes = vec![
        make_node(
            "packages/super-editor/src/ed.ts",
            "packages/super-editor",
            false,
        ),
        make_node(
            "packages/ide-workbench/src/wb.ts",
            "packages/ide-workbench",
            false,
        ),
        make_node("crates/dc-index", "crates", false),
        make_node("external:tauri", "external", false),
    ];
    let edges = vec![
        make_edge(
            "packages/super-editor/src/ed.ts",
            "packages/ide-workbench/src/wb.ts",
        ),
        make_edge("crates/dc-index", "external:tauri"),
    ];

    let violations = validate_boundaries(&nodes, &edges, &rules);
    assert_eq!(violations.len(), 2);
    assert_eq!(violations[0].rule_id, "no-core-tauri");
    assert_eq!(violations[1].rule_id, "no-editor-to-workbench");
}

#[test]
fn computes_deterministic_layered_positions() {
    let mut nodes = vec![
        make_node("app", "apps", false),
        make_node("feature", "packages", false),
        make_node("ui-kit", "packages", false),
    ];
    let edges = vec![
        make_edge("app", "feature"),
        make_edge("feature", "ui-kit"),
        make_edge("app", "ui-kit"),
    ];

    compute_layered_positions(&mut nodes, &edges);
    let app = nodes.iter().find(|n| n.id == "app").expect("app");
    let feature = nodes.iter().find(|n| n.id == "feature").expect("feature");
    let ui_kit = nodes.iter().find(|n| n.id == "ui-kit").expect("ui-kit");

    assert_eq!(app.layer, 0);
    assert_eq!(feature.layer, 1);
    assert_eq!(ui_kit.layer, 2);
    assert!(app.x < feature.x && feature.x < ui_kit.x);
}

#[test]
fn allow_rule_exempts_forbid_and_supports_clustered_radial_and_camel_case() {
    let nodes = vec![
        make_node("packages/a/src/x.ts", "packages/a", false),
        make_node("packages/b/src/y.ts", "packages/b", false),
        make_node("packages/a/src/z.ts", "packages/a", false),
    ];
    let edges = vec![
        make_edge("packages/a/src/x.ts", "packages/b/src/y.ts"),
        make_edge("packages/a/src/z.ts", "packages/b/src/y.ts"),
    ];
    let rules = vec![
        ArchBoundaryRule {
            id: "forbid-a-to-b".to_string(),
            name: "Forbid A -> B".to_string(),
            description: None,
            from_pattern: "packages/a/**".to_string(),
            to_pattern: "packages/b/**".to_string(),
            allow: false,
            severity: "error".to_string(),
        },
        ArchBoundaryRule {
            id: "allow-x-to-y".to_string(),
            name: "Allow explicit facade".to_string(),
            description: None,
            from_pattern: "packages/a/src/x.ts".to_string(),
            to_pattern: "packages/b/src/y.ts".to_string(),
            allow: true,
            severity: "info".to_string(),
        },
    ];

    let violations = validate_boundaries(&nodes, &edges, &rules);
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].source, "packages/a/src/z.ts");

    let mut clustered = nodes.clone();
    compute_clustered_positions(&mut clustered, &edges);
    assert!(clustered.iter().all(|n| n.x.is_finite() && n.y.is_finite()));

    let mut radial = nodes.clone();
    compute_radial_positions(&mut radial, &edges, Some("packages/b/src/y.ts"));
    let center = radial
        .iter()
        .find(|n| n.id == "packages/b/src/y.ts")
        .expect("center");
    assert_eq!(center.layer, 0);

    let report = finalize_graph_report(
        ArchGraphLevel::FileImports,
        LayoutMode::Layered,
        nodes,
        edges,
        &rules,
    );
    let json = serde_json::to_string(&report).expect("serialize report");
    assert!(json.contains("\"level\":\"fileImports\""));
    assert!(json.contains("\"isViolation\":true"));
}
