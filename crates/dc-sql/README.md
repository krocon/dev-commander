# dc-sql

SQL database engine with native SQLite execution, Postgres/MySQL driver abstractions, schema introspection, query history, and CSV/JSON export.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-sql`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `engine.rs`, `drivers.rs` - Connection management, query execution, and dialect adapters
- `sql_tools.rs`, `models.rs` - Schema introspection, formatting, export, and SQL DTOs

## Verification

```bash
cargo test -p dc-sql
cargo clippy -p dc-sql --all-targets -- -D warnings
```
