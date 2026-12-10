//! Productive WebAssembly Component Model (WIT v1) runtime powered by `wasmtime 36` (`crates/dc-ext`).
//!
//! Executes genuine WebAssembly Component Model `.wasm` binaries targeting
//! `dev-commander:extension/extension@1.0.0` (`crates/dc-ext/wit/dc-extension-v1.wit`) with:
//! - Deterministic fuel metering (`Config::consume_fuel(true)`),
//! - Wall-clock epoch interruption (`Config::epoch_interruption(true)` via a single shared 25 ms ticker),
//! - Linear memory & resource ceilings (`StoreLimitsBuilder`),
//! - Strict Rust-enforced capabilities (Workspace/ExtensionData FS with symlink & `.dcaiignore`,
//!   SSRF-hardened real HTTP fetch with DNS pinning & redirect validation, allowlisted subprocesses),
//! - Full trap/crash isolation so a failing guest never impacts the host IDE.

use crate::fs_sandbox::{
    ExtensionFsScope, read_extension_fs_file, validate_extension_text_edit_path,
    write_extension_fs_file,
};
use crate::manifest_ext::{
    ExtensionChatContextProviderDto, ExtensionChatResponseDto, ExtensionChatSlashCommandDto,
    ExtensionCodeActionDto, ExtensionCommandExecutionResult, ExtensionCompletionDto,
    ExtensionDiagnosticDto, ExtensionDocumentSnapshot, ExtensionHoverDto, ExtensionNotificationDto,
    ExtensionPositionDto, ExtensionRuntimeCommandDto, ExtensionServerConfigDto,
    ExtensionStatusBarItemDto, ExtensionTextEditDto, ExtensionTextRangeDto,
};
use crate::models::ExtensionPermission;
use crate::net_security::{ExtensionNetworkPolicy, GuardedHttpRequest, http_fetch_guarded};
use crate::process_sandbox::{
    ExtensionProcessPolicy, run_extension_process_guarded, validate_extension_process_program,
};
pub use crate::wit_policy::{
    ComponentExecutionPolicy, ComponentInvocationEffects, DEFAULT_WASM_FUEL,
    DEFAULT_WASM_MEMORY_BYTES, DEFAULT_WASM_TIMEOUT_MS, MAX_WASM_FUEL, MAX_WASM_MEMORY_BYTES,
    MAX_WASM_TIMEOUT_MS, SharedComponentEngine,
};
use crate::wit_policy::{EPOCH_TICK_MS, InvocationTimeBudget};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use wasmtime::component::{Component, Linker};
use wasmtime::{Store, StoreLimits, StoreLimitsBuilder, Trap, UpdateDeadline};

wasmtime::component::bindgen!({
    path: "wit",
    world: "extension",
});

use dev_commander::extension::host::Host as WitHost;
use dev_commander::extension::types as wit_types;

const MAX_HOST_ITEMS_PER_CALL: usize = 256;
const MAX_LOG_LINES_PER_CALL: usize = 128;

struct ComponentHostState {
    policy: ComponentExecutionPolicy,
    store_limits: StoreLimits,
    effects: ComponentInvocationEffects,
    denied_error: Option<DcError>,
    time_budget: InvocationTimeBudget,
}

impl ComponentHostState {
    fn new(policy: ComponentExecutionPolicy) -> Self {
        let store_limits = StoreLimitsBuilder::new()
            .memory_size(policy.clamped_memory_bytes())
            .table_elements(10_000)
            .instances(4)
            .tables(4)
            .memories(2)
            .build();
        let time_budget = InvocationTimeBudget::new(policy.clamped_timeout_ms());
        Self {
            policy,
            store_limits,
            effects: ComponentInvocationEffects::default(),
            denied_error: None,
            time_budget,
        }
    }

