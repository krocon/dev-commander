# dc-editor-core

High-performance Rope-backed Super-Editor engine powering viewport frame rendering, multi-cursor editing, Tree-sitter syntax/folding, AST analysis, Vim mode, structured JSON/XML/HTML/Markdown modes, and completion heuristics.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-editor-core`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `document.rs`, `session.rs`, `ops.rs`, `vscode_ops.rs` - Rope buffer, viewport frame slicing, undo/redo, and multi-cursor operations
- `ast/` - Modularized structural AST engine (`mod.rs`, `types.rs`, `helpers.rs`, `parsers_code.rs`, `parsers_markup.rs`, `operations.rs`, `tests.rs`)
- `treesitter.rs`, `highlight.rs`, `semantic.rs`, `folding.rs`, `sticky.rs`, `brackets.rs`, `gutter.rs`, `deco.rs` - Syntax highlighting, folding, sticky scroll, and decorations
- `vim.rs`, `search.rs`, `ssr.rs`, `snippets.rs`, `postfix.rs`, `expected_type.rs`, `hippie.rs`, `path_completion.rs`, `statement_complete.rs` - Vim modal engine, search/SSR, and local completion engines
- `structured/`, `language_pack.rs`, `text_safety.rs`, `read_only_encoding.rs`, `spellcheck.rs`, `web_studio.rs`, `extras.rs` - Structured editors, language packs, bidi/encoding safety, and spellcheck

## Verification

```bash
cargo test -p dc-editor-core
cargo clippy -p dc-editor-core --all-targets -- -D warnings
```
