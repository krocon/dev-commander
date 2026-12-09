//! Multi-level architecture & dependency graph extraction, Tarjan SCC cycles, boundary validation & SVG/Mermaid export.

pub mod algorithms;
pub mod export;
pub mod extractor;
pub mod models;
pub(crate) mod polyglot;

pub use algorithms::{
    ARCH_RULES_REL_PATH, compute_clustered_positions, compute_coupling_metrics,
    compute_impact_analysis, compute_layered_positions, compute_radial_positions, detect_cycles,
    finalize_graph_report, load_arch_rules, matches_glob, validate_boundaries,
};
pub use export::{export_graph_to_mermaid, export_graph_to_svg};
pub use extractor::{
    extract_external_lockfile_graph, extract_file_import_graph, extract_type_component_graph,
    extract_workspace_graph,
};
pub use models::{
    ArchBoundaryRule, ArchBoundaryViolation, ArchEdge, ArchEdgeKind, ArchGraphLevel,
    ArchGraphReport, ArchNode, ArchNodeKind, CouplingMetric, CycleGroup, ImpactAnalysisReport,
    LayoutMode,
};
