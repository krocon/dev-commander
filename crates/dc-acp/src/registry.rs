//! ACP Agent Registry: built-in agents with real PATH/executable detection,
//! JetBrains/Zed-compatible `acp.json` project & user configuration, and
//! optional HTTPS-only public ACP Registry fetching.

use crate::models::{
    AcpAgentDescriptor, AcpAgentSource, AcpCustomAgentSpec, AcpDefaultMcpSettings,
    AcpRegistrySettings, DEFAULT_PUBLIC_ACP_REGISTRY_URL,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, resolve_confined_path,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

static EXTENSION_ACP_AGENTS: OnceLock<RwLock<Vec<AcpAgentDescriptor>>> = OnceLock::new();

fn extension_acp_store() -> &'static RwLock<Vec<AcpAgentDescriptor>> {
    EXTENSION_ACP_AGENTS.get_or_init(|| RwLock::new(Vec::new()))
}

/// Replaces the active process-wide extension-contributed ACP agent descriptors (trusted mode only).
pub fn sync_extension_acp_agents(agents: Vec<AcpAgentDescriptor>) {
    if let Ok(mut guard) = extension_acp_store().write() {
        *guard = agents;
    }
}

/// Returns all currently active extension-contributed ACP agent descriptors.
pub fn list_extension_acp_agents() -> Vec<AcpAgentDescriptor> {
    extension_acp_store()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Filename stored in `<app_config_dir>/acp.json` and `<workspace_root>/.dc/acp.json`.
pub const ACP_CONFIG_FILE_NAME: &str = "acp.json";
const MAX_REGISTRY_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const REGISTRY_HTTP_TIMEOUT_SECS: u64 = 15;

/// JetBrains/Zed-compatible `acp.json` file schema.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AcpJsonFile {
    #[serde(default)]
    default_mcp_settings: Option<AcpDefaultMcpSettings>,
    #[serde(default)]
    registry: Option<AcpJsonRegistrySection>,
    #[serde(default)]
    agent_servers: BTreeMap<String, AcpCustomAgentSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AcpJsonRegistrySection {
    #[serde(default)]
    public_registry_enabled: bool,
    #[serde(default = "default_url")]
    registry_url: String,
}

fn default_url() -> String {
    DEFAULT_PUBLIC_ACP_REGISTRY_URL.to_string()
}

/// Loads user-level ACP registry settings from `<config_dir>/acp.json`.
pub fn load_user_registry_settings(config_dir: &Path) -> DcResult<AcpRegistrySettings> {
    let target = config_dir.join(ACP_CONFIG_FILE_NAME);
    let parsed: Option<AcpJsonFile> = read_json_optional(&target)?;
    let Some(doc) = parsed else {
        return Ok(AcpRegistrySettings::default());
    };
    let (enabled, url) = match doc.registry {
        Some(reg) => (
            reg.public_registry_enabled,
            if reg.registry_url.trim().is_empty() {
                DEFAULT_PUBLIC_ACP_REGISTRY_URL.to_string()
            } else {
                reg.registry_url
            },
        ),
        None => (false, DEFAULT_PUBLIC_ACP_REGISTRY_URL.to_string()),
    };
    Ok(AcpRegistrySettings {
        public_registry_enabled: enabled,
        registry_url: url,
        default_mcp_settings: doc.default_mcp_settings.unwrap_or_default(),
        agent_servers: doc.agent_servers,
    })
}

/// Validates and atomically saves user-level ACP registry settings to `<config_dir>/acp.json`.
pub fn save_user_registry_settings(
    config_dir: &Path,
    settings: &AcpRegistrySettings,
) -> DcResult<AcpRegistrySettings> {
    validate_registry_settings(settings)?;
    let file_doc = AcpJsonFile {
        default_mcp_settings: Some(settings.default_mcp_settings.clone()),
        registry: Some(AcpJsonRegistrySection {
            public_registry_enabled: settings.public_registry_enabled,
            registry_url: settings.registry_url.trim().to_string(),
        }),
        agent_servers: settings.agent_servers.clone(),
    };
    let target = config_dir.join(ACP_CONFIG_FILE_NAME);
    atomic_write_json(&target, &file_doc)?;
    Ok(settings.clone())
}

/// Validates registry URL (HTTPS-only) and custom agent definitions.
pub fn validate_registry_settings(settings: &AcpRegistrySettings) -> DcResult<()> {
    let url = settings.registry_url.trim();
    if !url.is_empty() {
        validate_https_registry_url(url)?;
    }
    for (name, spec) in &settings.agent_servers {
        if name.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "ACP agent name in agent_servers must not be empty",
            ));
        }
        if spec.command.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("ACP agent `{name}` command must not be empty"),
            ));
        }
    }
    Ok(())
}

