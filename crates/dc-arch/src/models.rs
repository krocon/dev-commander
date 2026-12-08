use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Abstraction level represented by an extracted architecture graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ArchGraphLevel {
    Workspace,
    FileImports,
    TypeComponent,
    ExternalDeps,
}

/// Semantic category of a node in an architecture graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ArchNodeKind {
    WorkspacePackage,
    RustCrate,
    App,
    File,
    Directory,
    Class,
    Interface,
    Struct,
    Trait,
    Component,
    Service,
    ExternalPackage,
    Module,
}

/// Semantic relationship represented by a directed edge between two nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ArchEdgeKind {
    RuntimeDep,
    DevDep,
    PeerDep,
    Import,
    ReExport,
    RustUse,
    RustMod,
    Extends,
    Implements,
    InjectDi,
    Composition,
    ExternalTransitive,
}

/// Layout algorithm used to compute deterministic `(x, y)` coordinates for graph nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LayoutMode {
    Layered,
    Clustered,
    Radial,
}

/// Vertex in a multi-level architecture dependency graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchNode {
    pub id: String,
    pub label: String,
    pub kind: ArchNodeKind,
    pub group: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub language: Option<String>,
    pub is_external: bool,
    pub is_test: bool,
    pub in_cycle: bool,
    pub x: f64,
    pub y: f64,
    pub layer: usize,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}

/// Directed dependency edge between `source` and `target` nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub kind: ArchEdgeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    pub is_cycle: bool,
    pub is_violation: bool,
}

/// Strongly connected cyclic component discovered via Tarjan's SCC algorithm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CycleGroup {
    pub id: String,
    pub nodes: Vec<String>,
    pub path: Vec<String>,
    pub length: usize,
}

/// Robert C. Martin afferent/efferent coupling metrics and hub classification for a node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CouplingMetric {
    pub node_id: String,
    pub label: String,
    pub fan_in: usize,
    pub fan_out: usize,
    pub instability: f64,
    pub depth: usize,
    pub is_hub: bool,
}

/// Upstream impact report answering "What breaks if I change X?".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ImpactAnalysisReport {
    pub target_node_id: String,
    pub direct_dependents: Vec<String>,
    pub transitive_dependents: Vec<String>,
    pub affected_packages: Vec<String>,
    pub affected_tests: Vec<String>,
    pub impact_score: f64,
}

/// Declarative architecture boundary rule loaded from `.dev-commander/arch-rules.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchBoundaryRule {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    pub from_pattern: String,
    pub to_pattern: String,
    #[serde(default)]
    pub allow: bool,
    #[serde(default = "default_rule_severity")]
    pub severity: String,
}

fn default_rule_severity() -> String {
    "error".to_string()
}

/// Edge that violates a declarative architecture boundary rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchBoundaryViolation {
    pub rule_id: String,
    pub rule_name: String,
    pub severity: String,
    pub source: String,
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
    pub message: String,
}

/// Complete architecture graph report with layout coordinates, cycles, coupling, and violations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ArchGraphReport {
    pub level: ArchGraphLevel,
    pub layout: LayoutMode,
    pub nodes: Vec<ArchNode>,
    pub edges: Vec<ArchEdge>,
    pub cycles: Vec<CycleGroup>,
    pub coupling: Vec<CouplingMetric>,
    pub violations: Vec<ArchBoundaryViolation>,
}
