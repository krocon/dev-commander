//! Cross-platform language server auto-detection and Rust Cargo gutter target extraction.

use crate::protocol::LspServerKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Where a language server executable was discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ServerDiscoverySource {
    IdeManaged,
    CustomConfig,
    WorkspaceNodeModules,
    WorkspaceVenv,
    SystemPath,
    Rustup,
    GoBin,
    JavaEnv,
}

/// A discovered language server binary and its stdio launch arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DetectedServer {
    pub kind: LspServerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_id: Option<String>,
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub source: ServerDiscoverySource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub initialization_options: Option<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// Computes required runtime environment variables for an IDE-managed isolated installation
/// (e.g. `GEM_HOME`/`GEM_PATH` for isolated Ruby gems, `VIRTUAL_ENV` for isolated Python venvs).
#[must_use]
pub fn build_ide_managed_server_env(
    strategy: crate::registry::LspInstallStrategy,
    install_dir: &Path,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    match strategy {
        crate::registry::LspInstallStrategy::Gem => {
            let gem_dir = install_dir.join("gem");
            let gem_str = gem_dir.to_string_lossy().into_owned();
            env.insert("GEM_HOME".to_owned(), gem_str.clone());
            let sep = if cfg!(windows) { ";" } else { ":" };
            let gem_path = match std::env::var("GEM_PATH") {
                Ok(existing) if !existing.trim().is_empty() => format!("{gem_str}{sep}{existing}"),
                _ => gem_str,
            };
            env.insert("GEM_PATH".to_owned(), gem_path);
        }
        crate::registry::LspInstallStrategy::Pip | crate::registry::LspInstallStrategy::Uv => {
            let venv_dir = install_dir.join("venv");
            env.insert(
                "VIRTUAL_ENV".to_owned(),
                venv_dir.to_string_lossy().into_owned(),
            );
        }
        _ => {}
    }
    env
}

fn non_empty_init_options(val: &Value) -> Option<Value> {
    match val {
        Value::Null => None,
        Value::Object(map) if map.is_empty() => None,
        other => Some(other.clone()),
    }
}

fn registry_init_options_for_kind(kind: LspServerKind) -> Option<Value> {
    let entries = crate::registry::lsp_registry_entries().ok()?;
    entries
        .iter()
        .find(|e| e.server_kind == kind)
        .and_then(|e| non_empty_init_options(&e.initialization_options))
}

/// Kind of runnable Cargo target discovered in a Rust source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RustRunnableKind {
    Main,
    Test,
    AsyncTest,
}

/// A runnable Rust gutter target (`fn main()`, `#[test]`, or `#[tokio::test]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RustRunnableTarget {
    pub kind: RustRunnableKind,
    pub name: String,
    /// Exact 1-based line number of the `fn` declaration.
    pub line: usize,
    /// Human-readable Cargo command (e.g. `cargo run` or `cargo test my_test`).
    pub command: String,
    /// Argument list to pass to `cargo`.
    pub args: Vec<String>,
}

struct ServerCandidate {
    kind: LspServerKind,
    binary: &'static str,
    display_name: &'static str,
    args: &'static [&'static str],
    check_node_modules: bool,
    check_venv: bool,
}

const SERVER_CANDIDATES: &[ServerCandidate] = &[
    ServerCandidate {
        kind: LspServerKind::TypeScript,
        binary: "vtsls",
        display_name: "vtsls (TypeScript / JS)",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::TypeScript,
        binary: "typescript-language-server",
        display_name: "typescript-language-server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Eslint,
        binary: "vscode-eslint-language-server",
        display_name: "ESLint Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Angular,
        binary: "ngserver",
        display_name: "Angular Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Vue,
        binary: "vue-language-server",
        display_name: "Vue Language Server (Volar)",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::RustAnalyzer,
        binary: "rust-analyzer",
        display_name: "rust-analyzer",
        args: &[],
        check_node_modules: false,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Java,
        binary: "jdtls",
        display_name: "Eclipse JDT Language Server (jdtls)",
        args: &[],
        check_node_modules: false,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Html,
        binary: "vscode-html-language-server",
        display_name: "HTML Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Css,
        binary: "vscode-css-language-server",
        display_name: "CSS Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Json,
        binary: "vscode-json-language-server",
        display_name: "JSON Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Tailwind,
        binary: "tailwindcss-language-server",
        display_name: "Tailwind CSS Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Svelte,
        binary: "svelteserver",
        display_name: "Svelte Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Svelte,
        binary: "svelte-language-server",
        display_name: "Svelte Language Server",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Sql,
        binary: "sqls",
        display_name: "sqls (SQL Language Server)",
        args: &[],
        check_node_modules: false,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Sql,
        binary: "sql-language-server",
        display_name: "sql-language-server",
        args: &["up", "--method", "stdio"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Sql,
        binary: "postgres-language-server",
        display_name: "postgres-language-server",
        args: &["lsp-proxy"],
        check_node_modules: true,
        check_venv: false,
    },
    ServerCandidate {
        kind: LspServerKind::Python,
        binary: "basedpyright-langserver",
        display_name: "basedpyright (Python)",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: true,
    },
    ServerCandidate {
        kind: LspServerKind::Python,
        binary: "pyright-langserver",
        display_name: "pyright (Python)",
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: true,
    },
    ServerCandidate {
        kind: LspServerKind::Python,
        binary: "pylsp",
        display_name: "pylsp (Python)",
        args: &[],
        check_node_modules: false,
        check_venv: true,
    },
    ServerCandidate {
        kind: LspServerKind::PythonRuff,
        binary: "ruff",
        display_name: "Ruff (Python Linter)",
        args: &["server"],
        check_node_modules: false,
        check_venv: true,
    },
];

#[cfg(unix)]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let metadata = std::fs::metadata(&candidate).ok()?;
    if metadata.is_file() && (metadata.permissions().mode() & 0o111 != 0) {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(windows)]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    const EXTENSIONS: &[&str] = &[".cmd", ".exe", ".bat", ""];
    for ext in EXTENSIONS {
        let candidate = dir.join(format!("{binary}{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(any(unix, windows)))]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    let candidate = dir.join(binary);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn find_in_path_env(path_env: &OsStr, binary: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_env) {
        if let Some(found) = resolve_executable_in_dir(&dir, binary) {
            return Some(found);
        }
    }
    None
}

/// Locates an executable binary in the current process `PATH`.
pub fn find_executable_in_path(binary: &str) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    find_in_path_env(&path_env, binary)
}

fn default_go_bin() -> Option<PathBuf> {
    if let Some(gobin) = std::env::var_os("GOBIN")
        && !gobin.is_empty()
    {
        return Some(PathBuf::from(gobin));
    }
    if let Some(gopath) = std::env::var_os("GOPATH")
        && !gopath.is_empty()
    {
        return Some(PathBuf::from(gopath).join("bin"));
    }
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(any(unix, windows)))]
    let home: Option<std::ffi::OsString> = None;

    home.map(|h| PathBuf::from(h).join("go").join("bin"))
}

