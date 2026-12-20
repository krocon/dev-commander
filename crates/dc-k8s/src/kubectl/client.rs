use super::parsers::{
    parse_helm_list_json, parse_kubectl_pods_json, parse_kubectl_secrets_masked_json,
    parse_kubectl_services_json, parse_kubectl_workloads_json,
};
use super::{context_args, helm_bin, kubectl_bin, validate_k8s_ident};
use crate::cluster::dry_run_yaml_diff;
use crate::models::{
    HelmReleaseInfo, K8sActionResult, K8sPodInfo, K8sResourceKind, K8sSecretEntry, K8sServiceInfo,
    K8sWorkloadInfo, K8sYamlDryRunDiff,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const DEFAULT_CLI_TIMEOUT: Duration = Duration::from_secs(15);

/// Real `kubectl` + `helm` cluster client with timeouts and strict input validation.
#[derive(Debug, Clone)]
pub struct KubectlClient {
    timeout: Duration,
}

impl Default for KubectlClient {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_CLI_TIMEOUT,
        }
    }
}

impl KubectlClient {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Lists namespaces in the selected cluster context via `kubectl get namespaces -o json`.
    pub async fn list_namespaces(&self, context: Option<&str>) -> DcResult<Vec<String>> {
        let mut args = context_args(context)?;
        args.extend([
            "get".into(),
            "namespaces".into(),
            "-o".into(),
            "json".into(),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        let val: Value = serde_json::from_str(&stdout).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to parse kubectl namespaces JSON: {err}"),
            )
        })?;
        let mut out = Vec::new();
        if let Some(items) = val.get("items").and_then(Value::as_array) {
            for item in items {
                if let Some(name) = item
                    .get("metadata")
                    .and_then(|m| m.get("name"))
                    .and_then(Value::as_str)
                {
                    out.push(name.to_string());
                }
            }
        }
        Ok(out)
    }

    /// Lists live Pods via `kubectl get pods -n <ns> -o json`.
    pub async fn list_pods(
        &self,
        context: Option<&str>,
        namespace: &str,
    ) -> DcResult<Vec<K8sPodInfo>> {
        validate_k8s_ident(namespace, "namespace")?;
        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "get".into(),
            "pods".into(),
            "-o".into(),
            "json".into(),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        parse_kubectl_pods_json(&stdout)
    }

    /// Lists live Deployments, StatefulSets, and DaemonSets via `kubectl get ... -o json`.
    pub async fn list_workloads(
        &self,
        context: Option<&str>,
        namespace: &str,
    ) -> DcResult<Vec<K8sWorkloadInfo>> {
        validate_k8s_ident(namespace, "namespace")?;
        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "get".into(),
            "deployments,statefulsets,daemonsets".into(),
            "-o".into(),
            "json".into(),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        parse_kubectl_workloads_json(&stdout)
    }

    /// Lists live Services via `kubectl get services -n <ns> -o json`.
    pub async fn list_services(
        &self,
        context: Option<&str>,
        namespace: &str,
    ) -> DcResult<Vec<K8sServiceInfo>> {
        validate_k8s_ident(namespace, "namespace")?;
        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "get".into(),
            "services".into(),
            "-o".into(),
            "json".into(),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        parse_kubectl_services_json(&stdout)
    }

    /// Lists live Secrets via `kubectl get secrets -n <ns> -o json` with ALL values masked.
    pub async fn list_secrets_masked(
        &self,
        context: Option<&str>,
        namespace: &str,
    ) -> DcResult<Vec<K8sSecretEntry>> {
        validate_k8s_ident(namespace, "namespace")?;
        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "get".into(),
            "secrets".into(),
            "-o".into(),
            "json".into(),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        parse_kubectl_secrets_masked_json(&stdout)
    }

    /// Lists live Helm releases via `helm list -n <ns> -o json`.
    pub async fn list_helm_releases(
        &self,
        context: Option<&str>,
        namespace: &str,
    ) -> DcResult<Vec<HelmReleaseInfo>> {
        validate_k8s_ident(namespace, "namespace")?;
        let mut args = vec!["list".to_string(), "-n".to_string(), namespace.to_string()];
        if let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) {
            validate_k8s_ident(ctx, "context")?;
            args.push("--kube-context".to_string());
            args.push(ctx.to_string());
        }
        args.extend(["-o".into(), "json".into()]);
        let stdout = self.run_cli(helm_bin(), &args, None).await?;
        parse_helm_list_json(&stdout)
    }

    /// Fetches the live YAML manifest of a resource via `kubectl get <kind> <name> -o yaml`.
    pub async fn get_resource_yaml(
        &self,
        context: Option<&str>,
        namespace: &str,
        kind: K8sResourceKind,
        name: &str,
    ) -> DcResult<String> {
        validate_k8s_ident(namespace, "namespace")?;
        validate_k8s_ident(name, "resource name")?;
        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "get".into(),
            kind.api_kind().to_ascii_lowercase(),
            name.into(),
            "-o".into(),
            "yaml".into(),
        ]);
        self.run_cli(kubectl_bin(), &args, None).await
    }

    /// Scales a Deployment or StatefulSet via `kubectl scale`, enforcing production confirmation.
    #[allow(clippy::too_many_arguments)]
    pub async fn scale_workload(
        &self,
        context: Option<&str>,
        namespace: &str,
        kind: K8sResourceKind,
        name: &str,
        replicas: u32,
        is_production: bool,
        confirmed_prod: bool,
    ) -> DcResult<K8sActionResult> {
        validate_k8s_ident(namespace, "namespace")?;
        validate_k8s_ident(name, "workload name")?;
        if is_production && !confirmed_prod {
            return Ok(K8sActionResult {
                applied: false,
                requires_prod_confirmation: true,
                message: format!(
                    "Production confirmation required before scaling {} {}/{} to {} replicas.",
                    kind.api_kind(),
                    namespace,
                    name,
                    replicas
                ),
                resource_kind: kind,
                resource_name: name.to_string(),
                namespace: namespace.to_string(),
            });
        }

        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "scale".into(),
            format!("{}/{name}", kind.api_kind().to_ascii_lowercase()),
            format!("--replicas={replicas}"),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        Ok(K8sActionResult {
            applied: true,
            requires_prod_confirmation: false,
            message: if stdout.trim().is_empty() {
                format!(
                    "Scaled {} {}/{} to {replicas} replica(s).",
                    kind.api_kind(),
                    namespace,
                    name
                )
            } else {
                stdout.trim().to_string()
            },
            resource_kind: kind,
            resource_name: name.to_string(),
            namespace: namespace.to_string(),
        })
    }

    /// Triggers a rolling restart via `kubectl rollout restart`, enforcing production confirmation.
    pub async fn restart_workload(
        &self,
        context: Option<&str>,
        namespace: &str,
        kind: K8sResourceKind,
        name: &str,
        is_production: bool,
        confirmed_prod: bool,
    ) -> DcResult<K8sActionResult> {
        validate_k8s_ident(namespace, "namespace")?;
        validate_k8s_ident(name, "workload name")?;
        if is_production && !confirmed_prod {
            return Ok(K8sActionResult {
                applied: false,
                requires_prod_confirmation: true,
                message: format!(
                    "Production confirmation required before restarting {} {}/{}.",
                    kind.api_kind(),
                    namespace,
                    name
                ),
                resource_kind: kind,
                resource_name: name.to_string(),
                namespace: namespace.to_string(),
            });
        }

        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "rollout".into(),
            "restart".into(),
            format!("{}/{name}", kind.api_kind().to_ascii_lowercase()),
        ]);
        let stdout = self.run_cli(kubectl_bin(), &args, None).await?;
        Ok(K8sActionResult {
            applied: true,
            requires_prod_confirmation: false,
            message: if stdout.trim().is_empty() {
                format!(
                    "Triggered rollout restart for {} {}/{}.",
                    kind.api_kind(),
                    namespace,
                    name
                )
            } else {
                stdout.trim().to_string()
            },
            resource_kind: kind,
            resource_name: name.to_string(),
            namespace: namespace.to_string(),
        })
    }

    /// Runs `kubectl apply -f -` (with `--dry-run=server` when `dry_run == true`),
    /// enforcing production confirmation for live mutations.
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_yaml(
        &self,
        context: Option<&str>,
        namespace: &str,
        yaml: &str,
        dry_run: bool,
        is_production: bool,
        confirmed_prod: bool,
    ) -> DcResult<K8sActionResult> {
        validate_k8s_ident(namespace, "namespace")?;
        if yaml.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "YAML manifest must not be empty",
            ));
        }
        if !dry_run && is_production && !confirmed_prod {
            return Ok(K8sActionResult {
                applied: false,
                requires_prod_confirmation: true,
                message: format!(
                    "Production confirmation required before applying YAML to namespace '{namespace}'."
                ),
                resource_kind: K8sResourceKind::Deployment,
                resource_name: "manifest".to_string(),
                namespace: namespace.to_string(),
            });
        }

        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "apply".into(),
            "-f".into(),
            "-".into(),
        ]);
        if dry_run {
            args.push("--dry-run=server".to_string());
        }
        let stdout = self
            .run_cli(kubectl_bin(), &args, Some(yaml.as_bytes()))
            .await?;
        Ok(K8sActionResult {
            applied: !dry_run,
            requires_prod_confirmation: false,
            message: stdout.trim().to_string(),
            resource_kind: K8sResourceKind::Deployment,
            resource_name: "manifest".to_string(),
            namespace: namespace.to_string(),
        })
    }

    /// Runs `kubectl diff -f -` against the live cluster and parses its diff summary.
    pub async fn diff_yaml_live(
        &self,
        context: Option<&str>,
        namespace: &str,
        original_yaml: &str,
        modified_yaml: &str,
    ) -> DcResult<K8sYamlDryRunDiff> {
        validate_k8s_ident(namespace, "namespace")?;
        if !original_yaml.trim().is_empty() {
            return Ok(dry_run_yaml_diff(original_yaml, modified_yaml));
        }
        let mut args = context_args(context)?;
        args.extend([
            "-n".into(),
            namespace.into(),
            "diff".into(),
            "-f".into(),
            "-".into(),
        ]);
        // Note: `kubectl diff` exits with status 1 when differences exist, 0 when equal.
        let mut child = Command::new(kubectl_bin())
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("kubectl unavailable for diff: {err}"),
                )
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(modified_yaml.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
        let out = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| DcError::new(DcErrorCode::Cancelled, "kubectl diff timed out"))?
            .map_err(|err| {
                DcError::new(DcErrorCode::IoError, format!("kubectl diff failed: {err}"))
            })?;

        let code = out.status.code().unwrap_or(2);
        if code > 1 {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("kubectl diff failed: {stderr}"),
            ));
        }
        let unified = String::from_utf8_lossy(&out.stdout).into_owned();
        let added = unified
            .lines()
            .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
            .count();
        let removed = unified
            .lines()
            .filter(|l| l.starts_with('-') && !l.starts_with("---"))
            .count();
        Ok(K8sYamlDryRunDiff {
            has_changes: added > 0 || removed > 0,
            added_lines: added,
            removed_lines: removed,
            unchanged_lines: 0,
            lines: Vec::new(),
            unified_diff: unified,
            warnings: Vec::new(),
        })
    }

    async fn run_cli(
        &self,
        bin: &str,
        args: &[String],
        stdin_bytes: Option<&[u8]>,
    ) -> DcResult<String> {
        let mut cmd = Command::new(bin);
        cmd.args(args)
            .stdin(if stdin_bytes.is_some() {
                std::process::Stdio::piped()
            } else {
                std::process::Stdio::null()
            })
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("'{bin}' CLI not found on PATH; install {bin} to connect to live Kubernetes clusters"),
                )
            } else {
                DcError::new(DcErrorCode::IoError, format!("Failed to start '{bin}': {err}"))
            }
        })?;

        if let Some(data) = stdin_bytes
            && let Some(mut stdin) = child.stdin.take()
        {
            let _ = stdin.write_all(data).await;
            let _ = stdin.shutdown().await;
        }

        let output = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| {
                DcError::new(
                    DcErrorCode::Cancelled,
                    format!(
                        "'{bin}' command timed out after {}s",
                        self.timeout.as_secs()
                    ),
                )
            })?
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("'{bin}' execution failed: {err}"),
                )
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(DcError::new(
                DcErrorCode::IoError,
                if stderr.is_empty() {
                    format!("'{bin}' exited with status {:?}", output.status.code())
                } else {
                    stderr
                },
            ));
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
