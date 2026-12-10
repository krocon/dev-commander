# Prompt 034: Clone Repository Teil 1 - Dialog (Repository URL), Shallow Clone, Fortschritt/Abbruch & geklontes Projekt oeffnen

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `docs/ui-spec.md`, `prompts/AUFTRAG.md`.
> **Prioritaet:** P1 (Projekt-Start: ohne Clone muss jedes neue Projekt erst im Terminal geholt werden)
> **Abhaengigkeiten:** Keine harten (`009` - `030` liegen in `prompts/done/`). Unabhaengig von `031` - `033` umsetzbar; **nicht parallel zu `033` im selben Worktree** (gemeinsame Dateien: `menu.rs`, `workbench-git.service.ts`, i18n-Kataloge). Der `Clone...`-Eintrag aus `033` delegiert an `git.clone` und oeffnet nach diesem Prompt automatisch den neuen Dialog.
> **Groesse:** M-L
> **Nachfolger:** `035` (Hosting-Accounts GitHub / GitHub Enterprise / GitLab, Repository-Browser, authentifizierter Clone)
> **Ersetzt:** den URL-/Dialog-Teil von `.prompts/087-clone-repository-dialog-and-vcs-accounts.md` (dessen Zeilenverweise sind veraltet; nicht mehr als Quelle verwenden).
> **Betroffene Bereiche:** `crates/dc-core`, `crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri` (inkl. `menu.rs`, `trust.rs`), `apps/git-browser-app`, `packages/tauri-adapters`, `packages/ui-kit` (inkl. i18n), `packages/git-browser`, `packages/ide-workbench` (Settings), `apps/ide`, `e2e/desktop`.

---

## 0. Vorlage

Vorlage ist der `Clone Repository`-Dialog von PyCharm/WebStorm, geoeffnet ueber den Button `Clone Repository` im Welcome-Screen. Falls lokal vorhanden: `.vorlagen/ui/img_clone_repository.png` (Ordner ist nicht versioniert und fehlt in frischen Worktrees - dann gilt diese Beschreibung).

```text
+--------------------------------------------------------------------------------------+
| Clone Repository                                                                 [x] |
+--------------------------+-----------------------------------------------------------+
| [git] Repository URL   * |  Version control: [ Git        v ]   More via plugins...  |
|                          |                                                           |
| [GH]  GitHub             |  URL:        [ https://github.com/owner/repo.git     | v ]|
|       account-a          |  Clone into: [ /home/me/dev/repo                   | [..]]|
|       account-b          |                                                           |
| [GH]  GitHub Enterprise  |  [ ] Shallow clone with a history truncated to [ 1 ]      |
|       No accounts        |      commits                                              |
| [GL]  GitLab             |                                                           |
|       No accounts        |                                                           |
|                          |                                                           |
+--------------------------+-----------------------------------------------------------+
|                                                              [ Cancel ]  [[ Clone ]] |
+--------------------------------------------------------------------------------------+
```

Elemente der Vorlage und ihre Zuordnung:

| Vorlage | Dieser Prompt (`034`) | Prompt `035` |
|---|---|---|
| Linke Sidebar, Eintrag `Repository URL` (aktiv, Git-Icon) | Ja. Sidebar wird aus einer Provider-Registry gerendert und enthaelt in `034` genau diesen einen Eintrag. | - |
| Sidebar-Eintraege `GitHub`, `GitHub Enterprise`, `GitLab` mit Account-Unterzeilen bzw. `No accounts` | **Nein.** Keine deaktivierten Attrappen, kein `No accounts` ohne echtes Account-Backend. | Ja |
| `Version control:` Auswahl (`Git`) + Link `More via plugins...` | Ja, siehe 2.D.2 (ehrlich: nur real vorhandene Eintraege) | - |
| `URL:` Eingabefeld mit History-Dropdown | Ja | Vorbelegung aus Repo-Auswahl |
| `Clone into:` Pfadfeld mit Ordner-Button | Ja, inkl. automatischer Ableitung des Zielordners | Wiederverwendung |
| Checkbox `Shallow clone with a history truncated to [1] commits` | Ja | Wiederverwendung |
| `Cancel` / `Clone` (primaer) | Ja, zusaetzlich Fortschritt & Abbruch (in der Vorlage laeuft der Fortschritt in der IDE-Statusleiste; Dev Commander zeigt ihn im Dialog) | Wiederverwendung |

---

## 1. Ist-Zustand & Lueckenanalyse (zuerst im Code verifizieren)

1. **Der Welcome-Button ist ein Stub.**
   - `apps/ide/src/app/app.html:70-73`: Button `welcome.cloneRepo` ruft `wb.openWelcomeClone()`.
   - `apps/ide/src/app/workbench/services/workbench-git.service.ts:344-349`: `openWelcomeClone()` oeffnet nur das Terminal und zeigt den Toast "Run `git clone <url>` in the Terminal to clone a repository".
   - `workbench-git.service.ts:115`: die Action `git.clone` (`packages/ui-kit/src/actions/action-catalog.service.ts:1416`, Titel `Clone...`, kein Shortcut) haengt am selben Stub.
