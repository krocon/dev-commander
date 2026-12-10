# Prompt 035: Clone Repository Teil 2 - Hosting-Accounts (GitHub / GitHub Enterprise / GitLab), Repository-Browser & authentifizierter Clone

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `docs/ui-spec.md`, `prompts/AUFTRAG.md`, `prompts/done/034-*.md` samt Design-Notiz.
> **Prioritaet:** P1 (ohne Accounts muss jede Clone-URL von Hand aus dem Browser kopiert werden; private Repos ueber HTTPS scheitern ohne Credential-Helper)
> **Abhaengigkeiten:** `034` (Pflicht, muss in `prompts/done/` liegen). `033` empfohlen (liefert die Icons `github`/`gitlab` und den Remote-URL-Parser `hosting_links.rs`); ist `033` noch offen, entstehen Icons und Host-Parser hier und `033` verwendet sie wieder.
> **Groesse:** L
> **Ersetzt:** den Account-/Repository-Browser-Teil von `.prompts/087-clone-repository-dialog-and-vcs-accounts.md`.
> **Betroffene Bereiche:** `crates/dc-git`, `crates/dc-core`, `crates/dc-ai` (nur Keyring-Wiederverwendung), `apps/tauri-bridge`, `apps/ide/src-tauri`, `apps/git-browser-app`, `packages/tauri-adapters`, `packages/ui-kit` (Icons, i18n), `packages/git-browser`, `packages/ide-workbench` (Settings), `apps/ide`, `scripts/check-ipc-wiring.mjs`, `e2e/desktop`.

---

## 0. Vorlage

Linke Sidebar des `Clone Repository`-Dialogs von PyCharm/WebStorm (Gesamtlayout siehe Prompt `034`, Abschnitt 0; Bild falls lokal vorhanden: `.vorlagen/ui/img_clone_repository.png`):

```text
| [git] Repository URL     |
|                          |
| [GH]  GitHub             |     <- Provider mit Marken-Icon
|       account-a          |     <- verbundene Accounts als gedimmte Unterzeilen
|       account-b          |
| [GH]  GitHub Enterprise  |
|       No accounts        |     <- ehrlicher Leerzustand
| [GL]  GitLab             |
|       No accounts        |
```

Die Vorlage zeigt nur die Ansicht `Repository URL`. Die Provider-Ansichten rechts orientieren sich am JetBrains-Verhalten und sind in 2.D beschrieben: ohne Account ein Anmelde-Zustand, mit Account eine durchsuchbare Repository-Liste ueber denselben Feldern `Clone into` und `Shallow clone ...` wie in `034`.

---

## 1. Ist-Zustand & Lueckenanalyse (zuerst im Code verifizieren)

