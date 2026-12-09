# Design-Notiz: Prompt 019 - Sprachbreite, nachladbare Tree-sitter-WASM-Grammatiken & LSP-Registry mit Auto-Install

> **Prompt:** `prompts/019-sprachbreite-grammatiken-und-lsp-registry-mit-auto-install.md`
> **Abhaengigkeiten:** `018` (`prompts/done/018-lsp-korrektheit-und-vollstaendige-verdrahtung.md`) - verifiziert erledigt; `009`, `010`, `020` ebenfalls in `prompts/done/`.
> **Status:** Design erstellt vor Code-Aenderungen (Benchmark-Messwerte werden nach Implementierung in Abschnitt 8 ergaenzt).

---

## 1. Ist-Abgleich (direkt im Code verifiziert)

| Bereich | Befund aus Prompt 019 | Verifizierter Ist-Zustand im Code |
|---|---|---|
| `Cargo.toml` | `tree-sitter`-Version & WASM-Faehigkeit | `tree-sitter = "0.25"` (aufgeloest `0.25.10`), besitzt Feature `wasm = ["std", "wasmtime-c-api"]` (`wasmtime-c-api-impl 29.0.1`, `WasmStore`, `Parser::set_wasm_store`, `Language::is_wasm`). Aktuell ohne `wasm`-Feature eingebunden. `flate2 = "1.1"` (`zlib-rs`), `tar`, `zip`, `reqwest`, `sha2`, `ts-rs` sind bereits Workspace-Dependencies. |
| `crates/dc-editor-core/src/treesitter.rs` | 10 einkompilierte Grammatiken | `ts_language_for` (Z. 37-56) unterstuetzt genau 10 native Grammatiken: TS/TSX, JS, Java, Rust, Python, JSON, HTML (wird auch fuer `Svelte` zweckentfremdet!), CSS, SQL (`tree-sitter-sequel`), Markdown (`tree-sitter-md`). `Xml`, `PlainText`, `Dockerfile`, `Toml`, `Yaml`, `Http` liefern `None`. |
| `crates/dc-editor-core/src/highlight.rs` | Handgeschriebene Lexer & PlainText-Fallback | `LanguageId` (Z. 15-34) kennt 17 Varianten. Go, C, C++, C#, PHP, Ruby, Kotlin, Swift, Bash, Vue, GraphQL, Lua, Zig, HCL/Terraform, Protobuf fallen in `from_extension` (Z. 54-74) auf `LanguageId::PlainText`. Fuer `Yaml` (`tokenize_yaml`, Z. 346), `Toml` (`tokenize_toml`, Z. 347) und `Dockerfile` (`tokenize_dockerfile`, Z. 348) laufen handgeschriebene Zeilen-Lexer. |
| `crates/dc-editor-core/src/session.rs` | EditorSession & ViewportFrame | `EditorSession` (Z. 283-302) haelt `highlighter: Highlighter` und `ts_state: IncrementalTsState`. In `viewport_frame` (Z. 1447-1463) wird bei vorhandenem `ts_tree` `ts_highlight_line` ausgefuehrt; sonst Fallback auf `Highlighter`. |
| `crates/dc-index/src/parser.rs` & `ts_symbols.rs` | Symbole fuer 7 Sprachen | `ts_symbols.rs` (Z. 12-65) extrahiert Symbole ueber hardcoded `walk_*`-Funktionen fuer TS, JS, Java, Rust, Python, SQL, CSS. `parser.rs::detect_language` (Z. 53-78) kennt nur 16 Endungsgruppen; `extract_symbols` (Z. 194-207) liefert fuer Go, PHP, Ruby, Kotlin, Swift, C/C++, C#, Lua, Zig, HCL, Protobuf etc. leer. |
| `crates/dc-lsp/src/discovery.rs` & `protocol.rs` | Fest codierte Servertabelle | `LspServerKind` (`protocol.rs:676-691`) kennt 14 Serverarten (`TypeScript`, `Eslint`, `Angular`, `Vue`, `RustAnalyzer`, `Java`, `Html`, `Css`, `Json`, `Tailwind`, `Svelte`, `Sql`, `Python`, `PythonRuff`). `SERVER_CANDIDATES` (`discovery.rs:63-224`) ist fest im Code; Suche nur in `node_modules/.bin`, `.venv`, `PATH`, `CARGO_HOME`, `JavaEnv`. Kein Auto-Installer, keine User-`lsp.json`, kein `.dc/lsp.json`. |
| `crates/dc-ext/src/{models.rs,registry.rs}` | Deklarative Extensions | `LanguageContribution` existiert als Metadaten-Typ (`models.rs:164-186`), hat aber keinen Sprachpaket-Installer, keine Query-Validierung, keine SHA-256-Pruefung und keine Live-Kopplung an `dc-editor-core`. |
| `packages/ide-workbench/src/lsp/lsp-status-popover.component.ts` | Vorhandenes LSP-Status-Popover | Zeigt statische Liste `CORE_LSP_ROWS` (14 Arten) mit Start/Restart/Logs und Copy-Button fuer manuelle Install-Befehle. Zeigt nicht gezielt die fuer die aktuell geoeffnete Datei relevanten Server und bietet keinen gesicherten Auto-Install oder Update-Hinweis. |

