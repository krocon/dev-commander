# dc-remote-server (`dc-server`)

Headless, Tauri-free remote workspace server binary (`dc-server`) for Dev Commander over SSH stdio, Dev Containers (`docker exec`), WSL (`wsl.exe`), and direct stdio.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate & binary (`crates/dc-remote-server`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-remote`, `dc-editor-core`, `dc-git`, `dc-shell`, `dc-lsp`, `dc-test`, `dc-debug`, `dc-ai`, `dc-acp`, `dc-index`
- **Entry points**: `src/lib.rs`, `src/main.rs` (`dc-server`)

## Main Modules

- `state.rs` - Server state, strict workspace confinement, trust gate, and LSP Rope synchronization
- `handlers_fs_editor.rs` - Handshake, directory browser, confined FS, Rope editor sessions, dirty re-hydration, and streaming workspace search
- `handlers_dev_tools.rs` - Git, PTY shell streaming, LSP orchestration, test runner, debug adapter discovery, and remote listening ports
- `handlers_agents.rs` - Remote built-in agent tool execution (`.dcaiignore` + redaction + sandbox, zero API keys on server) and remote ACP host tunneling

## Verification

```bash
cargo test -p dc-remote-server
cargo clippy -p dc-remote-server --all-targets -- -D warnings
```