    fn require_permission(
        &mut self,
        perm: ExtensionPermission,
        action: &str,
    ) -> Result<(), String> {
        if self.policy.permissions.contains(&perm) {
            Ok(())
        } else {
            let msg = format!(
                "PermissionDenied: extension '{}' lacks {:?} permission for {action}",
                self.policy.extension_id, perm
            );
            self.denied_error = Some(DcError::new(DcErrorCode::PermissionDenied, msg.clone()));
            Err(msg)
        }
    }

    fn record_denied(&mut self, err: DcError) -> String {
        let msg = format!("PermissionDenied: {}", err.message);
        self.denied_error = Some(err);
        msg
    }
}

fn severity_to_str(sev: wit_types::Severity) -> &'static str {
    match sev {
        wit_types::Severity::Error => "error",
        wit_types::Severity::Warning => "warning",
        wit_types::Severity::Info => "info",
        wit_types::Severity::Hint => "hint",
    }
}

fn from_wit_range(r: wit_types::TextRange) -> ExtensionTextRangeDto {
    ExtensionTextRangeDto {
        start: ExtensionPositionDto {
            line: r.start.line.max(1),
            column: r.start.column.max(1),
        },
        end: ExtensionPositionDto {
            line: r.end.line.max(1),
            column: r.end.column.max(1),
        },
    }
}

fn from_wit_edit(e: wit_types::TextEdit) -> ExtensionTextEditDto {
    ExtensionTextEditDto {
        file_path: e.file_path,
        range: from_wit_range(e.range),
        new_text: e.new_text,
    }
}

fn from_wit_diagnostic(ext_id: &str, d: wit_types::Diagnostic) -> ExtensionDiagnosticDto {
    ExtensionDiagnosticDto {
        extension_id: ext_id.to_string(),
        file_path: d.file_path,
        range: from_wit_range(d.range),
        severity: severity_to_str(d.severity).to_string(),
        code: d.code,
        source: if d.source.trim().is_empty() {
            ext_id.to_string()
        } else {
            d.source
        },
        message: d.message,
    }
}

fn to_wit_doc(doc: &ExtensionDocumentSnapshot) -> wit_types::DocumentSnapshot {
    wit_types::DocumentSnapshot {
        file_path: doc.file_path.clone(),
        language_id: doc.language_id.clone(),
        text: doc.text.clone(),
    }
}

impl WitHost for ComponentHostState {
    fn register_command(&mut self, cmd: wit_types::CommandSpec) -> Result<(), String> {
        if cmd.id.trim().is_empty() || cmd.title.trim().is_empty() {
            return Err("Command id and title must not be empty".to_string());
        }
        if self.effects.commands.len() >= MAX_HOST_ITEMS_PER_CALL {
            return Err("Exceeded maximum command registrations per call".to_string());
        }
        self.effects.commands.push(ExtensionRuntimeCommandDto {
            extension_id: self.policy.extension_id.clone(),
            id: cmd.id,
            title: cmd.title,
            category: cmd.category,
        });
        Ok(())
    }

    fn set_status_bar(&mut self, item: wit_types::StatusBarItem) -> Result<(), String> {
        if item.id.trim().is_empty() {
            return Err("Status bar item id must not be empty".to_string());
        }
        if self.effects.status_bar_items.len() >= MAX_HOST_ITEMS_PER_CALL {
            return Err("Exceeded maximum status bar updates per call".to_string());
        }
        let dto = ExtensionStatusBarItemDto {
            extension_id: self.policy.extension_id.clone(),
            id: item.id,
            text: item.text,
            tooltip: item.tooltip,
            command_id: item.command_id,
        };
        if let Some(existing) = self
            .effects
            .status_bar_items
            .iter_mut()
            .find(|s| s.id == dto.id)
        {
            *existing = dto;
        } else {
            self.effects.status_bar_items.push(dto);
        }
        Ok(())
    }

    fn show_notification(&mut self, note: wit_types::Notification) -> Result<(), String> {
        if self.effects.notifications.len() >= MAX_HOST_ITEMS_PER_CALL {
            return Err("Exceeded maximum notifications per call".to_string());
        }
        self.effects.notifications.push(ExtensionNotificationDto {
            extension_id: self.policy.extension_id.clone(),
            level: severity_to_str(note.level).to_string(),
            title: note.title,
            detail: note.detail,
        });
        Ok(())
    }

