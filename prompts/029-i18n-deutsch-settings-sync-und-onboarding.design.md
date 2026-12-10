# Prompt 029 - Design: Internationalisierung (Deutsch), Settings-Sync und Umsteiger-Onboarding

> **Prompt:** `prompts/029-i18n-deutsch-settings-sync-und-onboarding.md`
> **Abhaengigkeit geprueft:** `prompts/done/024-modularisierung-god-files-und-bundle-budget.md` (erledigt)
> **Status:** Design vor Produktivcode

---

## 1. Verifizierter Ist-Zustand im Code

Direkte Code-Pruefung vor der Umsetzung (Abgleich mit Abschnitt 1 des Prompts):

| Bereich | Verifizierter Stand | Relevante Dateien |
|---|---|---|
| Frontend i18n | Keine `$localize`-Aufrufe, kein Laufzeit-Uebersetzungsdienst; saemtliche UI-Texte in `packages/*` und `apps/*` fest Englisch. | `packages/ui-kit/src/`, `apps/ide/src/app/app.html`, `packages/ide-workbench/src/settings/` |
| Native OS-Menues | `APP_MENUS` (67 Eintraege) und macOS-App-Submenu fest Englisch; `menu::build_native_menu` kennt keine Locale und wird nur einmal beim Start aufgebaut. | `apps/ide/src-tauri/src/menu.rs`, `apps/ide/src-tauri/src/lib.rs` |
| Rust-Fehlermeldungen | `DcError` liefert `{ code: DcErrorCode, message: String, path: Option<String> }` ohne strukturierten `message_key` oder `params`; `describeBackendError()` gibt direkt den englischen `message`-Text aus. | `crates/dc-core/src/error.rs`, `apps/ide/src/app/workbench/services/workbench-helpers.ts` |
| Settings & Profile | `settings.json`, `ide_settings.json`, `keymap.json`, `workspace_layout.json`, `profiles.json` werden lokal unter `app_config_dir()` gespeichert. `crates/dc-core/src/profiles.rs` enthaelt ein Basis-`SettingsArchive` (Appearance, Keymap, Layout, Profile), aber keine Snippets, Extensions-Liste, KI-Provider-Metadaten, kein Secret-Stripping, keinen Ordner-/Git-Sync und keine Konfliktaufloesung. | `crates/dc-core/src/settings.rs`, `crates/dc-core/src/profiles.rs`, `apps/ide/src-tauri/src/commands/app_settings.rs` |
| Importer & Onboarding | `crates/dc-ext/src/importer.rs` (1.996 Zeilen, Cap 1.997) unterstuetzt VS-Code-Themes/Snippets/Keybindings/Launch/Tasks und WebStorm-Live-Templates, aber weder **Cursor** noch **Zed** noch vollstaendigen **JetBrains**-Import (Settings/Keymap/Theme), keine MCP-/Regel-Importe und keine ehrliche Vorschau „uebernommen vs. nicht uebernommen“. `extensions.service.ts` enthaelt im Browser-Pfad noch Beispiel-Eintraege. Ein Erststart-Assistent fehlt vollstaendig. | `crates/dc-ext/src/importer.rs`, `packages/ide-workbench/src/extensions/extensions.service.ts` |
| Bundle-Budget (Baseline) | `apps/ide` Initial-Total: **1,47 MB** raw (`main.js` 1,37 MB + `styles.css` 91,79 kB; Budget `maximumWarning: 1.48 MB`, `maximumError: 1.50 MB`). Verbleibender Spielraum im Initial-Bundle: **~10 kB**! | `apps/ide/angular.json` |

---

## 2. Architekturentscheidungen

### E1: Laufzeit-i18n (`I18nService` + Signals) statt Build-Zeit-`$localize`

