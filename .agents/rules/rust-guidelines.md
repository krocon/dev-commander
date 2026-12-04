---
description: "Idiomatic Rust, cross-platform conditional compilation, lint tracing, debugging, and text hygiene derived from https://github.com/Ranrar/rustic-prompt"
---

# Rust & Engineering Quality Rules

> Synthesized from `https://github.com/Ranrar/rustic-prompt` (`rust.instructions.md`, `crossplatform-instructions.md`, `linthunter.instructions.md`, `debug.instructions.md`, `syntaxhunter.instructions.md`, `text-hygiene.instructions.md`), adapted for **Dev Commander** (Rust Edition 2024, Tauri 2, macOS / Linux / Windows).

## 1. Idiomatic Rust & Anti-Pattern Prevention

Before implementing any Rust module, verify your design avoids these anti-patterns:

- **Unnecessary `.clone()`**: Prefer borrowing (`&T`, `&str`, `&[T]`, `Cow<'_, str>`) over cloning, especially on hot paths (editor frames, diff lines, git commits, PTY chunks).
- **Panics via `.unwrap()` / `.expect()`**: Never use `.unwrap()` or `.expect()` in library or command code (only acceptable in `#[cfg(test)]` tests). Return typed `Result<T, DcError>` / `FsError` and propagate with `?`.
- **Premature `.collect()`**: Keep iterators lazy until materialization is genuinely needed.
- **Unjustified `unsafe`**: Avoid `unsafe` unless strictly necessary for FFI/OS APIs; every `unsafe` block requires a `// SAFETY:` comment explaining the upheld invariant.
- **Over-abstraction**: Do not invent deep trait/generic hierarchies before there are at least two concrete implementations.
- **Global mutable state**: Pass state explicitly or manage it cleanly inside Tauri managed state (`Arc<RwLock<...>>` / `Arc<Mutex<...>>`) with minimal lock scope (never hold a `std::sync::MutexGuard` across `.await`).
- **GUI thread blocking**: Never run file I/O, Git operations, Docker queries, or heavy parsing on the main/UI thread; run async commands and offload blocking work to `tokio::task::spawn_blocking`.
- **Opaque macros**: Prefer clean, small modules and explicit functions over heavy logic-hiding macros.
- **Premature optimization**: Make it correct, idiomatic, and covered by tests first; measure with benchmarks before optimizing.

## 2. Cross-Platform Rust (`#[cfg]` vs `cfg!`)

Dev Commander targets **macOS, Linux, and Windows**. Code MUST compile with zero warnings on all three OSes:

- Use **`#[cfg(...)]`** for platform-specific imports, modules, structs, and functions so non-target code is completely excluded from type-checking.
- Never put platform-specific `use std::os::unix::...` or `use std::os::windows::...` inside a runtime `if cfg!(...)` block (that fails compilation on other OSes).
- Scope platform-specific imports inside their `#[cfg]` block or module to avoid `unused_imports` warnings.
- Isolate OS differences (default shell path, line endings, path canonicalization, PTY spawn flags, executable lookup in `PATH`) inside dedicated small helper modules with clear `#[cfg(unix)]` / `#[cfg(windows)]` / `#[cfg(target_os = "macos")]` splits.
- Use `std::path::Path` / `PathBuf` everywhere; never hardcode `/` or `\` separators in path logic.

## 3. Lint Analysis & Clippy Hygiene (LintHunter)

- Every crate must pass `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- When Clippy reports a lint:
  1. Inspect the exact lint name, file, line, and surrounding +/-10 lines.
  2. Trace references (clones, borrows, moves, trait imports, macro expansions) to distinguish a valid lint from a false positive.
  3. Fix the root cause idiomatically whenever valid.
  4. Only use a targeted `#[allow(clippy::...)]` with an inline justification comment if the lint is a genuine false positive (never slap crate-wide `#![allow(...)]`).

## 4. Structured Debugging & Syntax Verification

- **Debugging workflow**:
  1. Gather exact error messages, stack traces, and expected vs. actual behavior.
  2. Reproduce deterministically with a minimal failing unit test first.
  3. Trace data flow across IPC (`Angular -> invoke -> Rust command -> crate`) and check edge cases (UTF-8 multi-byte boundaries, CRLF vs LF, empty files, symlinks, cancellation, race conditions).
  4. Implement a minimal, targeted root-cause fix and add regression tests.
- **Syntax & Delimiter discipline**:
  - Keep functions concise and modular so bracket/brace nesting stays shallow (`() [] {}` and generic `<...>`).
  - Run `cargo check --workspace --all-targets` frequently during incremental edits.

## 5. Verification & Testing Standards

- Put unit tests in `#[cfg(test)] mod tests` alongside each module and integration tests in `crates/<name>/tests/`.
- Test boundary cases explicitly: empty inputs, Unicode/grapheme clusters, non-UTF8 / binary files, huge inputs, missing permissions, cancelled operations.
- Always run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` before finishing a task.

## 6. Text Hygiene (ASCII Punctuation)

- In source code, configuration files, and technical Markdown, use standard ASCII quotes (`"`, `'`) and ASCII hyphens (`-`) rather than smart quotes or non-breaking/zero-width spaces.
- Never leave invisible Unicode control characters in code or config files.
