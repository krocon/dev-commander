# Prompt 020: Debugger - JS/TS reparieren, Adapter-Registry, Python/Java/Go

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B2).
> **Prioritaet:** P0
> **Abhaengigkeiten:** `009` (Mock-DAP aus Desktop entfernt), `010` (E2E)
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-debug` (`launch.rs`, `client.rs`, `models.rs`), `apps/ide/src-tauri/src/debug_test_http_commands.rs`, Debug-Panel in `packages/ide-workbench`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- js-debug wird als `node dapDebugServer.js 0` gestartet (das ist ein TCP-Server) und danach ueber stdio angesprochen (`launch.rs:766-770`, `client.rs:204`).
- Der Reverse-Request `startDebugging` wird bestaetigt, aber es entsteht keine Child-Session (`client.rs:1454-1469`). js-debug braucht Child-Sessions fuer jedes Ziel.
- js-debug wird unter `~/.vscode/extensions/ms-vscode.js-debug-*` gesucht; VS Code liefert es eingebaut, dort liegt es selten.
- Adapter-Arten: js-debug, codelldb, lldb-dap, gdb, Mock (`models.rs:11-18`). Kein Python, Java, Go. Nichts gebuendelt.

## 2. Ziel und Anforderungen

### A. Transport und Sitzungsbaum
- DAP-Transporte: stdio **und** TCP (Adapter starten, Port aus Ausgabe oder Argument, verbinden mit Timeout).
- Sitzungsbaum: `startDebugging` erzeugt eine Kind-Sitzung (eigene Verbindung bzw. eigener Kanal), die im UI unter der Eltern-Sitzung erscheint; Threads/Stacks/Variablen pro Sitzung; Beenden der Eltern-Sitzung beendet Kinder.
- Weitere Reverse-Requests korrekt bedienen (`runInTerminal` ueber `dc-shell` im integrierten Terminal).

### B. Adapter-Registry mit Installation
- Adapter als Daten (analog zur LSP-Registry aus `019`): Download in ein IDE-eigenes Verzeichnis nach Rueckfrage, Pruefsumme, Version.
- Mindestens: `vscode-js-debug` (Node, Chrome/Edge, Deno/Bun soweit unterstuetzt), `debugpy`, `codelldb`/`lldb-dap`, `delve` (dap), Java Debug Server (ueber `jdtls`-Bundle).
- Lizenzen der Adapter pruefen und in `THIRD_PARTY_NOTICES.md` aufnehmen.

### C. Konfiguration und Komfort
- `.vscode/launch.json` weiter lesen (inkl. Variablen, `compounds`, `preLaunchTask`); eigene Run/Debug-Konfigurationen bleiben.
- Null-Konfiguration: "Debug aktuelle Datei", "Debug npm-Skript", "Debug Test" (aus Test-Explorer und Gutter), "Debug `cargo run`/`cargo test`".
- Source Maps fuer TS/gebuendelten Code, Skip-Files, Exception-Breakpoints, bedingte Breakpoints/Logpoints, Inline-Werte und DataTips gegen echte Sitzungen pruefen.

### D. Aufraeumen
- Profiler-/Disassembly-/Memory-Funktionen aus Prompt `040` (alt) nur anzeigen, wenn der Adapter die Faehigkeit meldet.

## 3. Verifikation
- Rust-Integrationstests mit echten Adaptern, wenn installiert (sonst als "nicht ausgefuehrt" ausgewiesen): Node-Skript mit Breakpoint, Step, Variablen, Evaluate; Python-Skript mit `debugpy`; Rust-Binary mit `lldb-dap`.
- Fake-Adapter-Tests: TCP-Transport, Child-Sessions, `runInTerminal`, Adapter-Absturz.
- Desktop-E2E-Workflow 7 aus `010` wird gruen: Breakpoint in TS-Datei (mit Source Map) wird getroffen.
- `pnpm check` gruen; Doku aktualisiert.
