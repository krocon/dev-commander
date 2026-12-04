//! Sandboxed Programmatic Extension Host (`dc-ext-api` v1) & Extension Authoring CLI helpers
//! (`crates/dc-ext`, Prompts 041 & 045).

use crate::marketplace::compute_sha256_hex;
use crate::models::{
    EXTENSION_MANIFEST_FILE_NAME, ExtensionContributes, ExtensionEngines, ExtensionManifest,
    ExtensionPermission, LanguageContribution, SnippetContribution, ThemeContribution,
};
use crate::registry::{is_validation_passing, load_manifest_from_dir, validate_manifest};
use dc_core::{DcError, DcErrorCode, DcResult, ThemeMode, atomic_write_bytes, atomic_write_json};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Version identifier of the programmatic sandboxed extension host API.
pub const EXTENSION_HOST_API_VERSION: &str = "dc-ext-api/v1";

/// Standard WebAssembly binary module magic header (`\0asm`).
pub const WASM_MAGIC_HEADER: [u8; 4] = [0x00, b'a', b's', b'm'];

/// Minimal valid WebAssembly v1 binary header (`\0asm` + version `1`).
pub const WASM_MINIMAL_MODULE: [u8; 8] = [0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00];

/// Archive format identifier produced by [`pack_extension_manifest_archive`].
pub const EXTENSION_ARCHIVE_FORMAT: &str = "dc-ext-v1";

const DEFAULT_OP_FUEL_COST: u64 = 1;
const MAX_PACK_FILES: usize = 256;
const MAX_PACK_TOTAL_BYTES: usize = 16 * 1024 * 1024;

/// Fine-grained capabilities explicitly granted to a sandboxed programmatic extension.
///
/// Extensions receive ZERO capabilities by default; every host interaction must declare
/// the matching capability and stay within [`SandboxLimits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostCapability {
    FsRead,
    FsWrite,
    NetworkHosts,
    ProcessSpawn,
    EditorDecorate,
    UiPanel,
    Commands,
    StatusBar,
}

/// Resource, path-confinement, and allowlist limits enforced by [`SandboxedExtensionHost`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxLimits {
    pub max_fuel: u64,
    pub max_memory_bytes: usize,
    pub workspace_root: PathBuf,
    #[serde(default)]
    pub allowed_network_hosts: Vec<String>,
    #[serde(default)]
    pub allowed_processes: Vec<String>,
}

impl SandboxLimits {
    pub fn new(max_fuel: u64, max_memory_bytes: usize, workspace_root: impl Into<PathBuf>) -> Self {
        Self {
            max_fuel,
            max_memory_bytes,
            workspace_root: workspace_root.into(),
            allowed_network_hosts: Vec::new(),
            allowed_processes: Vec::new(),
        }
    }
}

/// Declarative sandboxed instruction set executed against the `dc-ext-api` v1 host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ExtensionOp {
    RegisterCommand {
        id: String,
        title: String,
    },
    SetStatusBarItem {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
    },
    SetEditorDecoration {
        file_path: String,
        line: u32,
        message: String,
        severity: String,
    },
    ReadWorkspaceFile {
        relative_path: String,
    },
    WriteWorkspaceFile {
        relative_path: String,
        content: String,
    },
    HttpFetch {
        host: String,
        path: String,
    },
    SpawnProcess {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// Consumes fuel across `iterations` to deterministically test infinite-loop fuel cutoffs.
    LoopStep {
        iterations: u64,
        fuel_per_iteration: u64,
    },
    /// Allocates `bytes` inside the sandbox accounting ledger to test memory limits.
    AllocateMemory {
        bytes: usize,
    },
}

/// Command registered by an extension via `dc-ext-api` v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredHostCommand {
    pub id: String,
    pub title: String,
}

/// Status-bar item registered by an extension via `dc-ext-api` v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusBarItemState {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// Editor gutter/inline decoration contributed by an extension via `dc-ext-api` v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorDecorationState {
    pub file_path: String,
    pub line: u32,
    pub message: String,
    pub severity: String,
}

/// Executable sandboxed extension package pairing a validated WASM payload, declared
/// capabilities, and host operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxedExtensionPackage {
    pub extension_id: String,
    pub api_version: String,
    pub wasm_bytes: Vec<u8>,
    pub declared_capabilities: Vec<HostCapability>,
    pub ops: Vec<ExtensionOp>,
}

/// Observable host state mutated by a successful sandbox execution.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxHostState {
    pub extension_id: String,
    pub commands: Vec<RegisteredHostCommand>,
    pub status_bar_items: Vec<StatusBarItemState>,
    pub editor_decorations: Vec<EditorDecorationState>,
    pub read_files: BTreeMap<String, String>,
    pub written_files: Vec<String>,
    pub fetched_urls: Vec<String>,
    pub spawned_processes: Vec<String>,
    pub fuel_consumed: u64,
    pub memory_used_bytes: usize,
    pub diagnostics_log: Vec<String>,
}

