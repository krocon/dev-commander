# Prompt 007: Full-Line (Offline FIM) & AI Inline Ghost-Text Completion mit Wort-/Zeilen-Accept

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P1 (WebStorm Full-Line- & Inline-AI-Completion-Paritaet)
> **Abhaengigkeiten:** `002`, `003`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-ai`, `apps/ide/src-tauri/src/ai_commands.rs`, `packages/super-editor`, `packages/ide-workbench`, `apps/ide`.

---

## 1. Ist-Zustand & konkrete Befunde (Code-Audit)

1. **Ghost-Text ist aktuell ein 3-Zeilen-Dummy:**
   - `LspEditorIntelligenceProvider.provideGhostCompletion` (`apps/ide/src/app/core/backend/lsp-intelligence.provider.ts:347-349`) delegiert direkt an `DefaultEditorIntelligenceProvider.provideGhostCompletion` (`packages/super-editor/src/editor-intelligence.models.ts:783-801`), das ausschliesslich 3 hardcoded Strings kennt (`export function`, `if (`, `pub fn`).
2. **`crates/dc-ai` hat bereits Streaming-HTTP-Clients, aber noch kein FIM (Fill-in-the-Middle):**
   - `crates/dc-ai` unterstuetzt bereits Claude, OpenAI, Gemini und Local OpenAI / Ollama inkl. `.dcaiignore` und Secret-Redaction (`agent.rs:639`), jedoch ausschliesslich fuer Chat/Agent und `Cmd+#` Inline-Edit - nicht fuer niedrig-latente FIM-Code-Vervollstaendigung beim Tippen.
3. **Fehlende granulare Ghost-Text-Steuerung:**
   - `SuperEditorComponent` kennt aktuell nur `Tab` fuer den kompletten Ghost-Text - kein Wort-fuer-Wort-Accept (`Ctrl+Right` / `Alt+Right`), kein Zeile-fuer-Zeile-Accept (`End` / `Cmd+Shift+Right`), kein Alternativen-Blaettern (`Alt+]` / `Alt+[`), kein Multi-Line Ghost-Text-Rendering.

---

## 2. Ziel & Anforderungen

### A. Rust FIM / Inline-Completion-Engine (`crates/dc-ai/src/inline_completion.rs`)

1. **Zwei Betriebsmodi (sprachunabhaengig fuer TS, JS, Rust, Python, Java, SQL, HTML, CSS, ...):**
   - **Modus 1 - Local Offline Full-Line / FIM (Default bei lokalem Ollama / LM Studio / `llama.cpp`, entspricht WebStorm Full Line Completion ohne Cloud-Upload):**
     - Nutzt den lokalen `/api/generate` (Ollama mit nativem `prompt` + `suffix` Feld fuer FIM-Modelle wie `qwen2.5-coder:1.5b`, `qwen2.5-coder:3b`, `starcoder2:3b`, `deepseek-coder:1.3b`) oder OpenAI-kompatiblen `/v1/completions`-Endpunkt.
     - Strikte niedrige Token-Limits (`max_tokens: 64` im Full-Line-Modus, `160` im Multi-Line-Modus), Stop-Sequenzen (`\n\n` im Full-Line-Modus, schliessende Markdown-Fences), Temperatur `0.0` - `0.1` fuer deterministische, praezise Vorschlaege.
   - **Modus 2 - Cloud LLM Inline Completion (opt-in ueber Settings):**
     - Nutzt den konfigurierten schnellen Cloud-Provider aus `dc-ai` (z. B. Claude Haiku, Gemini Flash, OpenAI mini) mit FIM-Systemprompt und striktem Token-Budget.
2. **Kontext-Zusammenbau & Datenschutz:**
   - Prueft **zwingend** `.dcaiignore` und fuehrt die bestehende Secret-Redaction aus `dc-ai` auf `prefix`, `suffix` und Nachbar-Kontexten aus, bevor ein einziger Byte an einen Cloud-Provider gesendet wird (fuer lokale Modelle `.dcaiignore` ebenfalls respektieren!).
   - Begrenztes Kontextfenster (z. B. bis zu 80 Zeilen vor dem Caret + 30 Zeilen nach dem Caret + Dateipfad + Sprache + optional bis zu 3 relevante Typ-/Signatur-Snippets aus `dc-index` / offenen Tabs).
3. **Performance, Caching & Cancellation:**
   - In-Memory LRU-Prefix-Cache (z. B. 128 Eintraege) mit Prefix-Continuation-Optimierung: Tippt der Nutzer genau die ersten Zeichen des bereits berechneten Ghost-Texts weiter, wird der verbleibende Rest **in 0 ms ohne neuen Request** ausgeliefert!
   - Strikte Request-Cancellation (`tokio_util::sync::CancellationToken` / `AbortHandle` pro Buffer): Jeder neue Keystroke bricht laufende FIM-HTTP-Requests sofort ab (kein Stale-Flackern, keine verschwendeten lokalen GPU/CPU-Zyklen).
   - Post-Processing: entfernt doppelte Praefixe/Suffixe (Overlap-Deduplizierung mit dem Text rechts vom Caret), verwirft leere oder nur aus Whitespace bestehende Vorschlaege und sanitiert Markdown-Code-Fences falls ein Modell diese halluziniert.

### B. Tauri IPC (`apps/ide/src-tauri/src/ai_commands.rs`)

- `ai_inline_completion(request: InlineCompletionRequest) -> DcResult<InlineCompletionResponse>` (mit `request_id`, `file_path`, `language`, `prefix`, `suffix`, `mode: FullLine | MultiLine`, `max_candidates: u8`).
- `ai_cancel_inline_completion(request_id: String) -> DcResult<()>`.
- `ai_detect_local_fim_models(base_url?: String) -> DcResult<Vec<LocalFimModelInfo>>` (fragt lokal laufendes Ollama `/api/tags` ab und erkennt installierte Coder-/FIM-Modelle; schlaegt offline sauber ohne Fehler fehl).

### C. Frontend Multi-Line Ghost-Text & Granulares Akzeptieren (`packages/super-editor`, `apps/ide`)

1. **Asynchroner Inline-Completion-Provider:**
   - `EditorIntelligenceProvider` um optionales `provideInlineCompletionsAsync(req, abortSignal): Promise<readonly EditorInlineCompletion[]>` erweitern (die 3 hardcoded Fake-Strings im Desktop-Live-Betrieb entfernen; im Browser-Fake nur explizit gekennzeichnete Demo-Vorschlaege).
   - Debounce (`140 ms` konfigurierbar), Pausierung bei grossen Dateien (`largeFileMode`) und sauberes Zusammenspiel mit offenem Completion-Popup (Popup hat Fokus-Vorrang; nach Schliessen darf Ghost-Text erscheinen).
2. **Multi-Line Ghost-Text Rendering:**
   - Erste Zeile erscheint gedimmt (`--ed-ghost-fg`, kursiv/subtil) direkt hinter dem Caret; weitere Zeilen erscheinen als virtuelle Ghost-Zeilen unterhalb der aktuellen Zeile, ohne Zeilennummern oder Scroll-Layout zu verschieben.
   - Dezenter Hint-Chip (`Tab` Accept | `Ctrl+Right` Word | `Esc` Dismiss) bei Hover/aktivem Ghost-Text.
3. **WebStorm-kompatible Tastatur-Uebernahme:**
   - `Tab`: akzeptiert gesamten Ghost-Text (sofern kein Completion-Popup offen und keine Snippet-Tabstop-Session aktiv).
   - `Ctrl+Right` (Win/Linux) / `Cmd+Right` oder `Alt+Right` (konfigurierbar via Keymap `code.acceptInlineWord`): akzeptiert exakt das naechste Wort / Token.
   - `End` / `code.acceptInlineLine`: akzeptiert exakt bis zum Ende der ersten Ghost-Zeile.
   - `Alt+]` / `Alt+[` (`code.nextInlineCompletion` / `code.prevInlineCompletion`): blaettert durch gecachte Alternativen.
   - `Escape`: verwirft Ghost-Text sofort.

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Unit-Tests (`crates/dc-ai`):**
  - FIM-Prompt-Builder (Prefix/Suffix-Kuerzung, Overlap-Deduplizierung, Markdown-Fence-Stripping).
  - `.dcaiignore`-Ausschluss & Secret-Redaction (API-Keys/PEM-Bloecke verlassen den Prozess nicht).
  - LRU-Prefix-Cache-Hit & Continuation-Slicing (0 ms beim Weitertippen des Vorschlags).
  - Lokaler Mock-HTTP-Test gegen Ollama `/api/generate` (`suffix`-Parameter) und OpenAI `/v1/completions` inkl. Request-Cancellation.
- **Frontend Unit-Tests (Vitest):**
  - Debounced Ausloesung, sofortiger Abbruch (`AbortSignal`) bei neuem Keystroke, kein Stale-Ghost-Text.
  - Multi-Line Ghost-Text Rendering + `Tab` (Full), `acceptInlineWord` (Wort), `acceptInlineLine` (Zeile), `Escape` (Dismiss).
  - Keine 3 hardcoded Fake-Strings mehr im Desktop-Live-Betrieb, wenn kein Modell/Provider konfiguriert ist (ehrliche Deaktivierung statt Fake-Code!).
- **Gesamt-Gate:** `pnpm check` gruen.
- **Doku:** `docs/architecture.md` und `prompts/README.md` aktualisieren.
