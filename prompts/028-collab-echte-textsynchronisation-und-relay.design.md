# Design-Dokument: Prompt 028 - Collab: Echte Textsynchronisation, LAN/Relay & Ende-zu-Ende-Verschluesselung

> **Status:** Verbindliches Design vor Produktivcode (erstellt 2026-12-10)
> **Abhaengigkeiten geprueft:** `prompts/done/009-ehrliche-desktop-ui-und-security-haertung.md` und `prompts/done/021-editor-performance-latenz-budget-und-grosse-dateien.md` liegen in `prompts/done/`.
> **Befund-Bezug:** `prompts/ANALYSE-2026-12.md` (Befund B4).

---

## 1. Verifizierter Ist-Zustand im Code (Audit-Ergebnis)

Die direkte Pruefung im aktuellen Repository-Stand ergab:

1. **Pure-Rust CRDT & WebSocket-Basis existieren (`crates/dc-collab`):**
   - `crates/dc-collab/src/crdt.rs`: Chunked RGA (`RgaDocument`) mit Lamport-`OpId`, idempotenter Delete/Undelete-Deduplizierung, kausalem Holdback-Buffer und per-Site `local_undo`/`local_redo`.
   - `crates/dc-collab/src/session.rs`: `CollabSessionHost` mit CSPRNG-Invite-Token (Constant-Time-Vergleich + TTL), expliziter Host-Freigabe, `ParticipantRole` und `CollabSecurityPolicy` (`is_file_allowed_for_collab`).
   - `crates/dc-collab/src/network.rs`: `CollabWsServer` & `CollabWsClient` ueber `tokio-tungstenite`.
2. **Kein Text-Sync in der IDE (B4 bestaetigt):**
   - `sendOps` liegt nach Prompt 024 in `apps/ide/src/app/core/backend/domains/collab-backend.ts:272` (`collab_send_ops` in `apps/ide/src-tauri/src/platform_wave4_commands.rs:836`) und wird **ausschliesslich** in `tauri-adapters-contract.spec.ts` aufgerufen.
   - `apps/ide/src-tauri/src/editor_commands.rs` hat keinerlei Kopplung zu `dc-collab`. Lokale Edits erzeugen keine CRDT-Ops; entfernte `CollabLiveEvent::Ops` werden in `CollabService.handleLiveEvent` ignoriert.
   - `RgaDocument::share_file` nutzt `local_insert_str`, wodurch der initiale Dateiinhalt faelschlicherweise auf dem Host-Undo-Stack landet.
3. **Transport nur Loopback & unverschluesselt (B4 bestaetigt):**
   - `TauriCollabBackend.startHost` sendet `bindAddr: null` (`collab-backend.ts:154`), was im Backend zu `127.0.0.1:0` wird (`platform_wave4_commands.rs:668-670`).
   - Kein LAN-Schnittstellen-Auswahlmodus, kein Relay-Dienst, kein E2EE (Klartext-JSON ueber `ws://`), keine TLS-Server/Pinning-Unterstuetzung.
4. **Presence-, Caret- & Follow-Luecken entdeckt:**
   - `CollabService.editorRemotePresences` uebergibt `colorToken: '--dc-collab-2'` statt `'var(--dc-collab-2)'` an `[style.--se-remote-color]`, filtert nicht nach aktiver Datei und unterstuetzt keine mehrzeiligen Remote-Selektionen (`selectionEndLine`).
   - `mapRustCollabEvent` verwirft `presence`- und `spotlight`-Payloads, sodass Remote-Carets und Follow-Modus auf dem Desktop nicht live aktualisiert werden.
5. **Rechte-, Ignore-, Terminal- & Agent-Luecken entdeckt:**
   - `.dccollabignore` wird nicht automatisch aus dem Workspace-Root geladen, nicht gegen Gast-Ueberschreibung geschuetzt und nicht mit kanonischem Symlink-Confinement (`resolve_confined_relative_path`) kombiniert.
   - Keine Host-autoritative Durchsetzung fuer Gast-Save, Gast-Rename, Gast-Suche, geteilte PTY-Terminals (Default Read-Only + per-Gast-Schreibrecht) oder geteilte Read-Only-Agent-Sitzungen (Prompt 015).
