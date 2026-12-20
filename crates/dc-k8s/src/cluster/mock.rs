use super::{mask_secret_values, requires_prod_confirmation};
use crate::models::{
    HelmReleaseInfo, K8sActionResult, K8sPodInfo, K8sResourceKind, K8sSecretEntry, K8sServiceInfo,
    K8sWorkloadInfo, KubeContextInfo, SECRET_MASK,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::fmt;

/// Wrapper for stored secret values whose `Debug` output is unconditionally redacted.
#[derive(Clone, PartialEq, Eq)]
struct RedactedSecretValue(String);

impl fmt::Debug for RedactedSecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[derive(Debug, Clone)]
struct StoredSecret {
    name: String,
    namespace: String,
    secret_type: String,
    raw_values: BTreeMap<String, RedactedSecretValue>,
    age: String,
}

/// Deterministic in-memory Kubernetes cluster for unit tests only.
#[derive(Debug, Clone)]
pub struct MockK8sCluster {
    contexts: Vec<KubeContextInfo>,
    active_context_name: String,
    active_namespace: String,
    pods: Vec<K8sPodInfo>,
    workloads: Vec<K8sWorkloadInfo>,
    services: Vec<K8sServiceInfo>,
    secrets: Vec<StoredSecret>,
    helm_releases: Vec<HelmReleaseInfo>,
    pod_logs: BTreeMap<(String, String, bool), Vec<String>>,
    custom_manifests: BTreeMap<(String, K8sResourceKind, String), String>,
}

impl Default for MockK8sCluster {
    fn default() -> Self {
        Self::new()
    }
}

impl MockK8sCluster {
    /// Creates a deterministic mock cluster populated with realistic dev/staging/prod fixtures.
    pub fn new() -> Self {
        let contexts = vec![
            KubeContextInfo {
                name: "dev-local".to_string(),
                cluster: "kind-dev-commander".to_string(),
                namespace: "app-dev".to_string(),
                user: "dev-user".to_string(),
                is_production: false,
            },
            KubeContextInfo {
                name: "staging-eu".to_string(),
                cluster: "eks-staging-eu".to_string(),
                namespace: "staging".to_string(),
                user: "staging-deployer".to_string(),
                is_production: false,
            },
            KubeContextInfo {
                name: "prod-eu-west".to_string(),
                cluster: "eks-prod-eu-west".to_string(),
                namespace: "production".to_string(),
                user: "prod-ops".to_string(),
                is_production: true,
            },
        ];

        let pods = vec![
            K8sPodInfo {
                name: "api-gateway-7d8f9c6b4-x2k9p".to_string(),
                namespace: "app-dev".to_string(),
                status: "Running".to_string(),
                ready: "2/2".to_string(),
                restarts: 1,
                cpu: "48m".to_string(),
                memory: "164Mi".to_string(),
                age: "3d".to_string(),
                node: "kind-worker-1".to_string(),
                containers: vec!["api".to_string(), "envoy-proxy".to_string()],
                ports: vec![8080, 9901],
                labels: BTreeMap::from([
                    ("app".to_string(), "api-gateway".to_string()),
                    ("tier".to_string(), "backend".to_string()),
                ]),
            },
            K8sPodInfo {
                name: "worker-queue-6b9d4c-m4t7q".to_string(),
                namespace: "app-dev".to_string(),
                status: "Running".to_string(),
                ready: "1/1".to_string(),
                restarts: 0,
                cpu: "22m".to_string(),
                memory: "96Mi".to_string(),
                age: "3d".to_string(),
                node: "kind-worker-2".to_string(),
                containers: vec!["worker".to_string()],
                ports: vec![9090],
                labels: BTreeMap::from([("app".to_string(), "worker-queue".to_string())]),
            },
            K8sPodInfo {
                name: "billing-api-5f8d9b-p9z1l".to_string(),
                namespace: "production".to_string(),
                status: "Running".to_string(),
                ready: "1/1".to_string(),
                restarts: 0,
                cpu: "110m".to_string(),
                memory: "312Mi".to_string(),
                age: "14d".to_string(),
                node: "ip-10-0-42-19.eu-west-1".to_string(),
                containers: vec!["billing".to_string()],
                ports: vec![8443],
                labels: BTreeMap::from([("app".to_string(), "billing-api".to_string())]),
            },
        ];

        let workloads = vec![
            K8sWorkloadInfo {
                kind: K8sResourceKind::Deployment,
                name: "api-gateway".to_string(),
                namespace: "app-dev".to_string(),
                desired_replicas: 2,
                ready_replicas: 2,
                available_replicas: 2,
                image: "ghcr.io/krocon/api-gateway:1.12.0".to_string(),
                age: "12d".to_string(),
                rollout_revision: 4,
                ports: vec![8080],
            },
            K8sWorkloadInfo {
                kind: K8sResourceKind::StatefulSet,
                name: "postgres-primary".to_string(),
                namespace: "app-dev".to_string(),
                desired_replicas: 1,
                ready_replicas: 1,
                available_replicas: 1,
                image: "postgres:16-alpine".to_string(),
                age: "20d".to_string(),
                rollout_revision: 2,
                ports: vec![5432],
            },
            K8sWorkloadInfo {
                kind: K8sResourceKind::Deployment,
                name: "billing-api".to_string(),
                namespace: "production".to_string(),
                desired_replicas: 3,
                ready_replicas: 3,
                available_replicas: 3,
                image: "ghcr.io/krocon/billing-api:2.4.1".to_string(),
                age: "30d".to_string(),
                rollout_revision: 9,
                ports: vec![8443],
            },
        ];

        let services = vec![
            K8sServiceInfo {
                name: "api-gateway".to_string(),
                namespace: "app-dev".to_string(),
                service_type: "ClusterIP".to_string(),
                cluster_ip: "10.96.14.22".to_string(),
                external_ip: None,
                ports: vec!["80:8080/TCP".to_string(), "9090:9090/TCP".to_string()],
                selector: BTreeMap::from([("app".to_string(), "api-gateway".to_string())]),
            },
            K8sServiceInfo {
                name: "billing-api".to_string(),
                namespace: "production".to_string(),
                service_type: "LoadBalancer".to_string(),
                cluster_ip: "10.96.88.10".to_string(),
                external_ip: Some("52.18.44.101".to_string()),
                ports: vec!["443:8443/TCP".to_string()],
                selector: BTreeMap::from([("app".to_string(), "billing-api".to_string())]),
            },
        ];

        let secrets = vec![
            StoredSecret {
                name: "api-db-credentials".to_string(),
                namespace: "app-dev".to_string(),
                secret_type: "Opaque".to_string(),
                raw_values: BTreeMap::from([
                    (
                        "DATABASE_URL".to_string(),
                        RedactedSecretValue(
                            "cG9zdGdyZXM6Ly9kZXY6c3ludGhldGljQHBvc3RncmVzOjU0MzIvYXBw".to_string(),
                        ),
                    ),
                    (
                        "JWT_SIGNING_KEY".to_string(),
                        RedactedSecretValue("c3ludGhldGljLWR1bW15LWp3dC1rZXk=".to_string()),
                    ),
                ]),
                age: "12d".to_string(),
            },
            StoredSecret {
                name: "billing-tls-cert".to_string(),
                namespace: "production".to_string(),
                secret_type: "kubernetes.io/tls".to_string(),
                raw_values: BTreeMap::from([
                    (
                        "tls.crt".to_string(),
                        RedactedSecretValue("c3ludGhldGljLWNlcnQtZGF0YQ==".to_string()),
                    ),
                    (
                        "tls.key".to_string(),
                        RedactedSecretValue("c3ludGhldGljLXByaXZhdGUta2V5".to_string()),
                    ),
                ]),
                age: "30d".to_string(),
            },
        ];

        let helm_releases = vec![
            HelmReleaseInfo {
                name: "api-platform".to_string(),
                namespace: "app-dev".to_string(),
                chart: "api-platform-1.12.0".to_string(),
                app_version: "1.12.0".to_string(),
                revision: 7,
                status: "deployed".to_string(),
                updated: "2026-12-01T09:15:00Z".to_string(),
                values_preview: "replicaCount: 2\nmetrics:\n  enabled: true\n".to_string(),
            },
            HelmReleaseInfo {
                name: "ingress-nginx".to_string(),
                namespace: "production".to_string(),
                chart: "ingress-nginx-4.11.3".to_string(),
                app_version: "1.11.3".to_string(),
                revision: 3,
                status: "deployed".to_string(),
                updated: "2026-11-18T14:40:00Z".to_string(),
                values_preview: "controller:\n  replicaCount: 3\n".to_string(),
            },
        ];

        let mut pod_logs = BTreeMap::new();
        pod_logs.insert(
            (
                "api-gateway-7d8f9c6b4-x2k9p".to_string(),
                "api".to_string(),
                false,
            ),
            vec![
                "2026-12-04T10:00:01Z INFO api-gateway listening on 0.0.0.0:8080".to_string(),
                "2026-12-04T10:00:12Z INFO healthz check ok (latency=1.2ms)".to_string(),
                "2026-12-04T10:01:05Z INFO GET /v1/projects -> 200 OK (4.8ms)".to_string(),
            ],
        );
        pod_logs.insert(
            (
                "api-gateway-7d8f9c6b4-x2k9p".to_string(),
                "api".to_string(),
                true,
            ),
            vec![
                "2026-12-03T23:58:10Z WARN upstream postgres connection reset".to_string(),
                "2026-12-03T23:58:15Z ERROR exit code 137 (OOMKilled) - previous container"
                    .to_string(),
            ],
        );
        pod_logs.insert(
            (
                "api-gateway-7d8f9c6b4-x2k9p".to_string(),
                "envoy-proxy".to_string(),
                false,
            ),
            vec![
                "2026-12-04T10:00:00Z INFO envoy initialized upstream cluster api_local"
                    .to_string(),
                "2026-12-04T10:01:05Z INFO access upstream_service_time=4ms status=200".to_string(),
            ],
        );

        Self {
            contexts,
            active_context_name: "dev-local".to_string(),
            active_namespace: "app-dev".to_string(),
            pods,
            workloads,
            services,
            secrets,
            helm_releases,
            pod_logs,
            custom_manifests: BTreeMap::new(),
        }
    }

    pub fn contexts(&self) -> &[KubeContextInfo] {
        &self.contexts
    }

    pub fn active_context(&self) -> Option<&KubeContextInfo> {
        self.contexts
            .iter()
            .find(|ctx| ctx.name == self.active_context_name)
    }

    pub fn active_namespace(&self) -> &str {
        &self.active_namespace
    }

    pub fn is_active_context_production(&self) -> bool {
        self.active_context().is_some_and(|ctx| ctx.is_production)
    }

    pub fn switch_context(&mut self, context_name: &str) -> DcResult<KubeContextInfo> {
        let Some(found) = self
            .contexts
            .iter()
            .find(|ctx| ctx.name == context_name)
            .cloned()
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Kubernetes context '{context_name}' not found"),
            ));
        };
        self.active_context_name.clone_from(&found.name);
        self.active_namespace.clone_from(&found.namespace);
        Ok(found)
    }

    pub fn switch_namespace(&mut self, namespace: &str) -> DcResult<()> {
        let trimmed = namespace.trim();
        if trimmed.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Namespace cannot be empty",
            ));
        }
        self.active_namespace = trimmed.to_string();
        Ok(())
    }

    pub fn list_pods(&self, namespace: Option<&str>) -> Vec<K8sPodInfo> {
        let ns = namespace.unwrap_or(&self.active_namespace);
        self.pods
            .iter()
            .filter(|p| ns == "*" || p.namespace == ns)
            .cloned()
            .collect()
    }

    pub fn list_workloads(
        &self,
        namespace: Option<&str>,
        kind: Option<K8sResourceKind>,
    ) -> Vec<K8sWorkloadInfo> {
        let ns = namespace.unwrap_or(&self.active_namespace);
        self.workloads
            .iter()
            .filter(|w| (ns == "*" || w.namespace == ns) && kind.is_none_or(|k| w.kind == k))
            .cloned()
            .collect()
    }

    pub fn list_services(&self, namespace: Option<&str>) -> Vec<K8sServiceInfo> {
        let ns = namespace.unwrap_or(&self.active_namespace);
        self.services
            .iter()
            .filter(|s| ns == "*" || s.namespace == ns)
            .cloned()
            .collect()
    }

    /// Lists Kubernetes Secrets with all values MASKED by default.
    pub fn list_secrets(&self, namespace: Option<&str>) -> Vec<K8sSecretEntry> {
        let ns = namespace.unwrap_or(&self.active_namespace);
        self.secrets
            .iter()
            .filter(|s| ns == "*" || s.namespace == ns)
            .map(|stored| {
                let raw_keys: BTreeMap<String, String> = stored
                    .raw_values
                    .keys()
                    .map(|k| (k.clone(), String::new()))
                    .collect();
                K8sSecretEntry {
                    name: stored.name.clone(),
                    namespace: stored.namespace.clone(),
                    secret_type: stored.secret_type.clone(),
                    data: mask_secret_values(&raw_keys),
                    masked: true,
                    key_count: stored.raw_values.len(),
                    age: stored.age.clone(),
                }
            })
            .collect()
    }

    /// Explicitly reveals a single secret key value on explicit user action (never logged).
    pub fn reveal_secret_value(
        &self,
        namespace: &str,
        secret_name: &str,
        key: &str,
    ) -> DcResult<String> {
        let Some(secret) = self
            .secrets
            .iter()
            .find(|s| s.namespace == namespace && s.name == secret_name)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Secret '{secret_name}' not found in namespace '{namespace}'"),
            ));
        };

        secret
            .raw_values
            .get(key)
            .map(|val| val.0.clone())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Key '{key}' not found in Secret '{secret_name}'"),
                )
            })
    }

    pub fn list_helm_releases(&self, namespace: Option<&str>) -> Vec<HelmReleaseInfo> {
        let ns = namespace.unwrap_or(&self.active_namespace);
        self.helm_releases
            .iter()
            .filter(|r| ns == "*" || r.namespace == ns)
            .cloned()
            .collect()
    }

    /// Streams deterministic logs for a pod container, supporting multi-container selection
    /// and the `previous` terminated container logs flag.
    pub fn get_pod_logs(
        &self,
        namespace: &str,
        pod_name: &str,
        container: Option<&str>,
        previous: bool,
        tail_lines: Option<usize>,
    ) -> DcResult<Vec<String>> {
        let Some(pod) = self
            .pods
            .iter()
            .find(|p| p.namespace == namespace && p.name == pod_name)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Pod '{pod_name}' not found in namespace '{namespace}'"),
            ));
        };

        let resolved_container = match container {
            Some(requested) => {
                if !pod.containers.iter().any(|c| c == requested) {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!("Container '{requested}' not found in pod '{pod_name}'"),
                    ));
                }
                requested.to_string()
            }
            None => pod
                .containers
                .first()
                .cloned()
                .unwrap_or_else(|| "main".to_string()),
        };

        let mut lines = self
            .pod_logs
            .get(&(pod_name.to_string(), resolved_container.clone(), previous))
            .cloned()
            .unwrap_or_else(|| {
                if previous {
                    vec![format!(
                        "2026-12-03T23:00:00Z INFO previous terminated container '{resolved_container}' exited cleanly (code 0)"
                    )]
                } else {
                    vec![format!(
                        "2026-12-04T10:00:00Z INFO container '{resolved_container}' in pod '{pod_name}' ready"
                    )]
                }
            });

        if let Some(limit) = tail_lines
            && lines.len() > limit
        {
            lines = lines.split_off(lines.len() - limit);
        }

        Ok(lines)
    }

    /// Exports a live YAML manifest for the requested resource.
    ///
    /// Security invariant: Secret manifests always emit masked placeholders instead of raw Base64.
    pub fn export_yaml_manifest(
        &self,
        kind: K8sResourceKind,
        namespace: &str,
        name: &str,
    ) -> DcResult<String> {
        let key = (namespace.to_string(), kind, name.to_string());
        if let Some(custom) = self.custom_manifests.get(&key) {
            return Ok(custom.clone());
        }

        match kind {
            K8sResourceKind::Deployment
            | K8sResourceKind::StatefulSet
            | K8sResourceKind::DaemonSet
            | K8sResourceKind::ReplicaSet => {
                let Some(w) = self
                    .workloads
                    .iter()
                    .find(|w| w.kind == kind && w.namespace == namespace && w.name == name)
                else {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!(
                            "{} '{name}' not found in namespace '{namespace}'",
                            kind.api_kind()
                        ),
                    ));
                };
                Ok(format!(
                    "apiVersion: apps/v1\nkind: {}\nmetadata:\n  name: {}\n  namespace: {}\n  annotations:\n    deployment.kubernetes.io/revision: \"{}\"\nspec:\n  replicas: {}\n  template:\n    spec:\n      containers:\n        - name: {}\n          image: {}\n",
                    kind.api_kind(),
                    w.name,
                    w.namespace,
                    w.rollout_revision,
                    w.desired_replicas,
                    w.name,
                    w.image
                ))
            }
            K8sResourceKind::Pod => {
                let Some(pod) = self
                    .pods
                    .iter()
                    .find(|p| p.namespace == namespace && p.name == name)
                else {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!("Pod '{name}' not found in namespace '{namespace}'"),
                    ));
                };
                let containers_yaml: String = pod
                    .containers
                    .iter()
                    .map(|c| format!("    - name: {c}\n"))
                    .collect();
                Ok(format!(
                    "apiVersion: v1\nkind: Pod\nmetadata:\n  name: {}\n  namespace: {}\nspec:\n  nodeName: {}\n  containers:\n{}status:\n  phase: {}\n",
                    pod.name, pod.namespace, pod.node, containers_yaml, pod.status
                ))
            }
            K8sResourceKind::Service => {
                let Some(svc) = self
                    .services
                    .iter()
                    .find(|s| s.namespace == namespace && s.name == name)
                else {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!("Service '{name}' not found in namespace '{namespace}'"),
                    ));
                };
                let ports_yaml: String = svc
                    .ports
                    .iter()
                    .map(|p| format!("    - spec: {p}\n"))
                    .collect();
                Ok(format!(
                    "apiVersion: v1\nkind: Service\nmetadata:\n  name: {}\n  namespace: {}\nspec:\n  type: {}\n  clusterIP: {}\n  ports:\n{}",
                    svc.name, svc.namespace, svc.service_type, svc.cluster_ip, ports_yaml
                ))
            }
            K8sResourceKind::Secret => {
                let Some(secret) = self
                    .secrets
                    .iter()
                    .find(|s| s.namespace == namespace && s.name == name)
                else {
                    return Err(DcError::new(
                        DcErrorCode::NotFound,
                        format!("Secret '{name}' not found in namespace '{namespace}'"),
                    ));
                };
                let masked_entries: String = secret
                    .raw_values
                    .keys()
                    .map(|k| format!("  {k}: \"{SECRET_MASK}\"\n"))
                    .collect();
                Ok(format!(
                    "apiVersion: v1\nkind: Secret\nmetadata:\n  name: {}\n  namespace: {}\ntype: {}\ndata:\n{}",
                    secret.name, secret.namespace, secret.secret_type, masked_entries
                ))
            }
            _ => Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "{} '{name}' manifest export not available in mock cluster",
                    kind.api_kind()
                ),
            )),
        }
    }

    /// Applies an edited YAML manifest after checking the production confirmation guard.
    pub fn apply_yaml_manifest(
        &mut self,
        kind: K8sResourceKind,
        namespace: &str,
        name: &str,
        modified_yaml: &str,
        confirm_production: bool,
    ) -> DcResult<K8sActionResult> {
        if let Some(guard) = self.check_prod_guard(kind, namespace, name, confirm_production) {
            return Ok(guard);
        }
        if modified_yaml.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Cannot apply empty YAML manifest",
            ));
        }

        // Sync replica count if a workload manifest updated `replicas: <n>`.
        if let Some(replicas) = extract_yaml_replicas(modified_yaml)
            && let Some(workload) = self
                .workloads
                .iter_mut()
                .find(|w| w.kind == kind && w.namespace == namespace && w.name == name)
        {
            workload.desired_replicas = replicas;
            workload.ready_replicas = replicas;
            workload.available_replicas = replicas;
        }

        self.custom_manifests.insert(
            (namespace.to_string(), kind, name.to_string()),
            modified_yaml.to_string(),
        );

        Ok(K8sActionResult {
            applied: true,
            requires_prod_confirmation: false,
            message: format!(
                "Applied {} '{name}' in namespace '{namespace}'",
                kind.api_kind()
            ),
            resource_kind: kind,
            resource_name: name.to_string(),
            namespace: namespace.to_string(),
        })
    }

    /// Scales a workload's replica count, guarded by `requires_prod_confirmation`.
    pub fn scale_workload(
        &mut self,
        kind: K8sResourceKind,
        namespace: &str,
        name: &str,
        replicas: u32,
        confirm_production: bool,
    ) -> DcResult<K8sActionResult> {
        if let Some(guard) = self.check_prod_guard(kind, namespace, name, confirm_production) {
            return Ok(guard);
        }

        let Some(workload) = self
            .workloads
            .iter_mut()
            .find(|w| w.kind == kind && w.namespace == namespace && w.name == name)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "{} '{name}' not found in namespace '{namespace}'",
                    kind.api_kind()
                ),
            ));
        };

        workload.desired_replicas = replicas;
        workload.ready_replicas = replicas;
        workload.available_replicas = replicas;
        self.custom_manifests
            .remove(&(namespace.to_string(), kind, name.to_string()));

        Ok(K8sActionResult {
            applied: true,
            requires_prod_confirmation: false,
            message: format!(
                "Scaled {} '{name}' in namespace '{namespace}' to {replicas} replicas",
                kind.api_kind()
            ),
            resource_kind: kind,
            resource_name: name.to_string(),
            namespace: namespace.to_string(),
        })
    }

    /// Performs a rollout restart on a workload, guarded by `requires_prod_confirmation`.
    pub fn rollout_restart(
        &mut self,
        kind: K8sResourceKind,
        namespace: &str,
        name: &str,
        confirm_production: bool,
    ) -> DcResult<K8sActionResult> {
        if let Some(guard) = self.check_prod_guard(kind, namespace, name, confirm_production) {
            return Ok(guard);
        }

        let Some(workload) = self
            .workloads
            .iter_mut()
            .find(|w| w.kind == kind && w.namespace == namespace && w.name == name)
        else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "{} '{name}' not found in namespace '{namespace}'",
                    kind.api_kind()
                ),
            ));
        };

        workload.rollout_revision += 1;
        let revision = workload.rollout_revision;
        self.custom_manifests
            .remove(&(namespace.to_string(), kind, name.to_string()));

        Ok(K8sActionResult {
            applied: true,
            requires_prod_confirmation: false,
            message: format!(
                "Triggered rollout restart for {} '{name}' (revision {revision})",
                kind.api_kind()
            ),
            resource_kind: kind,
            resource_name: name.to_string(),
            namespace: namespace.to_string(),
        })
    }

    /// Deletes a resource from the mock cluster, guarded by `requires_prod_confirmation`.
    pub fn delete_resource(
        &mut self,
        kind: K8sResourceKind,
        namespace: &str,
        name: &str,
        confirm_production: bool,
    ) -> DcResult<K8sActionResult> {
        if let Some(guard) = self.check_prod_guard(kind, namespace, name, confirm_production) {
            return Ok(guard);
        }

        let removed = match kind {
            K8sResourceKind::Pod => {
                let before = self.pods.len();
                self.pods
                    .retain(|p| !(p.namespace == namespace && p.name == name));
                self.pods.len() < before
            }
            K8sResourceKind::Deployment
            | K8sResourceKind::StatefulSet
            | K8sResourceKind::DaemonSet
            | K8sResourceKind::ReplicaSet
            | K8sResourceKind::Job
            | K8sResourceKind::CronJob => {
                let before = self.workloads.len();
                self.workloads
                    .retain(|w| !(w.kind == kind && w.namespace == namespace && w.name == name));
                self.workloads.len() < before
            }
            K8sResourceKind::Service => {
                let before = self.services.len();
                self.services
                    .retain(|s| !(s.namespace == namespace && s.name == name));
                self.services.len() < before
            }
            K8sResourceKind::Secret => {
                let before = self.secrets.len();
                self.secrets
                    .retain(|s| !(s.namespace == namespace && s.name == name));
                self.secrets.len() < before
            }
            K8sResourceKind::HelmRelease => {
                let before = self.helm_releases.len();
                self.helm_releases
                    .retain(|r| !(r.namespace == namespace && r.name == name));
                self.helm_releases.len() < before
            }
            _ => false,
        };

        if !removed {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "{} '{name}' not found in namespace '{namespace}'",
                    kind.api_kind()
                ),
            ));
        }

        self.custom_manifests
            .remove(&(namespace.to_string(), kind, name.to_string()));

        Ok(K8sActionResult {
            applied: true,
            requires_prod_confirmation: false,
            message: format!(
                "Deleted {} '{name}' from namespace '{namespace}'",
                kind.api_kind()
            ),
            resource_kind: kind,
            resource_name: name.to_string(),
            namespace: namespace.to_string(),
        })
    }

    fn check_prod_guard(
        &self,
        kind: K8sResourceKind,
        namespace: &str,
        name: &str,
        confirm_production: bool,
    ) -> Option<K8sActionResult> {
        let ctx = self.active_context()?;
        if requires_prod_confirmation(ctx, confirm_production) {
            return Some(K8sActionResult {
                applied: false,
                requires_prod_confirmation: true,
                message: format!(
                    "Production context '{}' requires explicit confirmation before modifying {} '{name}'",
                    ctx.name,
                    kind.api_kind()
                ),
                resource_kind: kind,
                resource_name: name.to_string(),
                namespace: namespace.to_string(),
            });
        }
        None
    }
}

fn extract_yaml_replicas(yaml: &str) -> Option<u32> {
    for line in yaml.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("replicas:")
            && let Ok(parsed) = rest.trim().parse::<u32>()
        {
            return Some(parsed);
        }
    }
    None
}
