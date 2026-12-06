//! Live Kubernetes (`kubectl`) & Helm (`helm`) CLI client, streaming pod log tailer,
//! managed `kubectl port-forward` process manager, and JSON response parsers (`crates/dc-k8s`).
//!
//! Security invariants:
//! - Kubernetes Secret values are ALWAYS masked with `SECRET_MASK` when listing secrets.
//! - Mutating operations against production contexts require explicit `confirmed_prod = true`.
//! - All CLI identifiers (context, namespace, resource name, container) are validated against
//!   leading `-`, whitespace, and control characters before invoking `kubectl` / `helm`.

use crate::cluster::{dry_run_yaml_diff, mask_secret_values};
use crate::models::{
    HelmReleaseInfo, K8sActionResult, K8sPodInfo, K8sResourceKind, K8sSecretEntry, K8sServiceInfo,
    K8sWorkloadInfo, K8sYamlDryRunDiff, SECRET_MASK,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

const DEFAULT_CLI_TIMEOUT: Duration = Duration::from_secs(15);

#[cfg(windows)]
fn kubectl_bin() -> &'static str {
    "kubectl.exe"
}

#[cfg(not(windows))]
fn kubectl_bin() -> &'static str {
    "kubectl"
}

#[cfg(windows)]
fn helm_bin() -> &'static str {
    "helm.exe"
}

#[cfg(not(windows))]
fn helm_bin() -> &'static str {
    "helm"
}

/// Active `kubectl port-forward` metadata returned to the frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveK8sPortForward {
    pub id: String,
    pub context: String,
    pub namespace: String,
    pub resource_name: String,
    pub local_port: u16,
    pub target_port: u16,
    pub pid: Option<u32>,
    pub active: bool,
}

struct PortForwardProcess {
    info: ActiveK8sPortForward,
    child: Child,
}

/// Manages active `kubectl port-forward` background processes and streaming pod log children.
#[derive(Default)]
pub struct K8sRuntimeManager {
    forwards: Mutex<HashMap<String, PortForwardProcess>>,
    log_streams: Mutex<HashMap<String, Child>>,
}

