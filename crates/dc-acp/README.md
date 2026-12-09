# dc-acp

Tauri-free Agent Client Protocol (ACP) host, external agent registry, process lifecycle, terminal bridge, and MCP forwarding for Dev Commander.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-acp`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-ai`, `dc-core`, `dc-diff`, `dc-shell`
- **Entry point**: `src/lib.rs (plus test fixture binary `src/bin/dc-fake-acp-agent.rs`)`

## Main Modules

- `client.rs` - JSON-RPC ACP client session over stdio
- `host.rs` - Host tool callbacks (filesystem, diff, terminal, approvals)
- `manager.rs` - Multi-session lifecycle and event routing
- `mcp_bridge.rs` - Bridges IDE MCP servers into external ACP agents
- `process.rs`, `registry.rs`, `terminal.rs`, `models.rs` - Agent discovery, spawning, PTY bridging, and DTOs

## Verification

```bash
cargo test -p dc-acp
cargo clippy -p dc-acp --all-targets -- -D warnings
```
