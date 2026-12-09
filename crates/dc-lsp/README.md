# dc-lsp

Language Server Protocol (LSP 3.17) multi-server orchestrator, auto-discovery, isolated installer, workspace edit preview/apply, and semantic token decoding.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-lsp`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-editor-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `lib.rs`, `client.rs`, `protocol.rs`, `position.rs` - Multi-server lifecycle, JSON-RPC client, and UTF-16 position mapping
- `discovery.rs`, `registry.rs`, `installer.rs`, `custom.rs` - Built-in server catalog, isolated installs, and `.dc/lsp.json` custom servers
- `java_env.rs`, `python_env.rs` - JDK/jdtls and Python virtualenv detection
- `semantic_tokens.rs`, `workspace_edit.rs` - Semantic token decoding and safe transactional workspace edits

## Verification

```bash
cargo test -p dc-lsp
cargo clippy -p dc-lsp --all-targets -- -D warnings
```