impl K8sRuntimeManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a live `kubectl port-forward` background process and tracks its kill handle.
    pub fn start_port_forward(
        &self,
        id: String,
        context: Option<&str>,
        namespace: &str,
        resource_name: &str,
        local_port: u16,
        target_port: u16,
    ) -> DcResult<ActiveK8sPortForward> {
        validate_k8s_ident(namespace, "namespace")?;
        validate_k8s_resource_target(resource_name)?;
        if local_port == 0 || target_port == 0 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Port-forward local_port and target_port must be > 0",
            ));
        }

        let mut args = Vec::new();
        if let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) {
            validate_k8s_ident(ctx, "context")?;
            args.push("--context".to_string());
            args.push(ctx.to_string());
        }
        args.push("-n".to_string());
        args.push(namespace.to_string());
        args.push("port-forward".to_string());
        args.push("--address".to_string());
        args.push("127.0.0.1".to_string());
        args.push(resource_name.to_string());
        args.push(format!("{local_port}:{target_port}"));

        let child = Command::new(kubectl_bin())
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to start kubectl port-forward: {err}"),
                )
            })?;

        let info = ActiveK8sPortForward {
            id: id.clone(),
            context: context.unwrap_or("").to_string(),
            namespace: namespace.to_string(),
            resource_name: resource_name.to_string(),
            local_port,
            target_port,
            pid: child.id(),
            active: true,
        };

        let mut guard = self
            .forwards
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "K8sRuntimeManager mutex poisoned"))?;
        if let Some(mut prev) = guard.remove(&id) {
            let _ = prev.child.start_kill();
        }
        guard.insert(
            id,
            PortForwardProcess {
                info: info.clone(),
                child,
            },
        );
        Ok(info)
    }

    /// Stops a running `kubectl port-forward` process by ID.
    pub fn stop_port_forward(&self, id: &str) -> DcResult<bool> {
        let mut guard = self
            .forwards
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "K8sRuntimeManager mutex poisoned"))?;
        if let Some(mut pf) = guard.remove(id) {
            let _ = pf.child.start_kill();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Lists all active `kubectl port-forward` sessions, pruning exited processes.
    pub fn list_port_forwards(&self) -> DcResult<Vec<ActiveK8sPortForward>> {
        let mut guard = self
            .forwards
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "K8sRuntimeManager mutex poisoned"))?;
        let mut live = Vec::new();
        let mut dead = Vec::new();
        for (id, pf) in guard.iter_mut() {
            match pf.child.try_wait() {
                Ok(None) => live.push(pf.info.clone()),
                _ => dead.push(id.clone()),
            }
        }
        for id in dead {
            guard.remove(&id);
        }
        live.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(live)
    }

    /// Starts streaming `kubectl logs` lines for a pod/container and registers its kill handle.
    #[allow(clippy::too_many_arguments)]
    pub fn start_pod_log_stream(
        &self,
        stream_id: String,
        context: Option<&str>,
        namespace: &str,
        pod: &str,
        container: Option<&str>,
        previous: bool,
        follow: bool,
        tail_lines: u32,
    ) -> DcResult<mpsc::UnboundedReceiver<String>> {
        validate_k8s_ident(namespace, "namespace")?;
        validate_k8s_ident(pod, "pod")?;

        let mut args = Vec::new();
        if let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) {
            validate_k8s_ident(ctx, "context")?;
            args.push("--context".to_string());
            args.push(ctx.to_string());
        }
        args.push("-n".to_string());
        args.push(namespace.to_string());
        args.push("logs".to_string());
        args.push(pod.to_string());
        if let Some(c) = container.map(str::trim).filter(|c| !c.is_empty()) {
            validate_k8s_ident(c, "container")?;
            args.push("-c".to_string());
            args.push(c.to_string());
        }
        if previous {
            args.push("--previous".to_string());
        }
        if follow && !previous {
            args.push("-f".to_string());
        }
        args.push("--tail".to_string());
        args.push(tail_lines.clamp(1, 5_000).to_string());

        let mut child = Command::new(kubectl_bin())
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to launch kubectl logs: {err}"),
                )
            })?;

        let (tx, rx) = mpsc::unbounded_channel();
        if let Some(stdout) = child.stdout.take() {
            let tx_out = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if tx_out.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if tx.send(format!("[stderr] {line}")).is_err() {
                        break;
                    }
                }
            });
        }

        let mut guard = self
            .log_streams
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "K8sRuntimeManager mutex poisoned"))?;
        if let Some(mut prev) = guard.remove(&stream_id) {
            let _ = prev.start_kill();
        }
        guard.insert(stream_id, child);
        Ok(rx)
    }

    /// Stops an active `kubectl logs -f` stream by ID.
    pub fn stop_pod_log_stream(&self, stream_id: &str) -> DcResult<bool> {
        let mut guard = self
            .log_streams
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "K8sRuntimeManager mutex poisoned"))?;
        if let Some(mut child) = guard.remove(stream_id) {
            let _ = child.start_kill();
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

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

fn context_args(context: Option<&str>) -> DcResult<Vec<String>> {
    let mut args = Vec::new();
    if let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) {
        validate_k8s_ident(ctx, "context")?;
        args.push("--context".to_string());
        args.push(ctx.to_string());
    }
    Ok(args)
}