6. **Simulation auf Desktop bereits bereinigt (Prompt 009 verifiziert):**
   - `+ Simulate Guest` ist in `collab-panel.component.ts:163` und `collab.service.ts:357` auf dem Desktop bereits ausgeblendet/gesperrt; `CollabService` startet auf dem Desktop ohne Demo-Daten.

---

## 2. Geklaerte Eigentuemer-Entscheidung (Verbindlich)

| Nr. | Thema | Entscheidung |
|---|---|---|
| **E0 (Eigentuemer)** | **Oeffentliches Standard-Relay** | **ENTSCHIEDEN: KEIN oeffentliches Standard-Relay betreiben.** Dev Commander liefert ausschliesslich einen selbst hostbaren, gehaerteten Relay-Dienst im Repository (`crates/dc-collab-relay`, Binary `dc-collab-relay`) sowie eine frei konfigurierbare Relay-URL in den IDE-Settings (**Standard: leer `""`**, kein oeffentlicher Default). Die UI erklaert ehrlich, dass kein oeffentlicher Relay-Server betrieben wird und zeigt die Anleitung zum Selbst-Hosten bzw. Konfigurieren einer eigenen `wss://...`-Relay-URL. |

---

## 3. Architekturentscheidungen (E1 - E9)

### E1: Rust-to-Rust CRDT <-> Rope Kopplung (Zero-Overhead Fast-Path)
- **Prinzip:** Textsynchronisation lebt vollstaendig in Rust (`crates/dc-editor-core` <-> `crates/dc-collab` <-> `apps/ide/src-tauri/src/collab_bridge.rs`). TypeScript erhaelt und sendet **niemals** CRDT-Ops (`collab_send_ops` / `sendOps` wird vollstaendig entfernt).
- **Zero-Overhead bei inaktiver Session:** `CollabRuntimeRegistry` fuehrt ein lock-freies `active: AtomicBool` (`Ordering::Relaxed`). Bei `false` fuehren alle Editor-Commands (`editor_apply_edit`, `editor_undo`, `editor_redo`, `editor_set_caret`, `editor_save_file`, ...) exakt den bisherigen Codepfad ohne Locks, Allokationen oder zusaetzliche IPCs aus -> **0 Regression** bei `pnpm perf:gate` und `editor-performance.spec.ts` (<= 1.0 IPC/Taste, 0 Volltext-IPCs).
- **Lokale Edits -> CRDT-Ops (in Rust):**
  - `crates/dc-editor-core/src/collab_hooks.rs` (neu, <= 400 Zeilen) fuegt `RopeCharEdit { start_char, deleted_chars, inserted_text }` und `CollabRopePatch` hinzu.
  - `Document` zeichnet bei aktivem `collab_attached`-Flag (`bool`, default `false`) exakt die ausgefuehrten Char-Offset-Aenderungen auf (ohne Volltext-Diff).
  - Nach einer lokalen Mutation in `editor_commands.rs` (`editor_apply_edit`, `editor_apply_multi_edit`, `editor_cut_selection`, `editor_replace_matches`) uebergibt `collab_bridge` die `RopeCharEdit`s direkt an das gebundene `RgaDocument` (Host oder Guest), erzeugt `Vec<CrdtOp>` und versendet sie verschluesselt ueber den laufenden Transport-Task.
