# Design-Dokument: Prompt 035 - Clone Repository Teil 2 (Hosting-Accounts, Repository-Browser & authentifizierter Clone)

> **Prompt:** `prompts/035-clone-repository-hosting-accounts-und-repository-browser.md`
> **Abhaengigkeiten:** `034` liegt in `prompts/done/` (verifiziert am 2026-12-19); `033` liefert bereits `github`/`gitlab` Icons in `icon-registry.ts` und `crates/dc-git/src/hosting_links.rs`.
> **Status:** Design vor Code-Aenderungen (Track 2, Paket B).

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| # | Befund im Prompt | Verifikation im Code (2026-12-19) |
|---|---|---|
| 1 | Kein Account-Modell (`pr.rs`, `gist.rs` nur fuer das offene Repo) | Bestaetigt: `crates/dc-git/src/pr.rs` (`detect_pr_provider`, `list_pull_requests`) und `crates/dc-git/src/gist.rs` pruefen nur Remotes des offenen Repos. Kein Account-Store, kein Token-Login, kein Repo-Browser. |
| 2 | `crates/dc-git` ohne HTTP und Keyring | Bestaetigt: `crates/dc-git/Cargo.toml` haengt nur an `dc-core`, `regex`, `serde`, `serde_json`, `ts-rs`, `libc` (unix). `reqwest` (`0.12`, `rustls-tls`, `json`, `stream`, `gzip`), `url` (`2.5`), `sha2` (`0.10`), `tokio`, `base64` sind bereits Workspace-Dependencies in `Cargo.toml` (keine neuen Dritt-Crates noetig, `notices:check` unberuehrt). |
| 3 | OS-Keyring liegt in `dc-ai` (`crates/dc-ai/src/credentials.rs`) | Bestaetigt: `SecretStore`, `InMemorySecretStore`, `CachedSecretStore`, `OsKeyringStore` mit hartkodiertem Service `dev.devcommander.ai-keys` und Env-Var-Schluessel-Regel `validate_secret_account`. MCP adaptiert ueber `SecretStoreMcpAdapter` (`crates/dc-ai/src/mcp.rs:19`). |
| 4 | Praezedenzfall "Secret speichern vom Welcome-Screen" | Bestaetigt: `require_welcome_or_trusted_local_workspace` in `apps/ide/src-tauri/src/sync_onboarding_commands.rs:317-346` + `WELCOME_SAFE_ONBOARDING_COMMANDS` in `scripts/check-ipc-wiring.mjs:725-755`: erlaubt ohne Projekt oder im vertrauten lokalen Workspace; gesperrt im Restricted Mode und bei aktivem Remote-Workspace (`state.connection.is_remote()` oder `remote://`). |
| 5 | Icons `github` / `gitlab` fehlen | Teilweise ueberholt durch Prompt 033: `github` (`icon-registry.ts:509-516`) und `gitlab` (`:517-521`) existieren bereits. Fuer GitHub Enterprise wird eine klar unterscheidbare Variante `github-enterprise` ergaenzt (Cap `icon-registry.ts`: 1.045, aktuell 1.042 Zeilen -> kompakt halten). |
| 6 | Stand nach 034 | Bestaetigt: `crates/dc-git/src/clone.rs` / `clone_run.rs` / `clone_target.rs`, `apps/ide/src-tauri/src/git_clone_commands.rs`, `apps/tauri-bridge/src/git_clone.rs`, `packages/git-browser/src/clone/*` mit `CLONE_SOURCE_PROVIDERS` (nur `repositoryUrl`), `CloneRepositoryDialogComponent` (600 Zeilen), `CloneRepositoryDialogState` (397 Zeilen), `TauriGitCloneBackend`, `InMemoryGitCloneBackend`. |
| 7 | Settings (`VersionControlSettings`) | Bestaetigt: `defaultCloneDirectory` existiert (`packages/ide-workbench/src/settings/settings.models.ts:257`, `settings-store.service.ts:297`), aber kein `defaultCloneProtocol` und keine Account-Verwaltung. |
| 8 | Redaction in `crates/dc-core/src/security.rs` | Bestaetigt (`security.rs:378-382`, Cap 1.810, aktuell 1.784 Zeilen): `re_github` deckt nur `ghp_` und `github_pat_` ab; es fehlen `gho_`, `ghu_`, `ghs_`, GitLab `glpat-` und `Authorization`-Header (`Bearer`/`Basic`/`token`). |

