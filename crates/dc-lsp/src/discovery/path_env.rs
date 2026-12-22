//! Cross-platform `PATH` augmentation for GUI-launched desktop processes.
//!
//! On macOS (Finder / Dock / Spotlight `.app` launches) and Linux desktop launchers,
//! the inherited `PATH` is often minimal (e.g. `/usr/bin:/bin:/usr/sbin:/sbin`) and omits
//! Homebrew, official Node.js/Python/Go installers, and version managers (`nvm`, `fnm`,
//! `volta`, `mise`, `asdf`, `cargo`, `uv`, etc.).
//!
//! This module computes an augmented search `PATH` without mutating global process state
//! (zero `unsafe`) so tool lookup and `#!/usr/bin/env <runtime>` shebangs succeed reliably.

use super::{resolve_executable_in_dir, user_home_dir};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// Returns the current process `PATH` augmented with existing standard user and system
/// toolchain directories (preserving existing `PATH` precedence).
#[must_use]
pub fn augmented_path_env() -> OsString {
    let base = std::env::var_os("PATH");
    let home = user_home_dir();
    let dirs = augmented_path_dirs(base.as_deref(), home.as_deref());
    join_path_dirs(&dirs)
}

/// Builds a child-process `PATH` value that ensures `extra_prepend` (for example the parent
/// directory of a resolved tool such as `/usr/local/bin/npm` so `#!/usr/bin/env node` finds
/// the sibling `node` runtime) and standard toolchain directories are searchable.
#[must_use]
pub fn build_child_path_env(
    base_path: Option<&OsStr>,
    extra_prepend: Option<&Path>,
    home: Option<&Path>,
) -> OsString {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(prepend) = extra_prepend {
        push_unique_dir(&mut dirs, &mut seen, prepend.to_path_buf());
    }
    for dir in augmented_path_dirs(base_path, home) {
        push_unique_dir(&mut dirs, &mut seen, dir);
    }

    join_path_dirs(&dirs)
}

/// Builds a child-process `PATH` from an explicit list of directories (used by tests and
/// custom search roots) with an optional prepended directory.
#[must_use]
pub(crate) fn join_child_path_dirs(
    extra_prepend: Option<&Path>,
    search_dirs: &[PathBuf],
) -> OsString {
    let mut dirs = Vec::with_capacity(search_dirs.len() + 1);
    let mut seen = HashSet::new();

    if let Some(prepend) = extra_prepend {
        push_unique_dir(&mut dirs, &mut seen, prepend.to_path_buf());
    }
    for dir in search_dirs {
        push_unique_dir(&mut dirs, &mut seen, dir.clone());
    }

    join_path_dirs(&dirs)
}

/// Computes deduplicated `PATH` directories starting from `base_path` and appending
/// existing standard toolchain directories under `home` and OS package-manager prefixes.
#[must_use]
pub fn augmented_path_dirs(base_path: Option<&OsStr>, home: Option<&Path>) -> Vec<PathBuf> {
    augmented_path_dirs_with_system(base_path, home, default_system_toolchain_dirs())
}

/// Deterministic variant of [`augmented_path_dirs`] accepting explicit system directories
/// so unit tests stay isolated from host machine installations.
#[must_use]
pub(crate) fn augmented_path_dirs_with_system(
    base_path: Option<&OsStr>,
    home: Option<&Path>,
    system_dirs: Vec<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(raw_path) = base_path {
        for dir in std::env::split_paths(raw_path) {
            if !dir.as_os_str().is_empty() {
                push_unique_dir(&mut dirs, &mut seen, dir);
            }
        }
    }

    let mut fallbacks = Vec::new();
    append_user_toolchain_dirs(&mut fallbacks, home);
    fallbacks.extend(system_dirs);

    for dir in fallbacks {
        if dir.is_dir() {
            push_unique_dir(&mut dirs, &mut seen, dir);
        }
    }

    dirs
}

/// Resolves an executable across an ordered slice of directories.
#[must_use]
pub(crate) fn resolve_executable_in_dirs(dirs: &[PathBuf], binary: &str) -> Option<PathBuf> {
    let trimmed = binary.trim();
    if trimmed.is_empty() {
        return None;
    }
    dirs.iter()
        .find_map(|dir| resolve_executable_in_dir(dir, trimmed))
}

/// Returns `true` if `env` already specifies a `PATH` override (case-insensitive on Windows).
#[must_use]
pub(crate) fn env_has_path_key(env: &std::collections::BTreeMap<String, String>) -> bool {
    #[cfg(windows)]
    {
        env.keys().any(|k| k.eq_ignore_ascii_case("PATH"))
    }
    #[cfg(not(windows))]
    {
        env.contains_key("PATH")
    }
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, seen: &mut HashSet<String>, dir: PathBuf) {
    if dir.as_os_str().is_empty() {
        return;
    }
    let key = normalize_dir_key(&dir);
    if seen.insert(key) {
        dirs.push(dir);
    }
}

