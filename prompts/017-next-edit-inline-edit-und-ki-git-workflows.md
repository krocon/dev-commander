# Prompt 017: Next-Edit-Vorhersage, gestreamtes Inline-Edit und echte KI-Git-Workflows

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B8, 3.1).
> **Prioritaet:** P1
> **Abhaengigkeiten:** `011`, `016`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-ai` (`inline_completion.rs`, `live_workflows.rs`), `packages/super-editor`, `packages/git-browser`, `packages/tauri-adapters/src/git.ts`, `packages/shell-console`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Inline-Completion ist echt (lokales FIM ueber Ollama, LRU-Cache, Cancellation), Default `LocalFim`: ohne Ollama erscheint nichts (`inline_completion.rs:37, 597-760`).
- Keine Next-Edit-Vorhersage (Vorschlaege abseits des Carets auf Basis der letzten Aenderungen).
- Inline-Edit ist ein Einzelschuss, nicht gestreamt, nur auf Selektion (`live_workflows.rs:624`). Ersatzstelle wird per `indexOf` auf dem Volltext gesucht und trifft den ersten Fund (`super-editor.component.ts:4546`).
- "AI Commit Message" erzeugt `feat(scope): update N files` ohne LLM (`packages/tauri-adapters/src/git.ts:326-345`).
- Terminal-KI nutzt ausserhalb des Desktops eine Stichwort-Heuristik (`shell-ai-agent.ts:102`).

## 2. Ziel und Anforderungen

### A. Inline-Completion mit sinnvollem Default
- Onboarding: Wenn kein lokales Modell laeuft, aber ein Cloud-Provider konfiguriert ist, bietet die IDE Cloud-Completion aktiv an (Opt-in mit Datenschutzhinweis). Statusleisten-Schalter mit Zustand `lokal` / `cloud` / `aus` / `kein Modell`.
- Kontext erweitern: zuletzt bearbeitete Stellen, offene Tabs, Signaturen ueber `dc-index`, Imports der Datei.
- Latenzziel dokumentieren und messen (Zeit bis zum ersten Ghost-Text).

### B. Next-Edit-Vorhersage
- Edit-Historie pro Buffer (letzte Diffs) als Modell-Eingabe; Ausgabe ist ein Edit an beliebiger Stelle in Caret-Naehe oder in einer anderen offenen Datei.
- Darstellung: Diff-Vorschau am Zielort (Ersetzung durchgestrichen/neu), Gutter-Marker, `Tab` springt zum Ziel, erneutes `Tab` uebernimmt, `Esc` verwirft.
- Modell-Schnittstelle abstrakt halten (spezialisiertes lokales Edit-Modell oder schnelles Cloud-Modell mit Edit-Prompt); Auswahl in den Settings.
- Kein Vorschlag waehrend IME-Komposition, Snippet-Session oder offenem Completion-Popup.

### C. Inline-Edit
- Gestreamt in eine Inline-Diff-Ansicht im Editor (Hunks einzeln annehmen/verwerfen, Folge-Anweisung im selben Popup).
- Ohne Selektion: Einfuegen am Caret bzw. Bearbeiten des umgebenden Blocks (Tree-sitter-Knoten).
- Ersetzung ueber Rope-Positionen/Anker statt Textsuche; `indexOf`-Pfad entfernen.
- Regeln und @-Mentions aus `016` verfuegbar.

### D. KI-Git-Workflows (echt)
- Commit-Message aus dem gestagten Diff per LLM, Stil aus den letzten Commits des Repos abgeleitet (Conventional Commits nur, wenn das Repo sie nutzt); Diff wird token-begrenzt und redigiert.
- PR-Titel und -Beschreibung aus Branch-Diff; "Aenderungen erklaeren" fuer Commit/Range im Git-Log.
- Merge-Konflikt-Vorschlag im 3-Wege-Editor (als Vorschlag, nie automatisch angewendet).
- Code-Review ueber den Branch-Diff mit Befunden als Inline-Kommentare und "Mit Agent beheben".
- Ohne Provider: Schaltflaechen deaktiviert mit Hinweis, kein Template als "KI" ausgeben.

### E. Terminal
- "Fehler erklaeren/beheben" auf markierter Terminal-Ausgabe, Kommando-Vorschlag per LLM mit Bestaetigung vor Ausfuehrung.

## 3. Verifikation
- Rust-Tests gegen Fake-LLM: Next-Edit-Prompt-Aufbau, Parsen/Validieren des Edits, Verwerfen veralteter Vorschlaege nach neuem Edit; Commit-Message nutzt den echten Diff.
- Vitest: Next-Edit-Darstellung und Tastenfolge, gestreamtes Inline-Diff, Positionsstabilitaet bei doppelt vorkommendem Text.
- Desktop-E2E: Commit-Message-Button ruft den Fake-LLM auf.
- `pnpm check` gruen; Doku aktualisiert.
