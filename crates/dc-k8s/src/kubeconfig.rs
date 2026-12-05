//! Standards-compliant kubeconfig parser powered by `yaml_serde` with full multi-path
//! `$KUBECONFIG` merging (`:` on Unix, `;` on Windows) per kubectl precedence rules.
//!
//! Security invariant: authentication secrets (`token`, `password`, `client-key-data`,
//! `client-certificate-data`, `certificate-authority-data`) are never retained or serialized;
//! non-secret exec/auth-provider metadata is recognized without exposing credentials.

use crate::models::{KubeClusterEntry, KubeConfigSummary, KubeContextInfo};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct RawKubeConfig {
    #[serde(default, rename = "apiVersion")]
    api_version: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default, rename = "current-context")]
    current_context: Option<String>,
    #[serde(default)]
    clusters: Vec<RawNamedCluster>,
    #[serde(default)]
    contexts: Vec<RawNamedContext>,
    #[serde(default)]
    users: Vec<RawNamedUser>,
}

#[derive(Debug, Deserialize)]
struct RawNamedCluster {
    #[serde(default)]
    name: String,
    #[serde(default)]
    cluster: Option<RawClusterSpec>,
}

#[derive(Debug, Deserialize)]
struct RawClusterSpec {
    #[serde(default)]
    server: String,
    // Intentionally omitted: certificate-authority-data
}

#[derive(Debug, Deserialize)]
struct RawNamedContext {
    #[serde(default)]
    name: String,
    #[serde(default)]
    context: Option<RawContextSpec>,
}

#[derive(Debug, Deserialize)]
struct RawContextSpec {
    #[serde(default)]
    cluster: String,
    #[serde(default)]
    namespace: String,
    #[serde(default)]
    user: String,
}

#[derive(Debug, Deserialize)]
struct RawNamedUser {
    #[serde(default)]
    name: String,
    #[serde(default)]
    user: Option<RawUserAuthInfo>,
}

/// Non-secret user auth metadata (exec plugin command or auth-provider name).
/// All secret tokens/keys/passwords are intentionally discarded during deserialization.
#[derive(Debug, Deserialize)]
struct RawUserAuthInfo {
    #[serde(default)]
    exec: Option<RawExecConfig>,
    #[serde(default, rename = "auth-provider")]
    auth_provider: Option<RawAuthProvider>,
}

#[derive(Debug, Deserialize)]
struct RawExecConfig {
    #[serde(default)]
    command: String,
}

#[derive(Debug, Deserialize)]
struct RawAuthProvider {
    #[serde(default)]
    name: String,
}

/// Returns all configured kubeconfig paths from `$KUBECONFIG` (split by `:` on Unix, `;` on
/// Windows) or falls back to `[~/.kube/config]`.
pub fn default_kubeconfig_paths() -> Vec<PathBuf> {
    if let Some(env_val) = std::env::var_os("KUBECONFIG") {
        let raw = env_val.to_string_lossy();
        let parsed = split_kubeconfig_env_entries(&raw);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    home_dir()
        .map(|home| vec![home.join(".kube").join("config")])
        .unwrap_or_default()
}

/// Returns the first kubeconfig path from `$KUBECONFIG` or `~/.kube/config`.
pub fn default_kubeconfig_path() -> Option<PathBuf> {
    default_kubeconfig_paths().into_iter().next()
}

/// Splits a raw `$KUBECONFIG` environment variable string according to OS path-list conventions.
pub fn split_kubeconfig_env_entries(raw: &str) -> Vec<PathBuf> {
    #[cfg(windows)]
    let sep = ';';
    #[cfg(not(windows))]
    let sep = ':';

    raw.split(sep)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(unix)]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(windows)]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

#[cfg(not(any(unix, windows)))]
fn home_dir() -> Option<PathBuf> {
    None
}

