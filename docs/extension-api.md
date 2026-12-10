# Dev Commander Extension Platform & API v1 (WIT / WebAssembly Component Model)

Dev Commander separates **declarative protocol integrations** from **sandboxed extension logic** so extensions remain fast, secure, and cross-platform without running an untrusted Node.js host process.

- **Protocols as first-class extension points**: Language Packs (Tree-sitter WASM grammars + `.scm` queries + LSP servers), Debug Adapters (DAP), Test Runners, MCP Tool Servers, ACP External Agents, Color Themes, Icon Themes, Keymaps, and Snippets are all declared inside one unified manifest (`dc-extension.toml` or `dc-extension.json`).
- **Executable logic via WebAssembly Component Model (WIT v1)**: Sandboxed `.wasm` components compiled from Rust (or any WIT-capable language) run inside `wasmtime 36` with deterministic fuel limits, epoch wall-clock timeouts, `StoreLimits` linear memory caps, and strict Rust-enforced capability guards.
- **Honest Open VSX VSIX support**: Open VSX remains available for declarative VSIX assets (themes, icon themes, grammars, snippets, languages); bundled JavaScript/TypeScript runtime code inside a `.vsix` is **never executed** and is clearly flagged in the Marketplace UI and `VsixCompatibilityReport`.

---

## 1. Unified Extension Manifest (`dc-extension.toml` / `dc-extension.json`)

Every extension directory (or `.dc-ext` archive) contains a `dc-extension.toml` (preferred) or `dc-extension.json` file at its root:

```toml
id = "acme.my-extension"
name = "My Extension"
version = "1.0.0"
publisher = "acme"
description = "Unified Dev Commander extension"
license = "MIT"
icon = "puzzle"
readmePath = "README.md"
categories = ["Linters", "Languages", "AI"]

# Lazy activation triggers
activationEvents = [
  "onStartup",
  "onLanguage:rust",
  "onCommand:acme.runAudit",
  "onFilePattern:*.dcm",
  "onChatSlashCommand:audit",
]

# Explicit declarative permissions (shown to the user and approved before install)
permissions = [
  "workspaceRead",
  "wasmExecution",
  "editorIntelligence",
  "chatProvider",
]

# Required when using `network` or `processSpawn` permissions
allowedNetworkHosts = ["api.example.com"]
allowedProcesses = ["rg"]

[engines]
devCommander = ">=0.1.0"

[wasm]
entry = "wasm/my_extension.wasm"
witWorld = "dev-commander:extension/extension@1.0.0"
sha256 = "0123456789abcdef..." # Optional pinned 64-char hex SHA-256
maxFuel = 2000000               # Default 2_000_000, clamped to host ceiling (50_000_000)
maxMemoryMb = 16                # Default 16 MiB, clamped to host ceiling (64 MiB)
maxExecutionMs = 2000           # Default 2_000 ms, clamped to host ceiling (5_000 ms)

[[contributes.commands]]
id = "acme.runAudit"
title = "Acme: Run Audit"
category = "Acme"

[[contributes.languagePacks]]
id = "dc-manifest"
name = "Dev Commander Manifest (.dcm)"
lspServerIds = ["dcm-lsp"]

[contributes.languagePacks.fileAssociations]
extensions = ["dcm"]
filenames = ["DcManifest.toml"]

[contributes.languagePacks.grammar]
kind = "wasm"
symbolName = "toml"
wasmPath = "grammars/tree-sitter-toml.wasm.gz"
sha256 = "2c3205cdd7a9e8d85547a2a9ad13fa760cc1012f7a6e65f898a5ae5d919c7175"

[contributes.languagePacks.queries]
highlights = "queries/highlights.scm"
outline = "queries/outline.scm"

[[contributes.languageServers]]
id = "dcm-lsp"
name = "DCM Language Server"
languages = ["dc-manifest"]
command = "dcm-lsp"
args = ["--stdio"]

[contributes.languageServers.download]
binaryName = "dcm-lsp"

[[contributes.languageServers.download.platforms]]
platform = "macos-aarch64"
url = "https://github.com/example/dcm-lsp/releases/download/v1.0.0/dcm-lsp-macos-arm64"
sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

[[contributes.debugAdapters]]
id = "acme-dap"
label = "Acme Debugger"
adapterType = "acme"
languages = ["dc-manifest"]
command = "acme-dap"
args = ["--stdio"]

[[contributes.testRunners]]
id = "acme-test"
displayName = "Acme Test Runner"
configMarkers = ["DcManifest.toml"]
filePatterns = ["**/*.dcm"]
program = "cargo"
runArgs = ["test"]
outputFormat = "genericLine"
testFnRegex = "^\\s*\\[([a-zA-Z0-9_.-]+)\\]\\s*$"

[[contributes.mcpServers]]
id = "acme-mcp"
name = "Acme MCP Server"
command = "acme-mcp"
args = ["serve"]
exposeIdeContextOptIn = false

[[contributes.acpAgents]]
id = "acme-agent"
name = "Acme CLI Agent"
command = "acme-agent"
args = ["acp"]

[[contributes.chatSlashCommands]]
name = "audit"
description = "Audit active file"
argumentHint = "[filter]"

[[contributes.chatContextProviders]]
id = "audit-findings"
label = "Active File Audit Findings"
description = "Provides structured audit notes for the active file"
```