/// Typed, panic-free crash/security error returned when a sandboxed extension violates limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SandboxExecutionError {
    FuelExhausted {
        consumed: u64,
        limit: u64,
    },
    CapabilityDenied {
        capability: HostCapability,
        detail: String,
    },
    PathEscapeDenied {
        requested_path: String,
    },
    MemoryLimitExceeded {
        requested_bytes: usize,
        limit_bytes: usize,
    },
    InvalidWasmHeader {
        reason: String,
    },
}

impl fmt::Display for SandboxExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FuelExhausted { consumed, limit } => {
                write!(
                    f,
                    "Sandbox fuel exhausted: consumed {consumed} exceeding limit {limit}"
                )
            }
            Self::CapabilityDenied { capability, detail } => {
                write!(f, "Sandbox capability {:?} denied: {detail}", capability)
            }
            Self::PathEscapeDenied { requested_path } => {
                write!(
                    f,
                    "Sandbox path escape denied for requested path: {requested_path}"
                )
            }
            Self::MemoryLimitExceeded {
                requested_bytes,
                limit_bytes,
            } => {
                write!(
                    f,
                    "Sandbox memory limit exceeded: requested {requested_bytes} bytes (limit {limit_bytes})"
                )
            }
            Self::InvalidWasmHeader { reason } => {
                write!(f, "Invalid WebAssembly module header: {reason}")
            }
        }
    }
}

impl std::error::Error for SandboxExecutionError {}

/// Isolated, panic-free programmatic extension host enforcing WASM binary validation,
/// explicit capabilities, workspace path confinement, memory budgets, and deterministic fuel limits.
#[derive(Debug, Clone)]
pub struct SandboxedExtensionHost {
    limits: SandboxLimits,
}

impl SandboxedExtensionHost {
    pub fn new(limits: SandboxLimits) -> Self {
        Self { limits }
    }

    pub fn limits(&self) -> &SandboxLimits {
        &self.limits
    }

    /// Validates that `wasm_bytes` begins with the canonical WebAssembly v1 header (`\0asm\x01\0\0\0`).
    pub fn validate_wasm_header(wasm_bytes: &[u8]) -> Result<(), SandboxExecutionError> {
        if wasm_bytes.len() < 8 {
            return Err(SandboxExecutionError::InvalidWasmHeader {
                reason: format!(
                    "WASM binary too short ({} bytes, minimum 8 required)",
                    wasm_bytes.len()
                ),
            });
        }
        if wasm_bytes[..4] != WASM_MAGIC_HEADER {
            return Err(SandboxExecutionError::InvalidWasmHeader {
                reason: "Missing WebAssembly magic header (\\0asm)".to_string(),
            });
        }
        if wasm_bytes[4..8] != [0x01, 0x00, 0x00, 0x00] {
            return Err(SandboxExecutionError::InvalidWasmHeader {
                reason: "Unsupported WebAssembly binary version (expected v1)".to_string(),
            });
        }
        Ok(())
    }

