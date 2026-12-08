# Prompt 012: Agent-Loop v2 - Streaming, praezise Edits, Plan-Modus, persistente Sitzungen

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.1).
> **Prioritaet:** P0
> **Abhaengigkeiten:** `009` (Sandbox), `011` (Streaming-Tool-Use, Caching)
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-ai` (`live_workflows.rs`, `agent.rs`), `apps/ide/src-tauri/src/ai_commands.rs`, `packages/ide-workbench/src/ai-agent`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Max. 8 Turns, `max_tokens` 4096, nicht gestreamt (`live_workflows.rs:31, 204`).
- Fuenf Tools: `read_file`, `search_workspace`, `list_files`, `propose_edit` (ganzer Dateiinhalt), `run_command`.
- Tool-Ergebnisse gehen als Klartext-User-Nachricht zurueck; die Tool-Call-Bloecke des Assistenten fallen aus der History (`live_workflows.rs:271-276, 561-570`). Das bricht das Provider-Protokoll und verhindert Caching.
- "Plan" sind drei feste Schritte (`live_workflows.rs:100-122`).
- Regeldateien fliessen nicht in den Agent-Systemprompt (`live_workflows.rs:148-158`).
- Checkpoint-Index nur im Speicher (`agent.rs:1078-1232`); Transkripte nicht persistent.

## 2. Ziel und Anforderungen

### A. Korrekter, gestreamter Loop
- History protokolltreu: Assistant-Nachricht mit Tool-Use-Bloecken, danach Tool-Result-Bloecke mit passenden IDs. Parallele Tool-Calls in einem Turn werden parallel ausgefuehrt (lesende) bzw. seriell (schreibende).
- Streaming von Text, Thinking und Tool-Argumenten bis in die UI.
- Kein festes Turn-Limit; stattdessen Budget (Tokens, Kosten, Laufzeit) mit Anzeige und Nachfrage beim Ueberschreiten.
- Kontextverwaltung: bei Annaeherung ans Fenster aeltere Tool-Ergebnisse zusammenfassen/kuerzen; stabile Praefixe cachebar halten.

### B. Werkzeuge
- `edit_file` als exakter String-Ersatz (alt/neu, eindeutig oder `replace_all`) und `write_file` fuer neue Dateien; ersetzt `propose_edit` mit ganzem Inhalt.
- `grep` (Regex, Globs, ueber `dc-index`/ripgrep-artig), `glob`, `read_file` mit Zeilenbereich.
- IDE-eigene Tools, die CLI-Agenten nicht haben: `get_diagnostics` (LSP), `find_references`, `go_to_definition`, `rename_symbol`, `run_tests` (`dc-test`), `git_diff`, `git_status`.
- `run_command` ausschliesslich ueber die Sandbox aus `009`, mit Hintergrund-Ausfuehrung und Ausgabe-Abruf fuer lange Laeufe.
- MCP-Tools wie bisher, mit Namensraum pro Server.

### C. Plan-Modus und Freigaben
- Echter Plan-Modus: Agent darf nur lesen, liefert einen Plan, Nutzer bestaetigt oder aendert, erst dann Schreibrechte.
- Freigabestufen aus `009`; jede Freigabe zeigt das konkrete Kommando bzw. den Diff.
- Aenderungen landen weiter in der Review-Queue (Hunk-Accept, atomisches Apply) - das ist die Staerke, nicht ersetzen.

### D. Regeln, Persistenz, Checkpoints
- Systemprompt enthaelt `AGENTS.md`/`CLAUDE.md`/`GEMINI.md` aus Root und aus Elternordnern der bearbeiteten Dateien (Details in `016`).
- Sitzungen (Transkript, Tool-Calls, Kosten, Checkpoints) persistent unter dem App-Datenverzeichnis; nach Neustart fortsetzbar.
- Checkpoints persistent; Rollback pro Nachricht ("zurueck zu diesem Punkt").
- Subagenten: ein `task`-Tool startet einen Kind-Loop mit eigenem Kontext und liefert nur das Ergebnis zurueck.

## 3. Verifikation
- Rust-Tests gegen Fake-Server in Anthropic-, OpenAI- und Gemini-Form: mehrstufige Tool-Ketten, parallele Tool-Calls, Edit einer 5.000-Zeilen-Datei per String-Ersatz, Abbruch mitten im Stream, Wiederaufnahme nach simuliertem Neustart, Rollback.
- Protokolltreue-Test: jede gesendete History ist fuer den jeweiligen Provider gueltig.
- Desktop-E2E: Plan-Modus -> Freigabe -> Diff in Queue -> Apply -> Rollback.
- `pnpm check` gruen; Doku aktualisiert.
