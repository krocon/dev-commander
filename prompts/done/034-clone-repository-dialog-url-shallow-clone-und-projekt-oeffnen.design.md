# Design-Dokument: Prompt 034 - Clone Repository Teil 1 (Dialog, Shallow Clone, Fortschritt/Abbruch, Projekt oeffnen)

> **Prompt:** `prompts/034-clone-repository-dialog-url-shallow-clone-und-projekt-oeffnen.md`
> **Abhaengigkeiten:** keine harten; `009` - `030` liegen in `prompts/done/` (geprueft am 2026-12-13). `033` ist "Teilweise" und liegt unter `prompts/`; `git.clone` ist dort bereits im Kontextmenue und im nativen Menue verdrahtet.
> **Basis:** `main` auf `562b67a`, `git status` sauber, Initial-Bundle 1.447.296 Bytes.
> **Status:** Design vor allen Code-Aenderungen. Abschnitt 6 ("Nachtrag") folgt nach der Umsetzung.

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| # | Befund im Prompt | Ergebnis der Pruefung im Code |
|---|---|---|
| 1 | Welcome-Button ist ein Stub | Bestaetigt: `apps/ide/src/app/app.html:70` ruft `wb.openWelcomeClone()`; `workbench-git.service.ts:412-417` oeffnet das Terminal und zeigt den Toast. Die Action `git.clone` (`packages/ui-kit/src/actions/git-actions.ts:191`, nicht mehr `action-catalog.service.ts`) haengt am selben Stub (`workbench-git.service.ts:139`); `033` delegiert `Clone...` im `Git >`-Menue an `git.clone` (`workbench-git-sync-actions.ops.ts:93`). |
| 2 | Einstiegspunkte fehlen | Teilweise ueberholt: das native `Git`-Menue enthaelt `git.clone` seit `033` (`menu.rs:511`, Tabelle `:762`, EN `Clone...` / DE `Klonen...`). Projekt-Switcher (`workbench-project.service.ts:719-742`) und Git-Browser-App (`apps/git-browser-app/src/app/app.ts`) wie beschrieben ohne Clone. |
| 3 | Clone-Engine minimal | Bestaetigt (`branches_remotes.rs:248` ff.): kein `--depth`, kein Abbruch, stderr komplett in der Fehlermeldung, `stdout` gepiped und nie gelesen, kein Cleanup. Einziger weiterer Aufrufer: Test `crates/dc-git/src/lib.rs:415`. |
| 4 | IPC-Command vom Welcome-Screen nicht nutzbar | Bestaetigt und **nachgestellt**: temporaerer Test gegen `git_commands::git_clone` mit leerem Trust-Store (Ziel `<tmp>/clones/hello`, Quelle lokales Repo): `code=PermissionDenied key=Some("errors.restrictedMode") msg=Workspace is in Restricted Mode. Trust this folder in Security Center before modifying files or running commands.`, Ziel nicht angelegt (`cargo test -p dev-commander-ide --lib tmp_repro_old_git_clone`, 1 passed; Test danach wieder entfernt). Gate-Regeln (`DANGEROUS_COMMANDS`, `WELCOME_SAFE_ONBOARDING_COMMANDS`, `security_trust_folder`-Pruefung) wie beschrieben (`scripts/check-ipc-wiring.mjs:300, 685-745`). |
| 5 | Niemand ruft den Clone auf | Bestaetigt: `cloneRepo?` optional (`git-backend.api.ts:465`), nur `TauriGitBackend` (`tauri-adapters/src/git.ts:198`), kein Aufrufer. |
| 6 | Bausteine | Vorhanden. `dc-modal-dialog` hat seit `033` einen Focus-Trap (`onKeydown`), aber **keinen Schliessen-Schutz** (Escape/Kreuz/Backdrop schliessen immer). |
| 7 | `VersionControlSettings` ohne Clone-Verzeichnis | Bestaetigt (`settings.models.ts:249-256`). |
| 8 | Dateigroessen | Abweichend: `apps/tauri-bridge/src/git.rs` 1.383 Zeilen bei Cap 1.383 (seit `033` gesenkt), `git-backend.in-memory.ts` 996/1.000, `workbench-project.service.ts` 910, `workbench-git.service.ts` 775, `git_commands.rs` ~780, `settings-workspace-pages.component.ts` 1.533/1.538, `settings-store.service.ts` 1.310/1.315, `security-diagnostics-panel.component.ts` 1.276/1.277. Folge: neue Logik nur in neuen Dateien (siehe unten). |
| 9 | Desktop-Treiber verlangt `workspaceRoot` | Bestaetigt (`desktop-driver.ts:13`, Boot-Wartebedingung verlangt `package.json` im Explorer). |

Zusaetzlich gefunden:

- **Keine gemeinsame Rust-Bibliothek zwischen IDE und Bridge.** `apps/ide/src-tauri` haengt nicht von `dc-tauri-bridge` ab. "Gemeinsame Funktion in der Bridge, duenne Wrapper" ist so nicht moeglich, ohne eine neue Crate-Abhaengigkeit einzufuehren. Entscheidung: die gesamte Logik (Validierung, Freigabe-Pruefung, Registry, Clone-Ausfuehrung, History) liegt in `crates/dc-git/src/clone*.rs` und `crates/dc-core/src/clone_authorization.rs`; IDE- und Bridge-Commands sind duenne Wrapper (je ~150 Zeilen, nur Trust-Store-Verzeichnis, nativer Dialog und Channel unterscheiden sich).
- **Kein VCS-Erweiterungspunkt.** Die Extension-Plattform (`crates/dc-ext/src/manifest_ext.rs`) kennt Language Packs, Debug-Adapter, ACP-Agenten, Chat-Kommandos, aber keine Versionskontrollsysteme. Daher wird `More via plugins...` **weggelassen** (Abweichung von der Vorlage, siehe Annahme A2).
- **Recent Projects / Settings im E2E isoliert.** `ide_settings.json`, `workspace-trust.json` und der Workspace-State (Recent Projects) liegen im App-Config-Verzeichnis (`app_config_dir()` -> `trust_store_dir()`), das im E2E-Build ueber `DC_DESKTOP_E2E_CONFIG_DIR` auf ein Temp-Verzeichnis zeigt. Die WebView-`localStorage` liegt dagegen im echten WebKit-Datenverzeichnis der App; der Clone-Pfad schreibt nichts in `localStorage` (History im Config-Verzeichnis, Abschnitt 2.F).

---

## 2. Entscheidungen

### 2.A Trust-Modell: Clone-Zielfreigabe

Begriffe: **Ziel** `D` (neuer Ordner des Klons), **Elternordner** `P = D.parent()`.

