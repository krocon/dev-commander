# Third-Party Notices - Dev Commander

Dev Commander is licensed under the MIT License and builds upon the following open-source projects:

| Project / Crate / Package | License | Attribution / Role |
|---|---|---|
| `krocon/editlicious` (`ed-core`) | MIT | Starting architecture for `crates/dc-editor-core` (Rope, viewport frames, undo, encodings, decorations) |
| Angular (`@angular/*`) | MIT | Zoneless frontend framework (Angular 22) |
| Tauri (`tauri`, `@tauri-apps/*`) | MIT / Apache-2.0 | Native cross-platform desktop runtime & IPC |
| GuiExpert Table (`@guiexpert/table`, `@guiexpert/angular-table`) | MIT | Virtualized high-volume tables & tree-tables |
| `ropey` | MIT | High-performance UTF-8 text rope |
| Tree-sitter (`tree-sitter`, `tree-sitter-typescript`, `tree-sitter-javascript`, `tree-sitter-rust`, `tree-sitter-python`, `tree-sitter-java`, `tree-sitter-json`, `tree-sitter-html`, `tree-sitter-css`, `tree-sitter-sequel`, `tree-sitter-md`) | MIT | Incremental AST parsing, syntax highlighting, outline, folding, smart selection, and AST refactoring in `crates/dc-editor-core` and `crates/dc-index` |
| `encoding_rs` & `chardetng` | MIT / Apache-2.0 / MPL-2.0 | Legacy encoding decode/encode & charset detection |
| `portable-pty` | MIT | Cross-platform pseudo-terminal (PTY) engine |
| xterm.js (`@xterm/xterm`, `@xterm/addon-fit`, `@xterm/addon-web-links`, `@xterm/addon-search`) | MIT | Full VT100/xterm terminal emulator, dynamic viewport fitting, link detection, and scrollback search |
| `similar` | Apache-2.0 | Myers / Patience / LCS diff engine |
| `ignore` & `regex` | MIT / Apache-2.0 | Parallel `.gitignore`-aware workspace search |
| `notify` | CC0-1.0 / Artistic-2.0 | Cross-platform filesystem watcher |
| `rusqlite` (bundled SQLite) | MIT / Public Domain | Native embedded SQLite engine |
| `sqlx` | MIT / Apache-2.0 | Pure-Rust async PostgreSQL & MySQL drivers with `rustls` TLS in `crates/dc-sql` |
| `yaml_serde` | MIT / Apache-2.0 | Full YAML 1.2 Serde parser with anchor/merge-key support for Docker Compose in `crates/dc-docker` |
| `reqwest` & `rustls` | MIT / Apache-2.0 / ISC | Native Rust async HTTP/1.1, HTTP/2, TLS (`rustls`), gzip/brotli/deflate, streaming, and cookie-jar client |
| `tokio`, `serde`, `serde_json`, `sha2` | MIT / Apache-2.0 | Async runtime, serialization, content hashing |
| Playwright (`@playwright/test`) & `axe-core` (`@axe-core/playwright`) | Apache-2.0 / MPL-2.0 | End-to-end browser verification & automated WCAG AA accessibility auditing |
| `toml` (Rust TOML parser) | MIT OR Apache-2.0 | Standards-compliant `Cargo.toml` manifest & dependency graph parsing in `dc-arch` |
| `tokio-tungstenite` & `futures-util` | MIT / Apache-2.0 | Pure-Rust async WebSocket client/server (`rustls`) for Chrome DevTools Protocol (CDP), V8 Inspector live profiling, and Live Share collaboration |
| `wasmi` | MIT / Apache-2.0 | Pure-Rust WebAssembly interpreter with deterministic fuel metering and memory limits for `crates/dc-ext` sandboxed extensions |
| `zip` (`zip-rs`) | MIT | Pure-Rust `.vsix` / `.zip` archive extraction for Open VSX marketplace packages in `crates/dc-ext` |
| `ts-rs` | MIT | Compile-time Rust-to-TypeScript IPC DTO type generation for verified frontend/backend contracts |
| `flate2` & `tar` | MIT / Apache-2.0 | Pure-Rust gzip (`zlib-rs`) and tar archive extraction for verified debug adapter installs in `crates/dc-debug` |
| `typescript-language-server` | Apache-2.0 | Live TypeScript/JavaScript Language Server used in desktop E2E verification (`e2e/desktop/`) |
| `agent-client-protocol` & `agent-client-protocol-schema` | Apache-2.0 | Official Rust SDK and protocol v1 wire schema for the Agent Client Protocol (ACP) host in `crates/dc-acp` |

## Optional User-Installed Debug Adapters (Adapter Registry)

Dev Commander does **not** bundle proprietary debuggers. Users may explicitly confirm and install the following pinned, SHA-256-verified open-source debug adapters into their local IDE configuration directory (`crates/dc-debug/data/adapters.json`):

| Debug Adapter | Version (Pinned) | Verified Upstream License | Upstream Repository |
|---|---|---|---|
| `vscode-js-debug` (`js-debug-dap`) | `1.140.1` | MIT | `https://github.com/microsoft/vscode-js-debug` |
| `debugpy` | `1.8.22` | MIT | `https://github.com/microsoft/debugpy` |
| `codelldb` | `1.12.3` | MIT | `https://github.com/vadimcn/codelldb` |
| `lldb-dap` (LLVM / Xcode system binary) | system | Apache-2.0 WITH LLVM-exception | `https://lldb.llvm.org/` |
| `delve` (`dlv dap`) | `1.27.2` | MIT | `https://github.com/go-delve/delve` |
| `vscode-java-debug` / `java-debug` (`jdtls` bundle) | `0.60.0` (server plugin `0.53.2`) | MIT (extension) / EPL-1.0 (`microsoft/java-debug` server JAR) | `https://github.com/microsoft/java-debug` |