2. **Einstiegspunkte fehlen.**
   - Natives `Git`-Menue (`apps/ide/src-tauri/src/menu.rs:438-490`): kein `git.clone`.
   - Projekt-Switcher `openProjectMenu` (`apps/ide/src/app/workbench/services/workbench-project.service.ts:709-780`): nur `Open Folder...`, `Attach Folder to Workspace...`, `Open File...` (Labels dort hartkodiert englisch, nicht ueber i18n).
   - Standalone `apps/git-browser-app/src/app/app.ts:30, 246`: nur Pfadfeld + `pickFolder('Open Git Repository')`.
3. **Die Clone-Engine ist minimal (`GitRepo::clone_repo`, `crates/dc-git/src/repo/branches_remotes.rs:181-266`).**
   - Parameter nur `url`, `destination`, Callback fuer rohe Fortschrittszeilen. Kein `--depth`, kein Abbruch, keine strukturierte Phase/Prozentangabe.
   - Validierung nur: URL leer / fuehrendes `-` / NUL-Byte, Ziel leer / fuehrendes `-`. Kein Schema-Check, keine Pruefung, ob das Ziel existiert und nicht leer ist, kein Parent-Check.
   - Im Fehlerfall werden **alle** gesammelten stderr-Zeilen (also das komplette Fortschrittsprotokoll) zu einer `DcErrorCode::Internal`-Meldung zusammengefuegt - ohne Secret-Redaction. Eine URL der Form `https://user:token@host/...` landet so im Fehlertext.
   - `stdout` wird gepiped, aber nie gelesen (`.stdout(Stdio::piped())`).
   - Kein Aufraeumen eines halb angelegten Zielordners.
4. **Das IPC-Command ist vom Welcome-Screen aus nicht nutzbar.**
   - `git_clone` existiert doppelt: `apps/ide/src-tauri/src/git_commands.rs:152-168` und `apps/tauri-bridge/src/git.rs:111-127` (registriert in `apps/ide/src-tauri/src/lib.rs:450`, `command_manifest.rs:320`, `apps/git-browser-app/src-tauri/src/main.rs:128`).
   - Beide rufen `require_trusted_workspace(&dest)?` auf dem **noch nicht existierenden** Ziel. `is_path_trusted` (`crates/dc-core/src/security.rs:82-106`) ist nur wahr, wenn das Ziel in einem bereits vertrauten Ordner liegt. Ohne offenes Projekt endet jeder Clone daher mit `PermissionDenied` / `errors.restrictedMode`. **Bitte real nachstellen und im Design-Dokument protokollieren.**
   - Das ist kein Versehen, sondern vom Gate erzwungen: `git_clone` steht in `DANGEROUS_COMMANDS` (`scripts/check-ipc-wiring.mjs:49, 300`); jede Implementierung muss `require_trusted_workspace(` oder `require_trusted_workspace_or_active(` aufrufen (`:692-711`).
   - Es gibt einen Praezedenzfall fuer eine eng begrenzte Welcome-Screen-Ausnahme: `WELCOME_SAFE_ONBOARDING_COMMANDS` mit eigenem, vom Skript erkannten Guard `require_welcome_or_trusted_local_workspace` (`scripts/check-ipc-wiring.mjs:687-705`, `apps/ide/src-tauri/src/sync_onboarding_commands.rs:310-345`). Dieser Guard blockiert u. a. immer, wenn ein Remote-Workspace verbunden ist.
   - `e2e/desktop/remote-workspace.spec.ts:377-385` nutzt `git_clone` als Nachweis, dass ein gefaehrliches lokales Command gegen einen nicht vertrauten lokalen Pfad abgelehnt wird, waehrend ein vertrauter Remote-Workspace aktiv ist.
   - Berechtigungen liegen in `apps/ide/src-tauri/permissions/main-ide.toml` (muss jedes Command aus `APP_COMMANDS` abdecken), `detached-editor.toml` (darf keine gefaehrlichen Commands enthalten, Liste `forbiddenInDetached` in `scripts/check-ipc-wiring.mjs:781 ff.`) und `apps/git-browser-app/src-tauri/permissions/main-window.toml`.
5. **Im Frontend ruft niemand den Clone auf.**
   - `GitBackendApi.cloneRepo?` ist optional (`packages/git-browser/src/git-backend.api.ts:363-367`), implementiert nur in `TauriGitBackend` (`packages/tauri-adapters/src/git.ts:169-176`), fehlt in `InMemoryGitBackend` (`packages/git-browser/src/git-backend.in-memory.ts`) und hat im gesamten Frontend **keinen Aufrufer** (Backend-Funktion ohne Aufrufer).
6. **Bausteine, die wiederverwendet werden sollen (existieren bereits):**
   - `dc-modal-dialog` (`packages/ui-kit/src/components/modal-dialog.component.ts`, natives `<dialog>`, Footer-Slot `[dcModalFooter]`), `dc-dropdown`, `dc-icon`.
   - Nativer Ordner-Dialog als Rust-Command `pick_folder_dialog` (`apps/ide/src-tauri/src/commands/workspace_fs.rs:252`, Adapter `pickFolderDialog(title, defaultPath)` in `apps/ide/src/app/core/backend/ide-backend.api.ts:185`; Standalone: `apps/tauri-bridge/src/common.rs:94`).
   - Projekt oeffnen: `loadProjectAtPath(path, attach)` (`workbench-project.service.ts:590`).
   - Modal-Host-Muster: `apps/ide/src/app/workbench/workbench-modals-host.component.ts:237-246` (`@if (signal()) { @defer ... }`).
   - Gehaertete Git-Aufrufe: `apply_hardened_git_args` (`crates/dc-git/src/repo/mod.rs:87-138`), Redaction: `dc_core::security::redact_secrets_in_text` (`crates/dc-core/src/security.rs:604`).
   - Nativer Bestaetigungsdialog ausserhalb der WebView: `confirm_trust_folder_natively` (`apps/ide/src-tauri/src/trust.rs`).
