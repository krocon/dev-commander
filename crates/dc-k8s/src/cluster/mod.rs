//! Deterministic mock Kubernetes cluster, secret masking, YAML dry-run diff,
//! and production-context mutation safeguards.

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use mock::MockK8sCluster;

use crate::models::{
    K8sYamlDiffLine, K8sYamlDiffLineKind, K8sYamlDryRunDiff, KubeContextInfo, SECRET_MASK,
};
use std::collections::BTreeMap;

/// Replaces every secret value with `SECRET_MASK`, ensuring raw Base64 or plaintext
/// secret data is never returned or logged by default.
pub fn mask_secret_values(raw: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    raw.keys()
        .map(|key| (key.clone(), SECRET_MASK.to_string()))
        .collect()
}

/// Returns `true` when an operation targeting `context` must pause for an explicit
/// production confirmation before mutating cluster state.
pub fn requires_prod_confirmation(context: &KubeContextInfo, confirmed: bool) -> bool {
    context.is_production && !confirmed
}

/// Computes a line-level dry-run diff between original live YAML and user-modified YAML
/// using the linear-memory `similar` diff engine (no O(N*M) DP matrix / safe on 20k+ line Helm manifests).
pub fn dry_run_yaml_diff(original_yaml: &str, modified_yaml: &str) -> K8sYamlDryRunDiff {
    let diff = similar::TextDiff::from_lines(original_yaml, modified_yaml);

    let mut lines = Vec::new();
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut unchanged_lines = 0usize;
    let mut unified = String::from("--- live-manifest.yaml\n+++ edited-manifest.yaml\n");

    for change in diff.iter_all_changes() {
        let content = change
            .value()
            .trim_end_matches('\n')
            .trim_end_matches('\r')
            .to_string();
        match change.tag() {
            similar::ChangeTag::Equal => {
                unchanged_lines += 1;
                unified.push(' ');
                unified.push_str(&content);
                unified.push('\n');
                lines.push(K8sYamlDiffLine {
                    kind: K8sYamlDiffLineKind::Context,
                    old_line: change.old_index().map(|i| i + 1),
                    new_line: change.new_index().map(|i| i + 1),
                    content,
                });
            }
            similar::ChangeTag::Insert => {
                added_lines += 1;
                unified.push('+');
                unified.push_str(&content);
                unified.push('\n');
                lines.push(K8sYamlDiffLine {
                    kind: K8sYamlDiffLineKind::Added,
                    old_line: None,
                    new_line: change.new_index().map(|i| i + 1),
                    content,
                });
            }
            similar::ChangeTag::Delete => {
                removed_lines += 1;
                unified.push('-');
                unified.push_str(&content);
                unified.push('\n');
                lines.push(K8sYamlDiffLine {
                    kind: K8sYamlDiffLineKind::Removed,
                    old_line: change.old_index().map(|i| i + 1),
                    new_line: None,
                    content,
                });
            }
        }
    }

    let mut warnings = Vec::new();
    if modified_yaml.trim().is_empty() {
        warnings.push("Modified YAML manifest is empty.".to_string());
    }
    if modified_yaml.contains("kind: Secret") && !modified_yaml.contains(SECRET_MASK) {
        warnings.push(
            "Manifest targets a Kubernetes Secret; verify sensitive values are not exposed."
                .to_string(),
        );
    }

    K8sYamlDryRunDiff {
        has_changes: added_lines > 0 || removed_lines > 0,
        added_lines,
        removed_lines,
        unchanged_lines,
        lines,
        unified_diff: unified,
        warnings,
    }
}
