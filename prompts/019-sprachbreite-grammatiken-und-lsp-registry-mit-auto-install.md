# Prompt 019: Sprachbreite - nachladbare Tree-sitter-Grammatiken und LSP-Registry mit Auto-Install

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.2).
> **Prioritaet:** P1
> **Abhaengigkeiten:** `018`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-editor-core` (`treesitter.rs`, `highlight.rs`), `crates/dc-lsp` (`discovery.rs`), `crates/dc-index` (`parser.rs`), `crates/dc-ext`, Settings-UI.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Einkompiliert: TS/TSX, JS, Java, Rust, Python, JSON, HTML (auch fuer Svelte), CSS, SQL, Markdown (`treesitter.rs:20-31`). Handgeschriebene Lexer fuer XML, Dockerfile, TOML, YAML, HTTP.
- Go, C/C++, C#, PHP, Ruby, Kotlin, Swift, Shell, Vue u. a. fallen auf PlainText (`highlight.rs:55-73`). Keine TextMate-Grammatiken, kein Nachladen.
- LSP-Servertabelle fest im Code (`discovery.rs:66-210`); Suche nur in PATH, `node_modules`, `.venv`, `CARGO_HOME`. Kein Download, keine benutzerdefinierten Server.
- `dc-index`-Symbole fuer 7 Sprachen (`parser.rs:194-207`).

## 2. Ziel und Anforderungen

### A. Sprachpakete als Daten
- Ein Sprachpaket beschreibt: Datei-Zuordnung, Grammatik, Queries (Highlights, Folds, Indents, Injections, Outline/Symbole, Textobjekte), Kommentar-/Klammer-Konfiguration, zugehoerige Sprachserver.
- Grammatiken als WASM zur Laufzeit laden (Tree-sitter-WASM-Laufzeit in Rust), damit neue Sprachen ohne IDE-Release moeglich sind. Die heute einkompilierten Grammatiken duerfen nativ bleiben.
- Queries moeglichst aus etablierten Quellen uebernehmen (Lizenz pruefen, in `THIRD_PARTY_NOTICES.md` eintragen; `pnpm notices:check` muss gruen bleiben).
- Mitgelieferte Pakete mindestens fuer: Go, C, C++, C#, PHP, Ruby, Kotlin, Swift, Bash, YAML, TOML, Dockerfile, Vue, Svelte, GraphQL, Lua, Zig, Terraform/HCL, Protobuf. Handgeschriebene Lexer fuer YAML/TOML/Dockerfile dadurch abloesen.
- `dc-index`-Symbolextraktion ueber die Outline-Query des Pakets statt sprachspezifischem Code.
- Unbekannte Dateitypen: Angebot, ein passendes Sprachpaket zu installieren.

### B. LSP-Registry
- Servertabelle als Daten (versionierte Datei), pro Server: Erkennung, Installationsweg (npm, GitHub-Release-Binary, `go install`, `cargo`, `pip`/`uv`, `dotnet tool`), Startargumente, Initialisierungsoptionen.
- Auto-Install nach Rueckfrage in ein IDE-eigenes Verzeichnis (nie global), mit Pruefsumme, Fortschritt, Versions-Pinning und Update-Hinweis. Kein Download im Restricted Mode.
- Benutzerdefinierte Server in Settings und pro Projekt (`.dc/lsp.json`): Kommando, Dateitypen, Root-Marker, Optionen.
- Mindestens abgedeckt: gopls, clangd, csharp-ls/Roslyn, intelephense oder phpactor, ruby-lsp, kotlin-lsp, sourcekit-lsp, bash-language-server, yaml-language-server, taplo, dockerfile-language-server, lua-language-server, zls, terraform-ls, vue-language-server, ESLint.
- LSP-Status-Popover (vorhanden) zeigt je Datei alle aktiven Server, Version, Log, Neustart.

### C. Erweiterungspunkt
- Sprachpakete sind ueber `dc-ext` installierbar (deklarativ); dies ist der bevorzugte Erweiterungsweg anstelle eines VS-Code-Extension-Runtimes (siehe `027`).

## 3. Verifikation
- Rust-Tests: jede mitgelieferte Grammatik parst eine Fixture-Datei fehlerfrei, Highlight-/Fold-/Outline-Queries kompilieren; Registry-Installer gegen lokalen Fake-Download-Server (Pruefsumme falsch -> Abbruch).
- Benchmark: Ladezeit einer WASM-Grammatik und Highlight-Durchsatz gegen native Grammatik dokumentieren.
- Desktop-E2E: `.go`-Datei wird hervorgehoben; Installationsangebot fuer `gopls` erscheint.
- `pnpm check` gruen; Doku aktualisiert.