    fn publish_diagnostics(
        &mut self,
        file_path: String,
        items: Vec<wit_types::Diagnostic>,
    ) -> Result<(), String> {
        self.require_permission(
            ExtensionPermission::EditorIntelligence,
            "publish_diagnostics",
        )?;
        let ext_id = self.policy.extension_id.clone();
        for mut item in items.into_iter().take(MAX_HOST_ITEMS_PER_CALL) {
            if item.file_path.trim().is_empty() {
                item.file_path = file_path.clone();
            }
            self.effects
                .diagnostics
                .push(from_wit_diagnostic(&ext_id, item));
        }
        Ok(())
    }

    fn propose_edits(
        &mut self,
        label: String,
        edits: Vec<wit_types::TextEdit>,
    ) -> Result<(), String> {
        self.require_permission(ExtensionPermission::EditorIntelligence, "propose_edits")?;
        let mut validated = Vec::with_capacity(edits.len().min(MAX_HOST_ITEMS_PER_CALL));
        for edit in edits.into_iter().take(MAX_HOST_ITEMS_PER_CALL) {
            let resolved = match validate_extension_text_edit_path(
                &self.policy.workspace_root,
                &self.policy.extension_data_dir,
                &edit.file_path,
            ) {
                Ok(p) => p,
                Err(err) => return Err(self.record_denied(err)),
            };
            let mut dto = from_wit_edit(edit);
            dto.file_path = resolved.to_string_lossy().into_owned();
            validated.push(dto);
        }
        self.effects.proposed_edits.push((label, validated));
        Ok(())
    }

