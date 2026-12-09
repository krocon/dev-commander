# Design: Prompt 017 - Next-Edit-Vorhersage, gestreamtes Inline-Edit und echte KI-Git-Workflows

> **Bezug:** `prompts/017-next-edit-inline-edit-und-ki-git-workflows.md`, `prompts/ANALYSE-2026-12.md` (Befund B8, Abschnitt 3.1), `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Abhaengigkeiten (alle in `prompts/done/`):** `009`, `010`, `011`, `012`, `013`, `014`, `015`, `016`, `018`, `020`.

---

## 1. Ist-Abgleich im Code (verifiziert)

| Bereich | Verifizierter Ist-Zustand im Code | Luecke fuer Prompt 017 |
|---|---|---|
| **A. Inline-Completion** | `crates/dc-ai/src/inline_completion.rs` implementiert echtes lokales FIM (Ollama `/api/generate`, OpenAI-kompatibel `/v1/completions`), opt-in Cloud-FIM, 128-Entry-LRU-Cache, Cancellation, `.dcaiignore` + `redact_agent_secrets`. Default ist `LocalFim` (`inline_completion.rs:77`, `settings.models.ts:1405` `localFullLine`). `SuperEditorComponent:5234` sendet in `openTabs` nur `other.title` als `header`. | Kein Onboarding-Angebot fuer Cloud-Completion (Opt-in + Datenschutzhinweis) wenn Ollama fehlt aber Cloud-Provider konfiguriert ist. Kein Statusleisten-Schalter mit 4 ehrlichen Zustaenden (`local`, `cloud`, `off`, `no-model`). Kein erweiterter Kontext (zuletzt bearbeitete Stellen, echte Open-Tab-Header, `dc-index`-Symbol-Signaturen, Datei-Imports). Kein dokumentiertes & gemessenes Latenzziel / Telemetrie-Snapshot. |
| **B. Next-Edit-Vorhersage** | Nicht vorhanden. `crates/dc-editor-core/src/document.rs` fuehrt aber bereits `version` und `DocumentChangeRecord`s; `SuperEditorComponent` fuehrt `isComposing()`, `activeSnippetSession()` und `completionOpen()`. | Edit-Historie pro Buffer (letzte Diffs mit Dokumentversion), Next-Edit-Prediction-Engine in `dc-ai` mit abstrakter Modell-Schnittstelle (lokales Edit-Modell oder schnelles Cloud-Modell), Settings-Auswahl, Diff-Vorschau am Zielort + Gutter-Marker + `Tab` (Jump) -> `Tab` (Apply) / `Esc` (Dismiss) im `<dc-super-editor>`, strikte Verwerfung veralteter Vorschlaege bei Version-Mismatch und strikte Unterdrueckung bei IME/Snippet/Completion-Popup. |
| **C. Gestreamtes Inline-Edit** | `crates/dc-ai/src/live_workflows.rs:716` (`generate_inline_code_live_with_rules`) ist Einzelschuss (`stream: false`). `packages/ide-workbench/src/ai/inline-ai-prompt.component.ts` rendert ein zentriertes Modal mit `<dc-file-compare>`. `packages/super-editor/src/super-editor.component.ts:4718` sucht per `fullText.indexOf(originalCode)` die erste Fundstelle! Ohne Selektion nutzt `ide-workbench.controller.ts:4890` nur die aktuelle Zeile. | Echtes Streaming in eine Inline-Diff-Ansicht direkt im `<dc-super-editor>` (Hunks einzeln annehmen/verwerfen, Folge-Anweisung im selben Popup). Ohne Selektion: Einfuegen am Caret ODER umgebender AST-Block ueber Tree-sitter (`dc-editor-core`). Komplette Entfernung des `indexOf`-Pfads zugunsten von Rope-Ankern (`startLine`/`startColumn`..`endLine`/`endColumn` + `startByte`/`endByte` + `bufferVersion`). Regeln (`resolve_effective_rules`) + `@`-Mentions aus `016` direkt im Inline-Edit-Popup. |
| **D. KI-Git-Workflows** | `packages/tauri-adapters/src/git.ts:326-346` erzeugt `feat(scope): update N files` ohne LLM (B8). `git-browser.component.ts:1271` ist immer aktiv, auch ohne Provider. `crates/dc-git/src/repo.rs` bietet bereits gehaertetes `diff_file_unified`, `log_commits`, `create_patch`, `diff_binary_between_revs`, `status`, `commit_detail`. `packages/file-compare/src/file-compare.component.ts:1320` hat 3-Wege-Merge-Chunk-Aktionen ohne KI-Vorschlag. | Fake-Template in `packages/tauri-adapters/src/git.ts` komplett entfernen. Echte LLM-Commit-Message aus gestagtem Diff + automatische Stil-Ableitung aus den letzten Commits (Conventional Commits nur wenn Repo sie nutzt), Token-Budget + `.dcaiignore` + Secret-Redaction. PR-Titel & -Beschreibung aus Branch-Diff; "Explain Changes" fuer Commit/Commit-Range; 3-Wege-Merge-Konflikt-Vorschlag (nur Vorschlag, nie Auto-Apply); Branch-Diff Code-Review mit Inline-Kommentaren + "Fix with Agent" (-> Agent-Sessions-Zentrale `015`). Ohne Provider: alle KI-Git-Buttons ehrlich deaktiviert mit klarem Hinweis. |
| **E. Terminal** | `packages/shell-console/src/shell-ai-agent.ts:102` (`synthesizeTerminalCommand`) ist eine Stichwort-Heuristik. `TerminalPaneViewportComponent:396` liefert `getSelectionText()`. `ShellConsoleComponent` hat `explainErrorRequested` nur bei Exit-Code-Banner (oeffnet Agent-Panel). | "Explain / Fix Error" direkt auf markierter Terminal-Ausgabe in `<dc-shell-console>`, Kommando-Vorschlag per echtem LLM (im Desktop NIEMALS Stichwort-Heuristik als KI-Ersatz!) mit Risiko-Klassifizierung und expliziter Nutzer-Bestaetigung VOR Ausfuehrung im PTY; ohne Provider ehrlich deaktiviert. |

---

## 2. Architekturentscheidungen (E1 - E8)

### E1. Inline-Completion Onboarding, 4-Zustands-Statusbar & Erweiterter Kontext
- **4 ehrliche Statuszustaende (`InlineCompletionStatusKind`):**
  - `local`: Lokales FIM aktiv und mindestens ein erreichbares lokales Modell erkannt (oder konfiguriert + erreichbar).
  - `cloud`: Cloud-Completion aktiv (erst nach explizitem Opt-in `cloudCompletionConsent: true` + konfiguriertem HTTP-Cloud-Provider).
  - `off`: Nutzer hat Inline-Completion explizit deaktiviert (`inlineCompletionMode === 'off'`).
  - `no-model`: Lokaler Modus aktiv, aber kein lokales Modell erreichbar (oder Cloud-Modus aktiv, aber kein Cloud-Provider konfiguriert).
- **Onboarding (niemals stillschweigend!):**
  - Neuer Tauri-Command `ai_inline_completion_status` (und Rust-Helper `evaluate_inline_completion_status`) prueft lokal erreichbare FIM-Modelle (Ollama/Loopback) sowie ob mindestens ein HTTP-Cloud-Provider mit Key konfiguriert ist.
  - Wenn `status == NoModel` und `cloudProviderAvailable == true` und der Nutzer noch nicht zugestimmt/abgelehnt hat (`cloudCompletionConsent == false`, `onboardingDismissed == false`), zeigt die Statusleiste/Popover ein klares Opt-in-Angebot mit Datenschutzhinweis ("Code snippets around your cursor are sent to your configured cloud provider; .dcaiignore and secret redaction apply"). Erst nach explizitem Klick auf "Enable Cloud Completion" wird `inlineCompletionMode: 'cloud'` + `cloudCompletionConsent: true` gespeichert.
- **Erweiterter Kontext in `InlineCompletionRequest`:**
  - `recent_edits: Vec<InlineCompletionRecentEdit>` (letzte Bearbeitungsstellen mit Dateipfad, Zeile, kurzem Snippet).
  - `open_tabs: Vec<InlineCompletionOpenTabContext>` (echte erste Zeilen / Deklarationen der offenen Tabs, keine blossen Dateinamen!).
  - `imports: Vec<String>` (automatisch in Rust aus der aktuellen Datei extrahierte `import`/`use`/`from ... import` Zeilen, falls ausserhalb des Prefix-Fensters).
  - `workspace_root` -> Rust (`ai_inline_completion`) liest optional Symbol-Signaturen aus dem kanonischen `dc-index` (`WorkspaceIndexStore`) fuer importierte/referenzierte Symbole (strictly `.dcaiignore`-gefiltert und `redact_agent_secrets`-bereinigt, auf kompaktes Budget von <= 1.200 Zeichen begrenzt).
- **Latenzziel & Messung:**
  - **Dokumentiertes Ziel (Time-to-First-Ghost-Text):**
    - LRU-Cache-Continuation-Hit: `< 5 ms` (Ziel `< 1 ms` im Core).
    - Lokales Loopback-FIM (Core + Transport Overhead ohne Modell-Inferenz): `< 50 ms` p95; End-to-End mit kleinem lokalem 1.5B-Modell: `< 300 ms` Zielbudget.
    - Cloud-FIM ( schnelles Modell ): `< 600 ms` Zielbudget.
  - `InlineCompletionCoordinator` sammelt ein leichtgewichtiges Ringbuffer-Telemetrie-Fenster (`InlineCompletionTelemetry`: `sampleCount`, `cacheHits`, `lastLatencyMs`, `p50LatencyMs`, `p95LatencyMs`, `targetLocalMs: 300`, `targetCloudMs: 600`) und liefert `latencyMs` bei jeder Antwort sowie im Status-Snapshot.
  - **Reale Messung (`cargo test -p dc-ai --test prompt017_workflows -- --nocapture`, macOS arm64):** End-to-End Rust-Pipeline inkl. `dc-index`-Signaturanreicherung, `.dcaiignore`-Filterung, Secret-Redaction und Loopback-HTTP-Roundtrip bis zum ersten Ghost-Text: **1 ms** (Cold Loopback), **0 ms** bei Prefix-Continuation-Cache-Hit (bleiben > 295 ms Budget fuer lokale Ollama-Generierung innerhalb `< 300 ms` bzw. > 595 ms innerhalb `< 600 ms` Cloud-Ziel).

### E2. Next-Edit-Prediction (NEP) Engine & Buffer-Edit-Historie
- **Buffer-Edit-Historie (`crates/dc-editor-core/src/document.rs` + `session.rs`):**
  - `TextDocument` fuehrt neben dem Undo-Stack einen begrenzten Ringpuffer `RecentEditEntry` (max. 16 Eintraege, je max. 2 KiB) mit `version: u64`, `start_line`, `end_line`, `old_text`, `new_text`, `timestamp_ms`.
  - Jede Mutation (`apply_edit`, `apply_batch_edits`, `undo`, `redo`) zeichnet einen kompakten `RecentEditEntry` auf und inkrementiert `version`.
  - Neuer IPC-Helper `editor_get_recent_edits(buffer_id, limit)` (und interner Zugriff in Rust aus `state.editors`) liefert die echte Edit-Historie fuer Next-Edit und Inline-Completion-Kontext.
- **Abstrakte Modell-Schnittstelle (`crates/dc-ai/src/next_edit.rs`):**
  - `NextEditMode`: `Disabled`, `LocalEditModel` (spezialisiertes lokales Modell ueber Loopback Ollama/OpenAI-kompatibel), `CloudFastModel` (schnelles Cloud-Modell ueber `HttpProviderConfig` mit Edit-Prompt).
  - `NextEditRequest`: `request_id`, `buffer_id`, `file_path`, `language`, `document_version: u64`, `caret_line`, `caret_column`, `document_window` (Zeilennummeriert um den Caret, z. B. +/- 80 Zeilen), `recent_edits: Vec<NextEditHistoryEntry>`, `open_files: Vec<NextEditOpenFileWindow>` (fuer Vorhersagen in einer anderen offenen Datei!), `workspace_root`, `mode`, `provider_id`, `model`, `base_url`.
  - `NextEditProposal`: `proposal_id`, `target_buffer_id`, `target_file_path`, `expected_version: u64`, `start_line`, `start_column`, `end_line`, `end_column`, `original_text`, `replacement_text`, `rationale`, `provider_label`, `model`, `latency_ms`.
  - **Strikte Verwerfung veralteter Vorschlaege (`validate_next_edit_proposal`):**
    - Vor Auslieferung und vor Apply prueft Rust UND Frontend:
      1. `proposal.expected_version == current_document_version` (Mismatch -> strikt verworfen, `stale: true`!).
      2. Zeilen-/Spaltenbereich liegt innerhalb des Buffers und `original_text` stimmt exakt mit dem aktuellen Buffer-Ausschnitt am Anker ueberein.
      3. `.dcaiignore` / sensitive Dateien (`is_inline_path_excluded`) werden strikt geblockt; alle Inputs durchlaufen `redact_agent_secrets`.
  - **Darstellung & Tastenfolge im `<dc-super-editor>`:**
    - Diff-Vorschau direkt am Zielort (geloeschter Originaltext durchgestrichen `.se-ne-del`, neuer Text inline `.se-ne-add`), plus Gutter-Marker `.se-gutter-next-edit` an `target.startLine` (mit Pfeil/Sparkle-Indikator und Hinweis-Badge `Tab: Jump` bzw. `Tab: Apply`, wenn der Caret bereits am Zielort steht, oder Cross-File-Banner wenn `targetFilePath !== activeFilePath`).
    - Tastatur-Zustandsautomat:
      - Wenn Caret NICHT am Zielort (oder andere Datei): `Tab` springt zum Zielort (scrollt/wechselt Buffer & setzt Caret auf `startLine:startColumn`, markiert `jumped = true`).
      - Wenn Caret am Zielort (`jumped` oder Caret bereits innerhalb `[startLine..endLine]`): `Tab` wendet die Ersetzung atomar ueber `backend.replaceRange(bufferId, start, end, replacementText)` an (ein einzelner Undo-Schritt!).
      - `Esc` verwirft den Vorschlag sofort und bricht laufende Requests ab.
    - **Strikte Unterdrueckung:** Keine Next-Edit-Ausloesung und sofortige Unterdrueckung/Verwerfung waehrend `isComposing()`, `activeSnippetSession() !== null`, oder `completionOpen()`.
  - **Settings-Auswahl:** Neuer Bereich "Next-Edit Prediction" in `SettingsCodeCompletionPageComponent` & `CodeCompletionSettings` (`nextEditMode: 'off' | 'local' | 'cloud'`, `nextEditModel`, `nextEditProviderId`, `nextEditBaseUrl`).

### E3. Gestreamtes Inline-Edit mit Rope-Ankern & Tree-sitter-Enclosing-Block
- **Tree-sitter-Enclosing-Block (`crates/dc-editor-core/src/treesitter.rs` + `session.rs` + `editor_commands.rs`):**
  - Neue Funktion `ts_enclosing_block(ts_tree, doc, caret: EditorPosition) -> Option<EnclosingBlockRange>`:
    - Sucht ausgehend von `descendant_for_point_range` den kleinsten sinnvollen semantischen Block-Knoten (z. B. `function_declaration`, `method_definition`, `arrow_function`, `function_item`, `impl_item`, `struct_item`, `class_declaration`, `if_statement`, `for_statement`, `while_statement`, `match_expression`, `block`, `statement_block`, `jsx_element`, `rule_set`, `element`).
    - Liefert `EnclosingBlockRange { node_kind, start_line, start_column, end_line, end_column, start_byte, end_byte, text, buffer_version }`.
    - Fallback fuer Sprachen ohne Tree-sitter-Grammatik oder ohne umschliessenden Block: gibt `None` zurueck, sodass die UI sauber "Insert at caret" anbietet (mit exakter Caret-Anchor-Range `start == end`).
  - Neuer IPC-Command `editor_get_enclosing_block(buffer_id, position)` + `EditorBackendApi.getEnclosingBlock(...)`.
- **Entfernung von `indexOf` in `SuperEditorComponent`:**
  - `applyInlineReplacement` in `packages/super-editor/src/super-editor.component.ts` wird komplett auf Rope-Anker umgestellt:
    ```ts
    export interface InlineEditAnchor {
      readonly bufferId: string;
      readonly bufferVersion: number;
      readonly startLine: number;
      readonly startColumn: number;
      readonly endLine: number;
      readonly endColumn: number;
      readonly startByte?: number;
      readonly endByte?: number;
      readonly mode: 'selection' | 'enclosingBlock' | 'insertAtCaret';
      readonly nodeKind?: string | null;
    }
    ```
  - Es findet **kein** `fullText.indexOf(...)` mehr statt! Die Ersetzung adressiert exakt `(anchor.startLine, anchor.startColumn)..(anchor.endLine, anchor.endColumn)` (und verifiziert optional `bufferVersion`), sodass doppelt oder zehnfach vorkommender Text im selben Dokument garantiert ausschliesslich an der verankerten Stelle ersetzt wird.
- **Gestreamtes Inline-Edit (`crates/dc-ai/src/live_workflows.rs` + `ai_stream_inline_edit`):**
  - Neuer Streaming-Command `ai_stream_inline_edit` mit `Channel<InlineEditStreamEvent>` (`delta`, `done`, `error`), `stream_id` (abbrechbar ueber `ai_cancel_stream`), `extra_context: Option<ContextBundle>` (fuer `@`-Mentions aus `016`), `conversation_history: Vec<InlineEditTurn>` (fuer Folge-Anweisungen im selben Popup!), `workspace_root` (fuer `resolve_effective_rules` + `.dcaiignore` + Project Memory).
  - Berechnet serverseitig/clientseitig zeilenbasierte Hunks (`InlineEditHunk`: `id`, `oldStartLine`, `oldLines`, `newLines`, `status: 'pending' | 'accepted' | 'rejected'`).
- **Inline-Diff-Ansicht direkt im `<dc-super-editor>` (`packages/super-editor`):**
  - Wenn ein Inline-Edit aktiv ist, rendert `<dc-super-editor>` eine verankerte Inline-Diff-Zone direkt unterhalb der Zielzeile (im Editor-Fluss, nicht als deckendes Modal!), inkl.:
    - Prompt-Leiste mit `@`-Mention-Picker-Integration (ueber injizierte/gebundene Mention-Callbacks aus `016`), Anzeige aktiver Regel-Anzahl (`Active Rules`), Scope-Umschalter ohne Selektion (`Insert at Caret` vs. `Edit Enclosing <nodeKind>`), Streaming-Indikator & Stop-Button.
    - Live gestreamte Inline-Diff-Hunks mit Einzel-Buttons (`Accept Hunk` / `Reject Hunk`) pro Hunk sowie `Accept All` / `Reject All` und Folge-Anweisung ("Follow-up instruction...") im selben Popup!
    - Teilweise angenommene Hunks erzeugen deterministisch den kombinierten Zieltext (`composeInlineEditResult(originalLines, hunks)`) und wenden ihn ueber den exakten Rope-Anker in einem atomaren Undo-Schritt an.

### E4. Echte KI-Git-Workflows (0 Fake-Templates!)
Alle KI-Git-Operationen laufen ueber ein eigenes, sauber gekapseltes Modul `crates/dc-ai/src/git_workflows.rs` + Tauri-Commands in `apps/ide/src-tauri/src/ai_commands.rs`:

1. **Diff-Aufbereitung & Sicherheit (`prepare_sanitized_git_diff`):**
   - Parst Unified-Diff nach `diff --git a/... b/...`-Dateisektionen.
   - Filtert Dateien, die durch `.dcaiignore` / `.aiignore` oder `is_sensitive_inline_path` ausgeschlossen sind (zaehlt `excluded_files`).
   - Redaktiert Secrets mit `redact_agent_secrets` (zaehlt `redacted_secrets`).
   - Begrenzt die Diff-Laenge strikt auf das konfigurierte Token-Budget (Default `6_000` Tokens ~ `24_000` Zeichen, mit klarer `[diff truncated: ...]`-Markierung).
2. **Automatische Commit-Stil-Erkennung (`infer_commit_style`):**
   - Liest die letzten 20 Commit-Subjects aus `dc_git::GitRepo::log_commits`.
   - Zaehlt, welcher Anteil dem Conventional-Commits-Schema `^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([^)]+\))?!?: ` folgt.
   - Nur wenn >= 50% (und mindestens 2 Commits) Conventional Commits nutzen, wird Conventional-Commits-Stil (inkl. erkannter Scopes) im Prompt verlangt; ansonsten wird der tatsaechliche Repo-Stil (imperativ/frei + konkrete Beispiel-Subjects aus dem Repo) verwendet!
3. **5 dedizierte LLM-Workflows & Commands:**
   - `ai_git_generate_commit_message(repo_path, provider_id?, model?) -> GitCommitMessageResult`: liest echten gestagten Diff (`git diff --cached`), analysiert Stil aus den letzten Commits, ruft echten LLM auf.
   - `ai_git_generate_pr_description(repo_path, base_branch, head_branch?, provider_id?, model?) -> GitPrDescriptionResult`: liest echten Branch-Diff (`base..head`) + Commit-Liste, erzeugt `{ title, description, ... }`.
   - `ai_git_explain_changes(repo_path, commit_or_range, provider_id?, model?) -> GitExplainChangesResult`: liest echten Commit- oder Commit-Range-Diff (`git show` / `git diff a..b`), erzeugt strukturierte Erklaerung (`summary`, `keyChanges`, `risks`).
   - `ai_git_suggest_merge_resolution(repo_path, file_path, base_content, left_content, right_content, provider_id?, model?) -> GitMergeSuggestionResult`: erzeugt pruefbaren Aufloesungsvorschlag (`resolvedContent`, `explanation`) fuer einen Konflikt-Chunk im 3-Wege-Merge-Editor; schreibt **NIEMALS** automatisch in den Merge-Output oder auf Disk — Nutzer muss den Vorschlag im UI pruefen und explizit "Apply Suggestion" klicken!
   - `ai_git_review_branch_diff(repo_path, base_branch, head_branch?, provider_id?, model?) -> GitBranchReviewResult`: liest echten Branch-Diff + `resolve_effective_rules`, ruft `run_ai_code_review_live_with_rules` auf und liefert Befunde (`AiCodeReviewFinding[]`) als Inline-Kommentare pro Datei/Zeile.
   - **Entfernung von Fake-Templates:** In `packages/tauri-adapters/src/git.ts` wird `suggestCommitMessage` komplett umgestellt auf `invokeCommand('ai_git_generate_commit_message', { repoPath })` — der alte Template-Code (`feat(scope): update N files`) wird ersatzlos geloescht!
   - **Ohne Provider (`ai_provider_availability`):** Wenn im Desktop kein konfigurierter KI-Provider verfuegbar ist (weder Cloud-Key noch erreichbares lokales Modell noch angemeldete Claude-CLI), meldet `AiAssistantService.hasConfiguredProvider()` ehrlich `false`. Alle KI-Git-Buttons (`AI Commit Message`, `AI PR Title & Description`, `Explain Changes`, `AI Branch Review`, `Suggest Resolution (AI)`) sind `disabled` mit klarem Tooltip/Hinweis `"Configure an AI provider in Settings"`.
   - **"Fix with Agent":** Jeder Code-Review-Befund im `<dc-git-browser>` hat einen Button `Fix with Agent`, der `fixReviewFindingWithAgentRequested` emittiert und in `IdeWorkbenchController` die Agent-Sessions-Zentrale (`015`) mit Datei, Zeile und Befund-Prompt oeffnet/startet.

### E5. Terminal "Fehler erklaeren / beheben" auf markierter Ausgabe
- **Neuer Rust-Workflow `explain_and_fix_terminal_output_live` (`crates/dc-ai/src/live_workflows.rs`) + Command `ai_terminal_explain_and_fix`:**
  - Eingabe: `selected_output` (markierte Terminal-Ausgabe oder Fehler-Kontext), `last_command?`, `exit_code?`, `shell`, `os`, `cwd?`, `provider_id?`, `model?`.
  - Redaktiert Secrets (`redact_agent_secrets`) VOR dem Versand an das LLM.
  - Antwort: `TerminalErrorFixResult { explanation, root_cause, suggested_command: Option<String>, risk: TerminalCommandRisk, requires_confirmation: true, shell, provider_label, model }`.
  - `requires_confirmation` ist IMMER `true`; `risk` wird deterministisch lokal ueber `classify_terminal_command_risk` klassifiziert.
- **UI in `<dc-shell-console>` & `<dc-shell-ai-prompt-bar>`:**
  - Neuer Button/Kontextmenue-Eintrag `"Explain / Fix Selection"` (aktiv, wenn Text im xterm-Pane markiert ist ODER letzter Fehler-Output vorliegt; ehrlich `disabled` wenn `aiAvailable() === false` mit Tooltip `"Configure an AI provider in Settings"`).
  - Zeigt Erklaerung, Ursache und den editierbaren Kommando-Vorschlag mit Risiko-Badge (`Read-Only` / `Modifies Files` / `Destructive`) und expliziter Bestaetigung (`Run Command` / Checkbox bei destruktiven Kommandos / `Insert Only` / `Dismiss`) — fuehrt **NIEMALS** ohne Klick aus!
  - Im Desktop-Pfad (`isDesktop === true`) wird `synthesizeTerminalCommand` **NIEMALS** als Ersatz aufgerufen (`ShellAiPromptBarComponent` prueft `aiAvailable` / `generator` und wirft bei fehlendem Generator im Desktop eine ehrliche Fehlermeldung statt der Stichwort-Heuristik).

### E6. Sicherheit, Trust & IPC-Vertraege (Prompt 009 & 010)
- **Alle neuen Tauri-Commands (9 Commands):**
  1. `editor_get_enclosing_block` (lesend auf geoeffnetem Buffer)
  2. `editor_get_recent_edits` (lesend auf geoeffnetem Buffer)
  3. `ai_inline_completion_status` (Trust-gesichert)
  4. `ai_next_edit_predict` (Trust-gesichert, `.dcaiignore` + Secret-Redaction)
  5. `ai_stream_inline_edit` (Trust-gesichert, `.dcaiignore` + Secret-Redaction, Streaming via `Channel<InlineEditStreamEvent>`)
  6. `ai_git_generate_commit_message` (Trust-gesichert, `.dcaiignore` + Secret-Redaction)
  7. `ai_git_generate_pr_description` (Trust-gesichert, `.dcaiignore` + Secret-Redaction)
  8. `ai_git_explain_changes` (Trust-gesichert, `.dcaiignore` + Secret-Redaction)
  9. `ai_git_suggest_merge_resolution` (Trust-gesichert, `.dcaiignore` + Secret-Redaction)
  10. `ai_git_review_branch_diff` (Trust-gesichert, `.dcaiignore` + Secret-Redaction)
  11. `ai_terminal_explain_and_fix` (Trust-gesichert, Secret-Redaction)
- **Strikte Einhaltung aller Sicherheitsregeln:**
  - Kein einziger Command akzeptiert `config_dir` vom Aufrufer; alle nutzen `app_config_dir()`.
  - Alle neuen AI-/Git-/Terminal-Commands rufen `require_trusted_workspace` oder `require_trusted_workspace_or_active` auf.
  - Registrierung in:
    - `apps/ide/src-tauri/src/lib.rs` (`tauri::generate_handler!`)
    - `apps/ide/src-tauri/src/command_manifest.rs`
    - `apps/ide/src-tauri/permissions/main-ide.toml` (NICHT in `detached-editor.toml`!)
    - `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` + `forbiddenInDetached`)
    - `apps/ide/src-tauri/src/trust.rs` (Restricted-Mode-Unit-Tests fuer alle neuen AI-/Git-/Terminal-Commands!)
    - `apps/ide/src-tauri/src/bin/export_ipc_types.rs` (`ts-rs` + echte `serde_json`-Fixtures -> `pnpm ipc:types:generate` + `pnpm ipc:types:check` + Contract-Test in `apps/ide/src/app/ipc-contract-generated.spec.ts`).
  - Synchrones Disk-/Git-/Index-I/O laeuft immer in `tokio::task::spawn_blocking`.

---

## 3. Daten- und IPC-Vertraege (Kern-DTOs)

```text
InlineCompletionStatusDto {
  state: 'local' | 'cloud' | 'off' | 'noModel',
  configuredMode: 'disabled' | 'localFim' | 'cloudFim',
  activeModel: string | null,
  activeProviderLabel: string | null,
  localModelsCount: number,
  cloudProviderAvailable: boolean,
  cloudProviderLabel: string | null,
  cloudOptInRecommended: boolean,
  telemetry: {
    sampleCount: number,
    cacheHits: number,
    lastLatencyMs: number | null,
    p50LatencyMs: number | null,
    p95LatencyMs: number | null,
    targetLocalMs: number,
    targetCloudMs: number,
  }
}

