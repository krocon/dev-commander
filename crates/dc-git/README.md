# dc-git

Git-Browser backend engine supporting commit log & Metro graph lanes, branches, staging/hunks, worktrees, stash, blame, interactive rebase, PR workflows, and gists.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-git`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `repo/` - Modularized repository facade (`mod.rs`, `parsers.rs`, `log_history.rs`, `branches_remotes.rs`, `staging_worktree.rs`, `path_ops.rs`, `revision_ops.rs`, `tests.rs`)
  - `path_ops.rs` - Multi-path staging, unstaging and safe rollback with literal pathspecs
  - `revision_ops.rs` - Read-only views of other revisions: `read_file_at_revision`, `diff_path_against_rev`
- `graph.rs` - Deterministic Metro commit graph lane & edge layout
- `advanced.rs` - Changelists, shelving, hunk patching, conflict versions, and interactive rebase
- `pr.rs`, `gist.rs`, `models.rs` - GitHub/GitLab PR integration, gist creation, and Git DTOs

## Verification

```bash
cargo test -p dc-git
cargo clippy -p dc-git --all-targets -- -D warnings
```