fn normalize_dir_key(dir: &Path) -> String {
    #[cfg(windows)]
    {
        dir.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        let raw = dir.to_string_lossy();
        if raw == "/" {
            "/".to_owned()
        } else {
            raw.trim_end_matches('/').to_owned()
        }
    }
}

fn join_path_dirs(dirs: &[PathBuf]) -> OsString {
    std::env::join_paths(dirs.iter().map(PathBuf::as_path)).unwrap_or_else(|_| {
        #[cfg(windows)]
        let sep = ";";
        #[cfg(not(windows))]
        let sep = ":";
        let joined = dirs
            .iter()
            .map(|d| d.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(sep);
        OsString::from(joined)
    })
}

#[cfg(unix)]
fn default_system_toolchain_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/opt/homebrew/sbin"),
            PathBuf::from("/opt/homebrew/opt/ruby/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/local/sbin"),
            PathBuf::from("/usr/local/opt/ruby/bin"),
            PathBuf::from("/usr/local/go/bin"),
            PathBuf::from("/usr/local/share/dotnet"),
            PathBuf::from("/opt/local/bin"),
            PathBuf::from("/nix/var/nix/profiles/default/bin"),
            PathBuf::from("/run/current-system/sw/bin"),
        ]
    }
    #[cfg(not(target_os = "macos"))]
    {
        vec![
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/local/sbin"),
            PathBuf::from("/usr/local/go/bin"),
            PathBuf::from("/usr/local/share/dotnet"),
            PathBuf::from("/home/linuxbrew/.linuxbrew/bin"),
            PathBuf::from("/nix/var/nix/profiles/default/bin"),
            PathBuf::from("/run/current-system/sw/bin"),
        ]
    }
}

#[cfg(windows)]
fn default_system_toolchain_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        dirs.push(pf.join("nodejs"));
        dirs.push(pf.join("Go").join("bin"));
        dirs.push(pf.join("dotnet"));
    }
    if let Some(nvm_sym) = std::env::var_os("NVM_SYMLINK").map(PathBuf::from) {
        dirs.push(nvm_sym);
    }
    dirs
}

#[cfg(not(any(unix, windows)))]
fn default_system_toolchain_dirs() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(unix)]
fn append_user_toolchain_dirs(out: &mut Vec<PathBuf>, home: Option<&Path>) {
    if let Some(cargo_home) = non_empty_env_path("CARGO_HOME") {
        out.push(cargo_home.join("bin"));
    }
    if let Some(gobin) = non_empty_env_path("GOBIN") {
        out.push(gobin);
    }
    if let Some(gopath) = non_empty_env_path("GOPATH") {
        out.push(gopath.join("bin"));
    }

    let Some(home) = home else {
        return;
    };

    // Node version managers (explicit env vars and standard home locations).
    let mut nvm_roots = Vec::new();
    if let Some(nvm_dir) = non_empty_env_path("NVM_DIR") {
        nvm_roots.push(nvm_dir);
    }
    nvm_roots.push(home.join(".nvm"));
    for nvm_root in nvm_roots {
        append_nvm_node_bins(out, &nvm_root);
    }

    let mut fnm_roots = Vec::new();
    if let Some(fnm_dir) = non_empty_env_path("FNM_DIR") {
        fnm_roots.push(fnm_dir);
    }
    #[cfg(target_os = "macos")]
    fnm_roots.push(home.join("Library").join("Application Support").join("fnm"));
    #[cfg(not(target_os = "macos"))]
    fnm_roots.push(home.join(".local").join("share").join("fnm"));
    fnm_roots.push(home.join(".fnm"));
    for fnm_root in fnm_roots {
        append_fnm_node_bins(out, &fnm_root);
    }

    out.push(home.join(".volta").join("bin"));
    out.push(home.join(".nodenv").join("shims"));
    out.push(home.join(".local").join("share").join("mise").join("shims"));
    out.push(home.join(".asdf").join("shims"));
    out.push(home.join(".bun").join("bin"));
    out.push(home.join(".npm-global").join("bin"));

    #[cfg(target_os = "macos")]
    out.push(home.join("Library").join("pnpm"));
    #[cfg(not(target_os = "macos"))]
    out.push(home.join(".local").join("share").join("pnpm"));

    out.push(home.join(".cargo").join("bin"));
    out.push(home.join("go").join("bin"));
    out.push(home.join(".local").join("bin"));
    out.push(home.join(".pyenv").join("shims"));
    out.push(home.join(".rbenv").join("shims"));
    out.push(home.join(".dotnet").join("tools"));
    out.push(home.join(".nix-profile").join("bin"));
}