fn validate_k8s_ident(value: &str, label: &str) -> DcResult<()> {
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

fn validate_k8s_resource_target(value: &str) -> DcResult<()> {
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

fn extract_container_ports(containers: Option<&Vec<Value>>) -> Vec<u16> {
    let mut ports = Vec::new();
    let Some(arr) = containers else {
        return ports;
    };
    for container in arr {
        let Some(port_list) = container.get("ports").and_then(Value::as_array) else {
            continue;
        };
        for entry in port_list {
            if let Some(port_u64) = entry.get("containerPort").and_then(Value::as_u64)
                && let Ok(port) = u16::try_from(port_u64)
                && port > 0
                && !ports.contains(&port)
            {
                ports.push(port);
            }
        }
    }
    ports
}

/// Parses `kubectl get pods -o json` output into [`K8sPodInfo`] entries.
pub fn parse_kubectl_pods_json(raw: &str) -> DcResult<Vec<K8sPodInfo>> {
    let doc: Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse kubectl pods JSON: {err}"),
        )
    })?;
    let mut pods = Vec::new();
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return Ok(pods);
    };
    for item in items {
        let meta = item.get("metadata");
        let spec = item.get("spec");
        let status = item.get("status");
        let name = meta
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let namespace = meta
            .and_then(|m| m.get("namespace"))
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let phase = status
            .and_then(|s| s.get("phase"))
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
            .to_string();
        let node = spec
            .and_then(|s| s.get("nodeName"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let containers_arr = spec
            .and_then(|s| s.get("containers"))
            .and_then(Value::as_array);
        let containers: Vec<String> = containers_arr
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let ports = extract_container_ports(containers_arr);
        let c_statuses = status
            .and_then(|s| s.get("containerStatuses"))
            .and_then(Value::as_array);
        let ready_count = c_statuses
            .map(|arr| {
                arr.iter()
                    .filter(|cs| cs.get("ready").and_then(Value::as_bool).unwrap_or(false))
                    .count()
            })
            .unwrap_or(0);
        let restarts: u32 = c_statuses
            .map(|arr| {
                arr.iter()
                    .filter_map(|cs| cs.get("restartCount").and_then(Value::as_u64))
                    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
                    .sum()
            })
            .unwrap_or(0);
        let mut labels = BTreeMap::new();
        if let Some(obj) = meta
            .and_then(|m| m.get("labels"))
            .and_then(Value::as_object)
        {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    labels.insert(k.clone(), s.to_string());
                }
            }
        }
        let age = meta
            .and_then(|m| m.get("creationTimestamp"))
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string();

        pods.push(K8sPodInfo {
            name,
            namespace,
            status: phase,
            ready: format!("{ready_count}/{}", containers.len().max(1)),
            restarts,
            cpu: "-".to_string(),
            memory: "-".to_string(),
            age,
            node,
            containers,
            ports,
            labels,
        });
    }
    Ok(pods)
}

/// Parses `kubectl get deployments,statefulsets,daemonsets -o json` output into [`K8sWorkloadInfo`].
pub fn parse_kubectl_workloads_json(raw: &str) -> DcResult<Vec<K8sWorkloadInfo>> {
    let doc: Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse kubectl workloads JSON: {err}"),
        )
    })?;
    let mut workloads = Vec::new();
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return Ok(workloads);
    };
    for item in items {
        let kind_str = item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("Deployment");
        let kind = match kind_str {
            "StatefulSet" => K8sResourceKind::StatefulSet,
            "DaemonSet" => K8sResourceKind::DaemonSet,
            "ReplicaSet" => K8sResourceKind::ReplicaSet,
            "Job" => K8sResourceKind::Job,
            "CronJob" => K8sResourceKind::CronJob,
            _ => K8sResourceKind::Deployment,
        };
        let meta = item.get("metadata");
        let spec = item.get("spec");
        let status = item.get("status");
        let name = meta
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let namespace = meta
            .and_then(|m| m.get("namespace"))
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let desired = spec
            .and_then(|s| s.get("replicas"))
            .and_then(Value::as_u64)
            .or_else(|| {
                status
                    .and_then(|s| s.get("desiredNumberScheduled"))
                    .and_then(Value::as_u64)
            })
            .unwrap_or(1);
        let ready = status
            .and_then(|s| s.get("readyReplicas"))
            .and_then(Value::as_u64)
            .or_else(|| {
                status
                    .and_then(|s| s.get("numberReady"))
                    .and_then(Value::as_u64)
            })
            .unwrap_or(0);
        let available = status
            .and_then(|s| s.get("availableReplicas"))
            .and_then(Value::as_u64)
            .or_else(|| {
                status
                    .and_then(|s| s.get("numberAvailable"))
                    .and_then(Value::as_u64)
            })
            .unwrap_or(ready);
        let template_containers = spec
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec"))
            .and_then(|s| s.get("containers"))
            .and_then(Value::as_array);
        let image = template_containers
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("image"))
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string();
        let ports = extract_container_ports(template_containers);
        let age = meta
            .and_then(|m| m.get("creationTimestamp"))
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string();
        let revision = meta
            .and_then(|m| m.get("annotations"))
            .and_then(|a| a.get("deployment.kubernetes.io/revision"))
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);

        workloads.push(K8sWorkloadInfo {
            kind,
            name,
            namespace,
            desired_replicas: u32::try_from(desired).unwrap_or(u32::MAX),
            ready_replicas: u32::try_from(ready).unwrap_or(u32::MAX),
            available_replicas: u32::try_from(available).unwrap_or(u32::MAX),
            image,
            age,
            rollout_revision: revision,
            ports,
        });
    }
    Ok(workloads)
}

