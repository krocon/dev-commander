# dc-ai

Multi-provider AI, inline FIM completion, next-edit prediction, context/mentions engine, autonomous Agent Loop v2, and CLI agent integration.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-ai`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`, `dc-git`, `dc-index`, `dc-mcp`
- **Entry point**: `src/lib.rs`

## Main Modules

- `agent/` - Modularized agent orchestration (`mod.rs`, `engine.rs`, `policy.rs`, `patch.rs`, `ignore_redact.rs`, `review_docs.rs`, `mock_runner.rs`, `tests.rs`)
- `agent_loop.rs`, `agent_session.rs`, `agent_tools.rs`, `sessions.rs`, `worktree.rs` - Autonomous tool-calling agent loop, worktree isolation, and session store
- `providers.rs`, `catalog.rs`, `credentials.rs`, `transport.rs`, `streaming.rs`, `claude_cli.rs` - Provider routing, keychain/auth, and SSE/HTTP streaming
- `inline_completion.rs`, `next_edit.rs`, `live_workflows.rs`, `git_workflows.rs` - Ghost-text FIM, next-edit prediction, and AI Git workflows
- `mentions.rs`, `rules.rs`, `memory.rs`, `sandbox.rs`, `chat_store.rs`, `mcp.rs`, `models.rs` - Context engine, `.dc/rules`, memory, sandboxing, and DTOs

## Verification

```bash
cargo test -p dc-ai
cargo clippy -p dc-ai --all-targets -- -D warnings
```