Zusaetzlich verifizierte Dateigroessen-Caps (`scripts/file-size-allowlist.json`):
- `crates/dc-core/src/security.rs`: 1.784 / 1.810 -> neue Regexes kompakt halten, umfangreiche Unit-Tests in `crates/dc-core/tests/secret_redaction_tests.rs`.
- `apps/ide/src-tauri/examples/export_ipc_types.rs`: 2.956 / 2.957 -> neues Submodul `ipc_export_git.rs` (Muster `ipc_export_editor.rs`) fuer Git- und Hosting-Typen.
- `packages/git-browser/src/git-backend.in-memory.ts`: 997 / 1.000 -> Hosting-Methoden in neuer Basisklasse `InMemoryGitHostingBackend` (von `InMemoryGitCloneBackend` geerbt), 0 neue Zeilen in `git-backend.in-memory.ts`.
- `packages/ide-workbench/src/settings/pages/settings-workspace-pages.component.ts`: 1.537 / 1.538 -> `defaultCloneProtocol` kommt in `SettingsCloneDirectoryComponent` (bereits eingebunden) und `Hosting Accounts` als eigene Unterseite `version-control-hosting` im Settings-Tree (`SettingsHostingAccountsPageComponent`).
- `packages/ui-kit/src/icons/icon-registry.ts`: 1.042 / 1.045 -> `github-enterprise` einzeilig innerhalb des Caps.

---

## 2. Gepruefte externe Dokumentation & lokale CLIs (Stand 2026-12-19)

### 2.1 Git (`git-config`, `gitcredentials`)
- **Lokal geprueft:** `git version 2.51.2`, `man gitcredentials` (Git 2.51.2, 2025-10-26), `man git-config` sowie `https://git-scm.com/docs/git-config` und `https://git-scm.com/docs/gitcredentials` (2026-12-19).
- **`GIT_CONFIG_COUNT` / `GIT_CONFIG_KEY_<n>` / `GIT_CONFIG_VALUE_<n>`:** Eingefuehrt in **Git 2.31.0** (Maerz 2021). Setzt Laufzeit-Konfiguration strikt prozesslokal ueber die Umgebung; landet nie in `.git/config` und nie in `argv`. Ueberschreibt Konfigurationsdateien (hinter `-c`).
- **`credential.<url>.helper`:**
  - Matching-Regeln (`CREDENTIAL CONTEXTS`): exakter Vergleich von Protokoll (`https`/`http`) und Hostname inkl. Port (`host[:port]`); keine Vererbung ueber Subdomains oder abweichende Ports.
  - Leerer String (`credential.<origin>.helper = ""`) setzt die Helper-Liste fuer diesen Kontext zurueck, sodass globale Benutzer-Helper (z. B. `osxkeychain`, `libsecret`, GCM) fuer diesen Origin weder dazwischenfunken noch beim `approve`/`store` das temporaere Token im System-Helper persistieren.
  - Inline-Helper (`!f() { ... }; f`) erhaelt die Operation (`get`, `store`, `erase`) als `$1` und den Kontext (`protocol=...`, `host=...`) auf `stdin`. Bei `quit=1` bricht Git nach dem Helper ab und fragt keine weiteren Helper.
- **Warum NICHT `http.<url>.extraHeader`:** Git-Dokumentation und Sicherheitsanalysen warnen vor statischem `Authorization`-Header in `http.extraHeader`: Konflikte mit Git LFS und Risiko der Weiterleitung an fremde Hosts bei Redirects.
- **Redirect-Sicherheit des gewaehlten Mechanismus:**
  1. `libcurl` (von `git-remote-http` genutzt) sendet HTTP-Basic-Auth bei aktiviertem Default `CURLOPT_UNRESTRICTED_AUTH = false` niemals ueber Host- oder Port-Grenzen hinweg.
  2. Fordert ein Redirect-Ziel (anderer Host oder anderer Port) per `401` erneut Authentifizierung an, sucht Git einen Helper fuer das neue Ziel: `credential.<account-origin>.helper` passt nicht.
  3. Zusaetzlich prueft der Inline-Helper selbst auf `stdin` exakt `protocol == $DC_GIT_CRED_PROTOCOL` und `host == $DC_GIT_CRED_HOST` (case-insensitive normalisiert in Rust) und liefert nur bei `get` und exakter Uebereinstimmung `username`/`password`/`quit=1`.
  4. Das Token steht weder in `argv`, noch in `GIT_CONFIG_VALUE_n` (dort steht nur das statische Shell-Snippet), noch in `.git/config`, sondern ausschliesslich in den Prozess-Umgebungsvariablen `DC_GIT_CRED_USER`/`DC_GIT_CRED_TOKEN` dieses einen Kindprozesses.
- **Mindest-Git-Version:** **Git 2.31.0** (fuer `GIT_CONFIG_COUNT`).

