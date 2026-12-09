# dc-k8s

Kubernetes kubeconfig discovery, cluster overview, and `kubectl` resource/log inspection backend.

## Architecture Boundary

- **Layer**: Pure, Tauri-free Rust crate (`crates/dc-k8s`). Must never depend on `tauri`.
- **Workspace dependencies**: `dc-core`
- **Entry point**: `src/lib.rs`

## Main Modules

- `kubeconfig.rs` - Kubeconfig context/namespace parsing
- `cluster.rs`, `kubectl.rs`, `models.rs` - Workload listing, pod logs, describe, and DTOs

## Verification

```bash
cargo test -p dc-k8s
cargo clippy -p dc-k8s --all-targets -- -D warnings
```