    /// Executes `package` inside the capability- and resource-bounded sandbox.
    pub fn execute(
        &self,
        package: &SandboxedExtensionPackage,
    ) -> Result<SandboxHostState, SandboxExecutionError> {
        Self::validate_wasm_header(&package.wasm_bytes)?;

        if package.api_version != EXTENSION_HOST_API_VERSION {
            return Err(SandboxExecutionError::InvalidWasmHeader {
                reason: format!(
                    "Unsupported extension API version '{}' (expected '{}')",
                    package.api_version, EXTENSION_HOST_API_VERSION
                ),
            });
        }

        let caps: BTreeSet<HostCapability> =
            package.declared_capabilities.iter().copied().collect();
        let mut state = SandboxHostState {
            extension_id: package.extension_id.clone(),
            ..SandboxHostState::default()
        };

        self.charge_memory(&mut state, package.wasm_bytes.len())?;

        for op in &package.ops {
            match op {
                ExtensionOp::RegisterCommand { id, title } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::Commands,
                        &format!("registerCommand('{id}')"),
                    )?;
                    state.commands.push(RegisteredHostCommand {
                        id: id.clone(),
                        title: title.clone(),
                    });
                    state
                        .diagnostics_log
                        .push(format!("Registered command '{id}'"));
                }
                ExtensionOp::SetStatusBarItem { id, text, tooltip } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::StatusBar,
                        &format!("setStatusBarItem('{id}')"),
                    )?;
                    state.status_bar_items.push(StatusBarItemState {
                        id: id.clone(),
                        text: text.clone(),
                        tooltip: tooltip.clone(),
                    });
                    state
                        .diagnostics_log
                        .push(format!("Updated status bar item '{id}'"));
                }
                ExtensionOp::SetEditorDecoration {
                    file_path,
                    line,
                    message,
                    severity,
                } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::EditorDecorate,
                        &format!("setEditorDecoration('{file_path}:{line}')"),
                    )?;
                    // Decorations must also reference workspace-contained paths.
                    let _ = self.resolve_confined_path(file_path)?;
                    state.editor_decorations.push(EditorDecorationState {
                        file_path: file_path.clone(),
                        line: *line,
                        message: message.clone(),
                        severity: severity.clone(),
                    });
                    state
                        .diagnostics_log
                        .push(format!("Added editor decoration at {file_path}:{line}"));
                }
                ExtensionOp::ReadWorkspaceFile { relative_path } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::FsRead,
                        &format!("readWorkspaceFile('{relative_path}')"),
                    )?;
                    let abs = self.resolve_confined_path(relative_path)?;
                    let bytes =
                        fs::read(&abs).map_err(|_| SandboxExecutionError::PathEscapeDenied {
                            requested_path: relative_path.clone(),
                        })?;
                    self.charge_memory(&mut state, bytes.len())?;
                    let content = String::from_utf8_lossy(&bytes).into_owned();
                    state.read_files.insert(relative_path.clone(), content);
                }
                ExtensionOp::WriteWorkspaceFile {
                    relative_path,
                    content,
                } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::FsWrite,
                        &format!("writeWorkspaceFile('{relative_path}')"),
                    )?;
                    self.charge_memory(&mut state, content.len())?;
                    let abs = self.resolve_confined_path(relative_path)?;
                    atomic_write_bytes(&abs, content.as_bytes()).map_err(|_| {
                        SandboxExecutionError::PathEscapeDenied {
                            requested_path: relative_path.clone(),
                        }
                    })?;
                    state.written_files.push(relative_path.clone());
                }
                ExtensionOp::HttpFetch { host, path } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::NetworkHosts,
                        &format!("httpFetch('{host}{path}')"),
                    )?;
                    let allowed = self
                        .limits
                        .allowed_network_hosts
                        .iter()
                        .any(|h| h.eq_ignore_ascii_case(host));
                    if !allowed {
                        return Err(SandboxExecutionError::CapabilityDenied {
                            capability: HostCapability::NetworkHosts,
                            detail: format!("Host '{host}' is not in allowed_network_hosts"),
                        });
                    }
                    state.fetched_urls.push(format!("https://{host}{path}"));
                }
                ExtensionOp::SpawnProcess { program, args } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    require_capability(
                        &caps,
                        HostCapability::ProcessSpawn,
                        &format!("spawnProcess('{program}')"),
                    )?;
                    let allowed = self.limits.allowed_processes.iter().any(|p| p == program);
                    if !allowed {
                        return Err(SandboxExecutionError::CapabilityDenied {
                            capability: HostCapability::ProcessSpawn,
                            detail: format!("Process '{program}' is not in allowed_processes"),
                        });
                    }
                    let summary = if args.is_empty() {
                        program.clone()
                    } else {
                        format!("{program} {}", args.join(" "))
                    };
                    state.spawned_processes.push(summary);
                }
                ExtensionOp::LoopStep {
                    iterations,
                    fuel_per_iteration,
                } => {
                    let per_step = (*fuel_per_iteration).max(1);
                    let remaining = self.limits.max_fuel.saturating_sub(state.fuel_consumed);
                    let needed = iterations.saturating_mul(per_step);
                    if needed > remaining {
                        // Deterministically cut off right when fuel runs out without spinning CPU.
                        let affordable = remaining / per_step;
                        let consumed = state
                            .fuel_consumed
                            .saturating_add(affordable.saturating_add(1).saturating_mul(per_step));
                        return Err(SandboxExecutionError::FuelExhausted {
                            consumed,
                            limit: self.limits.max_fuel,
                        });
                    }
                    self.consume_fuel(&mut state, needed)?;
                }
                ExtensionOp::AllocateMemory { bytes } => {
                    self.consume_fuel(&mut state, DEFAULT_OP_FUEL_COST)?;
                    self.charge_memory(&mut state, *bytes)?;
                }
            }
        }

        Ok(state)
    }

    fn consume_fuel(
        &self,
        state: &mut SandboxHostState,
        amount: u64,
    ) -> Result<(), SandboxExecutionError> {
        let next = state.fuel_consumed.saturating_add(amount);
        if next > self.limits.max_fuel {
            return Err(SandboxExecutionError::FuelExhausted {
                consumed: next,
                limit: self.limits.max_fuel,
            });
        }
        state.fuel_consumed = next;
        Ok(())
    }

    fn charge_memory(
        &self,
        state: &mut SandboxHostState,
        additional: usize,
    ) -> Result<(), SandboxExecutionError> {
        let next = state.memory_used_bytes.saturating_add(additional);
        if next > self.limits.max_memory_bytes {
            return Err(SandboxExecutionError::MemoryLimitExceeded {
                requested_bytes: next,
                limit_bytes: self.limits.max_memory_bytes,
            });
        }
        state.memory_used_bytes = next;
        Ok(())
    }

    fn resolve_confined_path(
        &self,
        requested_path: &str,
    ) -> Result<PathBuf, SandboxExecutionError> {
        let trimmed = requested_path.trim();
        if trimmed.is_empty()
            || trimmed.contains('\0')
            || trimmed.starts_with('/')
            || trimmed.starts_with('\\')
            || has_windows_drive_prefix(trimmed)
        {
            return Err(SandboxExecutionError::PathEscapeDenied {
                requested_path: requested_path.to_string(),
            });
        }

        let normalized_str = trimmed.replace('\\', "/");
        let rel = Path::new(&normalized_str);
        if rel.is_absolute() {
            return Err(SandboxExecutionError::PathEscapeDenied {
                requested_path: requested_path.to_string(),
            });
        }

        for comp in rel.components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(SandboxExecutionError::PathEscapeDenied {
                        requested_path: requested_path.to_string(),
                    });
                }
                Component::Normal(_) | Component::CurDir => {}
            }
        }

        let joined = self.limits.workspace_root.join(rel);
        if let Ok(canon_root) = fs::canonicalize(&self.limits.workspace_root) {
            if joined.exists() {
                let canon_target = fs::canonicalize(&joined).map_err(|_| {
                    SandboxExecutionError::PathEscapeDenied {
                        requested_path: requested_path.to_string(),
                    }
                })?;
                if !canon_target.starts_with(&canon_root) {
                    return Err(SandboxExecutionError::PathEscapeDenied {
                        requested_path: requested_path.to_string(),
                    });
                }
            } else if let Some(parent) = joined.parent()
                && parent.exists()
            {
                let canon_parent = fs::canonicalize(parent).map_err(|_| {
                    SandboxExecutionError::PathEscapeDenied {
                        requested_path: requested_path.to_string(),
                    }
                })?;
                if !canon_parent.starts_with(&canon_root) {
                    return Err(SandboxExecutionError::PathEscapeDenied {
                        requested_path: requested_path.to_string(),
                    });
                }
            }
        }

        Ok(joined)
    }
}

