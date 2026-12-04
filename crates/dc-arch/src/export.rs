use crate::models::{ArchEdgeKind, ArchGraphLevel, ArchGraphReport, ArchNode};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

const NODE_WIDTH: f64 = 188.0;
const NODE_HEIGHT: f64 = 48.0;
const SVG_PADDING: f64 = 48.0;

/// Exports an architecture graph report as valid Mermaid markup (`flowchart LR` or `classDiagram`).
pub fn export_graph_to_mermaid(report: &ArchGraphReport) -> String {
    if report.level == ArchGraphLevel::TypeComponent {
        return export_class_diagram_mermaid(report);
    }
    export_flowchart_mermaid(report)
}

fn export_flowchart_mermaid(report: &ArchGraphReport) -> String {
    let mut out = String::from("flowchart LR\n");
    let mut id_map: HashMap<&str, String> = HashMap::with_capacity(report.nodes.len());
    for (idx, node) in report.nodes.iter().enumerate() {
        id_map.insert(node.id.as_str(), format!("n{idx}"));
    }

    // Group nodes into subgraphs when there are multiple distinct groups.
    let mut by_group: BTreeMap<&str, Vec<&ArchNode>> = BTreeMap::new();
    for node in &report.nodes {
        by_group.entry(node.group.as_str()).or_default().push(node);
    }

    if by_group.len() > 1 {
        for (g_idx, (group_name, members)) in by_group.iter().enumerate() {
            let safe_group = escape_mermaid_label(group_name);
            let _ = writeln!(out, "  subgraph g{g_idx}[\"{safe_group}\"]");
            for node in members {
                if let Some(mid) = id_map.get(node.id.as_str()) {
                    let safe_label = escape_mermaid_label(&node.label);
                    let _ = writeln!(out, "    {mid}[\"{safe_label}\"]");
                }
            }
            out.push_str("  end\n");
        }
    } else {
        for node in &report.nodes {
            if let Some(mid) = id_map.get(node.id.as_str()) {
                let safe_label = escape_mermaid_label(&node.label);
                let _ = writeln!(out, "  {mid}[\"{safe_label}\"]");
            }
        }
    }

    for edge in &report.edges {
        let (Some(src), Some(dst)) = (
            id_map.get(edge.source.as_str()),
            id_map.get(edge.target.as_str()),
        ) else {
            continue;
        };
        if edge.is_violation {
            let _ = writeln!(out, "  {src} -.->|\"violation\"| {dst}");
        } else if edge.is_cycle {
            let _ = writeln!(out, "  {src} ==>|\"cycle\"| {dst}");
        } else {
            let _ = writeln!(out, "  {src} --> {dst}");
        }
    }

    let cycle_ids: Vec<&str> = report
        .nodes
        .iter()
        .filter(|n| n.in_cycle)
        .filter_map(|n| id_map.get(n.id.as_str()).map(String::as_str))
        .collect();
    if !cycle_ids.is_empty() {
        let _ = writeln!(out, "  class {} cycleNode", cycle_ids.join(","));
    }

    out
}

fn export_class_diagram_mermaid(report: &ArchGraphReport) -> String {
    let mut out = String::from("classDiagram\n");
    let mut id_map: HashMap<&str, String> = HashMap::with_capacity(report.nodes.len());
    for (idx, node) in report.nodes.iter().enumerate() {
        let mid = format!("T{idx}");
        let safe_label = escape_mermaid_label(&node.label);
        let _ = writeln!(out, "  class {mid}[\"{safe_label}\"]");
        id_map.insert(node.id.as_str(), mid);
    }

    for edge in &report.edges {
        let (Some(src), Some(dst)) = (
            id_map.get(edge.source.as_str()),
            id_map.get(edge.target.as_str()),
        ) else {
            continue;
        };
        match edge.kind {
            ArchEdgeKind::Extends => {
                let _ = writeln!(out, "  {dst} <|-- {src} : extends");
            }
            ArchEdgeKind::Implements => {
                let _ = writeln!(out, "  {dst} <|.. {src} : implements");
            }
            ArchEdgeKind::InjectDi => {
                let _ = writeln!(out, "  {src} ..> {dst} : inject");
            }
            ArchEdgeKind::Composition => {
                let _ = writeln!(out, "  {src} *-- {dst} : has");
            }
            _ => {
                let _ = writeln!(out, "  {src} --> {dst}");
            }
        }
    }

    out
}

