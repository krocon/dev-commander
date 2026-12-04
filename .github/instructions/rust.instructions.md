---
applyTo: "**/*.rs,**/Cargo.toml"
description: "Dev Commander Rust & Tauri 2 instructions (incorporating Ranrar/rustic-prompt)"
---

Follow `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, and `AGENTS.md`:
- Pure Tauri-free logic in `crates/*`; thin `async` commands in `apps/ide/src-tauri`.
- Zero `.unwrap()`/`.expect()` in non-test code; return typed `Result<T, DcError>`.
- Cross-platform `#[cfg(...)]` (never hide platform-specific imports behind runtime `cfg!(...)`).
- Verify with `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