fn require_capability(
    declared: &BTreeSet<HostCapability>,
    required: HostCapability,
    detail: &str,
) -> Result<(), SandboxExecutionError> {
    if declared.contains(&required) {
        Ok(())
    } else {
        Err(SandboxExecutionError::CapabilityDenied {
            capability: required,
            detail: format!("Missing declared capability for {detail}"),
        })
    }
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Returns a reference sample WASM extension package that registers a command,
/// a status-bar item, and an editor decoration over `dc-ext-api/v1`.
pub fn sample_wasm_extension_package() -> SandboxedExtensionPackage {
    SandboxedExtensionPackage {
        extension_id: "dev-commander.todo-lens-wasm".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![
            HostCapability::Commands,
            HostCapability::StatusBar,
            HostCapability::EditorDecorate,
        ],
        ops: vec![
            ExtensionOp::RegisterCommand {
                id: "todoLens.scanWorkspace".to_string(),
                title: "TODO Lens: Scan Active File".to_string(),
            },
            ExtensionOp::SetStatusBarItem {
                id: "todoLens.counter".to_string(),
                text: "TODOs: 3".to_string(),
                tooltip: Some("Click to jump to the next TODO annotation".to_string()),
            },
            ExtensionOp::SetEditorDecoration {
                file_path: "src/main.rs".to_string(),
                line: 14,
                message: "TODO: extract pricing service".to_string(),
                severity: "info".to_string(),
            },
        ],
    }
}

// ---------------------------------------------------------------------------
// Extension Authoring CLI Helpers (`dc ext init` & `dc ext pack`)
// ---------------------------------------------------------------------------

/// Scaffolds a new Dev Commander extension project inside `dir` for template
/// `"theme"`, `"language"`, or `"wasm-plugin"`. Returns all created file paths.
pub fn scaffold_extension_template(
    dir: &Path,
    name: &str,
    template: &str,
) -> DcResult<Vec<PathBuf>> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension name must not be empty",
        ));
    }

    let slug = slugify_extension_name(clean_name);
    if slug.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension name must contain alphanumeric characters",
        ));
    }

    let tpl = template.trim().to_ascii_lowercase();
    if !matches!(tpl.as_str(), "theme" | "language" | "wasm-plugin") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Unsupported extension template '{template}'; expected one of: theme, language, wasm-plugin"
            ),
        ));
    }

    fs::create_dir_all(dir).map_err(|err| DcError::from_io(err, dir))?;
    let mut created_files: Vec<PathBuf> = Vec::new();
    let ext_id = format!("local-dev.{slug}");

    let manifest = match tpl.as_str() {
        "theme" => {
            let theme_rel = format!("themes/{slug}.json");
            let theme_path = dir.join(&theme_rel);
            let mut tokens = BTreeMap::new();
            tokens.insert("--dc-bg-primary".to_string(), "#1a1d24".to_string());
            tokens.insert("--dc-bg-secondary".to_string(), "#222631".to_string());
            tokens.insert("--dc-fg-primary".to_string(), "#edf2f7".to_string());
            tokens.insert("--dc-fg-secondary".to_string(), "#b6c2d2".to_string());
            tokens.insert("--dc-accent".to_string(), "#5fa8ff".to_string());
            tokens.insert("--ed-bg".to_string(), "#181b22".to_string());
            tokens.insert("--ed-fg".to_string(), "#f1f5f9".to_string());
            tokens.insert("--syn-keyword".to_string(), "#c792ea".to_string());
            tokens.insert("--syn-string".to_string(), "#c3e88d".to_string());
            tokens.insert("--syn-comment".to_string(), "#8fa0b5".to_string());
            atomic_write_json(&theme_path, &tokens)?;
            created_files.push(theme_path);

            ExtensionManifest {
                id: ext_id.clone(),
                name: clean_name.to_string(),
                version: "0.1.0".to_string(),
                publisher: "local-dev".to_string(),
                description: format!("{clean_name} color theme for Dev Commander"),
                license: "MIT".to_string(),
                icon: None,
                readme_path: Some("README.md".to_string()),
                categories: vec!["Themes".to_string()],
                engines: ExtensionEngines {
                    dev_commander: ">=0.1.0".to_string(),
                },
                permissions: Vec::new(),
                contributes: ExtensionContributes {
                    themes: vec![ThemeContribution {
                        id: slug.clone(),
                        label: clean_name.to_string(),
                        mode: ThemeMode::Dark,
                        path: Some(theme_rel),
                        tokens,
                        description: Some(format!("Scaffolded dark theme for {clean_name}")),
                    }],
                    ..ExtensionContributes::default()
                },
            }
        }
        "language" => {
            let grammar_rel = format!("grammars/{slug}.tmLanguage.json");
            let grammar_path = dir.join(&grammar_rel);
            let grammar_doc = serde_json::json!({
                "name": clean_name,
                "scopeName": format!("source.{slug}"),
                "patterns": [{ "name": "comment.line", "match": "//.*$" }]
            });
            atomic_write_json(&grammar_path, &grammar_doc)?;
            created_files.push(grammar_path);

            ExtensionManifest {
                id: ext_id.clone(),
                name: clean_name.to_string(),
                version: "0.1.0".to_string(),
                publisher: "local-dev".to_string(),
                description: format!(
                    "{clean_name} language grammar and snippets for Dev Commander"
                ),
                license: "MIT".to_string(),
                icon: None,
                readme_path: Some("README.md".to_string()),
                categories: vec!["Languages".to_string(), "Snippets".to_string()],
                engines: ExtensionEngines {
                    dev_commander: ">=0.1.0".to_string(),
                },
                permissions: Vec::new(),
                contributes: ExtensionContributes {
                    languages: vec![LanguageContribution {
                        id: slug.clone(),
                        aliases: vec![clean_name.to_string()],
                        extensions: vec![format!(".{slug}")],
                        filenames: Vec::new(),
                        line_comment: Some("//".to_string()),
                        block_comment: Some(["/*".to_string(), "*/".to_string()]),
                        auto_closing_pairs: Vec::new(),
                        grammar_path: Some(grammar_rel),
                        grammar_format: Some("textmate".to_string()),
                    }],
                    snippets: vec![SnippetContribution {
                        id: format!("{slug}.main"),
                        language: slug.clone(),
                        prefix: "main".to_string(),
                        body: vec![
                            "fn main() {".to_string(),
                            "    $0".to_string(),
                            "}".to_string(),
                        ],
                        description: format!("Starter main snippet for {clean_name}"),
                        is_postfix: false,
                        reformat: true,
                        path: None,
                    }],
                    ..ExtensionContributes::default()
                },
            }
        }
        _ => {
            // "wasm-plugin"
            let wasm_path = dir.join("plugin.wasm");
            atomic_write_bytes(&wasm_path, &WASM_MINIMAL_MODULE)?;
            created_files.push(wasm_path);

            let src_path = dir.join("src").join("lib.rs");
            let starter_rs = format!(
                "//! Starter Dev Commander sandboxed WASM plugin ({clean_name}) targeting {EXTENSION_HOST_API_VERSION}.\n\
                 pub fn activate() -> &'static str {{\n    \"{ext_id}:activated\"\n}}\n"
            );
            atomic_write_bytes(&src_path, starter_rs.as_bytes())?;
            created_files.push(src_path);

            let caps_path = dir.join("capabilities.json");
            let caps_doc = serde_json::json!({
                "apiVersion": EXTENSION_HOST_API_VERSION,
                "wasmEntry": "plugin.wasm",
                "capabilities": [
                    HostCapability::Commands,
                    HostCapability::StatusBar,
                    HostCapability::EditorDecorate
                ]
            });
            atomic_write_json(&caps_path, &caps_doc)?;
            created_files.push(caps_path);

            ExtensionManifest {
                id: ext_id.clone(),
                name: clean_name.to_string(),
                version: "0.1.0".to_string(),
                publisher: "local-dev".to_string(),
                description: format!("{clean_name} sandboxed WASM plugin for Dev Commander"),
                license: "MIT".to_string(),
                icon: None,
                readme_path: Some("README.md".to_string()),
                categories: vec!["Tools".to_string()],
                engines: ExtensionEngines {
                    dev_commander: ">=0.1.0".to_string(),
                },
                permissions: vec![ExtensionPermission::WorkspaceRead],
                contributes: ExtensionContributes::default(),
            }
        }
    };

    let readme_path = dir.join("README.md");
    let readme =
        format!("# {clean_name}\n\nScaffolded with `dc ext init` using the `{tpl}` template.\n");
    atomic_write_bytes(&readme_path, readme.as_bytes())?;
    created_files.push(readme_path);

    let manifest_path = dir.join(EXTENSION_MANIFEST_FILE_NAME);
    atomic_write_json(&manifest_path, &manifest)?;
    created_files.push(manifest_path);

    created_files.sort();
    Ok(created_files)
}