---

## 2. Architektur: Datengetriebene Sprachpakete & Tree-sitter-WASM-Laufzeit

### 2.1 Datenmodell (`crates/dc-editor-core/src/language_pack.rs`)

Ein Sprachpaket wird vollstaendig deklarativ durch `LanguagePackManifest` beschrieben (`#[derive(Serialize, Deserialize, ts_rs::TS)]`, `camelCase`):

```rust
pub struct LanguagePackManifest {
    pub id: String,                          // z.B. "go", "cpp", "csharp", "hcl", "protobuf"
    pub name: String,                        // z.B. "Go", "C++", "C#", "Terraform / HCL"
    pub version: String,                     // SemVer, z.B. "2.0.4"
    pub license: String,                     // Verifizierte Upstream-Lizenz (MIT / Apache-2.0 / ISC)
    pub upstream: String,                    // Upstream-Repository-URL
    pub file_associations: LanguageFileAssociations, // extensions, filenames, shebangs
    pub grammar: LanguageGrammarSpec,        // kind (Native | Wasm), symbol_name, wasm_path, sha256
    pub queries: LanguageQueryPaths,         // highlights, folds, indents, injections, outline, textobjects
    pub editor_config: LanguageEditorConfig, // line_comment, block_comment, brackets, auto_closing_pairs, tab_size, use_tabs
    pub lsp_server_ids: Vec<String>,         // z.B. ["gopls"]
    pub source: LanguagePackSource,          // BuiltInNative | BuiltInWasm | Extension
    pub enabled: bool,
}
```

### 2.2 Integration mit `LanguageId` und dynamischen Paketen

- **`LanguageId`** wird um die 15 fehlenden eingebauten Sprachen erweitert:
  `Go`, `C`, `Cpp`, `CSharp`, `Php`, `Ruby`, `Kotlin`, `Swift`, `Bash`, `Vue`, `GraphQl`, `Lua`, `Zig`, `Hcl`, `Protobuf`
  (zusammen mit den bereits vorhandenen `Dockerfile`, `Toml`, `Yaml`, `Svelte` ergeben sich exakt die **19 WASM-Sprachpakete**, zusaetzlich zu den 10 nativ einkompilierten Grammatiken sowie `Xml`, `Http`, `PlainText`).
- **`language_pack_id: Option<String>`** auf `EditorSession`, `IncrementalTsState` und `ViewportFrame`:
  - Fuer jede Sprache (ob Built-in-WASM oder dynamisch ueber `dc-ext` nachgeladenes Drittanbieter-Sprachpaket wie `elixir`, `nix`, `mylang`) speichert `EditorSession` die aktive `language_pack_id`.
  - Dadurch funktionieren auch frei ueber `dc-ext` installierte Sprachen, die keine eigene `LanguageId`-Enum-Variante besitzen, sofort mit echtem Tree-sitter-WASM-Parsing, Query-Highlighting, Folding und Outline!
- **Abloese der handgeschriebenen Lexer fuer YAML, TOML und Dockerfile:**
  - `tokenize_yaml`, `tokenize_toml`, `tokenize_dockerfile` werden vollstaendig aus `crates/dc-editor-core/src/highlight.rs` entfernt.
  - `Yaml`, `Toml`, `Dockerfile` (sowie `Svelte`, das zuvor `tree-sitter-html` zweckentfremdete) werden ausschliesslich durch ihre echten Tree-sitter-WASM-Grammatiken + `highlights.scm`-Queries geparst und hervorgehoben.

### 2.3 Echte Tree-sitter-WASM-Laufzeit in Rust (`WasmStore` / `wasmtime`)