- **Entscheidung:** Signal-basierter Laufzeit-Uebersetzungsdienst (`I18nService` + `DcTranslatePipe` `dcT`) in `@dev-commander/ui-kit`, statt Angular Build-Zeit-`$localize` mit getrennten Sprach-Bundles.
- **Begruendung:**
  1. **Sofortige Live-Umschaltung ohne Neustart:** Eine Desktop-IDE darf beim Wechsel zwischen Englisch und Deutsch weder das Fenster neu laden noch offene Buffer, Terminal-PTY-Sitzungen, Debug-Sitzungen oder laufende Agenten abbrechen.
  2. **Zweisprachige Suche:** Command Palette (`CommandPaletteComponent`) und Settings-Suche (`filterSettingsTree` + `SettingsDialogComponent`) muessen Eintraege gleichzeitig in der aktiven Sprache **und** auf Englisch finden (z. B. findet „Schrift“ und „Font“ oder „Einstellungen“ und „Settings“ stets den richtigen Eintrag). Mit Build-Zeit-`$localize` fehlt die englische Quelle zur Laufzeit.
  3. **Einzelnes Desktop-Binary:** Tauri buendelt genau ein Frontend-Asset-Verzeichnis; getrennte Sprach-Builds wuerden die App-Groesse vervielfachen.
  4. **ICU-Pluralformen & Locale-Formatierung:** Ein schlanker, abhaengigkeitsfreier ICU-Formatter (`{name}` + `{count, plural, =0 {...} one {...} other {...}}` inkl. `#`-Ersetzung und `Intl.PluralRules`) plus `Intl.DateTimeFormat`, `Intl.NumberFormat`, `Intl.RelativeTimeFormat` und Locale-formatierte Dateigroessen (`formatBytes`) deckt Englisch und Deutsch vollstaendig und praezise ab.

### E2: Katalog-Architektur & Lazy-Loading fuers 1,48-MB-Initial-Bundle-Budget

Da `apps/ide` bereits bei **1,47 MB** Initial-Total (Budget-Warnung ab `1,48 MB`, Fehler ab `1,50 MB`) steht, duerfen Sprachkataloge und neue Feature-UIs das Initial-Bundle praktisch nicht vergroessern:

1. **`I18nService` + ICU-Parser + `DcTranslatePipe` in `packages/ui-kit/src/i18n/`:** Kompakt (< 4 kB minifiziert), keine statischen Katalog-Imports!
2. **Dynamisches Lazy-Loading der Sprachkataloge (`import()`):**
   - Kataloge sind pro Bereich modular unter `packages/ui-kit/src/i18n/catalogs/` organisiert (`core`, `actions`, `settings`, `workbench`, `panels`, `onboarding`, `errors` — jeweils `< 500` Zeilen) und werden ueber genau zwei dynamische Einstiegspunkte gebuendelt:
     - `() => import('./catalogs/en')` (englischer Gesamtkatalog — eigener Lazy-Chunk, 0 Bytes in `main.js`)
     - `() => import('./catalogs/de')` (deutscher Gesamtkatalog — eigener Lazy-Chunk, wird nur geladen, wenn `de` aktiv ist oder gewaehlt wird!)
   - In `appConfig` (`apps/ide/src/app/app.config.ts`) und den 4 Standalone-Apps laedt `provideAppInitializer(() => inject(I18nService).init())` den aktiven Sprachkatalog (plus den englischen Fallback-/Suchkatalog) **vor dem ersten Render** — dadurch entstehen **0 ms FOUC** und **0 Bytes Katalogdaten im Initial-Bundle (`main.js`)**.
   - In Vitest (`apps/ide/src/test-setup.ts`) wird der `en`-Katalog einmalig synchron ueber `registerSyncLocaleCatalog('en', EN_CATALOG)` registriert, sodass alle bestehenden synchronen Unit-Tests ohne Anpassung gruen bleiben.
3. **Neue UI-Komponenten konsequent lazy (`@defer`) & neue Subpath-Exports:**
   - `@dev-commander/ide-workbench/onboarding` (`OnboardingWizardComponent` als natives `<dialog>` nach Modern Web Guidance) — in `WorkbenchModalsHostComponent` hinter `@defer (when wb.onboardingOpen())`.
   - `SettingsSyncPageComponent` lebt innerhalb des bereits per `@defer` lazy geladenen `SettingsDialogComponent` (`@dev-commander/ide-workbench/settings`).
   - Neue Services/Backends (`SettingsSyncService`, `OnboardingService`, `TauriSyncOnboardingBackend`) werden ueber `createLazyBackendProxy` bzw. dynamische `import()`-Aufrufe geladen.
