# dc-cli

Cross-platform `dc` command-line launcher and extension authoring CLI for Dev Commander.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-cli`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-ext`, `dc-mcp`
- **Entry point**: `src/main.rs`

## Main Modules

- `main.rs` - CLI argument parsing, IDE launch/open dispatch, MCP bridge commands, and extension scaffolding/validation

## Verification

```bash
cargo test -p dc-cli
cargo clippy -p dc-cli --all-targets -- -D warnings
```