/// Classifies whether a Kubernetes context or cluster name looks like a production environment.
///
/// Built-in matching flags token segments matching `prod`, `production`, `live`, `prd`,
/// or `prod<digits>` (avoiding false positives like `delivery`), plus any custom patterns.
pub fn is_production_context(name: &str, cluster: &str, extra_patterns: &[String]) -> bool {
    let candidates = [name.to_ascii_lowercase(), cluster.to_ascii_lowercase()];

    for candidate in &candidates {
        for token in candidate.split(|ch: char| !ch.is_ascii_alphanumeric()) {
            if matches!(token, "prod" | "production" | "live" | "prd") {
                return true;
            }
            if let Some(rest) = token.strip_prefix("prod")
                && !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit())
            {
                return true;
            }
        }

        for custom in extra_patterns {
            let trimmed = custom.trim().to_ascii_lowercase();
            if !trimmed.is_empty() && candidate.contains(&trimmed) {
                return true;
            }
        }
    }

    false
}

/// Loads and merges all kubeconfig files from `$KUBECONFIG` (or `~/.kube/config`).
/// Returns an empty [`KubeConfigSummary`] if no kubeconfig files exist on disk.
pub fn load_default_kubeconfig(extra_prod_patterns: &[String]) -> DcResult<KubeConfigSummary> {
    let paths = default_kubeconfig_paths();
    let existing: Vec<PathBuf> = paths.into_iter().filter(|p| p.is_file()).collect();
    if existing.is_empty() {
        return Ok(KubeConfigSummary::default());
    }
    load_merged_kubeconfig(&existing, extra_prod_patterns)
}

/// Loads and merges multiple kubeconfig files according to kubectl precedence rules:
/// the FIRST file defining `current-context`, or a named cluster/context/user, wins.
pub fn load_merged_kubeconfig(
    paths: &[PathBuf],
    extra_prod_patterns: &[String],
) -> DcResult<KubeConfigSummary> {
    let mut merged = KubeConfigSummary::default();
    let mut seen_clusters = BTreeSet::new();
    let mut seen_contexts = BTreeSet::new();
    let mut seen_users = BTreeSet::new();
    let mut loaded_any = false;

    for path in paths {
        if !path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
        let summary = parse_kubeconfig_yaml_with_patterns(&raw, extra_prod_patterns)?;
        loaded_any = true;

        if merged.current_context.is_none() && summary.current_context.is_some() {
            merged.current_context = summary.current_context;
        }
        for cluster in summary.clusters {
            if seen_clusters.insert(cluster.name.clone()) {
                merged.clusters.push(cluster);
            }
        }
        for ctx in summary.contexts {
            if seen_contexts.insert(ctx.name.clone()) {
                merged.contexts.push(ctx);
            }
        }
        for user in summary.users {
            if seen_users.insert(user.clone()) {
                merged.users.push(user);
            }
        }
    }

    if !loaded_any {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "No readable kubeconfig files found in configured paths",
        ));
    }
    Ok(merged)
}

/// Loads and parses a single kubeconfig YAML/JSON file from disk.
pub fn load_kubeconfig_file(path: &Path) -> DcResult<KubeConfigSummary> {
    if !path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "kubeconfig file does not exist",
            path,
        ));
    }
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    parse_kubeconfig_yaml(&raw)
}

/// Parses a kubeconfig YAML or JSON document using default production context detection rules.
pub fn parse_kubeconfig_yaml(raw: &str) -> DcResult<KubeConfigSummary> {
    parse_kubeconfig_yaml_with_patterns(raw, &[])
}

