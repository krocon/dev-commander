# dc-collab

Real-time collaborative editing CRDT engine, peer session management, and LAN/relay transport.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-collab`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `crdt.rs` - Conflict-free replicated text/cursor state
- `session.rs` - Room lifecycle, participant presence, and follow mode
- `network.rs` - Peer transport and message framing

## Verification

```bash
cargo test -p dc-collab
cargo clippy -p dc-collab --all-targets -- -D warnings
```
