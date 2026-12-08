# Prompt 029: Internationalisierung (Deutsch), Settings-Sync und Umsteiger-Onboarding

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `prompts/ANALYSE-2026-12.md` (3.3).
> **Prioritaet:** P2
> **Abhaengigkeiten:** `024` (zerlegte Komponenten erleichtern die Text-Extraktion)
> **Groesse:** L
> **Betroffene Bereiche:** alle `packages/*` und `apps/*` (UI-Texte), `crates/dc-core` (Settings), `apps/ide/src-tauri/src/menu.rs`, Welcome Screen.

---

## 1. Ist-Zustand (zuerst verifizieren)

- Kein i18n: keine `$localize`- oder Uebersetzungs-Aufrufe; UI nur Englisch. Native Menues in `menu.rs` ebenfalls fest Englisch.
- Settings werden lokal ueber Rust gespeichert; kein Sync zwischen Geraeten.
- VS-Code-/WebStorm-Importer ist in Rust echt (`dc-ext/importer.rs`), im Browser-Pfad Beispieldaten (`extensions.service.ts:1599`).

## 2. Ziel und Anforderungen

### A. i18n-Infrastruktur
- Entscheidung im Design-Dokument: Laufzeit-Umschaltung ohne Neustart ist fuer eine Desktop-IDE vorzuziehen (Signal-basierter Uebersetzungsdienst mit ICU-Pluralformen) gegenueber Build-Zeit-`$localize` mit getrennten Bundles.
- Schluessel-basierte Kataloge pro Paket; Action-Catalog-Titel, Menues (inkl. nativer Menues in Rust), Dialoge, Tooltips, Statusleiste, Fehlermeldungen aus Rust (Fehlercode plus Parameter statt fertiger Saetze).
- Suche in Command Palette und Settings findet Eintraege in der aktiven Sprache **und** auf Englisch.
- Lint-Regel/Skript: keine neuen fest verdrahteten UI-Strings in Templates; fehlende Schluessel lassen `pnpm check` fehlschlagen.
- Datums-, Zahlen- und Groessenformatierung nach Locale.

### B. Sprachen
- Englisch (Quelle) und Deutsch vollstaendig. Deutsche Texte mit echten Umlauten (UI-Kataloge sind von der ASCII-Regel fuer Code/Config ausgenommen; in `AGENTS.md` klarstellen).
- Layout-Pruefung fuer laengere deutsche Texte in allen Themes (Toolbar, Tabs, Dialoge, schmale Sidebars).
- Sprachwahl in Settings und beim ersten Start (Vorgabe aus dem Betriebssystem).

### C. Settings-Sync
- Export/Import eines Profils als Datei (Settings, Keymap, Themes, Snippets, Extensions-Liste, KI-Provider ohne Secrets).
- Sync ueber ein vom Nutzer gewaehltes Git-Repository oder einen Ordner (z. B. Cloud-Laufwerk); Konfliktanzeige im vorhandenen Diff-Viewer. Kein eigener Cloud-Dienst.
- Secrets werden nie synchronisiert.

### D. Umsteiger-Onboarding
- Erststart-Assistent: Import aus VS Code, Cursor, JetBrains, Zed (Keymap, Theme, Settings, Snippets, MCP-Konfiguration, Regeln), Keymap-Vorwahl, KI-Einrichtung (Provider-Schluessel, lokales Modell, ACP-Agenten erkennen).
- Jeder Import zeigt vorher, was uebernommen wird und was nicht.

## 3. Verifikation
- Skript prueft Katalog-Vollstaendigkeit (EN/DE) und unbenutzte Schluessel.
- Vitest: Umschaltung zur Laufzeit aktualisiert Menues, Palette und offene Panels.
- Playwright: Screenshot-Durchlauf der Hauptansichten auf Deutsch bei 1024x768 ohne abgeschnittene Texte; AXE gruen.
- Rust-Tests: Profil-Export enthaelt keine Secrets; Import-Roundtrip.
- `pnpm check` gruen; Doku aktualisiert.
