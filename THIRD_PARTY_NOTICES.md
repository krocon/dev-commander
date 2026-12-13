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
| `reqwest`, `rustls` & `tokio-rustls` | MIT / Apache-2.0 / ISC | Native Rust async HTTP/1.1, HTTP/2, TLS (`rustls`, `tokio-rustls`, `webpki-roots`), gzip/brotli/deflate, streaming, and cookie-jar client + Live Share TLS transport (`dc-collab`, `dc-collab-relay`) |
| `ring` | ISC / OpenSSL / MIT | Constant-time cryptography (ChaCha20-Poly1305 AEAD, HKDF-SHA256, SHA-256, Ed25519) for Live Share end-to-end encryption and TLS pinning in `crates/dc-collab` and `crates/dc-collab-relay` |
| `tokio`, `serde`, `serde_json`, `sha2` | MIT / Apache-2.0 | Async runtime, serialization, content hashing |
| Playwright (`@playwright/test`) & `axe-core` (`@axe-core/playwright`) | Apache-2.0 / MPL-2.0 | End-to-end browser verification & automated WCAG AA accessibility auditing |
| `toml` (Rust TOML parser) | MIT OR Apache-2.0 | Standards-compliant `Cargo.toml` manifest & dependency graph parsing in `dc-arch` |
| `tokio-tungstenite` & `futures-util` | MIT / Apache-2.0 | Pure-Rust async WebSocket client/server (`rustls`) for Chrome DevTools Protocol (CDP), V8 Inspector live profiling, and Live Share collaboration |
| `wasmi` | MIT / Apache-2.0 | Pure-Rust WebAssembly interpreter with deterministic fuel metering and memory limits for `crates/dc-ext` sandboxed extensions |
| `zip` (`zip-rs`) | MIT | Pure-Rust `.vsix` / `.zip` archive extraction for Open VSX marketplace packages in `crates/dc-ext` |
| `ts-rs` | MIT | Compile-time Rust-to-TypeScript IPC DTO type generation for verified frontend/backend contracts |
| `flate2`, `lzma-rust2` & `tar` | MIT / Apache-2.0 | Pure-Rust gzip (`zlib-rs`), XZ (`lzma-rust2`, Apache-2.0), and tar archive extraction for verified debug adapter, language pack, and LSP server installs in `crates/dc-debug`, `crates/dc-editor-core`, and `crates/dc-lsp` |
| `wasmtime` (`wasmtime-c-api-impl`, `component-model`) | Apache-2.0 WITH LLVM-exception | Sandboxed WebAssembly JIT & Component Model (WIT v1) runtime powering Tree-sitter `.wasm` language packs in `crates/dc-editor-core` and productive WASM extensions in `crates/dc-ext` |
| `wit-component` & `wit-bindgen` (Bytecode Alliance) | Apache-2.0 WITH LLVM-exception | WebAssembly Component Model WIT encoding (`wit-component`) in `crates/dc-ext` / `dc ext build` and Rust guest WIT bindings (`wit-bindgen`) for reference/scaffolded WASM extensions |
| `tree-sitter-wasm` (`Crysthamus/tree-sitter-wasm@2.0.4`) | MIT | Reproducible SLSA L3 / Cosign prebuilt Tree-sitter `.wasm` grammars and base `.scm` queries bundled in `crates/dc-editor-core/data/language-packs/` |
| `typescript-language-server` | Apache-2.0 | Live TypeScript/JavaScript Language Server used in desktop E2E verification (`e2e/desktop/`) |
| `agent-client-protocol` & `agent-client-protocol-schema` | Apache-2.0 | Official Rust SDK and protocol v1 wire schema for the Agent Client Protocol (ACP) host in `crates/dc-acp` |
| `tauri-plugin-updater` | MIT / Apache-2.0 | Official Tauri 2 signed auto-updater plugin integrated into `apps/ide/src-tauri` |
| `tauri-plugin-clipboard-manager` & `arboard` | MIT / Apache-2.0 | Official Tauri 2 clipboard plugin (used from Rust only, no WebView permission) and its cross-platform clipboard backend (macOS, Windows, X11, Wayland) for the native `clipboard_write_text` command in `apps/ide/src-tauri`; `arboard` is also used directly for the `clipboard_read_text` read path of Compare with Clipboard (Prompt 036) |
| `minisign-verify` | MIT | Zero-dependency Ed25519 / Minisign cryptographic signature verification for release update artifacts in `crates/dc-core` |

