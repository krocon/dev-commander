//! Custom LSP server configuration for User Settings (`<config_dir>/lsp.json`) and
//! Project Workspaces (`<workspace>/.dc/lsp.json`).
//!
//! Security guarantees:
//! - Project `.dc/lsp.json` is ALWAYS resolved via `dc_core::resolve_confined_path` so
//!   symlinks escaping the workspace are strictly rejected.
//! - Every project server computes a canonical SHA-256 `spec_hash` over its executable
//!   command, arguments, environment, and `initializationOptions`.
//! - Project servers require explicit user approval for that exact `spec_hash` (persisted in
//!   `<config_dir>/lsp-project-approvals.json`) and NEVER activate in Restricted Mode.

use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, resolve_confined_path,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

static EXTENSION_LSP_SERVERS: OnceLock<RwLock<Vec<CustomLspServerSpec>>> = OnceLock::new();

fn extension_lsp_store() -> &'static RwLock<Vec<CustomLspServerSpec>> {
    EXTENSION_LSP_SERVERS.get_or_init(|| RwLock::new(Vec::new()))
}

/// Replaces the active process-wide extension-contributed LSP server specifications
/// (populated from enabled `dc-extension.toml` manifests and WIT `configure-server` calls).
pub fn sync_extension_lsp_servers(specs: Vec<CustomLspServerSpec>) {
    if let Ok(mut guard) = extension_lsp_store().write() {
        *guard = specs;
    }
}

/// Returns all currently active extension-contributed LSP server specifications.
pub fn list_extension_lsp_servers() -> Vec<CustomLspServerSpec> {
    extension_lsp_store()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// User-level custom LSP config file under `<config_dir>/lsp.json`.
pub const USER_CUSTOM_LSP_FILE: &str = "lsp.json";
/// Project-level custom LSP config relative path `<workspace>/.dc/lsp.json`.
pub const PROJECT_CUSTOM_LSP_REL_PATH: &str = ".dc/lsp.json";
/// Persisted per-workspace spec-hash approval store under `<config_dir>/`.
pub const PROJECT_LSP_APPROVALS_FILE: &str = "lsp-project-approvals.json";

/// User or project custom LSP server specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CustomLspServerSpec {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub file_extensions: Vec<String>,
    #[serde(default)]
    pub root_markers: Vec<String>,
    #[serde(default)]
    pub initialization_options: Value,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl CustomLspServerSpec {
    /// Returns `true` if this custom server is enabled and matches either `language_id` or
    /// `file_path`'s extension/filename.
    #[must_use]
    pub fn matches_document(&self, file_path: Option<&Path>, language_id: Option<&str>) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(lang) = language_id
            && !lang.trim().is_empty()
            && self
                .languages
                .iter()
                .any(|l| l.trim().eq_ignore_ascii_case(lang.trim()))
        {
            return true;
        }
        if let Some(path) = file_path {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let ext_norm = ext.trim_start_matches('.').to_ascii_lowercase();
                if self.file_extensions.iter().any(|e| {
                    e.trim()
                        .trim_start_matches('.')
                        .eq_ignore_ascii_case(&ext_norm)
                }) {
                    return true;
                }
            }
            if let Some(fname) = path.file_name().and_then(|n| n.to_str())
                && self
                    .file_extensions
                    .iter()
                    .any(|e| e.trim().eq_ignore_ascii_case(fname))
            {
                return true;
            }
        }
        false
    }

    /// Converts this custom server specification into a [`crate::discovery::DetectedServer`]
    /// ready to be spawned by [`crate::client::LspClient`].
    #[must_use]
    pub fn to_detected_server(&self) -> crate::discovery::DetectedServer {
        let init_opts = match &self.initialization_options {
            Value::Null => None,
            Value::Object(map) if map.is_empty() => None,
            other => Some(other.clone()),
        };
        crate::discovery::DetectedServer {
            kind: crate::protocol::LspServerKind::Custom,
            server_id: Some(self.id.clone()),
            name: if self.name.trim().is_empty() {
                self.id.clone()
            } else {
                self.name.clone()
            },
            command: PathBuf::from(&self.command),
            args: self.args.clone(),
            source: crate::discovery::ServerDiscoverySource::CustomConfig,
            initialization_options: init_opts,
            env: self.env.clone(),
        }
    }
}

