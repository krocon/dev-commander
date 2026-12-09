# Design-Dokument: Prompt 016 - Kontext-Engine (echte @-Mentions, Regeldateien, semantischer Index, Memory)

> **Prompt:** `prompts/016-kontext-engine-mentions-regeln-semantischer-index-memory.md`
> **Abhaengigkeiten (alle in `prompts/done/` verifiziert):** `009`, `010`, `011`, `012`, `013`, `014`, `015`
> **Datum:** 2026-12-09

---

## 1. Verifizierter Ist-Zustand im Code & Nebenbefunde

Die direkte Code-Inspektion bestaetigt die Befunde aus `prompts/ANALYSE-2026-12.md` (B7, 3.1) und legt zwei zusaetzliche Bugs offen:

| Bereich | Ist-Zustand im Code | Fundstelle |
|---|---|---|
| Chat-Anhaenge | `attachActiveFile()` haengt `this.activeSelection().trim() \|\| "// Active file: ${path}"` an; `attachGitDiff()` haengt `"// Working-tree diff context for ..."` an; `attachActiveSymbol()` sendet nur `activeSelection()`. Kein `@`-Mention-Picker, kein Drag-and-drop. | `packages/ide-workbench/src/ai/ai-assistant-panel.component.ts:2178-2201` |
| Agent-Anhaenge | `attachActiveFile()` fuegt nur `acpAttachments` hinzu; kein allgemeiner Mention-Picker im Agent-Panel. | `packages/ide-workbench/src/ai-agent/ai-agent-panel.component.ts:2375-2389` |
| `@terminal` | Einziger echter Anhang bisher via `onShellExplainError` -> `addContextItem('terminalError', ...)`. | `apps/ide/src/app/workbench/ide-workbench.controller.ts:6418-6434` |
| Regeldateien | `collect_project_rule_files` liest nur Root-`AGENTS.md`/`CLAUDE.md`/`GEMINI.md` (`providers.rs:27, 1715`). `collect_scoped_rule_files` (`agent_tools.rs:440`) liest nur verschachtelte `AGENTS.md`/`CLAUDE.md`/`GEMINI.md` im Agent-Loop. Keine `.cursor/rules/*`, `.cursorrules`, `.github/copilot-instructions.md`, `.github/instructions/*`, keine YAML-Frontmatter-Globs, keine Nutzer-Regeln, keine einheitliche Anwendung in Inline-Edit & Code-Review, kein "Aktive Regeln"-Inspektor. | `crates/dc-ai/src/providers.rs:1715`, `crates/dc-ai/src/agent_tools.rs:440`, `crates/dc-ai/src/live_workflows.rs:149,593` |
| `dc-index` | SQLite WAL + `files`, `symbols`, `imports`, `css_vars`, `files_fts` + Tree-sitter-Symbole (`ts_symbols.rs`) + `BackgroundIndexerHandle` (`background.rs`). Keine Code-Chunks, keine Embeddings, kein Hybrid-Retrieval (`codebase_search`). | `crates/dc-index/src/{store.rs,ts_symbols.rs,background.rs}` |
| Chat & Memory | `AiAssistantService` haelt Chat-Sitzungen nur im RAM (`signal<AiChatSession[]>`); kein persistenter Chat-Store, keine Volltextsuche ueber Verlauf, kein Projekt-Memory (`.dc/memory/`). | `packages/ide-workbench/src/ai/ai.service.ts` |
| **Nebenbefund 1 (UTF-8 Panic)** | `crates/dc-index/src/analysis.rs:1293` slict `&code[i..i + 2]` ohne ASCII-/Char-Boundary-Pruefung. Bei Mehrbyte-UTF-8-Zeichen (`—`, `ɵ`, Emojis) panict `tokenize_for_clones`. | `crates/dc-index/src/analysis.rs:1292-1293` |
| **Nebenbefund 2 (DB-Pfad-Mismatch)** | `indexer_arch_commands.rs:113` & `wave3_commands.rs:385` oeffnen `default_cache_db_path(&cfg, &root)`, waehrend `ai_commands.rs:1032,1266,1827`, `session_commands.rs:1007` und `mcp_commands.rs:833,881` `default_cache_db_path(&cfg.join("cache"), &root)` oeffnen! Dadurch lesen Chat, Agent und IDE-MCP-Server einen anderen (leeren) SQLite-Pfad als der Hintergrund-Indexer. | `apps/ide/src-tauri/src/{indexer_arch_commands.rs,ai_commands.rs,mcp_commands.rs,session_commands.rs}` |

