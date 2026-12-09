# dc-docker

Docker CLI/Engine client, Docker Compose parser/controller, and OCI Container Registry explorer.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-docker`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `client.rs` - Container, image, volume, network, logs, and exec operations
- `parser.rs` - `Dockerfile` and `docker-compose.yml` parsing
- `registry.rs`, `models.rs` - Container registry browsing and Docker DTOs

## Verification

```bash
cargo test -p dc-docker
cargo clippy -p dc-docker --all-targets -- -D warnings
```
