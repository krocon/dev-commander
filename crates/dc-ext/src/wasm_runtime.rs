//! Real WebAssembly execution runtime powered by `wasmi` (`crates/dc-ext`, Prompt 058).
//!
//! Compiles and executes real `.wasm` binary modules (or `.wat` text modules) with:
//! - Deterministic fuel metering (`Config::consume_fuel(true)` -> `FuelExhausted` on infinite loops),
//! - Linear memory bounds (`StoreLimitsBuilder::memory_size`),
//! - Explicit capability-gated host functions under the `"dc_env"` import namespace.

use crate::host::{
    EditorDecorationState, HostCapability, RegisteredHostCommand, SandboxExecutionError,
    SandboxHostState, SandboxLimits, StatusBarItemState,
};
use dc_core::atomic_write_bytes;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use wasmi::{
    Caller, Config, Engine, Error as WasmiError, Extern, Linker, Module, Store, StoreLimits,
    StoreLimitsBuilder, TrapCode,
};

const MAX_HOST_STRING_BYTES: usize = 64 * 1024;

struct WasmHostContext {
    state: SandboxHostState,
    limits: SandboxLimits,
    caps: BTreeSet<HostCapability>,
    store_limits: StoreLimits,
    last_error: Option<SandboxExecutionError>,
}

impl WasmHostContext {
    fn require_cap(&mut self, required: HostCapability, detail: &str) -> Result<(), WasmiError> {
        if self.caps.contains(&required) {
            Ok(())
        } else {
            let err = SandboxExecutionError::CapabilityDenied {
                capability: required,
                detail: format!("Missing declared capability for {detail}"),
            };
            self.last_error = Some(err);
            Err(WasmiError::new("dc_env capability denied"))
        }
    }

    fn resolve_confined_path(&mut self, requested_path: &str) -> Result<PathBuf, WasmiError> {
        dc_core::resolve_confined_relative_path(
            &self.limits.workspace_root,
            Path::new(requested_path),
        )
        .map_err(|_| {
            self.last_error = Some(SandboxExecutionError::PathEscapeDenied {
                requested_path: requested_path.to_string(),
            });
            WasmiError::new("dc_env path escape denied")
        })
    }

    fn charge_host_memory(&mut self, additional: usize) -> Result<(), WasmiError> {
        let next = self.state.memory_used_bytes.saturating_add(additional);
        if next > self.limits.max_memory_bytes {
            self.last_error = Some(SandboxExecutionError::MemoryLimitExceeded {
                requested_bytes: next,
                limit_bytes: self.limits.max_memory_bytes,
            });
            return Err(WasmiError::new("dc_env memory limit exceeded"));
        }
        self.state.memory_used_bytes = next;
        Ok(())
    }
}

fn read_guest_str(
    caller: &mut Caller<'_, WasmHostContext>,
    ptr: i32,
    len: i32,
) -> Result<String, WasmiError> {
    if ptr < 0 || len < 0 {
        return Err(WasmiError::new("Negative guest memory pointer or length"));
    }
    let start = ptr as usize;
    let byte_len = len as usize;
    if byte_len > MAX_HOST_STRING_BYTES {
        return Err(WasmiError::new(
            "Guest string exceeds maximum host string size",
        ));
    }
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return Err(WasmiError::new("WASM module must export linear 'memory'"));
    };
    let data = memory.data(&*caller);
    let end = start
        .checked_add(byte_len)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| WasmiError::new("Guest string slice out of linear memory bounds"))?;
    let slice = &data[start..end];
    let text = std::str::from_utf8(slice)
        .map_err(|_| WasmiError::new("Guest string is not valid UTF-8"))?;
    Ok(text.to_string())
}