### 2.2 GitHub & GitHub Enterprise REST API (gelesen 2026-12-19)
- **Quellen:** `https://docs.github.com/en/rest/users/users`, `https://docs.github.com/en/rest/repos/repos`, `https://docs.github.com/en/rest/using-the-rest-api/using-pagination-in-the-rest-api`, `https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api`, `https://docs.github.com/en/rest/about-the-rest-api/api-versions`.
- **Basis-URLs:**
  - `github.com` -> `https://api.github.com`
  - GitHub Enterprise Cloud Data Residency (`*.ghe.com`, z. B. `acme.ghe.com`) -> `https://api.<tenant>.ghe.com` (Subdomain `api.`, **kein** `/api/v3`).
  - Self-Hosted GitHub Enterprise Server (GHES, z. B. `git.corp.example` oder Loopback `http://127.0.0.1:<port>`, optionaler Basis-Pfad) -> `<scheme>://<host>[<base_path>]/api/v3`.
- **Header:** `Accept: application/vnd.github+json`, `Authorization: Bearer <token>`, `X-GitHub-Api-Version: 2022-11-28` (laut GitHub-Versioning-Garantie mindestens 24 Monate nach `2026-03-10` aktiv und zugleich voll kompatibel mit aelteren und aktuellen GHES-Appliances), `User-Agent: DevCommander`.
- **Endpunkte:**
  - Identitaet: `GET /user` (`login`, `name`).
  - Repositories: `GET /user/repos?affiliation=owner,collaborator,organization_member&sort=updated&direction=desc&per_page=50&page=<n>`.
  - Hinweis Suche: `GET /user/repos` akzeptiert auf GitHub keinen Volltext-Suchparameter (`GET /search/repositories` hat enges 30/min-Limit und erfasst mit `user:<login>` keine Org-/Collaborator-Repos). Daher ruft der Client strikt **eine Seite** von `/user/repos` ab (niemals unbegrenzt alle Seiten in einem IPC-Call), wendet optionalen Suchfilter auf die gelieferte Seite an und reicht `nextCursor` aus dem `Link: <...>; rel="next"`-Header fuer explizites Nachladen weiter. Die UI filtert geladene Eintraege sofort clientseitig.
- **Paginierung:** `Link`-Header (`rel="next"`), extrahierter Seiten-Cursor (`page=<n>`).
- **Fehler & Rate-Limit:**
  - `401` -> `Unauthorized`
  - `403` + `X-GitHub-SSO`-Header -> `SsoRequired`
  - `403`/`429` + (`X-RateLimit-Remaining: 0` oder `Retry-After` oder `429`) -> `RateLimited` mit `rateLimitResetAt` aus `X-RateLimit-Reset` (Unix-Sekunden) oder `now + Retry-After`
  - `403` sonst -> `InsufficientScope`
  - `404` -> `NotFound`
- **HTTPS Git Auth:** Username `<account.username>` (Fallback `x-access-token`), Password `<token>`.

### 2.3 GitLab REST API v4 (gelesen 2026-12-19)
- **Quellen:** `https://docs.gitlab.com/ee/api/users.html`, `https://docs.gitlab.com/ee/api/projects.html`, `https://docs.gitlab.com/ee/api/rest/` (Pagination & Rate Limits), `https://docs.gitlab.com/ee/user/profile/personal_access_tokens.html`.
- **Basis-URL:** `<scheme>://<host>[<base_path>]/api/v4` (Default `https://gitlab.com/api/v4`).
- **Header:** `Authorization: Bearer <token>` (laut GitLab-Doku einheitlich gueltig fuer `glpat-`-PATs und OAuth-Tokens aus `glab`), `Accept: application/json`, `User-Agent: DevCommander`.
- **Endpunkte:**
  - Identitaet: `GET /api/v4/user` (`username`, `name`).
  - Projekte: `GET /api/v4/projects?membership=true&order_by=last_activity_at&sort=desc&per_page=50&page=<n>[&search=<query>]` (echte serverseitige Suche inkl. verschachtelter Gruppen via `path_with_namespace` / `namespace.full_path`).
- **Paginierung:** Header `x-next-page` (nicht leer -> naechste Seite), Fallback `Link` (`rel="next"`).
- **Fehler & Rate-Limit:** `401` -> `Unauthorized`; `429` -> `RateLimited` (`RateLimit-Reset` oder `Retry-After`); `403` -> `InsufficientScope`; `404` -> `NotFound`.
- **HTTPS Git Auth:** Username `oauth2` (funktioniert laut GitLab-Doku fuer PATs und OAuth-Tokens gleichermassen), Password `<token>`.