    fn configure_server(&mut self, cfg: wit_types::ServerLaunchConfig) -> Result<(), String> {
        let required_perm = if cfg.kind.eq_ignore_ascii_case("dap") {
            ExtensionPermission::DebugAdapter
        } else {
            ExtensionPermission::SpawnLanguageServer
        };
        self.require_permission(required_perm, &format!("configure_server('{}')", cfg.id))?;
        if cfg.id.trim().is_empty() || cfg.command.trim().is_empty() {
            return Err("Server config requires non-empty id and command".to_string());
        }
        if let Err(err) = validate_extension_process_program(&cfg.command) {
            return Err(self.record_denied(err));
        }
        if let Some(ref sha) = cfg.sha256 {
            let trimmed = sha.trim();
            if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Server download sha256 must be a 64-character hex digest".to_string());
            }
        }
        let mut env = BTreeMap::new();
        for (k, v) in cfg.env {
            env.insert(k, v);
        }
        self.effects.server_configs.push(ExtensionServerConfigDto {
            extension_id: self.policy.extension_id.clone(),
            id: cfg.id,
            kind: cfg.kind,
            command: cfg.command,
            args: cfg.args,
            env,
            download_url: cfg.download_url,
            sha256: cfg.sha256,
        });
        Ok(())
    }

    fn register_chat_slash_command(
        &mut self,
        cmd: wit_types::ChatSlashCommand,
    ) -> Result<(), String> {
        self.require_permission(
            ExtensionPermission::ChatProvider,
            &format!("register_chat_slash_command('{}')", cmd.name),
        )?;
        let clean = cmd.name.trim().trim_start_matches('/').to_string();
        if clean.is_empty() {
            return Err("Chat slash command name must not be empty".to_string());
        }
        self.effects
            .chat_slash_commands
            .push(ExtensionChatSlashCommandDto {
                extension_id: self.policy.extension_id.clone(),
                name: clean,
                description: cmd.description,
                argument_hint: cmd.argument_hint,
            });
        Ok(())
    }

    fn register_chat_context_provider(
        &mut self,
        provider: wit_types::ChatContextProvider,
    ) -> Result<(), String> {
        self.require_permission(
            ExtensionPermission::ChatProvider,
            &format!("register_chat_context_provider('{}')", provider.id),
        )?;
        if provider.id.trim().is_empty() {
            return Err("Chat context provider id must not be empty".to_string());
        }
        self.effects
            .chat_context_providers
            .push(ExtensionChatContextProviderDto {
                extension_id: self.policy.extension_id.clone(),
                id: provider.id,
                label: provider.label,
                description: provider.description,
            });
        Ok(())
    }

    fn read_file(
        &mut self,
        scope: wit_types::FsScope,
        relative_path: String,
    ) -> Result<String, String> {
        let mapped_scope = match scope {
            wit_types::FsScope::Workspace => {
                self.require_permission(
                    ExtensionPermission::WorkspaceRead,
                    &format!("read_file('{relative_path}')"),
                )?;
                ExtensionFsScope::Workspace
            }
            wit_types::FsScope::ExtensionData => ExtensionFsScope::ExtensionData,
        };
        read_extension_fs_file(
            mapped_scope,
            &self.policy.workspace_root,
            &self.policy.extension_data_dir,
            &relative_path,
        )
        .map_err(|err| self.record_denied(err))
    }

    fn write_file(
        &mut self,
        scope: wit_types::FsScope,
        relative_path: String,
        content: String,
    ) -> Result<(), String> {
        let mapped_scope = match scope {
            wit_types::FsScope::Workspace => {
                self.require_permission(
                    ExtensionPermission::WorkspaceWrite,
                    &format!("write_file('{relative_path}')"),
                )?;
                if !self.policy.workspace_trusted {
                    return Err(self.record_denied(DcError::new(
                        DcErrorCode::PermissionDenied,
                        "Workspace writes are blocked in Restricted Mode",
                    )));
                }
                ExtensionFsScope::Workspace
            }
            wit_types::FsScope::ExtensionData => ExtensionFsScope::ExtensionData,
        };
        write_extension_fs_file(
            mapped_scope,
            &self.policy.workspace_root,
            &self.policy.extension_data_dir,
            &relative_path,
            &content,
        )
        .map_err(|err| self.record_denied(err))
    }

    fn http_fetch(
        &mut self,
        req: wit_types::HttpRequest,
    ) -> Result<wit_types::HttpResponse, String> {
        self.require_permission(
            ExtensionPermission::Network,
            &format!("http_fetch('{}')", req.url),
        )?;
        if !self.policy.workspace_trusted {
            return Err(self.record_denied(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension network requests are blocked in Restricted Mode",
            )));
        }
        let avail_io_ms = self.time_budget.available_host_io_ms();
        if avail_io_ms < 10 {
            return Err(self.record_denied(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension host I/O time budget exhausted for this invocation",
            )));
        }
        let io_budget = Duration::from_millis(avail_io_ms);
        let connect_timeout = Duration::from_millis(avail_io_ms.min(2_500));
        let net_policy =
            ExtensionNetworkPolicy::for_hosts(self.policy.allowed_network_hosts.clone())
                .with_loopback_for_tests(self.policy.allow_loopback_http_for_tests)
                .with_timeouts(connect_timeout, io_budget);
        let guarded_req = GuardedHttpRequest {
            method: req.method,
            url: req.url,
            headers: req.headers,
            body: req.body,
        };

        // Run async SSRF-guarded HTTP fetch on a scoped dedicated single-threaded runtime so this
        // sync WIT host callback works cleanly both inside Tokio spawn_blocking and sync tests.
        let started = Instant::now();
        let fetch_res: DcResult<crate::net_security::GuardedHttpResponse> =
            std::thread::scope(|s| {
                let handle = s.spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|err| {
                            DcError::new(
                                DcErrorCode::Internal,
                                format!("Failed creating extension HTTP runtime: {err}"),
                            )
                        })?;
                    rt.block_on(http_fetch_guarded(&guarded_req, &net_policy))
                });
                match handle.join() {
                    Ok(res) => res,
                    Err(_) => Err(DcError::new(
                        DcErrorCode::Internal,
                        "Extension HTTP worker thread panicked",
                    )),
                }
            });
        self.time_budget.record_host_io(started.elapsed());

        match fetch_res {
            Ok(resp) => Ok(wit_types::HttpResponse {
                status: resp.status,
                headers: resp.headers,
                body: String::from_utf8_lossy(&resp.body_bytes).into_owned(),
            }),
            Err(err) => Err(self.record_denied(err)),
        }
    }

    fn run_process(
        &mut self,
        req: wit_types::ProcessRequest,
    ) -> Result<wit_types::ProcessOutput, String> {
        self.require_permission(
            ExtensionPermission::ProcessSpawn,
            &format!("run_process('{}')", req.program),
        )?;
        let avail_io_ms = self.time_budget.available_host_io_ms();
        if avail_io_ms < 10 {
            return Err(self.record_denied(DcError::new(
                DcErrorCode::PermissionDenied,
                "Extension host I/O time budget exhausted for this invocation",
            )));
        }
        let proc_policy = ExtensionProcessPolicy {
            workspace_trusted: self.policy.workspace_trusted,
            allowed_processes: self.policy.allowed_processes.clone(),
            timeout: Duration::from_millis(avail_io_ms),
        };
        let started = Instant::now();
        let run_res = run_extension_process_guarded(
            &self.policy.workspace_root,
            &req.program,
            &req.args,
            req.cwd_relative.as_deref(),
            &proc_policy,
        );
        self.time_budget.record_host_io(started.elapsed());
        match run_res {
            Ok(out) => Ok(wit_types::ProcessOutput {
                exit_code: out.exit_code,
                stdout: out.stdout,
                stderr: out.stderr,
            }),
            Err(err) => Err(self.record_denied(err)),
        }
    }

    fn log(&mut self, level: String, message: String) {
        if self.effects.logs.len() < MAX_LOG_LINES_PER_CALL {
            let safe_msg: String = message.chars().take(512).collect();
            self.effects.logs.push(format!(
                "[{}] [{}] {}",
                level.to_ascii_uppercase(),
                self.policy.extension_id,
                safe_msg
            ));
        }
    }
}

