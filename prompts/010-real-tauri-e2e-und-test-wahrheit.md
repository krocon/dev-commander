# Prompt 010: Real-Tauri-E2E, IPC-Vertragstests und ehrliche Testpyramide

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.4).
> **Prioritaet:** P0 (Voraussetzung, um alle folgenden Prompts glaubwuerdig abzunehmen)
> **Abhaengigkeiten:** -
> **Groesse:** L
> **Betroffene Bereiche:** `e2e/`, `playwright.config.ts`, `apps/ide/src-tauri`, `.github/workflows/ci.yml`, `scripts/`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Alle 6 Playwright-Specs laufen gegen `pnpm start` auf `localhost:1460`, also gegen Browser-Fakes. Kein `tauri-driver`/WebDriver-Test.
- Am naechsten an der IPC sind Specs, die `__TAURI_INTERNALS__` stubben (`platform-wave4.spec.ts:357`).
- Frontend-Specs pruefen haeufig Demo-Daten (z. B. `ai-agent.spec.ts`: 3 Tests ohne Backend).
- CI faehrt E2E nur auf Linux. Der gebaute Bundle wird nie gestartet.
- Folge: Defekte wie JS-Debugging (B2), Collab-Sync (B4) und Claude-CLI-Routing (B1) blieben trotz gruener Gates unentdeckt.

## 2. Ziel und Anforderungen

### A. Real-Desktop-E2E
- Zweites Playwright-/WebDriver-Projekt `desktop`, das den Tauri-Debug-Build startet (Linux und Windows ueber `tauri-driver`; macOS ueber einen dokumentierten Ersatzweg, z. B. `tauri::test`-Harness oder ein per Feature-Flag aktivierter Remote-Debug-Port nur in Debug-Builds).
- Kein Test-Hook im Produktions-Bundle.
- Fixture-Workspace wird pro Test in ein Temp-Verzeichnis kopiert (kleines TS-, Rust-, Python-Projekt mit Git-Historie).

### B. Pflicht-Workflows (jeweils echter Roundtrip durch Rust)
1. Ordner oeffnen, Datei editieren, speichern, Inhalt auf Platte pruefen.
2. Tippen mit Sonderzeichen/Emoji, Undo/Redo, Multi-Cursor.
3. LSP: Diagnose erscheint, Go to Definition springt, Rename ueber zwei Dateien (Server per Fixture installiert; fehlt er, wird der Test als "nicht ausgefuehrt" gemeldet, nicht als gruen).
4. Terminal: Kommando ausfuehren, Ausgabe lesen.
5. Git: stage, commit, Log zeigt Commit, Diff oeffnet.
6. Find in Files und Search Everywhere.
7. Debug: Breakpoint in einem Node-Skript wird getroffen (wird mit Prompt `020` gruen; bis dahin als erwarteter Fehlschlag mit Verweis markiert).
8. Test Runner: Vitest-Fixture laeuft, Ergebnis im Baum.
9. Agent gegen lokalen Fake-LLM-Server: Tool-Call, Diff in Review-Queue, Apply, Rollback.

### C. IPC-Vertragstests
- Aus den Rust-Command-Signaturen generierte TypeScript-Typen (z. B. `specta`/`ts-rs`) ersetzen handgeschriebene DTOs in `tauri-domain-backends.ts`; CI prueft, dass die generierten Dateien aktuell sind.
- Je Domain-Backend ein Test, der Requests/Responses gegen diese Typen serialisiert.

### D. Testpyramide bereinigen
- Specs, die nur Seed-/Demo-Daten zurueckpruefen, entweder auf Verhalten umstellen oder loeschen. Ergebnisliste im Design-Dokument.
- Bundle-Smoke-Test in `release.yml`: gebaute App starten, Fenster erscheint, `--version` der CLI.
- CI-Matrix: Desktop-E2E auf Linux und Windows pro Push, macOS mindestens naechtlich.

## 3. Verifikation
- `pnpm test:e2e:desktop` laeuft lokal und in CI.
- Absichtlich eingebauter IPC-Namensfehler laesst den Vertragstest fehlschlagen (im Design-Dokument belegen, danach zuruecknehmen).
- `pnpm check` gruen; `prompts/README.md` und `docs/architecture.md` (Teststrategie) aktualisiert.
