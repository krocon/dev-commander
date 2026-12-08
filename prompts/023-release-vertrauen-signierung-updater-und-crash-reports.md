# Prompt 023: Vertrauenswuerdiges Release - Signierung, Notarisierung, Auto-Updater, Crash-Reports

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/tauri-monorepo.md`, `prompts/ANALYSE-2026-12.md` (3.4).
> **Prioritaet:** P1 (P0 vor jeder oeffentlichen Verteilung)
> **Abhaengigkeiten:** `009`, `010`
> **Groesse:** M-L
> **Betroffene Bereiche:** `.github/workflows/release.yml`, `apps/*/src-tauri/tauri.conf.json`, `apps/ide/src-tauri`, `CHANGELOG.md`, Settings-UI.

---

## 1. Ist-Zustand (zuerst verifizieren)

- `release.yml` baut dmg (universal), msi + nsis, AppImage/deb/rpm fuer 5 Apps plus `dc`-CLI und `SHA256SUMS` und veroeffentlicht ein GitHub-Release.
- `signingIdentity: null` (`tauri.conf.json:54`), keine `APPLE_*`-Secrets, keine Entitlements-Datei trotz `hardenedRuntime: true`. Gatekeeper blockiert die App.
- Kein Authenticode, kein `tauri-plugin-updater`, kein Crash-Reporting, keine Linux-/Windows-arm64-Builds. Release-Notes sind das gesamte `CHANGELOG.md`. Das gebaute Bundle wird nie gestartet.
- Version steht auf `1.0.0`, obwohl mehrere Kernpfade defekt sind.

## 2. Ziel und Anforderungen

### A. Signierung (benoetigt Konten/Zertifikate des Eigentuemers)
- macOS: Developer-ID-Signierung, Notarisierung, Stapling; minimale Entitlements-Datei (nur was PTY, JIT-freie Webview, Netzwerk und Keychain brauchen).
- Windows: Authenticode (z. B. Cloud-Signierdienst), Zeitstempel.
- Linux: signierte Repos/Pakete optional; AppImage mit Signatur.
- Der Workflow laeuft ohne Secrets weiter (unsignierte Dev-Builds), bricht aber bei Release-Tags ohne Signatur ab.
- **Offene Entscheidung fuer den Eigentuemer** (im Design-Dokument als Frage, nicht annehmen): Apple-Developer-Konto, Windows-Zertifikat/Dienst, Update-Hosting.

### B. Auto-Updater
- `tauri-plugin-updater` mit signierten Update-Artefakten (eigener Schluessel, privater Teil nur als CI-Secret), Kanaele `stable` und `beta`.
- UI: Hinweis im Notification Center, Release-Notes-Ansicht, "spaeter", "jetzt neu starten"; nie Neustart mit ungespeicherten Aenderungen ohne Rueckfrage (Hot-Exit nutzen).
- Abschaltbar in Settings und per Richtlinie (Umgebungsvariable/Datei) fuer Firmenumgebungen.

### C. Crash- und Fehlerberichte
- Rust-Panic-Hook und Webview-Fehler landen im vorhandenen Error Logging Center und in einer lokalen Crash-Datei.
- Versand ausschliesslich nach Opt-in, mit Vorschau des Inhalts; Pfade und Code-Inhalte werden nicht mitgesendet. Ohne konfigurierten Endpunkt: "Bericht als Datei exportieren".
- Keine Nutzungs-Telemetrie ohne ausdrueckliches Opt-in; Datenschutzerklaerung im Repo.

### D. Pipeline
- Zusaetzliche Ziele: Linux arm64, Windows arm64.
- Bundle-Smoke-Test je Plattform (aus `010`).
- Release-Notes nur fuer die jeweilige Version aus `CHANGELOG.md` extrahieren.
- SBOM erzeugen, `cargo audit`/`pnpm audit` als Gate, `THIRD_PARTY_NOTICES.md` aktuell.
- Paketmanager-Manifeste vorbereiten (Homebrew Cask, winget, Flatpak/AUR optional).

### E. Ehrliche Versionierung
- Empfehlung: Version auf `0.x` zuruecksetzen oder die naechsten Releases klar als Beta kennzeichnen, bis P0-Prompts `009`-`014`, `018`, `020` abgenommen sind. Entscheidung beim Eigentuemer einholen.

## 3. Verifikation
- Signierter und notarisierter macOS-Build startet auf einem frischen System ohne Gatekeeper-Warnung (`spctl --assess`, `stapler validate` im Workflow).
- Updater-Test: Version N installiert, N+1 wird angeboten, Signaturpruefung schlaegt bei manipuliertem Artefakt fehl.
- `pnpm check` gruen; Doku (`README.md` Installationsabschnitt, `docs/architecture.md`) aktualisiert.