### Supported Permissions

| Permission | Scope / Effect |
|---|---|
| `workspaceRead` | Read files confined to the active workspace (blocks `..`, symlinks escaping root, `.dcaiignore` / `.aiignore`). |
| `workspaceWrite` | Write files confined to the active workspace (same confinement & `.dcaiignore` rules). |
| `wasmExecution` | Required to execute a `[wasm]` WebAssembly Component. |
| `editorIntelligence` | Publish diagnostics and provide completions, hover cards, and code actions. |
| `chatProvider` | Register AI Chat slash commands and context providers. |
| `spawnLanguageServer` | Declare LSP servers or configure server launch via WIT `configure-server`. |
| `debugAdapter` | Contribute DAP debug adapters. |
| `testRunner` | Contribute declarative test runners (program validated strictly against shell interpreters & metacharacters). |
| `mcpServer` | Contribute MCP tool servers. |
| `acpAgent` | Contribute ACP external CLI agents. |
| `network` | Perform real HTTPS `http-fetch` requests strictly to `allowedNetworkHosts` with SSRF/private-IP/DNS-pinning & redirect validation. |
| `processSpawn` | Execute explicitly allowlisted bare binaries from `allowedProcesses` (no shell, no path traversal, trusted workspaces only). |
| `webviewPanel` | Contribute a declarative sandboxed panel with explicit CSP. |
| `clipboard` | Clipboard access via commands. |
| `settingsWrite` | Update IDE settings within allowed scopes. |

### Workspace Recommendations & Per-Project Disable

- Workspace recommendations are read from `.dc/extensions.json` (preferred, JSONC comments supported) with fallback to `.dev-commander/extensions.json` and `.vscode/extensions.json`:

```json
{
  "recommendations": [
    "dev-commander.reference-todo-linter",
    "dev-commander.reference-lang-pack"
  ],
  "unwantedRecommendations": []
}
```

- Extensions can be disabled per workspace via `ext_set_workspace_disabled` (persisted in `<config_dir>/extensions/extensions-state.json` under `disabledByWorkspace`), leaving them enabled in other projects.

---

## 2. WebAssembly Component Model API v1 (`dev-commander:extension@1.0.0`)

The authoritative WIT contract lives at [`crates/dc-ext/wit/dc-extension-v1.wit`](../crates/dc-ext/wit/dc-extension-v1.wit).

### Host Imports (`interface host`)

