use super::{kubectl_bin, validate_k8s_ident, validate_k8s_resource_target};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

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
