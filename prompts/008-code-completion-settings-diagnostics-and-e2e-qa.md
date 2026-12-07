# Prompt 008: Code-Completion Settings, LSP-Status-Popover & E2E-/Latenz-QA-Gate

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P1 (Abschluss, Konfigurierbarkeit & Qualitaets-Gate)
> **Abhaengigkeiten:** `001`, `002`, `003`, `004`, `005`, `006`, `007`
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-core`, `packages/ide-workbench/src/settings/`, `packages/ide-workbench/src/lsp/`, `apps/ide`, `e2e/`.

---

## 1. Ziel

Alle in den Prompts `001` bis `007` eingefuehrten Code-Completion-Faehigkeiten vollstaendig, transparent und persistent in den **Settings** und im **Statusleisten-LSP-Popover** bedienbar machen sowie durch ein strenges **Unit-, Integrations-, Playwright-E2E-, A11y- und Performance-QA-Gate** ueber alle 5 Zielsprachen (**TypeScript, JavaScript, Rust, Python, Java**) absichern.

---

## 2. Funktionsumfang & Anforderungen

### A. Persistente Code-Completion-Settings (`crates/dc-core` + `packages/ide-workbench/src/settings/`)

1. **Neuer Settings-Bereich `Editor > General > Code Completion`** (sofort wirksam beim Startup via `SettingsStoreService`, 0 tote Optionen!):
   - `autoPopupEnabled: boolean` (Default: `true`)
   - `autoPopupDelayMs: number` (`0` - `500`, Default: `60`)
   - `caseSensitivity: 'firstLetter' | 'all' | 'none'` (Default: `'firstLetter'`)
   - `sortByFrecency: boolean` (Default: `true`) + Button `Reset Learned Frecency`
   - `showParameterInfoPopup: boolean` (Default: `true`)
   - `showDocumentationPopup: boolean` (Default: `true`)
   - `insertSelectedOnCommitChars: boolean` (Default: `false` - WebStorm-Default, optional aktivierbar)
   - `tabAcceptMode: 'replace' | 'insert'` (Default: `'replace'`, Enter bleibt `'insert'`)
   - `inlineCompletionMode: 'off' | 'localFullLine' | 'localMultiLine' | 'cloud'` (Default: `'localFullLine'`)
   - `inlineCompletionDelayMs: number` (`50` - `1000`, Default: `140`)
   - `localFimBaseUrl: string` (Default: `'http://127.0.0.1:11434'`) + `localFimModel: string` (mit Live-Erkennungs-Dropdown via `ai_detect_local_fim_models`)
2. **Neuer Settings-Bereich `Editor > General > Postfix Completion`:**
   - Durchsuchbare Tabelle (`<dc-data-grid>` / GuiExpert Table) aller Postfix-Templates gruppiert nach Sprache (TS/JS, Rust, Python, Java) mit Aktiv/Inaktiv-Toggle, Live-Vorher/Nachher-Vorschau und Expand-Key-Wahl (`Tab` / `Enter` / `Space`).
3. **Neuer Settings-Bereich `Editor > Live Templates`:**
   - Liste aller Builtin-, User- und importierten Templates (TS/JS, Rust, Python, Java, SQL) mit Neu/Bearbeiten/Loeschen/Duplizieren, Sprach-Scope-Auswahl und Vorschau der `$1`/`$0`-Tabstops.
4. **Sprach-Settings (`Languages & Frameworks > Python` & `Languages & Frameworks > Java`):**
   - Python: Erkannter / gewaehlter Interpreter (`.venv` / System / Custom), Server-Wahl (`auto` / `basedpyright` / `pyright` / `pylsp`), `ruff` Toggle, `typeCheckingMode`.
   - Java: Erkanntes / gewaehltes `JAVA_HOME`, `jdtls`-Pfad, Maven/Gradle-Import-Toggles, `Clean Java Workspace Cache`-Button (loescht sicher das isolierte `-data`-Verzeichnis des Workspaces).

### B. Ehrliches LSP-Status-Popover & Onboarding (`packages/ide-workbench/src/lsp/`, `apps/ide`)

- Klick auf das LSP-Pill in der Statusleiste oeffnet ein kompaktes Popover (statt nur das Problems-Panel aufzuklappen):
  - Listet alle fuer das aktuelle Projekt relevanten Language Server (TS/JS, Rust, Python, Java, HTML/CSS/JSON/SQL) mit Status-Badge (`Ready`, `Indexing XX%`, `Starting`, `Stopped`, `Not Found`, `Restricted Mode`), erkanntem Binary/Interpreter/JDK und direktem `Start` / `Restart` / `Show Logs` Button.
  - Fehlt ein Language Server (z. B. `basedpyright` oder `jdtls`), wird ein klarer kopierbarer `install_hint` angezeigt (kein stilles Scheitern, keine Fake-Daten auf Desktop!).
  - Im Restricted Mode zeigt das Popover transparent an, welche lokalen Workspace-Binaries/Build-Imports blockiert sind, mit `Trust Folder`-Aktion.

### C. Vollstaendiges QA-, Performance- & A11y-Gate

1. **Performance- & Latenz-Benchmarks:**
   - Lokales Filtern & Ranking von 2.000 `CompletionCandidate`s (inkl. Frecency + Match-Indizes): **< 10 ms** im Rust-Benchmark (`cargo test --release` / Unit-Timing).
   - Viewport-Frame-Rendering inkl. offenem Completion-Popup, Snippet-Tabstops & Ghost-Text bleibt im `< 5 ms` Rust-Frame-Budget und `>= 60 FPS` im Browser.
2. **Playwright E2E-Suite (`e2e/code-completion.spec.ts`):**
   - Auto-Popup beim Tippen, Live-Filtering, `Enter` (Insert) vs. `Tab` (Replace), Auto-Import an korrekter Position + einzelnes `Undo`.
   - Snippet-Tabstop-Sprung (`Tab` / `Shift+Tab`) & gespiegelte Platzhalter.
   - Smart Type-Matching (`Ctrl+Shift+Space`), Statement Completion (`Cmd/Ctrl+Shift+Enter`), Hippie Completion (`Alt+/`).
   - Sprachwechsel-Smoke fuer TS, JS, Rust, Python (`.py`) und Java (`.java`) inkl. Postfix-Expansion.
   - Settings-Aenderung (z. B. `autoPopupEnabled = false`, `caseSensitivity = 'all'`) wirkt sofort im Editor und ueberlebt Reload.
3. **Accessibility & Multi-Theme Check:**
   - WCAG-AA-Kontrastpruefung (AXE) fuer Completion-Popup, Match-Highlighting, Signature Help, Snippet-Tabstop-Rahmen, Ghost-Text und LSP-Status-Popover ueber helle, dunkle und High-Contrast-Themes.
   - Tastaturbedienbarkeit (`role="listbox"`, `aria-activedescendant`, `aria-selected`, Screenreader-Labeling) vollstaendig verifiziert.
4. **Abschluss-Gate:**
   - `pnpm check` (Format, ESLint, Vitest, Build, `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`), `pnpm icons:check`, `pnpm notices:check` und Playwright E2E gruen.
   - `docs/architecture.md` & `prompts/README.md` auf finalen Stand bringen.
