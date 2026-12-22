use super::*;

/// Detects available JS/TS (vtsls, typescript-language-server, ngserver, vue-language-server)
/// and Rust (`rust-analyzer`) language servers for the given workspace.
///
/// Secure by default: workspace-local `node_modules/.bin` binaries are ONLY discovered when
/// `workspace_trusted` is `true` via [`detect_language_servers_for_trust`].
pub fn detect_language_servers(workspace_root: &Path) -> Vec<DetectedServer> {
    detect_language_servers_for_trust(workspace_root, false)
}

/// Detects available language servers while enforcing Workspace Trust.
///
/// When `workspace_trusted` is `false` (Restricted Mode), workspace-local `node_modules/.bin`
/// executables are strictly skipped to prevent untrusted repository RCE.
pub fn detect_language_servers_for_trust(
    workspace_root: &Path,
    workspace_trusted: bool,
) -> Vec<DetectedServer> {
    detect_language_servers_for_trust_with_dir(workspace_root, workspace_trusted, None)
}

/// Detects available language servers across IDE-managed installs (`lsp_servers_dir`),
/// trusted workspace-local binaries, global `PATH`, `CARGO_HOME`, `GOPATH/bin`, and `JavaEnv`.
pub fn detect_language_servers_for_trust_with_dir(
    workspace_root: &Path,
    workspace_trusted: bool,
    lsp_servers_dir: Option<&Path>,
) -> Vec<DetectedServer> {
    detect_servers_filtered(workspace_root, workspace_trusted, lsp_servers_dir, None)
}

/// Discovers a single requested [`LspServerKind`] without probing unrelated servers.
pub(crate) fn detect_server_for_kind_with_dir(
    workspace_root: &Path,
    kind: LspServerKind,
    workspace_trusted: bool,
    lsp_servers_dir: Option<&Path>,
) -> Option<DetectedServer> {
    detect_servers_filtered(
        workspace_root,
        workspace_trusted,
        lsp_servers_dir,
        Some(kind),
    )
    .into_iter()
    .next()
}