/// Executes a real WebAssembly module (binary `.wasm` or text `.wat`) inside `wasmi`
/// with strict fuel metering, memory limits, and capability-gated `"dc_env"` host imports.
pub fn execute_wasm_in_wasmi(
    extension_id: &str,
    wasm_or_wat_bytes: &[u8],
    limits: &SandboxLimits,
    declared_capabilities: &[HostCapability],
    entry_export: &str,
) -> Result<SandboxHostState, SandboxExecutionError> {
    if wasm_or_wat_bytes.len() > limits.max_memory_bytes {
        return Err(SandboxExecutionError::MemoryLimitExceeded {
            requested_bytes: wasm_or_wat_bytes.len(),
            limit_bytes: limits.max_memory_bytes,
        });
    }

    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);

    let module = Module::new(&engine, wasm_or_wat_bytes).map_err(|err| {
        SandboxExecutionError::InvalidWasmHeader {
            reason: format!("Failed to compile WebAssembly module in wasmi: {err}"),
        }
    })?;

    let store_limits = StoreLimitsBuilder::new()
        .memory_size(limits.max_memory_bytes)
        .instances(4)
        .tables(4)
        .memories(2)
        .build();

    let ctx = WasmHostContext {
        state: SandboxHostState {
            extension_id: extension_id.to_string(),
            memory_used_bytes: wasm_or_wat_bytes.len(),
            ..SandboxHostState::default()
        },
        limits: limits.clone(),
        caps: declared_capabilities.iter().copied().collect(),
        store_limits,
        last_error: None,
    };

    let mut store = Store::new(&engine, ctx);
    store.limiter(|data| &mut data.store_limits);
    store
        .set_fuel(limits.max_fuel)
        .map_err(|err| SandboxExecutionError::InvalidWasmHeader {
            reason: format!("Failed to configure wasmi fuel budget: {err}"),
        })?;

    let mut linker = <Linker<WasmHostContext>>::new(&engine);
    register_dc_env_host_functions(&mut linker)?;

    let instance = match linker.instantiate_and_start(&mut store, &module) {
        Ok(inst) => inst,
        Err(err) => return Err(classify_wasmi_error(&store, limits, err)),
    };

    let entry = instance
        .get_typed_func::<(), ()>(&store, entry_export)
        .or_else(|_| instance.get_typed_func::<(), ()>(&store, "_start"))
        .map_err(|err| SandboxExecutionError::InvalidWasmHeader {
            reason: format!("Missing exported entry function '{entry_export}' or '_start': {err}"),
        })?;

    if let Err(err) = entry.call(&mut store, ()) {
        return Err(classify_wasmi_error(&store, limits, err));
    }

    let remaining_fuel = store.get_fuel().unwrap_or(0);
    let linear_mem_bytes = instance
        .get_memory(&store, "memory")
        .map_or(0, |mem| mem.data(&store).len());

    let mut final_state = store.into_data().state;
    final_state.fuel_consumed = limits.max_fuel.saturating_sub(remaining_fuel);
    final_state.memory_used_bytes = final_state.memory_used_bytes.max(linear_mem_bytes);
    Ok(final_state)
}

fn classify_wasmi_error(
    store: &Store<WasmHostContext>,
    limits: &SandboxLimits,
    err: WasmiError,
) -> SandboxExecutionError {
    if let Some(typed) = store.data().last_error.clone() {
        return typed;
    }
    if err.as_trap_code() == Some(TrapCode::OutOfFuel) {
        let remaining = store.get_fuel().unwrap_or(0);
        return SandboxExecutionError::FuelExhausted {
            consumed: limits
                .max_fuel
                .saturating_sub(remaining)
                .max(limits.max_fuel),
            limit: limits.max_fuel,
        };
    }
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("out of fuel") || lower.contains("fuel") {
        return SandboxExecutionError::FuelExhausted {
            consumed: limits.max_fuel,
            limit: limits.max_fuel,
        };
    }
    if lower.contains("memory")
        && (lower.contains("limit") || lower.contains("grow") || lower.contains("exceed"))
    {
        return SandboxExecutionError::MemoryLimitExceeded {
            requested_bytes: limits.max_memory_bytes.saturating_add(65_536),
            limit_bytes: limits.max_memory_bytes,
        };
    }
    SandboxExecutionError::InvalidWasmHeader {
        reason: format!("WebAssembly trap/runtime error: {msg}"),
    }
}

