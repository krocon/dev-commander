//! Kubernetes cluster explorer, kubeconfig parser, workloads/secrets/helm & YAML dry-run diff engine.

pub mod cluster;
pub mod kubeconfig;
pub mod kubectl;
pub mod models;

pub use cluster::{
    MockK8sCluster, dry_run_yaml_diff, mask_secret_values, requires_prod_confirmation,
};
pub use kubeconfig::{
    default_kubeconfig_path, default_kubeconfig_paths, is_production_context,
    load_default_kubeconfig, load_kubeconfig_file, load_merged_kubeconfig, parse_kubeconfig_yaml,
    parse_kubeconfig_yaml_with_patterns, split_kubeconfig_env_entries,
};
pub use kubectl::{
    ActiveK8sPortForward, K8sRuntimeManager, KubectlClient, assert_secrets_masked,
    build_pod_exec_argv, parse_helm_list_json, parse_kubectl_pods_json,
    parse_kubectl_secrets_masked_json, parse_kubectl_services_json, parse_kubectl_workloads_json,
};
pub use models::{
    HelmReleaseInfo, K8sActionResult, K8sPodInfo, K8sResourceKind, K8sSecretEntry, K8sServiceInfo,
    K8sWorkloadInfo, K8sYamlDiffLine, K8sYamlDiffLineKind, K8sYamlDryRunDiff, KubeClusterEntry,
    KubeConfigSummary, KubeContextInfo, SECRET_MASK,
};