1. **Es gibt kein Account-Modell.** `crates/dc-git/src/pr.rs` (`detect_pr_provider` `:121`, `list_pull_requests` `:147`, `run_pr_cli` `:629`) und `crates/dc-git/src/gist.rs` (`execute_create_gist` `:195`) rufen `gh` / `glab` nur fuer das **aktuell geoeffnete** Repo auf. Keine Liste verbundener Accounts, kein Token-Login, kein Abruf der Repositories eines Accounts.
2. **`crates/dc-git` kann weder HTTP noch Keyring.** `crates/dc-git/Cargo.toml` haengt nur an `dc-core`, `regex`, `serde`, `serde_json`, `ts-rs`. `reqwest` ist Workspace-Dependency (`Cargo.toml:110`, `rustls-tls`) und wird von `dc-core` bereits genutzt.
3. **Der OS-Keyring liegt in `dc-ai`.** `SecretStore`-Trait und `OsKeyringStore` in `crates/dc-ai/src/credentials.rs:20-24, 176` (Service `dev.devcommander.ai-keys`; `validate_secret_account` `:27` erlaubt als Account-Schluessel nur Namen im Stil von Umgebungsvariablen). MCP nutzt ihn ueber einen Adapter (`crates/dc-ai/src/mcp.rs:19`). **Kein dritter Keyring-Code:** im Design-Dokument entscheiden zwischen (a) Trait in `dc-git` + Adapter in der App-Schicht nach dem MCP-Muster oder (b) Verschieben des generischen Keyrings nach `dc-core`; eigener Service-Namespace fuer VCS-Tokens.
4. **Praezedenzfall fuer "Secret speichern vom Welcome-Screen":** `onboarding_save_provider_key` steht in `DANGEROUS_COMMANDS` und nutzt den Guard `require_welcome_or_trusted_local_workspace` (`scripts/check-ipc-wiring.mjs:687-705`, `apps/ide/src-tauri/src/sync_onboarding_commands.rs:310-345`): erlaubt ohne offenes Projekt oder in vertrautem lokalem Workspace, gesperrt im Restricted Mode und bei Remote-Verbindung. Die Account-Commands dieses Prompts folgen demselben Muster.
5. **Icons fehlen:** `github` und `gitlab` sind nicht in `packages/ui-kit/src/icons/icon-registry.ts` (`pnpm icons:check` prueft jeden verwendeten `DcIconName`).
6. **Stand nach `034` (dort verifizieren):** Dialog mit `CLONE_SOURCE_PROVIDERS`-Registry und genau einer Quelle `Repository URL`; Clone-Engine mit `CloneOptions`, Fortschritt, Abbruch; Clone-Zielfreigabe; `CloneFailureKind::AuthenticationFailed` verweist bisher nur auf Credential-Helper / SSH-Agent.
7. **Settings:** `VersionControlSettings` hat (nach `034`) `defaultCloneDirectory`, aber kein bevorzugtes Protokoll und keine Account-Verwaltung.
8. **Redaction ist lueckenhaft fuer Hosting-Tokens:** das Muster in `crates/dc-core/src/security.rs:380` erkennt `ghp_` und `github_pat_`, aber weder die uebrigen GitHub-Praefixe noch GitLab-Tokens (`glpat-`).

---

## 2. Zielbild & Anforderungen

Ein Nutzer oeffnet `Clone Repository...`, waehlt links `GitHub`, sieht seine Repositories (aus einem per `gh` erkannten oder per Token verbundenen Account), tippt ein paar Buchstaben, waehlt ein Repo und klickt `Clone`. Private Repos funktionieren ueber HTTPS ohne zusaetzlichen Credential-Helper. Kein Token landet in `.git/config`, in der Prozessliste, in Logs oder in der WebView.

### A. Sicherheitsmodell (verbindlich)

1. **Tokens verlassen Rust nie.** Kein IPC-Typ enthaelt ein Token-Feld in Antwort-Richtung; der einzige Weg hinein ist das Login-Command. Im Frontend lebt das eingegebene Token nur im `type="password"`-Feld bis zum Absenden (kein Signal-/Store-Zustand danach, kein Log, kein Toast).
2. **Speicherung:** Personal Access Tokens ausschliesslich im OS-Keyring. Account-Metadaten (ohne Secrets) atomar in einer eigenen Datei im App-Config-Verzeichnis - nicht in `settings.json`, nicht im Settings-Sync, nicht im Export.
3. **CLI-Accounts speichern nichts:** Bei per `gh`/`glab` erkannten Accounts bleibt das Token im Speicher der CLI und wird nur bei Bedarf geholt und nach Gebrauch verworfen.
4. **Authentifizierter Clone ohne Spuren:**
   - Token nie in der URL, nie in `argv` (Prozessliste), nie in `.git/config` des Klons.
   - Uebergabe nur prozesslokal, z. B. ueber umgebungsbasierte Git-Konfiguration (`GIT_CONFIG_COUNT` / `GIT_CONFIG_KEY_n` / `GIT_CONFIG_VALUE_n`) mit einem auf den Account-Host beschraenkten Credential-Helper oder ueber einen Askpass-Mechanismus. **Aktuelle Git-Dokumentation (`git-config`, `gitcredentials`) nachlesen**, Mindest-Git-Version pruefen und die Wahl im Design-Dokument begruenden - insbesondere, dass das Token bei einer Weiterleitung nicht an einen fremden Host geht.
   - Ein Token wird nur angehaengt, wenn Schema `https` ist und der Host der Clone-URL **exakt** dem Host des Accounts entspricht. Sonst laeuft der Clone unauthentifiziert wie in `034`.
