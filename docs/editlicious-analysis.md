# Analyse: Editlicious kopieren vs. neuen Super-Editor auf Basis von Editlicious bauen

> Entscheidungsdokument fuer **Dev Commander** (`docs/editlicious-analysis.md`).
> Grundlage: Quellcode-Analyse von `/Users/marckronberg/WebstormProjects/editlicious` (`v1.3.0`, MIT, gleicher Autor) und dem npm-Paket `editlicious-editor@1.3.0`.

---

## 1. Fragestellung

Soll **editlicious** in Dev Commander:
- **Option A**: Unveraendert als npm-Paket (`editlicious-editor` Web Component / WASM) eingebunden werden?
- **Option B**: Vollstaendig 1:1 als App-Code in das Repo kopiert werden?
- **Option C**: Als **neuer Super-Editor** (`crates/dc-editor-core` + `packages/super-editor`) mit dem extrahierten `ed-core`-Kern als Startpunkt im Monorepo weiterentwickelt werden?

---

## 2. Bestandsaufnahme: Was `editlicious` v1.3.0 bereits perfekt loest

Die Engine `ed-core` (`src-tauri/core`, Rust Edition 2024, Tauri-frei) bringt extrem wertvolle, produktionsreife Bausteine mit:

| Baustein (`ed-core`) | Bewertung fuer IDE |
|---|---|
| `document/` (Rope via `ropey`, Encoding/BOM `encoding_rs`/`chardetng`, LF/CRLF/CR, Streaming-Open, atomares Save, Undo-Historie) | **Exzellent** - bewaeltigt 1-GB-Dateien & 10-Mio.-Zeilen-Logs problemlos |
| `editor/layout.rs`, `model.rs`, Frame-Rendering | **Exzellent** - O(Viewport) statt O(Dateigroesse) ueber IPC |
| `highlight.rs` (`syntect` mit Checkpoints & Oniguruma) | **Sehr gut** als Basis-Highlighting fuer 100+ TextMate-Grammatiken |
| `search.rs` (lineare Regex-Suche in Zeilenbloecken) | **Sehr gut** |
| `editor/deco.rs` & `track.rs` (externe Markierungen, die mit Edits wandern) | **Goldwert** fuer LSP-Diagnostics, Search-Hits und Git-Diff-Marker |
| `editor/complete.rs`, `snippet.rs`, `comment.rs`, `expand.rs`, `colors.rs` | **Sehr gut** (Snippets mit Tab-Stopps, Zeilenkommentar, progressive Doppelklick-Auswahl, Farbfelder im Rand) |
| `editor/ops.rs` (Sortieren, Case, Block-Auswahl, Multi-Caret, Zeilen-Ops) | **Sehr gut** - deckt das WebStorm Edit-Menue (`img_main_menu_edit.png`) groesstenteils ab |

Was `editlicious` v1.3.0 **nicht** mitbringt (weil es bewusst ein ruhiger Single-File-Texteditor ist) oder was fuer eine IDE unpassend ist:

1. **WASM-Flaschenhals in `editlicious-editor` (Option A):**
   - Die npm Web Component betreibt `ed-core` in **WebAssembly im Web Worker**.
   - In einer Tauri-IDE muesste jede geoeffnete Datei von Rust eingelesen, ueber IPC nach JS/WASM kopiert und bei jedem Tastendruck wieder zurueck nach Rust fuer **LSP** (`typescript-language-server`, `rust-analyzer`, `sqls`), **Git-Diff**, **File-Watcher** und **Formatter** synchronisiert werden. Das verdoppelt den Speicher und die Latenz.
2. **Fehlende IDE-Kernfunktionen im Editor:**
   - **Tree-sitter AST** fuer inkrementelles Parsing (JS/TS, Rust, SQL, HTML, CSS, JSON, XML, Markdown) -> noetig fuer **Code-Faltung**, **Sticky Lines**, **Structure/Outline** (`img_structure.png`), **Smart Selection** (`Extend/Shrink Selection`), **HTML/XML Tag-Tree-Highlighting** (`img_setup_editor_appearance.png`) und **Auto-Indent/Move Statement**.
   - **Gutter-Interaktionen**: Run-Icons (`package.json`-Skripte direkt starten, `img_package_json_start_scripte.png`), Git-Diff-Balken (added/modified/deleted), Breakpoints, Intention-Bulb (`img_setup_editor_appearance.png`), relative/hybride Zeilennummern.
   - **LSP-Integration**: Inlay Hints (Typen/Parameter), Hover-Tooltips, Go-to-Definition (`Cmd+Click`), Semantic Tokens, Rename, Code Actions, Signature Help.
   - **Strukturierte & Split-Modi** fuer den **Super-Editor**: JSON-Baum/Schema-Validierung, XML-Baum/XPath, HTML-Tag-Highlighting & Live-Preview, Markdown-Split-Editor (`img_git.png`).
   - **Synchronisierter 2-Wege- & 3-Wege-Diff-Modus** fuer **File-Compare** (eigenstaendiges Produkt + Git-Diff).
