# Live Color Editor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Eigene Themes, live bearbeitet in einem Zweitfenster neben der App.

**Architecture:** Der Entwurf lebt im Fenster `theme-studio`; Rust leitet typisierte Nachrichten weiter; das Hauptfenster
wendet ueber `ThemeService` an und speichert allein. Farblogik ist rein und liegt in ui-kit.

**Tech Stack:** Tauri 2.13, Angular 22 (zoneless, Signals), Rust, Vitest, Playwright.

**Spec:** `prompts/042-live-color-editor.design.md`

## Global Constraints

- Keine Datei ueber 1000 Zeilen; kein `unwrap`/`expect` ausserhalb von Tests; ASCII ausser i18n-Katalogen und Menue-Labels.
- Texte in EN/DE/FR/ES/PL/RU; keine festen Farben in Komponenten-CSS (Ausnahme: Overlay des Zeigers und Farbregler).
- Initial-Bundle unter 1,48 MB; Studio, Host und Zeiger nur ueber `import()`.
- Nur typisierte Fassaden rufen `invoke`; Commands `async fn` mit `DcResult<T>`.
- Tests schreiben nie in echte Nutzerdaten.

## Review Focus

- Theme-Datei von Hand kaputt gemacht: App startet mit Standard-Theme, Datei liegt als `.bad` daneben (Task 1).
- Aktives eigenes Theme wird geloescht oder fehlt auf diesem Rechner: Rueckfall ohne leere Auswahlliste (Task 2, 3).
- Verknuepfungen im Kreis im Entwurf: keine Endlosschleife, Farbe gilt als nicht lesbar (Task 2).
- Hauptfenster laedt neu, waehrend das Studio ungespeicherte Farben hat: Entwurf bleibt und wird wieder gezeigt (Task 4, 5).
- Schliessen waehrend die Nachfrage offen ist oder das Speichern scheitert: nichts geht verloren, zweiter Versuch geht durch (Task 4, 6).

---