5. **Server-URLs (GitHub Enterprise, selbst gehostetes GitLab):** nur `https://`; `http://` ausschliesslich fuer Loopback-Adressen (lokale Instanzen, Tests). Keine Userinfo, kein Pfad ausser einem optionalen Basis-Pfad, Host wird normalisiert. HTTP-Client mit Timeouts, begrenzter Antwortgroesse und ohne Weitergabe des `Authorization`-Headers an fremde Hosts bei Weiterleitungen.
6. **Antworten der Hosting-API sind nicht vertrauenswuerdig:** Clone-URLs aus der API laufen durch `validate_clone_url` (`034`) und muessen zum Account-Host passen; Namen und Beschreibungen werden als Text gerendert (kein HTML), Laengen begrenzt.
7. **Trust & Gate:** Alle Commands, die Zugangsdaten schreiben oder benutzen (Account hinzufuegen/entfernen, CLI-Erkennung mit Token-Abruf, Repository-Liste, authentifizierter Clone), stehen in `DANGEROUS_COMMANDS` und nutzen den Welcome-oder-vertraut-Guard aus Befund 1.4 (bzw. der Clone weiterhin den Clone-Guard aus `034`). `scripts/check-ipc-wiring.mjs` entsprechend erweitern; keines dieser Commands in `detached-editor.toml`. Im Restricted Mode zeigt der Dialog die Provider-Ansichten mit einem klaren Hinweis statt einer Fehlermeldung nach dem Klick.
8. **Redaction:** `dc_core::security::redact_secrets_in_text` muss GitHub- (`ghp_`, `gho_`, `ghu_`, `ghs_`, `github_pat_`) und GitLab-Tokens (`glpat-`) sowie `Authorization`-Header erkennen; fehlende Muster ergaenzen und testen.
9. **Keine fremden Bilder in der WebView:** Avatare nicht per `<img>` von Hosting-Servern laden (CSP nicht aufweichen); Initialen-Avatar genuegt.

### B. Rust-Core (`crates/dc-git`)

Neue Module `crates/dc-git/src/hosting/` (z. B. `accounts.rs`, `github.rs`, `gitlab.rs`, `cli_discovery.rs`), keine Datei ueber 1.000 Zeilen. Typen mit `ts_rs::TS` und `camelCase`.

1. **Modelle:**
   - `VcsHostingProvider`: `GitHub`, `GitHubEnterprise`, `GitLab`.
   - `VcsAuthSource`: `Cli`, `Token`.
   - `VcsAccountState`: `Ok`, `TokenInvalid`, `CliUnavailable`, `Unreachable`.
   - `VcsAccount { id, provider, host, apiBaseUrl, username, displayName, authSource, state }` - ohne Token.
   - `RemoteRepositorySummary { id, accountId, owner, name, fullName, description, cloneUrlHttps, cloneUrlSsh, defaultBranch, isPrivate, isFork, isArchived, updatedAt }`.
   - `RemoteRepositoryPage { items, nextCursor: Option<String>, rateLimitResetAt: Option<..> }`.
   - `HostingFailureKind`: `Unauthorized`, `InsufficientScope`, `SsoRequired`, `RateLimited`, `NotFound`, `Network`, `InvalidServerUrl`, `Other` (als `message_key`/`params` am `DcError`).