- `Cargo.toml` (Workspace & `dc-editor-core`): `tree-sitter = { version = "0.25", features = ["wasm"] }` + `flate2.workspace = true` + `sha2.workspace = true`.
- **Gemeinsame `wasmtime::Engine`**: Eine globale `OnceLock<tree_sitter::wasmtime::Engine>` fuer den gesamten Prozess.
- **Lazy Compilation & Caching (`LanguagePackRegistry`)**:
  - Die 19 mitgelieferten WASM-Grammatiken liegen gzip-komprimiert (`*.wasm.gz`, insgesamt ~1,9 MiB!) unter `crates/dc-editor-core/data/language-packs/<id>/` neben `manifest.json` und den `.scm`-Queries und werden ueber `include_bytes!` / `include_str!` eingebettet (keine kaputten Asset-Pfade in Release-Bundles, Standalone-Apps oder Tests).
  - Beim ersten Zugriff auf ein WASM-Sprachpaket wird das `.wasm` dekomprimiert (bzw. bei `dc-ext`-Paketen aus dem confined Extension-Verzeichnis gelesen), dessen **SHA-256** gegen das Manifest verifiziert, per `WasmStore::load_language(symbol_name, &wasm_bytes)` in eine `tree_sitter::Language` kompiliert, alle vorhandenen Queries (`highlights.scm`, `folds.scm`, `indents.scm`, `injections.scm`, `outline.scm`, `textobjects.scm`) mit `tree_sitter::Query::new(&language, src)` kompiliert und als `Arc<CompiledLanguagePack>` gecacht.
- **Thread-lokaler WASM-Parser-Pool**:
  - `thread_local!` haelt einen `RefCell<Parser>` mit persistentem `WasmStore::new(&engine)` vor.
  - Vorteil: Warm-Parses instanziieren weder den `WasmStore` noch das WASM-Modul neu (`ts_wasm_store_add_language` cached Modulinstanzen pro `TSWasmStore`), es gibt keinen globalen Lock auf dem Parse-Hotpath, und `IncrementalTsState` streamt weiterhin direkt zero-copy aus `ropey::Rope` via `parser.parse_with_options(...)`.
- **Query-basiertes Highlighting, Folding & Outline**:
  - **Highlighting:** `QueryCursor` mit `set_byte_range(line_start_byte..line_end_byte)` fuehrt `highlights.scm` streng in `O(viewport)` aus; Standard-Capture-Namen (`@keyword*`, `@string*`, `@number*`, `@float`, `@boolean`, `@type*`, `@constructor`, `@function*`, `@method*`, `@property*`, `@field*`, `@attribute*`, `@tag*`, `@comment*`, `@operator*`, `@constant*`, `@module*`, `@namespace*`, `@variable.builtin`) werden konsistent auf `TokenKind` abgebildet. Ueberlappende Captures folgen Tree-sitter-Spezifitaet (spaetere / feinere Captures ueberschreiben gröbere).
  - **Folding:** `folds.scm` (`@fold`-Captures) erzeugt `Vec<FoldRange>` fuer alle WASM-Sprachpakete.
  - **Outline / Symbole:** `outline.scm` (`@item`, `@name`, `@definition.*`) erzeugt sowohl `Vec<AstNode>` / `Vec<SymbolNode>` fuer den Editor-Outline als auch `Vec<PackOutlineSymbol>` fuer `dc-index`.

---

## 3. Quellen, Lizenzen & Groessen der 19 mitgelieferten WASM-Sprachpakete

Alle 19 WASM-Grammatiken und Basis-Queries stammen reproduzierbar aus dem gepinnten npm-Paket **`tree-sitter-wasm@2.0.4`** (MIT, `Crysthamus/tree-sitter-wasm`, SLSA Level 3 & Cosign-signierte Builds aus gepinnten Upstream-Commits) sowie projekt-spezifisch kuratierten `outline.scm`- / `folds.scm`- / `textobjects.scm`-Ergaenzungen (MIT, Dev Commander). Alle 19 Upstream-Grammatiken stehen unter permissiven Open-Source-Lizenzen (MIT / Apache-2.0 / ISC) und werden vollstaendig in `THIRD_PARTY_NOTICES.md` aufgefuehrt:

| # | Pack-ID | Sprache | WASM-Symbol | Groesse (.wasm / .wasm.gz) | Upstream-Grammatik | Lizenz | Standard-LSP-IDs |
|---|---|---|---|---|---|---|---|
| 1 | `go` | Go | `go` | 213 KB / ~62 KB | `tree-sitter/tree-sitter-go` | MIT | `gopls` |
| 2 | `c` | C | `c` | 611 KB / ~105 KB | `tree-sitter/tree-sitter-c` | MIT | `clangd` |
| 3 | `cpp` | C++ | `cpp` | 3.37 MB / ~320 KB | `tree-sitter/tree-sitter-cpp` | MIT | `clangd` |
| 4 | `csharp` | C# | `c_sharp` | 5.21 MB / ~460 KB | `tree-sitter/tree-sitter-c-sharp` | MIT | `csharp-ls` |
| 5 | `php` | PHP | `php` | 1.05 MB / ~130 KB | `tree-sitter/tree-sitter-php` | MIT | `intelephense` |
| 6 | `ruby` | Ruby | `ruby` | 2.07 MB / ~185 KB | `tree-sitter/tree-sitter-ruby` | MIT | `ruby-lsp` |
| 7 | `kotlin` | Kotlin | `kotlin` | 3.99 MB / ~280 KB | `fwcd/tree-sitter-kotlin` | MIT | `kotlin-lsp` |
| 8 | `swift` | Swift | `swift` | 3.24 MB / ~250 KB | `alex-pinkus/tree-sitter-swift` | MIT | `sourcekit-lsp` |
| 9 | `bash` | Bash / Shell | `bash` | 1.33 MB / ~130 KB | `tree-sitter/tree-sitter-bash` | MIT | `bash-language-server` |
| 10 | `yaml` | YAML | `yaml` | 188 KB / ~36 KB | `tree-sitter-grammars/tree-sitter-yaml` | MIT | `yaml-language-server` |
| 11 | `toml` | TOML | `toml` | 24 KB / ~8 KB | `tree-sitter-grammars/tree-sitter-toml` | MIT | `taplo` |
| 12 | `dockerfile` | Dockerfile | `dockerfile` | 49 KB / ~15 KB | `camdencheek/tree-sitter-dockerfile` | MIT | `dockerfile-language-server` |
| 13 | `vue` | Vue | `vue` | 28 KB / ~12 KB | `tree-sitter-grammars/tree-sitter-vue` | MIT | `vue-language-server` |
| 14 | `svelte` | Svelte | `svelte` | 38 KB / ~15 KB | `tree-sitter-grammars/tree-sitter-svelte` | MIT | `svelte-language-server` |
| 15 | `graphql` | GraphQL | `graphql` | 51 KB / ~16 KB | `bkegley/tree-sitter-graphql` | MIT | `graphql-language-service-cli` |
| 16 | `lua` | Lua | `lua` | 48 KB / ~16 KB | `tree-sitter-grammars/tree-sitter-lua` | MIT | `lua-language-server` |
| 17 | `zig` | Zig | `zig` | 681 KB / ~56 KB | `tree-sitter-grammars/tree-sitter-zig` | MIT | `zls` |
| 18 | `hcl` | Terraform / HCL | `hcl` | 92 KB / ~24 KB | `MichaHoffmann/tree-sitter-hcl` | Apache-2.0 | `terraform-ls` |
| 19 | `protobuf` | Protobuf | `proto` | 80 KB / ~22 KB | `treywood/tree-sitter-proto` | MIT | `protols` |

**Gesamtgroesse komprimiert:** ~1,95 MiB (`.wasm.gz`) + ~150 KB `.scm`-Queries.
Ein reproduzierbares Skript `scripts/sync-language-packs.mjs` dokumentiert und verifiziert den Download/Extrakt aus `tree-sitter-wasm@2.0.4` samt SHA-256-Pruefsummen.

---

## 4. `dc-index` generische Outline-Query-Symbolextraktion

- `crates/dc-index/Cargo.toml` erhaelt `dc-editor-core.workspace = true` (azyklisch: `dc-editor-core` -> `dc-core`, `dc-index` -> `dc-core`, `dc-editor-core`).
- `crates/dc-index/src/parser.rs::detect_language(rel_path)` fragt primaer `dc_editor_core::detect_language_pack_id_for_path(Path::new(rel_path))` ab (inkl. dynamisch installierter `dc-ext`-Sprachpakete!).
- `crates/dc-index/src/ts_symbols.rs::extract_symbols_treesitter(rel_path, language, text)`:
  1. Fuer die 7 nativen Sprachen bleiben die detaillierten Container-/Export-Walker als hochpraezise Basis erhalten (bzw. werden ergaenzt).
  2. Fuer **alle** Sprachpakete (alle 19 WASM-Sprachen sowie jedes ueber `dc-ext` installierte Paket mit `outline.scm`) ruft `extract_symbols_treesitter` generisch `dc_editor_core::extract_outline_symbols_for_pack(pack_id, text)` auf.
  3. Die `outline.scm`-Query nutzt ein einheitliches Capture-Schema (`@definition.function`, `@definition.method`, `@definition.class`, `@definition.struct`, `@definition.interface`, `@definition.enum`, `@definition.type`, `@definition.module`, `@definition.constant`, `@definition.section`, `@definition.resource` + `@name`), sodass `dc-index` ohne eine einzige Zeile sprachspezifischen AST-Codes Symbole aus Go, C, C++, C#, PHP, Ruby, Kotlin, Swift, Bash, YAML, TOML, Dockerfile, Vue, Svelte, GraphQL, Lua, Zig, HCL, Protobuf und beliebigen Extension-Paketen indiziert.

---

## 5. LSP-Registry, sicherer Auto-Installer & Custom-Server (`crates/dc-lsp`)

### 5.1 Versionierte Registry (`crates/dc-lsp/data/lsp-registry.json`)