fn default_cargo_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CARGO_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(any(unix, windows)))]
    let home: Option<std::ffi::OsString> = None;

    home.map(|h| PathBuf::from(h).join(".cargo"))
}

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
    let path_env = std::env::var_os("PATH");
    let cargo_home = default_cargo_home();
    let mut detected = Vec::new();
    let mut resolved_kinds: HashSet<LspServerKind> = HashSet::new();

    // Pass 0: IDE-managed isolated server installs under `<app_config_dir>/lsp-servers/`.
    if let Some(dir) = lsp_servers_dir
        && let Ok(lock) = crate::registry::load_installed_servers_lock(dir)
        && let Ok(entries) = crate::registry::lsp_registry_entries()
    {
        for entry in entries {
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

    let env_detected = detect_language_servers_with_env_and_trust(
        workspace_root,
        path_env.as_deref(),
        cargo_home.as_deref(),
        workspace_trusted,
    );
    for srv in env_detected {
        if !resolved_kinds.contains(&srv.kind) {
            resolved_kinds.insert(srv.kind);
            detected.push(srv);
        }
    }

    // Pass 2b: Registry-driven discovery across PATH, CARGO_HOME/bin, and GOPATH/bin for all
    // 30+ servers in `crates/dc-lsp/data/lsp-registry.json`.
    let go_bin = default_go_bin();
    let cargo_bin = cargo_home.as_ref().map(|c| c.join("bin"));
    if let Ok(entries) = crate::registry::lsp_registry_entries() {
        for entry in entries {
            if resolved_kinds.contains(&entry.server_kind) {
                continue;
            }
            for bin in &entry.binary_names {
                if let Some(paths) = path_env.as_deref()
                    && let Some(cmd) = find_in_path_env(paths, bin)
                {
                    resolved_kinds.insert(entry.server_kind);
                    detected.push(DetectedServer {
                        kind: entry.server_kind,
                        server_id: Some(entry.id.clone()),
                        name: entry.display_name.clone(),
                        command: cmd,
                        args: entry.args.clone(),
                        source: ServerDiscoverySource::SystemPath,
                        initialization_options: non_empty_init_options(
                            &entry.initialization_options,
                        ),
                        env: BTreeMap::new(),
                    });
                    break;
                }
                if entry.server_kind == LspServerKind::Go
                    && let Some(ref gbin) = go_bin
                    && let Some(cmd) = resolve_executable_in_dir(gbin, bin)
                {
                    resolved_kinds.insert(entry.server_kind);
                    detected.push(DetectedServer {
                        kind: entry.server_kind,
                        server_id: Some(entry.id.clone()),
                        name: entry.display_name.clone(),
                        command: cmd,
                        args: entry.args.clone(),
                        source: ServerDiscoverySource::GoBin,
                        initialization_options: non_empty_init_options(
                            &entry.initialization_options,
                        ),
                        env: BTreeMap::new(),
                    });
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
                    detected.push(DetectedServer {
                        kind: entry.server_kind,
                        server_id: Some(entry.id.clone()),
                        name: entry.display_name.clone(),
                        command: cmd,
                        args: entry.args.clone(),
                        source: ServerDiscoverySource::Rustup,
                        initialization_options: non_empty_init_options(
                            &entry.initialization_options,
                        ),
                        env: BTreeMap::new(),
                    });
                    break;
                }
            }
        }
    }

    if !detected.iter().any(|s| s.kind == LspServerKind::Java) {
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
    let mut detected = Vec::new();
    let mut resolved_kinds: HashSet<LspServerKind> = HashSet::new();
    let local_bin = workspace_root.join("node_modules").join(".bin");

    // Pass 1: Workspace-local node_modules/.bin ONLY when workspace is explicitly trusted.
    if workspace_trusted && local_bin.is_dir() {
        for candidate in SERVER_CANDIDATES {
            if !candidate.check_node_modules || resolved_kinds.contains(&candidate.kind) {
                continue;
            }
            if let Some(cmd) = resolve_executable_in_dir(&local_bin, candidate.binary) {
                resolved_kinds.insert(candidate.kind);
                detected.push(DetectedServer {
                    kind: candidate.kind,
                    server_id: None,
                    name: candidate.display_name.to_owned(),
                    command: cmd,
                    args: candidate.args.iter().map(|s| (*s).to_owned()).collect(),
                    source: ServerDiscoverySource::WorkspaceNodeModules,
                    initialization_options: registry_init_options_for_kind(candidate.kind),
                    env: BTreeMap::new(),
                });
            }
        }
    }

    // Pass 1b: Workspace-local Python virtualenv bin dirs ONLY when workspace is explicitly trusted.
    if workspace_trusted {
        for venv_bin in crate::python_env::workspace_venv_bin_dirs(workspace_root) {
            for candidate in SERVER_CANDIDATES {
                if !candidate.check_venv || resolved_kinds.contains(&candidate.kind) {
                    continue;
                }
                if let Some(cmd) = resolve_executable_in_dir(&venv_bin, candidate.binary) {
                    resolved_kinds.insert(candidate.kind);
                    detected.push(DetectedServer {
                        kind: candidate.kind,
                        server_id: None,
                        name: candidate.display_name.to_owned(),
                        command: cmd,
                        args: candidate.args.iter().map(|s| (*s).to_owned()).collect(),
                        source: ServerDiscoverySource::WorkspaceVenv,
                        initialization_options: registry_init_options_for_kind(candidate.kind),
                        env: BTreeMap::new(),
                    });
                }
            }
        }
    }

    // Pass 2: Global PATH entries.
    if let Some(paths) = path_env {
        for candidate in SERVER_CANDIDATES {
            if resolved_kinds.contains(&candidate.kind) {
                continue;
            }
            if let Some(cmd) = find_in_path_env(paths, candidate.binary) {
                resolved_kinds.insert(candidate.kind);
                let mut args: Vec<String> =
                    candidate.args.iter().map(|s| (*s).to_owned()).collect();
                if candidate.kind == LspServerKind::Java {
                    let data_dir = crate::java_env::compute_jdtls_data_dir(workspace_root, None);
                    args.push("-data".to_owned());
                    args.push(data_dir.to_string_lossy().into_owned());
                }
                detected.push(DetectedServer {
                    kind: candidate.kind,
                    server_id: None,
                    name: candidate.display_name.to_owned(),
                    command: cmd,
                    args,
                    source: ServerDiscoverySource::SystemPath,
                    initialization_options: registry_init_options_for_kind(candidate.kind),
                    env: BTreeMap::new(),
                });
            }
        }
    }

    // Pass 3: Fallback to CARGO_HOME/bin/rust-analyzer (rustup component).
    if !resolved_kinds.contains(&LspServerKind::RustAnalyzer)
        && let Some(cargo_dir) = cargo_home
    {
        let cargo_bin = cargo_dir.join("bin");
        if let Some(cmd) = resolve_executable_in_dir(&cargo_bin, "rust-analyzer") {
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

/// Ordered set of language servers applicable to a single document (primary + supplementary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentServerPlan {
    pub primary: LspServerKind,
    pub supplementary: Vec<LspServerKind>,
}

impl DocumentServerPlan {
    /// Returns all server kinds in priority order (`[primary, supplementary...]`).
    #[must_use]
    pub fn all_kinds(&self) -> Vec<LspServerKind> {
        let mut out = Vec::with_capacity(1 + self.supplementary.len());
        out.push(self.primary);
        for &kind in &self.supplementary {
            if !out.contains(&kind) {
                out.push(kind);
            }
        }
        out
    }
}

/// Maps an editor language ID to its primary and supplementary LSP server kinds.
#[must_use]
pub fn server_kinds_for_language_id(language_id: &str) -> Option<DocumentServerPlan> {
    let plan = match language_id.trim().to_ascii_lowercase().as_str() {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "ts" | "tsx"
        | "js" | "jsx" | "mjs" | "cjs" => DocumentServerPlan {
            primary: LspServerKind::TypeScript,
            supplementary: vec![
                LspServerKind::Eslint,
                LspServerKind::Angular,
                LspServerKind::Tailwind,
            ],
        },
        "angular" | "angular-html" => DocumentServerPlan {
            primary: LspServerKind::Angular,
            supplementary: vec![LspServerKind::Html, LspServerKind::Tailwind],
        },
        "vue" => DocumentServerPlan {
            primary: LspServerKind::Vue,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "rust" | "rs" => DocumentServerPlan {
            primary: LspServerKind::RustAnalyzer,
            supplementary: Vec::new(),
        },
        "java" => DocumentServerPlan {
            primary: LspServerKind::Java,
            supplementary: Vec::new(),
        },
        "html" | "htm" => DocumentServerPlan {
            primary: LspServerKind::Html,
            supplementary: vec![LspServerKind::Angular, LspServerKind::Tailwind],
        },
        "css" | "scss" | "less" => DocumentServerPlan {
            primary: LspServerKind::Css,
            supplementary: vec![LspServerKind::Tailwind],
        },
        "json" | "jsonc" => DocumentServerPlan {
            primary: LspServerKind::Json,
            supplementary: Vec::new(),
        },
        "svelte" => DocumentServerPlan {
            primary: LspServerKind::Svelte,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "sql" | "ddl" | "dml" => DocumentServerPlan {
            primary: LspServerKind::Sql,
            supplementary: Vec::new(),
        },
        "python" | "py" | "pyi" | "pyw" => DocumentServerPlan {
            primary: LspServerKind::Python,
            supplementary: vec![LspServerKind::PythonRuff],
        },
        "go" | "golang" => DocumentServerPlan {
            primary: LspServerKind::Go,
            supplementary: Vec::new(),
        },
        "c" | "cpp" | "c++" | "cxx" => DocumentServerPlan {
            primary: LspServerKind::Clangd,
            supplementary: Vec::new(),
        },
        "csharp" | "c_sharp" | "cs" => DocumentServerPlan {
            primary: LspServerKind::CSharp,
            supplementary: Vec::new(),
        },
        "php" => DocumentServerPlan {
            primary: LspServerKind::Php,
            supplementary: Vec::new(),
        },
        "ruby" | "rb" => DocumentServerPlan {
            primary: LspServerKind::Ruby,
            supplementary: Vec::new(),
        },
        "kotlin" | "kt" => DocumentServerPlan {
            primary: LspServerKind::Kotlin,
            supplementary: Vec::new(),
        },
        "swift" => DocumentServerPlan {
            primary: LspServerKind::Swift,
            supplementary: Vec::new(),
        },
        "bash" | "sh" | "shell" | "shellscript" | "zsh" => DocumentServerPlan {
            primary: LspServerKind::Bash,
            supplementary: Vec::new(),
        },
        "yaml" | "yml" => DocumentServerPlan {
            primary: LspServerKind::Yaml,
            supplementary: Vec::new(),
        },
        "toml" => DocumentServerPlan {
            primary: LspServerKind::Toml,
            supplementary: Vec::new(),
        },
        "dockerfile" | "containerfile" => DocumentServerPlan {
            primary: LspServerKind::Dockerfile,
            supplementary: Vec::new(),
        },
        "lua" => DocumentServerPlan {
            primary: LspServerKind::Lua,
            supplementary: Vec::new(),
        },
        "zig" => DocumentServerPlan {
            primary: LspServerKind::Zig,
            supplementary: Vec::new(),
        },
        "hcl" | "terraform" | "tf" => DocumentServerPlan {
            primary: LspServerKind::Terraform,
            supplementary: Vec::new(),
        },
        "graphql" | "gql" => DocumentServerPlan {
            primary: LspServerKind::GraphQl,
            supplementary: Vec::new(),
        },
        "protobuf" | "proto" => DocumentServerPlan {
            primary: LspServerKind::Protobuf,
            supplementary: Vec::new(),
        },
        _ => return None,
    };
    Some(plan)
}

/// Maps a file path (including extensionless well-known filenames like `Dockerfile`,
/// `Containerfile`, `Gemfile`, `Rakefile`) to its primary and supplementary LSP server kinds.
#[must_use]
pub fn server_kinds_for_path(path: &Path) -> Option<DocumentServerPlan> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower == "dockerfile"
            || lower.starts_with("dockerfile.")
            || lower == "containerfile"
            || lower.starts_with("containerfile.")
        {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Dockerfile,
                supplementary: Vec::new(),
            });
        }
        if matches!(
            lower.as_str(),
            "gemfile" | "rakefile" | "guardfile" | "vagrantfile"
        ) {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Ruby,
                supplementary: Vec::new(),
            });
        }
        if matches!(lower.as_str(), "go.mod" | "go.work") {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Go,
                supplementary: Vec::new(),
            });
        }
        if lower == "package.swift" {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Swift,
                supplementary: Vec::new(),
            });
        }
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let plan = match ext.as_str() {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => DocumentServerPlan {
            primary: LspServerKind::TypeScript,
            supplementary: vec![
                LspServerKind::Eslint,
                LspServerKind::Angular,
                LspServerKind::Tailwind,
            ],
        },
        "vue" => DocumentServerPlan {
            primary: LspServerKind::Vue,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "rs" => DocumentServerPlan {
            primary: LspServerKind::RustAnalyzer,
            supplementary: Vec::new(),
        },
        "java" => DocumentServerPlan {
            primary: LspServerKind::Java,
            supplementary: Vec::new(),
        },
        "html" | "htm" => DocumentServerPlan {
            primary: LspServerKind::Html,
            supplementary: vec![LspServerKind::Angular, LspServerKind::Tailwind],
        },
        "css" | "scss" | "less" => DocumentServerPlan {
            primary: LspServerKind::Css,
            supplementary: vec![LspServerKind::Tailwind],
        },
        "json" | "jsonc" => DocumentServerPlan {
            primary: LspServerKind::Json,
            supplementary: Vec::new(),
        },
        "svelte" => DocumentServerPlan {
            primary: LspServerKind::Svelte,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "sql" | "ddl" | "dml" => DocumentServerPlan {
            primary: LspServerKind::Sql,
            supplementary: Vec::new(),
        },
        "py" | "pyi" | "pyw" => DocumentServerPlan {
            primary: LspServerKind::Python,
            supplementary: vec![LspServerKind::PythonRuff],
        },
        "go" => DocumentServerPlan {
            primary: LspServerKind::Go,
            supplementary: Vec::new(),
        },
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => DocumentServerPlan {
            primary: LspServerKind::Clangd,
            supplementary: Vec::new(),
        },
        "cs" | "csx" => DocumentServerPlan {
            primary: LspServerKind::CSharp,
            supplementary: Vec::new(),
        },
        "php" | "phtml" | "php5" => DocumentServerPlan {
            primary: LspServerKind::Php,
            supplementary: Vec::new(),
        },
        "rb" | "rake" | "gemspec" | "ru" => DocumentServerPlan {
            primary: LspServerKind::Ruby,
            supplementary: Vec::new(),
        },
        "kt" | "kts" => DocumentServerPlan {
            primary: LspServerKind::Kotlin,
            supplementary: Vec::new(),
        },
        "swift" => DocumentServerPlan {
            primary: LspServerKind::Swift,
            supplementary: Vec::new(),
        },
        "sh" | "bash" | "zsh" | "ksh" => DocumentServerPlan {
            primary: LspServerKind::Bash,
            supplementary: Vec::new(),
        },
        "yaml" | "yml" => DocumentServerPlan {
            primary: LspServerKind::Yaml,
            supplementary: Vec::new(),
        },
        "toml" => DocumentServerPlan {
            primary: LspServerKind::Toml,
            supplementary: Vec::new(),
        },
        "dockerfile" | "containerfile" => DocumentServerPlan {
            primary: LspServerKind::Dockerfile,
            supplementary: Vec::new(),
        },
        "lua" => DocumentServerPlan {
            primary: LspServerKind::Lua,
            supplementary: Vec::new(),
        },
        "zig" | "zon" => DocumentServerPlan {
            primary: LspServerKind::Zig,
            supplementary: Vec::new(),
        },
        "tf" | "tfvars" | "hcl" => DocumentServerPlan {
            primary: LspServerKind::Terraform,
            supplementary: Vec::new(),
        },
        "graphql" | "gql" => DocumentServerPlan {
            primary: LspServerKind::GraphQl,
            supplementary: Vec::new(),
        },
        "proto" => DocumentServerPlan {
            primary: LspServerKind::Protobuf,
            supplementary: Vec::new(),
        },
        _ => return None,
    };
    Some(plan)
}

fn find_containing_workspace_folder<'a>(
    file_path: &Path,
    workspace_folders: &'a [PathBuf],
) -> Option<&'a Path> {
    workspace_folders
        .iter()
        .filter(|folder| file_path.starts_with(folder.as_path()))
        .max_by_key(|folder| folder.components().count())
        .map(PathBuf::as_path)
}