4. **Live `<html lang>`-Synchronisation:** `I18nService` setzt bei jedem Sprachwechsel synchron `document.documentElement.lang = 'en' | 'de'` (WCAG 3.1.1) und ruft im Desktop-Pfad `i18n_set_native_menu_locale` auf, um das native OS-Menue sofort zu aktualisieren.

### E3: Strukturierte Rust-Fehlercode-Lokalisierung (`DcError`)

- `crates/dc-core/src/error.rs` erweitert `DcError` abwaertskompatibel um:
  - `#[serde(default, skip_serializing_if = "Option::is_none")] pub message_key: Option<String>`
  - `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub params: BTreeMap<String, String>`
- Bestehende Felder (`code`, `message`, `path`) bleiben unveraendert, sodass alle bisherigen Aufrufer und Tests kompatibel bleiben.
- Neue Konstruktoren `DcError::localized(code, key, params, fallback)` und `.with_i18n(key, params)` bestuecken zentrale Nutzer-Fehler (`errors.restrictedMode`, `errors.fileNotFound`, `errors.permissionDenied`, `errors.invalidPath`, `errors.ioError`, `errors.syncConflict`, `errors.syncInvalidRemote`, `errors.syncInvalidBranch`, `errors.syncSecretDetected`, `errors.onboardingSourceNotFound`, `errors.onboardingUnsupportedFormat`, u. a.).
- Im Frontend uebersetzt `I18nService.formatBackendError(err)` zuerst ueber `err.messageKey` + `err.params` (inkl. `path`), faellt sonst auf `errors.code.<err.code>` bzw. `err.message` zurueck. `describeBackendError()` delegiert daran, behaelt aber stabile Restricted-Mode-Erkennung ueber `code === 'permissionDenied'` / `messageKey === 'errors.restrictedMode'` / Textmuster bei.

### E4: Native OS-Menue-Lokalisierung (`apps/ide/src-tauri/src/menu.rs`)

- `MenuLocale` (`En`, `De`, geparst aus `"en" | "de"`).
- Vollstaendige zweisprachige Tabelle fuer alle 12 Top-Level-Menues (`File`/`Datei`, `Edit`/`Bearbeiten`, `View`/`Ansicht`, `Navigate`/`Navigieren`, `Code`/`Quelltext`, `Refactor`/`Refaktorisieren`, `Build`/`Erstellen`, `Run`/`Ausführen`, `Tools`/`Werkzeuge`, `Git`/`Git`, `Window`/`Fenster`, `Help`/`Hilfe`), alle macOS-App-Menuepunkte (`Über Dev Commander`, `Einstellungen...`, `Dienste`, `Dev Commander ausblenden`, `Andere ausblenden`, `Alle einblenden`, `Dev Commander beenden`), native Clipboard-Eintraege (`Ausschneiden`, `Kopieren`, `Einfügen`, `Alles auswählen`) sowie alle Menue-Items inkl. neuem `file.settingsSync` und `help.onboarding` (echte deutsche Umlaute!).
- Beim App-Start liest `lib.rs` `AppearanceSettings.locale` (bei `"auto"` -> `dc_core::detect_system_locale()`) und baut das initiale Menue in dieser Sprache.
- Zur Laufzeit baut `i18n_set_native_menu_locale(locale, app)` das Menue neu auf und ersetzt es ueber `app.set_menu(menu)` live ohne Neustart.

### E5: Text-Hygiene-Ausnahme fuer UI-Kataloge (`AGENTS.md`)