Schema-Version `1`, eingebettet via `include_str!("../data/lsp-registry.json")`.
Jeder Eintrag enthaelt:
- `id` (z.B. `"gopls"`, `"clangd"`, `"csharp-ls"`, `"intelephense"`, `"ruby-lsp"`, `"kotlin-lsp"`, `"sourcekit-lsp"`, `"bash-language-server"`, `"yaml-language-server"`, `"taplo"`, `"dockerfile-language-server"`, `"lua-language-server"`, `"zls"`, `"terraform-ls"`, `"vue-language-server"`, `"eslint"`, plus bestehende Server `vtsls`, `typescript-language-server`, `rust-analyzer`, `basedpyright`, `ruff`, `jdtls`, `vscode-html-language-server`, `vscode-css-language-server`, `vscode-json-language-server`, `svelte-language-server`, `tailwindcss-language-server`, `angular-language-server`, `sql-language-server`, `graphql-language-service-cli`, `protols` — **insgesamt 30 Server**).
- `displayName`, `serverKind` (`LspServerKind`), `languages`, `fileExtensions`, `rootMarkers`, `binaryNames`, `args`, `initializationOptions`, `version` (gepinnt), `license`, `homepage`, `description`, `installStrategy` (`npm` | `github_release` | `go_install` | `cargo` | `pip` | `uv` | `dotnet_tool` | `gem` | `system`), `packageSpec`, `requiresRuntime`, `artifacts` (Plattform-Map `macos-arm64`, `macos-x64`, `linux-x64`, `linux-arm64`, `windows-x64` mit `url`, `sha256`, `archiveKind`, `entrypointRelPath`), `installHint`.

### 5.2 Erweiterung von `LspServerKind` und Multi-Server-Orchestrierung

- `LspServerKind` (`crates/dc-lsp/src/protocol.rs`) bleibt `Copy + Eq + Hash` und wird um die neuen Sprachserver-Klassen erweitert:
  `Go`, `Clangd`, `CSharp`, `Php`, `Ruby`, `Kotlin`, `Swift`, `Bash`, `Yaml`, `Toml`, `Dockerfile`, `Lua`, `Zig`, `Terraform`, `GraphQl`, `Protobuf`, `Custom`.
- `LspOrchestrator` unterstuetzt zusaetzlich:
  - `lsp_servers_dir: Option<PathBuf>` (IDE-eigenes Verzeichnis `app_config_dir()/lsp-servers/`).
  - Registrierte `CustomLspServerSpec` (User + freigegebene Projekt-Server) inklusive `initializationOptions` und benutzerdefinierten `env`-Variablen.
  - Discovery-Reihenfolge: `IdeManaged` -> `CustomConfig` -> (nur wenn trusted: `WorkspaceNodeModules` / `WorkspaceVenv`) -> `SystemPath` / `Rustup` / `GoBin` / `JavaEnv`.

### 5.3 Sicherer Auto-Installer (`crates/dc-lsp/src/installer.rs`)

- **Zielverzeichnis:** strikt `app_config_dir()/lsp-servers/<server-id>/<version>/` + Lockfile `installed-servers.json`. Niemals global, niemals per IPC-Parameter `config_dir` ueberschreibbar.
- **Nutzerbestaetigung:** `confirmed: bool` Pflichtparameter; `confirmed == false` -> sofort `DcErrorCode::PermissionDenied`.
- **Restricted Mode:** Strikte Sperre via `require_trusted_workspace_or_active` (und in `DANGEROUS_COMMANDS` + `forbiddenInDetached` + `trust.rs`-Tests verifiziert).
- **Download- & Archiv-Sicherheit (GitHub-Release / Archive):**
  1. HTTPS-only (`allow_loopback_http: false` in Produktion; nur `#[doc(hidden)]` fuer lokale Loopback-Integrationstests).
  2. `reqwest::redirect::Policy::none()` + explizite Redirect-Schleife (max. 5 Hops), die bei jedem Hop HTTPS erzwingt (HTTP-Downgrade -> harter Abbruch).
  3. Gestreamtes Byte-Limit (`MAX_LSP_DOWNLOAD_BYTES = 256 MiB`, in Tests konfigurierbar) vor vollstaendigem Schreiben.
  4. **SHA-256-Pruefung vor Entpacken:** Wird waehrend des Downloads berechnet; bei Abweichung werden Temp-Archiv & Staging sofort geloescht -> keine kaputte Installation!
  5. **Zip-Slip / Tar-Slip / Symlink-Schutz:** Ablehnung von `..`, absoluten Pfaden, Symlinks, Hardlinks, Sonderdateien; Limits fuer entpackte Gesamtgroesse (`MAX_LSP_EXTRACTED_BYTES = 512 MiB`) und Eintragsanzahl (`MAX_LSP_ARCHIVE_ENTRIES = 16384`).
  6. Atomares Staging -> Move in `<lsp_servers_dir>/<id>/<version>/` + atomares Lockfile-Update.