7. **Einstellungen:** `VersionControlSettings` (`packages/ide-workbench/src/settings/settings.models.ts:249-256`) kennt kein Standard-Clone-Verzeichnis.
8. **Dateigroessen-Gate (`scripts/file-size-allowlist.json`, Grenze 1.000 Zeilen):** `apps/tauri-bridge/src/git.rs` hat 1.401 Zeilen bei Cap 1.402 - **dort darf nichts mehr hinzukommen**. `workbench-project.service.ts` 901, `git-browser.component.ts` 983, `workbench-git.service.ts` 737, `git_commands.rs` 783. Neue Logik gehoert in neue Dateien.
9. **Desktop-E2E kann den Welcome-Screen nicht starten:** `launchDesktopApp` (`e2e/desktop/desktop-driver.ts:11-27, 162`) verlangt `workspaceRoot` und uebergibt ihn als CLI-Argument.

---

## 2. Zielbild & Anforderungen

Ein Nutzer klickt im Welcome-Screen auf `Clone Repository...`, traegt eine URL ein, bestaetigt den vorgeschlagenen Zielordner, klickt `Clone`, sieht den Fortschritt, und das geklonte Repository oeffnet sich als Projekt. Das funktioniert **ohne vorher geoeffnetes Projekt**, im echten Tauri-Build.

### A. Sicherheits- & Trust-Modell (verbindlich, vor allem anderen klaeren)

Heute verlangt `git_clone` ein bereits vertrautes Ziel (Befund 1.4). Das einfach zu streichen waere ein Command ohne Trust-Pruefung, das die WebView in beliebige Pfade schreiben laesst (ein Clone in einen noch nicht existierenden Konfigurationsordner kann Code-Ausfuehrung bedeuten). Regel fuer diesen Prompt:

1. **Clone-Zielfreigabe statt Workspace-Trust.** Ein Clone startet nur, wenn der **Elternordner des Ziels freigegeben** ist. Freigegeben ist er, wenn mindestens eine Bedingung gilt:
   - (a) er liegt in einem vertrauten **lokalen** Workspace (`require_trusted_workspace`), oder
   - (b) er wurde in dieser App-Sitzung ueber einen **eigenen nativen Ordner-Dialog fuer das Clone-Ziel** gewaehlt (eigenes Command, das Ergebnis merkt sich der Rust-State; die WebView kann die Liste nicht befuellen, und Ordner, die fuer andere Zwecke gewaehlt wurden, zaehlen nicht), oder
   - (c) der Nutzer hat ihn in einem **nativen Bestaetigungsdialog ausserhalb der WebView** als Clone-Basisverzeichnis freigegeben (Muster `confirm_trust_folder_natively`). Diese Freigabe wird im App-Config-Verzeichnis neben `workspace-trust.json` atomar persistiert, damit der Standard-Zielordner nur einmal bestaetigt werden muss, und ist im Security Center sichtbar und widerrufbar.
   - Eine Clone-Zielfreigabe ist **kein** Workspace-Trust: sie erlaubt nur `git clone` in einen neuen bzw. leeren Unterordner, sonst nichts.
   - Ein vertrauter `remote://`-Workspace autorisiert **nie** ein lokales Clone-Ziel. Ein lokaler Workspace im Restricted Mode aendert nichts an der Regel: massgeblich ist allein die Freigabe des Zielelternordners.
2. **Der Guard ist im Gate verankert, nicht nur im Code.** Der neue Guard (Arbeitsname `require_authorized_clone_destination`) wird in `scripts/check-ipc-wiring.mjs` nach dem Muster von `WELCOME_SAFE_ONBOARDING_COMMANDS` eingetragen: das Start-Command steht in `DANGEROUS_COMMANDS` und muss **genau diesen** Guard aufrufen; das Freigabe-Command muss die native Bestaetigung aufrufen (analog zur Pruefung von `security_trust_folder` in `:723-735`). Keine pauschale Ausnahme, kein Entfernen aus `DANGEROUS_COMMANDS`.
3. **Das geklonte Repository ist nicht automatisch vertraut.** Oeffnen laeuft ueber den normalen Projekt-Oeffnen-Pfad inkl. Restricted Mode / Trust-Abfrage.
4. **Ziel-Validierung (Rust, vor Prozessstart):** absoluter Pfad; kanonisierter Elternordner existiert und ist beschreibbar (fehlende **direkte** Zwischenordner unterhalb des freigegebenen Elternordners duerfen angelegt werden); Ziel existiert nicht oder ist ein leeres Verzeichnis; Ziel ist kein Symlink; kein NUL, kein fuehrendes `-`; letztes Pfadsegment ist ein gueltiger Ordnername auf allen drei Plattformen (keine reservierten Windows-Namen, kein abschliessender Punkt/Leerzeichen).
5. **URL-Validierung (Rust):** erlaubt sind `https://`, `http://`, `ssh://`, `git://`, SCP-Syntax `user@host:path` und lokale Pfade / `file://` (fuer Tests und lokale Remotes). Abgelehnt werden leere URL, NUL/Steuerzeichen, fuehrendes `-`, `ext::`, `fd::` und jedes unbekannte `<transport>::`-Praefix. `http://` und `git://` sind erlaubt, liefern aber eine Warnung "unverschluesselt" an die UI.
6. **Keine Codeausfuehrung aus dem Repo:** Aufruf ueber `apply_hardened_git_args`, `GIT_TERMINAL_PROMPT=0`, `LC_ALL=C`, **ohne** `--recurse-submodules` (siehe Abschnitt 3). `stdin` geschlossen, `stdout` nicht gepiped.
7. **Secret-Hygiene:** Eingebettete Zugangsdaten in der URL (`https://user:secret@host/...`) werden in Fortschritt, Fehlermeldungen, Logs, Toasts und in der URL-History **nie** im Klartext gezeigt oder gespeichert (History speichert die URL ohne Userinfo). Jede an die UI gehende Zeile laeuft durch `redact_secrets_in_text`. Der Dialog weist bei erkannter Userinfo darauf hin, dass Git sie in `.git/config` des Klons ablegt.

