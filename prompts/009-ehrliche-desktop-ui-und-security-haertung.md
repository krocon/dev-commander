# Prompt 009: Ehrliche Desktop-UI, Workspace-Trust-Luecken und Command-Scoping

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`, `prompts/ANALYSE-2026-12.md` (B9, B10, B11).
> **Prioritaet:** P0
> **Abhaengigkeiten:** -
> **Groesse:** M-L
> **Betroffene Bereiche:** `apps/ide/src-tauri`, `apps/tauri-bridge`, `crates/dc-core`, `crates/dc-debug`, `crates/dc-ai`, `packages/ide-workbench`.

---

## 1. Ist-Zustand (zuerst im Code verifizieren)

1. Simulations-Controls sind in der Desktop-App sichtbar:
   - "+ Simulate Guest" (`packages/ide-workbench/.../collab-panel.component.ts:162-165`).
   - "Capture Ping" erzeugt eine erfundene Netzwerkzeile (`web-studio-panel.component.ts:548`, `web-studio.service.ts:1234`).
   - "Simulated Debug Session (Mock DAP)" wird immer angeboten und umgeht den Trust-Check (`crates/dc-debug/src/launch.rs:515, 849`, `debug_test_http_commands.rs:148, 166`).
   - Profiler `attachToPid`/`stepInstruction` aendern nur UI-State (`profiler.service.ts:1276-1310`).
   - Dauerhaftes "Offline Preview"-Badge ohne `@if` (`remote-k8s-panel.component.ts:64-69`).
2. Trust-Luecken in Rust: `shell_spawn_session` (`apps/tauri-bridge/src/shell.rs:26`), k8s apply/scale, SSH-Tunnel, VSIX-Install (`platform_wave4_commands.rs`), Docker-Run (`sql_docker_commands.rs`) pruefen keinen Workspace-Trust. Der Trust-Store-Pfad (`config_dir`) kommt vom Aufrufer; `security_trust_folder` ist selbst ein Webview-Command.
3. Ca. 476 Commands sind ohne App-Manifest/Scope aufrufbar (`build.rs` deklariert kein Manifest; Capabilities nur `core:default`).
4. Agent-"Sandbox" ist `Command::new` mit cwd und Timeout (`crates/dc-ai/src/live_workflows.rs:1223-1255`); Policy `supervisedWorkspace` genehmigt Shell automatisch (`agent.rs:1005`).
5. Tote Mock-Exporte in `dc-ai/src/agent.rs` (`run_mock_agent_session`, `answer_codebase_question_mock`) und `MarketplaceClient::default()` mit fiktiver Registry (`dc-ext/src/marketplace.rs:385-429`).

## 2. Ziel und Anforderungen

### A. Ehrliche UI
- Alle Simulations-Controls nur im Browser-Fake-Modus rendern (ein zentrales `isDesktopRuntime`-Signal, kein Streuen von Einzelchecks).
- Funktionen ohne echtes Backend zeigen einen leeren Zustand mit Erklaerung statt Scheindaten. Profiler-Attach und Instruction-Step entweder echt verdrahten oder entfernen.
- Mock-DAP-Adapter aus den Desktop-Presets entfernen; in Tests bleibt er nutzbar.
- Tote Mock-Exporte loeschen oder hinter `#[cfg(test)]` verschieben.

### B. Workspace-Trust lueckenlos
- Ein Guard `require_trusted_workspace(path)` als einziger Weg; fuer jeden Command, der Prozesse startet, Netzwerk oeffnet oder ausserhalb des Workspace schreibt.
- Trust-Store-Pfad wird in Rust aus dem App-Config-Verzeichnis bestimmt, nie aus Aufrufer-Argumenten. `security_trust_folder` verlangt eine native Bestaetigung (Tauri-Dialog), die die Webview nicht selbst ausloesen kann.
- `scripts/check-ipc-wiring.mjs` erweitern: Liste "gefaehrlicher" Commands, CI schlaegt fehl, wenn einer keinen Guard aufruft.

### C. Command-Scoping
- App-Manifest in `build.rs` mit expliziten Permissions; Capabilities pro Fenster (IDE-Hauptfenster vs. abgekoppelte Fenster vs. Preview-Iframes). Preview-/Markdown-/Web-Studio-Inhalte duerfen keine Commands aufrufen.
- CSP pruefen: `frame-src` auf die tatsaechlich gestarteten Preview-Ports begrenzen.

### D. Agent-Kommandos
- Echte Isolation fuer `run_command`: macOS `sandbox-exec`-Profil, Linux `bwrap`/Landlock, Windows Job Object + eingeschraenktes Token; Schreibzugriff nur auf den Workspace (bzw. Worktree), Netzwerk standardmaessig aus.
- Freigabestufen: `ask` (Default), `allowlist` (benannte Kommando-Praefixe), `auto` nur mit aktiver Sandbox. Keine Policy genehmigt Shell ohne Sandbox automatisch.
- Faellt die Sandbox auf einer Plattform aus, wird das in der UI klar benannt und auf `ask` zurueckgestuft.

## 3. Verifikation
- Rust-Tests: jeder gefaehrliche Command liefert `PermissionDenied` im Restricted Mode; Sandbox verhindert Schreiben ausserhalb des Workspace und Netzwerkzugriff (pro Plattform, per `#[cfg]`).
- Vitest: Simulations-Controls erscheinen nicht, wenn ein Backend vorhanden ist.
- `pnpm ipc:check` deckt die Guard-Regel ab; `pnpm check` gruen.
- Doku: `docs/architecture.md` (Sicherheitsmodell), `prompts/README.md`.
