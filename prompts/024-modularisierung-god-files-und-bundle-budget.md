# Prompt 024: Modularisierung - God-Files zerlegen, Bundle-Budget, Wartbarkeit fuer Agenten

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.4).
> **Prioritaet:** P1 (senkt das Regressionsrisiko aller Folge-Prompts)
> **Abhaengigkeiten:** `010` (Real-E2E als Sicherheitsnetz), `021` (Editor-IPC-Umbau zuerst, sonst doppelte Arbeit)
> **Groesse:** L
> **Betroffene Bereiche:** `packages/super-editor`, `apps/ide/src/app/workbench`, `apps/ide/src/app/core/backend`, `packages/git-browser`, `packages/file-compare`, `apps/ide/src-tauri/src/commands.rs`, grosse Rust-Module.

---

## 1. Ist-Zustand (zuerst verifizieren)

- TypeScript: `super-editor.component.ts` 8.732 Zeilen, `ide-workbench.controller.ts` 7.072, `tauri-domain-backends.ts` 5.560, `git-browser.component.ts` 5.086, `file-compare.component.ts` 3.623, `editor-backend.api.ts` 3.513; insgesamt 34 Dateien ueber 1.500 Zeilen.
- Rust: `dc-editor-core/ast.rs` 3.278, `dc-ai/agent.rs` 3.138, `dc-devtools/cdp.rs` 2.486, `src-tauri/commands.rs` 2.421, `dc-debug/client.rs` 2.235, `dc-git/repo.rs` 2.136; 33 Dateien ueber 1.500 Zeilen.
- 45 `@defer`-Bloecke, kein Router; Initial-Bundle-Budget 3,5 MB Warnung / 4,5 MB Fehler (`apps/ide/angular.json:43-54`).
- Dateien dieser Groesse passen schlecht in Agenten-Kontexte und erzeugen Merge-Konflikte bei paralleler Arbeit (relevant fuer `015`).

## 2. Ziel und Anforderungen

### A. Reine Strukturaenderung
- Kein Verhaltenswechsel in diesem Prompt. Jede Zerlegung ist ein eigener Commit; Tests und Real-E2E bleiben nach jedem Schritt gruen.
- Zielgroesse: keine Quelldatei ueber 1.000 Zeilen ohne begruendete Ausnahme (Liste im Design-Dokument). `scripts/check-boundaries.mjs` um eine Groessenregel erweitern (bestehende Ausnahmen als abnehmende Allowlist).

### B. Schnitte
- `super-editor.component.ts`: Eingabe (Tastatur/IME/Maus), Rendering (Zeilen/Gutter/Overlays), Popups (Completion/Hover/Signature/Peek), Ghost-Text/Inline-Edit, Find, Minimap, Folding, Scroll - jeweils eigener Service oder eigene Kind-Komponente mit Signals als Schnittstelle.
- `ide-workbench.controller.ts`: nach Fachbereichen (Projekt-Lifecycle, Editor-Tabs, Navigation, Git-Aktionen, Run/Debug, KI) in injizierbare Services; die Action-Handler registrieren sich je Bereich selbst im Action Catalog.
- `tauri-domain-backends.ts`: eine Datei pro Domain neben dem jeweiligen `*Api`; DTOs kommen aus der Typgenerierung von `010`.
- `git-browser.component.ts`, `file-compare.component.ts`: Unteransichten als eigene Komponenten.
- Rust: `commands.rs` nach Domain; `agent.rs` (nach Entfernen der Mocks in `009`), `client.rs`, `ast.rs`, `repo.rs` in Untermodule.

### C. Bundle
- Initial-Bundle messen (Source-Map-Analyse im Design-Dokument); Tool-Windows, Dialoge und seltene Editor-Modi lazy laden.
- Budget schrittweise senken (Ziel: Initial-JS deutlich unter 1,5 MB) und im `angular.json` verankern.
- Kaltstartzeit des Desktop-Builds bis zum bedienbaren Fenster messen und als Kennzahl fuehren.

### D. Doku fuer Agenten
- `docs/architecture.md` um eine Modulkarte ergaenzen (wo liegt was, wer darf wen importieren). Kurze `README.md` je Paket/Crate mit Einstiegspunkten.

## 3. Verifikation
- Vorher/Nachher-Tabelle (Dateigroessen, Bundle, Kaltstart) im Design-Dokument.
- `pnpm boundaries:check` mit Groessenregel gruen; `pnpm check` und Desktop-E2E gruen nach jedem Teilschritt.
