//! Unified `dc-extension.toml` / `dc-extension.json` parser, validator, per-workspace disable
//! state, and single install/update/uninstall pipeline (`crates/dc-ext`).

use crate::host_manager::ExtensionHostManager;
use crate::language_packs::{
    LANGUAGE_PACK_MANIFEST_FILE, install_language_pack_extension, uninstall_language_pack_extension,
};
use crate::manifest_ext::{
    BinaryDownloadSpec, EXTENSION_TOML_MANIFEST_FILE_NAME, UnifiedExtensionInstallResult,
};
use crate::marketplace::{compute_sha256_hex, verify_package_sha256};
use crate::models::{
    DEFAULT_PROFILE_ID, EXTENSION_MANIFEST_FILE_NAME, ExtensionManifest, ExtensionPermission,
    ExtensionRegistryState, ExtensionSource, ExtensionValidationIssue, InstalledExtension,
    ValidationSeverity,
};
use crate::net_security::is_valid_declared_network_host;
use crate::open_vsx::extract_vsix_safely;
use crate::process_sandbox::validate_extension_process_program;
use crate::registry::{
    builtin_extensions, is_extension_enabled, is_valid_extension_id, is_validation_passing,
    load_registry_state, save_registry_state, validate_manifest,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, canonical_display_path,
    resolve_confined_path,
};
use dc_editor_core::{
    LanguagePackManifest, LanguagePackSource, validate_language_pack_test_runner,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_COPY_DEPTH: usize = 12;

fn is_safe_rel(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return false;
    }
    for comp in path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    true
}

fn is_valid_sha256_hex(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parses either `dc-extension.toml` (preferred) or `dc-extension.json` from `dir`.
pub fn load_unified_manifest_from_dir(dir: &Path) -> DcResult<(ExtensionManifest, PathBuf)> {
    let toml_path = dir.join(EXTENSION_TOML_MANIFEST_FILE_NAME);
    if toml_path.is_file() {
        let raw =
            fs::read_to_string(&toml_path).map_err(|err| DcError::from_io(err, &toml_path))?;
        let manifest: ExtensionManifest = toml::from_str(&raw).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid {EXTENSION_TOML_MANIFEST_FILE_NAME}: {err}"),
                &toml_path,
            )
        })?;
        return Ok((manifest, toml_path));
    }

    let json_path = dir.join(EXTENSION_MANIFEST_FILE_NAME);
    if json_path.is_file() {
        let raw =
            fs::read_to_string(&json_path).map_err(|err| DcError::from_io(err, &json_path))?;
        let manifest: ExtensionManifest = serde_json::from_str(&raw).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid {EXTENSION_MANIFEST_FILE_NAME}: {err}"),
                &json_path,
            )
        })?;
        return Ok((manifest, json_path));
    }

    Err(DcError::with_path(
        DcErrorCode::NotFound,
        format!(
            "Missing {EXTENSION_TOML_MANIFEST_FILE_NAME} or {EXTENSION_MANIFEST_FILE_NAME} in extension directory"
        ),
        dir,
    ))
}