/// Exports an architecture graph report as a clean, self-contained SVG document themed
/// exclusively with Dev Commander CSS custom properties (`--dc-*` / `--syn-*`) and
/// color-blind-safe stroke patterns + badges for cycles and boundary violations.
pub fn export_graph_to_svg(report: &ArchGraphReport) -> String {
    let (min_x, min_y, width, height) = compute_viewbox(&report.nodes);
    let node_by_id: HashMap<&str, &ArchNode> =
        report.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    let mut out = String::with_capacity(2048);
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{min_x:.1} {min_y:.1} {width:.1} {height:.1}\" width=\"{width:.0}\" height=\"{height:.0}\" role=\"img\" aria-label=\"Architecture Dependency Graph\">"
    );

    // Theme tokens exclusively via CSS custom properties (zero hardcoded colors).
    out.push_str(
        "  <defs>\n\
           <style>\n\
             .dc-arch-bg { fill: var(--dc-bg); }\n\
             .dc-arch-node { fill: var(--dc-surface); stroke: var(--dc-border); stroke-width: 1.5; rx: 6; }\n\
             .dc-arch-node-ext { fill: var(--dc-surface); stroke: var(--syn-type); stroke-width: 1.5; stroke-dasharray: 4 2; rx: 6; }\n\
             .dc-arch-node-cycle { fill: var(--dc-surface); stroke: var(--dc-warning); stroke-width: 2.2; stroke-dasharray: 6 2; rx: 6; }\n\
             .dc-arch-label { fill: var(--dc-text); font-family: var(--dc-font-ui, sans-serif); font-size: 12px; font-weight: 600; }\n\
             .dc-arch-sub { fill: var(--dc-text-muted); font-family: var(--dc-font-mono, monospace); font-size: 10px; }\n\
             .dc-arch-edge { fill: none; stroke: var(--dc-border); stroke-width: 1.4; }\n\
             .dc-arch-edge-cycle { fill: none; stroke: var(--dc-warning); stroke-width: 2.2; stroke-dasharray: 6 3; }\n\
             .dc-arch-edge-violation { fill: none; stroke: var(--dc-danger); stroke-width: 2.4; stroke-dasharray: 2 3; }\n\
             .dc-arch-badge-cycle { fill: var(--dc-warning); font-family: var(--dc-font-mono, monospace); font-size: 9px; font-weight: 700; }\n\
             .dc-arch-badge-violation { fill: var(--dc-danger); font-family: var(--dc-font-mono, monospace); font-size: 9px; font-weight: 700; }\n\
           </style>\n\
           <marker id=\"arrow-default\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\">\n\
             <path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--dc-border)\"/>\n\
           </marker>\n\
           <marker id=\"arrow-cycle\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\">\n\
             <path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--dc-warning)\"/>\n\
           </marker>\n\
           <marker id=\"arrow-violation\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\">\n\
             <path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--dc-danger)\"/>\n\
           </marker>\n\
         </defs>\n",
    );

    let _ = writeln!(
        out,
        "  <rect class=\"dc-arch-bg\" x=\"{min_x:.1}\" y=\"{min_y:.1}\" width=\"{width:.1}\" height=\"{height:.1}\"/>"
    );

    // Edges layer
    out.push_str("  <g class=\"dc-arch-edges\">\n");
    for edge in &report.edges {
        let (Some(src), Some(dst)) = (
            node_by_id.get(edge.source.as_str()),
            node_by_id.get(edge.target.as_str()),
        ) else {
            continue;
        };
        let x1 = src.x + NODE_WIDTH;
        let y1 = src.y + NODE_HEIGHT * 0.5;
        let x2 = dst.x;
        let y2 = dst.y + NODE_HEIGHT * 0.5;
        let cx = (x1 + x2) * 0.5;
        let (cls, marker) = if edge.is_violation {
            ("dc-arch-edge-violation", "url(#arrow-violation)")
        } else if edge.is_cycle {
            ("dc-arch-edge-cycle", "url(#arrow-cycle)")
        } else {
            ("dc-arch-edge", "url(#arrow-default)")
        };

        let _ = writeln!(
            out,
            "    <path class=\"{cls}\" d=\"M {x1:.1} {y1:.1} C {cx:.1} {y1:.1}, {cx:.1} {y2:.1}, {x2:.1} {y2:.1}\" marker-end=\"{marker}\"/>"
        );
        if edge.is_violation || edge.is_cycle {
            let mid_x = (x1 + x2) * 0.5;
            let mid_y = (y1 + y2) * 0.5 - 6.0;
            let (badge_cls, badge_txt) = if edge.is_violation {
                ("dc-arch-badge-violation", "[VIOLATION]")
            } else {
                ("dc-arch-badge-cycle", "[CYCLE]")
            };
            let _ = writeln!(
                out,
                "    <text class=\"{badge_cls}\" x=\"{mid_x:.1}\" y=\"{mid_y:.1}\" text-anchor=\"middle\">{badge_txt}</text>"
            );
        }
    }
    out.push_str("  </g>\n");

    // Nodes layer
    out.push_str("  <g class=\"dc-arch-nodes\">\n");
    for node in &report.nodes {
        let cls = if node.in_cycle {
            "dc-arch-node-cycle"
        } else if node.is_external {
            "dc-arch-node-ext"
        } else {
            "dc-arch-node"
        };
        let escaped_label = escape_xml(&truncate_label(&node.label, 24));
        let escaped_group = escape_xml(&truncate_label(&node.group, 26));
        let label_x = node.x + 12.0;
        let label_y = node.y + 21.0;
        let sub_y = node.y + 37.0;

        let _ = writeln!(out, "    <g data-node-id=\"{}\">", escape_xml(&node.id));
        let _ = writeln!(
            out,
            "      <rect class=\"{cls}\" x=\"{:.1}\" y=\"{:.1}\" width=\"{NODE_WIDTH:.1}\" height=\"{NODE_HEIGHT:.1}\"/>",
            node.x, node.y
        );
        let _ = writeln!(
            out,
            "      <text class=\"dc-arch-label\" x=\"{label_x:.1}\" y=\"{label_y:.1}\">{escaped_label}</text>"
        );
        let _ = writeln!(
            out,
            "      <text class=\"dc-arch-sub\" x=\"{label_x:.1}\" y=\"{sub_y:.1}\">{escaped_group}</text>"
        );
        out.push_str("    </g>\n");
    }
    out.push_str("  </g>\n");
    out.push_str("</svg>\n");
    out
}