3. **Ballast bei 1:1-Kopie der gesamten App (Option B):**
   - `ed-video` (headless MP4-Export), `recording.rs` / `playback.rs` / `script.rs` (Tipp-Skript-Videos), `ed-mcp` (Editor-spezifischer MCP-Sidecar statt IDE-weiter KI-Integration) und die monolithische `editor/mod.rs` (~102 KB) wuerden das IDE-Projekt unnoetig aufblaehen.

---

## 3. Entscheidung: Option C - Neuer Super-Editor mit `ed-core` als Startpunkt

Wir kopieren **nicht** die komplette `editlicious`-App und nutzen **nicht** die WASM-Web-Component als Haupt-Engine in der Desktop-IDE. Stattdessen bauen wir im Monorepo den **Super-Editor** auf Basis der extrahierten `ed-core`-Kernmodule:

```text
crates/dc-editor-core/       <- Startpunkt: uebernommene Kernmodule aus editlicious ed-core (MIT-Herkunftsvermerk)
                                + neu: Tree-sitter AST, Folding, Sticky Lines, Gutter-Actions, LSP-Sync, Diff-Viewport
packages/super-editor/       <- Angular 22 (zoneless) Komponente <dc-super-editor>
                                injiziert EditorBackendApi:
                                  - Desktop-IDE: Tauri IPC -> nativer crates/dc-editor-core
                                  - Browser/Standalone-Web: WASM-Worker oder In-Memory-Fallback
apps/super-editor-app/       <- spaeteres eigenstaendiges Produkt (Source-Code, JSON, XML, HTML, Markdown)
```

### Modul-Matrix beim Startpunkt aus `editlicious`

| Kategorie | Module aus `editlicious` | Vorgehen in `dc-editor-core` |
|---|---|---|
| **Uebernehmen & pflegen** | `document/*`, `search.rs`, `editor/layout.rs`, `editor/words.rs`, `editor/ops.rs`, `editor/deco.rs`, `editor/track.rs`, `editor/snippet.rs`, `editor/comment.rs`, `editor/expand.rs`, `editor/colors.rs`, `editor/complete.rs`, `highlight.rs` | Mit sauberem MIT-Herkunftsvermerk (`krocon/editlicious`) uebernehmen und modular aufteilen (`editor/mod.rs` in klare Teilmodule zerlegen) |
| **Weglassen** | `ed-video`, `recording.rs`, `playback.rs`, `script.rs`, `ed-mcp`, `site/` | Nicht uebernehmen (IDE bekommt eigenes AI/MCP-Subsystem `dc-ai`) |
| **Neu entwickeln** | `ast.rs` (Tree-sitter), `folding.rs`, `sticky.rs`, `gutter.rs` (VCS, Run-Play, Breakpoints), `inlay.rs`, `lsp_sync.rs`, `structured/{json,xml,html,markdown}.rs` | Sauber auf derselben Rope-/Frame-Architektur aufbauen |

### Vorteile dieser Entscheidung

1. **Zero-Copy zwischen Editor, LSP, Git und Diff**: Alle vier Subsysteme teilen sich im Rust-Prozess denselben Rope-Puffer (`DocumentRegistry`).
2. **100 % Performance-Erhalt**: Grosse Dateien (Logs, Bundles, SQL-Dumps > 100 MB) bleiben genauso blitzschnell wie in `editlicious`.
3. **Wiederverwendbares Produkt**: Durch die Trennung `crates/dc-editor-core` + `packages/super-editor` entsteht automatisch das eigenstaendige Produkt **Super-Editor** (Source-Code, JSON, XML, HTML) sowie die Editor-Basis fuer **File-Compare**.
4. **Wartbare Groesse**: Kein 100-KB-Monolith, keine Video-/Demo-Altlasten, voll auf IDE-Funktionen ausgerichtet.
