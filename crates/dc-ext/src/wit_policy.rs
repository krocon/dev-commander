//! Shared Component Model engine, execution policy, and invocation effect accumulators
//! for `crates/dc-ext::wit_runtime`.

use crate::fs_sandbox::glob_match;
use crate::manifest_ext::{
    ExtensionChatContextProviderDto, ExtensionChatSlashCommandDto, ExtensionDiagnosticDto,
    ExtensionNotificationDto, ExtensionRuntimeCommandDto, ExtensionServerConfigDto,
    ExtensionStatusBarItemDto, ExtensionTextEditDto,
};
use crate::models::{ExtensionManifest, ExtensionPermission};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use wasmtime::component::Component;
use wasmtime::{Config, Engine};

/// Default instruction fuel budget per WASM component invocation.
pub const DEFAULT_WASM_FUEL: u64 = 2_000_000;
/// Maximum allowed instruction fuel budget per invocation.
pub const MAX_WASM_FUEL: u64 = 50_000_000;
/// Default linear memory cap per extension invocation (16 MiB).
pub const DEFAULT_WASM_MEMORY_BYTES: usize = 16 * 1024 * 1024;
/// Maximum linear memory cap per extension invocation (64 MiB).
pub const MAX_WASM_MEMORY_BYTES: usize = 64 * 1024 * 1024;
/// Default wall-clock execution limit per invocation (2 seconds).
pub const DEFAULT_WASM_TIMEOUT_MS: u64 = 2_000;
/// Maximum wall-clock execution limit per invocation (5 seconds).
pub const MAX_WASM_TIMEOUT_MS: u64 = 5_000;

pub(crate) const EPOCH_TICK_MS: u64 = 25;

/// Shared `wasmtime::Engine` configured for Component Model + Fuel + Epoch interruption.
pub struct SharedComponentEngine {
    engine: Engine,
}

static SHARED_ENGINE: OnceLock<Result<Arc<SharedComponentEngine>, String>> = OnceLock::new();

impl SharedComponentEngine {
    /// Returns the process-wide shared Component Model engine with a single 25 ms epoch ticker.
    pub fn global() -> DcResult<Arc<Self>> {
        let res = SHARED_ENGINE.get_or_init(|| {
            let mut config = Config::new();
            config.wasm_component_model(true);
            config.consume_fuel(true);
            config.epoch_interruption(true);
            let engine = Engine::new(&config).map_err(|err| {
                format!("Failed to initialize wasmtime Component Model engine: {err}")
            })?;
            let ticker_engine = engine.clone();
            let _ = std::thread::Builder::new()
                .name("dc-wasm-epoch-ticker".to_string())
                .spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_millis(EPOCH_TICK_MS));
                        ticker_engine.increment_epoch();
                    }
                });
            Ok(Arc::new(Self { engine }))
        });
        match res {
            Ok(arc) => Ok(Arc::clone(arc)),
            Err(msg) => Err(DcError::new(DcErrorCode::Internal, msg.clone())),
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Compiles a WebAssembly Component Model `.wasm` binary.
    pub fn compile_component(&self, bytes: &[u8]) -> DcResult<Component> {
        Component::new(&self.engine, bytes).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to compile WebAssembly component: {err}"),
            )
        })
    }
}

/// Execution policy & sandbox configuration enforced on every WASM component call.
#[derive(Debug, Clone)]
pub struct ComponentExecutionPolicy {
    pub extension_id: String,
    pub workspace_root: PathBuf,
    pub extension_data_dir: PathBuf,
    pub workspace_trusted: bool,
    pub permissions: BTreeSet<ExtensionPermission>,
    pub allowed_network_hosts: Vec<String>,
    pub allowed_processes: Vec<String>,
    pub max_fuel: u64,
    pub max_memory_bytes: usize,
    pub max_execution_ms: u64,
    /// Strictly `false` in production; only enabled in isolated unit tests.
    pub allow_loopback_http_for_tests: bool,
}