| Function | Required Permission / Rule | Description |
|---|---|---|
| `register-command(cmd)` | `wasmExecution` | Registers a live command in the IDE Command Palette. |
| `set-status-bar(item)` | `wasmExecution` | Adds or updates a clickable pill in the IDE status bar. |
| `show-notification(note)` | `wasmExecution` | Emits an IDE toast notification (`info`, `warning`, `error`). |
| `publish-diagnostics(file-path, items)` | `editorIntelligence` | Publishes diagnostics into the Problems panel and editor. |
| `propose-edits(label, edits)` | `editorIntelligence` | Proposes non-destructive `TextEdit` changes. |
| `configure-server(cfg)` | `spawnLanguageServer` or `debugAdapter` | Configures an LSP/DAP server launch (optional SHA-256 download URL). |
| `register-chat-slash-command(cmd)` | `chatProvider` | Registers a `/name` slash command in the AI Assistant chat composer. |
| `register-chat-context-provider(provider)` | `chatProvider` | Registers an `@id` context provider for AI Assistant prompts. |
| `read-file(scope, relative-path)` | `workspaceRead` (for `workspace`); always allowed for `extension-data` | Confined UTF-8 read (2 MiB cap, symlink & `.dcaiignore` enforced). |
| `write-file(scope, relative-path, content)` | `workspaceWrite` (for `workspace`); always allowed for `extension-data` | Confined atomic UTF-8 write (2 MiB cap, symlink, `.dcaiignore`, and protected-path `.dc/`/`.git/`/`.dcaiignore` rules enforced). |
| `http-fetch(req)` | `network` + host in `allowedNetworkHosts` | Real HTTPS fetch with async DNS pinning, private/loopback/metadata IP blocking, max 5 validated redirects (stripping `Authorization`/`Cookie`/`Proxy-Authorization` on cross-host hops), 2 MiB response cap (`128 MiB` for verified binary downloads). |
| `run-process(req)` | `processSpawn` + binary in `allowedProcesses` + Workspace Trust | Bare binary execution without shell (`sh`/`bash`/`cmd`/`pwsh` forbidden), confined `cwd`, 10s timeout, 256 KiB output cap. |
| `log(level, message)` | Always allowed | Appends a bounded log line to the Extension Host diagnostics stream. |

### Guest Exports (`world extension`)

- `activate(activation-event: string) -> result<_, string>`
- `execute-command(command-id: string, args-json: string, active-doc: option<document-snapshot>) -> result<command-result, string>`
- `analyze-document(doc: document-snapshot) -> result<list<diagnostic>, string>`
- `provide-completions(doc: document-snapshot, pos: position) -> result<list<completion-item>, string>`
- `provide-hover(doc: document-snapshot, pos: position) -> result<option<hover-result>, string>`
- `provide-code-actions(doc: document-snapshot, line: u32) -> result<list<code-action>, string>`
- `handle-chat-slash-command(name: string, prompt: string, active-doc: option<document-snapshot>) -> result<chat-response, string>`
- `resolve-chat-context(provider-id: string, query: string, active-doc: option<document-snapshot>) -> result<string, string>`

---

## 3. Security, Sandbox & Restricted Mode Guarantees

1. **Restricted Mode (Fail-Closed)**: Whenever a workspace is untrusted, all extension installs, updates, activations, WASM executions, binary downloads, and registry writes return `PermissionDenied`. Switching an open workspace to Restricted Mode immediately unloads all active WASM components and clears their commands, status bar items, and diagnostics. A trusted remote workspace never unlocks local Workspace Trust.
2. **Resource & Crash Isolation**:
   - **Fuel metering**: Every invocation runs with a strict Cranelift fuel budget (`default 2,000,000`, ceiling `50,000,000`).
   - **Epoch interruption**: A background 25 ms epoch ticker terminates infinite loops or stalled calls at `maxExecutionMs` (default `2,000 ms`, ceiling `5,000 ms`).
   - **Memory limits**: `wasmtime::StoreLimits` caps linear memory per component (default `16 MiB`, ceiling `64 MiB`).
   - **Fault isolation**: A trap or panic inside one WASM component records `lastError` on that extension only and never crashes the IDE or impacts sibling extensions.