fn prepare_store_and_instance(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
) -> DcResult<(Store<ComponentHostState>, Extension, u64)> {
    if !policy.workspace_trusted {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Cannot execute WASM extension '{}' in Restricted Mode (untrusted workspace)",
                policy.extension_id
            ),
        ));
    }

    let fuel = policy.clamped_fuel();
    let timeout_ms = policy.clamped_timeout_ms();
    let epoch_ticks = timeout_ms.div_ceil(EPOCH_TICK_MS).max(2);

    let state = ComponentHostState::new(policy);
    let mut store = Store::new(engine.engine(), state);
    store.limiter(|s| &mut s.store_limits);
    store.set_fuel(fuel).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed setting WASM component fuel budget: {err}"),
        )
    })?;
    store.set_epoch_deadline(epoch_ticks);
    store.epoch_deadline_callback(
        |ctx| match ctx.data().time_budget.next_epoch_deadline_ticks() {
            Some(ticks) => Ok(UpdateDeadline::Continue(ticks)),
            None => Err(wasmtime::Error::from(Trap::Interrupt)),
        },
    );

    let mut linker: Linker<ComponentHostState> = Linker::new(engine.engine());
    dev_commander::extension::host::add_to_linker::<_, wasmtime::component::HasSelf<_>>(
        &mut linker,
        |s| s,
    )
    .map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed wiring WIT host imports: {err}"),
        )
    })?;

    let instance = Extension::instantiate(&mut store, component, &linker)
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;

    Ok((store, instance, fuel))
}