### 2.4 Lokale CLIs (`gh` / `glab`)
- **`gh` lokal geprueft (2026-12-19):** `/opt/homebrew/bin/gh`, **`gh version 2.106.0 (2026-11-25)`**.
  - `gh auth status --json hosts` (verifiziert per `gh auth status --help`): gibt immer Exit 0 zurueck, JSON `{"hosts": {"github.com": [{"host": "...", "login": "...", "active": true, "state": ...}]}}`. Fallback auf Text-Parser fuer aeltere `gh`-Versionen ohne `--json hosts`.
  - `gh auth token --hostname <host> --user <login>` (verifiziert per `gh auth token --help`): gibt Token auf `stdout` aus; wird nur bei Bedarf abgerufen, nie gespeichert, nie geloggt.
- **`glab`:** auf diesem Rechner nicht installiert (`glab not found`); Flags ueber offizielle GitLab-CLI-Doku geprueft (2026-12-19):
  - `glab auth status --all --output json` (neuere Versionen) mit Fallback auf `glab auth status --all` Textausgabe (`Logged in to <host> as <username>`).
  - Token-Abruf: `glab config get token --host <host>` (Fallback `glab auth status --hostname <host> --show-token` nur im Speicher geparst, niemals geloggt).
- Alle CLI-Aufrufe laufen mit `LC_ALL=C`, non-interaktiven Env-Vars (`GH_PROMPT_DISABLED=1`, `NO_COLOR=1`, `GIT_TERMINAL_PROMPT=0`), `stdin=null` und Timeout (5 s). Fehlt die CLI oder ist niemand angemeldet -> leere Liste, kein Fehler.

---

## 3. Architekturentscheidungen

### 3.1 Keyring-Wiederverwendung (Befund 1.3): Option (b) - generischer Keyring in `dc-core`
Entscheidung: **Option (b)** - der bestehende plattformuebergreifende OS-Keyring-Code (macOS `/usr/bin/security -i` mit Hex `-X` ueber stdin, Linux `secret-tool`, Windows PowerShell DPAPI) wird in `crates/dc-core/src/secret_store.rs` generisch nach `OsKeyringConfig { service_name, label_prefix, windows_subdir }` extrahiert.
- `crates/dc-ai/src/credentials.rs` delegiert sein `OsKeyringStore` an `dc_core::ServiceKeyringStore` mit `service_name = "dev.devcommander.ai-keys"`, `label_prefix = "Dev Commander AI Key"`, `windows_subdir = None` (100% abwaertskompatibel, exakt derselbe macOS/Linux-Service und Windows-Pfad `%LOCALAPPDATA%\dev-commander\keyring\<account>.dpapi`). `dc_ai::SecretStore` wird ein Re-Export von `dc_core::SecretStore`.
- `crates/dc-git` nutzt direkt `dc_core::SecretStore` mit eigenem Service-Namespace `dev.devcommander.vcs-tokens`, `label_prefix = "Dev Commander VCS Token"`, `windows_subdir = Some("vcs-tokens")`.
- Ergebnis: **genau eine** OS-Keyring-Implementierung im gesamten Workspace, keine Abhaengigkeit von `dc-git` auf `dc-ai`.

### 3.2 Isolierter Secret-Store fuer Tests & Desktop-E2E
- **Rust-Unit-Tests:** injizieren `dc_core::InMemoryKeyringStore` direkt bzw. ueber `TestVcsSecretStoreGuard` (Muster `TestTrustDirGuard`) in `apps/ide/src-tauri` und `apps/tauri-bridge`. Echter OS-Keyring wird in Tests nie beruehrt.
- **Desktop-E2E (`#[cfg(all(debug_assertions, feature = "desktop-e2e"))]`, per `compile_error!` aus Release-Builds ausgeschlossen):**
  - Neue E2E-Env-Variable `DC_DESKTOP_E2E_SECRET_STORE_FILE` (nur aktiv, wenn zusaetzlich `DC_DESKTOP_E2E_CONFIG_DIR` gesetzt ist, damit niemals ausserhalb isolierter Temp-Ordner geschrieben wird).
  - Wenn gesetzt, nutzt `vcs_secret_store()` in `git_hosting_commands.rs` einen `FileTestSecretStore` (JSON-Map `{ "<accountKey>": "<token>" }`, atomar geschrieben).
  - Damit kann `e2e/desktop/clone-hosting-accounts.spec.ts` ohne echten Keyring und ohne Internet nachweisen, dass (a) `vcs-accounts.json` im isolierten Config-Dir kein Token enthaelt und (b) nach `Remove Account` der Eintrag im Test-Secret-Store entfernt wurde.