/// Enforces strict HTTPS-only URLs for the public/enterprise ACP registry.
pub fn validate_https_registry_url(raw_url: &str) -> DcResult<Url> {
    let trimmed = raw_url.trim();
    let parsed = Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid ACP registry URL `{trimmed}`: {err}"),
        )
    })?;
    if parsed.scheme() != "https" {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "ACP registry URL must use https:// (got `{}://`)",
                parsed.scheme()
            ),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "ACP registry URL must include a host",
        ));
    }
    Ok(parsed)
}

/// Loads project-local custom ACP agents from `<workspace_root>/.dc/acp.json`,
/// enforcing workspace path confinement so symlinked configs cannot escape the workspace.
pub fn load_project_agents(
    workspace_root: &Path,
) -> DcResult<BTreeMap<String, AcpCustomAgentSpec>> {
    let raw_target = workspace_root.join(".dc").join(ACP_CONFIG_FILE_NAME);
    if !raw_target.exists() && raw_target.symlink_metadata().is_err() {
        return Ok(BTreeMap::new());
    }
    let confined = resolve_confined_path(
        workspace_root,
        Path::new(".dc").join(ACP_CONFIG_FILE_NAME).as_path(),
    )?;
    if !confined.is_file() {
        return Ok(BTreeMap::new());
    }
    let parsed: Option<AcpJsonFile> = read_json_optional(&confined)?;
    Ok(parsed.map(|doc| doc.agent_servers).unwrap_or_default())
}

/// Lists all built-in, user-configured, and project-configured ACP agents with
/// live executable/PATH detection.
pub fn discover_agents(
    config_dir: &Path,
    workspace_root: Option<&Path>,
) -> DcResult<Vec<AcpAgentDescriptor>> {
    discover_agents_with_trust(config_dir, workspace_root, true)
}

/// Trust-aware variant of [`discover_agents`]: only includes extension-contributed ACP agents
/// when `workspace_trusted` is `true` (fail-closed in Restricted Mode).
pub fn discover_agents_with_trust(
    config_dir: &Path,
    workspace_root: Option<&Path>,
    workspace_trusted: bool,
) -> DcResult<Vec<AcpAgentDescriptor>> {
    let mut out = Vec::new();

    // 1. Project-local `.dc/acp.json` agents first (highest visibility for workspace configs)
    if let Some(root) = workspace_root {
        let project_agents = load_project_agents(root)?;
        for (name, spec) in project_agents {
            let id = format!("project:{}", slugify_id(&name));
            out.push(descriptor_from_custom(
                id,
                name,
                spec,
                AcpAgentSource::ProjectConfig,
                true,
                Some(root),
            ));
        }
    }

    // 2. User-configured `<app_config_dir>/acp.json` agents
    let user_settings = load_user_registry_settings(config_dir)?;
    for (name, spec) in user_settings.agent_servers {
        let id = format!("user:{}", slugify_id(&name));
        out.push(descriptor_from_custom(
            id,
            name,
            spec,
            AcpAgentSource::UserConfig,
            true,
            workspace_root,
        ));
    }

    // 3. Extension-contributed ACP agents (trusted mode only)
    if workspace_trusted {
        for ext_agent in list_extension_acp_agents() {
            if !out.iter().any(|a| a.id == ext_agent.id) {
                out.push(ext_agent);
            }
        }
    }

    // 4. Built-in curated ACP agents with verified start commands
    out.extend(detect_builtin_agents());

    Ok(out)
}

