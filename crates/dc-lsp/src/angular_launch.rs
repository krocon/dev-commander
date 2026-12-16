//! Launch-argument resolution for Angular Language Server (`ngserver`) and per-server startup prep.

use crate::discovery::DetectedServer;
use crate::protocol::LspServerKind;
use std::path::{Path, PathBuf};

/// Prepares process launch arguments for a discovered language server (ensuring Java `-data`
/// directories exist and resolving Angular `ngserver` probe paths).
#[must_use]
pub fn prepare_server_launch_args(
    server: &DetectedServer,
    workspace_root: &Path,
    workspace_trusted: bool,
) -> Vec<String> {
    if server.kind == LspServerKind::Java
        && let Some(idx) = server.args.iter().position(|a| a == "-data")
        && let Some(data_dir) = server.args.get(idx + 1)
    {
        let _ = std::fs::create_dir_all(data_dir);
    }

    if server.kind == LspServerKind::Angular {
        resolve_angular_launch_args(
            &server.command,
            &server.args,
            workspace_root,
            workspace_trusted,
        )
    } else {
        server.args.clone()
    }
}

/// Computes `ngserver` CLI arguments including required `--tsProbeLocations` and
/// `--ngProbeLocations` so `@angular/language-server` starts cleanly across IDE-managed,
/// workspace-local, and monorepo installations without crashing on missing probe paths.
///
/// Workspace-local `node_modules` are only probed when `workspace_trusted` is `true`.
#[must_use]
pub fn resolve_angular_launch_args(
    command: &Path,
    existing_args: &[String],
    workspace_root: &Path,
    workspace_trusted: bool,
) -> Vec<String> {
    let mut args = existing_args.to_vec();
    if args.is_empty() {
        args.push("--stdio".to_owned());
    }

    let push_unique = |out: &mut Vec<String>, dir: &Path| {
        if !dir.is_dir() {
            return;
        }
        let s = dir.to_string_lossy().into_owned();
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };

    let mut command_node_modules: Vec<PathBuf> = Vec::new();
    for anc in command.ancestors().skip(1).take(5) {
        if anc.file_name().is_some_and(|n| n == "node_modules") {
            command_node_modules.push(anc.to_path_buf());
        } else {
            let candidate = anc.join("node_modules");
            if candidate.is_dir() && !command_node_modules.contains(&candidate) {
                command_node_modules.push(candidate);
            }
        }
    }

    let mut ts_probes: Vec<String> = Vec::new();
    let mut ng_probes: Vec<String> = Vec::new();

    if workspace_trusted {
        for anc in workspace_root.ancestors().take(5) {
            let nm = anc.join("node_modules");
            if nm.join("typescript").is_dir() {
                push_unique(&mut ts_probes, &nm);
            }
            if nm.join("@angular").join("language-service").is_dir() {
                push_unique(&mut ng_probes, &nm);
            }
        }
    }

    for nm in &command_node_modules {
        push_unique(&mut ts_probes, nm);
        push_unique(&mut ng_probes, nm);
    }

    // Fallback: sibling IDE-managed TypeScript servers (e.g. typescript-language-server / vtsls)
    // under the same `lsp-servers/` parent directory so untrusted workspaces or older ngserver
    // packages that omit a bundled `typescript` still resolve `typescript/lib/tsserverlibrary`.
    if let Some(lsp_root) = command
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "lsp-servers"))
    {
        for sibling in ["typescript-language-server", "vtsls"] {
            let sibling_dir = lsp_root.join(sibling);
            if let Ok(entries) = std::fs::read_dir(&sibling_dir) {
                let mut version_dirs: Vec<PathBuf> = entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                version_dirs.sort();
                for ver_dir in version_dirs.into_iter().rev() {
                    let nm = ver_dir.join("node_modules");
                    if nm.join("typescript").is_dir() {
                        push_unique(&mut ts_probes, &nm);
                    }
                }
            }
        }
    }

    if !args.iter().any(|a| a == "--tsProbeLocations") && !ts_probes.is_empty() {
        args.push("--tsProbeLocations".to_owned());
        args.push(ts_probes.join(","));
    }
    if !args.iter().any(|a| a == "--ngProbeLocations") && !ng_probes.is_empty() {
        args.push("--ngProbeLocations".to_owned());
        args.push(ng_probes.join(","));
    }
    if !args
        .iter()
        .any(|a| a == "--includeAutomaticOptionalChainCompletions")
    {
        args.push("--includeAutomaticOptionalChainCompletions".to_owned());
    }

    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angular_launch_args_include_probe_locations_and_respect_workspace_trust() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        let ws = tmp.path().join("workspace");
        let ws_ts = ws.join("node_modules").join("typescript");
        std::fs::create_dir_all(&ws_ts).expect("ws ts dir");

        let lsp_root = tmp.path().join("lsp-servers");
        let ng_nm = lsp_root
            .join("angular-language-server")
            .join("22.3.3")
            .join("node_modules");
        let ng_bin = ng_nm.join(".bin").join("ngserver");
        std::fs::create_dir_all(ng_bin.parent().expect("bin parent")).expect("ng bin dir");
        std::fs::write(&ng_bin, "#!/bin/sh\n").expect("ng bin");

        let ts_sibling_nm = lsp_root
            .join("typescript-language-server")
            .join("4.3.4")
            .join("node_modules");
        std::fs::create_dir_all(ts_sibling_nm.join("typescript")).expect("sibling ts dir");

        let base_args = vec!["--stdio".to_owned()];

        // Trusted workspace: prefers workspace `node_modules` first for TS probe, includes IDE dir for NG probe.
        let trusted = resolve_angular_launch_args(&ng_bin, &base_args, &ws, true);
        let ts_idx = trusted
            .iter()
            .position(|a| a == "--tsProbeLocations")
            .expect("--tsProbeLocations");
        let ng_idx = trusted
            .iter()
            .position(|a| a == "--ngProbeLocations")
            .expect("--ngProbeLocations");
        let ts_val = &trusted[ts_idx + 1];
        let ng_val = &trusted[ng_idx + 1];
        assert!(
            ts_val.starts_with(&ws.join("node_modules").to_string_lossy().into_owned()),
            "trusted tsProbeLocations must prioritize workspace node_modules: {ts_val}"
        );
        assert!(
            ts_val.contains(&ng_nm.to_string_lossy().into_owned()),
            "tsProbeLocations must include ngserver install node_modules: {ts_val}"
        );
        assert!(
            ng_val.contains(&ng_nm.to_string_lossy().into_owned()),
            "ngProbeLocations must include ngserver install node_modules: {ng_val}"
        );
        assert!(
            trusted
                .iter()
                .any(|a| a == "--includeAutomaticOptionalChainCompletions")
        );

        // Untrusted workspace: MUST NOT include workspace `node_modules`, still resolves sibling IDE TS.
        let untrusted = resolve_angular_launch_args(&ng_bin, &base_args, &ws, false);
        let u_ts_idx = untrusted
            .iter()
            .position(|a| a == "--tsProbeLocations")
            .expect("--tsProbeLocations");
        let u_ts_val = &untrusted[u_ts_idx + 1];
        assert!(
            !u_ts_val.contains(&ws.join("node_modules").to_string_lossy().into_owned()),
            "untrusted workspace node_modules must never be probed: {u_ts_val}"
        );
        assert!(
            u_ts_val.contains(&ts_sibling_nm.to_string_lossy().into_owned()),
            "untrusted fallback should probe sibling IDE typescript server node_modules: {u_ts_val}"
        );
    }
}
