# Design Note 004: Smart Type-Matching Completion, Statement Completion, Hippie Completion & Path Completion

## Decisions

- **E1 (Tree-sitter Expected-Type Analyzer in `crates/dc-editor-core/src/expected_type.rs`):** Analyze the caret's syntactic context using incremental Tree-sitter ASTs (with line-aware error-recovery fallback for incomplete code) across TypeScript/JavaScript and Rust, structured cleanly via `match language` so Python (`005`) and Java (`006`) arms plug in directly on merge. Returns `ExpectedTypeHint { type_name, category, context_kind, is_boolean_context, is_numeric_context, confidence, arg_index, property_name }` covering typed declarations/assignments, enclosing function `return` types, call arguments (`arg_index` paired with LSP `textDocument/signatureHelp`), boolean conditions, numeric expressions, and object/struct property values. Includes `types_are_compatible` supporting unwrapping of `Promise<T>`, `Option<T>`, `Result<T, E>`, `Vec<T>`, `readonly T[]`, nullable unions (`T | null | undefined`), function return signatures, and enum members.
- **E2 (Smart Type-Matching Completion `Ctrl+Shift+Space`):** Mark compatible candidates with `matches_expected_type = true` (leveraging the existing boost in `CompletionFrecencyScorer` and `ClientCompletionFrecencyScorer`). First `Ctrl+Shift+Space` filters to type-compatible candidates (or displays a clear fallback banner when zero strict matches exist); second `Ctrl+Shift+Space` broadens to show all/extended candidates. `EditorCompletionPopupComponent` renders a subtle `"Smart"` badge (with expected type hint when known) using design tokens (`--dc-*`).
- **E3 (Complete Current Statement `Cmd/Ctrl+Shift+Enter` in `crates/dc-editor-core/src/statement_complete.rs`):** Structural Tree-sitter + line-aware statement completion for TS/JS, Rust, CSS, JSON, and HTML (with clean language dispatch for future Python/Java arms). Closes unclosed quotes, `()`, `[]`; expands control/declaration headers (`if (x`, `function foo(a`, `fn run(x: i32`, `match x`, `struct Foo`, etc.) into properly indented `{ \n<indent+1>|\n<indent>}`; appends `;` to incomplete expressions (`foo(a, b` -> `foo(a, b);`); and inserts a clean indented line below already-complete statements. Returns atomic `StatementCompletionEdit { edits: Vec<BatchTextEdit>, next_caret, description, changed }`.
- **E4 (Hippie Completion / Cyclic Expand Word `Alt+/` & `Alt+Shift+/` in `crates/dc-editor-core/src/hippie.rs`):** Language-agnostic cyclic word expansion collecting deduplicated prefix matches ordered by smallest line distance from caret (above/before caret prioritized over below/after at equal distance), followed by other open editor buffers. Runs inline without forcing a completion popup, cycles forward (`Alt+/`) and backward (`Alt+Shift+/`), supports single-step undo, and resets cleanly on any other edit, navigation, or Escape.
- **E5 (Confined File-Path & Import-Alias Completion in `crates/dc-editor-core/src/path_completion.rs`):** Detects path contexts inside string literals (`import ... from './'`, `export ... from './'`, `require('./')`, dynamic `import('./')`, CSS `url('./')` / `@import`, HTML `src`/`href`, Markdown links, Rust `include_str!`/`include_bytes!`). Resolves relative paths and `tsconfig.json` `compilerOptions.paths` / `baseUrl` strictly within the workspace root via `dc_core::resolve_confined_path`, rejecting traversal (`..` escaping root) and symlink escapes, and filtering noisy directories (`node_modules`, `.git`, `target`, `dist`, `.angular`). Renders `file`/`folder` icons in the completion popup and automatically keeps the popup open after selecting a folder (`/`).
- **E6 (IPC & Action Decoupling):** Wire the 4 new Tauri commands (`editor_expected_type`, `editor_complete_statement`, `editor_hippie_candidates`, `editor_path_completions`) through `apps/ide/src-tauri/src/editor_commands.rs` + `lib.rs` -> `TauriLspBackend` (`apps/ide/src/app/core/backend/tauri-domain-backends.ts`) -> `LspService` (`packages/ide-workbench/src/lsp/`) -> `LspEditorIntelligenceProvider`, leaving `packages/tauri-adapters/src/editor.ts` untouched so standalone `super-editor-app` remains decoupled and `pnpm ipc:check` passes with 0 dead/missing commands. Register `code.smartCompletion`, `code.completeStatement`, `code.hippieCompletion`, and `code.hippieCompletionBackward` in `ActionCatalogService` with 0 keymap conflicts across all 3 presets.

## IPC Contracts

| Command | Input | Output |
|---|---|---|
| `editor_expected_type` | `text: String, language: LanguageId, position: EditorPosition` | `ExpectedTypeHint` |
| `editor_complete_statement` | `text: String, language: LanguageId, position: EditorPosition, indentStyle?: IndentStyle` | `StatementCompletionEdit` |
| `editor_hippie_candidates` | `text: String, position: EditorPosition, otherBuffers?: Array<[String, String]>, maxCandidates?: usize` | `HippieCompletionResult` |
| `editor_path_completions` | `workspaceRoot: String, filePath: String, text: String, language: LanguageId, position: EditorPosition` | `PathCompletionItem[]` |

## Test Plan

1. **Rust (`crates/dc-editor-core`):**
   - `expected_type.rs`: variable/const type annotations, `return` statements, call arguments (`arg_index`), `if`/`while` boolean conditions, numeric expressions, struct/object fields across TS/JS and Rust, plus `types_are_compatible` unwrapping tests.
   - `statement_complete.rs`: unclosed calls (`foo(a, b` -> `foo(a, b);`), control blocks (`if (ready` -> `if (ready) {\n  \n}`), functions (`function foo(a`), Rust `fn run(x: i32` / `match` / `let`, unclosed strings, and already-completed lines.
   - `hippie.rs`: line-distance sorting (above before below at equal distance), active buffer before other open buffers, deduplication, forward/backward cycling.
   - `path_completion.rs`: relative `./` and `../` resolution inside workspace, `tsconfig.json` `paths` + `baseUrl`, filtering of `node_modules`/`.git`/`target`, and strict path-traversal rejection (`../../../../etc/passwd`) + symlink escape rejection using `TempDir`.
2. **Frontend (Vitest — `apps/ide/src/app/smart-statement-hippie-completion.spec.ts`):**
   - `Ctrl+Shift+Space` filters to matching expected-type candidates, renders Smart badge, and broadens on 2nd press.
   - `Cmd/Ctrl+Shift+Enter` completes current statement and positions caret accurately.
   - `Alt+/` and `Alt+Shift+/` cycle forward/backward inline, Undo restores initial text, and other edits reset session.
   - Path completion lists workspace entries, reopens popup on folder selection, and blocks `../../../../etc/passwd`.
   - Zero keymap conflicts across all 3 presets (`webstorm-macos`, `webstorm-win-linux`, `vscode`).
   - `TauriLspBackend` IPC contract tests for all 4 new commands.
3. **Full Gate:** `pnpm format && cargo fmt --all && pnpm check` exits 0.