fn classify_wasmtime_error(
    store: &Store<ComponentHostState>,
    fuel_budget: u64,
    err: wasmtime::Error,
) -> DcError {
    if let Some(ref denied) = store.data().denied_error {
        return denied.clone();
    }
    if let Some(trap) = err.downcast_ref::<Trap>() {
        return match trap {
            Trap::OutOfFuel => DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "WASM extension '{}' terminated: fuel budget exhausted ({fuel_budget} units)",
                    store.data().policy.extension_id
                ),
            ),
            Trap::Interrupt => DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "WASM extension '{}' terminated: execution wall-clock timeout ({} ms) exceeded",
                    store.data().policy.extension_id,
                    store.data().policy.clamped_timeout_ms()
                ),
            ),
            other => DcError::new(
                DcErrorCode::Internal,
                format!(
                    "WASM extension '{}' trapped safely ({other:?}); host IDE unaffected",
                    store.data().policy.extension_id
                ),
            ),
        };
    }
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("out of fuel") || lower.contains("fuel") {
        return DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "WASM extension '{}' terminated: fuel budget exhausted ({fuel_budget} units)",
                store.data().policy.extension_id
            ),
        );
    }
    if lower.contains("interrupt") || lower.contains("epoch") {
        return DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "WASM extension '{}' terminated: execution timeout exceeded",
                store.data().policy.extension_id
            ),
        );
    }
    if lower.contains("memory")
        && (lower.contains("limit") || lower.contains("grow") || lower.contains("alloc"))
    {
        return DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "WASM extension '{}' exceeded linear memory limit ({} bytes): {msg}",
                store.data().policy.extension_id,
                store.data().policy.clamped_memory_bytes()
            ),
        );
    }
    DcError::new(
        DcErrorCode::Internal,
        format!(
            "WASM extension '{}' execution failed safely: {msg}",
            store.data().policy.extension_id
        ),
    )
}

fn finalize_effects(
    store: Store<ComponentHostState>,
    fuel_budget: u64,
) -> ComponentInvocationEffects {
    let remaining = store.get_fuel().unwrap_or(0);
    let mut effects = store.into_data().effects;
    effects.fuel_consumed = fuel_budget.saturating_sub(remaining);
    effects
}

fn map_guest_err(store: &Store<ComponentHostState>, msg: String) -> DcError {
    if let Some(ref denied) = store.data().denied_error {
        return denied.clone();
    }
    if msg.starts_with("PermissionDenied:") {
        return DcError::new(DcErrorCode::PermissionDenied, msg);
    }
    DcError::new(
        DcErrorCode::Internal,
        format!(
            "Extension '{}' returned error: {msg}",
            store.data().policy.extension_id
        ),
    )
}

/// Invokes `activate(activation-event)` on a compiled WASM Component Model binary.
pub fn call_component_activate(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    activation_event: &str,
) -> DcResult<ComponentInvocationEffects> {
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let res = instance
        .call_activate(&mut store, activation_event)
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    if let Err(guest_err) = res {
        return Err(map_guest_err(&store, guest_err));
    }
    Ok(finalize_effects(store, fuel))
}

fn require_editor_intelligence(policy: &ComponentExecutionPolicy, op: &str) -> DcResult<()> {
    if policy
        .permissions
        .contains(&ExtensionPermission::EditorIntelligence)
    {
        Ok(())
    } else {
        Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "PermissionDenied: extension '{}' lacks EditorIntelligence permission for {op}",
                policy.extension_id
            ),
        ))
    }
}

fn require_edit_proposal_permission(policy: &ComponentExecutionPolicy, op: &str) -> DcResult<()> {
    if policy
        .permissions
        .contains(&ExtensionPermission::EditorIntelligence)
        || policy
            .permissions
            .contains(&ExtensionPermission::WorkspaceWrite)
    {
        Ok(())
    } else {
        Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "PermissionDenied: extension '{}' lacks EditorIntelligence or WorkspaceWrite permission for {op}",
                policy.extension_id
            ),
        ))
    }
}

