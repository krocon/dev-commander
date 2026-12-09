# dc-core

Foundation crate shared across the entire Cargo workspace: domain errors (`FsError`), atomic filesystem I/O, settings, keymaps, themes, workspace/project search, bookmarks, local history, and workspace trust/security.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-core`). Must never depend on `tauri`.
- **Workspace dependencies**: None (leaf crate)
- **Entry point**: `src/lib.rs`

## Main Modules

- `error.rs`, `fs.rs`, `fs_ops.rs`, `ignore_files.rs` - Error hierarchy, safe path validation, atomic writes, and `.gitignore` handling
- `workspace.rs`, `workspace_multi.rs`, `packages.rs`, `tasks.rs`, `editor_tabs.rs` - Multi-root project trees, package scripts, and task runners
- `settings.rs`, `keymap.rs`, `theme.rs`, `layout.rs`, `profiles.rs`, `editorconfig.rs` - Persistence for IDE settings, keymaps, themes, and layouts
- `search.rs`, `refactor.rs`, `bookmarks.rs`, `todos.rs`, `local_history.rs`, `recovery.rs`, `scratches.rs` - Workspace search, refactoring, snapshots, and crash recovery
- `security.rs`, `diagnostics.rs`, `external_terminal.rs`, `cli.rs`, `app_info.rs` - Workspace trust store, diagnostics, and OS helpers

## Verification

```bash
cargo test -p dc-core
cargo clippy -p dc-core --all-targets -- -D warnings
```
