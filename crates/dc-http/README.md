# dc-http

Native HTTP/REST/GraphQL client, `.http` scratch file parser, environment variable resolution, OpenAPI explorer, and cURL/code generator.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-http`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `client.rs` - Async HTTP execution with timing, headers, and response formatting
- `parser.rs`, `env.rs` - `.http` request block parser and environment substitution
- `api_explorer.rs`, `codegen.rs`, `models.rs` - OpenAPI schema browsing and client snippet generation

## Verification

```bash
cargo test -p dc-http
cargo clippy -p dc-http --all-targets -- -D warnings
```