- Deutsche UI-Uebersetzungen verwenden echte Umlaute und Eszett (`ä`, `ö`, `ü`, `ß`, `Ä`, `Ö`, `Ü`).
- `AGENTS.md` (Abschnitt 3.7 Text Hygiene) wird explizit ergaenzt: Die ASCII-Regel gilt fuer Quellcode-Bezeichner, Konfigurationsdateien und technische Markdown-Dokumentation; **UI-Uebersetzungskataloge (`packages/ui-kit/src/i18n/catalogs/*`, lokalisierte native Menue-Tabellen in `menu.rs`) sind davon ausdruecklich ausgenommen** und nutzen korrekte Landessprache inkl. echter Umlaute.

### E6: Settings-Sync & Secret-Stripping-Sicherheitsdesign

Neues Tauri-freies Modul `crates/dc-core/src/settings_sync.rs` (plus `crates/dc-core/src/settings_sync_secrets.rs` zur strikten Einhaltung von `< 1.000` Zeilen pro Datei):

1. **Inhalt des Profil-Bundles (`SyncProfileBundle`, Schema v2):**
   - `version`: `2`, `exportedAtMs`, `deviceLabel`, `locale`
   - `appearance`: `AppearanceSettings` (inkl. Themes, Zoom, Schrift, Locale)
   - `keymap`: `KeymapConfig` (aktives Profil + Shortcut-Overrides)
   - `ideSettingsDoc`: bereinigter JSON-Baum von `ide_settings.json` (Editor-, Tab-, Code-Completion-, VCS-, Verzeichnis-, Build-, Sprach- & Tool-Einstellungen — ohne Relay-Tokens oder Secrets)
   - `codeCompletion`: `CodeCompletionSettings`
   - `profiles`: `ProfileStoreState` (Themes, Profile, Layout-Presets)
   - `snippets`: `Vec<SyncedSnippetEntry>` aus `live_templates.json`
   - `extensions`: `Vec<SyncedExtensionEntry>` (Extension-IDs + `enabledByProfile`/`disabledByProfile`, niemals Tokens/Credentials)
   - `aiProviders`: `Vec<SyncedAiProviderEntry>` (nur sichere Metadaten: `id`, `kind`, `displayName`, `baseUrl`, `defaultModel`, `enabled`, `temperature`, `maxTokens`, `promptCaching`, `thinking` — **niemals** `apiKey`, `apiKeyEnvVar`-Werte, `secretAccount`, `oauthToken`, `headers`, `bearerToken`)
   - `audit`: `SyncSecretStripReport { strippedCount, strippedPaths }` fuer transparente Anzeige im UI.
2. **Defense-in-Depth Secret-Stripping (`settings_sync_secrets.rs`):**
   - **Schicht 1 (Typed Allowlist):** Beim Sammeln aus `ai_providers.json`, `extensions-state.json`, `settings.json`, `ide_settings.json` werden sensible Felder gar nicht erst gelesen oder uebernommen. Dateien wie `trust.json`, `crash-reports/`, `chat-history/`, `*.pem`, `*.key`, `credentials*`, `oauth*` werden komplett ausgeschlossen.
   - **Schicht 2 (Rekursiver JSON-Schluessel-Filter):** Jeder Objekt-Schluessel, dessen normalisierter Name ein Secret-Muster enthaelt (`apikey`, `api_key`, `token`, `secret`, `password`, `passwd`, `pwd`, `passphrase`, `privatekey`, `private_key`, `authtoken`, `auth_token`, `relayauthtoken`, `accesstoken`, `refreshtoken`, `clientsecret`, `oauth`, `credential`, `keychain`, `keyring`, `cookie`, `authorization`, `bearer`, `sshkey`, `pem`, `certkey`, `dbpassword`, `connectionstring`), wird rekursiv entfernt.
   - **Schicht 3 (Wert-Inhalts-Scanner):** Jeder verbleibende String-Wert wird zusaetzlich gegen `dc_core::security::scan_text_for_secrets` und erweiterte Secret-Heuristiken (`sk-`, `sk-ant-`, `ghp_`, `github_pat_`, `AKIA`, `AIza`, `xox[baprs]-`, `eyJ...` JWTs, `-----BEGIN ... PRIVATE KEY-----`, URI-Credentials `scheme://user:pass@host`, `Bearer ...`) geprueft und bei Treffer entfernt.
   - **Schicht 4 (Post-Serialize-Verifikation):** Vor jedem Datei-Export und jedem `git commit` wird das serialisierte JSON erneut geprueft; sollte noch ein Secret-Muster vorhanden sein, bricht der Vorgang fail-closed mit `errors.syncSecretDetected` ab.
