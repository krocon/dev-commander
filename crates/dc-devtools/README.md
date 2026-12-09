# dc-devtools

Chrome DevTools Protocol (CDP) inspection client and embedded local static file server for Web Studio.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-devtools`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `cdp.rs`, `client.rs` - CDP WebSocket/HTTP protocol client (console, network, DOM, screenshot)
- `static_server.rs` - Local HTTP preview server for HTML/frontend workspaces
- `models.rs` - DevTools inspection DTOs

## Verification

```bash
cargo test -p dc-devtools
cargo clippy -p dc-devtools --all-targets -- -D warnings
```