## Bundled Tree-sitter WASM Language Packs (19 Languages)

The following 19 upstream Tree-sitter grammars and queries are bundled as gzip-compressed, SHA-256-verified `.wasm` language packs under `crates/dc-editor-core/data/language-packs/` (reproducibly synced via `scripts/sync-language-packs.mjs` from `tree-sitter-wasm@2.0.4`, MIT):

| Language Pack | Upstream Grammar | License | Upstream Repository |
|---|---|---|---|
| Go (`go`) | `tree-sitter-go` | MIT | `https://github.com/tree-sitter/tree-sitter-go` |
| C (`c`) | `tree-sitter-c` | MIT | `https://github.com/tree-sitter/tree-sitter-c` |
| C++ (`cpp`) | `tree-sitter-cpp` | MIT | `https://github.com/tree-sitter/tree-sitter-cpp` |
| C# (`csharp`) | `tree-sitter-c-sharp` | MIT | `https://github.com/tree-sitter/tree-sitter-c-sharp` |
| PHP (`php`) | `tree-sitter-php` | MIT | `https://github.com/tree-sitter/tree-sitter-php` |
| Ruby (`ruby`) | `tree-sitter-ruby` | MIT | `https://github.com/tree-sitter/tree-sitter-ruby` |
| Kotlin (`kotlin`) | `tree-sitter-kotlin` | MIT | `https://github.com/fwcd/tree-sitter-kotlin` |
| Swift (`swift`) | `tree-sitter-swift` | MIT | `https://github.com/alex-pinkus/tree-sitter-swift` |
| Bash / Shell (`bash`) | `tree-sitter-bash` | MIT | `https://github.com/tree-sitter/tree-sitter-bash` |
| YAML (`yaml`) | `tree-sitter-yaml` | MIT | `https://github.com/tree-sitter-grammars/tree-sitter-yaml` |
| TOML (`toml`) | `tree-sitter-toml` | MIT | `https://github.com/tree-sitter-grammars/tree-sitter-toml` |
| Dockerfile (`dockerfile`) | `tree-sitter-dockerfile` | MIT | `https://github.com/camdencheek/tree-sitter-dockerfile` |
| Vue (`vue`) | `tree-sitter-vue` | MIT | `https://github.com/tree-sitter-grammars/tree-sitter-vue` |
| Svelte (`svelte`) | `tree-sitter-svelte` | MIT | `https://github.com/tree-sitter-grammars/tree-sitter-svelte` |
| GraphQL (`graphql`) | `tree-sitter-graphql` | MIT | `https://github.com/bkegley/tree-sitter-graphql` |
| Lua (`lua`) | `tree-sitter-lua` | MIT | `https://github.com/tree-sitter-grammars/tree-sitter-lua` |
| Zig (`zig`) | `tree-sitter-zig` | MIT | `https://github.com/tree-sitter-grammars/tree-sitter-zig` |
| Terraform / HCL (`hcl`) | `tree-sitter-hcl` | Apache-2.0 | `https://github.com/MichaHoffmann/tree-sitter-hcl` |
| Protobuf (`protobuf`) | `tree-sitter-proto` | MIT | `https://github.com/treywood/tree-sitter-proto` |

## Optional User-Installed Language Servers (LSP Registry)

