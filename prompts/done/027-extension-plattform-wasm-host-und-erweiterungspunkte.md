# Prompt 027: Extension-Plattform - WASM-Host mit echter API und klare Erweiterungspunkte

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (3.3, Abschnitt 6).
> **Prioritaet:** P2
> **Abhaengigkeiten:** `009`, `014`, `019`, `020`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-ext`, `apps/ide/src-tauri/src/platform_wave4_commands.rs`, Plugins-/Marketplace-UI.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Open-VSX-Suche, Download, SHA-256 und sichere Entpackung sind echt (`platform_wave4_commands.rs:99-139`).
- Kein JS-Extension-Host, keine `vscode`-API: aus VSIX werden nur deklarative Beitraege (Themes, Snippets, Keybindings, Grammatiken) uebernommen (`crates/dc-ext/src/lib.rs:1`).
- Die wasmi-Sandbox ist echt, aber nur als Probe-Command erreichbar (`platform_wave4_commands.rs:176-240`); "Network fetch" protokolliert lediglich die URL (`wasm_runtime.rs:412`).
- `MarketplaceClient::default()` zeigt auf eine fiktive Registry (`marketplace.rs:385-429`).

## 2. Strategie (bewusste Entscheidung)

Kein Nachbau des VS-Code-Extension-Runtimes (Node-Host plus riesige API-Flaeche; nicht einholbar und ein Sicherheitsrisiko). Stattdessen offene Protokolle als Erweiterungspunkte plus ein kleiner, sandboxed WASM-Host:

| Bedarf | Erweiterungspunkt |
|---|---|
| Sprache | Sprachpaket: Grammatik, Queries, LSP-Eintrag (`019`) |
| Debugger | DAP-Adapter-Eintrag (`020`) |
| Test-Runner | Runner-Beschreibung (`025`) |
| KI-Werkzeuge | MCP-Server (`014`) |
| KI-Agent | ACP-Agent (`013`) |
| Aussehen | Themes, Icons, Keymaps, Snippets (vorhanden) |
| Eigene Logik | WASM-Extension (dieser Prompt) |

Die Marketplace-UI weist bei VSIX-Paketen mit Code klar aus, welche Teile uebernommen werden und welche nicht.

## 3. Ziel und Anforderungen

### A. Ein Manifest fuer alles
- `dc-extension.toml` (oder JSON) buendelt beliebige der obigen Beitraege; Installation, Aktivierung, Update, Deinstallation ueber eine Pipeline; Berechtigungen deklarativ und beim Installieren angezeigt.
- Workspace-Empfehlungen (`.dc/extensions.json`), Deaktivierung pro Projekt, kein Laden im Restricted Mode.

### B. WASM-Host produktiv
- Installierte Extensions werden tatsaechlich geladen (nicht nur per Probe-Command), mit Aktivierungsereignissen (Sprache, Kommando, Dateimuster).
- API v1 ueber das WebAssembly Component Model (WIT-Schnittstellen), klein gehalten: Kommandos registrieren, Statusleisten-Eintrag, Benachrichtigungen, Zugriff auf Dokumente (lesen, Edits vorschlagen), Diagnostics liefern, Completion/Hover/Code-Action-Provider, Sprachserver-/Adapter-Start konfigurieren (Binary-Download mit Pruefsumme), Slash-Kommandos und Kontext-Provider fuer den KI-Chat.
- Berechtigungen durchgesetzt in Rust: Dateisystem nur Workspace/Extension-Verzeichnis, Netzwerk nur deklarierte Hosts (echter Fetch statt Protokollzeile), Prozesse nur deklarierte Binaries; Zeit- und Speicherlimits; Absturz einer Extension beeintraechtigt die IDE nicht.
- Entwicklerweg: `dc ext new|build|test|publish` (vorhandene Authoring-CLI) erzeugt ein lauffaehiges Rust-Beispiel; Doku der API im Repo.

### C. Registry
- Fiktiven Default entfernen. Eigene Registry als statischer Index (z. B. Git-Repository mit Manifesten und Pruefsummen), konfigurierbare private Registries.
- Open VSX bleibt Quelle fuer deklarative Inhalte.

## 4. Verifikation
- Rust-Tests: Beispiel-Extension liefert Diagnostics und ein Kommando; Zugriff ausserhalb der Berechtigungen wird verweigert (Datei, Netzwerk, Prozess); Endlosschleife wird durch Limit beendet.
- Desktop-E2E: Extension installieren, Kommando erscheint in der Palette, deinstallieren.
- Zwei mitgelieferte Referenz-Extensions (ein Sprachpaket mit LSP-Download, eine Logik-Extension).
- `pnpm check` gruen; Doku aktualisiert.