2. **API-Clients hinter einem Trait** (`HostingApi`), damit Tests ohne Netzwerk laufen. **Aktuelle REST-Dokumentation von GitHub und GitLab wirklich nachlesen** (Endpunkte, Paginierung, Versions-Header, Rate-Limits, Basis-URL von GitHub Enterprise Server und von `ghe.com`-Mandanten) statt aus dem Gedaechtnis zu implementieren:
   - Identitaet pruefen (aktueller Nutzer) beim Hinzufuegen und beim Revalidieren.
   - Repositories des Nutzers inkl. Organisationen/Gruppen, sortiert nach letzter Aktivitaet, **seitenweise** (Cursor aus der Paginierung der API), mit optionaler serverseitiger Suche. Niemals alle Seiten ungefragt in einem IPC-Aufruf laden.
   - Fehlerklassifikation nach `HostingFailureKind` aus Statuscode und Headern.
3. **CLI-Erkennung:** `discover_cli_accounts()` liest bei installiertem `gh` bzw. `glab` die angemeldeten Accounts (alle Hosts, mehrere Accounts je Host). Bevorzugt maschinenlesbare Ausgabe; die tatsaechlich unterstuetzten Flags ueber `--help` der installierten Version pruefen und im Design-Dokument festhalten. Aufruf mit `LC_ALL=C`, ohne Prompt, mit Timeout; fehlt die CLI oder ist niemand angemeldet: leere Liste, kein Fehler. Token-Abruf pro Bedarf ueber die CLI, Ausgabe nie loggen.
4. **Account-Store:** hinzufuegen (Token validieren, Nutzer ermitteln, Duplikate `provider+host+username` zusammenfuehren), entfernen (Keyring-Eintrag mitloeschen), auflisten, revalidieren. Secret-Zugriff ueber ein Trait, in Tests ein In-Memory-Store - Tests beruehren nie den echten Keyring des Entwicklers.
5. **Authentifizierter Clone:** `CloneOptions` um `account_id: Option<String>` erweitern; die Engine aus `034` bekommt die prozesslokale Token-Uebergabe aus A.4. `CloneFailureKind::AuthenticationFailed` unterscheidet danach "kein Account fuer diesen Host" (Hinweis: Account verbinden) von "Account-Token abgelehnt" (Hinweis: neu anmelden).

### C. Tauri IPC & Adapter

Neue Dateien (`apps/tauri-bridge/src/git_hosting.rs`, `apps/ide/src-tauri/src/git_hosting_commands.rs`); Registrierung in `lib.rs`, beiden `command_manifest.rs`, Permissions und `apps/git-browser-app`. Alle `async`; Netzwerk nicht im IPC-Thread blockieren.

- `git_hosting_list_accounts() -> DcResult<Vec<VcsAccount>>`
- `git_hosting_discover_cli_accounts() -> DcResult<Vec<VcsAccount>>`
- `git_hosting_add_token_account(provider, server_url: Option<String>, token: String) -> DcResult<VcsAccount>`
- `git_hosting_remove_account(account_id) -> DcResult<()>`
- `git_hosting_revalidate_account(account_id) -> DcResult<VcsAccount>`
- `git_hosting_list_repositories(account_id, query: Option<String>, cursor: Option<String>) -> DcResult<RemoteRepositoryPage>` (abbrechbar bzw. veraltete Anfragen werden verworfen)
- `git_clone_start` akzeptiert `accountId` in den Optionen (A.4).
- `GitBackendApi`, `TauriGitBackend`, `InMemoryGitBackend` erweitern. Die In-Memory-Variante liefert Beispiel-Accounts nur im Web-Modus und in Vitest; im Desktop-Pfad gibt es ohne echten Account den ehrlichen Leerzustand `No accounts`.
- `pnpm ipc:types:generate`; Adapter-Vertragstests; `pnpm ipc:check` ohne tote/fehlende Commands.

