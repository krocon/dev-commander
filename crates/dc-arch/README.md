# dc-arch

Architecture dependency graph extractor, cycle/coupling algorithms, and Mermaid/DOT/JSON exporters.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-arch`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-index`
- **Entry point**: `src/lib.rs`

## Main Modules

- `extractor.rs` - Extracts workspace module/crate/package dependency graphs
- `algorithms.rs` - Cycle detection, fan-in/fan-out, and layer violation metrics
- `export.rs` - Mermaid, Graphviz DOT, and JSON graph export
- `models.rs` - Graph node, edge, and metrics DTOs

## Verification

```bash
cargo test -p dc-arch
cargo clippy -p dc-arch --all-targets -- -D warnings
```