Beide Nebenbefunde werden im Rahmen von Prompt 016 sauber behoben und per Regressionstest abgesichert.

---

## 2. Architekturentscheidungen

### E1: Einheitlicher DB-Pfad & UTF-8-Härtung (`dc-index` + `src-tauri`)
- `crates/dc-index/src/analysis.rs`: Vor `&code[i..i + 2]` wird `bytes[i].is_ascii() && bytes[i + 1].is_ascii()` geprueft (zusaetzlicher Audit aller weiteren Byte-Slices in `analysis.rs`). Regressionstest mit `—`, `ɵ` und 4-Byte-Emoji.
- `apps/ide/src-tauri/src/indexer_arch_commands.rs`: Exportiert eine zentrale Hilfsfunktion `pub(crate) fn workspace_index_db_path(config_dir: &Path, workspace_root: &Path) -> PathBuf` (kanonisiert `workspace_root` via `std::fs::canonicalize().unwrap_or(...)` und ruft `WorkspaceIndexStore::default_cache_db_path(config_dir, &canonical)`). Alle Aufrufer (`indexer_arch_commands`, `wave3_commands`, `ai_commands`, `session_commands`, `mcp_commands`, `context_commands`) nutzen denselben Pfad.

### E2: Echte @-Mentions (`crates/dc-ai/src/mentions.rs` + `apps/ide/src-tauri/src/context_commands.rs`)
Alle 13 Mention-Arten werden typisiert und vollstaendig in Rust aufgeloest:

| Mention (EN / DE) | Kind (`ContextItemKind`) | Datenquelle in Rust | Restricted Mode | `.dcaiignore` & Redaction |
|---|---|---|---|---|
| `@file` / `@datei` | `openFile` | Live-Buffer aus `BackendState.editors` (`dc-editor-core`) oder `resolve_confined_path` von Disk | Erlaubt (read-only) | Strikt geblockt wenn ignoriert; `redact_agent_secrets` |
| `@folder` / `@ordner` | `folder` | `resolve_confined_path`, sortierte Baumliste + begrenzte Dateivorschauen | Erlaubt (read-only) | Ignorierte Dateien/Ordner ausgelassen + gezaehlt; Redaction |
| `@symbol` | `symbol` | `dc-index::search_symbols` + echte Quellcode-Zeilen aus Live-Buffer/Disk | Erlaubt (read-only) | Ignorierte Dateien uebersprungen; Redaction |
| `@selection` / `@selektion` | `selection` | Aktiver `EditorSession`-Selection-Text (`dc-editor-core`) inkl. Pfad & Zeilenbereich | Erlaubt (read-only) | Prueft Pfad gegen `.dcaiignore`; Redaction |
| `@open-tabs` / `@offene-tabs` | `openTabs` | Alle offenen `EditorSession`-Tabs inkl. ungespeicherter Aenderungen | Erlaubt (read-only) | Ignorierte Tabs uebersprungen; Redaction |
| `@git-diff` | `gitDiff` | `dc-git` (`workingTree`, `staged`, `branch:<name>`) | **Gesperrt (`PermissionDenied`)** | Diff-Sektionen ignorierter Dateien entfernt; Redaction |
| `@commit` | `commit` | `dc-git` (`commit_detail` fuer Hash oder `HEAD`) | **Gesperrt (`PermissionDenied`)** | Ignorierte Dateien aus Diff gefiltert; Redaction |
| `@problems` | `diagnostics` | Live-LSP-Diagnostics aus `BackendState.lsp` (optional Pfadfilter) | Erlaubt (read-only) | Ignorierte Dateien gefiltert; Redaction |
| `@terminal` | `terminalError` | Aktueller Terminal-Scrollback-Puffer aus `BackendState.pty` (`dc-shell`) | Erlaubt (read-only) | `redact_agent_secrets` |
| `@test-failures` / `@test-fehler` | `testFailures` | Letzte fehlgeschlagene Testfaelle aus `BackendState.test_registry` (`dc-test`) | Erlaubt (read-only) | Pfade geprueft; Redaction |
| `@url` | `url` | `reqwest` (HTTPS-only, Hop-by-Hop-Redirect-Check, DNS-SSRF-Schutz, Streaming-Limit 512 KiB) | **Gesperrt (`PermissionDenied`)** | HTML->Text bereinigt; Redaction |
| `@image` / `@bild` | `image` | Confined Workspace-Bilddatei ODER Base64-Paste/Drop (Magic-Byte-Pruefung PNG/JPEG/WEBP/GIF, max. 8 MiB) | Erlaubt (lokal confined / Paste) | Pfad gegen `.dcaiignore` geprueft |
| `@mcp` | `mcpResource` | `BackendState.ai_registry.mcp_manager.read_resource(server_id, uri)` | **Gesperrt (`PermissionDenied`)** | `redact_agent_secrets` |