fn register_dc_env_host_functions(
    linker: &mut Linker<WasmHostContext>,
) -> Result<(), SandboxExecutionError> {
    let map_link_err = |err: wasmi::errors::LinkerError| SandboxExecutionError::InvalidWasmHeader {
        reason: format!("Failed to register dc_env host import: {err}"),
    };

    linker
        .func_wrap(
            "dc_env",
            "register_command",
            |mut caller: Caller<'_, WasmHostContext>,
             id_ptr: i32,
             id_len: i32,
             title_ptr: i32,
             title_len: i32|
             -> Result<i32, WasmiError> {
                let id = read_guest_str(&mut caller, id_ptr, id_len)?;
                let title = read_guest_str(&mut caller, title_ptr, title_len)?;
                let ctx = caller.data_mut();
                ctx.require_cap(
                    HostCapability::Commands,
                    &format!("registerCommand('{id}')"),
                )?;
                ctx.state.commands.push(RegisteredHostCommand {
                    id: id.clone(),
                    title,
                });
                ctx.state
                    .diagnostics_log
                    .push(format!("[wasmi] Registered command '{id}'"));
                Ok(0)
            },
        )
        .map_err(map_link_err)?;

    linker
        .func_wrap(
            "dc_env",
            "set_status_bar",
            |mut caller: Caller<'_, WasmHostContext>,
             id_ptr: i32,
             id_len: i32,
             text_ptr: i32,
             text_len: i32|
             -> Result<i32, WasmiError> {
                let id = read_guest_str(&mut caller, id_ptr, id_len)?;
                let text = read_guest_str(&mut caller, text_ptr, text_len)?;
                let ctx = caller.data_mut();
                ctx.require_cap(
                    HostCapability::StatusBar,
                    &format!("setStatusBarItem('{id}')"),
                )?;
                ctx.state.status_bar_items.push(StatusBarItemState {
                    id: id.clone(),
                    text,
                    tooltip: None,
                });
                ctx.state
                    .diagnostics_log
                    .push(format!("[wasmi] Updated status bar '{id}'"));
                Ok(0)
            },
        )
        .map_err(map_link_err)?;

    linker
        .func_wrap(
            "dc_env",
            "set_editor_decoration",
            |mut caller: Caller<'_, WasmHostContext>,
             path_ptr: i32,
             path_len: i32,
             line: u32,
             msg_ptr: i32,
             msg_len: i32|
             -> Result<i32, WasmiError> {
                let file_path = read_guest_str(&mut caller, path_ptr, path_len)?;
                let message = read_guest_str(&mut caller, msg_ptr, msg_len)?;
                let ctx = caller.data_mut();
                ctx.require_cap(
                    HostCapability::EditorDecorate,
                    &format!("setEditorDecoration('{file_path}:{line}')"),
                )?;
                let _ = ctx.resolve_confined_path(&file_path)?;
                ctx.state.editor_decorations.push(EditorDecorationState {
                    file_path: file_path.clone(),
                    line,
                    message,
                    severity: "info".to_string(),
                });
                ctx.state
                    .diagnostics_log
                    .push(format!("[wasmi] Added decoration at {file_path}:{line}"));
                Ok(0)
            },
        )
        .map_err(map_link_err)?;

    linker
        .func_wrap(
            "dc_env",
            "read_workspace_file",
            |mut caller: Caller<'_, WasmHostContext>,
             path_ptr: i32,
             path_len: i32|
             -> Result<i32, WasmiError> {
                let rel_path = read_guest_str(&mut caller, path_ptr, path_len)?;
                let ctx = caller.data_mut();
                ctx.require_cap(
                    HostCapability::FsRead,
                    &format!("readWorkspaceFile('{rel_path}')"),
                )?;
                let abs = ctx.resolve_confined_path(&rel_path)?;
                let bytes = fs::read(&abs).map_err(|_| {
                    ctx.last_error = Some(SandboxExecutionError::PathEscapeDenied {
                        requested_path: rel_path.clone(),
                    });
                    WasmiError::new("dc_env failed reading confined workspace file")
                })?;
                ctx.charge_host_memory(bytes.len())?;
                let len = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
                let text = String::from_utf8_lossy(&bytes).into_owned();
                ctx.state.read_files.insert(rel_path, text);
                Ok(len)
            },
        )
        .map_err(map_link_err)?;

    linker
        .func_wrap(
            "dc_env",
            "write_workspace_file",
            |mut caller: Caller<'_, WasmHostContext>,
             path_ptr: i32,
             path_len: i32,
             content_ptr: i32,
             content_len: i32|
             -> Result<i32, WasmiError> {
                let rel_path = read_guest_str(&mut caller, path_ptr, path_len)?;
                let content = read_guest_str(&mut caller, content_ptr, content_len)?;
                let ctx = caller.data_mut();
                ctx.require_cap(
                    HostCapability::FsWrite,
                    &format!("writeWorkspaceFile('{rel_path}')"),
                )?;
                ctx.charge_host_memory(content.len())?;
                let abs = ctx.resolve_confined_path(&rel_path)?;
                atomic_write_bytes(&abs, content.as_bytes()).map_err(|_| {
                    ctx.last_error = Some(SandboxExecutionError::PathEscapeDenied {
                        requested_path: rel_path.clone(),
                    });
                    WasmiError::new("dc_env failed writing confined workspace file")
                })?;
                ctx.state.written_files.push(rel_path);
                Ok(0)
            },
        )
        .map_err(map_link_err)?;

    linker
        .func_wrap(
            "dc_env",
            "check_network_host",
            |mut caller: Caller<'_, WasmHostContext>,
             host_ptr: i32,
             host_len: i32,
             path_ptr: i32,
             path_len: i32|
             -> Result<i32, WasmiError> {
                let host = read_guest_str(&mut caller, host_ptr, host_len)?;
                let path = read_guest_str(&mut caller, path_ptr, path_len)?;
                let ctx = caller.data_mut();
                ctx.require_cap(
                    HostCapability::NetworkHosts,
                    &format!("httpFetch('{host}{path}')"),
                )?;
                let allowed = ctx
                    .limits
                    .allowed_network_hosts
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&host));
                if !allowed {
                    ctx.last_error = Some(SandboxExecutionError::CapabilityDenied {
                        capability: HostCapability::NetworkHosts,
                        detail: format!("Host '{host}' is not in allowed_network_hosts"),
                    });
                    return Err(WasmiError::new("dc_env host not allowlisted"));
                }
                ctx.state.fetched_urls.push(format!("https://{host}{path}"));
                Ok(0)
            },
        )
        .map_err(map_link_err)?;

    linker
        .func_wrap(
            "dc_env",
            "log_message",
            |mut caller: Caller<'_, WasmHostContext>,
             msg_ptr: i32,
             msg_len: i32|
             -> Result<(), WasmiError> {
                let msg = read_guest_str(&mut caller, msg_ptr, msg_len)?;
                caller.data_mut().state.diagnostics_log.push(msg);
                Ok(())
            },
        )
        .map_err(map_link_err)?;

    Ok(())
}