/// Validates all unified Prompt 027 manifest fields (WASM, language packs, DAP adapters,
/// test runners, ACP agents, network hosts, allowed processes, chat providers, binary downloads)
/// on top of base [`validate_manifest`].
pub fn validate_unified_manifest(manifest: &ExtensionManifest) -> Vec<ExtensionValidationIssue> {
    let mut issues = validate_manifest(manifest);
    let ext_id = if manifest.id.trim().is_empty() {
        "<missing-id>".to_string()
    } else {
        manifest.id.clone()
    };
    let perms: BTreeSet<ExtensionPermission> = manifest.permissions.iter().copied().collect();

    if let Some(ref wasm) = manifest.wasm {
        if !perms.contains(&ExtensionPermission::WasmExecution) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "missingPermission".to_string(),
                message: "Declaring a [wasm] entrypoint requires the 'wasmExecution' permission"
                    .to_string(),
                field: Some("permissions".to_string()),
            });
        }
        if !is_safe_rel(&wasm.entry) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "unsafePath".to_string(),
                message: format!("wasm.entry '{}' must be a safe relative path", wasm.entry),
                field: Some("wasm.entry".to_string()),
            });
        }
        if let Some(ref sha) = wasm.sha256
            && !is_valid_sha256_hex(sha)
        {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "invalidSha256".to_string(),
                message: "wasm.sha256 must be a 64-character hex digest".to_string(),
                field: Some("wasm.sha256".to_string()),
            });
        }
    }

    if !manifest.allowed_network_hosts.is_empty() {
        if !perms.contains(&ExtensionPermission::Network) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "missingPermission".to_string(),
                message: "Declaring 'allowedNetworkHosts' requires the 'network' permission"
                    .to_string(),
                field: Some("permissions".to_string()),
            });
        }
        for host in &manifest.allowed_network_hosts {
            if !is_valid_declared_network_host(host) {
                issues.push(ExtensionValidationIssue {
                    extension_id: ext_id.clone(),
                    severity: ValidationSeverity::Error,
                    code: "invalidNetworkHost".to_string(),
                    message: format!(
                        "allowedNetworkHosts entry '{host}' must be a valid bare hostname without wildcards or schemes"
                    ),
                    field: Some("allowedNetworkHosts".to_string()),
                });
            }
        }
    }

    if !manifest.allowed_processes.is_empty() {
        if !perms.contains(&ExtensionPermission::ProcessSpawn) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "missingPermission".to_string(),
                message: "Declaring 'allowedProcesses' requires the 'processSpawn' permission"
                    .to_string(),
                field: Some("permissions".to_string()),
            });
        }
        for program in &manifest.allowed_processes {
            if let Err(err) = validate_extension_process_program(program) {
                issues.push(ExtensionValidationIssue {
                    extension_id: ext_id.clone(),
                    severity: ValidationSeverity::Error,
                    code: "unsafeProcessProgram".to_string(),
                    message: err.message,
                    field: Some("allowedProcesses".to_string()),
                });
            }
        }
    }

    for lsp in &manifest.contributes.language_servers {
        if let Some(ref dl) = lsp.download {
            validate_binary_download_spec(
                &ext_id,
                "contributes.languageServers",
                &lsp.id,
                dl,
                &mut issues,
            );
        }
    }

    if !manifest.contributes.debug_adapters.is_empty()
        && !perms.contains(&ExtensionPermission::DebugAdapter)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message: "Contributing 'debugAdapters' requires the 'debugAdapter' permission"
                .to_string(),
            field: Some("permissions".to_string()),
        });
    }
    for dap in &manifest.contributes.debug_adapters {
        if dap.id.trim().is_empty() || dap.command.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: format!(
                    "Debug adapter '{}' requires non-empty id and command",
                    dap.id
                ),
                field: Some("contributes.debugAdapters".to_string()),
            });
        }
        if let Some(ref dl) = dap.download {
            validate_binary_download_spec(
                &ext_id,
                "contributes.debugAdapters",
                &dap.id,
                dl,
                &mut issues,
            );
        }
    }

    if !manifest.contributes.test_runners.is_empty()
        && !perms.contains(&ExtensionPermission::TestRunner)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message: "Contributing 'testRunners' requires the 'testRunner' permission".to_string(),
            field: Some("permissions".to_string()),
        });
    }
    for runner in &manifest.contributes.test_runners {
        if let Err(msg) = validate_language_pack_test_runner(runner) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "unsafeTestRunner".to_string(),
                message: msg,
                field: Some("contributes.testRunners".to_string()),
            });
        }
    }

    if !manifest.contributes.acp_agents.is_empty()
        && !perms.contains(&ExtensionPermission::AcpAgent)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message: "Contributing 'acpAgents' requires the 'acpAgent' permission".to_string(),
            field: Some("permissions".to_string()),
        });
    }
    for agent in &manifest.contributes.acp_agents {
        if agent.id.trim().is_empty() || agent.command.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: format!("ACP agent '{}' requires non-empty id and command", agent.id),
                field: Some("contributes.acpAgents".to_string()),
            });
        }
    }

    if (!manifest.contributes.chat_slash_commands.is_empty()
        || !manifest.contributes.chat_context_providers.is_empty())
        && !perms.contains(&ExtensionPermission::ChatProvider)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message:
                "Contributing chat slash commands or context providers requires 'chatProvider'"
                    .to_string(),
            field: Some("permissions".to_string()),
        });
    }

    for pack in &manifest.contributes.language_packs {
        if !crate::language_packs::is_valid_language_pack_id(&pack.id) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: format!("Invalid language pack id '{}'", pack.id),
                field: Some("contributes.languagePacks".to_string()),
            });
        }
        if let Some(ref wp) = pack.grammar.wasm_path
            && !is_safe_rel(wp)
        {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "unsafePath".to_string(),
                message: format!(
                    "Language pack '{}' wasmPath '{wp}' must be a safe relative path",
                    pack.id
                ),
                field: Some("contributes.languagePacks".to_string()),
            });
        }
    }

    issues
}

