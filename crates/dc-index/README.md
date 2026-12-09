# dc-index

Background workspace code index, Tree-sitter symbol extractor, semantic chunking, vector/BM25 hybrid retrieval, and static code analysis.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-index`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-editor-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `store.rs`, `background.rs`, `parser.rs`, `ts_symbols.rs` - Incremental workspace indexing and symbol database
- `chunks.rs`, `embeddings.rs`, `hybrid.rs` - Semantic chunking and hybrid lexical+vector ranking for AI context
- `analysis.rs`, `models.rs` - Dead-code/safe-delete/reference analysis and index DTOs

## Verification

```bash
cargo test -p dc-index
cargo clippy -p dc-index --all-targets -- -D warnings
```
