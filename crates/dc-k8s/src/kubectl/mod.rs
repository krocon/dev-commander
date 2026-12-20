//! Live Kubernetes (`kubectl`) & Helm (`helm`) CLI client, streaming pod log tailer,
//! managed `kubectl port-forward` process manager, and JSON response parsers (`crates/dc-k8s`).
//!
//! Security invariants:
//! - Kubernetes Secret values are ALWAYS masked with `SECRET_MASK` when listing secrets.
//! - Mutating operations against production contexts require explicit `confirmed_prod = true`.
//! - All CLI identifiers (context, namespace, resource name, container) are validated against
//!   leading `-`, whitespace, and control characters before invoking `kubectl` / `helm`.

mod client;
mod parsers;
mod runtime;

#[cfg(test)]
mod tests;

pub use client::KubectlClient;
pub use parsers::{
    assert_secrets_masked, parse_helm_list_json, parse_kubectl_pods_json,
    parse_kubectl_secrets_masked_json, parse_kubectl_services_json, parse_kubectl_workloads_json,
};
pub use runtime::{ActiveK8sPortForward, K8sRuntimeManager};

use dc_core::{DcError, DcErrorCode, DcResult};

#[cfg(windows)]
pub(super) fn kubectl_bin() -> &'static str {
    "kubectl.exe"
}

#[cfg(not(windows))]
pub(super) fn kubectl_bin() -> &'static str {
    "kubectl"
}

#[cfg(windows)]
pub(super) fn helm_bin() -> &'static str {
    "helm.exe"
}

#[cfg(not(windows))]
pub(super) fn helm_bin() -> &'static str {
    "helm"
}

/// Builds a validated `kubectl exec -it` argv vector for opening an interactive pod shell in xterm.
pub fn build_pod_exec_argv(
    context: Option<&str>,
    namespace: &str,
    pod: &str,
    container: Option<&str>,
    shell: &str,
) -> DcResult<Vec<String>> {
    validate_k8s_ident(namespace, "namespace")?;
    validate_k8s_ident(pod, "pod")?;
    let clean_shell = shell.trim();
    if clean_shell.is_empty()
        || clean_shell.starts_with('-')
        || clean_shell
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid pod exec shell path: '{shell}'"),
        ));
    }

    let mut argv = vec![kubectl_bin().to_string()];
    argv.extend(context_args(context)?);
    argv.extend([
        "-n".to_string(),
        namespace.to_string(),
        "exec".to_string(),
        "-it".to_string(),
        pod.to_string(),
    ]);
    if let Some(c) = container.map(str::trim).filter(|c| !c.is_empty()) {
        validate_k8s_ident(c, "container")?;
        argv.push("-c".to_string());
        argv.push(c.to_string());
    }
    argv.push("--".to_string());
    argv.push(clean_shell.to_string());
    Ok(argv)
}

pub(super) fn context_args(context: Option<&str>) -> DcResult<Vec<String>> {
    let mut args = Vec::new();
    if let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) {
        validate_k8s_ident(ctx, "context")?;
        args.push("--context".to_string());
        args.push(ctx.to_string());
    }
    Ok(args)
}

pub(super) fn validate_k8s_ident(value: &str, label: &str) -> DcResult<()> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Kubernetes {label}: '{value}'"),
        ));
    }
    Ok(())
}

pub(super) fn validate_k8s_resource_target(value: &str) -> DcResult<()> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid Kubernetes resource target: '{value}'"),
        ));
    }
    Ok(())
}