fn validate_binary_download_spec(
    ext_id: &str,
    field: &str,
    item_id: &str,
    dl: &BinaryDownloadSpec,
    issues: &mut Vec<ExtensionValidationIssue>,
) {
    let check_entry = |url: &str, sha: &str, issues: &mut Vec<ExtensionValidationIssue>| {
        if !url.trim().starts_with("https://") {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafeDownloadUrl".to_string(),
                message: format!(
                    "Binary download URL for '{item_id}' must use https:// (got '{url}')"
                ),
                field: Some(field.to_string()),
            });
        }
        if !is_valid_sha256_hex(sha) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidSha256".to_string(),
                message: format!(
                    "Binary download for '{item_id}' requires a 64-character hex SHA-256 checksum"
                ),
                field: Some(field.to_string()),
            });
        }
    };

    if let Some(ref url) = dl.url {
        let sha = dl.sha256.as_deref().unwrap_or("");
        check_entry(url, sha, issues);
    }
    for plat in &dl.platforms {
        check_entry(&plat.url, &plat.sha256, issues);
    }
    for host in &dl.allowed_redirect_hosts {
        if !is_valid_declared_network_host(host) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidNetworkHost".to_string(),
                message: format!(
                    "Binary download allowedRedirectHosts entry '{host}' for '{item_id}' must be a valid bare hostname"
                ),
                field: Some(field.to_string()),
            });
        }
    }
}

pub use crate::archive_extract::preview_unified_extension_source;

/// Returns true if an extension manifest declares executable code, external servers/adapters,
/// or process-spawning capabilities that MUST stay disabled in Restricted Mode.
pub fn manifest_requires_workspace_trust(manifest: &ExtensionManifest) -> bool {
    if manifest.wasm.is_some()
        || !manifest.contributes.language_servers.is_empty()
        || !manifest.contributes.debug_adapters.is_empty()
        || !manifest.contributes.mcp_servers.is_empty()
        || !manifest.contributes.acp_agents.is_empty()
        || !manifest.contributes.test_runners.is_empty()
    {
        return true;
    }
    manifest.permissions.iter().any(|p| {
        matches!(
            p,
            ExtensionPermission::WasmExecution
                | ExtensionPermission::SpawnLanguageServer
                | ExtensionPermission::DebugAdapter
                | ExtensionPermission::McpServer
                | ExtensionPermission::AcpAgent
                | ExtensionPermission::TestRunner
                | ExtensionPermission::ProcessSpawn
        )
    })
}

/// Returns extension IDs disabled specifically for `workspace_root` using the canonical workspace key.
pub fn workspace_disabled_extension_ids(
    config_dir: &Path,
    workspace_root: &Path,
) -> DcResult<Vec<String>> {
    let state = load_registry_state(config_dir)?;
    let key = canonical_display_path(workspace_root);
    Ok(state
        .disabled_by_workspace
        .get(&key)
        .cloned()
        .unwrap_or_default())
}

/// Loads a single unified extension directory (`dc-extension.toml` or `dc-extension.json`).
pub fn load_unified_extension_from_dir(
    dir: &Path,
    source: ExtensionSource,
    enabled: bool,
) -> InstalledExtension {
    let dir_str = dir.to_string_lossy().into_owned();
    let (manifest, _) = match load_unified_manifest_from_dir(dir) {
        Ok(ok) => ok,
        Err(_) => {
            return crate::registry::load_extension_from_dir(dir, source, enabled);
        }
    };

    let issues = validate_unified_manifest(&manifest);
    let valid = is_validation_passing(&issues);
    let readme_markdown = manifest
        .readme_path
        .as_deref()
        .filter(|p| is_safe_rel(p))
        .map(|p| dir.join(p))
        .filter(|p| p.is_file())
        .or_else(|| {
            let fallback = dir.join("README.md");
            fallback.is_file().then_some(fallback)
        })
        .and_then(|p| fs::read_to_string(p).ok());

    InstalledExtension {
        manifest,
        source,
        enabled: enabled && valid,
        install_dir: Some(dir_str),
        readme_markdown,
        issues,
        valid,
    }
}