3. **Sync-Backends (ohne eigenen Cloud-Dienst):**
   - **Datei-Export / -Import:** Atomares Schreiben (`atomic_write_bytes`) bzw. Lesen mit Vorher-Vorschau (`SyncImportPreview`) und verlustfreiem Roundtrip.
   - **Ordner-Sync (lokaler Ordner / Cloud-Laufwerk):** Zieldatei `<sync_folder>/dev-commander-profile.json` mit `resolve_confined_path`, atomarem Schreiben und 3-Wege-Hash-Vergleich (`localHash`, `remoteHash`, `baseHash`).
   - **Git-Repository-Sync:** Isolierter Klon unter `<app_config_dir>/settings-sync-git/` (beruehrt niemals das Nutzer-Workspace).
     - Strikt gehaertete Git-Aufrufe: `LC_ALL=C`, `GIT_TERMINAL_PROMPT=0`, `-c core.hooksPath=/dev/null`, `-c protocol.ext.allow=never`, `--`-Trennung fuer alle Referenzen/Pfade.
     - Validierung der Remote-URL: erlaubt `https://`, `ssh://`, SCP-Syntax `git@host:org/repo.git` sowie lokale Verzeichnispfade (z. B. lokales Bare-Repo auf NAS/USB/Test), blockiert `-`-Prefix (Option-Injection), Steuerzeichen (`\0`/`\r`/`\n`), `http://`, `ext::`, `fd::`.
     - Validierung des Branch-Namens: nur `[A-Za-z0-9._/-]`, kein fuehrendes `-`, kein `..`, kein `@{`, kein trailing `.lock`.
   - **Konflikterkennung & Diff-Viewer-Integration:**
     - Wenn lokal UND remote seit `lastBaseSnapshot` divergieren, liefert `settings_sync_run` `status: "conflict"` zusammen mit `localJson`, `remoteJson`, `baseJson` und `changedSections`.
     - Im Frontend oeffnet ein Klick auf „Konflikt im Diff-Viewer prüfen“ direkt das bestehende `<dc-file-compare>` mit `Local` vs. `Remote` (und `Base` fuer 3-Wege-Ansicht) sowie Aktionen „Lokal übernehmen“, „Remote übernehmen“ oder „Zusammengeführte Version anwenden“ (`settings_sync_resolve_conflict`).

### E7: Umsteiger-Onboarding-Architektur (Erststart-Assistent)

Neues Tauri-freies Modul `crates/dc-ext/src/onboarding_importer.rs` (haelt `importer.rs` unveraendert unter Cap 1.997):

1. **Unterstuetzte Quell-Editoren & echte Erkennung:**
   - **VS Code** (`Code/User`: `settings.json`, `keybindings.json`, `snippets/*.json`, `mcp.json`, Workspace `.vscode/`)
   - **Cursor** (`Cursor/User`: `settings.json`, `keybindings.json`, `snippets/*.json`, `~/.cursor/mcp.json`, `.cursorrules`, `.cursor/rules/*`)
   - **JetBrains (WebStorm / IntelliJ IDEA)** (`JetBrains/{WebStorm*,IntelliJIdea*}`: `options/editor.xml`, `options/laf.xml`, `options/colors.scheme.xml`, `keymaps/*.xml`, `templates/*.xml`)
   - **Zed** (`zed`: `settings.json`, `keymap.json`, `snippets/*.json`, `themes/*.json`, `context_servers` -> MCP)
   - Keine Fake-/Demo-Daten im Desktop-Pfad: Nicht installierte Editoren erscheinen ehrlich als „Nicht gefunden / Not detected“ (mit optionaler manueller Ordnerauswahl).