### B. Rust-Core (`crates/dc-git`, `crates/dc-core`)

Neues Modul `crates/dc-git/src/clone.rs` (re-exportiert in `lib.rs`); `branches_remotes.rs` nicht weiter aufblaehen. Alle IPC-Typen mit `#[derive(ts_rs::TS)]` und `#[serde(rename_all = "camelCase")]`.

1. **Typen:**
   - `CloneOptions { url: String, destination: PathBuf, depth: Option<u32> }` (`depth` `Some(n)` mit `n >= 1` => `--depth n`; Obergrenze sinnvoll begrenzen und testen).
   - `CloneProgressPhase`: `Connecting`, `Counting`, `Compressing`, `Receiving`, `Resolving`, `CheckingOut`, `Done`.
   - `CloneProgressEvent { phase, percent: Option<u8>, message: String }` (`message` bereits redigiert).
   - `CloneFailureKind`: `AuthenticationFailed`, `HostKeyVerificationFailed`, `RepositoryNotFound`, `NetworkUnreachable`, `DestinationNotEmpty`, `InvalidUrl`, `GitNotInstalled`, `Cancelled`, `Other`.
   - `CloneTargetValidation { urlValid, urlWarning: Option<..>, destinationState: Free | ExistsEmpty | ExistsNotEmpty | ParentMissing | ParentNotWritable | Invalid, parentAuthorized: bool, suggestedDirectoryName: Option<String> }`.
2. **Reine, vollstaendig unit-getestete Funktionen:**
   - `validate_clone_url(url) -> DcResult<CloneUrlInfo>` (Regeln aus A.5; liefert auch die URL ohne Userinfo).
   - `derive_repo_directory_name(url) -> Option<String>`: HTTPS, `ssh://`, SCP, `git://`, lokale Pfade; entfernt `.git`, abschliessende `/`, Query/Fragment; nimmt bei verschachtelten GitLab-Gruppen das letzte Segment; ersetzt fuer Dateisysteme ungueltige Zeichen.
   - `parse_clone_progress_line(line) -> Option<CloneProgressEvent>` fuer `Counting objects`, `Compressing objects`, `Receiving objects`, `Resolving deltas`, `Updating files` inkl. `(42%)`; unbekannte Zeilen bleiben als `message` der aktuellen Phase erhalten.
   - `classify_clone_failure(stderr) -> CloneFailureKind` (u. a. `Authentication failed`, `could not read Username`, `Permission denied (publickey)`, `Host key verification failed`, `Repository not found`, `Could not resolve host`, `already exists and is not an empty directory`).
3. **`GitRepo::clone_with_options(options, cancel: &AtomicBool, on_progress) -> DcResult<Self>`:**
   - Liest stderr wie bisher `\r`- und `\n`-getrennt, haelt aber nur die **letzten wenigen Nicht-Fortschrittszeilen** fuer die Fehlermeldung (nicht das gesamte Protokoll).
   - **Abbruch:** Flag wird zwischen den Lesezyklen geprueft; bei Abbruch Kindprozess beenden (inkl. Kindprozesse wie `ssh`/`git-remote-https`: unter Unix eigene Prozessgruppe, unter Windows Job Object oder `taskkill /T`, sauber hinter `#[cfg]`) und `wait()`.
   - **Cleanup:** Nach Abbruch oder Fehler wird der Zielordner entfernt, **aber nur, wenn dieser Aufruf ihn angelegt hat** oder er vorher leer war (dann wieder leeren). Niemals ein vorher vorhandenes, nicht-leeres Verzeichnis anfassen.
   - Fehler tragen `CloneFailureKind` (ueber `message_key`/`params` des `DcError`, z. B. `errors.clone.authenticationFailed`), damit die UI lokalisierte, handlungsleitende Hinweise zeigen kann. `Cancelled` nutzt `DcErrorCode::Cancelled`.
   - Das alte `clone_repo(url, destination, on_progress)` hat ausser den beiden IPC-Commands nur einen Test als Aufrufer (`crates/dc-git/src/lib.rs:413`): Test auf `clone_with_options` umstellen und die alte Funktion entfernen. Der eigene Clone-Pfad des Settings-Sync (`crates/dc-core/src/settings_sync_backends.rs:83`) ist nicht Teil dieses Prompts.