- **Isolierte Paketmanager-Installationen (ebenfalls nur in `<lsp_servers_dir>/<id>/<version>/`):**
  - `npm`: `npm install --prefix <staging> --no-save --ignore-scripts <pkg>@<version>`
  - `go_install`: `GOBIN=<staging>/bin go install <pkg>@v<version>`
  - `cargo`: `cargo install --root <staging> --locked --version <version> <crate>`
  - `pip`/`uv`: isoliertes Venv `<staging>/venv` + `pip install <pkg>==<version>` (bzw. `uv pip install`)
  - `dotnet_tool`: `dotnet tool install --tool-path <staging>/bin --version <version> <pkg>`
  - `gem`: `gem install --install-dir <staging>/gem --bindir <staging>/bin -v <version> <pkg>`
- **Fortschritt & Update-Erkennung:**
  - Streaming-Events (`LspInstallProgress`) ueber `tauri::ipc::Channel`.
  - Vergleich `installed_version != entry.version` liefert `updateAvailable: true` + `latestVersion`.

### 5.4 Benutzerdefinierte Server (`crates/dc-lsp/src/custom.rs`)

- **User-Konfiguration:** `app_config_dir()/lsp.json` (`CustomLspConfigFile { schema_version: 1, servers: Vec<CustomLspServerSpec> }`).
- **Projekt-Konfiguration:** `<workspace>/.dc/lsp.json`:
  - Laden ausschliesslich ueber `dc_core::resolve_confined_path(workspace_root, &workspace_root.join(".dc/lsp.json"))` -> Symlinks ausserhalb des Workspaces werden blockiert!
  - Kanonischer **Spec-Hash** (`sha256` ueber `id`, `command`, `args`, `env`, `initializationOptions`).
  - Freigabe-Store in `app_config_dir()/lsp-project-approvals.json` (`workspace_canonical_path -> server_id -> approved_spec_hash`).
  - Im **Restricted Mode** werden Projekt-Server **niemals** aktiviert oder gestartet (`effective_custom_servers_for_workspace` liefert fuer `trusted == false` ausschliesslich User-Server bzw. blockiert Projekt-Server vollstaendig).

---

## 6. Erweiterungspunkt `crates/dc-ext` (`language_packs.rs`)

- Speicherort: `app_config_dir()/extensions/language-packs/<pack-id>/`.
- Deklaratives Manifest: `dc-language-pack.json` (gleiche `LanguagePackManifest`-Struktur wie in `dc-editor-core`).
- Operationen in `crates/dc-ext/src/language_packs.rs`:
  - `install_language_pack_extension(config_dir, source_path, confirmed)` (unterstuetzt Verzeichnis oder `.zip`-Archiv; confined via `resolve_confined_path`, Zip-Slip/Symlink-Schutz, SHA-256-Pruefung fuer `.wasm`, Syntax-/Kompilier-Check der `.scm`-Queries vor Aktivierung!).
  - `list_language_pack_extensions(config_dir)`
  - `set_language_pack_extension_enabled(config_dir, pack_id, enabled)`
  - `uninstall_language_pack_extension(config_dir, pack_id)`
- Live-Kopplung: `apps/ide/src-tauri` laedt beim App-Start alle aktivierten `dc-ext`-Sprachpakete in `dc_editor_core::global_language_pack_registry()` und synchronisiert Install/Enable/Disable/Uninstall sofort mit den offenen `EditorSession`-Instanzen (Cache-Invalidierung + Neu-Parse).

---

## 7. IPC-Vertraege, Security & Frontend-UI

### 7.1 Neue Tauri-Commands (ALLE ohne `config_dir`-Parameter!)

