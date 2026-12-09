# dc-mcp

Model Context Protocol (MCP) IDE server, upgraded Streamable-HTTP/stdio client with OAuth 2.1 + PKCE, resources/prompts/elicitation, external config import, and security guards.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-mcp`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `server.rs`, `bridge.rs` - Embedded IDE MCP server and stdio bridge
- `client.rs`, `oauth.rs` - MCP client supporting tools, resources, prompts, elicitation, and OAuth PKCE
- `config_import.rs`, `security.rs`, `models.rs` - Project approval, external IDE config import, and MCP DTOs

## Verification

```bash
cargo test -p dc-mcp
cargo clippy -p dc-mcp --all-targets -- -D warnings
```