4. **Clone-Zielfreigaben (`crates/dc-core`, neues kleines Modul, nicht in `security.rs` mit 1.810 Zeilen):** Laden/Speichern (atomar), `is_clone_parent_authorized(config_dir, parent)`, `authorize_clone_parent`, `revoke_clone_parent`; Pfad-Normalisierung wie beim Trust-Store wiederverwenden.

### C. Tauri IPC, Gate & Adapter

Neue Commands in **neuen Dateien** (`apps/tauri-bridge/src/git_clone.rs`, `apps/ide/src-tauri/src/git_clone_commands.rs`), `async` + `spawn_blocking`. Doppelte Logik zwischen IDE und Bridge vermeiden (gemeinsame Funktion in der Bridge, duenne Wrapper).

- `git_clone_start(options: CloneOptions, clone_id: String, on_progress: Channel<CloneProgressEvent>) -> DcResult<String>` - ruft als Erstes den Guard aus A.1/A.2 auf und liefert den kanonischen Repo-Pfad.
- `git_clone_cancel(clone_id: String) -> DcResult<bool>` - laufende Clones in einer threadsicheren Registry (`clone_id -> Arc<AtomicBool>`), Eintrag wird nach Ende immer entfernt.
- `git_clone_validate_target(url: String, destination: String) -> DcResult<CloneTargetValidation>` - reine Pruefung ohne Seiteneffekte, fuer Live-Validierung. Verraet ueber nicht freigegebene Pfade nicht mehr als noetig (im Design-Dokument festlegen, was die WebView ueber beliebige Pfade erfahren darf).
- `git_clone_default_directory() -> DcResult<String>` - konfiguriertes Standardverzeichnis, sonst Elternordner des aktiven lokalen Projekts, sonst ein plattformgerechter Default im Home-Verzeichnis (im Design-Dokument festlegen).
- `git_clone_pick_directory(default_path: Option<String>) -> DcResult<Option<String>>` - eigener nativer Ordner-Dialog fuer das Clone-Ziel; das Ergebnis wird als Sitzungsfreigabe gemerkt (A.1b). Das allgemeine `pick_folder_dialog` bleibt unveraendert und vergibt **keine** Freigabe.
- `git_clone_authorize_parent(parent: String) -> DcResult<bool>` - zeigt den nativen Bestaetigungsdialog (A.1c) und persistiert bei Zustimmung; dazu Auflisten und Widerrufen fuer das Security Center. Kein Command nimmt einen `config_dir`-Parameter entgegen (Gate-Regel).
- **Registrierung & Gate:** `apps/ide/src-tauri/src/lib.rs`, beide `command_manifest.rs`, `apps/git-browser-app/src-tauri/src/main.rs`, `permissions/main-ide.toml` und `apps/git-browser-app/src-tauri/permissions/main-window.toml`. `detached-editor.toml` bekommt **keines** der Clone-Commands; `allow-git-clone-start` und `allow-git-clone-authorize-parent` in `forbiddenInDetached` aufnehmen. `scripts/check-ipc-wiring.mjs` gemaess A.2 erweitern.
- Das alte `git_clone` wird entfernt (kein totes Command; `pnpm ipc:check` meldet 0 tote/fehlende Commands). `e2e/desktop/remote-workspace.spec.ts:377-385` wird auf `git_clone_start` umgestellt und muss **weiterhin die Ablehnung nachweisen** (nicht abschwaechen). `pnpm ipc:types:generate` ausfuehren.
- `GitBackendApi` (`packages/git-browser/src/git-backend.api.ts`): `cloneRepo?` durch **nicht-optionale** Methoden `startClone`, `cancelClone`, `validateCloneTarget`, `defaultCloneDirectory`, `pickCloneDirectory`, `authorizeCloneParent` ersetzen; Implementierung in `TauriGitBackend` und `InMemoryGitBackend`. Die In-Memory-Variante (nur Web-Modus `pnpm start` und Vitest) simuliert Phasen deterministisch und ist abbrechbar - sie darf im Desktop-Pfad nie aktiv sein.

### D. `CloneRepositoryDialogComponent` (`packages/git-browser/src/clone-repository-dialog.component.ts`)

Standalone, `OnPush`, Signals, auf `dc-modal-dialog` aufgebaut, lazy per `@defer` geladen, exportiert ueber `@dev-commander/git-browser`. Eigene CSS-Datei, ausschliesslich `--dc-*`-Tokens. Logik (Ableitung, Validierung, Zustandsmaschine) in eine eigene Helper-/Service-Datei, damit keine Datei die 1.000 Zeilen erreicht.

