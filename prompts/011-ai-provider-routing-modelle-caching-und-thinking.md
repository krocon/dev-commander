# Prompt 011: KI-Provider reparieren - Routing, Modellkatalog, Prompt-Caching, Thinking, Tools im Chat

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `prompts/ANALYSE-2026-12.md` (B1, B5, B6).
> **Prioritaet:** P0
> **Abhaengigkeiten:** -
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-ai`, `apps/ide/src-tauri/src/ai_commands.rs`, `packages/ide-workbench/src/ai`, `packages/ide-workbench/src/ai-agent`.

---

## 1. Ist-Zustand (zuerst verifizieren)

1. **Routing-Bug:** `ai_agent_run` (`ai_commands.rs:565`), Code Review, Q&A, Docs und Terminal-Suggest haben keinen `ClaudeCodeCli`-Zweig; nur Chat behandelt ihn (`ai_commands.rs:417, 495`). `ai-agent.service.ts:537-547` waehlt aber den ersten Provider mit Credentials. `ClaudeCodeCliProvider::build_request` (`providers.rs:560-579`) liefert Methode `"CLI"`, die `transport.rs:496-510` als HTTP sendet.
2. **OpenAI:** `/v1/chat/completions` mit `max_tokens` und `temperature` (`providers.rs:685-733`); fuer aktuelle Reasoning-/Codex-Modelle falsch.
3. **Modelle und Preise** fest im Code (`providers.rs:967-990, 1394-1421`, `ai.service.ts:32-38`), teils ungueltige IDs. Keine Discovery.
4. Kein Prompt-Caching, kein Extended Thinking, Tool-Use nur nicht-gestreamt im Agent-Loop. Chat: fester Einzeiler-Systemprompt, 4096 Tokens (`ai_commands.rs:403-413`).

## 2. Ziel und Anforderungen

### A. Typsicheres Routing
- `AiProviderKind` bekommt Faehigkeiten (`supports_http_chat`, `supports_tools`, `supports_agent_loop`, `is_cli`). Jeder Workflow fragt Faehigkeiten ab; ein CLI-Provider kann den HTTP-Transport gar nicht mehr erreichen (Typ-Ebene, nicht `if`).
- Agent-UI bietet nur Provider an, die den Workflow koennen; sonst klare Meldung mit Verweis auf ACP (Prompt `013`).
- Regressionstest: Kein Workflow erzeugt je einen Request mit Methode `CLI`.

### B. Modellkatalog statt Hardcoding
- Discovery ueber die Modell-Listen-Endpunkte der Provider (Anthropic, OpenAI, Gemini, Ollama `/api/tags`), gecacht mit Ablaufzeit; Offline-Fallback aus einer versionierten JSON-Datei im Repo, nicht aus Rust-Konstanten.
- Defaults auf aktuelle Modelle setzen und nur an einer Stelle pflegen. Fuer Anthropic aktuell: `claude-fable-5-2`, `claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`. IDs anderer Anbieter vor dem Eintragen gegen deren aktuelle Doku pruefen, nicht aus dem Gedaechtnis.
- Preise aus derselben Katalogdatei; unbekanntes Modell zeigt "Kosten unbekannt" statt einer Schaetzung per Substring.

### C. Anfrageformen korrigieren
- OpenAI: Responses API bzw. `max_completion_tokens`, Parameter je Modellfamilie aus dem Katalog. Aktuelle Provider-Doku lesen, bevor implementiert wird.
- Anthropic: `cache_control` auf Systemprompt, Tool-Definitionen und stabile Kontextbloecke; Cache-Read/Write-Tokens in Usage und Kostenanzeige. Extended/Adaptive Thinking konfigurierbar, Thinking-Bloecke unveraendert in der History zurueckgeben.
- Gemini und lokale Modelle: jeweilige Entsprechungen, sofern vorhanden.

### D. Streaming-Tool-Use und Chat
- Gestreamtes Tool-Calling fuer alle drei Cloud-Provider (Grundlage fuer Prompt `012`).
- Chat erhaelt lesende Tools (Datei lesen, suchen, Symbole) und einen konfigurierbaren Systemprompt inkl. Regeldateien; Token-Limit aus dem Modellkatalog.

## 3. Verifikation
- Rust-Tests gegen Loopback-Fake-Server je Provider-Format (Anthropic, OpenAI Responses, Gemini), inkl. Caching-Feldern, Thinking-Bloecken und gestreamten Tool-Calls. Bisher wird der Agent nur gegen die OpenAI-Form getestet (`live_workflows.rs:1609`).
- Optionaler, per Env-Variable aktivierter Live-Smoke-Test gegen echte APIs (nie in CI ohne Secret).
- Desktop-E2E (Prompt `010`): Agent-Lauf mit ausgewaehltem Claude-Code-Provider endet mit verstaendlicher Meldung oder laeuft ueber ACP, nie mit HTTP-Fehler.
- `pnpm check` gruen; Doku aktualisiert.