fn find_nearest_marker_within(
    start_dir: &Path,
    boundary: Option<&Path>,
    markers: &[&str],
) -> Option<PathBuf> {
    for ancestor in start_dir.ancestors() {
        if markers.iter().any(|m| ancestor.join(m).is_file()) {
            return Some(ancestor.to_path_buf());
        }
        if let Some(bound) = boundary
            && ancestor == bound
        {
            break;
        }
    }
    None
}

/// Resolves the most specific project root directory for a custom LSP server using its
/// declared `root_markers` (matching either files or directories such as `.git`).
#[must_use]
pub fn detect_project_root_for_custom_markers(
    file_path: &Path,
    root_markers: &[String],
    workspace_folders: &[PathBuf],
) -> PathBuf {
    let start_dir = if file_path.is_dir() {
        file_path
    } else {
        file_path.parent().unwrap_or(file_path)
    };
    let boundary = find_containing_workspace_folder(file_path, workspace_folders);
    let fallback = boundary
        .map(Path::to_path_buf)
        .or_else(|| workspace_folders.first().cloned())
        .unwrap_or_else(|| start_dir.to_path_buf());
    if root_markers.is_empty() {
        return fallback;
    }
    for ancestor in start_dir.ancestors() {
        if root_markers
            .iter()
            .any(|m| !m.trim().is_empty() && ancestor.join(m).exists())
        {
            return ancestor.to_path_buf();
        }
        if let Some(bound) = boundary
            && ancestor == bound
        {
            break;
        }
    }
    fallback
}

