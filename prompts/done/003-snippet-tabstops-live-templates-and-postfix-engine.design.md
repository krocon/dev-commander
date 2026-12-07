# Design Note 003: Snippet Tabstop Engine, Live Templates, Emmet in Popup & AST-Based Postfix Completion

## Decisions

- **E1 (Full LSP 3.17 / TextMate Snippet Parser in `crates/dc-editor-core/src/snippets.rs`):** Implement a recursive-descent parser for `$0`/`$1`/`$2`, `${1:default}` (with nested placeholders), `${1|choice1,choice2|}`, mirrored tabstops (`$1 ... $1`), standard TextMate variables (`TM_FILENAME`, `TM_FILENAME_BASE`, `TM_DIRECTORY`, `TM_FILEPATH`, `TM_CURRENT_LINE`, `TM_SELECTED_TEXT`, `CLIPBOARD`, `CURRENT_YEAR`, `CURRENT_MONTH`, `CURRENT_DATE`, plus `${VAR:fallback}`), escapes (`\$`, `\}`, `\\`), and multi-line indent normalization (`base_indent` + `IndentStyle`). Produce `ParsedSnippet { expanded_text, tabstops: Vec<SnippetTabstopGroup> }` ordered `1, 2, ..., N, 0`.
- **E2 (Live Template Persistence & Registry):** Add `LiveTemplateEntry` + atomic `<config_dir>/live-templates.json` persistence in `dc-editor-core` exposed via `editor_load_live_templates` and `editor_save_live_templates` (plus `editor_parse_snippet`). On the frontend, `LiveTemplateRegistryService` merges Builtin Templates, User/Workspace Templates, and imported VS Code/WebStorm snippets from `dc-ext`, generating `kind: 'snippet'` completion items with expanded Markdown previews and intact snippet bodies.
- **E3 (Emmet Live Suggestions in Completion Popup):** Add `emmet-completion.helper.ts` supporting HTML, Svelte, CSS/SCSS, JSX/TSX, and Angular `@Component({ template: \`...\` })` inline template literals. Expands abbreviations (e.g. `div.card>h2+p`, `ul>li.item*2`, `a[href]`) into snippet bodies with `$1`, `$2`, `$0` tabstops and renders the expanded preview in the completion documentation pane.
- **E4 (Tree-sitter AST Postfix Engine):** Upgrade `crates/dc-editor-core/src/postfix.rs` with `expand_postfix_with_ast` using `tree-sitter` AST nodes (plus turbofish/generic-aware fallback) to accurately extract chained calls (`a.b(1, 2).c.log`), Rust generics (`vec::<i32>().len().dbg`), and parenthesized expressions. Populate `PostfixExpansion.snippet_body` with real tabstops (e.g. `const ${1:value} = expr;$0`, `for (const ${1:item} of expr) {\n  $0\n}`).
- **E5 (Interactive Snippet Session in `SuperEditorComponent`):** Preserve raw LSP/Live-Template/Emmet/Postfix snippet bodies instead of stripping `$1`/`$0`. Accepting a snippet starts an `ActiveSnippetSession` with visual tabstop decorations (`--ed-snippet-tabstop-active`, `--ed-snippet-tabstop`), `Tab` / `Shift+Tab` navigation (`1 -> 2 -> ... -> 0` exiting cleanly at `$0`), synchronous mirrored editing across all ranges in the active group, an accessible choice listbox popup for `${1|a,b,c|}`, and `Escape` / outside-bounds termination. Enforces strict `Tab` priority: (1) Completion Popup -> (2) Snippet Choice Popup -> (3) Active Snippet Session -> (4) Ghost Text -> (5) Postfix/Emmet -> (6) Indent.

## IPC Contracts

| Command | Input | Output |
|---|---|---|
| `editor_parse_snippet` | `body: String, context: SnippetContext, indentStyle?: IndentStyle` | `ParsedSnippet` |
| `editor_load_live_templates` | `configDir?: String` | `LiveTemplateEntry[]` |
| `editor_save_live_templates` | `templates: LiveTemplateEntry[], configDir?: String` | `()` |

## Test Plan

1. **Rust (`crates/dc-editor-core`):**
   - `snippets.rs`: simple tabstops, defaults, nested placeholders, choices with escapes, mirrored tabstops, TextMate variables, escape sequences, multi-line indentation, and `TempDir` live-template persistence.
   - `postfix.rs`: AST-backed extraction for chained calls (`a.b(1, 2).c.log`), Rust generics/turbofish (`vec::<i32>().len().dbg`), parenthesized expressions, and `snippet_body` tabstops.
2. **Frontend (Vitest):**
   - Full snippet session walkthrough: accept `fn($1, $2)$0` -> type arg 1 -> `Tab` -> type arg 2 -> `Tab` -> caret lands on `$0` and session exits.
   - Mirrored tabstops (`const $1 = create($1);`) update both occurrences synchronously.
   - Choice tabstop (`${1|const,let,var|}`) renders choice options and applies selected choice.
   - Emmet (`div.card>h2+p`) appears in HTML completion popup and expands with tabstops.
   - `TauriLspBackend` / IPC contract tests for `editor_parse_snippet`, `editor_load_live_templates`, `editor_save_live_templates`.
3. **Full Gate:** `pnpm check` green.