| Command | Trust-Gate / Dangerous | Beschreibung |
|---|---|---|
| `language_pack_list` | Read-only (main-ide) | Liste aller Built-in (Native + WASM) & Extension-Sprachpakete inkl. Status, Endungen, Lizenz, LSP-IDs |
| `language_pack_suggest_for_path` | Read-only (main-ide) | Prueft Dateipfad auf aktives Sprachpaket, deaktiviertes Paket oder Katalog-/Install-Empfehlung |
| `language_pack_set_enabled` | **DANGEROUS** + Trust | Aktiviert/deaktiviert ein Sprachpaket (persistiert in `app_config_dir()` + aktualisiert Editor-Registry) |
| `language_pack_install_extension` | **DANGEROUS** + Trust + `confirmed: true` | Installiert ein deklaratives Sprachpaket (Ordner/`.zip`) ueber `dc-ext` in `app_config_dir()/extensions/language-packs/` |
| `language_pack_uninstall_extension` | **DANGEROUS** + Trust | Deinstalliert ein `dc-ext`-Sprachpaket und entfernt es live aus der Editor-Registry |
| `lsp_registry_list` | Read-only (main-ide) | Vollstaendiger LSP-Registry-Status (30 Server, Discovery-Quelle, Version, `updateAvailable`, `installable`, `languages`, passend fuer `activeFilePath?`) |
| `lsp_install_server` | **DANGEROUS** + Trust + `confirmed: true` | Installiert/aktualisiert einen Registry-LSP-Server isoliert nach `app_config_dir()/lsp-servers/` mit `Channel<LspInstallProgress>` |
| `lsp_uninstall_server` | **DANGEROUS** + Trust | Entfernt einen IDE-verwalteten LSP-Server aus `app_config_dir()/lsp-servers/` |
| `lsp_load_custom_servers` | Read-only (main-ide) | Laedt User-`lsp.json` und (confined) Projekt-`.dc/lsp.json` inkl. Spec-Hash & Approval-Status |
| `lsp_save_user_custom_servers` | **DANGEROUS** + Trust | Speichert User-`lsp.json` in `app_config_dir()` |
| `lsp_approve_project_server` | **DANGEROUS** + Trust + `confirmed: true` | Genehmigt oder widerruft einen `.dc/lsp.json`-Server fuer einen konkreten `spec_hash` |

Alle Commands werden in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs`, `trust.rs` und `export_ipc_types.rs` (`ts-rs` + echte Rust-Fixtures) eingetragen.

### 7.2 Frontend-UI (Angular 22, zoneless, Signals, Design Tokens)

1. **`LspStatusPopoverComponent` (`packages/ide-workbench/src/lsp/lsp-status-popover.component.ts`):**
   - Nimmt `activeFilePath` und `activeLanguageId` als `input()`.
   - Abschnitt **"Active File"** oben: zeigt alle Server fuer die aktuell geoeffnete Datei (Status, Version, Restart, Logs — oder wenn fehlend: **"Install `<server>` (vX.Y.Z)"** mit expliziter Bestaetigungsleiste **"Confirm Install"** / **"Cancel"** vor dem Aufruf von `lsp_install_server(..., confirmed: true)`, bzw. **"Update to vX.Y.Z"** bei veralteter IDE-verwalteter Version). Im Restricted Mode klar gesperrt mit Hinweis + "Trust Folder"-Aktion.
   - Abschnitt **"All Language Servers"**: filterbare Registry-Uebersicht + Custom-Server.
2. **Inline-Editor-Hinweisbanner (`apps/ide/src/app/workbench/` & `packages/super-editor`):**
   - Wenn eine Datei mit bekanntem Sprachpaket (z.B. `.go`) geoeffnet ist und der zugehoerige LSP-Server (`gopls`) nicht installiert ist: dezenter, schliessbarer Hinweis im LSP-Status-Pill / Editor-Kopf, der direkt das LSP-Installationsangebot im Popover oeffnet (mit ehrlicher Bestaetigungspflicht).
   - Wenn eine Datei mit unbekanntem Dateityp (`plainText` ohne Sprachpaket) oder deaktiviertem Sprachpaket geoeffnet wird: ehrliches Angebot, das passende Sprachpaket zu aktivieren oder ueber Extensions / Language Packs zu installieren.
3. **Settings > Languages & LSP (`packages/ide-workbench/src/settings/pages/`):**
   - Neue modulare Seite `settings-languages-lsp-page.component.ts` mit Tabs/Abschnitten:
     - **Language Packs**: Liste aller 29+ Pakete (10 Native + 19 WASM + Extensions), Toggle Enable/Disable, Install from Folder/Zip.
     - **LSP Registry**: Suchbare Tabelle aller 30 Server mit Version, Lizenz, Strategie, Install/Update/Uninstall (mit Bestaetigung).
     - **Custom Servers**: Editor fuer User-`lsp.json` + Genehmigungsliste fuer Projekt-`.dc/lsp.json` (zeigt Spec-Hash & Trust-Status).

---

## 8. Benchmark- & Testplan

### 8.1 Automatisierte Tests
- **Rust (`dc-editor-core`):**
  - Alle 19 mitgelieferten WASM-Grammatiken laden, parsen jeweils eine echte Fixture-Datei fehlerfrei (`root_node().has_error() == false` und nicht-leere Highlight-Spans!), und alle 19 `highlights.scm`-, `folds.scm`- und `outline.scm`-Queries kompilieren fehlerfrei.
  - YAML, TOML und Dockerfile liefern echte Tree-sitter-AST-Spans (alte handgeschriebene Lexer entfernt).
  - Benchmark `#[ignore]` (`measure_wasm_grammar_load_and_highlight_vs_native`): misst reale Cold-Load-Zeit, Warm-Load-Zeit und Highlight-Durchsatz (Zeilen/s & ms/Frame) von WASM-Grammatik (z. B. Go & YAML) gegen native Grammatik (Rust & TypeScript).