### D. UI (`packages/git-browser`, `packages/ui-kit`)

1. **Icons:** `github`, `gitlab` (und eine unterscheidbare Variante fuer GitHub Enterprise) als Offline-SVG in `icon-registry.ts`, falls nicht schon durch `033` vorhanden. Markenrichtlinien beachten (Logos unveraendert, nur als Kennzeichnung des Dienstes).
2. **Sidebar wie Vorlage:** drei weitere Quellen ueber die `CLONE_SOURCE_PROVIDERS`-Registry aus `034`: `GitHub`, `GitHub Enterprise`, `GitLab`. Unter jedem Provider die verbundenen Accounts als gedimmte Unterzeilen (bei Enterprise/Self-Hosted `host / user`) oder `No accounts`. Klick auf den Provider zeigt alle seine Accounts, Klick auf eine Account-Zeile filtert auf diesen Account. Account mit Problemzustand traegt ein Warn-Icon mit Text-Alternative.
3. **Provider-Ansicht ohne Account (Anmelde-Zustand):**
   - `Use Account from gh CLI` bzw. `glab CLI` - nur sichtbar, wenn die Erkennung mindestens einen Account gefunden hat; listet die gefundenen Accounts zum Uebernehmen.
   - `Log In with Token...` - Formular: bei GitHub Enterprise / GitLab zusaetzlich `Server:` (bei GitLab vorbelegt mit `gitlab.com`), `Token:` (`type="password"`, `autocomplete="off"`), kurzer Hinweis auf die noetigen Berechtigungen samt Link zur Token-Seite des Hosts (oeffnet den System-Browser). Fehler je `HostingFailureKind` direkt am Formular.
4. **Provider-Ansicht mit Account(s):**
   - Suchfeld (Autofokus, entprellt, serverseitige Suche plus Sofortfilter ueber bereits geladene Eintraege) und Umschalter `HTTPS | SSH` (Standard aus den Settings).
   - **Repository-Liste mit `dc-data-grid` (GuiExpert Table)**, virtuell gerendert: `owner/name` mit Badges `Private` / `Fork` / `Archived` (Text, nicht nur Farbe), Beschreibung, zuletzt aktualisiert. Weitere Seiten werden beim Scrollen nachgeladen; Lade-, Leer- ("Keine Repositories gefunden") und Fehlerzustand (inkl. Rate-Limit mit Uhrzeit) sind eigene, klar beschriftete Zustaende.
   - Auswahl setzt die Clone-URL (je nach Protokoll) und leitet den Zielordner nach den Regeln aus `034` ab. `Enter` oder Doppelklick startet den Clone.
   - Darunter dieselben Felder `Clone into` und `Shallow clone ...`, derselbe Footer, derselbe Fortschritts-/Abbruch-/Abschluss-Ablauf wie in `034`. Hat `034` diese Teile nicht als wiederverwendbare Bausteine geschnitten, zuerst dort sauber herausloesen (keine Kopie).
   - Account-Aktionen im Kopf der Ansicht: `Add Account...`, `Refresh`, `Remove Account` (mit Bestaetigung), `Log In Again` bei `TokenInvalid`.
5. **Ansicht `Repository URL`:** Passt der Host der eingegebenen HTTPS-URL zu einem verbundenen Account, zeigt der Dialog dezent "Clone als `<user>`" und nutzt den Account; bei mehreren passenden Accounts eine Auswahl. Schlaegt ein unauthentifizierter Clone mit `AuthenticationFailed` fehl, bietet die Fehlermeldung direkt `Connect Account...` fuer diesen Host an.
6. **Tastatur & A11y:** Sidebar als vertikale Tabliste mit Pfeiltasten; Fokusreihenfolge Suche -> Liste -> `Clone into` -> Shallow -> Footer; Liste mit Pfeiltasten/`Home`/`End`/Seitentasten bedienbar und fuer Screenreader mit Zeilen-/Spaltenangaben; sichtbarer Fokus; WCAG AA in allen Themes; Statuswechsel (geladen, n Treffer, Fehler) ueber `aria-live="polite"`.

