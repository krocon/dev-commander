use super::*;
use crate::models::K8sResourceKind;

#[test]
fn masks_secrets_by_default_and_never_logs_raw_base64() {
    let cluster = MockK8sCluster::new();
    let secrets = cluster.list_secrets(Some("app-dev"));
    assert_eq!(secrets.len(), 1);
    assert!(secrets[0].masked);
    assert_eq!(
        secrets[0].data.get("DATABASE_URL").map(String::as_str),
        Some(SECRET_MASK)
    );
    assert_eq!(
        secrets[0].data.get("JWT_SIGNING_KEY").map(String::as_str),
        Some(SECRET_MASK)
    );

    // Verify Debug formatting on cluster and serialized DTO never expose raw Base64.
    let debug_dump = format!("{cluster:?}");
    assert!(!debug_dump.contains("cG9zdGdyZXM6Ly9kZXY6c3ludGhldGljQHBvc3RncmVzOjU0MzIvYXBw"));
    assert!(!debug_dump.contains("c3ludGhldGljLWR1bW15LWp3dC1rZXk="));

    let yaml = cluster
        .export_yaml_manifest(K8sResourceKind::Secret, "app-dev", "api-db-credentials")
        .expect("export masked secret yaml");
    assert!(yaml.contains(SECRET_MASK));
    assert!(!yaml.contains("c3ludGhldGljLWR1bW15LWp3dC1rZXk="));

    // Explicit 1-click reveal returns the stored value when requested directly.
    let revealed = cluster
        .reveal_secret_value("app-dev", "api-db-credentials", "JWT_SIGNING_KEY")
        .expect("reveal single key");
    assert_eq!(revealed, "c3ludGhldGljLWR1bW15LWp3dC1rZXk=");
}

#[test]
fn streams_pod_logs_for_multi_container_and_previous_flag() {
    let cluster = MockK8sCluster::new();
    let live = cluster
        .get_pod_logs(
            "app-dev",
            "api-gateway-7d8f9c6b4-x2k9p",
            Some("api"),
            false,
            None,
        )
        .expect("live logs");
    assert_eq!(live.len(), 3);
    assert!(live[0].contains("listening on 0.0.0.0:8080"));

    let prev = cluster
        .get_pod_logs(
            "app-dev",
            "api-gateway-7d8f9c6b4-x2k9p",
            Some("api"),
            true,
            None,
        )
        .expect("previous logs");
    assert!(prev.iter().any(|l| l.contains("OOMKilled")));

    let sidecar = cluster
        .get_pod_logs(
            "app-dev",
            "api-gateway-7d8f9c6b4-x2k9p",
            Some("envoy-proxy"),
            false,
            Some(1),
        )
        .expect("sidecar logs");
    assert_eq!(sidecar.len(), 1);
    assert!(sidecar[0].contains("status=200"));
}

#[test]
fn computes_yaml_dry_run_diff_and_applies_changes() {
    let mut cluster = MockK8sCluster::new();
    let original = cluster
        .export_yaml_manifest(K8sResourceKind::Deployment, "app-dev", "api-gateway")
        .expect("export deployment yaml");
    let modified = original.replace("replicas: 2", "replicas: 5");

    let diff = dry_run_yaml_diff(&original, &modified);
    assert!(diff.has_changes);
    assert_eq!(diff.added_lines, 1);
    assert_eq!(diff.removed_lines, 1);
    assert!(diff.unified_diff.contains("-  replicas: 2"));
    assert!(diff.unified_diff.contains("+  replicas: 5"));

    let applied = cluster
        .apply_yaml_manifest(
            K8sResourceKind::Deployment,
            "app-dev",
            "api-gateway",
            &modified,
            false,
        )
        .expect("apply in dev");
    assert!(applied.applied);
    assert!(!applied.requires_prod_confirmation);

    let updated = cluster.list_workloads(Some("app-dev"), Some(K8sResourceKind::Deployment));
    assert_eq!(updated[0].desired_replicas, 5);
}

#[test]
fn guards_scale_rollout_and_delete_in_production_context() {
    let mut cluster = MockK8sCluster::new();
    let prod_ctx = cluster
        .switch_context("prod-eu-west")
        .expect("switch to prod");
    assert!(prod_ctx.is_production);
    assert!(requires_prod_confirmation(&prod_ctx, false));
    assert!(!requires_prod_confirmation(&prod_ctx, true));

    // Unconfirmed mutations must be blocked without mutating state.
    let blocked_scale = cluster
        .scale_workload(
            K8sResourceKind::Deployment,
            "production",
            "billing-api",
            6,
            false,
        )
        .expect("guard scale");
    assert!(!blocked_scale.applied);
    assert!(blocked_scale.requires_prod_confirmation);
    assert_eq!(
        cluster.list_workloads(Some("production"), None)[0].desired_replicas,
        3
    );

    let blocked_restart = cluster
        .rollout_restart(
            K8sResourceKind::Deployment,
            "production",
            "billing-api",
            false,
        )
        .expect("guard restart");
    assert!(!blocked_restart.applied);
    assert!(blocked_restart.requires_prod_confirmation);

    let blocked_delete = cluster
        .delete_resource(
            K8sResourceKind::Pod,
            "production",
            "billing-api-5f8d9b-p9z1l",
            false,
        )
        .expect("guard delete");
    assert!(!blocked_delete.applied);
    assert!(blocked_delete.requires_prod_confirmation);
    assert_eq!(cluster.list_pods(Some("production")).len(), 1);

    // Confirmed mutations succeed.
    let confirmed_scale = cluster
        .scale_workload(
            K8sResourceKind::Deployment,
            "production",
            "billing-api",
            6,
            true,
        )
        .expect("confirmed scale");
    assert!(confirmed_scale.applied);
    assert_eq!(
        cluster.list_workloads(Some("production"), None)[0].desired_replicas,
        6
    );

    let confirmed_restart = cluster
        .rollout_restart(
            K8sResourceKind::Deployment,
            "production",
            "billing-api",
            true,
        )
        .expect("confirmed restart");
    assert!(confirmed_restart.applied);
    assert_eq!(
        cluster.list_workloads(Some("production"), None)[0].rollout_revision,
        10
    );

    let confirmed_delete = cluster
        .delete_resource(
            K8sResourceKind::Pod,
            "production",
            "billing-api-5f8d9b-p9z1l",
            true,
        )
        .expect("confirmed delete");
    assert!(confirmed_delete.applied);
    assert!(cluster.list_pods(Some("production")).is_empty());
}

#[test]
fn lists_services_and_helm_releases_and_handles_no_op_diff() {
    let mut cluster = MockK8sCluster::new();
    assert_eq!(cluster.list_services(Some("app-dev")).len(), 1);
    let releases = cluster.list_helm_releases(Some("app-dev"));
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].name, "api-platform");

    cluster
        .switch_namespace("production")
        .expect("switch namespace");
    assert_eq!(cluster.active_namespace(), "production");
    assert_eq!(cluster.list_helm_releases(None).len(), 1);

    let yaml = cluster
        .export_yaml_manifest(K8sResourceKind::Service, "production", "billing-api")
        .expect("export service yaml");
    let noop_diff = dry_run_yaml_diff(&yaml, &yaml);
    assert!(!noop_diff.has_changes);
    assert_eq!(noop_diff.added_lines, 0);
    assert_eq!(noop_diff.removed_lines, 0);
}