### 3.3 Account-Speicherung, Metadaten & Settings
- **Metadaten-Datei:** `<app_config_dir>/vcs-accounts.json` (atomar geschrieben ueber `dc_core::atomic_write_json`). Enthaelt nur `{ "accounts": [ VcsAccount ] }` (niemals Tokens). Deduplizierung ueber `(provider, host, username.to_ascii_lowercase())`.
- **Keyring-Schluessel:** `vcs-<sha256_hex_prefix_24(account.id)>` (nur `[a-z0-9-]`, frei von Sonderzeichen/Pfadseparatoren).
- **CLI-Accounts:** Bei Uebernahme oder Nutzung wird `authSource = "cli"` gespeichert; kein Keyring-Eintrag. Token wird pro Aufruf on-demand ueber `gh`/`glab` geholt und sofort verworfen.
- **Settings:** `VersionControlSettings.defaultCloneProtocol: 'https' | 'ssh'` (Default `'https'`), mitgezogen in Defaults, `cloneIdeSettings`, Sanitizing, Settings-Sync (im Gegensatz zu `defaultCloneDirectory` **nicht** maschinenspezifisch, wird also normal synchronisiert und exportiert/importiert). Accounts liegen getrennt in `vcs-accounts.json` und werden niemals in `ide_settings.json` geschrieben, synchronisiert oder exportiert.

### 3.4 Server-URL-Validierung & Antwort-Haertung
- `normalize_and_validate_server_url(provider, raw)`:
  - `GitHub`: fest `host = "github.com"`, `apiBaseUrl = "https://api.github.com"`, `webBaseUrl = "https://github.com"`.
  - `GitHubEnterprise` / `GitLab`: verlangt `https://`; `http://` **ausschliesslich** fuer Loopback (`localhost`, `127.0.0.1`, `[::1]`, `127.x.y.z`). Abgelehnt: Userinfo (`user@`), Query/Fragment, Steuerzeichen, unbekannte Schemata, `..`-Pfadsegmente, fehlender Host. Default-Ports (`:443` bei `https`, `:80` bei `http`) werden normalisiert entfernt. Optionaler sauberer Basis-Pfad (ohne abschliessendes `/` und ohne doppeltes `/api/v3` bzw. `/api/v4`) erlaubt.
- **HTTP-Client (`reqwest`):**
  - Connect-Timeout 10 s, Request-Timeout 20 s.
  - Begrenzte Antwortgroesse (max. 4 MiB beim Stream-Lesen, kein unbegrenztes `.bytes()`).
  - Eigene Redirect-Policy (`reqwest::redirect::Policy::custom`): erlaubt Weiterleitungen nur bei exakt gleichem `(scheme, host, port)` (max. 3 Hops); Redirect auf fremden Host/Port oder Downgrade `https` -> `http` wird blockiert, damit `Authorization` niemals an Dritte abfliesst.
- **API-Antwort-Haertung:**
  - Jede `cloneUrlHttps` / `cloneUrlSsh` aus der API laeuft durch `validate_clone_url`; `cloneUrlHttps` muss exakt zum `host` (und erlaubten Schema) des Accounts passen, sonst wird der Eintrag verworfen (oder URL geleert, wenn nur das andere Protokoll gueltig ist).
  - String-Laengen begrenzt (`owner`/`name` <= 256, `fullName` <= 512, `description` <= 500, `defaultBranch` <= 256, `displayName` <= 256).

### 3.5 Authentifizierter Clone (`CloneOptions.account_id`)
- `CloneOptions` erhaelt `#[serde(default)] #[ts(optional = nullable)] pub account_id: Option<String>`.
- `GitRepo::clone_with_auth_options(options, auth: Option<&CloneHttpCredentials>, cancel, on_progress)`:
  - `CloneHttpCredentials { scheme, host, username, token }` wird nur angewandt, wenn:
    1. die Clone-URL Schema `https` hat (oder `http`, wenn sowohl URL als auch Account auf Loopback laufen!), UND
    2. `url_host_port` (normalisiert, Default-Port entfernt) **exakt** `account.host` entspricht, UND
    3. die URL keine eigenen Credentials enthaelt.
  - Andernfalls wird die Auth verworfen und unauthentifiziert geklont (Host-Regel).
  - `redact_clone_line` redigiert zusaetzlich immer auch ein etwaiges uebergebenes `CloneHttpCredentials.token` explizit neben `dc_core::redact_secrets_in_text`.
  - Bei `CloneFailureKind::AuthenticationFailed`: `params.authUsed = "true" | "false"` und `params.host = "<host>"`, sodass die UI klar zwischen "kein Account fuer diesen Host -> Connect Account..." und "Account-Token abgelehnt -> Log In Again" unterscheidet.

---

## 4. IPC-Vertraege & Trust-Modell

Alle neuen Commands sind `async fn`, lagern blockierende/Netzwerk-Arbeit sauber aus und stehen in `DANGEROUS_COMMANDS` + `WELCOME_SAFE_ONBOARDING_COMMANDS` (Guard `require_welcome_or_trusted_local_workspace`), sowie in `forbiddenInDetached` (nicht in `detached-editor.toml`).