1. **Layout wie Vorlage:** zweispaltig; links Provider-Sidebar (`role="tablist"`, vertikal), rechts der Inhalt des aktiven Providers, Footer mit `Cancel` und primaerem `Clone`. Sidebar-Eintraege kommen aus einer `CLONE_SOURCE_PROVIDERS`-Registry (`InjectionToken`, multi), damit `035` drei weitere Quellen einhaengen kann, ohne diese Komponente umzubauen. In `034` gibt es genau `Repository URL` (Icon `git-branch`).
2. **`Version control:`** `dc-dropdown` mit den real verfuegbaren Systemen (heute nur `Git`). `More via plugins...` oeffnet die vorhandene Marketplace-Ansicht (`tools.marketplace`). Im Design-Dokument pruefen: Gibt es dort keinen Erweiterungspunkt fuer VCS, wird der Link **weggelassen** statt ins Leere zu fuehren (keine Platzhalter im Desktop-Pfad) und das als Abweichung von der Vorlage dokumentiert.
3. **`URL:`** editierbare Combobox (ARIA-1.2-Combobox-Muster: `role="combobox"`, `aria-expanded`, `aria-controls`, Listbox mit `aria-activedescendant`), Pfeil-Button und `Alt+ArrowDown` oeffnen die History (max. 20, neueste zuerst, dedupliziert, ohne Userinfo). Autofokus beim Oeffnen. Fuehrende/abschliessende Leerzeichen und ein versehentlich mitkopiertes `git clone ` am Anfang werden beim Einfuegen entfernt. Liegt beim Oeffnen eine gueltige Git-URL in der Zwischenablage, wird sie **nicht** automatisch eingetragen (kein stilles Lesen der Zwischenablage).
4. **`Clone into:`** editierbares Textfeld + Ordner-Button (Icon `folder-open`, `aria-label`), der den nativen Ordner-Dialog fuer das Clone-Ziel oeffnet (`pickCloneDirectory`) und dessen Ergebnis als **Basisverzeichnis** uebernimmt.
   - **Automatische Ableitung:** Solange der Nutzer das Feld nicht selbst editiert hat, gilt `<Basisverzeichnis>/<derive_repo_directory_name(url)>` und folgt jeder URL-Aenderung. Nach manueller Aenderung wird nicht mehr ueberschrieben; waehlt der Nutzer ueber den Ordner-Button neu, wird die Ableitung wieder aktiv.
   - Pfadtrenner und `~`-Aufloesung plattformgerecht (Aufloesung in Rust, nicht per String-Bastelei im Frontend).
   - Das Feld muss **tippbar** bleiben (E2E kann keinen nativen Dialog bedienen).
5. **Shallow Clone:** Checkbox `Shallow clone with a history truncated to` + Zahlenfeld (Standard `1`, min `1`, nur Ganzzahlen, deaktiviert solange die Checkbox aus ist) + Suffix `commits`. Checkbox und Zahlenfeld sind fuer Screenreader als ein zusammenhaengender Satz beschriftet.
6. **Live-Validierung** (entprellt ueber `validateCloneTarget`, veraltete Antworten verwerfen): Inline-Meldungen direkt am Feld (`aria-describedby`, `aria-invalid`), z. B. "Zielordner existiert bereits und ist nicht leer", "Uebergeordneter Ordner fehlt", "Unverschluesselte Verbindung". `Clone` ist deaktiviert, solange URL oder Ziel ungueltig sind; der Grund steht sichtbar am Feld, nicht nur im Tooltip.
7. **Zielfreigabe im Ablauf:** Ist der Elternordner nicht freigegeben, loest `Clone` zuerst `authorizeCloneParent` aus (nativer Dialog). Ablehnung laesst den Dialog offen und zeigt eine klare Meldung.
8. **Fortschritt & Abbruch:** Waehrend des Clones sind die Eingabefelder gesperrt; sichtbar sind Phase, Fortschrittsbalken (`role="progressbar"` mit `aria-valuenow`, unbestimmt ohne Prozentwert), die letzte Statuszeile und eine `aria-live="polite"`-Region mit gedrosselten Phasenwechseln (nicht jede Prozentzahl ansagen). Der Footer zeigt `Cancel Clone`. `Escape` und das Schliessen-Kreuz schliessen den Dialog waehrend eines laufenden Clones **nicht** kommentarlos: erst Abbruch bestaetigen oder Clone weiterlaufen lassen.
9. **Fehler:** bleiben im Dialog (nicht nur als Toast), mit lokalisiertem Hinweis je `CloneFailureKind`, z. B. bei `AuthenticationFailed`: Hinweis auf Credential-Helper / SSH-Agent (der Verweis auf Hosting-Accounts kommt erst mit `035`). Die Eingaben bleiben erhalten, `Clone` kann erneut gestartet werden.
10. **Tastatur & A11y:** `Enter` in URL- oder Zielfeld startet den Clone, wenn gueltig; `Escape` schliesst (Regel aus 8 beachten); Fokus-Trap und Fokus-Rueckgabe an das ausloesende Element; sichtbarer Fokus; WCAG AA in allen Themes; funktioniert bei 200 % UI-Zoom und mit deutschen Labels ohne abgeschnittenen Text.

### E. Einstiegspunkte & Ablauf nach dem Clone (`apps/ide`, `apps/git-browser-app`)

Neue Logik in einer eigenen Datei (z. B. `apps/ide/src/app/workbench/services/workbench-clone.service.ts`), nicht in `workbench-git.service.ts` / `workbench-project.service.ts`.