#[cfg(windows)]
fn append_user_toolchain_dirs(out: &mut Vec<PathBuf>, home: Option<&Path>) {
    if let Some(appdata) = non_empty_env_path("APPDATA") {
        out.push(appdata.join("npm"));
        out.push(appdata.join("fnm").join("aliases").join("default"));
    }
    if let Some(local_appdata) = non_empty_env_path("LOCALAPPDATA") {
        out.push(local_appdata.join("Volta").join("bin"));
        out.push(local_appdata.join("pnpm"));
    }
    if let Some(cargo_home) = non_empty_env_path("CARGO_HOME") {
        out.push(cargo_home.join("bin"));
    }
    if let Some(gobin) = non_empty_env_path("GOBIN") {
        out.push(gobin);
    }
    if let Some(gopath) = non_empty_env_path("GOPATH") {
        out.push(gopath.join("bin"));
    }
    if let Some(home) = home {
        out.push(home.join(".volta").join("bin"));
        out.push(home.join(".cargo").join("bin"));
        out.push(home.join("go").join("bin"));
        out.push(home.join(".local").join("bin"));
        out.push(home.join(".dotnet").join("tools"));
    }
}

#[cfg(not(any(unix, windows)))]
fn append_user_toolchain_dirs(_out: &mut Vec<PathBuf>, _home: Option<&Path>) {}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(unix)]
fn append_nvm_node_bins(out: &mut Vec<PathBuf>, nvm_dir: &Path) {
    let versions_root = nvm_dir.join("versions").join("node");
    if !versions_root.is_dir() {
        return;
    }

    let mut installed: Vec<(SemverKey, String, PathBuf)> = Vec::new();
    let Ok(entries) = std::fs::read_dir(&versions_root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let bin = entry.path().join("bin");
        if bin.is_dir() {
            installed.push((parse_semver_key(&name), name, bin));
        }
    }
    if installed.is_empty() {
        return;
    }
    // Highest semantic version first.
    installed.sort_by_key(|a| std::cmp::Reverse(a.0));

    // Prefer `~/.nvm/alias/default` when it resolves to an installed version prefix.
    if let Some(default_spec) = resolve_nvm_default_alias(nvm_dir) {
        let normalized_spec = default_spec.trim_start_matches('v');
        if let Some((_, _, bin)) = installed.iter().find(|(_, name, _)| {
            let trimmed = name.trim_start_matches('v');
            trimmed == normalized_spec || trimmed.starts_with(&format!("{normalized_spec}."))
        }) {
            out.push(bin.clone());
        }
    }

    for (_, _, bin) in installed {
        out.push(bin);
    }
}

#[cfg(unix)]
fn resolve_nvm_default_alias(nvm_dir: &Path) -> Option<String> {
    let mut current = std::fs::read_to_string(nvm_dir.join("alias").join("default"))
        .ok()?
        .trim()
        .to_owned();
    for _ in 0..4 {
        if current.is_empty() {
            return None;
        }
        let stripped = current.trim_start_matches('v');
        if stripped.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            return Some(current);
        }
        let alias_path = nvm_dir.join("alias").join(&current);
        if let Ok(next) = std::fs::read_to_string(alias_path) {
            current = next.trim().to_owned();
        } else {
            return None;
        }
    }
    None
}

#[cfg(unix)]
fn append_fnm_node_bins(out: &mut Vec<PathBuf>, fnm_root: &Path) {
    if !fnm_root.is_dir() {
        return;
    }
    out.push(fnm_root.join("aliases").join("default").join("bin"));
    out.push(fnm_root.join("current").join("bin"));

    let versions_root = fnm_root.join("node-versions");
    let Ok(entries) = std::fs::read_dir(&versions_root) else {
        return;
    };
    let mut installed: Vec<(SemverKey, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let bin = entry.path().join("installation").join("bin");
        if bin.is_dir() {
            installed.push((parse_semver_key(&name), bin));
        }
    }
    installed.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, bin) in installed {
        out.push(bin);
    }
}

#[cfg(unix)]
type SemverKey = (u64, u64, u64);

#[cfg(unix)]
fn parse_semver_key(raw: &str) -> SemverKey {
    let trimmed = raw.trim().trim_start_matches('v');
    let mut parts = trimmed.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let patch = parts
        .next()
        .and_then(|s| {
            s.split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse::<u64>().ok())
        })
        .unwrap_or(0);
    (major, minor, patch)
}