- **Entfernte CRDT-Ops -> Rope + inkrementeller Frame-Push (in Rust):**
  - `RgaDocument` erhaelt in einem neuen Modul `crates/dc-collab/src/delta.rs` die Methoden `apply_remote_with_deltas(&mut self, ops: &[CrdtOp]) -> Vec<RgaTextDelta>`, `local_undo_with_deltas` und `local_redo_with_deltas`.
  - Jeder sichtbare `Insert`-, `Delete`- und `Undelete`-Zustandsuebergang berechnet exakt seinen sichtbaren Char-Offset (Summe `visible_count` vorheriger Chunks + sichtbare Knoten im Ziel-Chunk) und liefert geordnete `RgaTextDelta`s (koalesziert zu kompakten `CollabRopePatch`es).
  - `EditorSession::apply_remote_collab_patches(&mut self, patches: &[CollabRopePatch])` wendet entfernte Patches direkt auf den `Rope` an:
    - **Ohne** Eintrag im lokalen `UndoStack`,
    - **Mit** Caret-/Selektions- und Dekorations-Transformation via `EditMap` / `EditDelta`,
    - **Mit** `DocumentMutationEvent`-Emission fuer inkrementellen LSP-Sync und inkrementellem Tree-sitter-Update.
  - Anschliessend rendert `collab_bridge` genau das sichtbare Fenster (`derived_hub.window_for(&buffer_id)`) als gebundenen `ViewportFrame` und pusht `EditorDerivedEvent::FrameUpdated { buffer_id, frame }` ueber den bereits existierenden `editor_subscribe_derived`-Channel direkt an `SuperEditorComponent` + plant debounced Background-Reparse (`schedule_derived_and_reparse`).
  - **Ergebnis:** 0 Volltext-IPCs, 0 Frontend-Polling, sofortige Live-Darstellung entfernter Tastenanschlaege.

### E2: Per-Site Lokales Undo / Redo
- Initiale Dateiinhalte beim Teilen (`RgaDocument::from_initial_text` / `seed_text`) nutzen Site-ID `0` und pushen **nicht** auf `undo_stack`, damit `Undo` niemals den Ausgangsbestand loescht.
- `RgaDocument` unterstuetzt zusammengesetzte lokale Batches (`LocalEditBatch::Compound { deleted, inserted }` fuer Replace-Edits) und 750-ms-/Wortgrenzen-Coalescing fuer natuerliches Tipp-Undo.
- Bei `editor_undo` / `editor_redo` auf einem Collab-gebundenen Buffer delegiert `editor_commands.rs` direkt an `collab_bridge::collab_undo` / `collab_redo`:
  1. `rga_doc.local_undo_with_deltas()` erzeugt `Delete`/`Undelete`-Ops ausschliesslich fuer eigene `OpId`s (`self.site_id`),
  2. wendet die resultierenden `RgaTextDelta`s auf den lokalen `EditorSession`-Rope an,
  3. sendet die Ops verschluesselt an alle Peers,
  4. gibt den neuen `ViewportFrame` in demselben IPC-Aufruf zurueck.
- Aenderungen anderer Teilnehmer bleiben auch bei verschachtelten Edits auf derselben Zeile 100% unberuehrt.

### E3: Remote-Carets, Mehrzeilen-Selektionen & Follow-Modus
- `EditorRemotePresence` (`packages/super-editor`) wird um `selectionEndLine?: number` erweitert.
- `editor-render.helper.ts` normalisiert `--dc-collab-*` zu `var(--dc-collab-*)` und rendert mehrzeilige Remote-Selektionen ueber alle sichtbaren Zeilen der Selektion (ausschliesslich bestehende `--dc-collab-1..8` Tokens aus `packages/ui-kit/styles/themes.css`, 0 hardcoded Farben).
- `editor_set_caret`, `editor_set_selections` und `editor_apply_edit` publizieren bei aktiver Collab-Session die lokale Caret-/Selektions-Presence direkt aus Rust (gedrosselt/dedupliziert, 0 zusaetzliche Frontend-IPCs).
- `CollabService` verarbeitet `presence`- und `spotlight`-Events live, filtert `editorRemotePresences` auf die aktive Datei und loest im Follow-Modus automatisch die Datei-/Zeilen-Navigation (inkl. Pause bei lokalem Edit/Scroll und Resume) aus.

