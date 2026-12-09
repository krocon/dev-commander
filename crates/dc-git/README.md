# dc-git

Git-Browser backend engine supporting commit log & Metro graph lanes, branches, staging/hunks, worktrees, stash, blame, interactive rebase, PR workflows, and gists.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-git`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `repo/` - Modularized repository facade (`mod.rs`, `parsers.rs`, `log_history.rs`, `branches_remotes.rs`, `staging_worktree.rs`, `tests.rs`)
- `graph.rs` - Deterministic Metro commit graph lane & edge layout
- `advanced.rs` - Changelists, shelving, hunk patching, conflict versions, and interactive rebase
- `pr.rs`, `gist.rs`, `models.rs` - GitHub/GitLab PR integration, gist creation, and Git DTOs

## Verification

```bash
cargo test -p dc-git
cargo clippy -p dc-git --all-targets -- -D warnings
```