### E. Einstellungen (`packages/ide-workbench`)

- **Settings > Version Control > Hosting Accounts:** dieselbe Account-Verwaltung (Liste mit Provider, Host, Nutzer, Quelle `CLI`/`Token`, Zustand; Hinzufuegen, Entfernen, Revalidieren). Eine Komponente, an beiden Stellen verwendet.
- `VersionControlSettings.defaultCloneProtocol: 'https' | 'ssh'` (Standard `https`); Defaults, `cloneIdeSettings`, Sync/Import/Export mitziehen. Accounts selbst sind maschinengebunden und werden nie synchronisiert.

### F. i18n

Alle neuen Texte EN/DE in den Katalogen (Deutsch mit echten Umlauten), inkl. `errors.hosting.*`. Produktnamen (`GitHub`, `GitHub Enterprise`, `GitLab`) bleiben unuebersetzt. `pnpm i18n:check` gruen.

---

## 3. Bewusst nicht in diesem Prompt

- **Browser-Login (OAuth Device Flow / "Log In via GitHub...")**: braucht eine vom Eigentuemer registrierte OAuth-App. **Entscheidung beim Eigentuemer** - nicht selbst anlegen, nicht mit fremden Client-IDs arbeiten.
- Weitere Anbieter (Bitbucket, Gitea/Forgejo, Azure DevOps): die Registry laesst sie zu, umgesetzt wird hier keiner.
- Umstellung der bestehenden PR-/Gist-Funktionen von der CLI auf das neue Account-Modell.
- Repositories anlegen/forken, Organisationen verwalten, SSH-Schluessel erzeugen oder hochladen.
- Persistenter Cache der Repository-Listen auf Platte.

---

## 4. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz** `prompts/035-clone-repository-hosting-accounts-und-repository-browser.design.md` vor Code-Aenderungen: verifizierter Ist-Zustand, Keyring-Entscheidung (Befund 1.3), gewaehlter Mechanismus fuer die Token-Uebergabe mit Beleg aus der Git-Doku, gelesene API-Doku mit Datum, tatsaechlich vorgefundene `gh`-/`glab`-Versionen und Flags, IPC-Vertraege, Bedrohungsbetrachtung, Testplan.
- [ ] **Rust-Unit-Tests (`crates/dc-git`):**
  - Parser fuer GitHub-, GitHub-Enterprise- und GitLab-Antworten (Nutzer, Repository-Seiten, Paginierung, verschachtelte GitLab-Gruppen) gegen eingecheckte, anonymisierte JSON-Fixtures.
  - Fehlerklassifikation: 401, fehlende Berechtigung, SSO erforderlich, Rate-Limit mit Reset-Zeit, 404, Netzwerkfehler.
  - Server-URL-Validierung: `https` ok; `http` nur Loopback; Userinfo, fremde Schemas und Pfad-Tricks abgelehnt.
  - CLI-Erkennung gegen Fixtures realer Ausgaben (ein Account, mehrere Accounts, Enterprise-Host, niemand angemeldet, CLI fehlt).
  - Account-Store mit In-Memory-Secret-Store: hinzufuegen, Duplikat, entfernen loescht das Secret, Metadaten-Datei enthaelt nachweislich kein Token.
  - **Authentifizierter Clone gegen einen lokalen Loopback-HTTP-Server**, der Anfragen aufzeichnet: der Server verlangt Authentifizierung und erhaelt das Token; ein zweiter Server auf anderem Port (fremder Host/Origin) erhaelt es **nicht**; nach dem Clone enthalten weder `.git/config` noch die Remote-URL das Token; das Token erscheint weder in `argv` des gestarteten Prozesses (Test auf den gebauten Kommandovektor) noch in Fortschritt oder Fehlertext.
  - Host-Regel: Account fuer Host A wird fuer eine URL auf Host B nicht verwendet.
  - Redaction-Tests fuer alle Token-Praefixe aus A.8.