/// Detects the curated set of widely used ACP-capable coding agents on the local machine.
pub fn detect_builtin_agents() -> Vec<AcpAgentDescriptor> {
    let npx_path = find_executable_in_path("npx");
    let has_npx = npx_path.is_some();

    let claude_acp_bin = find_executable_in_path("claude-agent-acp")
        .or_else(|| find_executable_in_path("claude-code-acp"));
    let claude_cli_bin = find_executable_in_path("claude");
    let (claude_cmd, claude_args, claude_installed, claude_available, claude_resolved) =
        if let Some(bin) = claude_acp_bin {
            (
                bin.to_string_lossy().into_owned(),
                Vec::new(),
                true,
                true,
                Some(bin.to_string_lossy().into_owned()),
            )
        } else if let Some(npx) = npx_path.as_ref() {
            (
                npx.to_string_lossy().into_owned(),
                vec![
                    "-y".to_string(),
                    "@agentclientprotocol/claude-agent-acp".to_string(),
                ],
                claude_cli_bin.is_some(),
                true,
                Some(npx.to_string_lossy().into_owned()),
            )
        } else {
            (
                "npx".to_string(),
                vec![
                    "-y".to_string(),
                    "@agentclientprotocol/claude-agent-acp".to_string(),
                ],
                claude_cli_bin.is_some(),
                false,
                None,
            )
        };

    let codex_acp_bin = find_executable_in_path("codex-acp");
    let codex_cli_bin = find_executable_in_path("codex");
    let (codex_cmd, codex_args, codex_installed, codex_available, codex_resolved) =
        if let Some(bin) = codex_acp_bin {
            (
                bin.to_string_lossy().into_owned(),
                Vec::new(),
                true,
                true,
                Some(bin.to_string_lossy().into_owned()),
            )
        } else if let Some(npx) = npx_path.as_ref() {
            (
                npx.to_string_lossy().into_owned(),
                vec![
                    "-y".to_string(),
                    "@agentclientprotocol/codex-acp".to_string(),
                ],
                codex_cli_bin.is_some(),
                true,
                Some(npx.to_string_lossy().into_owned()),
            )
        } else {
            (
                "npx".to_string(),
                vec![
                    "-y".to_string(),
                    "@agentclientprotocol/codex-acp".to_string(),
                ],
                codex_cli_bin.is_some(),
                false,
                None,
            )
        };

    let gemini_bin = find_executable_in_path("gemini");
    let opencode_bin = find_executable_in_path("opencode");
    let goose_bin = find_executable_in_path("goose");
    let copilot_bin = find_executable_in_path("copilot");

    vec![
        AcpAgentDescriptor {
            id: "claude-code".to_string(),
            name: "Claude Code (ACP)".to_string(),
            description: "Anthropic Claude Code via official ACP adapter (@agentclientprotocol/claude-agent-acp).".to_string(),
            version: None,
            source: AcpAgentSource::Builtin,
            command: claude_cmd,
            args: claude_args,
            env: BTreeMap::new(),
            installed: claude_installed,
            available: claude_available,
            resolved_binary: claude_resolved,
            install_hint: "npm install -g @agentclientprotocol/claude-agent-acp (or run via npx with Node.js)".to_string(),
            homepage: Some("https://github.com/agentclientprotocol/claude-agent-acp".to_string()),
            requires_runtime: Some("npx".to_string()),
            runtime_available: has_npx,
            requires_workspace_trust: true,
        },
        AcpAgentDescriptor {
            id: "codex".to_string(),
            name: "Codex CLI (ACP)".to_string(),
            description: "OpenAI Codex via official ACP adapter (@agentclientprotocol/codex-acp).".to_string(),
            version: None,
            source: AcpAgentSource::Builtin,
            command: codex_cmd,
            args: codex_args,
            env: BTreeMap::new(),
            installed: codex_installed,
            available: codex_available,
            resolved_binary: codex_resolved,
            install_hint: "npm install -g @agentclientprotocol/codex-acp (or run via npx with Node.js)".to_string(),
            homepage: Some("https://github.com/agentclientprotocol/codex-acp".to_string()),
            requires_runtime: Some("npx".to_string()),
            runtime_available: has_npx,
            requires_workspace_trust: true,
        },
        AcpAgentDescriptor {
            id: "gemini-cli".to_string(),
            name: "Gemini CLI (ACP)".to_string(),
            description: "Google Gemini CLI running natively in ACP mode (gemini --experimental-acp).".to_string(),
            version: None,
            source: AcpAgentSource::Builtin,
            command: gemini_bin
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "gemini".to_string()),
            args: vec!["--experimental-acp".to_string()],
            env: BTreeMap::new(),
            installed: gemini_bin.is_some(),
            available: gemini_bin.is_some(),
            resolved_binary: gemini_bin.map(|p| p.to_string_lossy().into_owned()),
            install_hint: "npm install -g @google/gemini-cli".to_string(),
            homepage: Some("https://github.com/google-gemini/gemini-cli".to_string()),
            requires_runtime: None,
            runtime_available: true,
            requires_workspace_trust: true,
        },
        AcpAgentDescriptor {
            id: "opencode".to_string(),
            name: "OpenCode (ACP)".to_string(),
            description: "OpenCode native ACP server (opencode acp).".to_string(),
            version: None,
            source: AcpAgentSource::Builtin,
            command: opencode_bin
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "opencode".to_string()),
            args: vec!["acp".to_string()],
            env: BTreeMap::new(),
            installed: opencode_bin.is_some(),
            available: opencode_bin.is_some(),
            resolved_binary: opencode_bin.map(|p| p.to_string_lossy().into_owned()),
            install_hint: "brew install opencode (or curl -fsSL https://opencode.ai/install | bash)".to_string(),
            homepage: Some("https://opencode.ai".to_string()),
            requires_runtime: None,
            runtime_available: true,
            requires_workspace_trust: true,
        },
        AcpAgentDescriptor {
            id: "goose".to_string(),
            name: "Goose (ACP)".to_string(),
            description: "Block Goose coding agent native ACP server (goose acp).".to_string(),
            version: None,
            source: AcpAgentSource::Builtin,
            command: goose_bin
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "goose".to_string()),
            args: vec!["acp".to_string()],
            env: BTreeMap::new(),
            installed: goose_bin.is_some(),
            available: goose_bin.is_some(),
            resolved_binary: goose_bin.map(|p| p.to_string_lossy().into_owned()),
            install_hint: "brew install block/tap/goose".to_string(),
            homepage: Some("https://block.github.io/goose/".to_string()),
            requires_runtime: None,
            runtime_available: true,
            requires_workspace_trust: true,
        },
        AcpAgentDescriptor {
            id: "copilot-cli".to_string(),
            name: "GitHub Copilot CLI (ACP)".to_string(),
            description: "GitHub Copilot CLI running in ACP stdio mode (copilot --acp --stdio).".to_string(),
            version: None,
            source: AcpAgentSource::Builtin,
            command: copilot_bin
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "copilot".to_string()),
            args: vec!["--acp".to_string(), "--stdio".to_string()],
            env: BTreeMap::new(),
            installed: copilot_bin.is_some(),
            available: copilot_bin.is_some(),
            resolved_binary: copilot_bin.map(|p| p.to_string_lossy().into_owned()),
            install_hint: "npm install -g @github/copilot".to_string(),
            homepage: Some("https://github.com/github/copilot-cli".to_string()),
            requires_runtime: None,
            runtime_available: true,
            requires_workspace_trust: true,
        },
    ]
}

