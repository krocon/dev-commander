# dc-shell

Cross-platform PTY shell engine (bash, zsh, fish, pwsh, cmd), ANSI/VT100 parser, and AI CLI profile registry.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-shell`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `pty.rs` - Native PTY spawn, resize, write, and streaming output via `portable-pty`
- `ansi.rs` - ANSI/VT100 escape sequence parsing and terminal state
- `profiles.rs` - OS shell auto-detection and AI CLI launcher profiles

## Verification

```bash
cargo test -p dc-shell
cargo clippy -p dc-shell --all-targets -- -D warnings
```