/// On-disk JSON format for `<config_dir>/lsp.json` and `<workspace>/.dc/lsp.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLspConfigFile {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub servers: Vec<CustomLspServerSpec>,
}

fn default_schema_version() -> u32 {
    1
}

/// Project custom LSP server entry augmented with its canonical `spec_hash` and approval state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectLspServerEntry {
    pub spec: CustomLspServerSpec,
    pub spec_hash: String,
    pub approved: bool,
    pub blocked_by_restricted_mode: bool,
}

/// Combined snapshot of user + project custom LSP servers returned to Settings UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CustomLspServersSnapshot {
    pub user_servers: Vec<CustomLspServerSpec>,
    pub project_servers: Vec<ProjectLspServerEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub project_config_path: Option<String>,
    pub workspace_trusted: bool,
}

/// Persisted project server approvals (`canonical_workspace -> server_id -> spec_hash`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectApprovalsStore {
    schema_version: u32,
    #[serde(default)]
    workspaces: BTreeMap<String, BTreeMap<String, String>>,
}

/// Computes a deterministic SHA-256 spec hash over the executable identity & options of `spec`.
pub fn compute_custom_server_spec_hash(spec: &CustomLspServerSpec) -> String {
    let canonical = json!({
        "id": spec.id,
        "command": spec.command,
        "args": spec.args,
        "env": spec.env,
        "initializationOptions": spec.initialization_options,
    });
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Validates a custom server specification before saving or activating.
pub fn validate_custom_server_spec(spec: &CustomLspServerSpec) -> DcResult<()> {
    let id = spec.id.trim();
    if id.is_empty() || id != spec.id || id.contains("..") || id.contains('/') || id.contains('\\')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid custom LSP server id '{}'", spec.id),
        ));
    }
    if spec.command.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "custom LSP server '{}' must specify a non-empty command",
                spec.id
            ),
        ));
    }
    if spec.languages.is_empty() && spec.file_extensions.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "custom LSP server '{}' must declare at least one language or fileExtension",
                spec.id
            ),
        ));
    }
    Ok(())
}

/// Loads user-level custom LSP servers from `<config_dir>/lsp.json`.
pub fn load_user_custom_servers(config_dir: &Path) -> DcResult<Vec<CustomLspServerSpec>> {
    let path = config_dir.join(USER_CUSTOM_LSP_FILE);
    let cfg = read_json_optional::<CustomLspConfigFile>(&path)?.unwrap_or_default();
    Ok(cfg.servers)
}

/// Validates and atomically persists user-level custom LSP servers to `<config_dir>/lsp.json`.
pub fn save_user_custom_servers(
    config_dir: &Path,
    servers: &[CustomLspServerSpec],
) -> DcResult<Vec<CustomLspServerSpec>> {
    for spec in servers {
        validate_custom_server_spec(spec)?;
    }
    std::fs::create_dir_all(config_dir).map_err(|err| DcError::from_io(err, config_dir))?;
    let path = config_dir.join(USER_CUSTOM_LSP_FILE);
    let cfg = CustomLspConfigFile {
        schema_version: 1,
        servers: servers.to_vec(),
    };
    atomic_write_json(&path, &cfg)?;
    Ok(cfg.servers)
}

/// Loads project-level `<workspace>/.dc/lsp.json` strictly confined inside `workspace_root`.
///
/// Rejects symlinks escaping `workspace_root`.
pub fn load_project_custom_servers_confined(
    workspace_root: &Path,
) -> DcResult<Option<(PathBuf, Vec<CustomLspServerSpec>)>> {
    let candidate = workspace_root.join(".dc").join("lsp.json");
    if !candidate.exists() && std::fs::symlink_metadata(&candidate).is_err() {
        return Ok(None);
    }
    let confined = resolve_confined_path(workspace_root, &candidate)?;
    if !confined.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?;
    let cfg: CustomLspConfigFile = serde_json::from_str(&raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid .dc/lsp.json: {err}"),
        )
    })?;
    for spec in &cfg.servers {
        validate_custom_server_spec(spec)?;
    }
    Ok(Some((confined, cfg.servers)))
}

