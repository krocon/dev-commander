# Prompt 014: IDE als MCP-Server und MCP-Client-Upgrade (OAuth, aktuelle Protokollversion)

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.1).
> **Prioritaet:** P0
> **Abhaengigkeiten:** `009`
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-ai/src/mcp.rs` (ggf. Auslagerung in `crates/dc-mcp`), `apps/ide/src-tauri`, `crates/dc-cli`, `packages/ide-workbench` (MCP-Settings).

---

## 1. Ist-Zustand (zuerst verifizieren)

- `handle_ide_bridge_jsonrpc` (`mcp.rs:948`) ist eine reine Funktion ueber einen Snapshot und wird nur aus Tests aufgerufen. Es gibt keinen Listener; die UI listet lediglich vier Tool-Deskriptoren (`commands.rs:856`).
- MCP-Client: stdio und Streamable-HTTP-POST sind echt (`mcp.rs:189-320, 407-587`). Protokoll fest auf `2024-11-05` (`mcp.rs:27`), kein OAuth, keine eigenen Header, kein SSE-GET-Stream, keine Prompts/Resources/Sampling/Elicitation.

## 2. Ziel und Anforderungen

Vor der Implementierung die aktuelle MCP-Spezifikation lesen und, falls stabil, das offizielle Rust-SDK einsetzen.

### A. IDE-MCP-Server (echt erreichbar)
- Transport: lokaler Streamable-HTTP-Endpunkt auf `127.0.0.1` mit zufaelligem Port und Sitzungs-Token; zusaetzlich `dc mcp` in der CLI als stdio-Bruecke zur laufenden IDE.
- Discovery fuer externe Agenten: Lock-/Portdatei im App-Datenverzeichnis; Befehl "MCP-Konfiguration kopieren" fuer gaengige Clients.
- Tools (alle live aus den Engines, keine Snapshots):
  - Editor: offene Dateien, aktive Datei, Selektion, ungespeicherter Buffer-Inhalt, Datei oeffnen an Position, Diff anzeigen.
  - Sprache: Diagnostics je Datei/Workspace, Definition, Referenzen, Symbole, Hover, Rename, Formatieren.
  - Projekt: Symbol- und Volltextsuche (`dc-index`), Run-Konfigurationen, Tests ausfuehren und Ergebnisse (`dc-test`).
  - Git: Status, Diff, Log, Blame (lesend; schreibend nur mit Freigabe).
  - Debug (nach `020`): Breakpoints, Stack, Variablen, Evaluate.
- Jede schreibende oder ausfuehrende Aktion laeuft ueber die Freigabe-UI und den Trust-Guard. Standard: nur lesende Tools aktiv.
- Sichtbarkeit: Statusleisten-Indikator, Liste verbundener Clients, Protokoll der Aufrufe.

### B. MCP-Client-Upgrade
- Aktuelle Protokollversion mit Versionsverhandlung.
- OAuth nach Spezifikation (Browser-Flow, Token im OS-Keychain ueber `credentials.rs`), statische Header/Bearer-Token, Umgebungsvariablen-Expansion.
- Resources, Prompts (als Slash-Kommandos im Chat), Elicitation (Rueckfrage-Dialog), Tool-Listen-Aenderungen zur Laufzeit.
- Konfigurationsdateien: `.mcp.json` im Projekt und `.vscode/mcp.json` einlesen; Import aus Claude-Desktop-/Cursor-Konfiguration.
- Projekt-MCP-Server starten erst nach ausdruecklicher Bestaetigung (sie fuehren Code aus) und nie im Restricted Mode.

## 3. Verifikation
- Rust-Integrationstest: echter MCP-Client verbindet sich mit dem IDE-Server, ruft `get_diagnostics` und `open_file` gegen eine Test-Session auf; falsches Token wird abgelehnt; Bindung nur an Loopback.
- Client-Tests gegen Fake-Server: OAuth-Flow (gemockter Auth-Server), Header, Resources, Prompts, Versionsverhandlung.
- Manuell: Claude Code im externen Terminal nutzt die IDE-Diagnostics ueber `dc mcp`; Ergebnis im Design-Dokument.
- `pnpm check` gruen; Doku aktualisiert.