### E4: Konsistente Datei-Lebenszyklen & Gast-Speichern ueber den Host
- Kanonischer Schluessel jeder geteilten Datei ist ihr Workspace-relativer POSIX-Pfad (`rel_path`).
- **Offene / ungespeicherte Buffer:** Beim Start einer Host-Session werden alle offenen, erlaubten `EditorSession`-Buffer im Workspace aus ihrem Live-Rope (inkl. `dirty`-Status) geteilt. Neu geoeffnete, geschlossene, gespeicherte oder umbenannte Dateien propagieren ueber `FileOpened`, `FileClosed`, `FileSaved`, `FileRenamed`.
- **Gast oeffnet Datei:** `collab_open_shared_file(rel_path)` fordert (falls noch nicht im CRDT-Cache) ueber `OpenFileRequest` den aktuellen Stand (Live-Rope falls auf Host offen, sonst confined Disk-Read via `spawn_blocking`) an und legt in `state.editors` einen Collab-gebundenen `EditorSession` an (`read_only = role == ReadOnly`).
- **Gast speichert ueber Host:** `editor_save_file` erkennt Collab-Gast-Buffer und sendet `RequestSave { request_id, file_path }` an den Host. Der Host prueft autoritativ:
  1. Teilnehmer zugelassen + `role == ReadWrite` + `permissions.can_edit == true`,
  2. Pfad ist NICHT `.dccollabignore`, passiert `CollabSecurityPolicy` + `resolve_confined_relative_path(&workspace_root, &rel_path)`,
  3. Host-Workspace ist Trusted (`require_trusted_workspace`).
  Danach schreibt der Host atomar per `save_rope_atomic` in `spawn_blocking`, aktualisiert Host-Buffer & LSP, sendet `SaveResult` & `FileSaved`.
- **Gast benennt Datei um:** `collab_rename_shared_file` -> `RequestRename` mit identischen Host-Checks fuer Quell- und Zielpfad.

### E5: Ende-zu-Ende-Verschluesselung (E2EE) & Invite-Link-Key-Handling (`crates/dc-collab/src/crypto.rs`)
- **Kryptografische Primitiven (bereits im Workspace-Lockfile via `ring 0.17`):**
  - **AEAD:** `ChaCha20-Poly1305` (RFC 8439, `ring::aead::CHACHA20_POLY1305`, 256-Bit-Key, 96-Bit-Nonce, 128-Bit-Tag).
  - **Key Derivation:** `HKDF-SHA256` (`ring::hkdf::HKDF_SHA256`), Salt = `"dc-collab-e2ee-v1:" || room_id`, getrennt abgeleitete per-Sender-Subkeys (`info = ["aead-key", sender_id]`) -> zwei Peers nutzen niemals denselben Keystream.
  - **Zufallszahlen:** OS CSPRNG (`ring::rand::SystemRandom` / `getrandom`) fuer 256-Bit `room_key`, 128-Bit `room_id`, 128-Bit `invite_token` und 32-Bit `epoch_id`.
- **Nonce & AAD:**
  - `nonce (12 Bytes) = epoch_id.to_be_bytes() (4B) || seq.to_be_bytes() (8B)` mit streng monoton steigendem `seq >= 1` (kein Wrap).
  - `AAD = "dc-collab-v1\0" || room_id || "\0" || sender_id || "\0" || target_id || "\0" || epoch_id || seq`.
  - Jede Manipulation an Ciphertext, Tag oder Header-Metadaten (Room-ID, Sender, Ziel, Epoch, Sequenz) fuehrt zum sofortigen AEAD-Fehler und harten Verwerfen des Frames.
- **Replay-Schutz (`ReplayWindow`):**
  - Pro `(sender_id, epoch_id)` wird ein 128-Bit-Sliding-Window + `highest_seq` gepflegt (mit Cap auf max. 64 getrackte Epochs pro Sender). Doppelte `seq`, `seq == 0` oder unterhalb des Fensters liegende `seq` werden hart verworfen.
