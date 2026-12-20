//! Sandboxed Programmatic Extension Host (`dc-ext-api` v1) & Extension Authoring CLI helpers
//! (`crates/dc-ext`, Prompts 041 & 045).

mod scaffold;

#[cfg(test)]
mod tests;

pub use scaffold::{
    PackedExtensionArchive, pack_extension_manifest_archive, scaffold_extension_template,
};

use dc_core::atomic_write_bytes;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Version identifier of the programmatic sandboxed extension host API.
pub const EXTENSION_HOST_API_VERSION: &str = "dc-ext-api/v1";

/// Standard WebAssembly binary module magic header (`\0asm`).
pub const WASM_MAGIC_HEADER: [u8; 4] = [0x00, b'a', b's', b'm'];

/// Minimal valid WebAssembly v1 binary header (`\0asm` + version `1`).
pub const WASM_MINIMAL_MODULE: [u8; 8] = [0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00];

/// Archive format identifier produced by [`pack_extension_manifest_archive`].
pub const EXTENSION_ARCHIVE_FORMAT: &str = "dc-ext-v1";

const DEFAULT_OP_FUEL_COST: u64 = 1;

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredHostCommand {
    pub id: String,
    pub title: String,
}

/// Status-bar item registered by an extension via `dc-ext-api` v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StatusBarItemState {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tooltip: Option<String>,
}

/// Editor gutter/inline decoration contributed by an extension via `dc-ext-api` v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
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
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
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

    /// Executes a real WebAssembly module (binary `.wasm` or `.wat`) inside the `wasmi`
    /// runtime with deterministic fuel metering, memory bounds, and capability-gated host calls.
    pub fn execute_wasm_module(
        &self,
        extension_id: &str,
        wasm_or_wat_bytes: &[u8],
        declared_capabilities: &[HostCapability],
        entry_export: &str,
    ) -> Result<SandboxHostState, SandboxExecutionError> {
        crate::wasm_runtime::execute_wasm_in_wasmi(
            extension_id,
            wasm_or_wat_bytes,
            &self.limits,
            declared_capabilities,
            entry_export,
        )
    }

    /// Executes `package` inside the capability- and resource-bounded sandbox.
    ///
    /// When `package.wasm_bytes` carries executable WebAssembly bytecode (beyond the
    /// 8-byte empty header) and `package.ops` is empty, it executes directly in `wasmi`.
    pub fn execute(
        &self,
        package: &SandboxedExtensionPackage,
    ) -> Result<SandboxHostState, SandboxExecutionError> {
        if package.ops.is_empty() && package.wasm_bytes.len() > WASM_MINIMAL_MODULE.len() {
            return self.execute_wasm_module(
                &package.extension_id,
                &package.wasm_bytes,
                &package.declared_capabilities,
                "activate",
            );
        }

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
        dc_core::resolve_confined_relative_path(
            &self.limits.workspace_root,
            Path::new(requested_path),
        )
        .map_err(|_| SandboxExecutionError::PathEscapeDenied {
            requested_path: requested_path.to_string(),
        })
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