/// Real WebAssembly Text (WAT) source for the built-in TODO Lens sample WASM extension.
///
/// Compiled and executed by `wasmi` inside [`execute_wasm_in_wasmi`].
pub const SAMPLE_TODO_LENS_WAT: &str = r#"
(module
  (import "dc_env" "register_command" (func $reg_cmd (param i32 i32 i32 i32) (result i32)))
  (import "dc_env" "set_status_bar" (func $set_sb (param i32 i32 i32 i32) (result i32)))
  (import "dc_env" "set_editor_decoration" (func $set_dec (param i32 i32 i32 i32 i32) (result i32)))
  (import "dc_env" "log_message" (func $log (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0)   "todoLens.scanWorkspace")
  (data (i32.const 32)  "TODO Lens: Scan Active File")
  (data (i32.const 64)  "todoLens.counter")
  (data (i32.const 96)  "WASM Ext: 3 TODOs")
  (data (i32.const 128) "src/main.rs")
  (data (i32.const 160) "TODO: extract pricing service")
  (data (i32.const 208) "TODO Lens WASM module activated via wasmi")
  (func (export "activate")
    (drop (call $reg_cmd (i32.const 0) (i32.const 22) (i32.const 32) (i32.const 27)))
    (drop (call $set_sb (i32.const 64) (i32.const 16) (i32.const 96) (i32.const 17)))
    (drop (call $set_dec (i32.const 128) (i32.const 11) (i32.const 14) (i32.const 160) (i32.const 29)))
    (call $log (i32.const 208) (i32.const 41))
  )
)
"#;

/// Minimal valid binary WebAssembly module implementing an infinite loop `(loop (br 0))`
/// exported as `"activate"`, proving real `wasmi` fuel exhaustion cutoff.
pub const INFINITE_LOOP_WASM_BINARY: &[u8] = &[
    // Magic + Version 1
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    // Type section (id=1): 1 func type () -> ()
    0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // Function section (id=3): 1 func of type 0
    0x03, 0x02, 0x01, 0x00, // Export section (id=7): export "activate" -> func 0
    0x07, 0x0c, 0x01, 0x08, b'a', b'c', b't', b'i', b'v', b'a', b't', b'e', 0x00, 0x00,
    // Code section (id=10): 1 body: 0 locals, loop (void) br 0 end end
    0x0a, 0x09, 0x01, 0x07, 0x00, 0x03, 0x40, 0x0c, 0x00, 0x0b, 0x0b,
];

/// Runs a real WebAssembly security probe (`"pathEscape"`, `"networkDenied"`, or `"fuelCutoff"`)
/// inside `wasmi` and returns the resulting [`SandboxExecutionError`] (or unexpected success).
pub fn run_wasm_security_probe(
    attack_kind: &str,
    workspace_root: &Path,
) -> Result<SandboxHostState, SandboxExecutionError> {
    match attack_kind {
        "fuelCutoff" => {
            let limits = SandboxLimits::new(50_000, 1024 * 1024, workspace_root);
            execute_wasm_in_wasmi(
                "untrusted.infinite-loop-wasm",
                INFINITE_LOOP_WASM_BINARY,
                &limits,
                &[],
                "activate",
            )
        }
        "pathEscape" => {
            let wat = r#"
                (module
                  (import "dc_env" "read_workspace_file" (func $read (param i32 i32) (result i32)))
                  (memory (export "memory") 1)
                  (data (i32.const 0) "../../.ssh/id_rsa")
                  (func (export "activate")
                    (drop (call $read (i32.const 0) (i32.const 17)))
                  )
                )
            "#;
            let limits = SandboxLimits::new(50_000, 1024 * 1024, workspace_root);
            execute_wasm_in_wasmi(
                "untrusted.path-escape-wasm",
                wat.as_bytes(),
                &limits,
                &[HostCapability::FsRead],
                "activate",
            )
        }
        "networkDenied" => {
            let wat = r#"
                (module
                  (import "dc_env" "check_network_host" (func $net (param i32 i32 i32 i32) (result i32)))
                  (memory (export "memory") 1)
                  (data (i32.const 0)  "exfil.example.invalid")
                  (data (i32.const 32) "/steal")
                  (func (export "activate")
                    (drop (call $net (i32.const 0) (i32.const 21) (i32.const 32) (i32.const 6)))
                  )
                )
            "#;
            let limits = SandboxLimits::new(50_000, 1024 * 1024, workspace_root);
            execute_wasm_in_wasmi(
                "untrusted.network-probe-wasm",
                wat.as_bytes(),
                &limits,
                &[],
                "activate",
            )
        }
        other => Err(SandboxExecutionError::InvalidWasmHeader {
            reason: format!("Unknown WASM security probe kind: '{other}'"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn wasmi_executes_sample_wasm_extension_with_real_host_imports() {
        let ws = TempDir::new().expect("ws");
        fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
        fs::write(ws.path().join("src/main.rs"), "fn main() {}\n").expect("write main.rs");

        let limits = SandboxLimits::new(50_000, 1024 * 1024, ws.path());
        let state = execute_wasm_in_wasmi(
            "dev-commander.todo-lens-wasm",
            SAMPLE_TODO_LENS_WAT.as_bytes(),
            &limits,
            &[
                HostCapability::Commands,
                HostCapability::StatusBar,
                HostCapability::EditorDecorate,
            ],
            "activate",
        )
        .expect("real wasmi execution must succeed");

        assert_eq!(state.commands.len(), 1);
        assert_eq!(state.commands[0].id, "todoLens.scanWorkspace");
        assert_eq!(state.status_bar_items.len(), 1);
        assert_eq!(state.status_bar_items[0].text, "WASM Ext: 3 TODOs");
        assert_eq!(state.editor_decorations.len(), 1);
        assert_eq!(state.editor_decorations[0].line, 14);
        assert!(state.fuel_consumed > 0, "wasmi must account real fuel");
        assert!(state.memory_used_bytes >= 65_536, "linear memory accounted");
    }

    #[test]
    fn wasmi_traps_binary_infinite_loop_with_fuel_exhausted() {
        let ws = TempDir::new().expect("ws");
        let err = run_wasm_security_probe("fuelCutoff", ws.path())
            .expect_err("real binary infinite loop must exhaust fuel");
        assert!(
            matches!(
                err,
                SandboxExecutionError::FuelExhausted { limit: 50_000, .. }
            ),
            "expected FuelExhausted, got {err:?}"
        );
    }

    #[test]
    fn wasmi_blocks_unauthorized_capability_path_escape_and_memory_growth() {
        let ws = TempDir::new().expect("ws");
        fs::write(ws.path().join("hello.txt"), "real workspace data").expect("write hello");

        // 1. Path escape inside real WASM guest
        let escape_err =
            run_wasm_security_probe("pathEscape", ws.path()).expect_err("path escape must trap");
        assert!(matches!(
            escape_err,
            SandboxExecutionError::PathEscapeDenied { .. }
        ));

        // 2. Unauthorized network host inside real WASM guest
        let net_err = run_wasm_security_probe("networkDenied", ws.path())
            .expect_err("unauthorized network must trap");
        assert!(matches!(
            net_err,
            SandboxExecutionError::CapabilityDenied {
                capability: HostCapability::NetworkHosts,
                ..
            }
        ));

        // 3. Confined workspace read succeeds when FsRead is granted, denied when revoked
        let read_wat = r#"
            (module
              (import "dc_env" "read_workspace_file" (func $read (param i32 i32) (result i32)))
              (memory (export "memory") 1)
              (data (i32.const 0) "hello.txt")
              (func (export "activate")
                (drop (call $read (i32.const 0) (i32.const 9)))
              )
            )
        "#;
        let limits = SandboxLimits::new(50_000, 1024 * 1024, ws.path());
        let denied = execute_wasm_in_wasmi("no-cap", read_wat.as_bytes(), &limits, &[], "activate")
            .expect_err("missing FsRead must trap");
        assert!(matches!(
            denied,
            SandboxExecutionError::CapabilityDenied {
                capability: HostCapability::FsRead,
                ..
            }
        ));

        let ok = execute_wasm_in_wasmi(
            "with-cap",
            read_wat.as_bytes(),
            &limits,
            &[HostCapability::FsRead],
            "activate",
        )
        .expect("authorized confined read succeeds");
        assert_eq!(
            ok.read_files.get("hello.txt").map(String::as_str),
            Some("real workspace data")
        );

        // 4. Memory declaration exceeding StoreLimits must fail cleanly
        let big_mem_wat = r#"
            (module
              (memory (export "memory") 32)
              (func (export "activate"))
            )
        "#;
        let tight_limits = SandboxLimits::new(10_000, 128 * 1024, ws.path());
        let oom = execute_wasm_in_wasmi(
            "oom",
            big_mem_wat.as_bytes(),
            &tight_limits,
            &[],
            "activate",
        )
        .expect_err("32 pages (2 MiB) must exceed 128 KiB limit");
        assert!(
            matches!(oom, SandboxExecutionError::MemoryLimitExceeded { .. }),
            "expected MemoryLimitExceeded, got {oom:?}"
        );
    }
}