/// Returns true if `extension_id` is enabled for `profile_id` AND not disabled for `workspace_root`.
pub fn is_extension_enabled_for_workspace(
    state: &ExtensionRegistryState,
    profile_id: &str,
    workspace_root: Option<&Path>,
    extension_id: &str,
) -> bool {
    if !is_extension_enabled(state, profile_id, extension_id) {
        return false;
    }
    if let Some(ws) = workspace_root {
        let key = canonical_display_path(ws);
        if let Some(disabled) = state.disabled_by_workspace.get(&key)
            && disabled.iter().any(|id| id == extension_id)
        {
            return false;
        }
    }
    true
}

/// Disables or re-enables an extension specifically for `workspace_root` (project-scoped override).
pub fn set_extension_workspace_disabled(
    config_dir: &Path,
    workspace_root: &Path,
    extension_id: &str,
    disabled: bool,
) -> DcResult<ExtensionRegistryState> {
    if !is_valid_extension_id(extension_id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid extension id '{extension_id}'"),
        ));
    }
    let mut state = load_registry_state(config_dir)?;
    let key = canonical_display_path(workspace_root);
    let entry = state.disabled_by_workspace.entry(key).or_default();
    if disabled {
        if !entry.iter().any(|id| id == extension_id) {
            entry.push(extension_id.to_string());
            entry.sort();
        }
    } else {
        entry.retain(|id| id != extension_id);
    }
    let saved = save_registry_state(config_dir, state)?;
    Ok(saved)
}

/// Discovers built-in, global (`<config_dir>/extensions`), and workspace extensions
/// (`.dc/extensions`, `.dev-commander/extensions`), supporting both `dc-extension.toml` and
/// `dc-extension.json`, applying profile + per-project disable state and Restricted Mode rules.
pub fn discover_extensions_unified(
    config_dir: &Path,
    workspace_root: Option<&Path>,
    profile_id: Option<&str>,
    workspace_trusted: bool,
) -> DcResult<Vec<InstalledExtension>> {
    let state = load_registry_state(config_dir)?;
    let profile = profile_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PROFILE_ID);

    let mut seen_ids = BTreeSet::new();
    let mut result = Vec::new();

    for mut ext in builtin_extensions() {
        ext.enabled = ext.valid
            && is_extension_enabled_for_workspace(
                &state,
                profile,
                workspace_root,
                &ext.manifest.id,
            );
        seen_ids.insert(ext.manifest.id.clone());
        result.push(ext);
    }

    let global_dir = config_dir.join("extensions");
    scan_ext_root(
        &global_dir,
        ExtensionSource::Global,
        &state,
        profile,
        workspace_root,
        workspace_trusted,
        &mut seen_ids,
        &mut result,
    );

    if let Some(ws) = workspace_root {
        for sub in [
            ws.join(".dc").join("extensions"),
            ws.join(".dev-commander").join("extensions"),
        ] {
            scan_ext_root(
                &sub,
                ExtensionSource::Workspace,
                &state,
                profile,
                workspace_root,
                workspace_trusted,
                &mut seen_ids,
                &mut result,
            );
        }
    }

    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn scan_ext_root(
    root: &Path,
    source: ExtensionSource,
    state: &ExtensionRegistryState,
    profile: &str,
    workspace_root: Option<&Path>,
    workspace_trusted: bool,
    seen_ids: &mut BTreeSet<String>,
    out: &mut Vec<InstalledExtension>,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    !n.starts_with('.')
                        && n != "language-packs"
                        && n != "data"
                        && n != "binaries"
                        && n != ".staging"
                })
        })
        .collect();
    dirs.sort();

    for dir in dirs {
        if !dir.join(EXTENSION_TOML_MANIFEST_FILE_NAME).is_file()
            && !dir.join(EXTENSION_MANIFEST_FILE_NAME).is_file()
        {
            continue;
        }
        let mut ext = load_unified_extension_from_dir(&dir, source, true);
        if seen_ids.contains(&ext.manifest.id) {
            ext.valid = false;
            ext.enabled = false;
            ext.issues.push(ExtensionValidationIssue {
                extension_id: ext.manifest.id.clone(),
                severity: ValidationSeverity::Error,
                code: "duplicateExtensionId".to_string(),
                message: format!("Duplicate extension id '{}'", ext.manifest.id),
                field: Some("id".to_string()),
            });
            out.push(ext);
            continue;
        }
        seen_ids.insert(ext.manifest.id.clone());

        let base_enabled = ext.valid
            && is_extension_enabled_for_workspace(state, profile, workspace_root, &ext.manifest.id);

        // Fail-closed in Restricted Mode: never enable workspace extensions, WASM extensions,
        // or global extensions declaring executable/server/process contributions or permissions.
        let blocked_by_restricted = !workspace_trusted
            && (source == ExtensionSource::Workspace
                || manifest_requires_workspace_trust(&ext.manifest));
        ext.enabled = base_enabled && !blocked_by_restricted;
        out.push(ext);
    }
}