/// Parses a kubeconfig YAML (block/flow/anchors) or JSON document using `yaml_serde`,
/// discarding all embedded credentials/keys/certificates.
pub fn parse_kubeconfig_yaml_with_patterns(
    raw: &str,
    extra_prod_patterns: &[String],
) -> DcResult<KubeConfigSummary> {
    let stripped_bom = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    if stripped_bom.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "kubeconfig YAML is empty",
        ));
    }

    let doc: RawKubeConfig = yaml_serde::from_str(stripped_bom).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid kubeconfig YAML/JSON document: {err}"),
        )
    })?;

    let has_header = doc.api_version.is_some()
        || doc.kind.is_some()
        || doc.current_context.is_some()
        || !doc.clusters.is_empty()
        || !doc.contexts.is_empty()
        || !doc.users.is_empty();
    if !has_header {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Input does not look like a valid kubeconfig YAML document",
        ));
    }

    let mut summary = KubeConfigSummary {
        current_context: doc
            .current_context
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        clusters: Vec::new(),
        contexts: Vec::new(),
        users: Vec::new(),
    };

    for entry in doc.clusters {
        let name = entry.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let server = entry
            .cluster
            .map(|c| c.server.trim().to_string())
            .unwrap_or_default();
        summary.clusters.push(KubeClusterEntry { name, server });
    }

    for entry in doc.contexts {
        let name = entry.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let spec = entry.context.unwrap_or(RawContextSpec {
            cluster: String::new(),
            namespace: String::new(),
            user: String::new(),
        });
        let cluster = spec.cluster.trim().to_string();
        let namespace = {
            let ns = spec.namespace.trim();
            if ns.is_empty() {
                "default".to_string()
            } else {
                ns.to_string()
            }
        };
        let user = spec.user.trim().to_string();
        let is_production = is_production_context(&name, &cluster, extra_prod_patterns);
        summary.contexts.push(KubeContextInfo {
            name,
            cluster,
            namespace,
            user,
            is_production,
        });
    }

    for entry in doc.users {
        let name = entry.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        // Validate non-secret auth/exec info is parsed without exposing credentials.
        let _exec_hint = entry
            .user
            .as_ref()
            .and_then(|u| u.exec.as_ref())
            .map(|e| e.command.as_str());
        let _provider_hint = entry
            .user
            .as_ref()
            .and_then(|u| u.auth_provider.as_ref())
            .map(|p| p.name.as_str());
        summary.users.push(name);
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const SAMPLE_KUBECONFIG: &str = r#"
apiVersion: v1
kind: Config
current-context: dev-local
clusters:
- cluster:
    certificate-authority-data: LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0t
    server: https://127.0.0.1:6443
  name: local-kind
- name: eks-prod-eu
  cluster:
    server: https://prod.eu.k8s.acme.internal
contexts:
- context:
    cluster: local-kind
    namespace: app-dev
    user: dev-user
  name: dev-local
- name: acme-production-eu
  context:
    cluster: eks-prod-eu
    user: prod-admin
- context:
    cluster: delivery-staging
    namespace: staging
    user: staging-user
  name: delivery-staging
users:
- name: dev-user
  user:
    token: synthetic-kube-token-never-expose
- user:
    client-certificate-data: SECRET_CERT_DATA
    client-key-data: SECRET_KEY_DATA
    exec:
      apiVersion: client.authentication.k8s.io/v1beta1
      command: aws
      args: ["eks", "get-token"]
  name: prod-admin
"#;

    #[test]
    fn parses_kubeconfig_flags_production_and_omits_credentials() {
        let summary = parse_kubeconfig_yaml(SAMPLE_KUBECONFIG).expect("parse kubeconfig");
        assert_eq!(summary.current_context.as_deref(), Some("dev-local"));
        assert_eq!(summary.clusters.len(), 2);
        assert_eq!(summary.clusters[0].name, "local-kind");
        assert_eq!(summary.clusters[0].server, "https://127.0.0.1:6443");
        assert_eq!(summary.clusters[1].name, "eks-prod-eu");

        assert_eq!(summary.contexts.len(), 3);
        assert_eq!(summary.contexts[0].name, "dev-local");
        assert_eq!(summary.contexts[0].namespace, "app-dev");
        assert!(!summary.contexts[0].is_production);

        assert_eq!(summary.contexts[1].name, "acme-production-eu");
        assert_eq!(summary.contexts[1].namespace, "default");
        assert!(summary.contexts[1].is_production);

        // "delivery-staging" must NOT falsely match "live".
        assert_eq!(summary.contexts[2].name, "delivery-staging");
        assert!(!summary.contexts[2].is_production);

        assert_eq!(summary.users, vec!["dev-user", "prod-admin"]);

        let serialized = serde_json::to_string(&summary).expect("serialize kubeconfig summary");
        assert!(!serialized.contains("synthetic-kube-token-never-expose"));
        assert!(!serialized.contains("SECRET_KEY_DATA"));
        assert!(!serialized.contains("SECRET_CERT_DATA"));
    }

    #[test]
    fn parses_json_and_flow_style_yaml_kubeconfig() {
        let json_kubeconfig = r#"{
            "apiVersion": "v1",
            "kind": "Config",
            "current-context": "flow-dev",
            "clusters": [{"name": "c1", "cluster": {"server": "https://10.0.0.1:6443"}}],
            "contexts": [{"name": "flow-dev", "context": {"cluster": "c1", "namespace": "team-a", "user": "u1"}}],
            "users": [{"name": "u1", "user": {"auth-provider": {"name": "oidc"}, "token": "TOP_SECRET"}}]
        }"#;
        let parsed = parse_kubeconfig_yaml(json_kubeconfig).expect("parse json kubeconfig");
        assert_eq!(parsed.current_context.as_deref(), Some("flow-dev"));
        assert_eq!(parsed.contexts.len(), 1);
        assert_eq!(parsed.contexts[0].namespace, "team-a");
        assert!(
            !serde_json::to_string(&parsed)
                .unwrap()
                .contains("TOP_SECRET")
        );
    }

    #[test]
    fn merges_multiple_kubeconfig_files_with_first_file_precedence() {
        let dir = TempDir::new().expect("tempdir");
        let first = dir.path().join("first.yaml");
        let second = dir.path().join("second.yaml");

        std::fs::write(
            &first,
            r#"
apiVersion: v1
kind: Config
current-context: ctx-a
clusters:
  - name: shared-cluster
    cluster: { server: "https://first.internal:6443" }
contexts:
  - name: ctx-a
    context: { cluster: shared-cluster, namespace: ns-a, user: user-a }
users:
  - name: user-a
    user: { token: "secret-1" }
"#,
        )
        .expect("write first");

        std::fs::write(
            &second,
            r#"
apiVersion: v1
kind: Config
current-context: ctx-b
clusters:
  - name: shared-cluster
    cluster: { server: "https://second.internal:6443" }
  - name: prod-cluster
    cluster: { server: "https://prod.internal:6443" }
contexts:
  - name: ctx-b
    context: { cluster: prod-cluster, namespace: production, user: user-b }
users:
  - name: user-b
    user: { token: "secret-2" }
"#,
        )
        .expect("write second");

        let merged = load_merged_kubeconfig(&[first, second], &[]).expect("merge kubeconfigs");
        assert_eq!(merged.current_context.as_deref(), Some("ctx-a"));
        assert_eq!(merged.clusters.len(), 2);
        // First file wins on duplicate cluster name!
        assert_eq!(merged.clusters[0].server, "https://first.internal:6443");
        assert_eq!(merged.contexts.len(), 2);
        assert!(merged.contexts[1].is_production);
        assert_eq!(merged.users, vec!["user-a", "user-b"]);
    }

    #[test]
    fn supports_custom_production_patterns_and_file_loading() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("config");
        std::fs::write(
            &path,
            "apiVersion: v1\nkind: Config\ncurrent-context: customer-canary\ncontexts:\n  - name: customer-canary\n    context:\n      cluster: eu-west\n      user: ops\n",
        )
        .expect("write kubeconfig");

        let from_file = load_kubeconfig_file(&path).expect("load kubeconfig");
        assert!(!from_file.contexts[0].is_production);

        let raw = std::fs::read_to_string(&path).expect("read kubeconfig");
        let custom = parse_kubeconfig_yaml_with_patterns(&raw, &["canary".to_string()])
            .expect("parse with custom pattern");
        assert!(custom.contexts[0].is_production);
    }

    #[test]
    fn rejects_empty_or_invalid_kubeconfig() {
        let empty_err = parse_kubeconfig_yaml("   \n").expect_err("empty should fail");
        assert_eq!(empty_err.code, DcErrorCode::InvalidInput);

        let junk_err = parse_kubeconfig_yaml("not a kubeconfig document").expect_err("junk fails");
        assert_eq!(junk_err.code, DcErrorCode::InvalidInput);
    }
}