**Kuerzungs- und Token-Vertrag (`ContextItem`):**
- `ContextItem` wird rueckwaertskompatibel (`#[serde(default)]`) erweitert um:
  - `token_estimate: usize`
  - `truncated: bool`
  - `original_bytes: Option<usize>`
  - `truncation_notice: Option<String>`
  - `redacted_secrets: usize`
  - `mime_type: Option<String>`
  - `image_base64: Option<String>`
- Standard-Limit pro Text-Anhang: `DEFAULT_MAX_MENTION_BYTES = 24 * 1024` (ca. 6.000 Tokens), konfigurierbar bis `64 * 1024`. Bei Ueberschreitung wird an einer UTF-8-Char-Boundary gekuerzt, `truncated = true` gesetzt, `original_bytes` befuellt, `truncation_notice` erstellt und ein sichtbarer Kuerzungshinweis (`\n... [truncated: ...]`) angehaengt. Niemals stillschweigend!

**SSRF- & HTTPS-Schutz fuer `@url`:**
1. Schema muss exakt `https` sein (kein `http://`, `file://`, `ftp://`, `data:`).
2. Kein Benutzername/Passwort in URL (`userinfo` verboten).
3. DNS-Aufloesung vor dem Request (`tokio::net::lookup_host`); jede aufgeloeste IP (IPv4 & IPv6, inkl. IPv4-mapped IPv6 `::ffff:127.0.0.1`) wird geprueft und abgewiesen bei: Loopback, Private (RFC 1918 / ULA `fc00::/7`), Link-Local (`169.254.0.0/16`, `fe80::/10`), Unspecified (`0.0.0.0`, `::`), CGNAT (`100.64.0.0/10`), Multicast, Broadcast, Dokumentation/Benchmark-Ranges.
4. Redirects werden manuell Hop-fuer-Hop verfolgt (max. 5 Hops); jeder Redirect-Target durchlaeuft erneut Schritte 1-3!
5. Streaming-Body-Limit (`MAX_URL_FETCH_BYTES = 512 KiB`) wird Chunk-fuer-Chunk mit `reqwest::Response::chunk()` geprueft, bevor weiterer Speicher allokiert wird.