- **Einladungslink-Format (Schluessel gelangt niemals ans Relay):**
  - Direct: `dc-collab://join?mode=direct&endpoint=<url>&room=<room_id>#t=<invite_token>&k=<b64url_room_key>[&certfp=<sha256_hex>]`
  - Relay: `dc-collab://join?mode=relay&relay=<wss_url>&room=<room_id>#t=<invite_token>&k=<b64url_room_key>[&certfp=<sha256_hex>]`
  - Das `#fragment` (`t`, `k`, optional `certfp`) wird gemaess RFC 3986 niemals ueber HTTP/WebSocket-URLs oder Relay-Registrierung uebertragen.

### E6: Verbindungsmodi, TLS & Selbst-hostbarer Relay-Dienst (`crates/dc-collab-relay`)
- **Verbindungsmodi (`CollabConnectionMode`):**
  - `Localhost`: Bindet `127.0.0.1:0` (nur dieser Rechner / lokale Tests), E2EE aktiv.
  - `Lan`: Explizite Auswahl einer lokalen Netzwerkschnittstelle (`collab_list_network_interfaces` via `#[cfg(unix)] libc::getifaddrs` / `#[cfg(windows)]` UDP-Route-Probe), optional automatisches ephemeres Ed25519-TLS (`wss://`) mit SHA-256-Cert-Pinning im Invite-Fragment (`certfp`), plus expliziter Firewall-Hinweis in der UI.
  - `Relay`: Verbindet Host & Gaeste ausgehend an die in den Settings konfigurierte `wss://`-Relay-URL (kein oeffentlicher Default; Start schlaegt ehrlich fehl, wenn leer).
- **TLS-Transport (`crates/dc-collab/src/tls.rs`):**
  - Nutzt die bereits im Workspace gelockten Crates `rustls 0.23` (`ring`-Provider), `tokio-rustls 0.26`, `rustls-pki-types 1.16` (inkl. nativem `PemObject` fuer PEM-Cert/Key-Dateien) und `webpki-roots`.
  - Client-Verifikation: Standardmaessig strikte WebPKI-Pruefung fuer `wss://`; optional explizite Custom-CA-PEM oder kryptografisches Constant-Time-SHA-256-Pinning (`certfp` aus Invite-Fragment) — niemals blindes Zertifikats-Ignorieren.
  - Reiner Rust-ASN.1-DER-Generator fuer ephemere Ed25519-Zertifikate (`ring::signature::Ed25519KeyPair`) fuer Zero-Config-LAN-TLS und deterministische TLS-Tests ohne externe Zusatz-Crates.
- **Selbst hostbarer Relay-Crate (`crates/dc-collab-relay`):**
  - Tauri-freie Library + Binary `dc-collab-relay` mit `README.md` (CLI-Flags, Env-Vars, TLS, Reverse-Proxy-Beispiele Caddy/Nginx, systemd/Docker-Beispiele).
  - Leitet **ausschliesslich** opake `EncryptedFrameEnvelope`s nach `room_id` weiter (keine Klartext-Einsicht, speichert keine Keys/Tokens).
  - Haertung: `max_frame_bytes` (Default 512 KiB), `max_rooms` (256), `max_clients_per_room` (16), `max_connections` (1024), Token-Bucket-Rate-Limit pro Verbindung (`120 msg/s`, Burst `240`), `idle_timeout_secs` (`300s`), optionales Pre-Shared `--auth-token`, natives TLS (`--tls-cert` / `--tls-key`).
  - Relay prueft verbindungsgebundene `sender_id`-Zuordnung (Gaeste koennen keine `host`-Routing-Frames faken); Host verifiziert unabhaengig per AEAD-Subkey + Replay-Window.