1. **Aufloesung (Rust, `dc_git::resolve_clone_destination`)**: `~` und `~/...` werden mit dem Home-Verzeichnis aufgeloest (`dc_core::paths`), danach muss der Pfad absolut sein; Komponenten `.`/`..` sind verboten (keine lexikalische Umgehung). Letztes Segment: nicht leer, kein NUL/Steuerzeichen, kein `<>:"/\|?*`, kein abschliessender Punkt/Leerzeichen, kein reservierter Windows-Name (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`, auch mit Endung), kein fuehrendes `-`. Existiert `P`, wird er kanonisiert (`dc_core::canonicalize`, Symlinks aufgeloest); fehlt `P`, muss `P.parent()` existieren (genau **eine** fehlende Ebene, "direkter Zwischenordner") und wird kanonisiert, `P` = kanonischer Grossvater + Name. Ergebnis `ResolvedCloneTarget { destination, parent, parent_missing }` - alle weiteren Pruefungen laufen auf den **kanonischen** Pfaden.
2. **Freigabe** von `P` (`dc_core::clone_authorization::is_clone_parent_authorized(config_dir, session_grants, P)`), wenn mindestens eins gilt:
   - (a) `P` ist im lokalen Trust-Store vertraut (`is_path_trusted`, Vererbung inkl. Restricted-Ausnahmen). Ein `remote://`-Eintrag passt nie auf einen lokalen Pfad.
   - (b) `P` ist gleich oder unterhalb einer **Sitzungsfreigabe**. Sitzungsfreigaben vergibt ausschliesslich `git_clone_pick_directory` (eigener nativer Ordner-Dialog, Ergebnis wird im Rust-Prozess gemerkt, kanonisiert). Das allgemeine `pick_folder_dialog` bleibt unveraendert und vergibt nichts.
   - (c) `P` ist gleich oder unterhalb einer **persistierten Freigabe** in `<config>/clone-destinations.json` (`{ "authorizedParents": [...] }`, normalisiert wie der Trust-Store, atomar geschrieben). Freigaben entstehen nur in `git_clone_authorize_parent` nach Zustimmung im nativen Dialog ausserhalb der WebView; Auflisten/Widerrufen im Security Center.
3. **Guard** `require_authorized_clone_destination(destination) -> DcResult<ResolvedCloneTarget>` in beiden Command-Crates ist das Erste, was `git_clone_start` aufruft; ohne Freigabe `PermissionDenied` mit `messageKey` `errors.clone.destinationNotAuthorized`. Ein offener Workspace, ob vertraut, restricted oder remote, spielt keine Rolle ausser ueber (a).
4. **Freigabe ist kein Workspace-Trust**: sie erlaubt nur `git clone` in einen neuen oder leeren Unterordner. Das geklonte Repository oeffnet ueber den normalen Projekt-Pfad (Trust-Abfrage, Restricted Mode).
5. **Gate** (`scripts/check-ipc-wiring.mjs`): `git_clone_start` steht in `DANGEROUS_COMMANDS` und muss in jeder Definition `require_authorized_clone_destination(` aufrufen (eigene Menge `CLONE_DESTINATION_COMMANDS`; der Standard-Guard allein genuegt dort **nicht**, weil er das Ziel als Workspace pruefen wuerde). `git_clone_authorize_parent` steht in `TRUST_MANAGEMENT_COMMANDS` und muss `confirm_clone_parent_natively(` aufrufen; `git_clone_revoke_parent` und `git_clone_list_parents` nehmen kein `config_dir`. `allow-git-clone-start` und `allow-git-clone-authorize-parent` (plus pick/revoke) stehen in `forbiddenInDetached`.

**Bedrohungsbetrachtung**

| Angriff aus einer kompromittierten WebView | Abwehr |
|---|---|
| Clone in `~/.config/<tool>/` oder `~/.ssh/` (Code-Ausfuehrung ueber Konfiguration) | Elternordner muss freigegeben sein; Freigabe nur nativ (Dialog zeigt den kanonischen Pfad) oder durch einen nativen Ordner-Dialog. |
| Freigabe von `/` oder `~` erschleichen | Der native Bestaetigungsdialog nennt den Pfad und warnt; die WebView kann ihn nicht bestaetigen. Ein Ordner aus `pick_folder_dialog` (z. B. "Open Folder") zaehlt nicht. |
| Symlink in einem freigegebenen Ordner zeigt nach `~/.ssh` | `P` wird kanonisiert; geprueft wird der reale Pfad. Ziel selbst darf kein Symlink sein. |
| `..`-Segmente, relative Pfade, `-`-Praefix (Option-Injection) | abgelehnt (Aufloesung 1, `--` vor URL und Ziel). |
| `ext::`/`fd::`-Transport, `-u`-URL | URL-Validierung 2.B, zusaetzlich `protocol.ext.allow=never` aus `apply_hardened_git_args`. |
| Ueberschreiben eines vorhandenen Projekts | Ziel muss fehlen oder leer sein (vor Prozessstart); Git selbst verweigert nicht-leere Ziele; Cleanup nur fuer Ordner, die dieser Aufruf angelegt hat bzw. die vorher leer waren. |
| Erkunden beliebiger Pfade ueber `validate_target` | Fuer nicht freigegebene Elternordner meldet die Validierung nur `destinationState: unchecked` (keine Existenz-/Inhaltsauskunft), sonst den Zustand. Syntaxfehler (`invalid`) werden immer gemeldet. |
| Hooks / Submodule aus dem Remote | Kein `--recurse-submodules`; Git fuehrt beim Clone keine Hooks aus dem Remote aus (Hooks werden nicht mitgeklont); `core.fsmonitor=false` u. a. aus der Haertung. |
| Geheimnisse in URL (`https://user:token@host`) | Siehe 2.B.4: Fortschritt, Fehler, History, Logs redigiert. |

### 2.B Rust-Core

Neue Module, keine Erweiterung von `branches_remotes.rs`:

- `crates/dc-git/src/clone.rs` - Typen, reine Funktionen (URL, Name, Fortschritt, Fehlerklasse, Ziel-Aufloesung/-Validierung).
- `crates/dc-git/src/clone_run.rs` - `GitRepo::clone_with_options`, Prozess-Beenden (`#[cfg(unix)]` Prozessgruppe + `libc::kill(-pgid)`, `#[cfg(windows)]` `taskkill /T /F` + `CREATE_NO_WINDOW`), Cleanup, `CloneRegistry`, URL-History.
- `crates/dc-core/src/clone_authorization.rs` - persistierte und Sitzungsfreigaben.

1. **Typen** (`ts_rs::TS`, camelCase): `CloneOptions { url, destination: String, depth: Option<u32> }` (Ziel als `String`, damit `~` in Rust aufgeloest wird), `CloneProgressPhase` (`connecting`, `counting`, `compressing`, `receiving`, `resolving`, `checkingOut`, `done`), `CloneProgressEvent { phase, percent: Option<u8>, message }`, `CloneFailureKind` (9 Werte wie im Prompt), `CloneUrlWarning` (`unencrypted`, `credentialsInUrl`), `CloneDestinationState` (`free`, `existsEmpty`, `existsNotEmpty`, `parentMissing`, `parentNotWritable`, `invalid`, **`unchecked`**), `CloneTargetValidation { urlValid, urlError: Option<String>, urlWarnings: Vec<CloneUrlWarning>, destination: Option<String>, destinationState, parentAuthorized, parentToAuthorize: Option<String>, suggestedDirectoryName: Option<String> }`, `CloneUrlInfo { url, display_url (ohne Userinfo), has_credentials, unencrypted }`.
2. **`validate_clone_url`**: erlaubt `https://`, `http://`, `ssh://`, `git://`, `file://`, SCP `[user@]host:path` (Host ohne `/`, Pfad nicht leer, kein `::`), absolute lokale Pfade (Unix `/`, Windows `C:\`/`C:/`, UNC `\\`). Abgelehnt: leer, NUL/Steuerzeichen, fuehrendes `-`, jedes `<transport>::` (inkl. `ext::`, `fd::`), unbekannte Schemata (`ftp://`, `javascript:`), relative Pfade. Maximal 4.096 Zeichen. `depth`: 1 bis 1.000.000 (`--depth`), sonst `InvalidInput`.
3. **`derive_repo_directory_name`**: Query/Fragment weg, `/`, `\` und `.git` am Ende weg, letztes Segment (SCP: nach `:`; `ssh://host:22/a/b.git` -> `b`; GitLab `group/sub/repo` -> `repo`; `C:\x\repo.git` -> `repo`), Prozentkodierung dekodiert, ungueltige Zeichen -> `_`, Punkte/Leerzeichen am Ende weg, reservierte Windows-Namen -> `<name>_`; nichts uebrig -> `None`.
4. **Secret-Hygiene**: Jede Zeile an die UI laeuft durch `redact_secrets_in_text` **und** zusaetzlich wird die konkrete Userinfo der URL (falls vorhanden) durch `[REDACTED]` ersetzt (deckt `token@host` ohne Doppelpunkt ab, das die generische Regel nicht erkennt). Fehlermeldungen enthalten nur die letzten 8 Nicht-Fortschrittszeilen (nicht das Protokoll). Die History speichert `display_url`.
5. **`parse_clone_progress_line`**: `Cloning into` -> `connecting`; `remote: Enumerating/Counting objects` -> `counting`; `Compressing objects` -> `compressing`; `Receiving objects` -> `receiving`; `Resolving deltas` -> `resolving`; `Updating files`/`Checking out files` -> `checkingOut`; `(\d+)%` als Prozent; unbekannte Zeilen -> `None` (der Aufrufer meldet sie als `message` der aktuellen Phase).
6. **`classify_clone_failure`** (stderr, klein geschrieben): `authentication failed`, `could not read username`, `could not read password`, `permission denied (publickey`, `invalid username or password`, `403` -> `authenticationFailed`; `host key verification failed` -> `hostKeyVerificationFailed`; `repository not found`, `not found`, `does not appear to be a git repository`, `does not exist` -> `repositoryNotFound`; `could not resolve host`, `connection refused`, `timed out`, `network is unreachable`, `failed to connect`, `unable to access` (ohne obige) -> `networkUnreachable`; `already exists and is not an empty directory` -> `destinationNotEmpty`; `unsupported protocol`, `transport '...' not allowed`, `unable to find remote helper` -> `invalidUrl`; sonst `other`. `gitNotInstalled` kommt aus `ErrorKind::NotFound` beim Start, `cancelled` aus dem Abbruch.
7. **`GitRepo::clone_with_options(options, cancel: &AtomicBool, on_progress) -> DcResult<Self>`**:
   - Validierung (URL, depth, `resolve_clone_destination`, Ziel frei oder leer, sonst `InvalidInput`/`errors.clone.destinationNotEmpty`) **vor** dem Prozessstart; fehlende eine Elternebene wird angelegt (und bei Fehler/Abbruch wieder entfernt, wenn leer).
   - `git -c ... clone --progress [--depth n] -- <url> <ziel>` ueber `apply_hardened_git_args`, `GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never`, `LC_ALL=C`, `stdin`/`stdout` = `null`, `stderr` gepiped. Unix: `process_group(0)`.
   - Ein Lesethread zerlegt stderr an `\r`/`\n` und schickt Zeilen ueber einen Kanal; der Aufrufer-Thread wartet mit `recv_timeout(100 ms)` und prueft dazwischen das Abbruch-Flag (damit greift der Abbruch auch, wenn Git haengt und nichts schreibt).
   - Abbruch: Prozessgruppe/Baum beenden, `wait()`, Lesethread joinen, Cleanup, `DcErrorCode::Cancelled` (`errors.clone.cancelled`).
   - Fehler: Exit != 0 -> `classify_clone_failure` -> `DcError::localized(code, "errors.clone.<kind>", { detail })` mit redigierter Meldung; Cleanup.
   - **Cleanup** nur fuer: ein Ziel, das vorher nicht existierte (`remove_dir_all`, unter Windows bis zu 10 Versuche a 100 ms wegen noch offener Handles des beendeten Prozesses - das ist ein Aufraeumen, keine Wiederholung der Git-Operation), ein Ziel, das vorher leer war (Inhalt entfernen, Ordner bleibt), den angelegten Elternordner (nur wenn danach leer). Nie ein Ordner, der vorher Inhalt hatte.
   - Erfolg nur bei Exit 0 **und** vorhandenem `<ziel>/.git` (Checkliste 18); sonst `other` mit klarer Meldung. Danach Phase `done`.
8. **`CloneRegistry`** (`Mutex<HashMap<String, Arc<AtomicBool>>>`): `register(id)` (doppelte ID -> `InvalidInput`), `cancel(id) -> bool`, `remove(id)`, `cancel_all_and_wait(timeout)` (App-Ende), `is_empty()`. Je App ein `static`.
9. **URL-History** `<config>/clone-url-history.json`: `record_clone_url(config_dir, display_url)` (neueste zuerst, dedupliziert, max. 20, Userinfo entfernt - auch beim Laden), `load_clone_url_history`, `clear_clone_url_history`. Eingetragen wird **in Rust nach erfolgreichem Clone**, nicht von der WebView.
10. `clone_repo` wird entfernt, der Test in `lib.rs` nutzt `clone_with_options`. `settings_sync_backends.rs` bleibt unberuehrt.

### 2.C IPC-Vertraege

| Command | Argumente | Rueckgabe | Guard |
|---|---|---|---|
| `git_clone_start` | `options: CloneOptions`, `cloneId`, `onProgress: Channel<CloneProgressEvent>` | `string` (kanonischer Repo-Pfad) | `require_authorized_clone_destination` (Gate) |
| `git_clone_cancel` | `cloneId` | `bool` | keiner noetig (setzt nur ein Flag eines eigenen Laufs) |
| `git_clone_validate_target` | `url`, `destination?`, `baseDirectory?` | `CloneTargetValidation` | lesend; Auskunft nur fuer freigegebene Elternordner (2.A) |
| `git_clone_default_directory` | - | `string` | lesend |
| `git_clone_pick_directory` | `defaultPath?` | `string \| null` | nativer Dialog, Sitzungsfreigabe |
| `git_clone_authorize_parent` | `parent` | `bool` (`false` = abgelehnt) | `confirm_clone_parent_natively` (Gate) |
| `git_clone_list_parents` | - | `string[]` | lesend |
| `git_clone_revoke_parent` | `parent` | `string[]` | nur Entfernen |
| `git_clone_url_history` | - | `string[]` | lesend |
| `git_clone_clear_url_history` | - | `void` | nur Entfernen |

Abweichung zur Signatur im Prompt: `git_clone_validate_target` nimmt **entweder** `destination` (manuell editiertes Feld) **oder** `baseDirectory` (automatische Ableitung: Rust bildet `<base>/<derive_repo_directory_name(url)>` und liefert es in `destination` zurueck). So bleibt jede Pfad-Zusammensetzung in Rust (Prompt 2.D.4: "nicht per String-Bastelei im Frontend"). `git_clone_list_parents`, `git_clone_revoke_parent`, `git_clone_url_history`, `git_clone_clear_url_history` sind fuer Security Center und History noetig (Prompt 2.C "Auflisten und Widerrufen", 2.F "Verlauf leeren").

`git_clone_default_directory`: (1) `versionControl.defaultCloneDirectory` aus `<config>/ide_settings.json` (nicht leer, `~` aufgeloest), sonst (2) IDE: Elternordner des aktiven **lokalen** Projekts (`BackendState::active_workspace_root`, `remote://` ignoriert), sonst (3) `<home>/DevCommanderProjects` (Muster JetBrains `<home>/<Produkt>Projects`; der Ordner muss nicht existieren, er ist die eine fehlende Ebene). Die Standalone-App nutzt (1) und (3).

Nativer Dialog `confirm_clone_parent_natively` (IDE: `trust.rs`-Muster in `git_clone_commands.rs`; Bridge eigene Funktion): Titel "Allow Cloning Into This Folder - Dev Commander", Text mit kanonischem Pfad und dem Hinweis, dass nur neue/leere Unterordner beschrieben werden und das geklonte Projekt beim Oeffnen nach Vertrauen fragt; Knoepfe "Allow Cloning Here" / "Cancel". **E2E**: Im Build `cfg(all(debug_assertions, feature = "desktop-e2e"))` beantwortet `DC_DESKTOP_E2E_CLONE_AUTHORIZE` (`accept`/`deny`) den Dialog und `DC_DESKTOP_E2E_CLONE_PICK_DIRECTORY` den Ordner-Dialog deterministisch (Muster `DC_DESKTOP_E2E_OPENED_URLS_FILE`). Ohne Variable erscheint auch im E2E-Build der echte Dialog.

Registrierung: `apps/ide/src-tauri/src/git_clone_commands.rs` (+ `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml`), `apps/tauri-bridge/src/git_clone.rs` (+ `apps/git-browser-app/src-tauri/src/main.rs`, `command_manifest.rs`, `permissions/main-window.toml`). `git_clone` entfaellt ueberall; `e2e/desktop/remote-workspace.spec.ts` nutzt `git_clone_start` und erwartet weiter die Ablehnung. App-Ende (`RunEvent::Exit`) ruft `cancel_all_and_wait(5 s)`.

`GitBackendApi extends GitCloneApi` (neue Datei `packages/git-browser/src/clone/git-clone.api.ts`), alle Methoden Pflicht: `startClone(options, cloneId, onProgress)`, `cancelClone(id)`, `validateCloneTarget(request)`, `defaultCloneDirectory()`, `pickCloneDirectory(defaultPath?)`, `authorizeCloneParent(parent)`, `listCloneParents()`, `revokeCloneParent(parent)`, `cloneUrlHistory()`, `clearCloneUrlHistory()`. Tauri: `TauriGitBackend extends TauriGitCloneBackend` (`packages/tauri-adapters/src/git-clone.ts`). In-Memory: `InMemoryGitBackend extends InMemoryGitCloneBackend` (`git-backend.in-memory-clone.ts`; deterministische Phasen ueber Timer, abbrechbar, nur Web-Modus/Vitest; die Klasse selbst waechst um eine Zeile).

### 2.D Dialog `CloneRepositoryDialogComponent`

Dateien unter `packages/git-browser/src/clone/`: `clone-repository-dialog.component.ts` (+ `.css`), `clone-repository-dialog.state.ts` (Zustandsmaschine, Validierung, Start/Abbruch), `clone-url-combobox.component.ts` (ARIA-Combobox), `clone-repository.models.ts` (Typen, `CLONE_SOURCE_PROVIDERS`, reine Helfer). Export ueber `@dev-commander/git-browser`.

Zustandsmaschine (`phase`):

```
editing --Clone (gueltig, nicht freigegeben)--> authorizing --abgelehnt--> editing (Meldung)
editing --Clone (gueltig, freigegeben)------------------------------------> cloning
authorizing --zugestimmt--> (neu validieren) --> cloning | editing (z. B. nicht leer)
cloning --Erfolg, kein Projekt offen--> (emit cloned, Host oeffnet) --> geschlossen
cloning --Erfolg, Projekt offen--> done (Open | Attach to Workspace | Close)
cloning --Fehler--> editing + Fehlerblock (Hinweis je CloneFailureKind)
cloning --Cancel Clone / Escape+Bestaetigen--> cancelling --> editing (Hinweis "abgebrochen")
cloning --Escape / Kreuz--> confirmClose (Abbrechen & schliessen | Weiterlaufen lassen)
```

- Layout: zweispaltig, Sidebar `role="tablist"` `aria-orientation="vertical"` aus `CLONE_SOURCE_PROVIDERS` (multi `InjectionToken`, Default-Provider `repositoryUrl`, Icon `git-branch`); Inhalt `role="tabpanel"`.
- `Version control:` `dc-dropdown` mit genau `Git`.
- `URL:` Combobox (`role="combobox"`, `aria-expanded`, `aria-controls`, `aria-autocomplete="list"`, Listbox mit Optionen und `aria-activedescendant`); Pfeil-Button und `Alt+ArrowDown` oeffnen, `ArrowUp/Down` waehlen, `Enter` uebernimmt, `Escape` schliesst nur die Liste; letzter Eintrag `Clear History`. Autofokus. Beim Einfuegen (`paste`) und bei `blur`: Leerzeichen und ein fuehrendes `git clone ` entfernen. Keine Zwischenablage-Lesung beim Oeffnen.
- `Clone into:` Textfeld + Ordner-Button (`folder-open`, `aria-label`). Automatische Ableitung solange nicht manuell editiert: Validierung mit `baseDirectory`, Feld zeigt die von Rust gelieferte `destination`. Manuelle Eingabe -> `destination`-Modus. Ordner-Button -> `pickCloneDirectory` -> neues Basisverzeichnis, Ableitung wieder aktiv.
- Shallow: Checkbox + `<input type="number" min="1" step="1">` + `commits` in einem `role="group"` mit `aria-labelledby` auf alle drei Textteile. Ungueltig (leer, < 1, keine Ganzzahl, > 1.000.000) -> Inline-Meldung, `Clone` aus. `depth` nur bei aktivierter Checkbox.
- Validierung: 250 ms entprellt, jede Anfrage bekommt eine laufende Nummer, nur die letzte Antwort gilt. Meldungen am Feld (`aria-describedby`, `aria-invalid`), Warnungen (unverschluesselt, Zugangsdaten in URL) als Hinweis ohne Sperre. `Clone` deaktiviert, solange URL oder Ziel ungueltig/unbekannt sind oder die Validierung laeuft; der Grund steht sichtbar am Feld.
- Fortschritt: Felder gesperrt, Phase, `role="progressbar"` (`aria-valuenow` nur mit Prozent), letzte Statuszeile, `aria-live="polite"` nur bei Phasenwechsel; Footer `Cancel Clone`.
- Schliessen-Schutz: `ModalDialogComponent` bekommt Input `closeGuard: (() => boolean) | null`; liefert er `false`, schliessen Escape/Kreuz/Backdrop nicht (der Dialog zeigt dann die Rueckfrage). Kleinste Aenderung in ui-kit, Standardverhalten unveraendert.
- Fehler: Block `role="alert"` mit lokalisierter Ueberschrift je `CloneFailureKind` + Gits (redigierte) Meldung; Eingaben bleiben, `Clone` erneut moeglich.
- Abschluss bei offenem Projekt: `Open` / `Attach to Workspace` / `Close`.

### 2.E Einstiegspunkte & Ablauf (`apps/ide`, `apps/git-browser-app`)

- `WorkbenchCloneService` (`apps/ide/src/app/workbench/services/workbench-clone.service.ts`, eager, klein): Signal `request: { hasProject: boolean } | null`, Handler `git.clone`, Methode `open()`. `openWelcomeClone()` und der Terminal-Toast entfallen; Welcome-Button und Projekt-Switcher (`Clone Repository...` unter `Open Folder...`, i18n) rufen `actionCatalog.execute('git.clone')`.
- Host `WorkbenchCloneDialogComponent` (lazy per `@defer (when wb.cloneService.request() !== null)` im Modals-Host): nach Erfolg ohne Projekt `loadProjectAtPath(path, false)`; mit Projekt die drei Aktionen (`Open` -> `loadProjectAtPath(path, false)` mit bestehendem Dirty-Schutz, `Attach` -> `loadProjectAtPath(path, true)`, `Close` -> Toast mit Pfad). Recent Projects und Trust ueber den normalen Pfad.
- Git-Browser-App: Button `Clone Repository...` in der Kopfzeile, Dialog per `@defer`, nach Erfolg `repoPath.set(path)`.

### 2.F Einstellungen & History

- `VersionControlSettings.defaultCloneDirectory: string` (Default `''`), Normalisierung im Store (String, getrimmt), eigenes Feld-Component `dc-settings-clone-directory` (Textfeld + Ordner-Button ueber `pickCloneDirectory`) in Settings > Version Control. Settings-Sync: der Schluessel ist maschinenspezifisch und wird wie Binaerpfade beim Sync entfernt (`sanitize_ide_settings_doc`), damit ein synchronisiertes Profil keinen lokalen Pfad eines anderen Rechners setzt; JSON-Export/-Import behaelt ihn.
- History: Rust (2.B.9), Dropdown zeigt sie, `Clear History` leert sie.

### 2.G i18n

Neue Kataloge `en-clone.ts` / `de-clone.ts` (Schluessel `clone.*`, `errors.clone.*`), eingehaengt in `en.ts`/`de.ts` (lazy). Neue Templates in `ENFORCED_TEMPLATES`. Projekt-Switcher-Eintrag ueber `project.cloneRepository`.

### 2.H Bundle

Eager neu: `WorkbenchCloneService` (~40 Zeilen), ein `@defer`-Block, ein Menue-Eintrag. Dialog, State, Combobox, Tauri-Methoden (die Klasse `TauriGitBackend` ist eager; die Clone-Methoden sind kurze `invoke`-Wrapper, ~1 kB) und die Kataloge sind lazy bzw. klein. Ziel: < 3 kB Zuwachs.

### Annahmen ohne Rueckfrage

- **A1** Eine fehlende Ebene unter dem Elternordner darf angelegt werden (Prompt "direkte Zwischenordner"); mehr Ebenen -> `parentMissing`.
- **A2** `More via plugins...` entfaellt (kein VCS-Erweiterungspunkt, kein Platzhalter im Desktop-Pfad).
- **A3** Default-Verzeichnis `<home>/DevCommanderProjects` (JetBrains-Muster).
- **A4** Freigaben gelten fuer den Ordner und alle Unterordner (wie Workspace-Trust).
- **A5** `validate_target` liefert fuer nicht freigegebene Elternordner `unchecked`; die Freigabe wird beim Klick auf `Clone` angefragt (Prompt 2.D.7), danach wird neu validiert.
- **A6** `git_clone_validate_target` mit `baseDirectory` (siehe 2.C).
- **A7** History wird in Rust nach Erfolg geschrieben, nicht ueber die WebView.
- **A8** `defaultCloneDirectory` ist maschinenspezifisch und wird nicht synchronisiert (Export/Import behalten ihn).
- **A9** Remote-Workspace verbunden: Clone laeuft lokal wie ohne Projekt; ein `remote://`-Projekt liefert keinen Default-Elternordner und autorisiert nichts. "Clone in Remote-Workspaces" bleibt ausserhalb (Prompt 3).
- **A10** `git_clone_cancel` hat keinen Trust-Guard: er setzt nur das Abbruch-Flag eines laufenden eigenen Clones (unbekannte ID -> `false`).
- **A11** Clone respektiert die Git-Konfiguration des Nutzers (z. B. `core.autocrlf`, Credential-Helper); die IDE setzt keine eigenen `-c`-Werte ausser der Haertung (Checkliste 27). Tests setzen `core.autocrlf` ueber `GIT_CONFIG_GLOBAL` bzw. vergleichen zeilenendenunabhaengig.

---

## 3. Testplan

| Ebene | Datei | Inhalt |
|---|---|---|
| Rust | `crates/dc-git/src/clone_tests.rs` | `validate_clone_url` (alle Formen, `-u...`, `ext::sh -c ...`, `fd::`, `foo::bar`, leer, NUL, Steuerzeichen, relativ, `ftp://`, Userinfo -> `display_url`, Warnungen); `derive_repo_directory_name` (HTTPS mit/ohne `.git`, `/` am Ende, Query/Fragment, `ssh://` mit Port, SCP, verschachtelte GitLab-Gruppen, lokaler Pfad, Windows-Pfad, Userinfo, `%20`, reservierter Name `con`, nur `.git`); `parse_clone_progress_line` (alle Phasen, Prozent, unbekannt); `classify_clone_failure` (jede Art); `resolve_clone_destination` (`~`, relativ, `..`, reservierter Name, abschliessender Punkt, eine/zwei fehlende Ebenen, Symlink-Elternordner wird kanonisiert, Ziel ist Symlink) |
| Rust | `crates/dc-git/src/clone_run_tests.rs` | echte Clones gegen `file://`-Bare-Repo mit 3 Commits: Standard (`rev-list --count == 3`), Shallow `depth=1` (`== 1`, `is-shallow-repository == true`), Ziel nicht leer -> Ablehnung vor Start (Inhalt unveraendert), Ziel leer -> Erfolg, fehlende Elternebene wird angelegt, Abbruch waehrend eines laufenden Clones (lokaler Loopback-`git daemon` bzw. langsamer Transport ueber ein Repo mit vielen Objekten; Prozess beendet, neuer Ordner weg, vorher leerer Ordner leer, angelegter Elternordner weg), nicht existierendes Remote -> `RepositoryNotFound` ohne Rest-Ordner, Redaction (`https://user:SECRET@127.0.0.1:<port>/x.git` gegen geschlossenen Port: `SECRET` weder in Events noch in `DcError`), Fehlermeldung ohne Fortschrittsprotokoll, `depth` 0/zu gross, Registry (doppelte ID, cancel unbekannt -> false, leer nach Erfolg/Fehler/Abbruch, `cancel_all_and_wait`), URL-History (Dedupe, Max 20, Userinfo entfernt auch beim Laden, Leeren) |
| Rust | `crates/dc-core/src/clone_authorization.rs` (tests) | autorisieren, pruefen (auch Unterordner), widerrufen, Persistenz ueber Neuladen, Sitzungsfreigabe, vertrauter Workspace zaehlt, `remote://`-Trust zaehlt nicht, Symlink- und `..`-Umgehung abgelehnt, fehlender Ordner normalisiert lexikalisch |
| Rust | `apps/ide/src-tauri/src/git_clone_trust_tests.rs` | `git_clone_start` ohne Freigabe -> `PermissionDenied` (Ziel nicht angelegt); mit Sitzungsfreigabe / persistierter Freigabe / vertrautem lokalem Workspace -> Erfolg; vertrauter `remote://`-Workspace -> `PermissionDenied`; Ordner aus `pick_folder_dialog`-Pfad (Workspace nicht vertraut, keine Freigabe) -> `PermissionDenied`; `git_clone_cancel` unbekannt -> `false`; Registry leer nach Erfolg, Fehler, Abbruch; `validate_target` nicht freigegeben -> `unchecked`, freigegeben -> echter Zustand; Default-Verzeichnis aus Settings / aktivem Projekt / Home |
| Rust | `apps/tauri-bridge/src/git_clone.rs` (tests) | Guard ohne/mit Freigabe, cancel unbekannt |
| Rust | `menu.rs` (bestehend) | `git.clone` vorhanden (seit `033` getestet; Test bleibt) |
| Script | `scripts/check-ipc-wiring.mjs` | Clone-Guard-Pflicht, native Bestaetigung, `forbiddenInDetached`; Gegenprobe: Guard bzw. Bestaetigung voruebergehend entfernen -> Skript schlaegt fehl (Protokoll im Nachtrag) |
| Vitest | `packages/git-browser/src/clone/clone-repository-dialog.spec.ts` | Ableitung folgt der URL, manuelle Aenderung bleibt, Ordner-Button aktiviert die Ableitung wieder; Shallow schaltet Zahlenfeld, ungueltige Tiefe sperrt `Clone`, `depth` uebergeben/weggelassen; History (Dedupe/Max/Userinfo ueber Helfer, Combobox Tastatur `Alt+ArrowDown`/Pfeile/Enter/Escape, `Clear History`); `git clone ` und Leerzeichen beim Einfuegen; Live-Validierung entprellt, veraltete Antwort verworfen; Fehleranzeige je `CloneFailureKind`; Fortschritt + `Cancel Clone`; Escape waehrend Clone fragt, Weiterlaufen/Abbrechen; Freigabe abgelehnt -> Meldung, Dialog offen; Focus-Trap (Tab/Shift+Tab) und Fokus-Rueckgabe; axe hell/dunkel |
| Vitest | `apps/ide/src/app/clone-repository-entry.spec.ts` | `git.clone`, Welcome-Button und Projekt-Switcher oeffnen den Dialog-Request; kein Terminal-Toast mehr; Abschluss ohne Projekt oeffnet (`loadProjectAtPath(path,false)`), mit Projekt `Open`/`Attach`/`Close`; Bestandstest, der den alten Stub absichert, wird begruendet ersetzt |
| Vitest | `packages/tauri-adapters` Vertragstests | jeder neue `git_clone_*`-Command mit Argumentnamen; `git_clone` gibt es nicht mehr |
| Vitest | Settings | `defaultCloneDirectory` Default/Normalisierung/Export-Import, Feld-Component (Ordner-Button) |
| Desktop-E2E | `e2e/desktop/clone-repository.spec.ts` | Schritte 1-7 aus dem Prompt gegen `file://`-Bare-Repo mit 3 Commits, App ohne Workspace (Treiber-Erweiterung `workspaceRoot` optional, Boot wartet dann auf den Welcome-Screen), Basisfreigabe ueber `initialConfigFiles` (`clone-destinations.json`) + `ide_settings.json` mit `defaultCloneDirectory` (kein echtes Home), Schritt 6 mit `DC_DESKTOP_E2E_CLONE_AUTHORIZE=deny`; zusaetzlich Abbruch (langsamer Loopback-Transport) und Recent-Projects-Eintrag im isolierten Config-Verzeichnis |
| Desktop-E2E | `e2e/desktop/remote-workspace.spec.ts` | `git_clone_start` statt `git_clone`, weiter Ablehnung |
| Gate | `pnpm check`, Vitest in einem Worker, Rust + Desktop mit `GIT_CONFIG_GLOBAL=<win-gitconfig>` | komplett |

Randfaelle aus der Checkliste, ausdruecklich im Plan: Pfade mit Leerzeichen/Umlaut/`#`/`&` (Ziel- und Quellpfad im Rust-Test und im E2E-Ziel `Klon Ü#&`), leeres Remote-Repository (Clone gelingt mit Gits Warnung, `.git` vorhanden, Projekt oeffnet leer - Checkliste 18 "Clone ohne Inhalt": Erfolg wird gemeldet, weil das Repository wirklich angelegt wurde; der Dialog zeigt Gits Hinweis "empty repository"), ungueltige URL, Ziel ist Datei, Ziel nicht leer, Windows-Pfadtrenner in Assertions normalisiert, `core.autocrlf=true` (Windows-Simulation).

---

## 6. Nachtrag nach der Umsetzung

### 6.1 Abweichungen vom Entwurf

| Thema | Entwurf | Umsetzung | Grund |
|---|---|---|---|
| Fehlerschluessel `errors.clone.<kind>` | `format!` | Literal je Art (`CloneFailureKind::message_key`) | `pnpm i18n:check` erkennt nur Literale als benutzt |
| Registry | Map | `Vec` + RAII-Eintrag `CloneRegistration` (entfernt sich bei Erfolg, Fehler, Abbruch und Panic) | `const fn new()` fuer `static`, kein `LazyLock` noetig |
| Ziel beanspruchen | Git legt an | Rust legt den Zielordner vor dem Prozessstart mit `create_dir` an (atomar), Git klont in den leeren Ordner | Das Cleanup darf dann sicher `remove_dir_all` ausfuehren: alles im Ordner stammt von diesem Clone (TOCTOU, Checkliste 26) |
| Freigabe-Ordner mit fehlender Ebene | - | `git_clone_authorize_parent` gibt auch einen noch fehlenden Ordner frei, wenn sein Elternordner existiert (z. B. `~/DevCommanderProjects` beim ersten Clone) | sonst muesste der Nutzer beim ersten Clone das ganze Home-Verzeichnis freigeben |
| Security Center | Erweiterung der Trust-Ansicht | eigene kleine Komponente `dc-clone-destination-grants` im Tab `Trust`; damit `security-diagnostics-panel.component.ts` unter seinem Cap bleibt, wandern zwei Konstantenlisten nach `security.models.ts` (Cap sinkt von 1.277 auf 1.262) | 1.000-Zeilen-Gate |
| Settings-Sync | "mitziehen" | `defaultCloneDirectory` wird beim Sync wie Binaerpfade entfernt (`MACHINE_SPECIFIC_PATH_KEYS`), Export/Import behalten ihn (A8). Beim Uebernehmen eines synchronisierten Profils faellt der lokale Wert auf "automatisch" zurueck | ein Pfad eines anderen Rechners waere falsch |
| `apps/tauri-bridge/src/git.rs` | - | `git_clone` entfernt, Cap von 1.383 auf 1.364 gesenkt | - |
| Dialog-Validierung | Feld `validatedKey` | Signal | Vitest-Befund: ein einfaches Feld machte die `computed`-Meldungen stale (Meldung "nicht leer" erschien nicht) |
| Init des Dialogs | `Promise.all` | jede Abfrage einzeln abgefangen | ein fehlendes Default-Verzeichnis darf den Dialog nicht brechen (Vitest-Befund mit Teil-Backend) |
| Hinweis `authenticationFailed` | - | ergaenzt um "Hosting-Dienste fragen auch bei nicht existierenden Repositorys nach einer Anmeldung" | GitHub antwortet bei unbekannten Repos ohne Anmeldung mal mit 404, mal mit Anmeldeaufforderung |

### 6.2 Gate-Gegenprobe (`scripts/check-ipc-wiring.mjs`, 2026-12-13)

1. `require_authorized_clone_destination(...)` in `git_clone_start` voruebergehend durch `dc_git::resolve_clone_target_or_error(...)` ersetzt -> `apps/ide/src-tauri/src/git_clone_commands.rs: clone command "git_clone_start" is missing the require_authorized_clone_destination guard`.
2. `confirm_clone_parent_natively(...)` in `git_clone_authorize_parent` voruebergehend entfernt -> `git_clone_authorize_parent must enforce native OS confirmation via confirm_clone_parent_natively`.
3. `"allow-git-clone-start"` voruebergehend in `detached-editor.toml` -> `forbidden permission "allow-git-clone-start"`.
Danach jeweils zurueckgesetzt; `pnpm ipc:check` PASSED (0 dead, 0 missing).

### 6.3 Handpruefung am echten Desktop-Binary (Debug-Build mit `desktop-e2e`, Playwright-Sonde, isoliertes Config-Verzeichnis, Ziele nur in Temp-Ordnern; Sonde nicht eingecheckt)

| Fall | Ergebnis |
|---|---|
| Oeffentliches HTTPS-Repo `https://github.com/octocat/Hello-World.git` ohne Projekt | Clone in 0,6 s, Projekt oeffnet sich, `git rev-list --count HEAD` = 3 |
| Abbruch waehrend `Receiving objects` (`https://github.com/git/git.git`, bei 1 % von 426.209 Objekten) | Hinweis "The clone was cancelled. Nothing was left behind.", Zielordner entfernt, kein `git-remote-https`/`index-pack`-Prozess mehr |
| App beenden waehrend `Receiving objects` (git.git) | App beendet, Zielordner nach < 1 s entfernt, kein Git-Prozess uebrig |
| Falsche URL `https://github.com/octocat/this-repo-does-not-exist-034.git` | Fehlerblock "Repository not found" mit Hinweis und Gits Meldung, Eingaben bleiben |
| Unbekannter Host `https://nohost.invalid/x/y.git` | "Server not reachable" mit Hinweis |
| Ordner-Button | Nativer Dialog nicht automatisierbar; im E2E-Build ueber `DC_DESKTOP_E2E_CLONE_PICK_DIRECTORY` bedienbar, Vitest deckt die UI-Logik ab. **Erledigt - vom Eigentuemer von Hand getestet (2026-12-13)** (nativer Dialog von Hand) |
| Privates Repo ueber SSH-Agent | **Erledigt - vom Eigentuemer von Hand getestet (2026-12-13)** (braucht eigene Zugaenge) |
| Nativer Freigabe-Dialog (Text, Knoepfe) | **Erledigt - vom Eigentuemer von Hand getestet (2026-12-13)** (im E2E deterministisch beantwortet) |

### 6.4 Nachweise

- Rust: `crates/dc-git/src/clone_tests.rs` (14), `clone_run_tests.rs` (9, echte Clones, leeres Remote-Repository wird geklont und als solches gemeldet, Abbruch gegen haengenden Loopback-Socket inkl. Nachweis, dass die Verbindung von `git-remote-http` geschlossen wurde), `crates/dc-core/src/clone_authorization.rs` (3), `settings_sync_secrets.rs` (1 neu), `apps/ide/src-tauri/src/git_clone_trust_tests.rs` (4), `apps/tauri-bridge/src/git_clone.rs` (1). Alle auch mit `GIT_CONFIG_GLOBAL=<win-gitconfig>` gruen.
- Vitest: `clone-repository-dialog.spec.ts` (12), `clone-repository-entry.spec.ts` (5), `clone-adapter-contract.spec.ts` (1), `clone-settings-and-grants.spec.ts` (3); zusammen mit Nachbar-Specs in einem Worker gruen.
- Desktop-E2E: `e2e/desktop/clone-repository.spec.ts` (2 Tests, Schritte 1-7 plus Abbruch, Recent Projects, URL-History, Trust-Abfrage, direkter IPC-Umgehungsversuch); mehrfach gruen, auch mit simulierter Windows-Git-Konfiguration; `remote-workspace.spec.ts` und `git-context-menu.spec.ts` weiter gruen.
- axe: `e2e/clone-repository-a11y.spec.ts` (Web-Vorschau): 0 kritische/ernste Verstoesse in `islands-light`, `islands-dark`, `high-contrast-dark` (mit offener History-Liste und Fehlermeldungen); deutsche Beschriftungen bei 200 % UI-Zoom ohne abgeschnittenen Text.

### 6.5 Bekannte Grenzen

- Der native Freigabe-Dialog und der Ordner-Dialog sind im E2E-Build ueber Umgebungsvariablen beantwortet; ihr Aussehen ist nicht automatisiert geprueft.
- `git_clone_validate_target` meldet `parentNotWritable` unter Windows nur ueber das Read-only-Attribut (ACLs werden nicht ausgewertet); der echte Fehler kommt dann beim Start.
- In der Standalone-Git-Browser-App gibt es kein Security Center; persistierte Freigaben sind dort nicht widerrufbar (sie liegen im selben Config-Verzeichnis wie die der IDE und erscheinen dort).
- Initial-Bundle nach `034`: `1.448.693` Bytes (`main` `1.356.880` + `styles` `91.813`), `+1.397` Bytes, 0 Budget-Warnungen (`pnpm check`).

---

## 7. Nachtrag: Abnahme Runde 1 (Stand e82f5b1) und CI-Prüflauf 49060588838

### 7.1 Wesentlich

- **L1 Identitätssicheres Cleanup** (`crates/dc-git/src/clone_run.rs`, `CloneCleanup`, `probe_path`, `remove_entry`):
  - Beim Beanspruchen merkt sich Rust die Identität des Zielordners. Unix: Gerät und Inode. Windows: Erstellzeit, dazu keine Reparse Points; das stabile `std` hat dort keine Datei-ID.
  - Beim Aufräumen wird `symlink_metadata` geprüft. Ist das Ziel inzwischen ein Link, eine Junction, eine Datei oder ein anderer Ordner, wird **nichts** gelöscht und der Ordner als `leftover` (Grund `changed`) gemeldet.
  - Stimmt die Identität, wird der Ordner zuerst unter einen privaten Namen daneben umbenannt (`.dc-clone-cleanup-<pid>-<nanos>`) und noch einmal geprüft. Ein Tausch zwischen Prüfung und Löschen kann die Löschung so nicht umlenken; bei Abweichung wird zurückbenannt.
  - Gelöscht wird ohne Link-Verfolgung: Dateien und Links werden entfernt, echte Ordner per `remove_dir_all`, das Links im Inneren nicht folgt.
- **Gits eigenes Junk-Cleanup:** Bei SIGTERM bzw. beim Programmende nach einem Fehler entfernt `git clone` Arbeitsbaum und Git-Verzeichnis selbst, und zwar über den Pfad (`remove_junk`). Der Abbruch beendet Git deshalb jetzt sofort mit **SIGKILL** auf die Prozessgruppe (Windows: `taskkill /T /F` wie bisher). Gits Handler läuft dann nicht, es greift allein das identitätssichere Cleanup.
- **Restrisiko nach Fehlschlag (nicht nach Abbruch):** Nach einem Fehlschlag (Netz, Auth) räumt Git weiterhin selbst über den Pfad auf, bevor unser Cleanup prüft. Ein Angreifer bräuchte dafür Schreibrechte im Elternordner während des Clones, also denselben Nutzer. Das ist Gits Verhalten und hier nicht abschaltbar (kein Schalter für `remove_junk`); dokumentiert.
- **Tests:**
  - `cancel_never_follows_a_symlink_swapped_in_for_the_destination` (Unix; neu angelegtes und vorher leeres Ziel, Tausch gegen einen Symlink auf `victim/` während des laufenden Clones, `victim/precious.txt` bleibt, `leftoverReason = changed`).
  - Unter Windows wirken dieselben Prüfungen über das Reparse-Point-Attribut. Ein Junction-Test ist nicht eingebaut, weil `std` keine Junctions anlegen kann; begründet statt Fremdcrate.

### 7.2 Gering

- **L2 Fremde Dateien:**
  - Regel (Stand Runde 1, **in Runde 3 korrigiert**, siehe Abschnitt 9): Gelöscht wurden `.git` und die obersten Einträge laut Index. Das war nicht dateigenau: Ein fremder Eintrag in einem Ordner, den auch das Repository hat, ging mit dem Ordner verloren, und ohne Index (mitten im Checkout) blieb zu viel stehen. Seit Runde 3 wird dateigenau gelöscht.
  - Den Ordner selbst entfernt das Cleanup nur, wenn dieser Aufruf ihn angelegt hat und er danach leer ist. Ein vorher leerer Ordner bleibt bestehen.
  - Was bleibt, meldet der Dialog: `clone.leftover.foreign` / `.changed` / `.failed`.
  - Lehnt Git ein Ziel mit "already exists and is not an empty directory" ab (Inhalt nach unserer Prüfung erschienen), räumt das Cleanup gar nicht auf.
  - Tests: `cancel_keeps_files_someone_else_wrote_into_the_destination`, `cleanup_removes_only_git_data_and_checked_out_entries`.
- **L3 Einheitliche Validierung** (`validate_clone_target`): Für nicht freigegebene Eltern gibt es nur lexikalische Auskünfte (relativ, `..`, ungültiger oder versteckter Name). Sonst immer `unchecked` mit `parentToAuthorize` = Elternordner wie eingegeben, unaufgelöst. Existenz, Datei-statt-Ordner und Symlink-Ziele werden nur innerhalb freigegebener Ordner gemeldet; den realen Pfad zeigt der native Dialog. Test: `validation_of_unreleased_folders_is_uniform_and_unresolved`.
- **L4 Standalone-App:**
  - Neues Vitest-Ziel für `apps/git-browser-app` (`angular.json` `test`, `tsconfig.spec.json`, `src/test-setup.ts`), eingehängt in `pnpm test` und damit in `pnpm check`.
  - Test `src/app/app.spec.ts`: Button öffnet den Dialog, ein Clone über das In-Memory-Backend lädt danach das Repository in den Git-Browser und das Pfadfeld.
  - Ein Spec in `apps/ide` hätte die App importieren müssen; das verbietet `boundaries:check` zu Recht.
  - Der Bridge-Test läuft im Gate: `cargo test --workspace` baut `dc-tauri-bridge` durch Feature-Vereinigung mit `git`, im `pnpm check`-Log ist `git_clone::tests::clone_start_requires_a_released_parent...` ok.
- **L5 Fokus:** Beim Start geht der Fokus auf `Cancel Clone`, nach Erfolg mit Projekt auf `Open`, nach Abbruch oder Fehler auf das URL-Feld. Test: "moves the focus to Cancel Clone while cloning and to Open or the form afterwards".
- **L6 Paralleler Elternordner:** `create_dir(parent)` mit `AlreadyExists` und echtem Ordner wird akzeptiert. Der Ordner gilt dann nicht als von diesem Aufruf angelegt, entfernt wird er nur, wenn er von diesem Aufruf stammt und leer ist. Test: `two_clones_into_the_same_missing_parent_both_succeed` (5 Runden).
- **L7 Hauptfenster schließen:** Wird das Hauptfenster zerstört (`WindowEvent::Destroyed`, Label `main`), werden alle laufenden Clones abgebrochen (`on_window_destroyed` → `CloneRegistry::cancel_all`, jeder Clone räumt selbst auf); abgelöste Editor-Fenster brechen nichts ab. Test: `closing_the_main_window_cancels_running_clones_detached_windows_do_not`.
- **Reichweite einer Freigabe** (Annahme ohne Rückfrage, Entscheidung des Orchestrators für die sicherere Variante):
  - (a) Versteckte Pfadsegmente unterhalb des freigegebenen Ordners werden abgelehnt (`is_clone_parent_authorized`). Ein ausdrücklich freigegebener versteckter Ordner gilt als eigene Wurzel.
  - Der Zielname selbst darf nie mit `.` beginnen (`errors.clone.destination.hidden`), restriktiv, weil `~/.config/<tool>`, `~/.ssh` u. a. gerade über den letzten Namen erreicht würden. `derive_repo_directory_name` entfernt führende Punkte (`.github.git` → `github`).
  - (b) Dateisystem-, Laufwerks- und UNC-Stamm werden nie freigegeben (`errors.clone.grant.tooBroad`, auch nicht über den Ordner-Dialog). Das Home-Verzeichnis und versteckte Ordner werden nur mit `MessageDialogKind::Warning` und klarem Warntext freigegeben (`clone_grant_warning`).
  - Das Default-Verzeichnis schlägt nie das Home-Verzeichnis vor: Liegt das aktive Projekt direkt in `~`, gilt `~/DevCommanderProjects`.
  - (c) Tests: `hidden_folders_below_a_released_folder_and_root_grants_are_refused` (dc-core), IDE-Test in `session_grant_persisted_grant_and_trusted_workspace_each_allow_a_clone` (`~/.config/git` und `.hidden-clone` abgelehnt), `hidden_destination_names_are_refused_and_never_derived`.
- **Nebenbefund Query-Strings:** `CloneUrlInfo.query` wird in jeder Zeile an die UI geschwärzt; `display_url` (History, Fertig-Meldung) enthält weder Query noch Fragment. Test: `query_strings_never_reach_the_history_progress_or_errors`.

### 7.3 CI-Prüflauf 49060588838

- **Windows, Rust `cancelling_a_running_clone_stops_git_and_its_helper_and_cleans_up`:**
  - Ursache: Der Test brach nach einer festen Wartezeit (400 ms nach dem Anlegen des Ziels) ab. Auf dem Windows-Runner war `git-remote-http` da noch gar nicht verbunden. Es gab also keine Verbindung, die hätte schließen können.
  - Beleg: Der Produktabbruch beendet den Helfer unter Windows. Der Windows-Desktop-E2E-Job desselben Laufs war grün, und sein Schritt prüft `closedConnections === connections` nach `Cancel Clone`.
  - Korrektur: Der Test wartet jetzt, bis der Server eine Verbindung angenommen hat (bis 30 s), prüft das ausdrücklich und bricht erst dann ab. Die Assertion bleibt unverändert.
- **Ubuntu, Desktop-E2E Zeile 169 (Fokus im URL-Feld):** Die Vermutung "WebKitGTK" aus Runde 1 war **falsch**. Die richtige Ursache steht in 8.1 (L2).

---

## 8. Nachtrag: Abnahme Runde 2 (Stand 2b73ee2) und CI-Lauf 49064652670

### 8.1 Wesentlich

- **L1 Halber Ordner nach Abbruch im Checkout** (Regression aus Runde 1):
  - Ursache: Während des Checkouts hält Git nur `index.lock`; den Index gibt es erst am Ende. Die Namen kamen aber aus dem Index.
  - Jetzt (`checked_out_top_level_names`): Die obersten Namen kommen aus dem Baum von `HEAD`, den Git vor dem Checkout setzt (`git --git-dir=<…>/.git ls-tree --name-only -z HEAD`, gehärtet), plus der Index, falls er schon geschrieben ist. Vor `HEAD` gibt es noch keine ausgecheckten Dateien.
  - Die Regel für fremde Dateien bleibt einheitlich für neue und vorher leere Ziele: Was nicht aus diesem Klon stammt, bleibt. Ein neu angelegter Ordner wird entfernt, wenn danach nichts übrig ist.
  - Tests:
    - `cleanup_mid_checkout_removes_the_checked_out_files_without_an_index`: deterministisch, Zustand wie mitten im Checkout (Dateien da, `HEAD` gesetzt, nur `index.lock`), für neues, vorher leeres und geteiltes Ziel.
    - `cancelling_in_the_middle_of_the_checkout_leaves_no_half_folder`: echter Abbruch eines Clones mit 20.000 Dateien, sobald `index.lock` und die ersten Ordner existieren, für neues und vorher leeres Ziel. Der Test prüft, dass der Abbruch wirklich mitten im Checkout lag.
- **L2 Onboarding-Wizard statt WebKitGTK** (die Vermutung aus 7.3 war falsch):
  - Ursache: Beim ersten Start ohne Workspace öffnet sich der Einrichtungsassistent automatisch (`workbench-effects.helper.ts`). Die Spec klickte den Welcome-Button per Skript durch dieses Modal hindurch, also in einem Zustand, den kein Nutzer erreicht.
  - **Produkt:** Es ist immer nur ein Modal offen.
    - `WorkbenchCloneService.open()` schließt einen offenen Assistenten. Er wird dabei nicht als erledigt markiert und kommt beim nächsten Start wieder; die ausdrückliche Wahl des Nutzers gewinnt.
    - Der Assistent öffnet sich nicht automatisch, wenn schon ein Clone-Dialog offen ist.
    - Test: "one modal at a time: Clone closes the first-run wizard instead of stacking on it".
  - **Spec, echter Nutzerablauf:**
    - Sie wartet auf den Assistenten, öffnet `Git > Clone...` aus dem nativen Menü und prüft, dass genau ein Modal offen ist.
    - Danach schließt sie den Dialog mit `Cancel` und klickt erst dann den nun freien Welcome-Button.
    - Ein Vorbelegen von `onboardingCompleted` hätte den realen Erststart verdeckt; deshalb diese Variante.

### 8.2 Gering

- **L3 Verschwiegenheit auch bei Start und Freigabe:**
  - `dc_git::authorize_clone_target` wird von beiden Guards genutzt. Zuerst laufen die lexikalischen Prüfungen, dann die Freigabeprüfung.
  - Für nicht freigegebene Ordner kommt immer `errors.clone.destinationNotAuthorized` mit `params.path` = Elternordner wie eingegeben, nie aufgelöst.
  - `parentMissing`/`parentIsFile` gibt es nur innerhalb einer Freigabe.
  - `resolve_clone_parent_for_grant` antwortet bei fehlenden Ebenen oder einer Datei einheitlich mit `errors.clone.grant.unavailable`.
  - Test: `the_clone_guard_discloses_nothing_about_unreleased_folders`.
- **L4 Ehrliche Meldung nach Git-Fehlschlag:**
  - Ist das Ziel nach einem Fehlschlag (nicht nach einem Abbruch) vertauscht, lautet der Grund `changedAfterGitCleanup` statt `changed`. Text: Git hat dort vor dem Beenden seine Dateien über den Namen entfernt; Dev Commander hat den Ordner nicht weiter angefasst; bitte prüfen.
  - Test: `a_failure_after_a_swapped_destination_never_claims_it_was_left_untouched`.
  - **Eigentümer-Punkt, Restrisiko:** Gits eigenes `remove_junk` nach einem Fehlschlag folgt einem untergeschobenen Link. Voraussetzung ist Schreibrecht im Elternordner während des Clones. Außerdem löscht Gits `remove_junk` nach einem Fehlschlag im vorher leeren Ziel den gesamten Inhalt, also auch Dateien, die jemand anders während des Clones dort abgelegt hat (nicht nur über Links). Die Alternative wäre ein Umbau auf `git init` + `fetch` + `checkout`: kein `remove_junk`, Cleanup vollständig und dateigenau in Rust. Laut Entscheidung des Orchestrators gibt es diesen Umbau in 034 nicht.
- **L5 Ordner-Dialog mit denselben Regeln:**
  - `git_clone_pick_directory` (IDE und Bridge) lehnt Wurzeln ab.
  - Home, Ordner oberhalb von Home (`/Users`, `/home`, `C:\Users`) und versteckte Ordner werden erst nach dem nativen Warn-Dialog freigegeben (Ablehnung → keine Freigabe).
  - `clone_grant_warning` warnt jetzt auch für Vorfahren von Home.
  - Test: `release_warnings_cover_home_its_ancestors_and_hidden_folders`.
- **L6 Schreibgeschützter Elternordner bzw. offene Handles:**
  - Lässt sich der Ordner nicht beiseite benennen, arbeitet das Cleanup an Ort und Stelle und prüft die Identität vor jedem einzelnen Löschschritt erneut.
  - Bleibt `.git` übrig, lautet der Grund `failed` statt `foreign`.
  - Test: `cleanup_works_in_place_when_the_parent_is_not_writable` (Unix, chmod 555).
  - Restfenster: Im In-place-Fall kann ein Tausch zwischen Prüfung und Löschen eines Eintrags theoretisch einen Eintrag hinter einem Link treffen. Dafür braucht es dasselbe Schreibrecht wie in L4.
- **L7 Fokus-Nachführung:** Nur noch, wenn der Fokus nicht im Dialog liegt (z. B. `body`). Eine Schaltfläche, die der Nutzer schon gewählt hat, behält den Fokus. Test: "after loading the defaults the URL gets the focus only if the focus is not in the dialog".

### 8.3 Nur Liste

- `git-context-menu.spec.ts:283` (Ubuntu, einmal fehlgeschlagen, im Retry grün): Rollback nach Unstash; die Datei war nach 15 s noch nicht zurückgesetzt. Ein eindeutiger, kleiner Timing-Wettlauf ist im Code nicht erkennbar (die Spec wartet auf den aktivierten Bestätigungsknopf); nicht geändert, Nebenbefund.
- Windows-Identität nur über die Erstellzeit; die Versteckt-Regel deckt `~/Library` und `AppData` nicht ab (die Home-Warnung fängt die Freigabe von `~` ab, nicht aber Unterordner).
- `crates/dc-git/src/clone.rs` überschritt mit den Änderungen das 1.000-Zeilen-Gate. Zielordner-Logik (Auflösung, Guard-Entscheidung, Freigabe, Warnungen, Default, Validierung) liegt jetzt in `clone_target.rs` und wird aus `clone.rs` re-exportiert.
- Initial-Bundle nach Runde 2: `1.449.200` Bytes (`main` `1.357.387` + `styles` `91.813`), 0 Budget-Warnungen.

---

## 9. Nachtrag: Abnahme Runde 3 und Abschlusskorrektur (HEAD 9b338d6)

034 wird als "Teilweise" geschlossen. Korrigiert wurden nur zwei Punkte.

### 9.1 CI Verify windows-latest (clippy `unused_mut`)

- Ursache: In `clone_tests.rs` (`the_clone_guard_discloses_nothing_about_unreleased_folders`) stand `let mut targets`; das `push` lag nur unter `#[cfg(unix)]`, unter Windows wurde `mut` deshalb als unnötig gemeldet. Jetzt bindet ein `#[cfg(unix)]`-Block den Vec neu, ohne `mut` außerhalb.
- Alle `#[cfg(unix)]`/`#[cfg(windows)]`-Stellen aus 034 wurden per Code-Lektüre geprüft (`clone_run.rs`, `clone_target.rs`, `clone_cleanup.rs`, `clone_tests.rs`, `clone_run_tests.rs`, `clone_authorization.rs`, IDE, Bridge). Befund:
  - Windows-only-Imports stehen in den Funktionsrümpfen.
  - Kein Helfer wird nur von Unix-Tests benutzt.
  - Der neue Reparse-Point-Helfer hat für Nicht-Windows einen `_meta`-Parameter.
- Ein lokaler Windows-clippy-Lauf war nicht möglich. Das Target `x86_64-pc-windows-msvc` ist installiert, aber `ring` (Abhängigkeit von `dc-core`) braucht zum Bauen Windows-C-Header (`assert.h`); weder `cargo-xwin` noch `clang-cl` oder MinGW sind vorhanden.

### 9.2 Datenverlust: Cleanup löschte fremde Dateien in Repository-Ordnern

- **Ursache:** Das Cleanup löschte jeden obersten Namen des `HEAD`-Baums rekursiv; ein fremdes `d9/foreign-mine.txt` ging mit `d9` verloren. Der Dialog meldete dazu "kept" bzw. "Nothing was left behind".
- **Neu (`crates/dc-git/src/clone_cleanup.rs`, eingebunden in `CloneCleanup::clean_destination`):**
  - Dateigenau: Gelöscht werden nur Pfade aus `git ls-tree -r -z --full-tree --name-only HEAD` und (falls vorhanden) `git ls-files -z`, gehalten als `HashSet`, plus `.git`.
  - Danach werden nur noch **leere** Ordner von unten nach oben entfernt.
  - Ein neu angelegtes Ziel verschwindet nur, wenn es danach leer ist.
  - Die Meldung ist ehrlich: `foreign` nur, wenn außer fremden Dateien nichts übrig ist; `failed`, wenn Pfade des Klons nicht gelöscht werden konnten; `None` nur, wenn wirklich nichts bleibt.
- **Keine Link-Verfolgung:** Jeder Ordner auf dem Weg muss ein echter Ordner sein (`symlink_metadata`, kein Symlink, keine Junction, kein Reparse Point), geprüft pro Ordner und gecacht.
- **Exakte Namen (case-insensitive Dateisysteme):** Jeder Ordner wird einmal gelesen; gelöscht wird ein Pfad nur, wenn ein Eintrag mit genau diesem Namen existiert. Eine fremde Datei, die sich nur in Groß-/Kleinschreibung von einer noch nicht ausgecheckten Repository-Datei unterscheidet, bleibt.
  - Gewählt, weil `remove_file("d1/f1.txt")` auf macOS/Windows sonst die Datei `d1/F1.txt` treffen würde.
  - Eine Datei mit exakt gleichem Namen gehört dem Klon, denn Git schreibt genau diesen Pfad.
- **Gitlinks (Submodule):** Sie stehen als Pfad in `ls-tree -r` und sind im Arbeitsbaum leere Ordner. Entfernt werden sie nur per `remove_dir`, also nur leer, nie rekursiv.
- **Aufwand:** Pfade nach Ordner gruppiert, jeder Ordner höchstens einmal gelistet, die Kettenprüfung gecacht; linear auch bei 60.000 Dateien.
- **Nebenbei (3.4):** Scheitert das Zurückbenennen aus dem privaten Namen, meldet das Cleanup den Ort (`failed` mit dem privaten Pfad) statt still nichts.
- **Tests:**
  - `foreign_files_in_repository_folders_survive_the_cleanup`: fremde Datei in `d9/` und Groß-/Kleinschreibungs-Zwilling `d1/F1.txt`, je neues und vorher leeres Ziel, je nach vollständigem Clone und im Zustand mitten im Checkout.
  - `cancelling_in_the_middle_of_the_checkout_leaves_no_half_folder`: jetzt mit vier Varianten, darunter echter Abbruch mitten im Checkout eines Repos mit 20.000 Dateien und fremden Dateien in `d0/` und daneben. Es bleiben genau `d0/foreign-mine.txt` und `foreign-notes.txt` übrig, Grund `foreign`.
  - `gitlinks_are_removed_only_as_empty_folders`.

### 9.3 Restliste (nicht in dieser Korrektur)

- Onboarding-Eingaben gehen beim Öffnen des Clone-Dialogs ohne Rückfrage verloren (3.3).
- TOCTOU im In-place-Fallback unter Windows (3.5, theoretisch).
- Gits `remove_junk` nach einem Fehlschlag (Eigentümer-Punkt, siehe 8.2 L4): folgt untergeschobenen Links und löscht auch fremde Dateien im vorher leeren Ziel.

## 10. Abschluss durch den Orchestrator: Status "Teilweise"

Drei unabhaengige Abnahmerunden; keine war sauber. Runde 3 fand einen Windows-only-Clippy-Fehler (`unused_mut`, CI rot) und einen Datenverlust (das Cleanup nach `ls-tree HEAD` loeschte fremde Dateien in gleichnamigen Repository-Ordnern). Beides wurde nach Runde 3 in `aaa08be` behoben (dateigenaues Cleanup, cfg-sauberer Test), weil ein CI-Blocker und ein Datenverlust nicht auf `main` bleiben sollen. Die Korrektur hat der Orchestrator selbst kontrolliert (`pnpm check`, Desktop-E2E clone-repository / remote-workspace / git-context-menu, GitHub-CI auf dem Pruef-Branch `ci-check/prompt-033-034`); eine vierte unabhaengige Abnahme gab es nach den Regeln des Auftrags nicht.

Restliste (Grund fuer "Teilweise"):

1. Die Abschlusskorrektur `aaa08be` ist nicht unabhaengig abgenommen.
2. Oeffnen des Clone-Dialogs schliesst einen offenen Einrichtungsassistenten ohne Rueckfrage; dessen Eingaben (z. B. Keymap-Wahl, API-Key-Entwurf) gehen verloren (Abnahme Runde 3, 3.3).
3. Theoretisches TOCTOU-Fenster im In-place-Cleanup-Fallback unter Windows, wenn das Umbenennen wegen offener Handles scheitert (3.5).
4. Eigentuemer-Punkt: Nach einem Git-Fehlschlag (nicht nach einem Abbruch) raeumt Git selbst per `remove_junk` ueber den Pfad auf; das kann einem untergeschobenen Link folgen und loescht in einem vorher leeren Ziel auch fremde Dateien. Alternative: Umbau auf `git init` + `fetch` + `checkout` (Abschnitt 8/9).
5. ~~Handpruefung Eigentuemer: privates Repository ueber den SSH-Agent; nativer Ordner- und Freigabe-Dialog von Hand (Aussehen, Texte); Schliessen des Hauptfensters waehrend eines Clones am echten Fenster.~~ **Erledigt (2026-12-13): vom Eigentuemer von Hand getestet, ohne Befund.**
6. Windows-Identitaet des Zielordners nur ueber die Erstellzeit (stabiles `std` bietet keine Datei-ID).

Folge fuer die Reihenfolge: `035` braucht `034` als harte Abhaengigkeit und wird uebersprungen, solange `034` nicht in `prompts/done/` liegt.

## 11. Abnahme durch den Eigentuemer (2026-12-13)

Der Eigentuemer hat die Handpruefung (Punkt 5) ohne Befund durchgefuehrt und den Prompt abgenommen; er liegt jetzt in `prompts/done/`, `035` ist damit nicht mehr blockiert. Die Punkte 1 - 4 und 6 der Restliste bleiben als bekannte Luecken bestehen.