pub(super) fn detect_servers_filtered(
    workspace_root: &Path,
    workspace_trusted: bool,
    lsp_servers_dir: Option<&Path>,
    only_kind: Option<LspServerKind>,
) -> Vec<DetectedServer> {
    let path_env = Some(augmented_path_env());
    let cargo_home = default_cargo_home();
    let mut detected = Vec::new();
    let mut resolved_kinds: HashSet<LspServerKind> = HashSet::new();

    // Pass 0: IDE-managed isolated server installs under `<app_config_dir>/lsp-servers/`.
    if let Some(dir) = lsp_servers_dir
        && let Ok(lock) = crate::registry::load_installed_servers_lock(dir)
        && let Ok(entries) = crate::registry::lsp_registry_entries()
    {
        for entry in entries {
            if only_kind.is_some_and(|k| k != entry.server_kind) {
                continue;
            }
            if let Some(installed) = lock.servers.get(&entry.id)
                && installed.entrypoint.is_file()
            {
                resolved_kinds.insert(entry.server_kind);
                detected.push(DetectedServer {
                    kind: entry.server_kind,
                    server_id: Some(entry.id.clone()),
                    name: entry.display_name.clone(),
                    command: installed.entrypoint.clone(),
                    args: entry.args.clone(),
                    source: ServerDiscoverySource::IdeManaged,
                    initialization_options: non_empty_init_options(&entry.initialization_options),
                    env: build_ide_managed_server_env(
                        entry.install_strategy,
                        &installed.install_dir,
                    ),
                });
            }
        }
    }

    if only_kind.is_some_and(|k| resolved_kinds.contains(&k)) {
        return detected;
    }

    let env_detected = detect_with_env_filtered(
        workspace_root,
        path_env.as_deref(),
        cargo_home.as_deref(),
        workspace_trusted,
        only_kind,
    );
    for srv in env_detected {
        if !resolved_kinds.contains(&srv.kind) {
            resolved_kinds.insert(srv.kind);
            detected.push(srv);
        }
    }

    if only_kind.is_some_and(|k| resolved_kinds.contains(&k)) {
        return detected;
    }

    // Pass 2b: Registry-driven discovery across PATH, CARGO_HOME/bin, and GOPATH/bin for all
    // 30+ servers in `crates/dc-lsp/data/lsp-registry.json`.
    let go_bin = default_go_bin();
    let cargo_bin = cargo_home.as_ref().map(|c| c.join("bin"));
    if let Ok(entries) = crate::registry::lsp_registry_entries() {
        for entry in entries {
            if only_kind.is_some_and(|k| k != entry.server_kind)
                || resolved_kinds.contains(&entry.server_kind)
                || entry.server_kind == LspServerKind::RustAnalyzer
            {
                continue;
            }
            for bin in &entry.binary_names {
                if let Some(paths) = path_env.as_deref()
                    && let Some(cmd) = crate::preflight::find_verified_executable_in_path(
                        entry.server_kind,
                        paths,
                        bin,
                        workspace_root,
                    )
                {
                    resolved_kinds.insert(entry.server_kind);
                    detected.push(detected_from_registry_entry(
                        entry,
                        cmd,
                        ServerDiscoverySource::SystemPath,
                    ));
                    break;
                }
                if entry.server_kind == LspServerKind::Go
                    && let Some(ref gbin) = go_bin
                    && let Some(cmd) = resolve_executable_in_dir(gbin, bin)
                {
                    resolved_kinds.insert(entry.server_kind);
                    detected.push(detected_from_registry_entry(
                        entry,
                        cmd,
                        ServerDiscoverySource::GoBin,
                    ));
                    break;
                }
                if let Some(ref cbin) = cargo_bin
                    && matches!(
                        entry.server_kind,
                        LspServerKind::Toml | LspServerKind::Protobuf
                    )
                    && let Some(cmd) = resolve_executable_in_dir(cbin, bin)
                {
                    resolved_kinds.insert(entry.server_kind);
                    detected.push(detected_from_registry_entry(
                        entry,
                        cmd,
                        ServerDiscoverySource::Rustup,
                    ));
                    break;
                }
            }
        }
    }

    if only_kind.is_none_or(|k| k == LspServerKind::Java)
        && !detected.iter().any(|s| s.kind == LspServerKind::Java)
    {
        let java_env = crate::java_env::detect_java_environment(workspace_root, workspace_trusted);
        if java_env.jdk_version_valid
            && let Some((cmd, args)) = crate::java_env::build_jdtls_launch_command(&java_env)
        {
            detected.push(DetectedServer {
                kind: LspServerKind::Java,
                server_id: Some("jdtls".to_owned()),
                name: LspServerKind::Java.display_name().to_owned(),
                command: cmd,
                args,
                source: ServerDiscoverySource::JavaEnv,
                initialization_options: registry_init_options_for_kind(LspServerKind::Java),
                env: BTreeMap::new(),
            });
        }
    }
    detected
}

/// Deterministic variant of [`detect_language_servers`] accepting explicit `PATH` and `CARGO_HOME`
/// values for cross-platform testing without mutating process environment variables.
pub fn detect_language_servers_with_env(
    workspace_root: &Path,
    path_env: Option<&OsStr>,
    cargo_home: Option<&Path>,
) -> Vec<DetectedServer> {
    detect_language_servers_with_env_and_trust(workspace_root, path_env, cargo_home, true)
}

/// Deterministic variant of [`detect_language_servers_for_trust`] with explicit environment inputs.
pub fn detect_language_servers_with_env_and_trust(
    workspace_root: &Path,
    path_env: Option<&OsStr>,
    cargo_home: Option<&Path>,
    workspace_trusted: bool,
) -> Vec<DetectedServer> {
    detect_with_env_filtered(
        workspace_root,
        path_env,
        cargo_home,
        workspace_trusted,
        None,
    )
}

