# Prompt 026: Remote Development - echte Remote-Workspaces ueber SSH, Dev Containers und WSL

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.3).
> **Prioritaet:** P2
> **Abhaengigkeiten:** `009`, `018`, `021`
> **Groesse:** L (bei Bedarf in zwei Prompts teilen: Server/Protokoll und UI/Integration)
> **Betroffene Bereiche:** `crates/dc-remote`, neuer Crate `crates/dc-remote-server`, `crates/dc-cli`, alle Engines mit Dateisystem-/Prozesszugriff, `remote-k8s-panel`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- `dc-remote`: SSH-Config-Parsing, SFTP-Listing, Tunnel, `devcontainer up` bzw. `docker run`-Fallback (`devcontainer.rs:598-734`).
- Kein Remote-Workspace: Dateisystem, Terminal, LSP, Git, Suche, Debug laufen immer lokal.
- Panel zeigt dauerhaft "Offline Preview" (`remote-k8s-panel.component.ts:64-69`).
- Die Engines greifen direkt auf `std::fs` und lokale Prozesse zu.

## 2. Ziel und Anforderungen

### A. Architekturentscheidung (im Design-Dokument begruenden)
- Empfohlen: ein kopfloser `dc-server` (dieselben Tauri-freien Crates), der auf dem Zielsystem laeuft; die Desktop-App spricht mit ihm ueber einen einzigen Kanal (SSH-stdio bzw. `docker exec`), mit demselben Command-/Event-Vertrag wie die lokale IPC.
- Damit laufen Editor-Engine, Index, LSP, Git, PTY, Tests, Debug-Adapter und Agent-Kommandos auf dem Zielsystem; nur das Rendering bleibt lokal.
- Voraussetzung dafuer: eine Abstraktion "Backend-Verbindung" im Frontend/Tauri-Layer, die lokal oder remote sein kann. Diese Abstraktion zuerst einfuehren, ohne Verhaltensaenderung.

### B. Verbindung und Lebenszyklus
- Server-Binary automatisch passend zu OS/Architektur des Ziels hochladen (Pruefsumme, Versionsabgleich mit dem Client), Start, Wiederverbindung nach Verbindungsabbruch ohne Verlust ungespeicherter Buffer.
- Ziele: SSH (Hosts aus `~/.ssh/config`, Agent, Jump Hosts), Dev Container (`devcontainer.json`, Features, `postCreateCommand`), WSL unter Windows.
- Port-Weiterleitung automatisch fuer erkannte lauschende Ports (vorhandener Ports-Monitor).
- Secrets bleiben lokal im Keychain; KI-Anfragen gehen vom Client aus, Tool-Ausfuehrung auf dem Ziel.

### C. UI
- Remote-Indikator in der Statusleiste, "Ordner auf Host oeffnen", Wiederverbinden-Dialog, zuletzt geoeffnete Remote-Projekte.
- Workspace-Trust pro Remote-Ziel.
- "Offline Preview"-Badge entfaellt.

### D. Agenten remote
- Eingebauter Agent und ACP-Agenten koennen auf dem Zielsystem laufen (Agent-Prozess dort gestartet, Protokoll durch den Kanal getunnelt) - Grundlage fuer Agenten in Dev Containern als Sandbox.

## 3. Verifikation
- Integrationstests gegen einen lokalen SSH-Server im Container und gegen einen Dev Container (in CI auf Linux): Datei oeffnen/editieren/speichern, Terminal, Suche, LSP-Diagnose, Git-Commit; Verbindungsabbruch und Wiederaufnahme.
- Versionskonflikt Client/Server wird erkannt und behoben.
- `pnpm check` gruen; Doku aktualisiert.
