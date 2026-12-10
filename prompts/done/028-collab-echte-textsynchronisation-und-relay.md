# Prompt 028: Collab - echte Textsynchronisation, LAN/Relay, Verschluesselung

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B4).
> **Prioritaet:** P2 (bis zur Umsetzung Feature als "experimentell" kennzeichnen oder ausblenden)
> **Abhaengigkeiten:** `009`, `021`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-collab`, `crates/dc-editor-core`, `apps/ide/src-tauri/src/platform_wave4_commands.rs`, `tauri-domain-backends.ts`, `collab-panel.component.ts`.

---

## 1. Ist-Zustand (zuerst verifizieren)

- CRDT und WebSocket-Server in Rust sind echt.
- `sendOps` (`tauri-domain-backends.ts:5545`) hat keinen Aufrufer ausserhalb von Specs: Editor-Aenderungen werden nie synchronisiert. Nur Presence, Chat und Approvals fliessen.
- Host bindet immer Loopback: `bindAddr: null` (`tauri-domain-backends.ts:5427`) wird zu `127.0.0.1:0` (`platform_wave4_commands.rs:628`). Weder LAN noch Relay, kein TLS.
- "+ Simulate Guest" ist auf dem Desktop sichtbar (wird in `009` entfernt).

## 2. Ziel und Anforderungen

### A. Sync dort, wo der Text lebt
- Kopplung in Rust: Edits aus `dc-editor-core` erzeugen CRDT-Operationen, entfernte Operationen werden als Edits auf den Rope angewendet - ohne Umweg ueber TypeScript. `sendOps` im Frontend entfaellt.
- Lokales Undo/Redo macht nur eigene Aenderungen rueckgaengig.
- Remote-Carets und -Selektionen als Frame-Overlays; Follow-Modus.
- Oeffnen/Schliessen/Umbenennen von Dateien und ungespeicherte Buffer konsistent; Gast speichert ueber den Host.

### B. Erreichbarkeit
- Modi: nur dieser Rechner (Test), LAN (explizite Auswahl der Schnittstelle, Hinweis auf Firewall), Relay.
- Relay als kleiner, selbst hostbarer Dienst im Repo (leitet nur verschluesselte Frames weiter); Adresse konfigurierbar. Ob ein oeffentliches Standard-Relay betrieben wird, entscheidet der Eigentuemer - im Design-Dokument als offene Frage fuehren.
- Ende-zu-Ende-Verschluesselung mit Schluessel aus dem Einladungslink; Relay sieht keinen Klartext. TLS fuer den Transport.

### C. Rechte und Schutz
- Rollen (Read-Only/Read-Write) werden auf dem Host durchgesetzt, nicht im Gast-Client.
- `.dccollabignore` und Secret-Ausschluss gelten fuer Dateiinhalte, Suche und Terminal-Freigabe.
- Geteiltes Terminal standardmaessig nur lesend; Schreibrecht pro Gast und Sitzung.

### D. Agenten in der Sitzung
- Agent-Sitzungen (`015`) koennen fuer Gaeste sichtbar gemacht werden (Transkript und Diffs lesend); Freigaben erteilt nur der Host.

## 3. Verifikation
- Rust-Tests: zwei und drei Engine-Instanzen mit Zufalls-Edits konvergieren (Property-/Fuzz-Test, vorhandenes CRDT-Fuzzing erweitern), auch nach Verbindungsabbruch und Nachlieferung; Read-Only-Gast kann nicht schreiben; ignorierte Dateien werden nie uebertragen.
- Integrationstest ueber das Relay mit Verschluesselung; manipulierte Frames werden verworfen.
- Desktop-E2E: zwei App-Instanzen, Tippen in A erscheint in B.
- `pnpm check` gruen; Doku aktualisiert.
