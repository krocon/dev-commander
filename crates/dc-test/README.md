# dc-test

Multi-framework test discovery (Vitest, Jest, Cargo, pytest, Go), streaming runner parsers, Live Unit Testing watcher, and line coverage mapping.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-test`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `discovery.rs`, `runner.rs`, `parsers.rs` - Framework test tree discovery, execution, and output parsing
- `live.rs`, `coverage.rs`, `models.rs` - Incremental Live Unit Testing, gutter coverage, and test DTOs

## Verification

```bash
cargo test -p dc-test
cargo clippy -p dc-test --all-targets -- -D warnings
```