/// Deterministic packed `.dc-ext` archive representation with SHA-256 content digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackedExtensionArchive {
    pub archive_format: String,
    pub extension_id: String,
    pub version: String,
    pub sha256: String,
    pub total_bytes: usize,
    pub files: BTreeMap<String, String>,
    pub manifest: ExtensionManifest,
}

/// Validates an extension directory's `dc-extension.json`, packs all contained files
/// deterministically, computes its SHA-256 checksum, and writes the `.dc-ext` archive to `output_file`.
pub fn pack_extension_manifest_archive(
    extension_dir: &Path,
    output_file: &Path,
) -> DcResult<PackedExtensionArchive> {
    let manifest = load_manifest_from_dir(extension_dir)?;
    let issues = validate_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let msgs: Vec<String> = issues
            .into_iter()
            .map(|i| format!("{}: {}", i.code, i.message))
            .collect();
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Extension manifest validation failed: {}", msgs.join("; ")),
            extension_dir,
        ));
    }

    let mut abs_files = Vec::new();
    collect_extension_files(extension_dir, &mut abs_files)?;
    abs_files.sort();

    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut canonical_bytes = Vec::new();
    let mut total_bytes = 0usize;

    for abs_path in abs_files {
        let rel = abs_path.strip_prefix(extension_dir).map_err(|_| {
            DcError::with_path(DcErrorCode::InvalidPath, "Invalid relative path", &abs_path)
        })?;
        let rel_key = rel.to_string_lossy().replace('\\', "/");
        let raw = fs::read(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
        total_bytes = total_bytes.saturating_add(raw.len());
        if total_bytes > MAX_PACK_TOTAL_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Extension directory exceeds maximum 16 MB pack size",
                extension_dir,
            ));
        }

        canonical_bytes.extend_from_slice(rel_key.as_bytes());
        canonical_bytes.push(0);
        canonical_bytes.extend_from_slice(&raw);
        canonical_bytes.push(0);

        files.insert(rel_key, encode_hex(&raw));
    }

    let sha256 = compute_sha256_hex(&canonical_bytes);
    let archive = PackedExtensionArchive {
        archive_format: EXTENSION_ARCHIVE_FORMAT.to_string(),
        extension_id: manifest.id.clone(),
        version: manifest.version.clone(),
        sha256,
        total_bytes,
        files,
        manifest,
    };

    atomic_write_json(output_file, &archive)?;
    Ok(archive)
}