### Task 1: Eigene Themes in Rust
**Files:** Create `crates/dc-core/src/user_themes.rs`, `crates/dc-core/tests/user_themes_tests.rs`; Modify `settings.rs`, `settings_sync*.rs`, `lib.rs`, `commands/app_settings.rs`, `command_manifest.rs`, `permissions/*.toml`.
**Produces:** `UserTheme { id, name, base_theme_id, base_scheme_id, tokens: BTreeMap<String,String> }`, `UserThemeDraft { id: Option<String>, .. }`, `load_user_themes(&Path) -> DcResult<Vec<UserTheme>>`, `save_user_theme(&Path, UserThemeDraft) -> DcResult<UserTheme>`, `delete_user_theme(&Path, &str) -> DcResult<()>`, `theme_token_name_ok(&str) -> bool`, `theme_color_value_ok(&str) -> bool`, `is_user_theme_id(&str) -> bool`.
- [ ] Tests: Rundlauf; Slug und zweite Id bei gleichem Namen; Name doppelt -> `Name (2)`; Wertepruefung (Tabelle gut/boese, gemeinsam mit TS als `testdata/theme-colors.json`); kaputte Datei -> `.bad`; Grenze 100; `sanitized()` laesst `user-x` stehen; Sync schreibt die Basis.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 2: Farblogik und Anwenden in ui-kit
**Files:** Create `packages/ui-kit/src/theme/{color,tokens,theme-values,user-theme}.ts` + Specs; Modify `themes.ts`, `theme.service.ts`, `styles/themes.css`, `index.ts`.
**Produces:** `parseColor`, `resolveColor(token, tokens): Rgba|null`, `refsOf(value): string[]`, `isThemeColorValue`, `THEME_TOKENS: readonly ThemeTokenDef[] {name, group}`, `CONTRAST_PAIRS`, `checkContrast`, `UserTheme`, `ThemeLook {baseThemeId, baseSchemeId, tokens}`, `userThemeCss(look, layer, important)`, `readThemeTokens(doc)`, `ThemeService.{userThemes, setUserThemes, preview, lookVersion}`, `USER_THEMES_PERSISTENCE`.
- [ ] Tests: gemeinsame Wertetabelle; `color-mix`; Kreis -> null; Token-Liste = `themes.css`; Ids der Basis am `<html>`; gemischt eigenes IDE-Theme + eingebautes Schema; Vorschau liegt ueber Inline-Farbe; CVD gewinnt; Ladereihenfolge vor den Einstellungen; Rueckfall bei unbekannter Id.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 3: Auswahl und Verwaltung in den Einstellungen
**Files:** Modify `settings-appearance-page.component.ts`, `settings-store.service.ts` (Helfer nach `settings-user-theme.helper.ts`), `app.config.ts`, `ide-backend.api.ts` + Implementierungen, Kataloge `*-settings.ts`; Create `settings/pages/user-themes-manager.component.ts`.
**Produces:** `SettingsStoreService.adoptUserTheme(theme, changedVcsTokens)`, `UserThemesStore.{save, rename, remove}`.
- [ ] Tests: E7-Regeln; Umbenennen, Loeschen mit Nachfrage und Rueckfall auf die Basis; Gruppen "My themes" in beiden Listen.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 4: Relay, Fenster und Beenden in Rust
**Files:** Create `crates/dc-core/src/theme_studio/{mod,messages,hub,placement}.rs`, `testdata/messages.json`, `apps/ide/src-tauri/src/theme_studio_commands.rs`, `quit.rs`, `capabilities/theme-studio.json`, `permissions/theme-studio.toml`; Modify `lib.rs`, `menu.rs`, `webview_windows.rs`.
**Produces:** Commands und Nachrichten aus Design Abschnitt 5; `quit::next_step(studio_must_ask, unsaved, allow_close) -> QuitStep`.
- [ ] Tests: Hub (wie Vorlage), Grenzen, Lage, `QuitStep`-Tabelle, Capability-Test (Studio hat genau sechs Commands), Menue-Sperre.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 5: Fassade, Host, Live-Vorschau
**Files:** Create `packages/ide-workbench/src/theme-studio/{api,outbox,host}/**`, Entrypoints `theme-studio-host.ts`, `theme-studio-window.ts`, Aktionen `view.themeStudio`, `view.themeStudioPick`.
**Produces:** `ThemeStudioApi`, `ThemeStudioHost.{open, togglePick, active, dirty}`.
- [ ] Tests: Zusammenlegen; ein Bild je Frame; `init` nach Neuladen traegt den Entwurf; Speichern -> `adoptUserTheme`; Fehler -> `saveFailed`; Hinweis bei Theme-Wechsel.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 6: Studio-Fenster
**Files:** Create `packages/ide-workbench/src/theme-studio/window/**`, `apps/ide/src/theme-studio-main.ts`; Modify `apps/ide/src/main.ts`, Kataloge `*-theme-studio.ts`.
**Produces:** `StudioStore` (Verlauf, Nachfrage, Tasten), Kopf, Werkzeuge, Farbliste, Fusszeile, Griff.
- [ ] Tests: Undo je Zug, Grenze 200, Suche/Filter, Knopfordnung, Nachfrage-Ablaeufe.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 7: Farbzeiger
**Files:** Create `theme-studio/host/pick/**`; Modify Terminal, Minimap, Architektur-Graph, Flamegraph (`data-theme-tokens`, `data-dc-look`).
- [ ] Tests: Sonde in jsdom, Overlay schluckt Maus und Tasten, Countdown, kein Attribut an `<html>` aendert sich, vier Flaechen nennen gueltige Tokens und zeichnen neu.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 8: Farbeditor
**Files:** Create `theme-studio/window/color-editor/**`.
- [ ] Tests: Farbraeume hin und zurueck, Grau behaelt Farbton, Tasten, Verknuepfung loesen/setzen, Kontrastzeilen, gleiche Farben in einem Schritt.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 9: Pipette und Lage
**Files:** Create `apps/ide/src-tauri/src/color_sampler.rs`, `theme-studio-window.json` (App-Ordner).
- [ ] Tests: Umrechnung der Farbe, Lage merken und auf vorhandenen Bildschirm holen, Hoehe begrenzen.
- [ ] Rot, umsetzen, gruen, Commit.

### Task 10: E2E, echte App, Doku, Review
- [ ] `e2e/theme-studio.spec.ts` (web) und Desktop-Kernweg; Screenshots ansehen.
- [ ] README (6 Sprachen, falls vorhanden), `docs/architecture.md`, `docs/ui-spec.md`, `CHANGELOG.md`, `prompts/README.md`.
- [ ] Frischer Reviewer ueber den ganzen Branch, Befunde beheben, `pnpm check`.