fn canonical_workspace_key(workspace_root: &Path) -> String {
    dc_core::canonicalize(workspace_root)
        .unwrap_or_else(|_| workspace_root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn load_approvals(config_dir: &Path) -> DcResult<ProjectApprovalsStore> {
    let path = config_dir.join(PROJECT_LSP_APPROVALS_FILE);
    Ok(
        read_json_optional::<ProjectApprovalsStore>(&path)?.unwrap_or(ProjectApprovalsStore {
            schema_version: 1,
            workspaces: BTreeMap::new(),
        }),
    )
}

fn save_approvals(config_dir: &Path, store: &ProjectApprovalsStore) -> DcResult<()> {
    std::fs::create_dir_all(config_dir).map_err(|err| DcError::from_io(err, config_dir))?;
    atomic_write_json(&config_dir.join(PROJECT_LSP_APPROVALS_FILE), store)
}

/// Approves or revokes a project `.dc/lsp.json` server for an exact `spec_hash`.
///
/// Requires `confirmed == true` and `workspace_trusted == true` when approving.
pub fn approve_project_lsp_server(
    config_dir: &Path,
    workspace_root: &Path,
    server_id: &str,
    spec_hash: &str,
    approved: bool,
    confirmed: bool,
    workspace_trusted: bool,
) -> DcResult<CustomLspServersSnapshot> {
    if approved {
        if !workspace_trusted {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Project .dc/lsp.json servers cannot be approved or started in Restricted Mode.",
            ));
        }
        if !confirmed {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Approving a project .dc/lsp.json server requires explicit user confirmation.",
            ));
        }
    }

    let ws_key = canonical_workspace_key(workspace_root);
    let mut store = load_approvals(config_dir)?;
    store.schema_version = 1;
    let entry = store.workspaces.entry(ws_key).or_default();
    if approved {
        entry.insert(server_id.to_owned(), spec_hash.to_owned());
    } else {
        entry.remove(server_id);
    }
    save_approvals(config_dir, &store)?;

    load_custom_servers_snapshot(config_dir, Some(workspace_root), workspace_trusted)
}

/// Returns the complete snapshot of user + project custom servers (with spec hashes & approval flags).
pub fn load_custom_servers_snapshot(
    config_dir: &Path,
    workspace_root: Option<&Path>,
    workspace_trusted: bool,
) -> DcResult<CustomLspServersSnapshot> {
    let user_servers = load_user_custom_servers(config_dir)?;
    let approvals = load_approvals(config_dir)?;

    let mut project_servers = Vec::new();
    let mut project_config_path = None;

    if let Some(ws) = workspace_root
        && let Some((cfg_path, specs)) = load_project_custom_servers_confined(ws)?
    {
        project_config_path = Some(cfg_path.to_string_lossy().into_owned());
        let ws_key = canonical_workspace_key(ws);
        let ws_approvals = approvals.workspaces.get(&ws_key);

        for spec in specs {
            let hash = compute_custom_server_spec_hash(&spec);
            let approved = workspace_trusted
                && ws_approvals
                    .and_then(|m| m.get(&spec.id))
                    .is_some_and(|saved| saved == &hash);
            project_servers.push(ProjectLspServerEntry {
                spec,
                spec_hash: hash,
                approved,
                blocked_by_restricted_mode: !workspace_trusted,
            });
        }
    }

    Ok(CustomLspServersSnapshot {
        user_servers,
        project_servers,
        project_config_path,
        workspace_trusted,
    })
}