- [ ] **Tauri-/Bridge-Tests & Gate:** Account-Commands ohne Projekt erlaubt, im vertrauten lokalen Workspace erlaubt, im Restricted Mode und bei Remote-Verbindung abgelehnt; `scripts/check-ipc-wiring.mjs` schlaegt fehl, wenn einem der neuen Commands der Guard fehlt; kein Antworttyp in `ipc-types.ts` enthaelt ein Token-Feld (Test).
- [ ] **Vitest (`packages/git-browser`, `packages/ide-workbench`, `apps/ide`):**
  - Sidebar: Provider, Account-Unterzeilen, `No accounts`, Filter per Account, Warnzustand.
  - Anmelde-Zustand: CLI-Uebernahme nur bei Treffern; Token-Formular inkl. Server-Feld, Fehleranzeige, Token nach Absenden nicht mehr im Komponentenzustand.
  - Liste: Suche (entprellt, veraltete Antworten verworfen), Nachladen, Badges, Leer-/Fehler-/Rate-Limit-Zustand, Tastaturbedienung.
  - Auswahl setzt URL je `HTTPS`/`SSH` und den abgeleiteten Zielordner; manuell geaenderter Zielordner bleibt erhalten.
  - `Repository URL`-Ansicht: Account-Erkennung per Host, `Connect Account...` nach `AuthenticationFailed`.
  - Settings-Seite `Hosting Accounts` nutzt dieselbe Komponente; `defaultCloneProtocol` wirkt im Dialog.
  - axe-Pruefung der Provider-Ansichten (Leer-, Listen-, Fehlerzustand) in hellem und dunklem Theme.
- [ ] **Real-Tauri-Desktop-E2E (`e2e/desktop/clone-hosting-accounts.spec.ts`)**, ohne Internet, gegen einen Loopback-Server im Test, der eine GitHub-Enterprise-kompatible API und ein per HTTP klonbares Test-Repo ausliefert und fuer beides Authentifizierung verlangt:
  1. App ohne Workspace starten -> `Clone Repository...` -> `GitHub Enterprise` zeigt `No accounts`.
  2. `Log In with Token...` mit Loopback-Server-URL und Test-Token -> Account erscheint in der Sidebar; das Token steht nicht in der Metadaten-Datei im isolierten Config-Verzeichnis.
  3. Repository-Liste laedt; Suche filtert; Auswahl setzt URL und Zielordner.
  4. `Clone` -> Server hat authentifizierte Anfragen gesehen -> Projekt oeffnet sich; `.git/config` des Klons enthaelt kein Token.
  5. Falsches Token -> klare Fehlermeldung am Formular, kein Account angelegt.
  6. `Remove Account` -> `No accounts`; Secret im Test-Secret-Store entfernt.
  - Der E2E-Lauf nutzt einen isolierten Secret-Store und nie den echten Keyring des Rechners (ueber den vorhandenen `desktop-e2e`-Mechanismus; im Design-Dokument beschreiben).
- [ ] **Von Hand in `pnpm tauri:dev` mit Protokoll im Design-Dokument** (nur mit Zustimmung des Eigentuemers, da echte Konten noetig): per `gh` erkannter Account, Token-Account, privates Repo ueber HTTPS und ueber SSH, abgelaufenes Token, Account entfernen und im OS-Keyring nachsehen.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (inkl. `boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`, `notices:check` falls neue Abhaengigkeiten).
- [ ] **Abschluss:** `docs/architecture.md` (Account-Modell, Secret-Fluss, neue IPC-Commands), `PRIVACY.md` (welche Daten an welche Hosts gehen) und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/`.