2. **Ehrliche Vorher-Vorschau (`OnboardingImportPreview`):**
   - **`willImport`:** Konkrete Eintraege je Kategorie (`settings`, `theme`, `keymap`, `snippets`, `mcp`, `rules`) mit Anzahl, Beschreibung, Zielfeld und Auswahl-Checkbox.
   - **`willNotImport`:** Explizite, ehrliche Aufzaehlung nicht uebernommener Anteile mit Begruendung (z. B. Node/JS-Extensions aus VS Code/Cursor nicht kompatibel mit WASM-Sandbox; erkannte API-Keys/Tokens/Secrets in `settings.json` oder `mcp.json` werden strikt uebersprungen; nicht abgebildete Drittanbieter-Einstellungen).
3. **5-Schritte-Assistent (`OnboardingWizardComponent`, natives `<dialog>` nach Modern Web Guidance):**
   - Schritt 1: **Sprache** (`en` / `de`, vorbelegt aus OS-Locale, sofortige Live-Umschaltung des gesamten Assistenten & der IDE!).
   - Schritt 2: **Editor-Import** (VS Code, Cursor, JetBrains, Zed) mit manueller Pfadwahl + ehrlicher 2-Spalten-Vorschau „Wird übernommen“ vs. „Wird nicht übernommen“.
   - Schritt 3: **Keymap-Vorwahl** (`WebStorm / IntelliJ`, `VS Code`, `Dev Commander Standard`).
   - Schritt 4: **KI-Einrichtung**: Erkennung lokaler Modelle (Ollama `127.0.0.1:11434`, LM Studio `127.0.0.1:1234` mit kurzem Timeout), Erkennung installierter ACP-Agenten (`013`: Claude Code, Codex, Gemini CLI, OpenCode, Goose, Copilot CLI), optionale Provider-API-Key-Eingabe (strikt lokal im OS-Keychain ueber `OsKeyringStore`, Hinweis „Wird niemals synchronisiert“).
   - Schritt 5: **Zusammenfassung & Abschliessen**.
   - Jederzeit erneut oeffenbar ueber Welcome Screen, `Hilfe > Einrichtungsassistent...` (`help.onboarding`), `Einstellungen > Erscheinungsbild` und Command Palette.

---

## 3. IPC-Vertraege, Rechte & Workspace-Trust