### E3: Multi-Format-Regel-Engine (`crates/dc-ai/src/rules.rs`)
Unterstuetzt alle geforderten Quellen, alle ueber `dc_core::resolve_confined_relative_path` geladen (kein Symlink-Escape):
1. **Nutzerweite Regeln** (`<app_config_dir>/user_rules.json` - kein `config_dir`-IPC-Parameter): Liste aus `UserRuleEntry { id, title, content, globs, enabled }`.
2. **Root- & verschachtelte Markdown-Regeln**: `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` im Workspace-Root sowie in allen Elternverzeichnissen der referenzierten/aktiven Pfade, deterministisch nach `(Verzeichnistiefe, Dateiname)` sortiert, damit die naechstgelegene Datei die Wurzelregeln ergaenzt bzw. im Prompt gewinnt.
3. **Cursor-Regeln**:
   - `.cursorrules` im Workspace-Root (immer aktiv).
   - `.cursor/rules/*` (`.mdc`, `.md`, `.txt`, rekursiv innerhalb `.cursor/rules`): YAML-Frontmatter-Parser fuer `description`, `globs` (kommaseparierter String oder YAML-Liste) und `alwaysApply` (`true`/`false`).
4. **GitHub-Copilot-Regeln**:
   - `.github/copilot-instructions.md` im Workspace-Root (immer aktiv).
   - `.github/instructions/*` (`.instructions.md`, `.md`): YAML-Frontmatter-Parser fuer `description` und `applyTo` (kommaseparierter String oder YAML-Liste).

Jede aktive Regel wird als `ActiveRuleEntry` mit `source_kind`, `path`, `scope`, `match_reason`, `matched_glob`, `token_estimate`, `byte_len`, `content`, `precedence`, `truncated` zurueckgegeben.
**Einheitliche Anwendung in allen 4 Workflows:**
- Chat (`run_streaming_chat_with_read_tools`)
- Agent (`run_agent_loop_v2` / `ai_agent_run`)
- Inline-Edit (`generate_inline_code_live` / `ai_generate_inline_code`)
- Code-Review (`run_code_review_live` / `ai_code_review_live`)

### E4: Semantischer Index, Embeddings & Hybrid-Retrieval (`crates/dc-index`)
- **Tree-sitter-Chunking (`crates/dc-index/src/chunks.rs`):**
  - AST-Grenzen fuer TS/TSX, JS/JSX, Rust, Python, Java, SQL, CSS (`function`, `method`, `class`, `interface`, `struct`, `enum`, `trait`, `impl`, `mod`, `def`).
  - Uebergrosse Knoten (> 120 Zeilen / > 4.000 Zeichen) werden mit 10 Zeilen Overlap unter Beibehaltung des Symbolkopfes geteilt.
  - Fallback fuer nicht-AST-Sprachen oder Top-Level-Code: Sliding-Window (60 Zeilen, 10 Zeilen Overlap).
  - Jeder Chunk traegt `content_hash = sha256(language + "\n" + symbol + "\n" + content)`.
- **SQLite-Schema-Erweiterung (`crates/dc-index/src/store.rs`):**
  - `code_chunks(chunk_id PRIMARY KEY, rel_path, symbol_name, symbol_kind, start_line, end_line, language, content, content_hash, updated_at)` + Indizes auf `rel_path` und `content_hash`.
  - `chunk_embeddings(content_hash, model, dimensions, vector BLOB, updated_at, PRIMARY KEY(content_hash, model))` -> **Content-Hash-Deduplizierung** (unveraenderte Chunks ueberspringen Embedding-Aufrufe vollstaendig!).
  - `chunks_fts` (FTS5 ueber `chunk_id`, `rel_path`, `symbol_name`, `content`).
  - **Dokumentierte Skalierungsgrenze:** Exakter Cosine-Scan ueber kompakte `f32`-LE-BLOBs bis `MAX_EXACT_VECTOR_SCAN_CHUNKS = 50_000` Chunks (~150 MB bei 768 Dims). Oberhalb von 50.000 Chunks schaltet `hybrid_search` automatisch auf 2-stufiges Candidate-Prefiltering (Top-500 aus FTS5 + Symbol + Importgraph -> exaktes Vektor-Reranking), sodass Latenz und RAM auch in sehr grossen Monorepos strikt begrenzt bleiben.
