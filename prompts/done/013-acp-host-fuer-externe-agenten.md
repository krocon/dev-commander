# Prompt 013: ACP-Host - Claude Code, Codex, Gemini CLI und weitere Agenten nativ in der IDE

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (Abschnitt 5).
> **Prioritaet:** P0 (groesster Hebel der Roadmap)
> **Abhaengigkeiten:** `009`, `011`
> **Groesse:** L
> **Betroffene Bereiche:** neuer Crate `crates/dc-acp`, `apps/ide/src-tauri`, `packages/ide-workbench/src/ai-agent`, `packages/file-compare` (Diff-Darstellung), `packages/shell-console`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Kein ACP im Repo. `claude`, `gemini`, `codex` werden auf dem PATH erkannt und als Terminal-Profil-Tab gestartet (`ide-workbench.controller.ts:4116-4121`).
- `build_cli_agent_command` kennt einen Headless-JSON-Modus (`providers.rs:1536`), den die App nicht nutzt.
- JetBrains (Registry, `acp.json`) und Zed hosten fremde Agenten ueber das Agent Client Protocol; VS Code bindet Claude- und Copilot-CLI als Sitzungen ein.

## 2. Ziel und Anforderungen

**Vor der Implementierung die aktuelle ACP-Spezifikation und das offizielle Rust-SDK lesen** (agentclientprotocol.com bzw. das zugehoerige GitHub-Repository). Nachrichten- und Feldnamen aus der Spezifikation uebernehmen, nicht aus diesem Prompt ableiten. Falls ein gepflegter Rust-Crate existiert, diesen verwenden statt das Protokoll selbst zu implementieren.

### A. `crates/dc-acp` (Tauri-frei)
- Client-Seite des Protokolls ueber stdio (JSON-RPC): Initialisierung mit Faehigkeiten, Sitzung anlegen/laden, Prompt senden, Abbruch.
- Verarbeitung der Sitzungs-Updates: Text, Thinking, Plan, Tool-Calls mit Status, Diffs, Terminal-Ausgaben, verfuegbare Kommandos/Modi.
- Vom Agenten aufgerufene Client-Methoden: Datei lesen/schreiben (inkl. ungespeicherter Buffer aus `dc-editor-core`), Terminal anlegen/ausgeben/beenden (ueber `dc-shell`), Freigabe anfordern.
- Alle Dateizugriffe gehen durch Workspace-Trust, `.dcaiignore` und die Pfadpruefungen aus `009`.
- Prozessverwaltung: Start, Neustart, sauberes Beenden inkl. Prozessgruppe, Stderr-Log.

### B. Agent-Registry
- Eingebaute Eintraege fuer verbreitete Agenten (Claude Code, Codex, Gemini CLI u. a.) mit Erkennung, ob installiert, und Installationshinweis. Startkommandos gegen die jeweilige aktuelle Agent-Doku pruefen.
- Benutzerdefinierte Agenten per Projektdatei (`.dc/acp.json`) und User-Settings; Format kompatibel zum bei JetBrains/Zed ueblichen, soweit die Spezifikation eines vorgibt.
- Optional: oeffentliche ACP-Registry einlesen (abschaltbar, eigene URL fuer Firmen).

### C. UI - ein Agent-Panel fuer alle
- Derselbe Sitzungs-Thread wie beim eingebauten Agenten (`012`): Nachrichten, Plan, Tool-Call-Karten, Freigabe-Dialoge, Kosten soweit geliefert.
- Agent-Auswahl pro Sitzung; Modus-/Modellwahl, soweit der Agent sie anbietet.
- Vom Agenten gemeldete Diffs laufen in die vorhandene Multi-File-Review-Queue; "Follow Agent" oeffnet die gerade bearbeitete Datei.
- @-Mentions und angehaengter Kontext (`016`) werden als Protokoll-Inhaltsbloecke uebergeben.
- Der Terminal-Tab-Weg bleibt als Ausweichloesung erhalten.

### D. MCP-Bruecke
- In der IDE konfigurierte MCP-Server sowie der IDE-eigene MCP-Server (`014`) werden beim Anlegen der Sitzung an den Agenten uebergeben.

## 3. Verifikation
- Rust-Tests gegen einen im Repo liegenden Fake-ACP-Agenten (kleines Testbinary): Handshake, Prompt, gestreamte Updates, Datei-Lesen eines ungespeicherten Buffers, Schreiben mit Freigabe, Terminal, Abbruch, Agent-Absturz.
- Trust-Test: Agent kann im Restricted Mode nicht starten; Lesen ausserhalb des Workspace wird abgelehnt.
- Desktop-E2E mit dem Fake-Agenten. Manueller Abnahmetest mit mindestens zwei echten Agenten, Ergebnis im Design-Dokument protokollieren.
- `pnpm check` gruen; `docs/architecture.md` und `prompts/README.md` aktualisiert.
