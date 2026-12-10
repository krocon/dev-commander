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
use std::time::{Duration, Instant};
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

/// Shared CPU + Host-I/O wall-clock budget for a single WASM component invocation.
///
/// Enforces:
/// - Hard total wall-clock cap `min(cpu_budget_ms * 2, 10_000)` across CPU + `http_fetch` + `run_process`.
/// - Every host I/O call charges at least 1 ms against the shared I/O budget so rapid sub-ms calls
///   cannot execute unbounded host operations.
/// - CPU elapsed time subtracts only exact actual I/O durations (clamped to the I/O budget),
///   preventing 25x epoch-tick amplification and preventing double CPU execution time.
#[derive(Debug, Clone)]
pub(crate) struct InvocationTimeBudget {
    started_at: Instant,
    cpu_budget_ms: u64,
    hard_wallclock_cap_ms: u64,
    max_host_io_ms: u64,
    remaining_host_io_ms: u64,
    total_host_io_actual: Duration,
}

impl InvocationTimeBudget {
    pub(crate) fn new(cpu_budget_ms: u64) -> Self {
        Self::new_at(cpu_budget_ms, Instant::now())
    }

    pub(crate) fn new_at(cpu_budget_ms: u64, started_at: Instant) -> Self {
        let clamped_cpu = cpu_budget_ms.clamp(50, MAX_WASM_TIMEOUT_MS);
        let hard_wallclock_cap_ms = clamped_cpu.saturating_mul(2).min(10_000);
        let max_host_io_ms = hard_wallclock_cap_ms.saturating_sub(clamped_cpu);
        Self {
            started_at,
            cpu_budget_ms: clamped_cpu,
            hard_wallclock_cap_ms,
            max_host_io_ms,
            remaining_host_io_ms: max_host_io_ms,
            total_host_io_actual: Duration::ZERO,
        }
    }

    pub(crate) fn available_host_io_ms(&self) -> u64 {
        self.available_host_io_ms_at(Instant::now())
    }

    pub(crate) fn available_host_io_ms_at(&self, now: Instant) -> u64 {
        let wall_elapsed_ms = now.saturating_duration_since(self.started_at).as_millis() as u64;
        let wall_remaining = self.hard_wallclock_cap_ms.saturating_sub(wall_elapsed_ms);
        self.remaining_host_io_ms.min(wall_remaining)
    }

    pub(crate) fn record_host_io(&mut self, elapsed: Duration) {
        let charged_ms = (elapsed.as_millis() as u64).max(1);
        self.remaining_host_io_ms = self.remaining_host_io_ms.saturating_sub(charged_ms);
        let max_dur = Duration::from_millis(self.max_host_io_ms);
        self.total_host_io_actual = self
            .total_host_io_actual
            .saturating_add(elapsed)
            .min(max_dur);
    }

    pub(crate) fn next_epoch_deadline_ticks(&self) -> Option<u64> {
        self.next_epoch_deadline_ticks_at(Instant::now())
    }

    pub(crate) fn next_epoch_deadline_ticks_at(&self, now: Instant) -> Option<u64> {
        let total_elapsed = now.saturating_duration_since(self.started_at);
        let total_elapsed_ms = total_elapsed.as_millis() as u64;
        if total_elapsed_ms >= self.hard_wallclock_cap_ms {
            return None;
        }
        let cpu_elapsed_ms = total_elapsed
            .saturating_sub(self.total_host_io_actual)
            .as_millis() as u64;
        if cpu_elapsed_ms >= self.cpu_budget_ms {
            return None;
        }
        let remaining_wall_ms = self.hard_wallclock_cap_ms.saturating_sub(total_elapsed_ms);
        let remaining_cpu_ms = self.cpu_budget_ms.saturating_sub(cpu_elapsed_ms);
        let remaining_ms = remaining_wall_ms.min(remaining_cpu_ms);
        if remaining_ms == 0 {
            return None;
        }
        Some((remaining_ms / EPOCH_TICK_MS).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mittel_b_rapid_sub_ms_io_calls_cannot_amplify_epoch_or_exceed_wallclock() {
        let start = Instant::now();
        let mut budget = InvocationTimeBudget::new_at(200, start);

        // 150 rapid 200-microsecond host I/O calls (30 ms real time, 150 ms charged against I/O cap).
        for _ in 0..150 {
            budget.record_host_io(Duration::from_micros(200));
        }
        assert_eq!(
            budget.available_host_io_ms_at(start + Duration::from_millis(30)),
            50
        );

        // After 200 ms of pure CPU + 30 ms of real I/O (230 ms total), CPU budget is exhausted -> None!
        assert_eq!(
            budget.next_epoch_deadline_ticks_at(start + Duration::from_millis(230)),
            None
        );

        // Even at 229 ms, only 1 tick (NOT 25x amplified ticks!) may be granted.
        assert_eq!(
            budget.next_epoch_deadline_ticks_at(start + Duration::from_millis(229)),
            Some(1)
        );

        // At 199 ms with 0 host I/O, only 1 tick is granted (prevents double CPU time!).
        let pure_cpu = InvocationTimeBudget::new_at(200, start);
        assert_eq!(
            pure_cpu.next_epoch_deadline_ticks_at(start + Duration::from_millis(199)),
            Some(1)
        );
        assert_eq!(
            pure_cpu.next_epoch_deadline_ticks_at(start + Duration::from_millis(200)),
            None
        );

        // Hard wall-clock cap (400 ms for 200 ms timeout) interrupts regardless of I/O time!
        let mut slow_io = InvocationTimeBudget::new_at(200, start);
        slow_io.record_host_io(Duration::from_millis(200));
        assert_eq!(
            slow_io.available_host_io_ms_at(start + Duration::from_millis(200)),
            0
        );
        assert_eq!(
            slow_io.next_epoch_deadline_ticks_at(start + Duration::from_millis(400)),
            None
        );
    }
}