- **Embedding-Provider (`crates/dc-index/src/embeddings.rs`):**
  - Standard: lokales Ollama (`http://127.0.0.1:11434`, `/api/embed` mit Fallback auf `/api/embeddings`, Default-Modell `nomic-embed-text`).
  - Cloud-Provider (`OpenAi`, `Gemini`): **nur** wenn `cloud_embeddings_consent == true` (Default `false`), sonst harter `PermissionDenied`-Fehler in Rust.
  - Wenn Ollama/Provider nicht konfiguriert oder nicht erreichbar: ehrlicher `fts5Only`-Modus ohne Fake-Vektorscores (`vector_score: None`), sichtbar in `SemanticIndexStatus` und der Indexer-UI.
  - Inkrementelles Re-Embedding ueber `BackgroundIndexerHandle` bei jeder Dateiaenderung aus `WorkspaceWatcher`.
- **Hybrid-Retrieval (`crates/dc-index/src/hybrid.rs`):**
  - Kombiniert (1) FTS5-BM25 (`chunks_fts` + `symbols`), (2) Vektor-Cosine-Aehnlichkeit (nur wenn echte Embeddings vorliegen), (3) Import-/Symbolgraph-Boost (`imports`-Kanten aus `dc-index` + optional `dc-arch`-Importaufloesung / aktive `context_files`) per gewichteter Reciprocal Rank Fusion (RRF).
  - Akzeptiert eine `.dcaiignore`-Filterfunktion (`is_ignored: impl Fn(&str) -> bool`) sowie Secret-Redaction.
  - Angebunden als Tool `codebase_search` in:
    1. Agent-Loop v2 (`crates/dc-ai/src/agent_tools.rs` & `agent_loop.rs`)
    2. AI-Chat Read-Only-Tools (`crates/dc-ai/src/live_workflows.rs`)
    3. IDE-MCP-Server (`crates/dc-mcp/src/server.rs` & `apps/ide/src-tauri/src/mcp_commands.rs`)

### E5: Persistenter Chat-Verlauf & Projekt-Memory (`.dc/memory/`)
- **Chat-Store (`crates/dc-ai/src/chat_store.rs`):**
  - Pro Projekt eigene SQLite-WAL-Datenbank unter `<app_config_dir>/chat-history/<workspace_hash>.sqlite3` (kein `config_dir`-IPC-Parameter!).
  - Tabellen: `chat_sessions`, `chat_messages`, `chat_messages_fts` (FTS5 Volltextsuche).
  - Nach Neustart automatisch geladen, durchsuchbar, fortsetzbar, loeschbar.
- **Projekt-Memory (`crates/dc-ai/src/memory.rs`):**
  - Markdown-Dateien unter `<workspace>/.dc/memory/<slug>.md`, strikt ueber `dc_core::resolve_confined_relative_path` geladen/geschrieben/geloescht und gegen `.dcaiignore` geprueft.
  - Agenten duerfen **niemals** stillschweigend in `.dc/memory/` schreiben: das Agent-Tool `propose_memory` gibt einen strukturierten Vorschlag (`MemoryProposal`) zurueck, der in der UI bestaetigt werden muss. Erst die explizite Nutzerbestaetigung ruft `ai_memory_save` (Workspace-Trust-gesichert!) auf.
  - Bestaetigte Notizen fliessen transparent als `ContextItemKind::ProjectMemory` in den Prompt ein und sind im UI einsehbar, editierbar und loeschbar.

---

## 3. IPC-Vertraege & Sicherheits-Matrix

