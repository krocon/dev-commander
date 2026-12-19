# Privacy Policy - Dev Commander

**Effective Date:** 2026-12-19
**Applies to:** Dev Commander Desktop IDE, Standalone Apps (`Super-Editor`, `File-Compare`, `Git-Browser`, `Shell Console`), and `dc` CLI (`https://github.com/krocon/dev-commander`).

---

## 1. Core Principle: Local-First, Zero Telemetry by Default

Dev Commander is designed as a **local-first native IDE**:

- **No usage telemetry or analytics by default:** `usageTelemetryOptIn` defaults to `false`. Dev Commander does not collect usage metrics, keystrokes, open file names, project structures, or machine identifiers in the background.
- **No automatic crash uploads:** `crashReportingOptIn` defaults to `false`. Crash reports are stored locally only and are never transmitted without explicit user action and prior preview.
- **No hidden cloud sync:** Settings, keymaps, workspaces, local history, and workspace indexes remain strictly on your local disk inside your OS application configuration directory.

---

## 2. Network Connections Dev Commander Makes

Dev Commander only opens outbound network connections for features you explicitly use or configure:

| Feature | Destination | Controllable? |
|---|---|---|
| **Auto-Updater** (optional) | GitHub Releases (`https://github.com/krocon/dev-commander/releases/.../latest.json` and signed release archives over HTTPS only) | Yes: disable in **Settings > Updates & Privacy** (`autoUpdateEnabled = false`) or enforce via enterprise policy (`DC_DISABLE_AUTO_UPDATER=1` or `policy.json`). |
| **AI Providers & Cloud FIM** | Only providers you explicitly configure (Anthropic, OpenAI, Google Gemini, or local Ollama on `127.0.0.1`) | Yes: opt-in per provider; `.dcaiignore` and secret redaction apply before sending context. |
| **LSP / Debug Adapter / Open VSX Installs** | Pinned upstream release URLs (GitHub / Open VSX) with SHA-256 verification | Yes: only triggered on explicit user install confirmation. |
| **Git / HTTP Client / SQL / Docker / Kubernetes / SSH** | Only hosts and endpoints you explicitly configure in your project | Yes: gated by Workspace Trust (Restricted Mode). |
| **Git Hosting Accounts & Repository Browser** (optional) | Only providers/hosts you explicitly connect (`https://api.github.com`, `https://api.<tenant>.ghe.com`, or your configured `https://` GitHub Enterprise / GitLab server; `http://` restricted to loopback) | Yes: gated by Workspace Trust (blocked in Restricted Mode and remote sessions). Personal Access Tokens are stored strictly in the OS keyring (`dev.devcommander.vcs-tokens`); `gh`/`glab` CLI tokens are retrieved on demand and never persisted; account metadata (`vcs-accounts.json`) holds no tokens and is excluded from Settings Sync/Export; tokens are never written to URLs, `argv`, `.git/config`, or logs; no external avatar images are loaded in the WebView. |

---

## 3. Local Crash Reports & Scrubbing

When an unhandled Rust panic or WebView error occurs, Dev Commander writes a **scrubbed** local crash report to `<app_config_dir>/crash-reports/` (bounded to the 50 most recent reports, max 128 KB each) and records a redacted error summary in the local rotating Error Log (`<app_config_dir>/logs/dev-commander.log`).

Before writing or exporting any crash report, Dev Commander automatically scrubs:

1. **User home directories** (`/Users/<name>`, `/home/<name>`, `C:\Users\<name>`) -> `<HOME>`
2. **Workspace root paths** -> `<WORKSPACE>`
3. **OS usernames** -> `<USER>`
4. **Secrets, API keys, tokens, passwords, and private key blocks** (`sk-...`, `ghp_...`, `gho_...`, `ghu_...`, `ghs_...`, `github_pat_...`, `glpat-...`, `AKIA...`, `Authorization: Bearer/Basic/token ...`, `password=...`, PEM blocks) -> `[REDACTED]`
5. **Source-code snippets and fenced code blocks** -> `[CODE_REDACTED]`

### Preview, Export & Optional Opt-In Submission

- No crash report is ever transmitted silently.
- Before exporting or submitting a report, **Settings > Updates & Privacy** displays the **exact scrubbed JSON payload** so you can inspect every line.
- By default (with no remote crash-report endpoint configured), the action is **"Export Report as File"**, allowing you to save the redacted JSON locally and attach it manually to a GitHub issue if you choose.
- If you explicitly opt in (`crashReportingOptIn = true`) AND configure an `https://` endpoint URL, you can optionally click **"Submit Scrubbed Report"** from the preview pane. The Rust backend enforces HTTPS-only transport, disables HTTP redirects, blocks loopback/private/link-local SSRF destinations, and sends only the exact scrubbed payload after explicit preview confirmation (`confirmed: true`).

---

## 4. Enterprise & Air-Gapped Environments

Administrators can enforce auto-updater restrictions machine-wide or per user without modifying application binaries:

1. Set environment variable `DC_DISABLE_AUTO_UPDATER=1`, **or**
2. Place a `policy.json` file in Dev Commander's application configuration directory:

```json
{
  "disableAutoUpdater": true,
  "reason": "Updates are managed centrally by IT."
}
```

When disabled by policy, both automatic and manual update checks are blocked in the Rust backend and clearly labeled **"Disabled by enterprise policy"** in Settings.
