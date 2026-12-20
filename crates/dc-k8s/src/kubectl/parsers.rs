use crate::cluster::mask_secret_values;
use crate::models::{
    HelmReleaseInfo, K8sPodInfo, K8sResourceKind, K8sSecretEntry, K8sServiceInfo, K8sWorkloadInfo,
    SECRET_MASK,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;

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
