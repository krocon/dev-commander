# dc-ext

Declarative extension/plugin registry, Open VSX marketplace client, VS Code/WebStorm importer, language pack registry, and WASM host scaffolding.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-ext`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-editor-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `registry.rs`, `host.rs`, `wasm_runtime.rs` - Extension manifest validation, activation, and sandboxed runtime
- `marketplace.rs`, `open_vsx.rs` - Extension search, metadata, and isolated installation
- `importer.rs`, `language_packs.rs`, `models.rs` - Settings/snippet/theme import and language pack management

## Verification

```bash
cargo test -p dc-ext
cargo clippy -p dc-ext --all-targets -- -D warnings
```