/// Resolves the most specific project root directory for `file_path` and `kind` within
/// `workspace_folders`, supporting monorepos with independent sub-projects
/// (`Cargo.toml`, `tsconfig.json`, `pyproject.toml`, `pom.xml`, etc.).
#[must_use]
pub fn detect_project_root_for_file(
    file_path: &Path,
    kind: LspServerKind,
    workspace_folders: &[PathBuf],
) -> PathBuf {
    let start_dir = if file_path.is_dir() {
        file_path
    } else {
        file_path.parent().unwrap_or(file_path)
    };
    let boundary = find_containing_workspace_folder(file_path, workspace_folders);
    let fallback = boundary
        .map(Path::to_path_buf)
        .or_else(|| workspace_folders.first().cloned())
        .unwrap_or_else(|| start_dir.to_path_buf());

    match kind {
        LspServerKind::RustAnalyzer => {
            if let Some(cargo_root) = detect_cargo_workspace_root(file_path) {
                if let Some(bound) = boundary {
                    if cargo_root.starts_with(bound) {
                        return cargo_root;
                    }
                } else {
                    return cargo_root;
                }
            }
            find_nearest_marker_within(start_dir, boundary, &["Cargo.toml"]).unwrap_or(fallback)
        }
        LspServerKind::TypeScript => {
            find_nearest_marker_within(start_dir, boundary, &["tsconfig.json", "jsconfig.json"])
                .or_else(|| find_nearest_marker_within(start_dir, boundary, &["package.json"]))
                .unwrap_or(fallback)
        }
        LspServerKind::Eslint => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "eslint.config.mjs",
                "eslint.config.js",
                "eslint.config.cjs",
                "eslint.config.ts",
                ".eslintrc.json",
                ".eslintrc.js",
                ".eslintrc.cjs",
                ".eslintrc.yml",
                ".eslintrc.yaml",
                ".eslintrc",
            ],
        )
        .or_else(|| find_nearest_marker_within(start_dir, boundary, &["package.json"]))
        .unwrap_or(fallback),
        LspServerKind::Angular => {
            find_nearest_marker_within(start_dir, boundary, &["angular.json", "tsconfig.json"])
                .unwrap_or(fallback)
        }
        LspServerKind::Tailwind => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "tailwind.config.js",
                "tailwind.config.ts",
                "tailwind.config.mjs",
                "tailwind.config.cjs",
            ],
        )
        .or_else(|| find_nearest_marker_within(start_dir, boundary, &["package.json"]))
        .unwrap_or(fallback),
        LspServerKind::Vue
        | LspServerKind::Svelte
        | LspServerKind::Html
        | LspServerKind::Css
        | LspServerKind::Json => {
            find_nearest_marker_within(start_dir, boundary, &["package.json"]).unwrap_or(fallback)
        }
        LspServerKind::Python => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "pyproject.toml",
                "pyrightconfig.json",
                "setup.cfg",
                "requirements.txt",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::PythonRuff => find_nearest_marker_within(
            start_dir,
            boundary,
            &["ruff.toml", ".ruff.toml", "pyproject.toml"],
        )
        .unwrap_or(fallback),
        LspServerKind::Java => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "pom.xml",
                "build.gradle",
                "build.gradle.kts",
                "settings.gradle",
                "settings.gradle.kts",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::Sql => fallback,
        LspServerKind::Go => {
            find_nearest_marker_within(start_dir, boundary, &["go.work", "go.mod"])
                .unwrap_or(fallback)
        }
        LspServerKind::Clangd => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "compile_commands.json",
                "CMakeLists.txt",
                ".clangd",
                "Makefile",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::CSharp => find_nearest_marker_within(
            start_dir,
            boundary,
            &["global.json", "Directory.Build.props"],
        )
        .unwrap_or(fallback),
        LspServerKind::Php => {
            find_nearest_marker_within(start_dir, boundary, &["composer.json"]).unwrap_or(fallback)
        }
        LspServerKind::Ruby => {
            find_nearest_marker_within(start_dir, boundary, &["Gemfile", ".ruby-version"])
                .unwrap_or(fallback)
        }
        LspServerKind::Kotlin => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "settings.gradle.kts",
                "build.gradle.kts",
                "build.gradle",
                "pom.xml",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::Swift => {
            find_nearest_marker_within(start_dir, boundary, &["Package.swift"]).unwrap_or(fallback)
        }
        LspServerKind::Toml => find_nearest_marker_within(
            start_dir,
            boundary,
            &[".taplo.toml", "Cargo.toml", "pyproject.toml"],
        )
        .unwrap_or(fallback),
        LspServerKind::Lua => find_nearest_marker_within(
            start_dir,
            boundary,
            &[".luarc.json", ".luarc.jsonc", ".stylua.toml"],
        )
        .unwrap_or(fallback),
        LspServerKind::Zig => {
            find_nearest_marker_within(start_dir, boundary, &["build.zig", "build.zig.zon"])
                .unwrap_or(fallback)
        }
        LspServerKind::Terraform => {
            find_nearest_marker_within(start_dir, boundary, &["main.tf", "versions.tf"])
                .unwrap_or(fallback)
        }
        LspServerKind::GraphQl => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                ".graphqlrc",
                ".graphqlrc.json",
                ".graphqlrc.yml",
                "graphql.config.ts",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::Protobuf => {
            find_nearest_marker_within(start_dir, boundary, &["buf.yaml", "protols.toml"])
                .unwrap_or(fallback)
        }
        LspServerKind::Bash
        | LspServerKind::Yaml
        | LspServerKind::Dockerfile
        | LspServerKind::Custom => fallback,
    }
}