| Command | Parameter | Rueckgabe | Guard |
|---|---|---|---|
| `git_hosting_list_accounts` | - | `VcsAccount[]` | `require_welcome_or_trusted_local_workspace` |
| `git_hosting_discover_cli_accounts` | - | `VcsAccount[]` | `require_welcome_or_trusted_local_workspace` |
| `git_hosting_add_token_account` | `provider`, `serverUrl?`, `token` | `VcsAccount` | `require_welcome_or_trusted_local_workspace` |
| `git_hosting_add_cli_account` | `provider`, `host`, `username` | `VcsAccount` | `require_welcome_or_trusted_local_workspace` |
| `git_hosting_remove_account` | `accountId` | `void` | `require_welcome_or_trusted_local_workspace` |
| `git_hosting_revalidate_account` | `accountId` | `VcsAccount` | `require_welcome_or_trusted_local_workspace` |
| `git_hosting_list_repositories` | `accountId`, `query?`, `cursor?` | `RemoteRepositoryPage` | `require_welcome_or_trusted_local_workspace` |
| `git_clone_start` (erweitert) | `options: CloneOptions` (neu `accountId?`), `cloneId`, `onProgress` | `string` | `require_authorized_clone_destination` + bei `accountId.is_some()`: `require_welcome_or_trusted_local_workspace` |

Kein Antwort-DTO (`VcsAccount`, `RemoteRepositorySummary`, `RemoteRepositoryPage`, `CloneTargetValidation`, `CloneProgressEvent`) enthaelt jemals ein Token-Feld (per automatisiertem Test ueber `ipc-types.ts` abgesichert).

---

## 5. Bedrohungsbetrachtung

| Bedrohung | Abwehr |
|---|---|
| Token-Abfluss in WebView, Logs, IPC, Metadaten-Datei | Kein Token-Feld in Antwort-DTOs; Token nur im `type="password"`-Input bis Submit und sofort geleert; `vcs-accounts.json` speichert keine Tokens; `redact_secrets_in_text` + explizite Token-Redaction auf allen Git-/Fehlerausgaben. |
| Token in `argv` (Prozessliste) oder `.git/config` | Uebergabe nur ueber prozesslokales `GIT_CONFIG_COUNT` + `credential.<origin>.helper` + Env-Vars (`DC_GIT_CRED_*`); nie in URL, nie in `argv`, nie in `.git/config`; Helper ignoriert `store`/`erase`, Reset `""` verhindert Speicherung im User-Keychain. |
| Token-Diebstahl durch HTTP-Redirect auf fremden Host/Port | `reqwest` Custom-Redirect-Policy lehnt Cross-Origin-Redirects & HTTPS-Downgrades ab; Git/libcurl sendet Basic-Auth nicht ueber Host-/Port-Grenzen; `credential.<origin>.helper` plus `stdin`-Check im Helper erzwingen exakten `(protocol, host)`-Match. |
| Host-Verwechslung (Account fuer Host A an URL fuer Host B) | Vor Prozessstart expliziter exakter Host+Port- und Schema-Check; bei Abweichung wird kein Token uebergeben. |
| Boesartige Hosting-API liefert `ext::` / Fremd-Host Clone-URL oder XSS-HTML | Alle API-Clone-URLs durch `validate_clone_url` + exakten Host-Match; Strings laengenbegrenzt und ausschliesslich als Angular-Text gerendert; keine externen `<img>`-Avatare (nur Initialen). |
| Kompromittierte WebView im Restricted Mode oder Remote-Workspace | Alle 7 `git_hosting_*`-Commands und `git_clone_start` mit `accountId` blockieren fail-closed ueber `require_welcome_or_trusted_local_workspace` (erlaubt nur auf Welcome-Screen oder im vertrauten lokalen Workspace). |
| Detached Editor Window greift auf Accounts zu | Alle `allow-git-hosting-*`-Permissions fehlen in `detached-editor.toml` und stehen in `forbiddenInDetached` von `check-ipc-wiring.mjs`. |

---

## 6. UI-Architektur & Wiederverwendung (keine Kopien)