fn validate_and_convert_edits(
    policy: &ComponentExecutionPolicy,
    edits: Vec<wit_types::TextEdit>,
) -> DcResult<Vec<ExtensionTextEditDto>> {
    let mut out = Vec::with_capacity(edits.len().min(MAX_HOST_ITEMS_PER_CALL));
    for edit in edits.into_iter().take(MAX_HOST_ITEMS_PER_CALL) {
        let resolved = validate_extension_text_edit_path(
            &policy.workspace_root,
            &policy.extension_data_dir,
            &edit.file_path,
        )?;
        let mut dto = from_wit_edit(edit);
        dto.file_path = resolved.to_string_lossy().into_owned();
        out.push(dto);
    }
    Ok(out)
}

/// Invokes `execute-command(command-id, args-json, active-doc)` on a compiled WASM Component.
pub fn call_component_execute_command(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    command_id: &str,
    args_json: &str,
    active_doc: Option<&ExtensionDocumentSnapshot>,
) -> DcResult<(ExtensionCommandExecutionResult, ComponentInvocationEffects)> {
    let ext_id = policy.extension_id.clone();
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = active_doc.map(to_wit_doc);
    let res = instance
        .call_execute_command(&mut store, command_id, args_json, wit_doc.as_ref())
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let cmd_res = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    if !cmd_res.proposed_edits.is_empty() {
        require_edit_proposal_permission(&store.data().policy, "execute_command")?;
    }
    let mut proposed_edits =
        validate_and_convert_edits(&store.data().policy, cmd_res.proposed_edits)?;
    let effects = finalize_effects(store, fuel);
    for (_, edits) in &effects.proposed_edits {
        proposed_edits.extend(edits.iter().cloned());
    }
    let result = ExtensionCommandExecutionResult {
        extension_id: ext_id,
        command_id: command_id.to_string(),
        ok: cmd_res.ok,
        message: cmd_res.message,
        proposed_edits,
        notifications: effects.notifications.clone(),
        status_bar_items: effects.status_bar_items.clone(),
        diagnostics: effects.diagnostics.clone(),
    };
    Ok((result, effects))
}

/// Invokes `analyze-document(doc)` on a compiled WASM Component.
pub fn call_component_analyze_document(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    doc: &ExtensionDocumentSnapshot,
) -> DcResult<(Vec<ExtensionDiagnosticDto>, ComponentInvocationEffects)> {
    require_editor_intelligence(&policy, "analyze_document")?;
    let ext_id = policy.extension_id.clone();
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = to_wit_doc(doc);
    let res = instance
        .call_analyze_document(&mut store, &wit_doc)
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let raw_diags = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    let effects = finalize_effects(store, fuel);
    let mut diags: Vec<ExtensionDiagnosticDto> = raw_diags
        .into_iter()
        .map(|d| from_wit_diagnostic(&ext_id, d))
        .collect();
    diags.extend(effects.diagnostics.iter().cloned());
    Ok((diags, effects))
}

/// Invokes `provide-completions(doc, pos)` on a compiled WASM Component.
pub fn call_component_completions(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    doc: &ExtensionDocumentSnapshot,
    pos: ExtensionPositionDto,
) -> DcResult<(Vec<ExtensionCompletionDto>, ComponentInvocationEffects)> {
    require_editor_intelligence(&policy, "provide_completions")?;
    let ext_id = policy.extension_id.clone();
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = to_wit_doc(doc);
    let wit_pos = wit_types::Position {
        line: pos.line,
        column: pos.column,
    };
    let res = instance
        .call_provide_completions(&mut store, &wit_doc, wit_pos)
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let items = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    let effects = finalize_effects(store, fuel);
    let mapped = items
        .into_iter()
        .map(|c| ExtensionCompletionDto {
            extension_id: ext_id.clone(),
            label: c.label,
            kind: c.kind,
            detail: c.detail,
            documentation: c.documentation,
            insert_text: c.insert_text,
        })
        .collect();
    Ok((mapped, effects))
}

