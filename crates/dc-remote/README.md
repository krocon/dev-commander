# dc-remote

SSH remote workspace transport and Dev Container (`devcontainer.json`) inspection/lifecycle engine.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-remote`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `ssh.rs` - SSH host discovery, remote command execution, and remote filesystem ops
- `devcontainer.rs` - Dev Container configuration parsing and container attach

## Verification

```bash
cargo test -p dc-remote
cargo clippy -p dc-remote --all-targets -- -D warnings
```