3. **SSRF & Binary Integrity**: `ext_download_verified_binary` and `http_fetch_guarded` enforce HTTPS, reject private/loopback/link-local/CGNAT/metadata/IPv4-mapped-IPv6 addresses, pin resolved DNS IPs via `reqwest::ClientBuilder::resolve_to_addrs`, re-validate every redirect hop against `allowedNetworkHosts`, and verify mandatory 64-character SHA-256 checksums before writing artifacts.

---

## 4. Static Extension Registry Format

Dev Commander ships with **zero fictional default registries**. Teams and organizations can host static registries in any Git repository, local folder, or HTTPS static server containing `index.json` + `.dc-ext` ZIP archives:

```json
{
  "schemaVersion": 1,
  "registryId": "acme-internal",
  "name": "Acme Internal Extensions",
  "updatedAt": "2026-12-10T00:00:00Z",
  "packages": [
    {
      "id": "dev-commander.reference-todo-linter",
      "name": "Reference TODO Linter (WASM)",
      "publisher": "dev-commander",
      "description": "Reference WIT v1 TODO/FIXME linter",
      "license": "MIT",
      "categories": ["Linters", "Tools", "AI"],
      "permissions": ["workspaceRead", "wasmExecution", "editorIntelligence", "chatProvider"],
      "contributionsSummary": ["WASM Component", "1 command", "1 chat slash command"],
      "hasWasm": true,
      "latestVersion": "1.0.0",
      "releases": [
        {
          "version": "1.0.0",
          "engineRequirement": ">=0.1.0",
          "archivePath": "packages/dev-commander.reference-todo-linter/1.0.0/dev-commander.reference-todo-linter-1.0.0.dc-ext",
          "sha256": "<64-char-hex-sha256>",
          "releasedAt": "2026-12-10T00:00:00Z",
          "changelog": "Initial release"
        }
      ]
    }
  ]
}
```

Every archive downloaded from a static registry is verified against its `sha256` digest before extraction; any single-byte modification aborts installation.

---

## 5. Developer CLI (`dc ext`) & Bundled Reference Extensions

Ensure the `wasm32-unknown-unknown` target is installed (`rustup target add wasm32-unknown-unknown`). No external `wasm-tools` or `cargo-component` binary is required because `dc` encodes the WIT component in-process via `wit-component`.

```sh
# 1. Scaffold a new WIT v1 WASM extension (or --template language-pack | theme)
dc ext new "My Linter" --template wasm --dir ./my-linter

# 2. Compile Rust -> wasm32-unknown-unknown -> WebAssembly Component Model (.wasm)
dc ext build ./my-linter --release

# 3. Validate manifest & execute activation/diagnostics smoke tests in the real wasmtime host
dc ext test ./my-linter

# 4. Package deterministic .dc-ext archive with SHA-256 and update a static registry index.json
dc ext publish ./my-linter --registry-dir ./team-registry
```

### Bundled Reference Extensions in this Repository

1. **Declarative Language Pack (`extensions/reference-lang-pack`)**: Demonstrates a unified `dc-extension.toml` bundling a Tree-sitter WASM grammar (`tree-sitter-toml.wasm.gz` with verified SHA-256), highlight/outline `.scm` queries, an LSP server binary download spec with per-platform SHA-256 checksums, and a validated declarative test runner.
2. **Executable WASM Component (`extensions/reference-todo-linter`)**: Full Rust WIT v1 component providing real `TODO001`/`FIXME001` diagnostics, Command Palette action (`referenceTodo.scanSummary`), live status bar counter (`referenceTodo.counter`), notifications, completions, hover cards, quick-fix code actions, and AI Chat `/todo-audit` + `@todo-list` integration.
