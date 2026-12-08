# Prompt 018: LSP-Korrektheit (UTF-16), inkrementeller Sync, mehrere Server pro Datei, fehlende Features

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B3, 3.2).
> **Prioritaet:** P0
> **Abhaengigkeiten:** -
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-lsp`, `crates/dc-editor-core` (`semantic.rs`, Frame), `apps/ide/src-tauri/src/lsp_commands.rs`, `apps/ide/src/app/core/backend/lsp-intelligence.provider.ts`, `tauri-domain-backends.ts`, `packages/super-editor`.

---

## 1. Ist-Zustand (zuerst verifizieren)

1. `toLspPos` sendet Scalar-Spalten als UTF-16-`character` (`lsp-intelligence.provider.ts:66`); der Diagnose-Sprung konvertiert ebenfalls nicht (`ide-workbench.controller.ts:4103`). Eingehende Edits werden konvertiert (`utf16Columns`).
2. `didChange` immer als Volltext (`tauri-domain-backends.ts:925`), obwohl der Rust-Client inkrementell kann; dazu Volltext ueber IPC.
3. Ein Server pro Datei (`lsp_commands.rs:21`); Orchestrator nach Art geschluesselt, ein Root (`client.rs:1853`). Angular-, Tailwind-, ESLint- oder ruff-Server laufen nie neben dem Hauptserver.
4. Im Backend vorhanden, ohne Aufrufer: Semantic Tokens, typeDefinition, prepareRename, Document-/Workspace-Symbole, Linked Editing (`tauri-domain-backends.ts:1098-1191`). Semantic-Token-Decoder existiert (`semantic.rs`), der Frame mischt die Tokens nie ein.
5. Keine Pull-Diagnostics. Call-/Type-Hierarchy-Panel nicht durchgaengig nachgewiesen (`productivity.service.ts:1076`).

## 2. Ziel und Anforderungen

### A. Positionen an einer Stelle
- Positionskodierung in Rust aushandeln (`positionEncodings`, UTF-8 bevorzugt, UTF-16 als Fallback) und **ausschliesslich in `dc-lsp`** gegen den Rope konvertieren. Das Frontend spricht nur noch Editor-Koordinaten; `toLspPos` und verwandte Helfer entfallen.
- Gilt fuer jede Richtung und jedes Feature (Requests, Edits, Diagnostics, Locations, Ranges).

### B. Sync in Rust
- `didOpen`/`didChange`/`didSave`/`didClose` werden direkt aus `dc-editor-core`-Edits erzeugt (inkrementell, versioniert), ohne Umweg ueber TypeScript und ohne Volltext ueber IPC.
- Vor jeder Anfrage ist der Server garantiert auf dem aktuellen Stand (kein Debounce-Rennen).

### C. Mehrere Server und Multi-Root
- Pro Dokument eine Menge von Servern (primaer + ergaenzend); Ergebnisse zusammenfuehren (Diagnostics, Code Actions, Completion mit Quellenangabe, Formatierung mit einstellbarem Vorrang).
- Workspace-Folders und ein Server pro Root, wo noetig (Monorepos, mehrere `Cargo.toml`/`tsconfig.json`).
- `workspace/didChangeWatchedFiles`, `workspace/configuration`, Fortschritt (`$/progress`) in der Statusleiste.

### D. Fehlende Features verdrahten
- Semantic Tokens (full + delta) in den Frame einmischen, Theme-Zuordnung ueber `--syn-*`.
- Pull-Diagnostics, Workspace-/Document-Symbole (Go to Symbol, Structure), typeDefinition, implementation, prepareRename, Linked Editing, Document Highlight, Folding/Selection Range vom Server, Document Links, Call- und Type-Hierarchy Ende-zu-Ende.
- `workspace/applyEdit` inkl. Datei-Operationen (create/rename/delete) mit Vorschau.

## 3. Verifikation
- Rust-Tests mit einem skriptbaren Fake-Server: Positionen in Zeilen mit Emoji, CJK und kombinierten Zeichen fuer UTF-8 und UTF-16; inkrementelle Changes ergeben auf Serverseite exakt den Buffer-Inhalt (Property-Test mit Zufalls-Edits); Zusammenfuehren zweier Server.
- Desktop-E2E: Rename und Go to Definition in einer Zeile nach einem Emoji mit echtem `typescript-language-server`.
- Regressionssuche: kein Aufruf sendet mehr Volltext bei `didChange`.
- `pnpm check` gruen; Doku aktualisiert.