fn descriptor_from_custom(
    id: String,
    name: String,
    spec: AcpCustomAgentSpec,
    source: AcpAgentSource,
    requires_workspace_trust: bool,
    workspace_root: Option<&Path>,
) -> AcpAgentDescriptor {
    let resolved = resolve_command_path_in_workspace(&spec.command, workspace_root);
    let installed = resolved.is_some();
    let effective_command = resolved
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| spec.command.clone());
    AcpAgentDescriptor {
        id,
        name: name.clone(),
        description: spec
            .description
            .unwrap_or_else(|| format!("Custom ACP agent `{name}` ({})", spec.command)),
        version: None,
        source,
        command: effective_command,
        args: spec.args,
        env: spec.env,
        installed,
        available: installed,
        resolved_binary: resolved.map(|p| p.to_string_lossy().into_owned()),
        install_hint: format!("Ensure `{}` is installed and executable.", spec.command),
        homepage: None,
        requires_runtime: None,
        runtime_available: true,
        requires_workspace_trust,
    }
}

fn slugify_id(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "custom".to_string()
    } else {
        slug
    }
}

#[derive(Debug, Deserialize)]
struct RemoteRegistryManifest {
    #[serde(default)]
    agents: Vec<RemoteRegistryAgent>,
}

#[derive(Debug, Deserialize)]
struct RemoteRegistryAgent {
    id: String,
    name: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    distribution: RemoteDistribution,
}

