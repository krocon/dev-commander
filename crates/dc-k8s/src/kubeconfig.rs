//! Pure-Rust kubeconfig YAML parser (zero external YAML dependencies).
//!
//! Security invariant: authentication credentials (`token`, `password`,
//! `client-key-data`, `client-certificate-data`, `certificate-authority-data`)
//! are intentionally discarded during parsing and never retained in memory.

use crate::models::{KubeClusterEntry, KubeConfigSummary, KubeContextInfo};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    TopLevel,
    Clusters,
    Contexts,
    Users,
    Ignored,
}

#[derive(Debug, Clone, Default)]
struct PendingCluster {
    name: String,
    server: String,
}

#[derive(Debug, Clone, Default)]
struct PendingContext {
    name: String,
    cluster: String,
    namespace: String,
    user: String,
}

#[derive(Debug, Clone, Default)]
struct PendingUser {
    name: String,
}

/// Returns the default kubeconfig path from `$KUBECONFIG` (first entry) or `~/.kube/config`.
pub fn default_kubeconfig_path() -> Option<PathBuf> {
    if let Some(env_val) = std::env::var_os("KUBECONFIG") {
        let raw = env_val.to_string_lossy();
        if let Some(first) = first_kubeconfig_env_entry(&raw) {
            return Some(PathBuf::from(first));
        }
    }
    home_dir().map(|home| home.join(".kube").join("config"))
}

#[cfg(windows)]
fn first_kubeconfig_env_entry(raw: &str) -> Option<&str> {
    raw.split(';').map(str::trim).find(|s| !s.is_empty())
}

#[cfg(not(windows))]
fn first_kubeconfig_env_entry(raw: &str) -> Option<&str> {
    raw.split(':').map(str::trim).find(|s| !s.is_empty())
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

/// Loads and parses a kubeconfig YAML file from disk.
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

/// Parses a kubeconfig YAML document using default production context detection rules.
pub fn parse_kubeconfig_yaml(raw: &str) -> DcResult<KubeConfigSummary> {
    parse_kubeconfig_yaml_with_patterns(raw, &[])
}

/// Parses a kubeconfig YAML document with optional custom production context patterns.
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

    let mut summary = KubeConfigSummary::default();
    let mut section = Section::TopLevel;
    let mut recognized_header = false;
    let mut list_indent: Option<usize> = None;
    let mut nested_indent: Option<usize> = None;

    let mut pending_cluster: Option<PendingCluster> = None;
    let mut pending_context: Option<PendingContext> = None;
    let mut pending_user: Option<PendingUser> = None;

    for raw_line in stripped_bom.lines() {
        let without_comment = strip_yaml_comment(raw_line);
        if without_comment.trim().is_empty() || without_comment.trim() == "---" {
            continue;
        }

        let indent = leading_spaces(without_comment);
        let trimmed = without_comment.trim();

        // Top-level mapping keys at column 0.
        if indent == 0 && !trimmed.starts_with('-') {
            flush_pending(
                &mut summary,
                &mut pending_cluster,
                &mut pending_context,
                &mut pending_user,
                extra_prod_patterns,
            );
            list_indent = None;
            nested_indent = None;

            if let Some((key, val)) = split_yaml_kv(trimmed) {
                match key {
                    "apiVersion" | "kind" | "preferences" => {
                        recognized_header = true;
                        section = Section::Ignored;
                    }
                    "current-context" => {
                        recognized_header = true;
                        let cleaned = unquote_yaml_scalar(val);
                        summary.current_context = (!cleaned.is_empty()).then_some(cleaned);
                        section = Section::TopLevel;
                    }
                    "clusters" => {
                        recognized_header = true;
                        section = if val == "[]" {
                            Section::TopLevel
                        } else {
                            Section::Clusters
                        };
                    }
                    "contexts" => {
                        recognized_header = true;
                        section = if val == "[]" {
                            Section::TopLevel
                        } else {
                            Section::Contexts
                        };
                    }
                    "users" => {
                        recognized_header = true;
                        section = if val == "[]" {
                            Section::TopLevel
                        } else {
                            Section::Users
                        };
                    }
                    _ => {
                        section = Section::Ignored;
                    }
                }
            }
            continue;
        }

        if matches!(section, Section::TopLevel | Section::Ignored) {
            continue;
        }

        // Start of a new list item in clusters / contexts / users.
        if let Some(after_dash) = strip_list_dash(trimmed)
            && list_indent.is_none_or(|base| indent <= base)
        {
            flush_pending(
                &mut summary,
                &mut pending_cluster,
                &mut pending_context,
                &mut pending_user,
                extra_prod_patterns,
            );
            list_indent = Some(indent);
            nested_indent = None;

            match section {
                Section::Clusters => pending_cluster = Some(PendingCluster::default()),
                Section::Contexts => pending_context = Some(PendingContext::default()),
                Section::Users => pending_user = Some(PendingUser::default()),
                Section::TopLevel | Section::Ignored => {}
            }

            let inline_kv = after_dash.trim();
            if !inline_kv.is_empty()
                && let Some((key, val)) = split_yaml_kv(inline_kv)
            {
                apply_item_field(
                    section,
                    key,
                    val,
                    false,
                    &mut nested_indent,
                    indent + 2,
                    &mut pending_cluster,
                    &mut pending_context,
                    &mut pending_user,
                );
            }
            continue;
        }

        // Indented field within the active list item or its nested map.
        if let Some((key, val)) = split_yaml_kv(trimmed) {
            let in_nested = nested_indent.is_some_and(|ni| indent >= ni);
            if !in_nested {
                nested_indent = None;
            }
            apply_item_field(
                section,
                key,
                val,
                in_nested,
                &mut nested_indent,
                indent,
                &mut pending_cluster,
                &mut pending_context,
                &mut pending_user,
            );
        }
    }

    flush_pending(
        &mut summary,
        &mut pending_cluster,
        &mut pending_context,
        &mut pending_user,
        extra_prod_patterns,
    );

    if !recognized_header
        && summary.contexts.is_empty()
        && summary.clusters.is_empty()
        && summary.users.is_empty()
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Input does not look like a valid kubeconfig YAML document",
        ));
    }

    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