/// Unified installation pipeline accepting a local extension directory OR a `.dc-ext` / `.zip` archive.
pub fn install_unified_extension(
    config_dir: &Path,
    source_path: &Path,
    confirmed: bool,
    workspace_trusted: bool,
    approved_permissions: &[ExtensionPermission],
) -> DcResult<UnifiedExtensionInstallResult> {
    if !workspace_trusted {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Installing extensions is blocked in Restricted Mode (untrusted workspace)",
        ));
    }
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Installing an extension requires explicit user confirmation",
        ));
    }
    if !source_path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Extension source path does not exist",
            source_path,
        ));
    }

    let global_root = config_dir.join("extensions");
    fs::create_dir_all(&global_root).map_err(|err| DcError::from_io(err, &global_root))?;
    let staging_parent = global_root.join(".staging");
    fs::create_dir_all(&staging_parent).map_err(|err| DcError::from_io(err, &staging_parent))?;

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staging_dir = staging_parent.join(format!("ext-{nonce}"));

    let stage_sha = if source_path.is_dir() {
        copy_dir_no_symlinks(source_path, source_path, &staging_dir, 0)?;
        compute_dir_manifest_sha256(&staging_dir)?
    } else {
        let bytes = fs::read(source_path).map_err(|err| DcError::from_io(err, source_path))?;
        let digest = compute_sha256_hex(&bytes);
        if let Err(err) = extract_vsix_safely(&bytes, &staging_dir) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
        digest
    };

    let (manifest, _) = match load_unified_manifest_from_dir(&staging_dir) {
        Ok(ok) => ok,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let issues = validate_unified_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let _ = fs::remove_dir_all(&staging_dir);
        let summary = issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .map(|i| i.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Extension manifest validation failed: {summary}"),
        ));
    }

    // Verify all declared permissions were explicitly approved by the user.
    let approved_set: BTreeSet<ExtensionPermission> =
        approved_permissions.iter().copied().collect();
    let missing_perms: Vec<ExtensionPermission> = manifest
        .permissions
        .iter()
        .copied()
        .filter(|p| !approved_set.contains(p))
        .collect();
    if !missing_perms.is_empty() {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Installation of '{}' requires explicit approval for permissions: {:?}",
                manifest.id, missing_perms
            ),
        ));
    }

    // Verify WASM binary presence & optional SHA-256 before moving into place.
    if let Some(ref wasm_spec) = manifest.wasm {
        let wasm_file = resolve_confined_path(&staging_dir, &staging_dir.join(&wasm_spec.entry));
        match wasm_file {
            Ok(p) if p.is_file() => {
                let bytes = fs::read(&p).map_err(|err| DcError::from_io(err, &p))?;
                if let Some(ref expected) = wasm_spec.sha256
                    && let Err(err) = verify_package_sha256(&bytes, expected)
                {
                    let _ = fs::remove_dir_all(&staging_dir);
                    return Err(err);
                }
            }
            _ => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(DcError::new(
                    DcErrorCode::NotFound,
                    format!(
                        "WASM binary '{}' not found in extension package",
                        wasm_spec.entry
                    ),
                ));
            }
        }
    }

    let target_dir = global_root.join(&manifest.id);
    if target_dir.exists() {
        fs::remove_dir_all(&target_dir).map_err(|err| DcError::from_io(err, &target_dir))?;
    }
    fs::rename(&staging_dir, &target_dir).map_err(|err| {
        let _ = fs::remove_dir_all(&staging_dir);
        DcError::from_io(err, &target_dir)
    })?;

    // Sync any bundled Prompt 019 language packs cleanly into `dc-editor-core`.
    let mut installed_language_pack_ids = Vec::new();
    for pack in &manifest.contributes.language_packs {
        let lp_manifest = LanguagePackManifest {
            id: pack.id.clone(),
            name: pack.name.clone(),
            version: manifest.version.clone(),
            license: manifest.license.clone(),
            upstream: manifest.publisher.clone(),
            file_associations: pack.file_associations.clone(),
            grammar: pack.grammar.clone(),
            queries: pack.queries.clone(),
            editor_config: pack.editor_config.clone(),
            lsp_server_ids: pack.lsp_server_ids.clone(),
            test_runners: manifest.contributes.test_runners.clone(),
            source: LanguagePackSource::Extension,
            enabled: true,
        };
        let lp_manifest_path = target_dir.join(LANGUAGE_PACK_MANIFEST_FILE);
        atomic_write_json(&lp_manifest_path, &lp_manifest)?;
        let res = install_language_pack_extension(config_dir, &target_dir, true)?;
        installed_language_pack_ids.push(res.pack_id);
    }

    let extension = load_unified_extension_from_dir(&target_dir, ExtensionSource::Global, true);
    Ok(UnifiedExtensionInstallResult {
        extension,
        sha256: stage_sha,
        approved_permissions: manifest.permissions,
        installed_language_pack_ids,
        vsix_report: None,
    })
}