- **Rust (`dc-index`):**
  - Generische `outline.scm`-Symbolextraktion fuer Go, PHP, Ruby, Kotlin, C++, C#, Swift, Lua, Zig, HCL, Protobuf, GraphQL etc.
- **Rust (`dc-lsp`):**
  - `lsp-registry.json` parst fehlerfrei, enthaelt >= 16 geforderte + alle bestehenden Server, jede Strategie & Plattform valide.
  - Installer-Integrationstests gegen echten lokalen Loopback-HTTP-Server:
    - gueltige SHA-256 -> atomare Installation + Lockfile + `updateAvailable`-Check
    - falsche SHA-256 -> harter Abbruch, keine kaputte Installation/Temp-Reste
    - HTTP-Redirect-Downgrade -> blockiert
    - uebergrosse Antwort (> Limit) -> gestreamt abgebrochen
    - Zip-Slip (`../evil`) & Symlink im Archiv -> blockiert
    - `confirmed: false` -> `PermissionDenied`
  - `.dc/lsp.json`: Symlink-Confinement-Test, Spec-Hash-Invalidierung bei Aenderung, Restricted-Mode-Sperre.
- **Rust (`dc-ext`):**
  - Deklaratives Sprachpaket installieren -> in `dc-editor-core` laden -> Highlighting & Outline aktiv -> deaktivieren -> deinstallieren.
- **Rust (`dev-commander-ide`):**
  - `trust.rs`: alle neuen `DANGEROUS_COMMANDS` im Restricted Mode blockiert.
  - `export_ipc_types`: alle neuen DTOs + reale Rust-Fixtures exportiert (`pnpm ipc:types:check`).
- **Frontend (Vitest):**
  - `ipc-contract-generated.spec.ts` deckt alle neuen Commands mit realen Rust-Fixtures ab.
  - Unit-Tests fuer `LspStatusPopoverComponent` (Go-Datei -> `gopls`-Installationsangebot mit Bestaetigungspflicht, Restricted Mode, Update-Hinweis) und Settings Languages/LSP.
- **Desktop-E2E (`e2e/desktop/language-packs-lsp-registry.spec.ts`, echte Tauri-App OHNE `SKIP_BUILD`):**
  - Oeffnet echte `.go`-Datei im `<dc-super-editor>`, verifiziert echte Syntax-Highlighting-Token-Klassen (`syn-keyword`, `syn-string`, `syn-function`, etc., KEIN PlainText!), und verifiziert, dass das Installationsangebot fuer `gopls` im LSP-Status-Popover erscheint und eine explizite Bestaetigung erfordert.

### 8.2 Gemessene Benchmark-Werte (WASM vs. Native)

*(Gemessen mit `cargo test -p dc-editor-core --release -- --ignored measure_wasm_grammar --nocapture` auf macOS arm64, `tree-sitter 0.25.10` + `wasmtime 29.0.1` Cranelift JIT):*

| Metrik | WASM Go (`go`) | WASM YAML (`yaml`) | Nativ einkompiliert (`rust`) | Bewertung |
|---|---|---|---|---|
| **Cold Load** (Gzip-Entpacken + SHA-256 + `wasmtime` JIT + Query-Compile) | **39,46 ms** | **39,70 ms** | `0 ms` (statisch gelinkt) | Einmalig beim ersten Oeffnen einer Datei dieser Sprache (< 40 ms) |
| **Warm Lookup** (Cache-Hit `Arc<CompiledWasmLanguage>`) | **0,044 us** (44 ns) | — | `0 us` | Vernachlaessigbar |
| **Vollstaendiges AST-Parsing (~3.200 Zeilen)** | **18,51 ms** (3.204 Zeilen) | — | **5,74 ms** (3.202 Zeilen) | ~3,2x WASM-JIT-Faktor, dennoch < 20 ms fuer 3.200 Zeilen |
| **Highlight-Durchsatz (~3.200 Zeilen, `highlights.scm` vs. AST-Walk)** | **232.794 Zeilen/s** (13,76 ms gesamt, 6.403 Spans) | — | **17.074 Zeilen/s** (187,53 ms gesamt, 8.403 Spans) | `QueryCursor::set_byte_range` auf `highlights.scm` uebertrifft den bestehenden nativen AST-Walk deutlich |
| **Highlight-Latenz pro 50-Zeilen-Viewport-Frame** | **0,215 ms / Frame** | — | **2,928 ms / Frame** | Weit unter dem 16-ms-60-fps-Budget |