fn apply_item_field(
    section: Section,
    key: &str,
    val: &str,
    in_nested: bool,
    nested_indent: &mut Option<usize>,
    current_indent: usize,
    pending_cluster: &mut Option<PendingCluster>,
    pending_context: &mut Option<PendingContext>,
    pending_user: &mut Option<PendingUser>,
) {
    let scalar = unquote_yaml_scalar(val);
    match section {
        Section::Clusters => {
            if let Some(cluster) = pending_cluster.as_mut() {
                if !in_nested && key == "name" {
                    cluster.name = scalar;
                } else if !in_nested && key == "cluster" {
                    *nested_indent = Some(current_indent + 1);
                } else if in_nested && key == "server" {
                    cluster.server = scalar;
                }
            }
        }
        Section::Contexts => {
            if let Some(ctx) = pending_context.as_mut() {
                if !in_nested && key == "name" {
                    ctx.name = scalar;
                } else if !in_nested && key == "context" {
                    *nested_indent = Some(current_indent + 1);
                } else if in_nested {
                    match key {
                        "cluster" => ctx.cluster = scalar,
                        "namespace" => ctx.namespace = scalar,
                        "user" => ctx.user = scalar,
                        _ => {}
                    }
                }
            }
        }
        Section::Users => {
            if let Some(user) = pending_user.as_mut() {
                if !in_nested && key == "name" {
                    user.name = scalar;
                } else if !in_nested && key == "user" {
                    // Enter nested user block solely to discard all secret/credential keys.
                    *nested_indent = Some(current_indent + 1);
                }
            }
        }
        Section::TopLevel | Section::Ignored => {}
    }
}

fn flush_pending(
    summary: &mut KubeConfigSummary,
    pending_cluster: &mut Option<PendingCluster>,
    pending_context: &mut Option<PendingContext>,
    pending_user: &mut Option<PendingUser>,
    extra_prod_patterns: &[String],
) {
    if let Some(cluster) = pending_cluster.take()
        && !cluster.name.is_empty()
    {
        summary.clusters.push(KubeClusterEntry {
            name: cluster.name,
            server: cluster.server,
        });
    }
    if let Some(ctx) = pending_context.take()
        && !ctx.name.is_empty()
    {
        let namespace = if ctx.namespace.is_empty() {
            "default".to_string()
        } else {
            ctx.namespace
        };
        let is_production = is_production_context(&ctx.name, &ctx.cluster, extra_prod_patterns);
        summary.contexts.push(KubeContextInfo {
            name: ctx.name,
            cluster: ctx.cluster,
            namespace,
            user: ctx.user,
            is_production,
        });
    }
    if let Some(user) = pending_user.take()
        && !user.name.is_empty()
    {
        summary.users.push(user.name);
    }
}

fn leading_spaces(line: &str) -> usize {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 2 } else { 1 })
        .sum()
}

fn strip_list_dash(trimmed: &str) -> Option<&str> {
    if trimmed == "-" {
        Some("")
    } else {
        trimmed.strip_prefix("- ")
    }
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_ws = true;

    for (idx, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                prev_ws = false;
            }
            '"' if !in_single => {
                in_double = !in_double;
                prev_ws = false;
            }
            '#' if !in_single && !in_double && prev_ws => return &line[..idx],
            c => prev_ws = c.is_whitespace(),
        }
    }
    line
}

fn split_yaml_kv(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once(':')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some((key, rest.trim()))
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "null" || trimmed == "~" {
        return String::new();
    }
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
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
