//! Serializable Kubernetes domain models for Dev Commander's Kubernetes Explorer.
//!
//! Security invariant: `K8sSecretEntry` stores only masked placeholders by default
//! so raw Base64 credentials are never logged or accidentally serialized.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Masked placeholder string substituted for Kubernetes Secret values by default.
pub const SECRET_MASK: &str = "********";

/// Parsed kubeconfig context entry with automatic production-cluster classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KubeContextInfo {
    pub name: String,
    pub cluster: String,
    pub namespace: String,
    pub user: String,
    pub is_production: bool,
}

/// Non-sensitive cluster endpoint summary from kubeconfig (certificates omitted).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KubeClusterEntry {
    pub name: String,
    pub server: String,
}

/// Sanitized summary of a kubeconfig file (zero tokens, keys, or certificates).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KubeConfigSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub current_context: Option<String>,
    #[serde(default)]
    pub contexts: Vec<KubeContextInfo>,
    #[serde(default)]
    pub clusters: Vec<KubeClusterEntry>,
    #[serde(default)]
    pub users: Vec<String>,
}

/// Supported Kubernetes & Helm resource kinds in the Kubernetes Explorer.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum K8sResourceKind {
    Pod,
    Deployment,
    StatefulSet,
    DaemonSet,
    ReplicaSet,
    Job,
    CronJob,
    Service,
    Ingress,
    Endpoint,
    ConfigMap,
    Secret,
    PersistentVolumeClaim,
    HelmRelease,
}

impl K8sResourceKind {
    /// Returns the canonical Kubernetes API kind label.
    pub fn api_kind(self) -> &'static str {
        match self {
            Self::Pod => "Pod",
            Self::Deployment => "Deployment",
            Self::StatefulSet => "StatefulSet",
            Self::DaemonSet => "DaemonSet",
            Self::ReplicaSet => "ReplicaSet",
            Self::Job => "Job",
            Self::CronJob => "CronJob",
            Self::Service => "Service",
            Self::Ingress => "Ingress",
            Self::Endpoint => "Endpoints",
            Self::ConfigMap => "ConfigMap",
            Self::Secret => "Secret",
            Self::PersistentVolumeClaim => "PersistentVolumeClaim",
            Self::HelmRelease => "HelmRelease",
        }
    }
}

/// Pod summary displayed in the Kubernetes Explorer table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct K8sPodInfo {
    pub name: String,
    pub namespace: String,
    pub status: String,
    pub ready: String,
    pub restarts: u32,
    pub cpu: String,
    pub memory: String,
    pub age: String,
    pub node: String,
    #[serde(default)]
    pub containers: Vec<String>,
    #[serde(default)]
    pub ports: Vec<u16>,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}

/// Workload summary (Deployment, StatefulSet, DaemonSet, ReplicaSet, Job, CronJob).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct K8sWorkloadInfo {
    pub kind: K8sResourceKind,
    pub name: String,
    pub namespace: String,
    pub desired_replicas: u32,
    pub ready_replicas: u32,
    pub available_replicas: u32,
    pub image: String,
    pub age: String,
    pub rollout_revision: u32,
    #[serde(default)]
    pub ports: Vec<u16>,
}

/// Kubernetes Service summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct K8sServiceInfo {
    pub name: String,
    pub namespace: String,
    pub service_type: String,
    pub cluster_ip: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub external_ip: Option<String>,
    #[serde(default)]
    pub ports: Vec<String>,
    #[serde(default)]
    pub selector: BTreeMap<String, String>,
}

/// Kubernetes Secret summary whose values are MASKED by default.
///
/// Raw Base64 values are never stored in this DTO or emitted via `Debug`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct K8sSecretEntry {
    pub name: String,
    pub namespace: String,
    pub secret_type: String,
    pub data: BTreeMap<String, String>,
    pub masked: bool,
    pub key_count: usize,
    pub age: String,
}

/// Installed Helm release entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HelmReleaseInfo {
    pub name: String,
    pub namespace: String,
    pub chart: String,
    pub app_version: String,
    pub revision: u32,
    pub status: String,
    pub updated: String,
    pub values_preview: String,
}

/// Line classification inside a YAML dry-run diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum K8sYamlDiffLineKind {
    Context,
    Added,
    Removed,
}

/// Individual line entry inside a YAML dry-run diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct K8sYamlDiffLine {
    pub kind: K8sYamlDiffLineKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_line: Option<usize>,
    pub content: String,
}

/// Result of comparing original live YAML against edited YAML prior to applying.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct K8sYamlDryRunDiff {
    pub has_changes: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub unchanged_lines: usize,
    #[serde(default)]
    pub lines: Vec<K8sYamlDiffLine>,
    pub unified_diff: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Result of a mutating Kubernetes action (scale, rollout restart, delete, or YAML apply).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct K8sActionResult {
    pub applied: bool,
    pub requires_prod_confirmation: bool,
    pub message: String,
    pub resource_kind: K8sResourceKind,
    pub resource_name: String,
    pub namespace: String,
}