impl ComponentExecutionPolicy {
    pub fn clamped_fuel(&self) -> u64 {
        self.max_fuel.clamp(1_000, MAX_WASM_FUEL)
    }

    pub fn clamped_memory_bytes(&self) -> usize {
        self.max_memory_bytes
            .clamp(256 * 1024, MAX_WASM_MEMORY_BYTES)
    }

    pub fn clamped_timeout_ms(&self) -> u64 {
        self.max_execution_ms.clamp(50, MAX_WASM_TIMEOUT_MS)
    }
}

/// Side effects accumulated by host calls during a single WASM component invocation.
#[derive(Debug, Clone, Default)]
pub struct ComponentInvocationEffects {
    pub commands: Vec<ExtensionRuntimeCommandDto>,
    pub status_bar_items: Vec<ExtensionStatusBarItemDto>,
    pub notifications: Vec<ExtensionNotificationDto>,
    pub diagnostics: Vec<ExtensionDiagnosticDto>,
    pub proposed_edits: Vec<(String, Vec<ExtensionTextEditDto>)>,
    pub server_configs: Vec<ExtensionServerConfigDto>,
    pub chat_slash_commands: Vec<ExtensionChatSlashCommandDto>,
    pub chat_context_providers: Vec<ExtensionChatContextProviderDto>,
    pub logs: Vec<String>,
    pub fuel_consumed: u64,
}

/// Checks whether `manifest.activation_events` matches `event`.
pub fn manifest_matches_activation(manifest: &ExtensionManifest, event: &str) -> bool {
    if manifest.activation_events.is_empty() {
        return event == "onStartup";
    }
    for declared in &manifest.activation_events {
        let d = declared.trim();
        if d == "*" || d == event {
            return true;
        }
        if let (Some(pat), Some(target)) = (
            d.strip_prefix("onLanguage:"),
            event.strip_prefix("onLanguage:"),
        ) && (pat == "*" || pat.eq_ignore_ascii_case(target))
        {
            return true;
        }
        if let (Some(pat), Some(target)) = (
            d.strip_prefix("onFilePattern:"),
            event.strip_prefix("onFilePattern:"),
        ) {
            let norm = target.replace('\\', "/");
            if glob_match(pat, &norm)
                || norm
                    .rsplit('/')
                    .next()
                    .is_some_and(|base| glob_match(pat, base))
            {
                return true;
            }
        }
    }
    false
}

/// Builds a clamped [`ComponentExecutionPolicy`] from a manifest and active workspace context.
pub fn build_execution_policy(
    manifest: &ExtensionManifest,
    workspace_root: &Path,
    extension_data_dir: &Path,
    workspace_trusted: bool,
) -> ComponentExecutionPolicy {
    let wasm = manifest.wasm.as_ref();
    let max_fuel = wasm.and_then(|w| w.max_fuel).unwrap_or(DEFAULT_WASM_FUEL);
    let max_memory_bytes = wasm
        .and_then(|w| w.max_memory_mb)
        .map(|mb| (mb as usize).saturating_mul(1024 * 1024))
        .unwrap_or(DEFAULT_WASM_MEMORY_BYTES);
    let max_execution_ms = wasm
        .and_then(|w| w.max_execution_ms)
        .unwrap_or(DEFAULT_WASM_TIMEOUT_MS);

    ComponentExecutionPolicy {
        extension_id: manifest.id.clone(),
        workspace_root: workspace_root.to_path_buf(),
        extension_data_dir: extension_data_dir.to_path_buf(),
        workspace_trusted,
        permissions: manifest.permissions.iter().copied().collect(),
        allowed_network_hosts: manifest.allowed_network_hosts.clone(),
        allowed_processes: manifest.allowed_processes.clone(),
        max_fuel,
        max_memory_bytes,
        max_execution_ms,
        allow_loopback_http_for_tests: false,
    }
}