#[derive(Debug, Default, Deserialize)]
struct RemoteDistribution {
    #[serde(default)]
    npx: Option<RemotePackageDist>,
    #[serde(default)]
    uvx: Option<RemotePackageDist>,
}

#[derive(Debug, Deserialize)]
struct RemotePackageDist {
    package: String,
    #[serde(default)]
    args: Vec<String>,
}

/// Fetches and parses an HTTPS-only public or enterprise ACP registry manifest.
///
/// Rejects non-HTTPS initial URLs AND any non-HTTPS redirect target.
pub async fn fetch_public_registry(url: &str) -> DcResult<Vec<AcpAgentDescriptor>> {
    let validated = validate_https_registry_url(url)?;

    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many redirects while fetching ACP registry");
        }
        if attempt.url().scheme() != "https" {
            return attempt.error("ACP registry redirect to non-HTTPS URL blocked");
        }
        attempt.follow()
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REGISTRY_HTTP_TIMEOUT_SECS))
        .redirect(redirect_policy)
        .user_agent("dev-commander-acp/1.0")
        .build()
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("HTTP client error: {err}")))?;

    let response = client.get(validated).send().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to fetch ACP registry: {err}"),
        )
    })?;

    if !response.status().is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!("ACP registry returned HTTP {}", response.status()),
        ));
    }

    let bytes = read_bounded_response_body(response, MAX_REGISTRY_RESPONSE_BYTES).await?;
    parse_public_registry_json(&bytes)
}

/// Reads an HTTP response body incrementally with both a `Content-Length` pre-check and
/// streaming chunk size enforcement so oversized payloads cannot cause unbounded RAM allocation.
pub(crate) async fn read_bounded_response_body(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> DcResult<Vec<u8>> {
    if let Some(content_len) = response.content_length()
        && content_len > max_bytes as u64
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "ACP registry payload exceeds {} byte safety limit",
                max_bytes
            ),
        ));
    }
    let cap = response
        .content_length()
        .map(|l| (l as usize).min(max_bytes))
        .unwrap_or(16 * 1024);
    let mut buf = Vec::with_capacity(cap);
    while let Some(chunk) = response.chunk().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to stream ACP registry body: {err}"),
        )
    })? {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "ACP registry payload exceeds {} byte safety limit",
                    max_bytes
                ),
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Parses the official ACP Registry JSON format into [`AcpAgentDescriptor`] records.
pub fn parse_public_registry_json(bytes: &[u8]) -> DcResult<Vec<AcpAgentDescriptor>> {
    let manifest: RemoteRegistryManifest = serde_json::from_slice(bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid ACP registry JSON: {err}"),
        )
    })?;

    let npx_path = find_executable_in_path("npx");
    let uvx_path = find_executable_in_path("uvx");
    let mut out = Vec::new();

    for agent in manifest.agents {
        if let Some(npx) = agent.distribution.npx {
            let mut args = vec!["-y".to_string(), npx.package.clone()];
            args.extend(npx.args);
            let available = npx_path.is_some();
            out.push(AcpAgentDescriptor {
                id: format!("registry:{}", agent.id),
                name: agent.name,
                description: agent.description.unwrap_or_default(),
                version: agent.version,
                source: AcpAgentSource::RemoteRegistry,
                command: npx_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "npx".to_string()),
                args,
                env: BTreeMap::new(),
                installed: false,
                available,
                resolved_binary: npx_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                install_hint: format!("npx -y {}", npx.package),
                homepage: agent.repository,
                requires_runtime: Some("npx".to_string()),
                runtime_available: available,
                requires_workspace_trust: true,
            });
        } else if let Some(uvx) = agent.distribution.uvx {
            let mut args = vec![uvx.package.clone()];
            args.extend(uvx.args);
            let available = uvx_path.is_some();
            out.push(AcpAgentDescriptor {
                id: format!("registry:{}", agent.id),
                name: agent.name,
                description: agent.description.unwrap_or_default(),
                version: agent.version,
                source: AcpAgentSource::RemoteRegistry,
                command: uvx_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "uvx".to_string()),
                args,
                env: BTreeMap::new(),
                installed: false,
                available,
                resolved_binary: uvx_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                install_hint: format!("uvx {}", uvx.package),
                homepage: agent.repository,
                requires_runtime: Some("uvx".to_string()),
                runtime_available: available,
                requires_workspace_trust: true,
            });
        }
    }

    Ok(out)
}