- **Gemeinsame Bausteine aus `034` herausloesen (`packages/git-browser/src/clone/`):**
  - `CloneTargetFieldsComponent` (`dc-clone-target-fields`): `Clone into:` (mit Ordner-Button & Meldung), `Shallow clone ...` (Checkbox + Tiefe), Fortschritt, `confirmClose`, Fehlerblock (inkl. optionalem `Connect Account...`-Button bei `authenticationFailed` ohne Account und `Log In Again`-Button bei abgelehntem Account-Token) und Hinweise. Verwendet in `Repository URL` **und** allen drei Hosting-Provider-Ansichten!
  - `CloneRepositoryDialogComponent`: Sidebar ueber `CLONE_SOURCE_PROVIDERS` (Standard-Provider: `repositoryUrl`, `github`, `githubEnterprise`, `gitlab`). Zeigt unter jedem Hosting-Provider verbundene Accounts als gedimmte Unterzeilen (`host / username` bei GHES/Self-Hosted GitLab, `username` bei GitHub.com/GitLab.com) oder `No accounts`, plus Warn-Icon mit Text-Alternative bei `state !== 'ok'`.
  - `HostingAccountLoginFormComponent` (`dc-hosting-account-login-form`): wiederverwendet im Clone-Dialog **und** in Settings > Version Control > Hosting Accounts. Unterstuetzt CLI-Uebernahme (`Use Account from gh CLI` / `glab CLI`, nur sichtbar bei Treffern) und `Log In with Token...` (`Server:` bei GHES/GitLab mit Default `gitlab.com`, `Token:` `type="password"` `autocomplete="off"` mit sofortigem Leeren nach Submit, Berechtigungs-Hinweis + Link zur Host-Token-Seite ueber externen Browser, Fehler je `HostingFailureKind`).
  - `HostingAccountsManagerComponent` (`dc-hosting-accounts-manager`): verwaltet Accounts (Liste mit Initialen-Avatar, Provider, Host, Nutzer, Quelle `CLI`/`Token`, Zustand; Hinzufuegen, Entfernen mit Bestaetigung, Revalidieren) fuer Settings > Version Control > Hosting Accounts; dieselben Logik-Helfer wie im Clone-Dialog.
  - `HostingRepoBrowserComponent` (`dc-hosting-repo-browser`): Suchfeld (Autofokus, entprellt, verwirft veraltete Antworten, serverseitige Suche + Sofortfilter ueber geladene Eintraege), `HTTPS | SSH`-Umschalter (Default aus `VersionControlSettings.defaultCloneProtocol`), `<dc-data-grid>` (GuiExpert Table) mit `owner/name` + Text-Badges (`Private`/`Fork`/`Archived`), Beschreibung, aktualisiert, Scroll-Nachladen, explizite Lade-/Leer-/Fehler-/Rate-Limit-Zustaende, Auswahl setzt URL + abgeleiteten Zielordner (manuell geaenderter Zielordner bleibt erhalten), `Enter`/Doppelklick startet Clone, Kopfleisten-Aktionen (`Add Account...`, `Refresh`, `Remove Account` mit Bestaetigung, `Log In Again` bei `TokenInvalid`).
  - Restricted-Mode-Hinweis: Ist der aktive Workspace nicht vertraut, zeigt jede Hosting-Provider-Ansicht direkt einen klaren Hinweis statt nach einem Klick fehlzuschlagen.
  - Initial-Bundle: alles bleibt lazy innerhalb des `@defer`-Clone-Dialogs und der lazy Settings-Dialoge.

---

## 7. Testplan

| Ebene | Ziel | Abdeckung |
|---|---|---|
| Rust `dc-core` | `secret_store.rs`, `tests/secret_redaction_tests.rs` | `InMemoryKeyringStore`, Validierung, macOS-Hex-Befehl, alle Token-Praefixe (`ghp_`, `gho_`, `ghu_`, `ghs_`, `github_pat_`, `glpat-`), `Authorization: Bearer`/`Basic`/`token` Redaction |
| Rust `dc-git` | `hosting/*` Tests + JSON-Fixtures | GitHub/GHES/GitLab Parser (User, Repos, `Link`/`x-next-page`, verschachtelte GitLab-Gruppen, Laengenkappung, Fremd-Host-URL-Filter); alle `HostingFailureKind`-Klassen (401, Scope, SSO, Rate-Limit mit Reset, 404, Netzwerk); Server-URL-Validierung (`https`, Loopback `http`, Userinfo/Schema/Pfad-Tricks abgelehnt); CLI-Discovery-Fixtures (1 Account, mehrere Accounts, Enterprise-Host, niemand angemeldet, CLI fehlt); Account-Store (Add, Dedupe, Remove loescht Secret, Metadaten-Datei ohne Token); **echter lokaler Loopback-HTTP-Server fuer authentifizierten Clone** (Server 1 erhaelt Token, Server 2 auf anderem Port erhaelt KEIN Token, `.git/config` & Remote-URL & `argv` & Progress & Fehlertext ohne Token, Host-Mismatch-Regel) |
| Rust IDE & Bridge | `git_hosting_trust_tests.rs`, `apps/tauri-bridge/src/git_hosting.rs` | Welcome erlaubt, vertrauter lokaler Workspace erlaubt, Restricted Mode abgelehnt, Remote-Workspace abgelehnt; `git_clone_start` mit `accountId` im Restricted Mode abgelehnt |
| IPC-Gate & Types | `scripts/check-ipc-wiring.mjs`, `ipc-contract-generated.spec.ts` | Alle 7 Commands + Guards + `forbiddenInDetached`; Gegenprobe ohne Guard schlaegt fehl; Test prueft, dass KEIN Antworttyp in `ipc-types.ts` ein Token-Feld traegt |
| Vitest | `clone-hosting-accounts.spec.ts`, `clone-settings-and-grants.spec.ts`, `clone-adapter-contract.spec.ts` | Sidebar (Provider, Unterzeilen, `No accounts`, Filter, Warnzustand, Fokus bei Pfeiltasten); Login (CLI nur bei Treffern, Token-Form mit `novalidate` fuer Hostnamen ohne Schema, Server-Feld, Fehler, Token nach Submit geleert); Liste (Suche entprellt + stale verworfen, Nachladen, Badges, Leer/Suche-Leer/Fehler/Rate-Limit, `aria-live="polite"`, Tastatur + Doppelklick); Auswahl + `HTTPS`/`SSH` + manuelles Ziel erhalten; `Repository URL` Host-Erkennung + `Connect Account...` nach `AuthenticationFailed`; Settings-Seite + `defaultCloneProtocol`; axe in hellem & dunklem Theme |
| Desktop-E2E | `e2e/desktop/clone-hosting-accounts.spec.ts` | Schritte 1-6 gegen lokalen Loopback-Server (GHES-API + authentifizierter HTTP-Git-Clone) mit `DC_DESKTOP_E2E_CONFIG_DIR` + `DC_DESKTOP_E2E_SECRET_STORE_FILE` (geschrieben in Stage 1; Lauf in Integration/Stage 2) |