/// Invokes `provide-hover(doc, pos)` on a compiled WASM Component.
pub fn call_component_hover(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    doc: &ExtensionDocumentSnapshot,
    pos: ExtensionPositionDto,
) -> DcResult<(Option<ExtensionHoverDto>, ComponentInvocationEffects)> {
    require_editor_intelligence(&policy, "provide_hover")?;
    let ext_id = policy.extension_id.clone();
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = to_wit_doc(doc);
    let wit_pos = wit_types::Position {
        line: pos.line,
        column: pos.column,
    };
    let res = instance
        .call_provide_hover(&mut store, &wit_doc, wit_pos)
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let hover = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    let effects = finalize_effects(store, fuel);
    let mapped = hover.map(|h| ExtensionHoverDto {
        extension_id: ext_id,
        contents_markdown: h.contents_markdown,
        range: h.range.map(from_wit_range),
    });
    Ok((mapped, effects))
}

/// Invokes `provide-code-actions(doc, line)` on a compiled WASM Component.
pub fn call_component_code_actions(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    doc: &ExtensionDocumentSnapshot,
    line: u32,
) -> DcResult<(Vec<ExtensionCodeActionDto>, ComponentInvocationEffects)> {
    require_editor_intelligence(&policy, "provide_code_actions")?;
    let ext_id = policy.extension_id.clone();
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = to_wit_doc(doc);
    let res = instance
        .call_provide_code_actions(&mut store, &wit_doc, line)
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let actions = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    let mut mapped = Vec::with_capacity(actions.len());
    for a in actions {
        let validated_edits = validate_and_convert_edits(&store.data().policy, a.edits)?;
        mapped.push(ExtensionCodeActionDto {
            extension_id: ext_id.clone(),
            title: a.title,
            kind: a.kind,
            is_preferred: a.is_preferred,
            edits: validated_edits,
            command_id: a.command_id,
        });
    }
    let effects = finalize_effects(store, fuel);
    Ok((mapped, effects))
}

/// Invokes `handle-chat-slash-command(name, prompt, active-doc)` on a compiled WASM Component.
pub fn call_component_chat_slash_command(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    name: &str,
    prompt: &str,
    active_doc: Option<&ExtensionDocumentSnapshot>,
) -> DcResult<(ExtensionChatResponseDto, ComponentInvocationEffects)> {
    let ext_id = policy.extension_id.clone();
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = active_doc.map(to_wit_doc);
    let res = instance
        .call_handle_chat_slash_command(&mut store, name, prompt, wit_doc.as_ref())
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let chat_res = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    if !chat_res.proposed_edits.is_empty() {
        require_edit_proposal_permission(&store.data().policy, "handle_chat_slash_command")?;
    }
    let proposed_edits = validate_and_convert_edits(&store.data().policy, chat_res.proposed_edits)?;
    let effects = finalize_effects(store, fuel);
    let dto = ExtensionChatResponseDto {
        extension_id: ext_id,
        markdown: chat_res.markdown,
        proposed_edits,
    };
    Ok((dto, effects))
}

/// Invokes `resolve-chat-context(provider-id, query, active-doc)` on a compiled WASM Component.
pub fn call_component_chat_context(
    engine: &SharedComponentEngine,
    component: &Component,
    policy: ComponentExecutionPolicy,
    provider_id: &str,
    query: &str,
    active_doc: Option<&ExtensionDocumentSnapshot>,
) -> DcResult<(String, ComponentInvocationEffects)> {
    let (mut store, instance, fuel) = prepare_store_and_instance(engine, component, policy)?;
    let wit_doc = active_doc.map(to_wit_doc);
    let res = instance
        .call_resolve_chat_context(&mut store, provider_id, query, wit_doc.as_ref())
        .map_err(|err| classify_wasmtime_error(&store, fuel, err))?;
    let ctx = match res {
        Ok(val) => val,
        Err(guest_err) => return Err(map_guest_err(&store, guest_err)),
    };
    let effects = finalize_effects(store, fuel);
    Ok((ctx, effects))
}