pub(crate) fn detect_with_env_filtered(
    workspace_root: &Path,
    path_env: Option<&OsStr>,
    cargo_home: Option<&Path>,
    workspace_trusted: bool,
    only_kind: Option<LspServerKind>,
) -> Vec<DetectedServer> {
    let mut detected = Vec::new();
    let mut resolved_kinds: HashSet<LspServerKind> = HashSet::new();
    let local_bin = workspace_root.join("node_modules").join(".bin");

    // Pass 1: Workspace-local node_modules/.bin ONLY when workspace is explicitly trusted.
    if workspace_trusted && local_bin.is_dir() {
        for candidate in SERVER_CANDIDATES {
            if !candidate.check_node_modules
                || only_kind.is_some_and(|k| k != candidate.kind)
                || resolved_kinds.contains(&candidate.kind)
            {
                continue;
            }
            if let Some(cmd) = resolve_executable_in_dir(&local_bin, candidate.binary) {
                resolved_kinds.insert(candidate.kind);
                detected.push(detected_from_candidate(
                    candidate,
                    cmd,
                    ServerDiscoverySource::WorkspaceNodeModules,
                ));
            }
        }
    }

    // Pass 1b: Workspace-local Python virtualenv bin dirs ONLY when workspace is explicitly trusted.
    if workspace_trusted
        && only_kind.is_none_or(|k| matches!(k, LspServerKind::Python | LspServerKind::PythonRuff))
    {
        for venv_bin in crate::python_env::workspace_venv_bin_dirs(workspace_root) {
            for candidate in SERVER_CANDIDATES {
                if !candidate.check_venv
                    || only_kind.is_some_and(|k| k != candidate.kind)
                    || resolved_kinds.contains(&candidate.kind)
                {
                    continue;
                }
                if let Some(cmd) = resolve_executable_in_dir(&venv_bin, candidate.binary) {
                    resolved_kinds.insert(candidate.kind);
                    detected.push(detected_from_candidate(
                        candidate,
                        cmd,
                        ServerDiscoverySource::WorkspaceVenv,
                    ));
                }
            }
        }
    }

    // Pass 2: Global PATH entries.
    if let Some(paths) = path_env {
        for candidate in SERVER_CANDIDATES {
            if only_kind.is_some_and(|k| k != candidate.kind)
                || resolved_kinds.contains(&candidate.kind)
            {
                continue;
            }
            if let Some(cmd) = crate::preflight::find_verified_executable_in_path(
                candidate.kind,
                paths,
                candidate.binary,
                workspace_root,
            ) {
                resolved_kinds.insert(candidate.kind);
                let mut srv =
                    detected_from_candidate(candidate, cmd, ServerDiscoverySource::SystemPath);
                if candidate.kind == LspServerKind::Java {
                    let data_dir = crate::java_env::compute_jdtls_data_dir(workspace_root, None);
                    srv.args.push("-data".to_owned());
                    srv.args.push(data_dir.to_string_lossy().into_owned());
                }
                detected.push(srv);
            }
        }
    }

    // Pass 3: Fallback to CARGO_HOME/bin/rust-analyzer (rustup component).
    if only_kind.is_none_or(|k| k == LspServerKind::RustAnalyzer)
        && !resolved_kinds.contains(&LspServerKind::RustAnalyzer)
        && let Some(cargo_dir) = cargo_home
        && let Some(cmd) = crate::preflight::resolve_verified_rust_analyzer_in_cargo_home(
            cargo_dir,
            path_env,
            workspace_root,
        )
    {
        detected.push(DetectedServer {
            kind: LspServerKind::RustAnalyzer,
            server_id: Some("rust-analyzer".to_owned()),
            name: "rust-analyzer".to_owned(),
            command: cmd,
            args: Vec::new(),
            source: ServerDiscoverySource::Rustup,
            initialization_options: registry_init_options_for_kind(LspServerKind::RustAnalyzer),
            env: BTreeMap::new(),
        });
    }

    detected
}

/// Locates the Cargo workspace root starting from `start_dir` (or file path).
///
/// Prefers an ancestor `Cargo.toml` declaring `[workspace]`, falling back to the nearest
/// `Cargo.toml` package directory.
pub fn detect_cargo_workspace_root(start_path: &Path) -> Option<PathBuf> {
    let start_dir = if start_path.is_file() {
        start_path.parent()?
    } else {
        start_path
    };

    let mut nearest_manifest_dir: Option<PathBuf> = None;
    let mut workspace_manifest_dir: Option<PathBuf> = None;

    for ancestor in start_dir.ancestors() {
        let manifest = ancestor.join("Cargo.toml");
        if manifest.is_file() {
            if nearest_manifest_dir.is_none() {
                nearest_manifest_dir = Some(ancestor.to_path_buf());
            }
            if let Ok(contents) = std::fs::read_to_string(&manifest)
                && contents.lines().any(|line| {
                    let trimmed = line.trim();
                    trimmed == "[workspace]" || trimmed.starts_with("[workspace.")
                })
            {
                workspace_manifest_dir = Some(ancestor.to_path_buf());
                break;
            }
        }
    }

    workspace_manifest_dir.or(nearest_manifest_dir)
}