fn compute_viewbox(nodes: &[ArchNode]) -> (f64, f64, f64, f64) {
    if nodes.is_empty() {
        return (0.0, 0.0, 400.0, 200.0);
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for n in nodes {
        min_x = min_x.min(n.x);
        min_y = min_y.min(n.y);
        max_x = max_x.max(n.x + NODE_WIDTH);
        max_y = max_y.max(n.y + NODE_HEIGHT);
    }

    let vx = (min_x - SVG_PADDING).floor();
    let vy = (min_y - SVG_PADDING).floor();
    let vw = ((max_x - min_x) + SVG_PADDING * 2.0).max(240.0).ceil();
    let vh = ((max_y - min_y) + SVG_PADDING * 2.0).max(160.0).ceil();
    (vx, vy, vw, vh)
}

fn escape_mermaid_label(raw: &str) -> String {
    raw.replace('"', "'").replace('\n', " ").replace('\r', "")
}

fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn truncate_label(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        raw.to_string()
    } else {
        let mut s: String = raw.chars().take(max_chars.saturating_sub(3)).collect();
        s.push_str("...");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algorithms::finalize_graph_report;
    use crate::models::{ArchEdge, ArchNodeKind, LayoutMode};

    #[test]
    fn exports_valid_mermaid_flowchart_and_class_diagram() {
        let nodes = vec![
            ArchNode {
                id: "packages/super-editor".to_string(),
                label: "@dev-commander/super-editor (v1)".to_string(),
                kind: ArchNodeKind::WorkspacePackage,
                group: "packages".to_string(),
                path: None,
                line: None,
                language: Some("typescript".to_string()),
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 60.0,
                y: 60.0,
                layer: 0,
                metadata: BTreeMap::new(),
            },
            ArchNode {
                id: "apps/ide".to_string(),
                label: "apps/ide".to_string(),
                kind: ArchNodeKind::App,
                group: "apps".to_string(),
                path: None,
                line: None,
                language: Some("typescript".to_string()),
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 320.0,
                y: 60.0,
                layer: 1,
                metadata: BTreeMap::new(),
            },
        ];
        let edges = vec![ArchEdge {
            id: "e1".to_string(),
            source: "apps/ide".to_string(),
            target: "packages/super-editor".to_string(),
            kind: ArchEdgeKind::RuntimeDep,
            label: None,
            source_file: None,
            line: None,
            is_cycle: false,
            is_violation: false,
        }];

        let report = finalize_graph_report(
            ArchGraphLevel::Workspace,
            LayoutMode::Layered,
            nodes.clone(),
            edges.clone(),
            &[],
        );
        let mermaid = export_graph_to_mermaid(&report);
        assert!(mermaid.starts_with("flowchart LR\n"));
        assert!(mermaid.contains("\"@dev-commander/super-editor (v1)\""));
        assert!(mermaid.contains("subgraph "));
        assert!(mermaid.contains("-->"));

        let class_report = finalize_graph_report(
            ArchGraphLevel::TypeComponent,
            LayoutMode::Layered,
            nodes,
            vec![ArchEdge {
                id: "e2".to_string(),
                source: "apps/ide".to_string(),
                target: "packages/super-editor".to_string(),
                kind: ArchEdgeKind::InjectDi,
                label: None,
                source_file: None,
                line: None,
                is_cycle: false,
                is_violation: false,
            }],
            &[],
        );
        let class_mermaid = export_graph_to_mermaid(&class_report);
        assert!(class_mermaid.starts_with("classDiagram\n"));
        assert!(class_mermaid.contains("..>"));
    }

    #[test]
    fn exports_theme_tokenized_svg_without_hardcoded_colors() {
        let mut nodes = vec![
            ArchNode {
                id: "a".to_string(),
                label: "Alpha & <Core>".to_string(),
                kind: ArchNodeKind::File,
                group: "core".to_string(),
                path: None,
                line: None,
                language: None,
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 0.0,
                y: 0.0,
                layer: 0,
                metadata: BTreeMap::new(),
            },
            ArchNode {
                id: "b".to_string(),
                label: "Beta".to_string(),
                kind: ArchNodeKind::File,
                group: "ui".to_string(),
                path: None,
                line: None,
                language: None,
                is_external: false,
                is_test: false,
                in_cycle: false,
                x: 0.0,
                y: 0.0,
                layer: 0,
                metadata: BTreeMap::new(),
            },
        ];
        let edges = vec![
            ArchEdge {
                id: "a->b".to_string(),
                source: "a".to_string(),
                target: "b".to_string(),
                kind: ArchEdgeKind::Import,
                label: None,
                source_file: None,
                line: Some(1),
                is_cycle: false,
                is_violation: false,
            },
            ArchEdge {
                id: "b->a".to_string(),
                source: "b".to_string(),
                target: "a".to_string(),
                kind: ArchEdgeKind::Import,
                label: None,
                source_file: None,
                line: Some(2),
                is_cycle: false,
                is_violation: false,
            },
        ];

        // Clear positions first to verify finalize_graph_report lays them out cleanly.
        for n in &mut nodes {
            n.x = 0.0;
            n.y = 0.0;
        }
        let report = finalize_graph_report(
            ArchGraphLevel::FileImports,
            LayoutMode::Layered,
            nodes,
            edges,
            &[],
        );
        let svg = export_graph_to_svg(&report);
        assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("Alpha &amp; &lt;Core&gt;"));
        assert!(svg.contains("var(--dc-surface)"));
        assert!(svg.contains("var(--dc-warning)"));
        assert!(svg.contains("[CYCLE]"));
        assert!(
            !svg.contains('#') || !svg.contains("#0") && !svg.contains("#1") && !svg.contains("#f")
        );
    }

    #[test]
    fn exports_empty_graph_and_violation_markers_safely() {
        let empty = finalize_graph_report(
            ArchGraphLevel::Workspace,
            LayoutMode::Layered,
            Vec::new(),
            Vec::new(),
            &[],
        );
        let empty_svg = export_graph_to_svg(&empty);
        assert!(empty_svg.contains("viewBox=\"0.0 0.0 400.0 200.0\""));
        assert_eq!(export_graph_to_mermaid(&empty), "flowchart LR\n");

        let report = ArchGraphReport {
            level: ArchGraphLevel::Workspace,
            layout: LayoutMode::Layered,
            nodes: vec![
                ArchNode {
                    id: "pkg-a".to_string(),
                    label: "pkg-a".to_string(),
                    kind: ArchNodeKind::WorkspacePackage,
                    group: "packages".to_string(),
                    path: None,
                    line: None,
                    language: None,
                    is_external: false,
                    is_test: false,
                    in_cycle: false,
                    x: 60.0,
                    y: 60.0,
                    layer: 0,
                    metadata: BTreeMap::new(),
                },
                ArchNode {
                    id: "pkg-b".to_string(),
                    label: "pkg-b".to_string(),
                    kind: ArchNodeKind::WorkspacePackage,
                    group: "packages".to_string(),
                    path: None,
                    line: None,
                    language: None,
                    is_external: false,
                    is_test: false,
                    in_cycle: false,
                    x: 320.0,
                    y: 60.0,
                    layer: 1,
                    metadata: BTreeMap::new(),
                },
            ],
            edges: vec![ArchEdge {
                id: "v1".to_string(),
                source: "pkg-a".to_string(),
                target: "pkg-b".to_string(),
                kind: ArchEdgeKind::RuntimeDep,
                label: None,
                source_file: None,
                line: Some(1),
                is_cycle: false,
                is_violation: true,
            }],
            cycles: Vec::new(),
            coupling: Vec::new(),
            violations: Vec::new(),
        };
        let mmd = export_graph_to_mermaid(&report);
        assert!(mmd.contains("-.->|\"violation\"|"));
        let svg = export_graph_to_svg(&report);
        assert!(svg.contains("[VIOLATION]"));
        assert!(svg.contains("var(--dc-danger)"));
    }
}
