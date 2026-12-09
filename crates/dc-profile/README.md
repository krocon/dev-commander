# dc-profile

CPU flamegraph, heap snapshot, V8 Inspector capture, and IDE self-profiling engine.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-profile`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `cpu.rs`, `heap.rs` - CPU profile / flamegraph aggregation and heap allocation analysis
- `v8_capture.rs`, `self_profiler.rs`, `models.rs` - V8 Inspector sampling, internal telemetry, and profiler DTOs

## Verification

```bash
cargo test -p dc-profile
cargo clippy -p dc-profile --all-targets -- -D warnings
```