1. **Alle Einstiegspunkte oeffnen denselben Dialog** ueber die Action `git.clone`:
   - Welcome-Screen-Button (`app.html:70-73`); `openWelcomeClone()` samt Terminal-Toast wird entfernt.
   - Command Palette / Search Everywhere (`Git: Clone...`).
   - Natives `Git`-Menue (`menu.rs`): `git.clone` mit EN `Clone...` / DE `Klonen...` ergaenzen, falls `033` das noch nicht getan hat; Parity-/Eindeutigkeits-Tests mitziehen.
   - Projekt-Switcher `openProjectMenu`: `Clone Repository...` direkt unter `Open Folder...` (neuer Eintrag ueber i18n).
   - Standalone `apps/git-browser-app`: Button `Clone Repository...` im Kopfbereich; nach Erfolg wird das geklonte Repo geladen.
2. **Nach erfolgreichem Clone:**
   - Kein Projekt offen: geklontes Repo direkt oeffnen (`loadProjectAtPath(path, false)`).
   - Projekt offen: der Dialog zeigt einen Abschlusszustand mit drei Aktionen: `Open` (ersetzt das aktuelle Projekt; der bestehende Schutz fuer ungespeicherte Aenderungen greift), `Attach to Workspace` und `Close` (bleibt im aktuellen Projekt, Toast mit Pfad).
   - Das geklonte Repo erscheint in den zuletzt geoeffneten Projekten, sobald es geoeffnet wurde.
   - Trust wie in A.3: keine stille Vertrauensstellung.
3. **Laufender Clone & App-Lebenszyklus:** Fenster schliessen / App beenden waehrend eines Clones bricht den Prozess sauber ab und raeumt auf (kein verwaister `git`-Prozess, kein halber Ordner).

### F. Einstellungen & History

- `VersionControlSettings` um `defaultCloneDirectory: string` (leer = automatischer Default) erweitern; in **Settings > Version Control** mit Ordner-Button editierbar; Defaults, `cloneIdeSettings`, Settings-Sync und Import/Export mitziehen.
- Die URL-History ist Laufzeit-Zustand, keine Einstellung: im App-Config-Verzeichnis persistieren (nicht in `settings.json`, nicht im Settings-Sync), max. 20 Eintraege, ohne Userinfo, mit Aktion "Verlauf leeren" im Dropdown.

### G. i18n

Alle Labels, Tooltips, Fehlermeldungen (`errors.clone.*`), Toasts und ARIA-Texte in `packages/ui-kit/src/i18n/catalogs/en-*.ts` und `de-*.ts` (Deutsch mit echten Umlauten). Deutsche Beschriftungen z. B. `Repository klonen`, `Versionskontrolle:`, `URL:`, `Klonen nach:`, `Flacher Klon mit einer auf [1] Commits gekuerzten Historie`, `Abbrechen`, `Klonen`. `pnpm i18n:check` gruen.

---

## 3. Bewusst nicht in diesem Prompt

- Hosting-Accounts, Repository-Browser und authentifizierter Clone mit gespeichertem Token: `035`.
- Branch-/Tag-Auswahl, `--single-branch`, `--recurse-submodules`, Sparse/Partial Clone, `--mirror`/`--bare`: nicht in der Vorlage; Kandidaten fuer einen Folge-Prompt (Submodule erfordern eine eigene Sicherheitsbetrachtung).
- Eigene Passwort-/Passphrase-Abfrage waehrend des Clones (`GIT_ASKPASS`-Dialog): Clone nutzt die vorhandenen Credential-Helper und den SSH-Agent des Systems; scheitert das, gibt es eine klare Meldung.
- Clone in Remote-Workspaces (`dc-server`, Prompt `026`).
- Weitere Welcome-Screen-Aktionen der Vorlage (`New Project`, Projektsuche).

---

## 4. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz** `prompts/034-clone-repository-dialog-url-shallow-clone-und-projekt-oeffnen.design.md` vor Code-Aenderungen: verifizierter Ist-Zustand (inkl. nachgestelltem `PermissionDenied` aus 1.4), Trust-Modell aus 2.A mit Bedrohungsbetrachtung, IPC-Vertraege, Zustandsmaschine des Dialogs, Entscheidung zu `More via plugins...`, Testplan.
- [ ] **Rust-Unit-Tests (`crates/dc-git`, `crates/dc-core`), echtes `git` gegen lokale `tempfile::TempDir`-Bare-Repos:**
  - Standard-Clone; **Shallow Clone `depth = 1`** gegen ein Remote mit mehreren Commits: `git rev-list --count HEAD == 1` und `git rev-parse --is-shallow-repository == true` (lokale Remotes brauchen dafuer `file://`, sonst ignoriert Git `--depth`).
  - Ziel existiert und ist nicht leer: Ablehnung **vor** Prozessstart, Verzeichnis unveraendert. Ziel existiert leer: Clone gelingt.
  - Abbruch waehrend eines laufenden Clones: Prozess beendet, neu angelegter Zielordner entfernt; ein vorher vorhandener leerer Ordner bleibt bestehen und ist wieder leer.
  - Fehlgeschlagener Clone (nicht existierendes Remote): `CloneFailureKind::RepositoryNotFound` bzw. passend, kein Rest-Ordner.
  - `validate_clone_url`: alle erlaubten Formen, Ablehnung von `-u...`, `ext::sh -c ...`, `fd::`, leer, NUL.
  - `derive_repo_directory_name`: HTTPS mit/ohne `.git`, abschliessender `/`, `ssh://` mit Port, SCP, verschachtelte GitLab-Gruppen, lokaler Pfad, Windows-Pfad, URL mit Userinfo.
  - `parse_clone_progress_line` fuer alle Phasen inkl. Prozent; `classify_clone_failure` fuer jede `CloneFailureKind`.
  - Redaction: `https://user:SECRET@host/...` erscheint weder in `CloneProgressEvent.message` noch in `DcError.message`.
  - Clone-Zielfreigaben: autorisieren, pruefen (auch Unterordner), widerrufen, Persistenz, Symlink-/`..`-Umgehung wird abgelehnt.
  - Kein `.unwrap()`/`.expect()` ausserhalb von Tests; plattformspezifisches Prozess-Beenden hinter `#[cfg]`.
