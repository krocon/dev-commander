use super::*;
use crate::cluster::dry_run_yaml_diff;
use crate::models::{K8sResourceKind, SECRET_MASK};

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