/// Uninstalls an extension completely: unloads WASM host instance, removes bundled language packs,
/// removes disk folder, and cleans up profile & workspace state.
pub fn uninstall_unified_extension(
    config_dir: &Path,
    extension_id: &str,
    host_manager: Option<&ExtensionHostManager>,
) -> DcResult<bool> {
    if !is_valid_extension_id(extension_id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid extension id '{extension_id}'"),
        ));
    }
    if extension_id == crate::registry::SAMPLE_LANGUAGE_PACK_ID {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Built-in extension '{extension_id}' cannot be uninstalled"),
        ));
    }

    if let Some(host) = host_manager {
        let _ = host.unload_extension(extension_id);
    }

    let global_dir = config_dir.join("extensions");
    let ext_dir = global_dir.join(extension_id);
    if ext_dir.is_dir()
        && let Ok((manifest, _)) = load_unified_manifest_from_dir(&ext_dir)
    {
        for pack in &manifest.contributes.language_packs {
            let _ = uninstall_language_pack_extension(config_dir, &pack.id);
        }
    }

    let existed = if ext_dir.exists() {
        let confined = resolve_confined_path(&global_dir, &ext_dir)?;
        fs::remove_dir_all(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        true
    } else {
        false
    };

    let data_dir = global_dir.join("data").join(extension_id);
    if data_dir.exists() {
        let _ = fs::remove_dir_all(&data_dir);
    }

    let mut state = load_registry_state(config_dir)?;
    for list in state.disabled_by_profile.values_mut() {
        list.retain(|id| id != extension_id);
    }
    for list in state.enabled_by_profile.values_mut() {
        list.retain(|id| id != extension_id);
    }
    for list in state.disabled_by_workspace.values_mut() {
        list.retain(|id| id != extension_id);
    }
    save_registry_state(config_dir, state)?;
    Ok(existed)
}

fn copy_dir_no_symlinks(src_root: &Path, src: &Path, dst: &Path, depth: usize) -> DcResult<()> {
    if depth > MAX_COPY_DEPTH {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Extension directory nesting exceeds depth limit",
        ));
    }
    fs::create_dir_all(dst).map_err(|err| DcError::from_io(err, dst))?;
    let entries = fs::read_dir(src).map_err(|err| DcError::from_io(err, src))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|err| DcError::from_io(err, src))?;
        let name = entry.file_name();
        if name.to_str().is_some_and(|n| n == "target" || n == ".git") {
            continue;
        }
        let path = entry.path();
        let ft = entry
            .file_type()
            .map_err(|err| DcError::from_io(err, &path))?;
        if ft.is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Symlinks are not permitted inside installable extension packages",
                &path,
            ));
        }
        let confined = resolve_confined_path(src_root, &path)?;
        let target = dst.join(name);
        if ft.is_dir() {
            copy_dir_no_symlinks(src_root, &confined, &target, depth + 1)?;
        } else if ft.is_file() {
            fs::copy(&confined, &target).map_err(|err| DcError::from_io(err, &target))?;
        }
    }
    Ok(())
}

fn compute_dir_manifest_sha256(dir: &Path) -> DcResult<String> {
    let (_, manifest_path) = load_unified_manifest_from_dir(dir)?;
    let bytes = fs::read(&manifest_path).map_err(|err| DcError::from_io(err, &manifest_path))?;
    Ok(compute_sha256_hex(&bytes))
}