Dev Commander does **not** bundle proprietary language servers. Users may explicitly confirm and install the following pinned open-source language servers into their isolated local IDE configuration directory (`crates/dc-lsp/data/lsp-registry.json`, SHA-256-verified for release archive downloads):

| Server ID | Version (Pinned) | Verified Upstream License | Upstream Homepage |
|---|---|---|---|
| `gopls` | `0.18.1` | BSD-3-Clause | `https://pkg.go.dev/golang.org/x/tools/gopls` |
| `clangd` | `19.1.2` | Apache-2.0 WITH LLVM-exception | `https://clangd.llvm.org/` |
| `csharp-ls` | `0.16.0` | MIT | `https://github.com/razzmatazz/csharp-language-server` |
| `phpactor` | `2026.11.22.0` | MIT | `https://phpactor.readthedocs.io/` |
| `ruby-lsp` | `0.23.16` | MIT | `https://shopify.github.io/ruby-lsp/` |
| `kotlin-lsp` | `1.3.13` | MIT | `https://github.com/fwcd/kotlin-language-server` |
| `sourcekit-lsp` | `system` | Apache-2.0 | `https://github.com/swiftlang/sourcekit-lsp` |
| `bash-language-server` | `5.4.3` | MIT | `https://github.com/bash-lsp/bash-language-server` |
| `yaml-language-server` | `1.17.0` | MIT | `https://github.com/redhat-developer/yaml-language-server` |
| `taplo` | `0.9.3` | MIT | `https://taplo.tamasfe.dev/` |
| `dockerfile-language-server` | `0.14.0` | MIT | `https://github.com/rcjsuen/dockerfile-language-server` |
| `lua-language-server` | `3.13.6` | MIT | `https://luals.github.io/` |
| `zls` | `0.14.0` | MIT | `https://github.com/zigtools/zls` |
| `terraform-ls` | `0.36.4` | MPL-2.0 | `https://github.com/hashicorp/terraform-ls` |
| `vue-language-server` | `2.2.8` | MIT | `https://github.com/vuejs/language-tools` |
| `eslint` | `4.10.0` | MIT | `https://github.com/hrsh7th/vscode-langservers-extracted` |
| `vtsls` | `0.2.9` | MIT | `https://github.com/yioneko/vtsls` |
| `typescript-language-server` | `4.3.4` | Apache-2.0 | `https://github.com/typescript-language-server/typescript-language-server` |
| `rust-analyzer` | `2025-03-03` | MIT OR Apache-2.0 | `https://rust-analyzer.github.io/` |
| `basedpyright` | `1.28.2` | MIT | `https://docs.basedpyright.com/` |
| `ruff` | `0.11.0` | MIT | `https://docs.astral.sh/ruff/` |
| `jdtls` | `1.45.0` | EPL-2.0 | `https://github.com/eclipse-jdtls/eclipse.jdt.ls` |
| `vscode-html-language-server` | `4.10.0` | MIT | `https://github.com/hrsh7th/vscode-langservers-extracted` |
| `vscode-css-language-server` | `4.10.0` | MIT | `https://github.com/hrsh7th/vscode-langservers-extracted` |
| `vscode-json-language-server` | `4.10.0` | MIT | `https://github.com/hrsh7th/vscode-langservers-extracted` |
| `svelte-language-server` | `0.17.16` | MIT | `https://github.com/sveltejs/language-tools` |
| `tailwindcss-language-server` | `0.14.14` | MIT | `https://github.com/tailwindlabs/tailwindcss-intellisense` |
| `angular-language-server` | `19.2.0` | MIT | `https://angular.dev/tools/language-service` |
| `sql-language-server` | `1.7.1` | MIT | `https://github.com/joe-re/sql-language-server` |
| `graphql-language-service-cli` | `3.5.0` | MIT | `https://github.com/graphql/graphiql` |
| `protols` | `0.12.7` | MIT | `https://github.com/coder3101/protols` |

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
