# Prompt 016: Kontext-Engine - echte @-Mentions, Regeldateien, semantischer Index, Memory

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B7, 3.1).
> **Prioritaet:** P1
> **Abhaengigkeiten:** `011`, `012`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-ai`, `crates/dc-index`, `apps/ide/src-tauri`, `packages/ide-workbench/src/ai`, `packages/ide-workbench/src/ai-agent`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- "Attach file" sendet die Selektion oder den String `// Active file: <path>`; "Attach git diff" sendet einen Platzhalter (`ai-assistant-panel.component.ts:1472-1495`). Nur `@terminal` traegt echten Inhalt (`ide-workbench.controller.ts:6299`). Kein Picker.
- Regeln: nur Root-`AGENTS.md`/`CLAUDE.md`/`GEMINI.md` (`providers.rs:24`), nur im Chat.
- `dc-index`: SQLite + FTS5 und Tree-sitter-Symbole; keine Embeddings, kein Referenzindex.
- Chat-Sitzungen nur im Speicher; kein Memory.

## 2. Ziel und Anforderungen

### A. @-Mentions mit echtem Inhalt
- Picker im Eingabefeld (Tastatur-bedienbar, fuzzy): `@datei`, `@ordner`, `@symbol`, `@selektion`, `@offene-tabs`, `@git-diff` (working tree / staged / gegen Branch), `@commit`, `@problems`, `@terminal`, `@test-fehler`, `@url`, `@bild` (Einfuegen/Drag-and-drop), MCP-Resources.
- Aufloesung in Rust; jeder Anhang zeigt als Chip Groesse in Tokens und ist vor dem Senden einsehbar.
- `.dcaiignore` und Secret-Redaction gelten fuer jeden Anhang; grosse Anhaenge werden gekuerzt mit sichtbarem Hinweis, nie stillschweigend.
- Drag-and-drop aus Project Explorer, Editor-Tabs, Problems und Git-Log in den Chat.

### B. Regeldateien
- `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` im Root und verschachtelt (naechstgelegene Datei zu den bearbeiteten Pfaden gewinnt bzw. ergaenzt).
- Zusaetzlich lesen: `.cursor/rules/*`, `.cursorrules`, `.github/copilot-instructions.md`, `.github/instructions/*`. Frontmatter mit Glob-Geltungsbereich beachten, wo vorhanden.
- Nutzerweite Regeln in den Settings. UI "Aktive Regeln" zeigt, was in den aktuellen Prompt einfliesst, mit Token-Anteil.
- Gilt fuer Chat, Agent, Inline-Edit und Code-Review gleichermassen.

### C. Semantische Suche
- Embeddings pro Code-Chunk (Tree-sitter-Grenzen: Funktion/Klasse), inkrementell ueber den vorhandenen Watcher, gespeichert in SQLite (Vektor-Erweiterung oder eigene Tabelle mit einfacher ANN/Brute-Force bis zu einer dokumentierten Groesse).
- Standard: lokales Embedding-Modell (Ollama oder ein eingebettetes kleines Modell); Cloud-Embeddings nur nach ausdruecklicher Zustimmung. Ohne Modell bleibt FTS5 der Weg, die UI sagt das.
- Hybrid-Retrieval (FTS5 + Vektor + Symbolgraph aus `dc-arch`-Importkanten), als Tool `codebase_search` fuer Agent und Chat sowie fuer den IDE-MCP-Server.
- Index-Status und "Index neu aufbauen" in der vorhandenen Indexer-UI.

### D. Persistenz und Memory
- Chat-Verlauf persistent, durchsuchbar, pro Projekt.
- Projekt-Memory: vom Nutzer oder Agent vorgeschlagene, vom Nutzer bestaetigte Notizen als Markdown-Dateien im Projekt (`.dc/memory/`), einsehbar und editierbar; kein verstecktes Speichern.

## 3. Verifikation
- Rust-Tests: jede Mention-Art liefert echten Inhalt; ignorierte Dateien und Secrets erscheinen in keinem Anhang; Regel-Aufloesung bei verschachtelten Dateien und Globs; inkrementelles Re-Embedding nach Dateiaenderung; Retrieval-Qualitaet an einem kleinen Fixture-Korpus mit erwarteten Treffern.
- Vitest: Picker-Tastaturbedienung, Chip-Anzeige, A11y.
- Benchmark: Indexaufbau und Abfragezeit fuer ein Repo mit 10.000 Dateien dokumentieren.
- `pnpm check` gruen; Doku aktualisiert.