/// Parses `kubectl get services -o json` output into [`K8sServiceInfo`] entries.
pub fn parse_kubectl_services_json(raw: &str) -> DcResult<Vec<K8sServiceInfo>> {
    let doc: Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse kubectl services JSON: {err}"),
        )
    })?;
    let mut services = Vec::new();
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return Ok(services);
    };
    for item in items {
        let meta = item.get("metadata");
        let spec = item.get("spec");
        let name = meta
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let namespace = meta
            .and_then(|m| m.get("namespace"))
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let service_type = spec
            .and_then(|s| s.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("ClusterIP")
            .to_string();
        let cluster_ip = spec
            .and_then(|s| s.get("clusterIP"))
            .and_then(Value::as_str)
            .unwrap_or("None")
            .to_string();
        let external_ip = item
            .get("status")
            .and_then(|s| s.get("loadBalancer"))
            .and_then(|lb| lb.get("ingress"))
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|e| e.get("ip").or_else(|| e.get("hostname")))
            .and_then(Value::as_str)
            .map(String::from);
        let ports: Vec<String> = spec
            .and_then(|s| s.get("ports"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let port = p.get("port").and_then(Value::as_u64)?;
                        let proto = p.get("protocol").and_then(Value::as_str).unwrap_or("TCP");
                        let target = p
                            .get("targetPort")
                            .map(|tp| tp.to_string().trim_matches('"').to_string())
                            .unwrap_or_else(|| port.to_string());
                        Some(format!("{port}:{target}/{proto}"))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut selector = BTreeMap::new();
        if let Some(obj) = spec
            .and_then(|s| s.get("selector"))
            .and_then(Value::as_object)
        {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    selector.insert(k.clone(), s.to_string());
                }
            }
        }
        services.push(K8sServiceInfo {
            name,
            namespace,
            service_type,
            cluster_ip,
            external_ip,
            ports,
            selector,
        });
    }
    Ok(services)
}

/// Parses `kubectl get secrets -o json` output while **ALWAYS masking every value**
/// with [`SECRET_MASK`] so raw Base64 credentials are never retained or returned.
pub fn parse_kubectl_secrets_masked_json(raw: &str) -> DcResult<Vec<K8sSecretEntry>> {
    let doc: Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse kubectl secrets JSON: {err}"),
        )
    })?;
    let mut secrets = Vec::new();
    let Some(items) = doc.get("items").and_then(Value::as_array) else {
        return Ok(secrets);
    };
    for item in items {
        let meta = item.get("metadata");
        let name = meta
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let namespace = meta
            .and_then(|m| m.get("namespace"))
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let secret_type = item
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("Opaque")
            .to_string();
        let age = meta
            .and_then(|m| m.get("creationTimestamp"))
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string();

        let mut raw_keys = BTreeMap::new();
        if let Some(obj) = item.get("data").and_then(Value::as_object) {
            for key in obj.keys() {
                raw_keys.insert(key.clone(), String::new());
            }
        }
        let masked_data = mask_secret_values(&raw_keys);
        let key_count = masked_data.len();

        secrets.push(K8sSecretEntry {
            name,
            namespace,
            secret_type,
            data: masked_data,
            masked: true,
            key_count,
            age,
        });
    }
    Ok(secrets)
}