### E7: Host-Autoritative Rechte, `.dccollabignore`, Secret-Schutz & Geteiltes Terminal
- **Host-Autoritaet:** Alle Rollen- und Rechtepruefungen (`ReadOnly` vs `ReadWrite`, `can_edit`, `can_run_terminal`, `Host`-exklusive Agent-Freigaben) werden auf dem Host in Rust (`CollabSessionHost` + `CollabWsServer` + `collab_bridge`) vor jeder Ausfuehrung erzwungen.
- **Lueckenloses `.dccollabignore` & Confinement (`CollabPathGuard`):**
  - Laedt beim Host-Start automatisch `<workspace_root>/.dccollabignore` (falls vorhanden) + nicht-deaktivierbare Built-in-Secret-Regeln (`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `id_rsa*`, `id_ed25519*`, `.npmrc`, `.netrc`, `.pypirc`, `.dockercfg`, `http-client.private.env.json`, `.git/**`).
  - `.dccollabignore` selbst ist fuer Gaeste **immer schreibgeschuetzt** (kein Edit, Save oder Rename moeglich).
  - Kanonische Pfadpruefung ueber `dc_core::resolve_confined_relative_path`: Symlinks, die aus dem Workspace herausfuehren ODER auf eine intern ignorierte/geheime Datei zeigen (z. B. `src/link.ts -> ../.env` oder `src/link.ts -> .env`), werden blockiert.
  - Gilt einheitlich fuer Dateiinhalte, Dateilisten, Gast-Suche (zusaetzlich `redact_secrets_in_text`), Terminal-Ausgaben und Agent-Transkripte/-Diffs.
- **Geteiltes Terminal:**
  - Host teilt gezielt eine aktive PTY-Session (`collab_share_terminal`); Standard-Zugriff fuer alle Gaeste ist **Read-Only** (`can_run_terminal = false`).
  - PTY-Output-Chunks laufen vor Versand ueber `sanitize_collab_stream_output` (`dc_core::redact_secrets_in_text` + Maskierung sensibler Env-Zuweisungen wie `API_KEY=`, `PASSWORD=`, `TOKEN=`, `SECRET=`, `PRIVATE_KEY=`, `DATABASE_URL=`).
  - Host kann Schreibrecht explizit pro Gast und Sitzung gewaehren und sofort widerrufen (`collab_set_terminal_write`). `TerminalWrite` vom Gast wird auf dem Host nur ausgefuehrt, wenn `permissions.can_run_terminal == true`, die Terminal-ID freigegeben ist und der Host-Workspace Trusted ist.

### E8: Agenten in der Sitzung (Prompt 015 Read-Only Sharing)
- Host kann beliebige Prompt-015-Agent-Sitzungen (`MultiSessionStore` / `SessionHubRuntime`) fuer Gaeste lesend freigeben (`collab_share_agent_session`).
- Exportierter `CollabSharedAgentSession`-Snapshot enthaelt Metadaten, bereinigtes Transkript (Eintraege auf geblockte Pfade werden ersetzt; Texte laufen durch `redact_secrets_in_text`), bereinigte Diffs (geblockte Dateien vollstaendig entfernt; Hunks redacted) und rein informativen Pending-Approval-Status (`"Host approval required"`).
- Jeder Gast-Versuch, eine Agent-Aktion freizugeben, anzuwenden oder zu mergen (`CollabWireMessage::AgentApprovalAttempt`), wird auf dem Host bedingungslos mit `DcErrorCode::PermissionDenied` abgewiesen.

### E9: IPC-Vertraege, Modularitaet & Bundle-Budget
- `collab_send_ops` wird entfernt (inkl. Frontend `sendOps`, `lib.rs`, `command_manifest.rs`, `main-ide.toml`, `ipc-types.ts`).
- Alle Collab-Commands ziehen in ein neues, modulares `apps/ide/src-tauri/src/collab_commands.rs` + `apps/ide/src-tauri/src/collab_bridge.rs` um (je <= 1.000 Zeilen; `platform_wave4_commands.rs` schrumpft unter 700 Zeilen).
- Alle neuen Commands werden registriert in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` + `forbiddenInDetached`), `apps/ide/src-tauri/src/collab_trust_tests.rs` (direkte `mock_app()`-Restricted-Mode- und Local/Remote-Trust-Isolation-Tests) und `export_ipc_types.rs` (ueber `collab_ipc_ts_declarations` / `collab_ipc_golden_fixtures`).
- Kein Command akzeptiert `config_dir`.
- Frontend-UI: Alle neuen Collab-Teilkomponenten (`collab-session-setup.component.ts`, `collab-shared-views.component.ts`) werden ausschliesslich innerhalb des bereits `@defer`-geladenen `CollabPanelComponent` eingebunden -> 0 Bytes Zuwachs im IDE-Initial-Bundle (< 1,50 MB, 0 CSS-/Bundle-Budget-Warnungen ueber alle 5 Apps).
- Settings: `LanguagesAndToolsSettings.collabRelayUrl` (Default `""`) + kompakte `SettingsCollabSectionComponent` auf der Tools-Seite.

---

## 4. Neue & geaenderte Dateien (Dateigroessen-Plan <= 1.000 Zeilen)

| Bereich | Datei | Zweck |
|---|---|---|
| Relay Crate (neu) | `crates/dc-collab-relay/Cargo.toml`, `src/lib.rs`, `src/server.rs`, `src/main.rs`, `README.md` | Selbst hostbarer, gehaerteter E2EE-WebSocket-Relay-Dienst |
| Collab Crate | `crates/dc-collab/src/crypto.rs` (neu) | ChaCha20-Poly1305 AEAD, HKDF-SHA256, Replay-Window, Invite-URI-Parser |
| Collab Crate | `crates/dc-collab/src/tls.rs` (neu) | `rustls`/`tokio-rustls` Acceptor & Connector, WebPKI/CA/Pinning, ephemeres Ed25519-Cert |
| Collab Crate | `crates/dc-collab/src/interfaces.rs` (neu) | Cross-Platform Netzwerk-Schnittstellen-Erkennung (`#[cfg(unix)]` / `#[cfg(windows)]`) |
| Collab Crate | `crates/dc-collab/src/delta.rs` (neu) | Exakte `RgaDocument`-Deltas (`apply_remote_with_deltas`, `local_undo_with_deltas`, `local_redo_with_deltas`, Compound-Undo) |
| Collab Crate | `crates/dc-collab/src/security_guard.rs` (neu) | Kanonisches Confinement, Symlink-Schutz, `.dccollabignore`-Schreibschutz, Terminal-/Agent-Redaction |
| Collab Crate | `crates/dc-collab/src/protocol.rs` (neu) | Erweiterte Wire-/Live-DTOs (Dateilebenszyklus, Save/Rename/Search, Shared Terminal, Shared Agent Sessions, ConnectionMode) |
| Collab Crate | `crates/dc-collab/src/relay_transport.rs` (neu) | Host- & Guest-Transport ueber `dc-collab-relay` + TLS Direct-Transport + Reconnect-Catch-Up |
| Collab Crate Tests | `crates/dc-collab/tests/collab_prompt028_tests.rs` (neu) | 2/3-Engine-Fuzzing + Disconnect-Reconnect, Local-Undo, Host-RBAC, Symlink/Ignore-Schutz, E2EE+TLS-Relay-Integration |
| Editor Core | `crates/dc-editor-core/src/collab_hooks.rs` (neu) | `RopeCharEdit`, `CollabRopePatch`, `apply_remote_collab_patches` ohne Undo-Verschmutzung |
| Tauri Backend | `apps/ide/src-tauri/src/collab_bridge.rs` (neu) | Rust-to-Rust Kopplung `EditorSessionStore` <-> `CollabWsServer`/`CollabWsClient` <-> `EditorDerivedHub` <-> `PtyManager` <-> `SessionHubRuntime` |
| Tauri Backend | `apps/ide/src-tauri/src/collab_commands.rs` (neu) | Alle Tauri-Collab-Commands (ohne `collab_send_ops`), Trust-Guards, `ts-rs` Exporte & Fixtures |
| Tauri Backend Tests | `apps/ide/src-tauri/src/collab_trust_tests.rs` (neu) | Direkte `mock_app()` Restricted-Mode- & Local/Remote-Trust-Isolation-Tests |
| Frontend | `packages/super-editor/src/` (`editor-backend.models.ts`, `editor-intelligence.models.ts`, `editor-render.helper.ts`, `editor-viewport-sync.service.ts`) | `EditorDerivedEvent::frameUpdated`, mehrzeilige Remote-Selektionen, `--dc-collab-*` Normalisierung |
| Frontend | `packages/ide-workbench/src/collab/` (`collab.models.ts`, `collab.service.ts`, `collab-session-setup.component.ts`, `collab-shared-views.component.ts`, `collab-panel.component.ts`) | Verbindungsmodi, Invite-Link-Handling, Live-Presence/Follow, Shared Files/Terminal/Agents |
| Frontend | `packages/ide-workbench/src/settings/` (`settings.models.ts`, `settings-store.service.ts`, `pages/settings-collab-section.component.ts`, `pages/settings-workspace-pages.component.ts`) | `collabRelayUrl` Setting (Default leer) + ehrlicher Self-Hosting-Hinweis |
| Desktop E2E | `e2e/desktop/collab-live-sync.spec.ts` (neu) | Zwei echte Tauri-Desktop-Instanzen (Host A + Guest B): Live-Tippen, Remote-Caret, Guest-Save ueber Host, Host-ReadOnly-Block, `.dccollabignore`-Schutz |

---

## 5. Verifikationsplan

1. **Rust-Unit- & Integrationstests (`cargo test -p dc-collab -p dc-collab-relay -p dc-editor-core -p dev-commander-ide`):**
   - 2- und 3-Engine-Instanzen (`EditorSession` + `RgaDocument` gekoppelt!) mit Zufalls-Edits konvergieren (erweitertes CRDT-Property-/Fuzz-Testing), inkl. simuliertem Verbindungsabbruch & Nachlieferung.
   - Lokales Undo/Redo macht ausschliesslich eigene Edits rueckgaengig (niemals Partner-Edits).
   - Host-autoritative Durchsetzung: manipulierter `ReadOnly`-Gast scheitert beim Editieren, Speichern, Umbenennen, Terminal-Schreiben und bei Agent-Approvals.
   - `.dccollabignore` & Secret-Dateien (inkl. Symlinks, absoluter Pfade und `.dccollabignore`-Schreibversuche) werden in File-Sync, Suche, Terminal-Output und Agent-Transkripten/Diffs niemals geleakt.
   - E2EE + TLS Integrationstest ueber echtes `dc-collab-relay`: Relay-Inspektor sieht 0 Klartext; manipulierte Ciphertexte/AAD und wiederholte Sequenznummern (Replay) werden hart verworfen; `wss://` TLS-Handshake (inkl. Pinning) verifiziert.
   - Direkte `mock_app()`-Restricted-Mode-Tests fuer alle gefaehrlichen Collab-Commands + Local/Remote-Trust-Isolation.
2. **IPC-Typen & Vertraege:** `pnpm ipc:types:generate` (0 Diff), `pnpm ipc:check`, `ipc-contract-generated.spec.ts`, `tauri-adapters-contract.spec.ts`.
3. **Vollstaendiges Gate:** `pnpm check` (inkl. `boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `version:check`, `notices:check`, `release:scripts:test`, `format:check`, `lint`, `test`, `build:all`, `rust:fmt`, `rust:lint`, `rust:test`, `perf:gate`).
4. **Release-Compile-Check:** `cargo check -p dev-commander-ide --release && cargo check -p dc-collab-relay --release`.
5. **Echter Desktop-E2E-Nachweis (`pnpm test:e2e:desktop` OHNE `SKIP_BUILD`):**
   - `e2e/desktop/collab-live-sync.spec.ts` startet **zwei echte Tauri-2-Desktop-Instanzen** (Host A + Guest B), teilt eine Datei ueber echtes E2EE-WebSocket (und optional Relay), tippt in App A -> erscheint live in App B ohne Volltext-IPC, prueft sichtbares Remote-Caret, Guest-Save ueber Host, Host-seitiges ReadOnly-Blocking und `.dccollabignore`-Ausschluss.
   - Bestehende `e2e/desktop/editor-performance.spec.ts` bleibt vollstaendig gruen (1 IPC/Taste, 0 Volltext-IPCs).