NextEditRequest {
  requestId, bufferId, filePath, language, documentVersion,
  caretLine, caretColumn, documentWindow,
  recentEdits: NextEditHistoryEntry[],
  openFiles: NextEditOpenFileWindow[],
  mode: 'disabled' | 'localEditModel' | 'cloudFastModel',
  model?, providerId?, baseUrl?, workspaceRoot?
}

NextEditResponse {
  requestId, proposal: NextEditProposal | null,
  cancelled, stale, excludedByIgnore, redactedSecrets, latencyMs
}

InlineEditStreamEvent {
  streamId, deltaText, fullText, done,
  error?, providerLabel?, model?, activeRulesCount, usage?
}

GitCommitMessageResult { message, styleDetected: 'conventional' | 'freeform', excludedFiles, redactedSecrets, truncated, providerLabel, model }
GitPrDescriptionResult { title, description, baseBranch, headBranch, commitCount, excludedFiles, redactedSecrets, truncated, providerLabel, model }
GitExplainChangesResult { target, summary, keyChanges: string[], risks: string[], excludedFiles, redactedSecrets, truncated, providerLabel, model }
GitMergeSuggestionResult { filePath, resolvedContent, explanation, redactedSecrets, providerLabel, model }
GitBranchReviewResult { baseBranch, headBranch, findings: AiCodeReviewFinding[], excludedFiles, redactedSecrets, truncated, providerLabel, model }
TerminalErrorFixResult { explanation, rootCause, suggestedCommand: string | null, risk, requiresConfirmation: true, shell, redactedSecrets, providerLabel, model }
```

---

## 4. Test- und Verifikationsplan

1. **Rust-Unit- & Loopback-Fake-LLM-Tests:**
   - `crates/dc-editor-core`: `ts_enclosing_block` (TS/JS/Rust-Funktion/Methode/If-Block/Fallback), Buffer-Edit-Historie (`recent_edits` + `version`).
   - `crates/dc-git`: `diff_staged_unified`, `diff_between_revs_unified`, `diff_commit_or_range_unified`, `recent_commit_subjects`.
   - `crates/dc-ai`:
     - Inline-Completion mit erweitertem Kontext (Recent Edits, Open Tabs, Imports, `dc-index`-Signaturen, `.dcaiignore` + Secret-Redaction) + gemessene Latenz (Cache-Hit < 5 ms, Loopback < 50 ms) + 4-Zustands-Auswertung + Opt-in-Onboarding.
     - Next-Edit: Prompt-Aufbau aus Edit-Historie, JSON-/Edit-Parsing & Validierung, Verwerfen veralteter Vorschlaege bei `document_version`-Mismatch, Cross-File-Vorschlag, lokales & Cloud-Modell.
     - Gestreamtes Inline-Edit: Chunk-Streaming, Folge-Anweisung, Regeln & `@`-Mention-Kontext, `.dcaiignore`.
     - KI-Git-Workflows gegen lokalen Loopback-Fake-LLM: Commit-Message (echter gestagter Diff, Conventional- vs. Non-Conventional-Stil-Erkennung, `.dcaiignore`-Filterung, Secret-Redaction, Token-Budget), PR-Titel/Beschreibung, Commit-/Range-Erklaerung, Merge-Konflikt-Vorschlag, Branch-Diff-Review.
     - Terminal Explain/Fix gegen lokalen Loopback-Fake-LLM (Secret-Redaction, `requires_confirmation == true`, Risikoklassifizierung).
   - `apps/ide/src-tauri`: Restricted-Mode-Trust-Tests fuer alle neuen AI-/Git-/Terminal-Commands (`trust.rs`).
2. **Vitest (`apps/ide/src/app/next-edit-inline-edit-git-ai.spec.ts` + `ipc-contract-generated.spec.ts`):**
   - Next-Edit-Darstellung (Diff-Preview + Gutter-Marker), Tastenfolge (`Tab` Jump -> `Tab` Apply, `Esc` Dismiss), Unterdrueckung bei IME (`isComposing`), Snippet-Session und offenem Completion-Popup, Verwerfen veralteter Vorschlaege.
   - Gestreamtes Inline-Edit-Diff im `<dc-super-editor>` mit Hunk-Accept/Reject, Folge-Anweisung, Enclosing-Block ohne Selektion und **Positionsstabilitaet bei mehrfach doppelt vorkommendem Text (beweist Entfernung von `indexOf`)**.
   - Ehrliche Deaktivierung der Git- & Terminal-KI-Buttons ohne konfigurierten Provider (kein Fake-Template!).
   - 3-Wege-Merge-Konflikt-Vorschlag (Vorschlag wird angezeigt, nicht automatisch angewendet).
   - Statusbar-Inline-Completion-Schalter (4 Zustaende + Opt-in-Onboarding mit Datenschutzhinweis).
   - Generierte `ts-rs`-IPC-Vertragstests fuer alle neuen Request-/Response-DTOs.
3. **Real-Desktop-E2E (`e2e/desktop/next-edit-git-ai.spec.ts`, ohne `SKIP_BUILD`):**
   - Echtes Temp-Git-Repo mit gestagtem Diff + lokaler Loopback-Fake-LLM:
     - Ohne Provider: Commit-Message-Button im `<dc-git-browser>` ist ehrlich deaktiviert (`disabled`) mit Hinweis.
     - Mit konfiguriertem Loopback-Provider: Klick auf `AI Commit Message` ruft den echten Loopback-Fake-LLM mit dem gestagten Diff auf und fuellt die echte LLM-Commit-Message ins UI (kein statisches Template!).
     - Statusbar-Inline-Completion-Schalter zeigt ehrlichen Zustand (`no-model` / `off` / `cloud` nach explizitem Opt-in).
4. **Gesamt-Gate:**
   - `pnpm ipc:types:generate` & `pnpm ipc:types:check`
   - `pnpm check` gruen
   - `cargo check -p dev-commander-ide --release` gruen
   - `pnpm test:e2e:desktop` komplett gruen (0 failed, 0 skipped).