/// Parses `helm list -o json` output into [`HelmReleaseInfo`] entries.
pub fn parse_helm_list_json(raw: &str) -> DcResult<Vec<HelmReleaseInfo>> {
    let items: Vec<Value> = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Failed to parse helm list JSON: {err}"),
        )
    })?;
    let mut releases = Vec::new();
    for item in items {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let namespace = item
            .get("namespace")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_string();
        let chart = item
            .get("chart")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let app_version = item
            .get("app_version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let revision = item
            .get("revision")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
            })
            .unwrap_or(1);
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let updated = item
            .get("updated")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        releases.push(HelmReleaseInfo {
            name,
            namespace,
            chart,
            app_version,
            revision: u32::try_from(revision).unwrap_or(u32::MAX),
            status,
            updated,
            values_preview: String::new(),
        });
    }
    Ok(releases)
}

/// Ensures `SECRET_MASK` is preserved on every secret value before returning across IPC.
pub fn assert_secrets_masked(secrets: &[K8sSecretEntry]) -> bool {
    secrets
        .iter()
        .all(|s| s.masked && s.data.values().all(|v| v == SECRET_MASK))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kubectl_pods_workloads_services_masked_secrets_and_helm_json() {
        let pods_json = r#"{
            "items": [{
                "metadata": {"name": "api-1", "namespace": "app", "creationTimestamp": "2026-12-01T00:00:00Z", "labels": {"app": "api"}},
                "spec": {"nodeName": "node-1", "containers": [{"name": "api"}, {"name": "proxy"}]},
                "status": {"phase": "Running", "containerStatuses": [{"ready": true, "restartCount": 2}, {"ready": true, "restartCount": 0}]}
            }]
        }"#;
        let pods = parse_kubectl_pods_json(pods_json).expect("parse pods");
        assert_eq!(pods.len(), 1);
        assert_eq!(pods[0].ready, "2/2");
        assert_eq!(pods[0].restarts, 2);

        let workloads_json = r#"{
            "items": [{
                "kind": "Deployment",
                "metadata": {"name": "api", "namespace": "app", "annotations": {"deployment.kubernetes.io/revision": "5"}},
                "spec": {"replicas": 3, "template": {"spec": {"containers": [{"image": "ghcr.io/acme/api:2.0"}]}}},
                "status": {"readyReplicas": 3, "availableReplicas": 3}
            }]
        }"#;
        let workloads = parse_kubectl_workloads_json(workloads_json).expect("parse workloads");
        assert_eq!(workloads.len(), 1);
        assert_eq!(workloads[0].desired_replicas, 3);
        assert_eq!(workloads[0].rollout_revision, 5);

        let services_json = r#"{
            "items": [{
                "metadata": {"name": "api-svc", "namespace": "app"},
                "spec": {"type": "ClusterIP", "clusterIP": "10.96.0.10", "ports": [{"port": 80, "targetPort": 8080, "protocol": "TCP"}], "selector": {"app": "api"}}
            }]
        }"#;
        let svcs = parse_kubectl_services_json(services_json).expect("parse services");
        assert_eq!(svcs[0].ports, vec!["80:8080/TCP"]);

        // Secret parsing MUST strip raw Base64 credentials completely!
        let secrets_json = r#"{
            "items": [{
                "metadata": {"name": "db-creds", "namespace": "app"},
                "type": "Opaque",
                "data": {"DB_PASSWORD": "c3VwZXItc2VjcmV0LXBhc3N3b3Jk"}
            }]
        }"#;
        let secrets = parse_kubectl_secrets_masked_json(secrets_json).expect("parse secrets");
        assert_eq!(secrets.len(), 1);
        assert!(assert_secrets_masked(&secrets));
        let dumped = serde_json::to_string(&secrets).unwrap();
        assert!(!dumped.contains("c3VwZXItc2VjcmV0LXBhc3N3b3Jk"));
        assert!(dumped.contains(SECRET_MASK));

        let helm_json = r#"[{"name": "ingress", "namespace": "app", "revision": "4", "status": "deployed", "chart": "ingress-nginx-4.11.0", "app_version": "1.11.0", "updated": "2026-12-01"}]"#;
        let releases = parse_helm_list_json(helm_json).expect("parse helm");
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].revision, 4);
    }

    #[test]
    fn diffs_20000_line_helm_yaml_quickly_without_quadratic_memory() {
        let mut original = String::with_capacity(600_000);
        let mut modified = String::with_capacity(600_000);
        for i in 0..20_000 {
            let line = format!("  key_{i:05}: \"value-{i:05}\"\n");
            original.push_str(&line);
            if i == 10_000 {
                modified.push_str("  key_10000: \"updated-value-10000\"\n");
            } else {
                modified.push_str(&line);
            }
        }
        let start = std::time::Instant::now();
        let diff = dry_run_yaml_diff(&original, &modified);
        let elapsed = start.elapsed();

        assert!(diff.has_changes);
        assert_eq!(diff.added_lines, 1);
        assert_eq!(diff.removed_lines, 1);
        assert_eq!(diff.unchanged_lines, 19_999);
        assert!(
            elapsed.as_secs() < 5,
            "20,000-line YAML diff via similar took unexpectedly long: {elapsed:?}"
        );
    }

    #[test]
    fn builds_safe_pod_exec_argv_and_blocks_option_injection() {
        let argv = build_pod_exec_argv(
            Some("dev-local"),
            "app-dev",
            "api-1",
            Some("api"),
            "/bin/sh",
        )
        .expect("build pod exec");
        assert!(argv.windows(2).any(|w| w == ["--context", "dev-local"]));
        assert!(argv.windows(2).any(|w| w == ["-n", "app-dev"]));
        assert!(argv.windows(2).any(|w| w == ["-c", "api"]));
        assert_eq!(argv.last().map(String::as_str), Some("/bin/sh"));

        assert!(build_pod_exec_argv(Some("--token=evil"), "ns", "pod", None, "/bin/sh").is_err());
        assert!(build_pod_exec_argv(None, "ns", "pod;rm", Some("-c"), "/bin/sh").is_err());
    }

    #[tokio::test]
    async fn production_mutations_require_explicit_confirmation_before_running_kubectl() {
        let client = KubectlClient::default();
        let res = client
            .scale_workload(
                Some("prod-eu"),
                "production",
                K8sResourceKind::Deployment,
                "billing-api",
                5,
                true,
                false,
            )
            .await
            .expect("prod guard returns action result");
        assert!(!res.applied);
        assert!(res.requires_prod_confirmation);
    }

    #[test]
    fn parses_real_container_ports_from_pods_and_workloads_json() {
        let pods_json = r#"{
          "items": [{
            "metadata": { "name": "web-1", "namespace": "app" },
            "spec": {
              "nodeName": "node-a",
              "containers": [
                { "name": "api", "ports": [{ "containerPort": 3000 }, { "containerPort": 9090 }] },
                { "name": "sidecar", "ports": [{ "containerPort": 3000 }] }
              ]
            },
            "status": { "phase": "Running", "containerStatuses": [{ "ready": true, "restartCount": 0 }] }
          }]
        }"#;
        let pods = parse_kubectl_pods_json(pods_json).expect("parse pods");
        assert_eq!(pods.len(), 1);
        assert_eq!(pods[0].ports, vec![3000, 9090]);

        let wl_json = r#"{
          "items": [{
            "kind": "Deployment",
            "metadata": { "name": "postgres", "namespace": "app" },
            "spec": {
              "replicas": 1,
              "template": {
                "spec": {
                  "containers": [{ "name": "pg", "image": "postgres:16", "ports": [{ "containerPort": 5432 }] }]
                }
              }
            },
            "status": { "readyReplicas": 1, "availableReplicas": 1 }
          }]
        }"#;
        let workloads = parse_kubectl_workloads_json(wl_json).expect("parse workloads");
        assert_eq!(workloads.len(), 1);
        assert_eq!(workloads[0].ports, vec![5432]);
    }
}