---

## 8. Acceptance-Review-Nachbesserung (2026-12-19)

Alle Befunde des unabhaengigen Acceptance-Reviews wurden direkt an der Ursache behoben:
- **Standalone Trust Guard (`git-browser-app` + `dc-tauri-bridge`):** `StandaloneBridgeState::set_active_workspace_root` wird beim App-Start aus dem aufgeloesten `repo_path` gesetzt und bei jedem Oeffnen, Wechseln, Klonen oder Leeren ueber den neuen Command `set_active_workspace_root` synchronisiert; `(openExternalUrl)` ist im Standalone-Dialog an den trust-geschuetzten `open_external_url`-Command gebunden.
- **Pipe-Buffer-Deadlock (`SystemCliRunner`):** `stdout` und `stderr` werden unmittelbar nach `cmd.spawn()` auf begrenzten Hintergrund-Threads (256 KiB Limit pro Stream, Muster `dc-lsp/src/preflight.rs`) geleert, sodass Ausgaben > 64 KiB nie blockieren.
- **Defense-in-Depth Token/Auth-Validierung & Fehler-Mapping:** `fetch_cli_token_with` validiert CLI-Tokens ueber `dc_core::validate_secret_value`; `apply_process_local_git_credentials` weist `\r`, `\n`, `\0` und Steuerzeichen in Username/Token ab; `account_state_from_error` bildet `Unauthorized | InsufficientScope | SsoRequired` auf `TokenInvalid` und alle uebrigen Fehler auf `Unreachable` ab (nie still `Ok`); `ghu_` ist im Schnellerkennungs-Praefix-Check in `settings_sync_secrets.rs` enthalten.
- **Non-blocking Async Commands:** Alle synchronen OS-Keyring-, Datei- und CLI-Subprozess-Aufrufe in den 4 zusammengesetzten `git_hosting_*`-Commands (`apps/ide` und `apps/tauri-bridge`) laufen ueber `tokio::task::spawn_blocking`, waehrend `reqwest`-HTTP-Aufrufe rein asynchron bleiben.
- **UI/A11y & Wiederverwendung:** Vertikale Sidebar-Pfeiltasten behalten den Fokus auf dem aktiven Tab; `HostingRepoBrowserComponent` besitzt eine `aria-live="polite" aria-atomic="true"`-Statusregion, unterscheidet `emptySearch` sauber von `emptyRepos` und verwendet `HostingAccountsManagerComponent` (`mode="compact"`) direkt wieder; `HostingAccountsManagerComponent` zeigt Anbietername und Host fuer alle Konten sichtbar an; Re-Login und `Connect Account...` erhalten `http://`-Loopback und Self-Hosted-Basispfade; das Login-Formular erlaubt Hostnamen ohne Schema (`novalidate` + `type="text" inputmode="url"`).
- **Erweiterte Regressionstests:** 401 -> Basic Auth -> 302 Redirect-Test in `authenticated_clone_tests.rs`, >64 KiB CLI-Runner-Test, erweiterte Vitest-/AXE-/Desktop-E2E-Assertions.