- [ ] **Tauri-/Bridge-Tests:** `git_clone_start` ohne Zielfreigabe -> `PermissionDenied`; mit Sitzungsfreigabe / persistierter Freigabe / vertrautem lokalem Workspace -> Erfolg; vertrauter `remote://`-Workspace autorisiert kein lokales Ziel; ein ueber das allgemeine `pick_folder_dialog` gewaehlter Ordner ist **nicht** freigegeben; `git_clone_cancel` fuer unbekannte `clone_id` -> `false`; Registry ist nach Erfolg, Fehler und Abbruch leer; `menu.rs`-Test fuer `git.clone`.
- [ ] **Gate-Nachweis (`scripts/check-ipc-wiring.mjs`):** `git_clone_start` steht in `DANGEROUS_COMMANDS`; das Skript schlaegt nachweislich fehl, wenn der Clone-Guard im Command fehlt bzw. wenn das Freigabe-Command die native Bestaetigung nicht aufruft (kurz lokal gegenpruefen und im Design-Dokument festhalten). `detached-editor.toml` enthaelt kein Clone-Command.
- [ ] **Vitest (`packages/git-browser`, `apps/ide`):**
  - Ableitung des Zielordners folgt der URL; manuelle Aenderung bleibt erhalten; Ordner-Button aktiviert die Ableitung wieder.
  - Shallow-Checkbox schaltet das Zahlenfeld; ungueltige Tiefe sperrt `Clone`; `depth` wird korrekt uebergeben bzw. weggelassen.
  - History: Dedupe, Maximum 20, keine Userinfo, Tastaturbedienung der Combobox, "Verlauf leeren".
  - Live-Validierung inkl. Verwerfen veralteter Antworten; Fehleranzeige je `CloneFailureKind`.
  - Fortschritt, `Cancel Clone`, `Escape` waehrend des Clones, Fokus-Trap und Fokus-Rueckgabe.
  - Abschlusszustand: ohne Projekt wird geoeffnet; mit Projekt `Open` / `Attach to Workspace` / `Close`.
  - `git.clone`, Welcome-Button und Projekt-Switcher oeffnen den Dialog; der Terminal-Toast existiert nicht mehr (Test, der den alten Stub absichert, wird begruendet ersetzt).
  - Adapter-Vertragstests fuer alle neuen `git_clone_*`-Commands; axe-Pruefung des Dialogs in hellem und dunklem Theme.
- [ ] **Real-Tauri-Desktop-E2E (`e2e/desktop/clone-repository.spec.ts`)** gegen ein lokal angelegtes Bare-Repo mit mindestens drei Commits (kein Netzwerk):
  1. App **ohne Workspace** starten (Treiber um diese Startart erweitern), Welcome-Screen sichtbar -> `Clone Repository...` -> Dialog offen, Fokus im URL-Feld.
  2. `file://`-URL eintippen -> `Clone into` zeigt automatisch `<Basis>/<Repo-Name>`; Basisfreigabe ueber vorab geschriebene Config (`initialConfigFiles`).
  3. `Clone` -> Fortschritt sichtbar -> Projekt oeffnet sich, Project Explorer zeigt Dateien des Repos, `git rev-list --count HEAD` im Ziel entspricht dem Remote.
  4. Zweiter Lauf mit aktivierter Shallow-Option (`1`) in einen anderen Ordner -> `git rev-list --count HEAD == 1`.
  5. Dasselbe Ziel erneut -> Inline-Fehler "nicht leer", `Clone` deaktiviert, kein Prozess gestartet.
  6. Ziel ohne Freigabe -> Clone startet nicht (Nachweis des Trust-Modells; nativer Dialog im E2E-Build ueber den vorhandenen `desktop-e2e`-Mechanismus deterministisch beantwortet oder als abgelehnt simuliert - im Design-Dokument festlegen).
  7. Natives Menue / Action `git.clone` bei geoeffnetem Projekt -> Abschlusszustand mit `Attach to Workspace` haengt das Repo an.
- [ ] **Von Hand in `pnpm tauri:dev` mit Protokoll im Design-Dokument:** Clone eines oeffentlichen HTTPS-Repos, eines privaten Repos ueber SSH-Agent, Abbruch waehrend `Receiving objects`, falsche URL, Ordner-Button, Fenster schliessen waehrend des Clones.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (inkl. `boundaries:check` mit Dateigroessen-Gate, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`).
- [ ] **Abschluss:** `docs/architecture.md` (Trust-Modell fuer Clone, neue IPC-Commands) und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/`.