Alle neuen Commands liegen in `apps/ide/src-tauri/src/sync_onboarding_commands.rs` (0 `config_dir`-Parameter, alle blockierenden FS-/Git-/HTTP-Aufrufe in `tokio::task::spawn_blocking`, 0 `MutexGuard` ueber `.await`), registriert in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` + `forbiddenInDetached`), `export_ipc_types.rs` (`ts-rs`) und getestet in `sync_onboarding_trust_tests.rs`:

| Command | Trust-Guard (`DANGEROUS_COMMANDS`) | Beschreibung |
|---|---|---|
| `i18n_detect_os_locale` | Read-only (nein) | Liefert erkannte OS-Locale (`"en"` oder `"de"`) |
| `i18n_set_native_menu_locale` | UI-Menue (nein) | Baut das native OS-Menue live in `en` oder `de` neu auf |
| `settings_sync_get_config` | Read-only (nein) | Laedt Sync-Konfiguration & Status aus `app_config_dir()` |
| `settings_sync_save_config` | **Ja** (`require_trusted_workspace_or_active`) | Validiert und speichert Sync-Modus/Ordner/Git-URL/Branch |
| `settings_sync_export_profile_json` | Read-only (nein) | Erzeugt bereinigtes `SyncProfileBundle`-JSON (0 Secrets) + Audit-Bericht |
| `settings_sync_export_profile_file` | **Ja** (`require_trusted_workspace_or_active`) | Exportiert bereinigtes Profil atomar in eine Datei |
| `settings_sync_preview_import_json` | Read-only (nein) | Analysiert Import-JSON und liefert geaenderte Sektionen + gestrippte Secrets |
| `settings_sync_import_profile_json` | **Ja** (`require_trusted_workspace_or_active`) | Importiert bereinigtes Profil-JSON in `app_config_dir()` |
| `settings_sync_import_profile_file` | **Ja** (`require_trusted_workspace_or_active`) | Liest Profil-Datei, strippt Secrets und importiert |
| `settings_sync_run` | **Ja** (`require_trusted_workspace_or_active`) | Fuehrt Ordner- oder Git-Sync inkl. Konflikterkennung aus |
| `settings_sync_resolve_conflict` | **Ja** (`require_trusted_workspace_or_active`) | Loest Sync-Konflikt (`useLocal` / `useRemote` / `useMerged`) auf |
| `onboarding_get_state` | Read-only (nein) | Liefert OS-Locale, Completion-Flag, erkannte Editoren, lokale Modelle, ACP-Agenten, Provider-Key-Status |
| `onboarding_complete` | App-Praeferenz (nein) | Speichert Sprache, Keymap-Vorwahl und `onboardingCompleted = true` |
| `onboarding_preview_editor_import` | Read-only (nein) | Scannt gewaehlten Quell-Editor (oder eigenen Ordner) -> `willImport` / `willNotImport` |
| `onboarding_apply_editor_import` | **Ja** (`require_trusted_workspace_or_active`) | Wendet ausgewaehlte Import-Kategorien auf `app_config_dir()` an |
| `onboarding_save_provider_key` | **Ja** (`require_trusted_workspace_or_active`) | Speichert Provider-API-Key strikt lokal im OS-Keychain (nie synchronisiert) |

Alle 16 Commands stehen in `forbiddenInDetached` (kein Zugriff aus abgetrennten Editor-Fenstern).

---

## 4. Lint-Check (`scripts/check-i18n.mjs`)

Eingebunden in `pnpm check` (`"i18n:check": "node scripts/check-i18n.mjs"`):
1. **Katalog-Vollstaendigkeit:** Jeder Schluessel in `en` existiert in `de` und umgekehrt; kein leerer/Whitespace-Wert.
2. **Placeholder- & ICU-Paritaet:** Exakte Uebereinstimmung aller `{param}`-Platzhalter und gueltige ICU-Plural-Syntax (`{var, plural, ... other {...}}`) zwischen `en` und `de`.
3. **Unbenutzte Schluessel:** Jeder Schluessel im Katalog muss entweder direkt im Quellcode referenziert sein oder einem dokumentierten dynamischen Praefix entsprechen (`action.`, `menu.cat.`, `settings.tree.`, `errors.`, `tool.`, `onboarding.ide.`).
4. **Template-String-Pruefung:** Prueft Templates auf fest verdrahtete UI-Strings. Alle lokalisierten Dateien (UI-Kit, IDE-Shell, Welcome Screen, Settings-Dialog/-Appearance/-Sync, Onboarding-Assistent) und **jede neue Template-Datei** haben Cap `0`; bestehende sekundäre Alt-Panels werden in `scripts/i18n-template-allowlist.json` eingefroren, sodass neue hartkodierte Strings sofort `pnpm check` fehlschlagen lassen.

---

## 5. Layout-Haertung fuer Deutsch (1024x768)

Deutsche UI-Beschriftungen sind typischerweise 20–35 % laenger als englische. Konkrete CSS-Haertungen (ausschliesslich mit bestehenden `--dc-*`-Tokens, nach Modern Web Guidance `single-line-overflow`):
- Toolbar, Statusleiste, Bottom-Tabs, Editor-Tabs und Stripe-Labels erhalten konsistent `min-inline-size: 0` auf Flex/Grid-Containern sowie `overflow: hidden; text-overflow: ellipsis; white-space: nowrap` auf einzeiligen Labels (voller Text bleibt im DOM fuer Screenreader/Suche).
- Toolbar `@container workbench-toolbar` blendet `.tb-btn-label` bereits bei `<= 1260px` aus (bei 1024 px also kompakt nur Icons + volle `aria-label`/Tooltips).
- Settings-Dialog (`min(calc(94vw / var(--dc-ui-zoom, 1)), 960px)`), Onboarding-`<dialog>`, Welcome-Card und schmale Sidebars nutzen `flex-wrap: wrap` bzw. `grid-template-columns: minmax(0, ...)` fuer Button-Leisten und Formularzeilen, damit bei **1024x768** auf Deutsch 0 horizontale Ueberlaeufe (`scrollWidth <= clientWidth`) und 0 abgeschnittene Bedienelemente entstehen.

---

## 6. Test- & Verifikationsplan

1. **Rust-Tests (`pnpm rust:test`):**
   - `dc-core`: `DcError` i18n-Serialisierung, `detect_system_locale`, `settings_sync` (0 Secrets ueber alle Secret-Arten: API-Keys, OAuth, Passwoerter, Relay-Tokens, DB-Passwoerter, Keychain, SSH-Passphrases, PEM-Keys, URI-Creds, JWTs; verlustfreier Export/Import-Roundtrip; Ordner-Sync Push/Pull/Conflict/Resolve; echter Git-Sync gegen lokales Bare-Git-Repo in `TempDir` inkl. Konflikt, `UseLocal`/`UseRemote`/`UseMerged` und Option-Injection-Abwehr).
   - `dc-ext`: `onboarding_importer` gegen echte Fixture-Verzeichnisse in `TempDir` fuer **VS Code**, **Cursor**, **JetBrains** und **Zed** (Vorschau `willImport` + `willNotImport` inkl. Secret-/JS-Extension-Ausschluss + realer Import-Roundtrip fuer Keymap, Theme, Settings, Snippets, MCP, Rules).
   - `dev-commander-ide`: `menu.rs` EN/DE-Vollstaendigkeit & Eindeutigkeit; `sync_onboarding_trust_tests.rs` direkte `mock_app()`-Tests fuer alle gefaehrlichen Commands (Restricted Mode, kein Workspace, Local/Remote-Trust-Isolation).
2. **Statische Checks (`pnpm check`):**
   - `pnpm i18n:check`, `pnpm ipc:types:generate` (0 Diff), `pnpm ipc:check`, `pnpm boundaries:check` (<= 142 Allowlist, 0 neue Dateien > 1.000 Zeilen), `pnpm notices:check`, `pnpm lint`, `pnpm format:check`, `pnpm build:all` (`apps/ide` < 1,50 MB & 0 Warnungen ueber alle 5 Apps), `pnpm rust:fmt`, `pnpm rust:lint`, `pnpm perf:gate`, `cargo check -p dev-commander-ide --release`.
3. **Vitest (`pnpm test`):**
   - `i18n-sync-onboarding-prompt029.spec.ts`: Live-Umschaltung EN <-> DE aktualisiert Menueleiste, Command Palette (zweisprachige Suche DE + EN!), Settings-Suche (DE + EN!), offene Panels, ICU-Pluralformen (`=0`, `one`, `other`), `Intl`-Datums-/Zahlen-/Dateigroessenformatierung, strukturierte `DcError`-Lokalisierung, Settings-Sync-Konflikt-UI und Onboarding-Assistent.
4. **Playwright (Browser 1024x768 + AXE & Real Desktop E2E):**
   - `e2e/i18n-german-layout-a11y.spec.ts` (Projekt `web`): Durchlauf der Hauptansichten (Welcome Screen, Editor + Sidebar + Bottom Dock, Command Palette, Settings + Settings Sync, Onboarding-Assistent) auf **Deutsch bei 1024x768** mit Screenshots im temporaeren Test-Artefakt-Ordner (`os.tmpdir()`), programmatischer Overflow-/Clipping-Pruefung UND **AXE WCAG 2.0/2.1 AA Pruefung gruen**.
   - `e2e/desktop/i18n-sync-onboarding.spec.ts` (Projekt `desktop`, `pnpm test:e2e:desktop` ohne `SKIP_BUILD`): Echter Tauri-Desktop-Durchlauf fuer Live-Sprachwechsel EN <-> DE (inkl. nativer Menue-IPC & zweisprachiger Suche), Profil-Export (0 Secrets), Ordner-Sync + Konflikt-Oeffnung im `<dc-file-compare>` Diff-Viewer + Aufloesung, sowie Onboarding-Assistent mit echter TempDir-Editor-Fixture und ehrlicher Vorschau.
