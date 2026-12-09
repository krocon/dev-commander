# dc-debug

Debug Adapter Protocol (DAP) client, launch configuration parser, breakpoint store, adapter registry/installer, and deterministic mock adapter.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-debug`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `client/` - Modularized DAP client (`mod.rs`, `types.rs`, `transport.rs`, `dispatch.rs`, `execution.rs`, `inspection.rs`, `tests.rs`)
- `protocol.rs`, `transport.rs`, `models.rs` - DAP wire messages and stdio/socket framing
- `session_manager.rs`, `breakpoints.rs`, `launch.rs`, `advanced.rs` - Multi-session management, conditional/log breakpoints, and `launch.json`
- `registry.rs`, `installer.rs`, `mock.rs` - Adapter discovery/installation and test mock adapter

## Verification

```bash
cargo test -p dc-debug
cargo clippy -p dc-debug --all-targets -- -D warnings
```