// ---------------------------------------------------------------------------
// Rust Cargo Gutter Runnable Target Extractor
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingTestAttr {
    None,
    SyncTest,
    AsyncTest,
}

fn strip_comments_preserving_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut block_depth: usize = 0;
    let mut in_string = false;
    let mut raw_string_hashes: Option<usize> = None;

    while i < bytes.len() {
        let ch = bytes[i];

        if ch == b'\n' {
            lines.push(std::mem::take(&mut current));
            if raw_string_hashes.is_none() {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == b'\r' {
            i += 1;
            continue;
        }

        if block_depth > 0 {
            if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if ch == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        if let Some(hashes) = raw_string_hashes {
            if ch == b'"' {
                let mut matched = 0_usize;
                while matched < hashes && bytes.get(i + 1 + matched) == Some(&b'#') {
                    matched += 1;
                }
                if matched == hashes {
                    current.push('"');
                    for _ in 0..hashes {
                        current.push('#');
                    }
                    raw_string_hashes = None;
                    i += 1 + hashes;
                    continue;
                }
            }
            if let Some(c) = text.get(i..).and_then(|s| s.chars().next()) {
                current.push(c);
                i += c.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }

        if in_string {
            if ch == b'\\' && i + 1 < bytes.len() {
                current.push('\\');
                if let Some(c) = text.get(i + 1..).and_then(|s| s.chars().next()) {
                    current.push(c);
                    i += 1 + c.len_utf8();
                } else {
                    i += 2;
                }
                continue;
            }
            if ch == b'"' {
                current.push('"');
                in_string = false;
                i += 1;
                continue;
            }
            if let Some(c) = text.get(i..).and_then(|s| s.chars().next()) {
                current.push(c);
                i += c.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }

        // Rust raw string literal: r"..." / r#"..."# / br#"..."#
        let raw_start = if ch == b'r' {
            Some(i + 1)
        } else if ch == b'b' && bytes.get(i + 1) == Some(&b'r') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_start {
            let prev_is_ident = i > 0
                && text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if !prev_is_ident {
                let mut hashes = 0_usize;
                while bytes.get(j) == Some(&b'#') {
                    hashes += 1;
                    j += 1;
                }
                if bytes.get(j) == Some(&b'"') {
                    current.push_str(&text[i..=j]);
                    raw_string_hashes = Some(hashes);
                    i = j + 1;
                    continue;
                }
            }
        }

        // Rust char literal: `'a'`, `'"'`, `'\''`
        if ch == b'\''
            && let Some(rest) = text.get(i + 1..)
        {
            if let Some(after_esc) = rest.strip_prefix('\\')
                && let Some(escaped_ch) = after_esc.chars().next()
                && after_esc[escaped_ch.len_utf8()..].starts_with('\'')
            {
                let total = 1 + 1 + escaped_ch.len_utf8() + 1;
                current.push_str(&text[i..i + total]);
                i += total;
                continue;
            }
            if let Some(ch_lit) = rest.chars().next()
                && ch_lit != '\''
                && ch_lit != '\n'
                && rest[ch_lit.len_utf8()..].starts_with('\'')
            {
                let total = 1 + ch_lit.len_utf8() + 1;
                current.push_str(&text[i..i + total]);
                i += total;
                continue;
            }
        }

        if ch == b'"' {
            in_string = true;
            current.push('"');
            i += 1;
            continue;
        }

        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            // Skip to end of line.
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }

        // Preserve UTF-8 multi-byte characters accurately.
        if let Some(rest) = text.get(i..)
            && let Some(c) = rest.chars().next()
        {
            current.push(c);
            i += c.len_utf8();
        } else {
            i += 1;
        }
    }

    lines.push(current);
    lines
}

fn classify_test_attribute(trimmed: &str) -> PendingTestAttr {
    if !trimmed.starts_with("#[") {
        return PendingTestAttr::None;
    }
    let normalized: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();

    if normalized.starts_with("#[tokio::test")
        || normalized.starts_with("#[async_std::test")
        || normalized.starts_with("#[actix_rt::test")
    {
        return PendingTestAttr::AsyncTest;
    }

    if normalized == "#[test]"
        || normalized.starts_with("#[test]")
        || normalized.starts_with("#[core::prelude::v1::test]")
        || normalized.starts_with("#[std::prelude::v1::test]")
    {
        return PendingTestAttr::SyncTest;
    }

    PendingTestAttr::None
}

fn extract_fn_name(trimmed: &str) -> Option<String> {
    // Strip optional visibility (`pub`, `pub(crate)`, etc.) and modifiers (`async`, `unsafe`, `const`).
    let mut rest = trimmed;
    loop {
        rest = rest.trim_start();
        if let Some(after_pub) = rest.strip_prefix("pub") {
            let next = after_pub.as_bytes().first().copied();
            if next == Some(b'(') {
                if let Some(close_idx) = after_pub.find(')') {
                    rest = &after_pub[close_idx + 1..];
                    continue;
                }
            } else if next.is_some_and(|b| b.is_ascii_whitespace()) {
                rest = after_pub;
                continue;
            }
        }
        if let Some(after) = strip_keyword(rest, "async") {
            rest = after;
            continue;
        }
        if let Some(after) = strip_keyword(rest, "unsafe") {
            rest = after;
            continue;
        }
        if let Some(after) = strip_keyword(rest, "const") {
            rest = after;
            continue;
        }
        break;
    }

    let after_fn = strip_keyword(rest, "fn")?.trim_start();
    let ident: String = after_fn
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if ident.is_empty() {
        return None;
    }
    let after_ident = after_fn[ident.len()..].trim_start();
    if after_ident.starts_with('(') || after_ident.starts_with('<') {
        Some(ident)
    } else {
        None
    }
}

fn strip_keyword<'a>(input: &'a str, kw: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(kw)?;
    if rest.chars().next().is_some_and(char::is_whitespace) {
        Some(rest)
    } else {
        None
    }
}

/// Extracts runnable Rust Cargo gutter targets (`fn main()`, `#[test]`, `#[tokio::test]`)
/// with exact 1-based line numbers and ready-to-run `cargo run` / `cargo test <fn_name>` commands.
pub fn extract_rust_runnable_targets(text: &str) -> Vec<RustRunnableTarget> {
    let cleaned_lines = strip_comments_preserving_lines(text);
    let mut targets = Vec::new();
    let mut pending_attr = PendingTestAttr::None;

    for (idx, line) in cleaned_lines.iter().enumerate() {
        let line_number = idx + 1;
        let trimmed = line.trim();

        if trimmed.is_empty() {
            continue;
        }

        if trimmed.starts_with("#[") {
            let classified = classify_test_attribute(trimmed);
            if classified != PendingTestAttr::None {
                pending_attr = classified;
            }
            // Handle single-line attribute + fn declaration: `#[test] fn foo() {}`
            if let Some(close_bracket) = trimmed.rfind(']') {
                let trailing = trimmed[close_bracket + 1..].trim();
                if let Some(fn_name) = extract_fn_name(trailing) {
                    push_target(&mut targets, &mut pending_attr, fn_name, line_number);
                }
            }
            continue;
        }

        if let Some(fn_name) = extract_fn_name(trimmed) {
            push_target(&mut targets, &mut pending_attr, fn_name, line_number);
        } else {
            // Any non-attribute, non-fn statement cancels a stale pending test attribute.
            pending_attr = PendingTestAttr::None;
        }
    }

    targets
}

fn push_target(
    targets: &mut Vec<RustRunnableTarget>,
    pending_attr: &mut PendingTestAttr,
    fn_name: String,
    line: usize,
) {
    let attr = std::mem::replace(pending_attr, PendingTestAttr::None);
    match attr {
        PendingTestAttr::SyncTest => {
            let command = format!("cargo test {fn_name}");
            targets.push(RustRunnableTarget {
                kind: RustRunnableKind::Test,
                args: vec!["test".to_owned(), fn_name.clone()],
                name: fn_name,
                line,
                command,
            });
        }
        PendingTestAttr::AsyncTest => {
            let command = format!("cargo test {fn_name}");
            targets.push(RustRunnableTarget {
                kind: RustRunnableKind::AsyncTest,
                args: vec!["test".to_owned(), fn_name.clone()],
                name: fn_name,
                line,
                command,
            });
        }
        PendingTestAttr::None => {
            if fn_name == "main" {
                targets.push(RustRunnableTarget {
                    kind: RustRunnableKind::Main,
                    name: fn_name,
                    line,
                    command: "cargo run".to_owned(),
                    args: vec!["run".to_owned()],
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[cfg(unix)]
    fn create_fake_executable(dir: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;

        std::fs::create_dir_all(dir).expect("create bin dir");
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").expect("write executable");
        let mut perms = std::fs::metadata(&path).expect("meta").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[cfg(windows)]
    fn create_fake_executable(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).expect("create bin dir");
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, "@echo off\r\n").expect("write executable");
        path
    }

    #[test]
    fn extracts_main_sync_test_and_tokio_test_targets_with_exact_lines() {
        let src = r#"// fn main() {} -> commented out
fn helper() {}

pub fn main() {
    println!("hello");
}

#[cfg(test)]
mod tests {
    /*
    #[test]
    fn ignored_in_block_comment() {}
    */

    #[test]
    fn parses_valid_json() {
        assert_eq!(1 + 1, 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn streams_diagnostics_over_stdio() {
        assert!(true);
    }

    #[test] fn inline_smoke_test() {}
}
"#;

        let targets = extract_rust_runnable_targets(src);
        assert_eq!(targets.len(), 4);

        assert_eq!(targets[0].kind, RustRunnableKind::Main);
        assert_eq!(targets[0].name, "main");
        assert_eq!(targets[0].line, 4);
        assert_eq!(targets[0].command, "cargo run");
        assert_eq!(targets[0].args, vec!["run"]);

        assert_eq!(targets[1].kind, RustRunnableKind::Test);
        assert_eq!(targets[1].name, "parses_valid_json");
        assert_eq!(targets[1].line, 16);
        assert_eq!(targets[1].command, "cargo test parses_valid_json");
        assert_eq!(targets[1].args, vec!["test", "parses_valid_json"]);

        assert_eq!(targets[2].kind, RustRunnableKind::AsyncTest);
        assert_eq!(targets[2].name, "streams_diagnostics_over_stdio");
        assert_eq!(targets[2].line, 22);
        assert_eq!(
            targets[2].command,
            "cargo test streams_diagnostics_over_stdio"
        );

        assert_eq!(targets[3].kind, RustRunnableKind::Test);
        assert_eq!(targets[3].name, "inline_smoke_test");
        assert_eq!(targets[3].line, 26);
        assert_eq!(targets[3].command, "cargo test inline_smoke_test");
    }

    #[test]
    fn detects_local_node_modules_and_global_rust_analyzer() {
        let tmp = TempDir::new().expect("tempdir");
        let workspace = tmp.path().join("project");
        let node_bin = workspace.join("node_modules").join(".bin");
        let global_bin = tmp.path().join("global-bin");
        let cargo_home = tmp.path().join("cargo-home");

        let vtsls_local = create_fake_executable(&node_bin, "vtsls");
        let ng_local = create_fake_executable(&node_bin, "ngserver");
        let vue_global = create_fake_executable(&global_bin, "vue-language-server");
        let _ts_global = create_fake_executable(&global_bin, "typescript-language-server");
        let ra_rustup = create_fake_executable(&cargo_home.join("bin"), "rust-analyzer");

        let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");
        let servers = detect_language_servers_with_env(
            &workspace,
            Some(path_env.as_os_str()),
            Some(&cargo_home),
        );

        assert_eq!(servers.len(), 4);

        let ts = servers
            .iter()
            .find(|s| s.kind == LspServerKind::TypeScript)
            .expect("ts server");
        assert_eq!(ts.command, vtsls_local);
        assert_eq!(ts.source, ServerDiscoverySource::WorkspaceNodeModules);
        assert_eq!(ts.args, vec!["--stdio"]);

        let ng = servers
            .iter()
            .find(|s| s.kind == LspServerKind::Angular)
            .expect("angular server");
        assert_eq!(ng.command, ng_local);
        assert_eq!(ng.source, ServerDiscoverySource::WorkspaceNodeModules);

        let vue = servers
            .iter()
            .find(|s| s.kind == LspServerKind::Vue)
            .expect("vue server");
        assert_eq!(vue.command, vue_global);
        assert_eq!(vue.source, ServerDiscoverySource::SystemPath);

        let ra = servers
            .iter()
            .find(|s| s.kind == LspServerKind::RustAnalyzer)
            .expect("rust-analyzer");
        assert_eq!(ra.command, ra_rustup);
        assert_eq!(ra.source, ServerDiscoverySource::Rustup);
    }

    #[test]
    fn locates_cargo_workspace_root_over_member_crate() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/a\"]\n",
        )
        .expect("write root manifest");
        let member_src = root.join("crates").join("a").join("src");
        std::fs::create_dir_all(&member_src).expect("create member src");
        std::fs::write(
            root.join("crates").join("a").join("Cargo.toml"),
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
        )
        .expect("write member manifest");
        let file = member_src.join("lib.rs");
        std::fs::write(&file, "pub fn answer() -> u32 { 42 }\n").expect("write lib.rs");

        let found = detect_cargo_workspace_root(&file).expect("workspace root");
        assert_eq!(found, root);
    }

    #[test]
    fn skips_workspace_node_modules_binaries_when_untrusted() {
        let tmp = TempDir::new().expect("tempdir");
        let workspace = tmp.path().join("untrusted-repo");
        let node_bin = workspace.join("node_modules").join(".bin");
        let global_bin = tmp.path().join("global-bin");

        let _evil_vtsls = create_fake_executable(&node_bin, "vtsls");
        let safe_global_ts = create_fake_executable(&global_bin, "typescript-language-server");

        let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");
        let restricted = detect_language_servers_with_env_and_trust(
            &workspace,
            Some(path_env.as_os_str()),
            None,
            false,
        );
        assert!(
            restricted
                .iter()
                .all(|s| s.source != ServerDiscoverySource::WorkspaceNodeModules)
        );
        let ts = restricted
            .iter()
            .find(|s| s.kind == LspServerKind::TypeScript)
            .expect("global fallback");
        assert_eq!(ts.command, safe_global_ts);
        assert_eq!(ts.source, ServerDiscoverySource::SystemPath);
    }

    #[test]
    fn strip_comments_handles_utf8_raw_strings_and_quote_char_literals() {
        let src = r##"fn helper() {
    let euro = "€ // not a comment";
    let quote_char = '"';
    let raw = r#"// also not a comment " still raw"#;
}
#[test]
fn real_test_after_raw_string() {}"##;
        let targets = extract_rust_runnable_targets(src);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "real_test_after_raw_string");
        assert_eq!(targets[0].line, 7);

        let cleaned = strip_comments_preserving_lines(src);
        assert!(cleaned[1].contains("€"));
    }

    #[test]
    fn detects_web_and_sql_servers_with_workspace_trust_gate() {
        let tmp = TempDir::new().expect("tempdir");
        let workspace = tmp.path().join("full-stack");
        let local_bin = workspace.join("node_modules").join(".bin");
        let global_bin = tmp.path().join("global-bin");

        let _local_html = create_fake_executable(&local_bin, "vscode-html-language-server");
        let global_sql = create_fake_executable(&global_bin, "sqls");
        let global_css = create_fake_executable(&global_bin, "vscode-css-language-server");
        let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");

        let untrusted = detect_language_servers_with_env_and_trust(
            &workspace,
            Some(path_env.as_os_str()),
            None,
            false,
        );
        assert!(untrusted.iter().all(|s| s.kind != LspServerKind::Html));
        assert!(
            untrusted
                .iter()
                .any(|s| s.kind == LspServerKind::Sql && s.command == global_sql)
        );
        assert!(
            untrusted
                .iter()
                .any(|s| s.kind == LspServerKind::Css && s.command == global_css)
        );

        let trusted = detect_language_servers_with_env_and_trust(
            &workspace,
            Some(path_env.as_os_str()),
            None,
            true,
        );
        assert!(trusted.iter().any(|s| s.kind == LspServerKind::Html));
        assert!(trusted.iter().any(|s| s.kind == LspServerKind::Sql));
    }

    #[test]
    fn detects_python_and_ruff_servers_with_priority_and_trust_gate() {
        let tmp = TempDir::new().expect("tempdir");
        let workspace = tmp.path().join("py-project");
        let venv_bin = crate::python_env::venv_bin_dir(&workspace.join(".venv"));
        let global_bin = tmp.path().join("global-bin");

        let local_based = create_fake_executable(&venv_bin, "basedpyright-langserver");
        let global_pyright = create_fake_executable(&global_bin, "pyright-langserver");
        let global_ruff = create_fake_executable(&global_bin, "ruff");
        let path_env = std::env::join_paths([global_bin.as_path()]).expect("join paths");

        // Untrusted workspace MUST skip `.venv/bin/basedpyright-langserver` and use global `pyright-langserver`
        let untrusted = detect_language_servers_with_env_and_trust(
            &workspace,
            Some(path_env.as_os_str()),
            None,
            false,
        );
        let untrusted_py = untrusted
            .iter()
            .find(|s| s.kind == LspServerKind::Python)
            .expect("global pyright");
        assert_eq!(untrusted_py.command, global_pyright);
        assert_eq!(untrusted_py.source, ServerDiscoverySource::SystemPath);
        assert!(untrusted.iter().any(|s| s.kind == LspServerKind::PythonRuff
            && s.command == global_ruff
            && s.args == vec!["server"]));

        // Trusted workspace prefers `.venv/bin/basedpyright-langserver`
        let trusted = detect_language_servers_with_env_and_trust(
            &workspace,
            Some(path_env.as_os_str()),
            None,
            true,
        );
        let trusted_py = trusted
            .iter()
            .find(|s| s.kind == LspServerKind::Python)
            .expect("local basedpyright");
        assert_eq!(trusted_py.command, local_based);
        assert_eq!(trusted_py.source, ServerDiscoverySource::WorkspaceVenv);
        assert_eq!(trusted_py.args, vec!["--stdio"]);
        assert!(
            LspServerKind::Python
                .install_hint()
                .contains("basedpyright")
        );
        assert!(LspServerKind::PythonRuff.install_hint().contains("ruff"));
    }

    #[test]
    fn recognizes_extensionless_filenames_for_dockerfile_and_ruby() {
        assert_eq!(
            server_kinds_for_path(Path::new("/repo/Dockerfile")).map(|p| p.primary),
            Some(LspServerKind::Dockerfile)
        );
        assert_eq!(
            server_kinds_for_path(Path::new("/repo/Dockerfile.prod")).map(|p| p.primary),
            Some(LspServerKind::Dockerfile)
        );
        assert_eq!(
            server_kinds_for_path(Path::new("/repo/Containerfile")).map(|p| p.primary),
            Some(LspServerKind::Dockerfile)
        );
        assert_eq!(
            server_kinds_for_path(Path::new("/repo/Gemfile")).map(|p| p.primary),
            Some(LspServerKind::Ruby)
        );
        assert_eq!(
            server_kinds_for_path(Path::new("/repo/Rakefile")).map(|p| p.primary),
            Some(LspServerKind::Ruby)
        );
    }

    #[test]
    fn builds_isolated_env_for_gem_and_python_ide_managed_servers() {
        let dir = Path::new("/ide-cfg/lsp-servers/ruby-lsp/0.23.16");
        let gem_env = build_ide_managed_server_env(crate::registry::LspInstallStrategy::Gem, dir);
        let expected_gem = dir.join("gem").to_string_lossy().into_owned();
        assert_eq!(gem_env.get("GEM_HOME"), Some(&expected_gem));
        assert!(
            gem_env
                .get("GEM_PATH")
                .is_some_and(|p| p.starts_with(&expected_gem)),
            "GEM_PATH must include isolated gem dir: {gem_env:?}"
        );

        let py_dir = Path::new("/ide-cfg/lsp-servers/basedpyright/1.28.2");
        let py_env = build_ide_managed_server_env(crate::registry::LspInstallStrategy::Uv, py_dir);
        assert_eq!(
            py_env.get("VIRTUAL_ENV"),
            Some(&py_dir.join("venv").to_string_lossy().into_owned())
        );

        let go_opts = registry_init_options_for_kind(LspServerKind::Go)
            .expect("gopls should have registry initializationOptions");
        assert_eq!(go_opts.get("staticcheck"), Some(&Value::Bool(true)));
        assert_eq!(go_opts.get("usePlaceholders"), Some(&Value::Bool(true)));
    }
}