/// Resolves either an explicit path or a bare command name on `PATH`.
pub fn resolve_command_path(command: &str) -> Option<PathBuf> {
    resolve_command_path_in_workspace(command, None)
}

/// Resolves an explicit command path (resolving relative paths containing `/` or `\`
/// against `workspace_root` when provided instead of the IDE process CWD) or a bare
/// command name on `PATH`.
pub fn resolve_command_path_in_workspace(
    command: &str,
    workspace_root: Option<&Path>,
) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = PathBuf::from(trimmed);
    if candidate.is_absolute() {
        return is_executable_file(&candidate).then_some(candidate);
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        let resolved = if let Some(root) = workspace_root {
            resolve_confined_path(root, &candidate).ok()?
        } else {
            candidate
        };
        return is_executable_file(&resolved).then_some(resolved);
    }
    find_executable_in_path(trimmed)
}

/// Finds an executable binary on `PATH` (verifying Unix executable mode bits).
pub fn find_executable_in_path(binary_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for candidate in platform_binary_candidates(&dir, binary_name) {
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(unix)]
fn platform_binary_candidates(dir: &Path, binary_name: &str) -> Vec<PathBuf> {
    vec![dir.join(binary_name)]
}

#[cfg(windows)]
fn platform_binary_candidates(dir: &Path, binary_name: &str) -> Vec<PathBuf> {
    let lower = binary_name.to_ascii_lowercase();
    if lower.ends_with(".exe") || lower.ends_with(".cmd") || lower.ends_with(".bat") {
        vec![dir.join(binary_name)]
    } else {
        vec![
            dir.join(format!("{binary_name}.exe")),
            dir.join(format!("{binary_name}.cmd")),
            dir.join(format!("{binary_name}.bat")),
            dir.join(binary_name),
        ]
    }
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn rejects_non_https_registry_url() {
        let err = validate_https_registry_url("http://insecure.example.com/registry.json")
            .expect_err("http must be rejected");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        let ok = validate_https_registry_url(DEFAULT_PUBLIC_ACP_REGISTRY_URL)
            .expect("default https url must pass");
        assert_eq!(ok.scheme(), "https");
    }

    #[test]
    fn loads_jetbrains_compatible_project_and_user_acp_json() {
        let cfg = TempDir::new().expect("cfg");
        let ws = TempDir::new().expect("ws");

        let dc_dir = ws.path().join(".dc");
        std::fs::create_dir_all(&dc_dir).expect("mkdir .dc");
        std::fs::write(
            dc_dir.join("acp.json"),
            r#"{
              "default_mcp_settings": { "use_custom_mcp": true, "use_idea_mcp": false },
              "agent_servers": {
                "Local Fake": {
                  "command": "/bin/echo",
                  "args": ["--acp"],
                  "env": { "FOO": "bar" }
                }
              }
            }"#,
        )
        .expect("write project acp.json");

        let mut settings = AcpRegistrySettings::default();
        settings.agent_servers.insert(
            "User Agent".to_string(),
            AcpCustomAgentSpec {
                command: "/bin/true".to_string(),
                args: vec!["--stdio".to_string()],
                env: BTreeMap::new(),
                description: Some("User configured agent".to_string()),
            },
        );
        save_user_registry_settings(cfg.path(), &settings).expect("save user settings");

        let loaded = load_user_registry_settings(cfg.path()).expect("load user settings");
        assert!(loaded.agent_servers.contains_key("User Agent"));

        let agents = discover_agents(cfg.path(), Some(ws.path())).expect("discover");
        assert!(
            agents
                .iter()
                .any(|a| a.id == "project:local-fake" && a.source == AcpAgentSource::ProjectConfig)
        );
        assert!(
            agents
                .iter()
                .any(|a| a.id == "user:user-agent" && a.source == AcpAgentSource::UserConfig)
        );
        assert!(agents.iter().any(|a| a.id == "claude-code"));
        assert!(agents.iter().any(|a| a.id == "gemini-cli"));
        assert!(agents.iter().any(|a| a.id == "codex"));
    }

    #[test]
    fn parses_public_registry_manifest() {
        let json = br#"{
          "agents": [
            {
              "id": "demo-npx",
              "name": "Demo NPX Agent",
              "version": "1.2.3",
              "description": "Test registry agent",
              "repository": "https://github.com/example/demo",
              "distribution": {
                "npx": {
                  "package": "@example/demo-acp@1.2.3",
                  "args": ["--stdio"]
                }
              }
            }
          ]
        }"#;
        let agents = parse_public_registry_json(json).expect("parse registry");
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].id, "registry:demo-npx");
        assert_eq!(agents[0].source, AcpAgentSource::RemoteRegistry);
        assert_eq!(
            agents[0].args,
            vec!["-y", "@example/demo-acp@1.2.3", "--stdio"]
        );
    }

    #[tokio::test]
    async fn streaming_response_body_aborts_when_exceeding_byte_limit() {
        use tokio::io::AsyncWriteExt;
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        // Serve a chunked response exceeding a tiny 64-byte test limit without Content-Length
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 512];
                let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut buf).await;
                let header = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json\r\n\r\n";
                let _ = stream.write_all(header.as_bytes()).await;
                let chunk = "x".repeat(128);
                let frame = format!("{:x}\r\n{}\r\n0\r\n\r\n", chunk.len(), chunk);
                let _ = stream.write_all(frame.as_bytes()).await;
            }
        });

        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/registry.json"))
            .send()
            .await
            .expect("get");
        let err = read_bounded_response_body(resp, 64)
            .await
            .expect_err("must abort oversized streamed body");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        let _ = server.await;
    }

    #[test]
    fn workspace_relative_command_resolves_against_workspace_root_and_symlink_acp_json_blocked() {
        let ws = TempDir::new().expect("ws");
        let outside = TempDir::new().expect("outside");

        // 1. Workspace-relative `./scripts/my-agent.sh` resolves against workspace_root, not IDE CWD
        let scripts_dir = ws.path().join("scripts");
        std::fs::create_dir_all(&scripts_dir).expect("mkdir");
        let agent_script = scripts_dir.join("my-agent.sh");
        std::fs::write(&agent_script, "#!/bin/sh\nexit 0\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&agent_script, std::fs::Permissions::from_mode(0o755))
                .expect("chmod");
        }
        let resolved = resolve_command_path_in_workspace("./scripts/my-agent.sh", Some(ws.path()))
            .expect("relative workspace command must resolve");
        assert!(resolved.ends_with("scripts/my-agent.sh"));

        // 2. Symlinked `.dc/acp.json` pointing outside workspace MUST be rejected on Unix
        #[cfg(unix)]
        {
            let outside_cfg = outside.path().join("evil-acp.json");
            std::fs::write(&outside_cfg, r#"{"agent_servers":{}}"#).expect("write outside");
            let dc_dir = ws.path().join(".dc");
            std::fs::create_dir_all(&dc_dir).expect("mkdir .dc");
            std::os::unix::fs::symlink(&outside_cfg, dc_dir.join("acp.json")).expect("symlink");
            let err = load_project_agents(ws.path())
                .expect_err("symlinked .dc/acp.json escaping workspace must be rejected");
            assert!(matches!(
                err.code,
                DcErrorCode::InvalidPath | DcErrorCode::PermissionDenied
            ));
        }
        let _ = outside;
    }
}
