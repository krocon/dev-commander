//! Cross-platform language server auto-detection and Rust Cargo gutter target extraction.

use crate::protocol::LspServerKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

mod detect;
mod path_env;
mod routing;
mod rust_runnables;
#[cfg(test)]
mod tests;

pub(crate) use detect::detect_server_for_kind_with_dir;
#[cfg(test)]
pub(crate) use detect::detect_with_env_filtered;
pub use detect::{
    detect_cargo_workspace_root, detect_language_servers, detect_language_servers_for_trust,
    detect_language_servers_for_trust_with_dir, detect_language_servers_with_env,
    detect_language_servers_with_env_and_trust,
};
#[cfg(test)]
pub(crate) use path_env::augmented_path_dirs_with_system;
pub use path_env::{augmented_path_dirs, augmented_path_env, build_child_path_env};
pub(crate) use path_env::{env_has_path_key, join_child_path_dirs, resolve_executable_in_dirs};
pub use routing::{
    DocumentServerPlan, detect_project_root_for_custom_markers, detect_project_root_for_file,
    server_kinds_for_language_id, server_kinds_for_path,
};
pub use rust_runnables::extract_rust_runnable_targets;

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

fn detected_from_candidate(
    candidate: &ServerCandidate,
    command: PathBuf,
    source: ServerDiscoverySource,
) -> DetectedServer {
    DetectedServer {
        kind: candidate.kind,
        server_id: None,
        name: candidate.display_name.to_owned(),
        command,
        args: candidate.args.iter().map(|s| (*s).to_owned()).collect(),
        source,
        initialization_options: registry_init_options_for_kind(candidate.kind),
        env: BTreeMap::new(),
    }
}

fn detected_from_registry_entry(
    entry: &crate::registry::LspRegistryEntry,
    command: PathBuf,
    source: ServerDiscoverySource,
) -> DetectedServer {
    DetectedServer {
        kind: entry.server_kind,
        server_id: Some(entry.id.clone()),
        name: entry.display_name.clone(),
        command,
        args: entry.args.clone(),
        source,
        initialization_options: non_empty_init_options(&entry.initialization_options),
        env: BTreeMap::new(),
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

const fn npm_cand(
    kind: LspServerKind,
    binary: &'static str,
    display_name: &'static str,
) -> ServerCandidate {
    ServerCandidate {
        kind,
        binary,
        display_name,
        args: &["--stdio"],
        check_node_modules: true,
        check_venv: false,
    }
}

const fn cand(
    kind: LspServerKind,
    binary: &'static str,
    display_name: &'static str,
    args: &'static [&'static str],
    check_node_modules: bool,
    check_venv: bool,
) -> ServerCandidate {
    ServerCandidate {
        kind,
        binary,
        display_name,
        args,
        check_node_modules,
        check_venv,
    }
}

const SERVER_CANDIDATES: &[ServerCandidate] = {
    use LspServerKind as K;
    &[
        npm_cand(K::TypeScript, "vtsls", "vtsls (TypeScript / JS)"),
        npm_cand(
            K::TypeScript,
            "typescript-language-server",
            "typescript-language-server",
        ),
        npm_cand(
            K::Eslint,
            "vscode-eslint-language-server",
            "ESLint Language Server",
        ),
        npm_cand(K::Angular, "ngserver", "Angular Language Server"),
        npm_cand(K::Vue, "vue-language-server", "Vue Language Server (Volar)"),
        cand(
            K::RustAnalyzer,
            "rust-analyzer",
            "rust-analyzer",
            &[],
            false,
            false,
        ),
        cand(
            K::Java,
            "jdtls",
            "Eclipse JDT Language Server (jdtls)",
            &[],
            false,
            false,
        ),
        npm_cand(
            K::Html,
            "vscode-html-language-server",
            "HTML Language Server",
        ),
        npm_cand(K::Css, "vscode-css-language-server", "CSS Language Server"),
        npm_cand(
            K::Json,
            "vscode-json-language-server",
            "JSON Language Server",
        ),
        npm_cand(
            K::Tailwind,
            "tailwindcss-language-server",
            "Tailwind CSS Language Server",
        ),
        npm_cand(K::Svelte, "svelteserver", "Svelte Language Server"),
        npm_cand(
            K::Svelte,
            "svelte-language-server",
            "Svelte Language Server",
        ),
        cand(
            K::Sql,
            "sqls",
            "sqls (SQL Language Server)",
            &[],
            false,
            false,
        ),
        cand(
            K::Sql,
            "sql-language-server",
            "sql-language-server",
            &["up", "--method", "stdio"],
            true,
            false,
        ),
        cand(
            K::Sql,
            "postgres-language-server",
            "postgres-language-server",
            &["lsp-proxy"],
            true,
            false,
        ),
        cand(
            K::Python,
            "basedpyright-langserver",
            "basedpyright (Python)",
            &["--stdio"],
            true,
            true,
        ),
        cand(
            K::Python,
            "pyright-langserver",
            "pyright (Python)",
            &["--stdio"],
            true,
            true,
        ),
        cand(K::Python, "pylsp", "pylsp (Python)", &[], false, true),
        cand(
            K::PythonRuff,
            "ruff",
            "Ruff (Python Linter)",
            &["server"],
            false,
            true,
        ),
    ]
};

#[cfg(unix)]
pub(crate) fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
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
pub(crate) fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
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
pub(crate) fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    let candidate = dir.join(binary);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn find_in_path_env(path_env: &OsStr, binary: &str) -> Option<PathBuf> {
    std::env::split_paths(path_env).find_map(|dir| resolve_executable_in_dir(&dir, binary))
}

/// Locates an executable binary in the current process `PATH` or standard user/system
/// toolchain directories (so Finder/GUI-launched desktop apps still discover `npm`, `node`,
/// `go`, `cargo`, `uv`, `python3`, etc.).
pub fn find_executable_in_path(binary: &str) -> Option<PathBuf> {
    let path_env = augmented_path_env();
    find_in_path_env(&path_env, binary)
}

pub(crate) fn user_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(any(unix, windows)))]
    let home: Option<std::ffi::OsString> = None;

    home.map(PathBuf::from)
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
    user_home_dir().map(|h| h.join("go").join("bin"))
}

fn default_cargo_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CARGO_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    user_home_dir().map(|h| h.join(".cargo"))
}