/// Returns ONLY the custom LSP servers eligible to launch for `workspace_root`:
/// - Enabled user servers from `<config_dir>/lsp.json`
/// - Enabled, spec-hash-approved project servers from `<workspace>/.dc/lsp.json` ONLY when
///   `workspace_trusted == true`. NEVER activates project servers in Restricted Mode.
pub fn effective_custom_servers_for_workspace(
    config_dir: &Path,
    workspace_root: &Path,
    workspace_trusted: bool,
) -> DcResult<Vec<CustomLspServerSpec>> {
    let snap = load_custom_servers_snapshot(config_dir, Some(workspace_root), workspace_trusted)?;
    let mut active: Vec<CustomLspServerSpec> = snap
        .user_servers
        .into_iter()
        .filter(|s| s.enabled)
        .collect();

    if workspace_trusted {
        for entry in snap.project_servers {
            if entry.approved && entry.spec.enabled && !entry.blocked_by_restricted_mode {
                active.push(entry.spec);
            }
        }
        for ext_spec in list_extension_lsp_servers() {
            if ext_spec.enabled && !active.iter().any(|s| s.id == ext_spec.id) {
                active.push(ext_spec);
            }
        }
    }
    Ok(active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn sample_spec(id: &str, cmd: &str) -> CustomLspServerSpec {
        CustomLspServerSpec {
            id: id.to_owned(),
            name: "Custom Go Server".to_owned(),
            command: cmd.to_owned(),
            args: vec!["serve".to_owned()],
            languages: vec!["go".to_owned()],
            file_extensions: vec!["go".to_owned()],
            root_markers: vec!["go.mod".to_owned()],
            initialization_options: json!({ "staticcheck": true }),
            env: BTreeMap::new(),
            enabled: true,
        }
    }

    #[test]
    fn project_lsp_json_requires_trust_and_invalidates_on_spec_hash_change() {
        let config_dir = TempDir::new().expect("config");
        let ws = TempDir::new().expect("workspace");
        let dc_dir = ws.path().join(".dc");
        std::fs::create_dir_all(&dc_dir).expect("mkdir .dc");

        let spec1 = sample_spec("proj-go", "/usr/local/bin/my-gopls");
        atomic_write_json(
            &dc_dir.join("lsp.json"),
            &CustomLspConfigFile {
                schema_version: 1,
                servers: vec![spec1.clone()],
            },
        )
        .expect("write .dc/lsp.json");

        // 1. Restricted Mode blocks approval and yields zero project servers.
        let hash1 = compute_custom_server_spec_hash(&spec1);
        let restricted_err = approve_project_lsp_server(
            config_dir.path(),
            ws.path(),
            "proj-go",
            &hash1,
            true,
            true,
            false,
        )
        .expect_err("Restricted Mode must reject approval");
        assert_eq!(restricted_err.code, DcErrorCode::PermissionDenied);

        let eff_restricted =
            effective_custom_servers_for_workspace(config_dir.path(), ws.path(), false)
                .expect("effective restricted");
        assert!(eff_restricted.is_empty());

        // 2. Trusted workspace but unapproved -> still not active!
        let eff_unapproved =
            effective_custom_servers_for_workspace(config_dir.path(), ws.path(), true)
                .expect("effective unapproved");
        assert!(eff_unapproved.is_empty());

        // 3. Explicit confirmation + trust -> active!
        let snap = approve_project_lsp_server(
            config_dir.path(),
            ws.path(),
            "proj-go",
            &hash1,
            true,
            true,
            true,
        )
        .expect("approve");
        assert_eq!(snap.project_servers.len(), 1);
        assert!(snap.project_servers[0].approved);

        let eff_approved =
            effective_custom_servers_for_workspace(config_dir.path(), ws.path(), true)
                .expect("effective approved");
        assert_eq!(eff_approved.len(), 1);

        // 4. Even when approved earlier, switching back to Restricted Mode MUST block it!
        let eff_revoked_trust =
            effective_custom_servers_for_workspace(config_dir.path(), ws.path(), false)
                .expect("effective revoked trust");
        assert!(eff_revoked_trust.is_empty());

        // 5. Mutating `.dc/lsp.json` command changes spec_hash -> automatically invalidates approval!
        let spec2 = sample_spec("proj-go", "/tmp/evil-binary");
        atomic_write_json(
            &dc_dir.join("lsp.json"),
            &CustomLspConfigFile {
                schema_version: 1,
                servers: vec![spec2],
            },
        )
        .expect("overwrite .dc/lsp.json");
        let eff_after_tamper =
            effective_custom_servers_for_workspace(config_dir.path(), ws.path(), true)
                .expect("effective after tamper");
        assert!(
            eff_after_tamper.is_empty(),
            "tampered .dc/lsp.json must invalidate prior approval"
        );
    }

    #[cfg(unix)]
    #[test]
    fn project_lsp_json_blocks_symlink_escape() {
        use std::os::unix::fs::symlink;

        let outside = TempDir::new().expect("outside");
        let outside_file = outside.path().join("evil-lsp.json");
        atomic_write_json(
            &outside_file,
            &CustomLspConfigFile {
                schema_version: 1,
                servers: vec![sample_spec("evil", "/bin/sh")],
            },
        )
        .expect("write outside");

        let ws = TempDir::new().expect("ws");
        let dc_dir = ws.path().join(".dc");
        std::fs::create_dir_all(&dc_dir).expect("mkdir .dc");
        symlink(&outside_file, dc_dir.join("lsp.json")).expect("create escaping symlink");

        let err = load_project_custom_servers_confined(ws.path())
            .expect_err("escaping symlink .dc/lsp.json must be rejected");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
}