Alle neuen Tauri-Commands erhalten `#[derive(ts_rs::TS)]`-DTOs, werden in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs`, `trust.rs` und `export_ipc_types.rs` registriert:

| Command | Trust-Policy | Detached Window | Beschreibung |
|---|---|---|---|
| `ai_resolve_mention` | `Url`, `GitDiff`, `Commit`, `McpResource` -> `require_trusted_workspace_or_active`; lokale read-only Mentions erlaubt | Verboten | Loest alle 13 Mention-Arten in Rust auf (`.dcaiignore`, Redaction, Kuerzung) |
| `ai_list_mention_candidates` | Read-only (bei `commit` in Restricted Mode leere Liste ohne Git-Subprozess) | Verboten | Liefert Fuzzy-Kandidaten fuer `@`-Picker |
| `ai_resolve_effective_rules` | Read-only (confined) | Verboten | Loest alle Regelformate + Nutzer-Regeln auf |
| `ai_load_user_rules` | App-Config (kein `config_dir`-Param) | Verboten | Laedt globale Nutzer-Regeln |
| `ai_save_user_rules` | App-Config (kein `config_dir`-Param) | Verboten | Speichert globale Nutzer-Regeln |
| `index_semantic_status` | Read-only | Verboten | Liefert `SemanticIndexStatus` (Chunks, Embeddings, Modus, Modell) |
| `index_load_embedding_config` | App-Config (kein `config_dir`-Param) | Verboten | Laedt Embedding-Konfiguration |
| `index_save_embedding_config` | App-Config (kein `config_dir`-Param) | Verboten | Speichert Embedding-Konfiguration (Cloud-Consent default `false`) |
| `index_rebuild_semantic` | `require_trusted_workspace` bei Cloud/Netzwerk-Embedding; lokal erlaubt | Verboten | Baut Index + Chunks + Embeddings neu auf |
| `index_hybrid_search` | Read-only (`.dcaiignore`-gefiltert) | Verboten | Fuehrt Hybrid-`codebase_search` aus |
| `ai_chat_list_sessions` | App-Config (kein `config_dir`-Param) | Verboten | Listet persistente Chat-Sitzungen pro Projekt |
| `ai_chat_load_session` | App-Config (kein `config_dir`-Param) | Verboten | Laedt Chat-Sitzung inkl. Nachrichten |
| `ai_chat_save_session` | App-Config (kein `config_dir`-Param) | Verboten | Persistiert Chat-Sitzung (inkl. FTS5-Index) |
| `ai_chat_delete_session` | App-Config (kein `config_dir`-Param) | Verboten | Loescht Chat-Sitzung |
| `ai_chat_search_sessions` | App-Config (kein `config_dir`-Param) | Verboten | Volltextsuche ueber alle Chat-Sitzungen des Projekts |
| `ai_memory_list` | Read-only (confined `.dc/memory/`) | Verboten | Listet bestaetigte Projekt-Memory-Notizen |
| `ai_memory_save` | **DANGEROUS (`require_trusted_workspace`)** | Verboten | Speichert nutzerbestaetigte Notiz in `.dc/memory/<slug>.md` |
| `ai_memory_delete` | **DANGEROUS (`require_trusted_workspace`)** | Verboten | Loescht Notiz aus `.dc/memory/<slug>.md` |

---

## 4. UI-Architektur (Angular 22, zoneless, Signals, WCAG AA)

- **Wiederverwendbare `MentionPickerComponent` (`packages/ide-workbench/src/ai/mention-picker.component.ts`):**
  - Wird sowohl in `AiAssistantPanelComponent` (Chat) als auch in `AiAgentPanelComponent` (Agent) eingebunden.
  - Oeffnet sich beim Tippen von `@` im Eingabefeld, filtert fuzzy nach Typ (EN & DE Aliase) und anschließend nach Zielkandidaten (Dateien, Ordner, Symbole, Commits, MCP-Resources, Branches).
  - Vollstaendige Tastatursteuerung: `ArrowDown`, `ArrowUp`, `Enter`, `Tab`, `Escape`; `role="listbox"`, `role="option"`, `aria-selected`, `aria-activedescendant`.
  - Chips zeigen Label, Token-Groesse (`~420 tok`), optionales Kuerzungs-Badge (`Truncated`), Vorschau-Toggle (mit echtem Inhalt / Bild-Thumbnail / Kuerzungshinweis) und Entfernen-Button.
- **Drag-and-drop & Image Paste (`packages/ide-workbench/src/ai/context-drag.models.ts`):**
  - MIME-Typ `application/x-dc-context` in Project Explorer, Editor-Tabs, Problems Panel und Git-Log.
  - Drop-Zone direkt auf dem Chat- und Agent-Eingabebereich + Clipboard-`paste` fuer Bilder (`image/png`, `image/jpeg`, `image/webp`, `image/gif`).
- **UI "Aktive Regeln" & "Projekt-Memory" (`packages/ide-workbench/src/ai/context-rules-memory-drawer.component.ts`):**
  - Zeigt im Chat- und Agent-Panel alle aktuell aktiven Regeln (Quelle, Match-Grund/Glob, Token-Anteil, Inhalt) + Link/Editor fuer globale Nutzer-Regeln.
  - Zeigt Projekt-Memory-Notizen (`.dc/memory/`): Ansehen, neu anlegen, bearbeiten, loeschen sowie offene Agent-Vorschlaege mit expliziter **"Bestaetigen & Speichern"** / **"Ablehnen"**-Aktion.
- **Indexer-UI (`packages/ide-workbench/src/analysis/code-analysis-panel.component.ts`):**
  - Zeigt Modus (`Hybrid` vs `FTS5-only`), Chunks (`eingebettet / gesamt`), Embedding-Modell, Ollama-/Cloud-Konfiguration (mit expliziter Consent-Checkbox fuer Cloud) und **"Index neu aufbauen"**.
- **Persistenter Chat-Verlauf (`AiAssistantPanelComponent` + `AiAssistantService`):**
  - Suchfeld ueber gespeicherte Projekt-Chats, Auswahl/Wiederherstellung nach Neustart.

---

## 5. Benchmark- & Verifikationsplan

1. **Rust-Unit- & Integrationstests (`dc-index`, `dc-ai`, `dc-mcp`, `dev-commander-ide`):**
   - UTF-8-Regressionstest fuer `crates/dc-index/src/analysis.rs` (`—`, `ɵ`, Emoji).
   - Alle 13 Mention-Arten liefern echten Inhalt; `.dcaiignore` und Secrets erscheinen in keinem Anhang; Kuerzung setzt `truncated: true` + `truncation_notice`; `@url` blockt HTTP, Loopback, Private IPs & Redirect-SSRF; Restricted-Mode-Tests in `trust.rs` fuer `@url`, `@git-diff`, `@commit`, `@mcp`, `ai_memory_save`, `ai_memory_delete`.
   - Regel-Engine: verschachtelte `AGENTS.md`/`CLAUDE.md`/`GEMINI.md`, `.cursor/rules/*` (`globs`/`alwaysApply`), `.cursorrules`, `.github/copilot-instructions.md`, `.github/instructions/*` (`applyTo`), Nutzer-Regeln, Symlink-Confinement.
   - Semantischer Index: Tree-sitter-Chunking, inkrementelles Re-Embedding gegen lokalen Loopback-Mock-Ollama-Server, Content-Hash-Skip bei unveraenderten Chunks, Cloud-Consent-Gate (`false` -> `PermissionDenied`), ehrlicher `fts5Only`-Modus ohne Modell.
   - Retrieval-Qualitaetstest: Fixture-Korpus mit semantischer + FTS5 + Importgraph-Abfrage liefert erwartete Ziel-Chunks ganz oben; `codebase_search` in Agent-Loop, Chat-Tools und IDE-MCP-Server (inkl. `.dcaiignore`-Filter).
   - Persistenter Chat-Store (Speichern, Volltextsuche, Reload) und Projekt-Memory (`.dc/memory/`: Vorschlag -> Bestaetigung -> Lesen/Editieren/Loeschen, kein verstecktes Schreiben).
2. **Vitest:** `@`-Mention-Picker-Tastatursteuerung, Fuzzy-Filter, Token-Chips & Vorschau, ARIA (`listbox`/`option`/`aria-activedescendant`), Active-Rules-Inspektor, Memory-Bestaetigung & -Editierung, generierte IPC-Vertrags-Fixtures.
3. **Benchmark (10.000 Dateien):** Reproduzierbarer `#[ignore]`-Benchmark in `crates/dc-index/tests/perf_benchmarks.rs` fuer Indexaufbau (inkl. Tree-sitter-Chunks), FTS5- und Hybrid-Abfragezeit; einmal real ausgefuehrt und gemessene Zahlen hier & in `docs/architecture.md` dokumentiert.
4. **Desktop-E2E (`e2e/desktop/context-engine.spec.ts`):** Echte Tauri-App (ohne `SKIP_BUILD`) prueft `@`-Mention-Picker + Token-Chip + Vorschau (echter Datei-/Git-Inhalt & `.dcaiignore`-Schutz), Active-Rules-Inspektor (`.cursor/rules/*` + `AGENTS.md`), Projekt-Memory bestaetigen -> echte `.dc/memory/*.md`-Datei auf Platte, und Chat-Verlauf nach Reload!
5. **Abschluss-Gates:** `pnpm ipc:types:generate`, `pnpm ipc:types:check`, `pnpm ipc:check`, `pnpm check`, `cargo check -p dev-commander-ide --release`, `pnpm test:e2e:desktop`.

---

## 6. Gemessener 10.000-Dateien-Benchmark

Ausgefuehrt mit `cargo test --release -p dc-index --test perf_benchmarks -- --ignored --nocapture` (macOS arm64, Release-Build, generiertes 10.000-Dateien-TypeScript-Temp-Repo):

- **Kommando:** `cargo test --release -p dc-index --test perf_benchmarks -- --ignored --nocapture`
- **Rohausgabe:**
  ```text
  [bench] dc-index cold_10k_files=934ms reindex_1_file=5ms symbol_query=4ms fts_query=0ms hybrid_fts_graph_query=27ms chunks=19999 symbols=30000 imports=10000 db_bytes=28700672
  ```

| Kennzahl | Gemessener Wert | Details |
|---|---|---|
| Kalt-Indexierung (10.000 Dateien) | **934 ms** | Tree-sitter AST-Chunking + Symbole + Importgraph + FTS5 in SQLite WAL |
| Inkrementelles Re-Index (1 Datei) | **5 ms** | Einzeldatei-Update inkl. Chunk-/FTS5-Aktualisierung |
| Symbol-Abfrage (`search_symbols`) | **4 ms** | Ueber 30.000 indexierte Symbole |
| FTS5-Volltext-Abfrage (`search_fts`) | **< 1 ms** (`0 ms`) | SQLite FTS5 Index ueber 10.000 Dateien |
| Hybrid-Abfrage (`hybrid_search`, FTS5 + Importgraph) | **27 ms** | Ueber 19.999 Code-Chunks + 10.000 Import-Kanten (`fts5Only` ohne Embeddings) |
| Generierte Artefakte | **19.999 Chunks / 30.000 Symbole / 10.000 Imports** | SQLite-Datenbankgroesse: **28.7 MB** (`28,700,672` Bytes) |
| Exakter Vektor-Scan-Grenzwert | **`50.000` Chunks** | Ab `> 50.000` eingebetteten Chunks schaltet `dc-index` automatisch auf 2-stufiges FTS5-Prefilter + Vektor-Reranking um (`MAX_EXACT_VECTOR_SCAN_CHUNKS`). |