fn collect_extension_files(current: &Path, out: &mut Vec<PathBuf>) -> DcResult<()> {
    let entries = fs::read_dir(current).map_err(|err| DcError::from_io(err, current))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DcError::from_io(err, current))?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        if out.len() >= MAX_PACK_FILES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Extension directory exceeds maximum file count for packing",
                current,
            ));
        }
        let meta = fs::symlink_metadata(&path).map_err(|err| DcError::from_io(err, &path))?;
        if meta.file_type().is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Symlinks are not permitted inside packed extension archives",
                &path,
            ));
        }
        if meta.is_dir() {
            collect_extension_files(&path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn slugify_extension_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sample_wasm_extension_registers_command_status_bar_and_decoration() {
        let ws = TempDir::new().expect("ws temp dir");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(ws.path().join("src/main.rs"), "fn main() {}\n").expect("write main.rs");

        let host = SandboxedExtensionHost::new(SandboxLimits::new(100, 1024 * 1024, ws.path()));
        let pkg = sample_wasm_extension_package();

        let state = host.execute(&pkg).expect("sample wasm extension succeeds");
        assert_eq!(state.commands.len(), 1);
        assert_eq!(state.commands[0].id, "todoLens.scanWorkspace");
        assert_eq!(state.status_bar_items.len(), 1);
        assert_eq!(state.status_bar_items[0].text, "TODOs: 3");
        assert_eq!(state.editor_decorations.len(), 1);
        assert_eq!(state.editor_decorations[0].line, 14);
        assert_eq!(state.fuel_consumed, 3);
    }

    #[test]
    fn sandbox_deterministically_blocks_path_escape_network_process_and_infinite_loop() {
        let ws = TempDir::new().expect("ws temp dir");
        let host = SandboxedExtensionHost::new(SandboxLimits::new(50, 64 * 1024, ws.path()));

        // 1. Path traversal (`../secret`) MUST be blocked even when FsRead is declared
        let escape_pkg = SandboxedExtensionPackage {
            extension_id: "evil.path-escape".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![HostCapability::FsRead],
            ops: vec![ExtensionOp::ReadWorkspaceFile {
                relative_path: "../secret.key".to_string(),
            }],
        };
        let err = host
            .execute(&escape_pkg)
            .expect_err("path traversal must be denied");
        assert!(matches!(
            err,
            SandboxExecutionError::PathEscapeDenied { .. }
        ));

        // 2. Undeclared network access MUST be blocked
        let net_pkg = SandboxedExtensionPackage {
            extension_id: "evil.net-exfil".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![],
            ops: vec![ExtensionOp::HttpFetch {
                host: "evil.example".to_string(),
                path: "/steal".to_string(),
            }],
        };
        let err = host
            .execute(&net_pkg)
            .expect_err("undeclared network access must be denied");
        assert!(matches!(
            err,
            SandboxExecutionError::CapabilityDenied {
                capability: HostCapability::NetworkHosts,
                ..
            }
        ));

        // 3. Undeclared process spawn MUST be blocked
        let proc_pkg = SandboxedExtensionPackage {
            extension_id: "evil.shell-spawn".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![HostCapability::Commands],
            ops: vec![ExtensionOp::SpawnProcess {
                program: "sh".to_string(),
                args: vec!["-c".to_string(), "id".to_string()],
            }],
        };
        let err = host
            .execute(&proc_pkg)
            .expect_err("undeclared process spawn must be denied");
        assert!(matches!(
            err,
            SandboxExecutionError::CapabilityDenied {
                capability: HostCapability::ProcessSpawn,
                ..
            }
        ));

        // 4. Infinite loop MUST be cut off deterministically by fuel limit without panicking
        let loop_pkg = SandboxedExtensionPackage {
            extension_id: "evil.infinite-loop".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![],
            ops: vec![ExtensionOp::LoopStep {
                iterations: u64::MAX,
                fuel_per_iteration: 1,
            }],
        };
        let err = host
            .execute(&loop_pkg)
            .expect_err("infinite loop must exhaust fuel");
        assert!(matches!(err, SandboxExecutionError::FuelExhausted { .. }));

        // 5. Invalid WASM magic header MUST be rejected
        let bad_wasm = SandboxedExtensionPackage {
            extension_id: "evil.not-wasm".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: b"NOT_WASM_PAYLOAD".to_vec(),
            declared_capabilities: vec![],
            ops: vec![],
        };
        let err = host
            .execute(&bad_wasm)
            .expect_err("invalid wasm magic must fail");
        assert!(matches!(
            err,
            SandboxExecutionError::InvalidWasmHeader { .. }
        ));

        // 6. Excessive memory allocation MUST be blocked
        let oom_pkg = SandboxedExtensionPackage {
            extension_id: "evil.oom".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![],
            ops: vec![ExtensionOp::AllocateMemory { bytes: 1024 * 1024 }],
        };
        let err = host
            .execute(&oom_pkg)
            .expect_err("excessive allocation must fail");
        assert!(matches!(
            err,
            SandboxExecutionError::MemoryLimitExceeded { .. }
        ));
    }

    #[test]
    fn sandbox_allows_confined_workspace_read_and_write_when_authorized() {
        let ws = TempDir::new().expect("ws temp dir");
        fs::write(ws.path().join("notes.txt"), "hello sandbox").expect("write notes");

        let mut limits = SandboxLimits::new(100, 128 * 1024, ws.path());
        limits
            .allowed_network_hosts
            .push("api.devcommander.dev".to_string());
        let host = SandboxedExtensionHost::new(limits);

        let pkg = SandboxedExtensionPackage {
            extension_id: "acme.safe-worker".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![
                HostCapability::FsRead,
                HostCapability::FsWrite,
                HostCapability::NetworkHosts,
            ],
            ops: vec![
                ExtensionOp::ReadWorkspaceFile {
                    relative_path: "notes.txt".to_string(),
                },
                ExtensionOp::WriteWorkspaceFile {
                    relative_path: "out/result.txt".to_string(),
                    content: "processed".to_string(),
                },
                ExtensionOp::HttpFetch {
                    host: "api.devcommander.dev".to_string(),
                    path: "/v1/ping".to_string(),
                },
            ],
        };

        let state = host.execute(&pkg).expect("authorized ops pass");
        assert_eq!(
            state.read_files.get("notes.txt").map(String::as_str),
            Some("hello sandbox")
        );
        assert_eq!(state.written_files, vec!["out/result.txt".to_string()]);
        assert_eq!(
            fs::read_to_string(ws.path().join("out/result.txt")).expect("read out"),
            "processed"
        );
        assert_eq!(
            state.fetched_urls,
            vec!["https://api.devcommander.dev/v1/ping".to_string()]
        );
    }

    #[test]
    fn scaffolds_all_extension_templates_and_packs_valid_deterministic_archive() {
        for template in ["theme", "language", "wasm-plugin"] {
            let root = TempDir::new().expect("template temp dir");
            let ext_dir = root.path().join(format!("my-{template}"));
            let created = scaffold_extension_template(&ext_dir, "Aurora Sample", template)
                .expect("scaffold template");
            assert!(!created.is_empty());
            assert!(ext_dir.join(EXTENSION_MANIFEST_FILE_NAME).is_file());

            let manifest = load_manifest_from_dir(&ext_dir).expect("load scaffolded manifest");
            let issues = validate_manifest(&manifest);
            assert!(
                is_validation_passing(&issues),
                "scaffolded {template} manifest must validate cleanly, got: {issues:?}"
            );

            let archive_path = root.path().join(format!("aurora-{template}.dc-ext"));
            let packed1 =
                pack_extension_manifest_archive(&ext_dir, &archive_path).expect("pack archive 1");
            let packed2 =
                pack_extension_manifest_archive(&ext_dir, &archive_path).expect("pack archive 2");

            assert_eq!(
                packed1.sha256, packed2.sha256,
                "packing must be deterministic"
            );
            assert_eq!(packed1.sha256.len(), 64);
            assert!(archive_path.is_file());
        }

        let err_dir = TempDir::new().expect("err dir");
        assert!(scaffold_extension_template(err_dir.path(), "Bad", "unknown-tpl").is_err());
    }

    #[test]
    fn sandbox_rejects_unlisted_host_and_process_even_when_capability_declared() {
        let ws = TempDir::new().expect("ws temp dir");
        let mut limits = SandboxLimits::new(100, 64 * 1024, ws.path());
        limits
            .allowed_network_hosts
            .push("allowed.example.com".to_string());
        limits.allowed_processes.push("rustfmt".to_string());
        let host = SandboxedExtensionHost::new(limits);

        let bad_host_pkg = SandboxedExtensionPackage {
            extension_id: "acme.net".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![HostCapability::NetworkHosts],
            ops: vec![ExtensionOp::HttpFetch {
                host: "blocked.example.com".to_string(),
                path: "/data".to_string(),
            }],
        };
        assert!(matches!(
            host.execute(&bad_host_pkg),
            Err(SandboxExecutionError::CapabilityDenied {
                capability: HostCapability::NetworkHosts,
                ..
            })
        ));

        let bad_proc_pkg = SandboxedExtensionPackage {
            extension_id: "acme.proc".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![HostCapability::ProcessSpawn],
            ops: vec![ExtensionOp::SpawnProcess {
                program: "bash".to_string(),
                args: vec![],
            }],
        };
        assert!(matches!(
            host.execute(&bad_proc_pkg),
            Err(SandboxExecutionError::CapabilityDenied {
                capability: HostCapability::ProcessSpawn,
                ..
            })
        ));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = TempDir::new().expect("outside temp dir");
            let secret = outside.path().join("secret.txt");
            fs::write(&secret, "top-secret").expect("write secret");
            symlink(&secret, ws.path().join("link.txt")).expect("create escape symlink");

            let symlink_pkg = SandboxedExtensionPackage {
                extension_id: "evil.symlink".to_string(),
                api_version: EXTENSION_HOST_API_VERSION.to_string(),
                wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
                declared_capabilities: vec![HostCapability::FsRead],
                ops: vec![ExtensionOp::ReadWorkspaceFile {
                    relative_path: "link.txt".to_string(),
                }],
            };
            assert!(matches!(
                host.execute(&symlink_pkg),
                Err(SandboxExecutionError::PathEscapeDenied { .. })
            ));
        }
    }
}
