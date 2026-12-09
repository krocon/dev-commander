# dc-diff

2-way file diff (Myers/Patience/Histogram), 3-way merge & conflict resolution, and directory comparison engine.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-diff`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `diff.rs` - Line and inline word/character diff algorithms and unified patch output
- `merge.rs` - 3-way base/left/right merge and conflict chunk resolution
- `dir_diff.rs` - Recursive directory tree comparison with hash/size/mtime status

## Verification

```bash
cargo test -p dc-diff
cargo clippy -p dc-diff --all-targets -- -D warnings
```
