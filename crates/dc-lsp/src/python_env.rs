//! Cross-platform Python interpreter and virtual environment auto-discovery with Workspace Trust.
//!
//! Discovery priority:
//! 1. Explicit configured interpreter path
//! 2. Workspace-local virtual environments (`.venv`, `venv`, `.env`, `env`) - strictly gated by
//!    `workspace_trusted`
//! 3. Project manager environments (Poetry, PDM, uv via `pyproject.toml` / manager env vars)
//! 4. Conda (`CONDA_PREFIX`) and pyenv (`PYENV_ROOT` / `~/.pyenv`)
//! 5. System `PATH` (`python3`, `python`)
//!
//! Security invariant: in untrusted workspaces (`workspace_trusted == false`), this module NEVER
//! executes any workspace-local binary or `.venv` interpreter and never auto-selects a
//! workspace-local interpreter.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Origin category of a discovered Python interpreter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PythonEnvSource {
    ExplicitSetting,
    WorkspaceVenv,
    Poetry,
    Pdm,
    Uv,
    Conda,
    Pyenv,
    SystemPath,
}

/// Metadata describing a discovered Python interpreter or virtual environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonEnvironment {
    pub python_path: String,
    pub env_name: String,
    pub source: PythonEnvSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub is_virtual_env: bool,
    pub workspace_local: bool,
    pub trusted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_packages: Option<String>,
}

/// Aggregated result of Python environment discovery for a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonEnvDiscoveryResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<PythonEnvironment>,
    #[serde(default)]
    pub candidates: Vec<PythonEnvironment>,
    pub workspace_trusted: bool,
    #[serde(default)]
    pub restricted_skipped_local_venvs: Vec<String>,
}

/// Explicit environment snapshot for deterministic, side-effect-free discovery tests.
#[derive(Debug, Clone, Default)]
pub struct PythonDiscoveryEnv {
    pub path_env: Option<OsString>,
    pub virtual_env: Option<PathBuf>,
    pub conda_prefix: Option<PathBuf>,
    pub pyenv_root: Option<PathBuf>,
    pub poetry_virtualenvs_path: Option<PathBuf>,
    pub pdm_python: Option<PathBuf>,
    pub uv_project_environment: Option<PathBuf>,
    pub home_dir: Option<PathBuf>,
    /// When `true`, trusted non-workspace or trusted workspace interpreters may be queried with
    /// `--version` (never executed for untrusted workspaces).
    pub allow_exec: bool,
}

impl PythonDiscoveryEnv {
    /// Captures the current process environment.
    #[must_use]
    pub fn from_process(allow_exec: bool) -> Self {
        Self {
            path_env: std::env::var_os("PATH"),
            virtual_env: non_empty_env_path("VIRTUAL_ENV"),
            conda_prefix: non_empty_env_path("CONDA_PREFIX"),
            pyenv_root: non_empty_env_path("PYENV_ROOT"),
            poetry_virtualenvs_path: non_empty_env_path("POETRY_VIRTUALENVS_PATH"),
            pdm_python: non_empty_env_path("PDM_PYTHON"),
            uv_project_environment: non_empty_env_path("UV_PROJECT_ENVIRONMENT"),
            home_dir: default_home_dir(),
            allow_exec,
        }
    }
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn default_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// Returns the platform-specific binary directory inside a virtual environment
/// (`Scripts` on Windows, `bin` on Unix).
#[cfg(windows)]
#[must_use]
pub fn venv_bin_dir(venv_root: &Path) -> PathBuf {
    venv_root.join("Scripts")
}

/// Returns the platform-specific binary directory inside a virtual environment
/// (`bin` on Unix, `Scripts` on Windows).
#[cfg(not(windows))]
#[must_use]
pub fn venv_bin_dir(venv_root: &Path) -> PathBuf {
    venv_root.join("bin")
}

#[cfg(windows)]
fn venv_python_candidates(venv_root: &Path) -> Vec<PathBuf> {
    vec![
        venv_root.join("Scripts").join("python.exe"),
        venv_root.join("python.exe"),
    ]
}

#[cfg(not(windows))]
fn venv_python_candidates(venv_root: &Path) -> Vec<PathBuf> {
    let bin = venv_root.join("bin");
    vec![bin.join("python3"), bin.join("python")]
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(windows)]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(not(any(unix, windows)))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

/// Resolves an interpreter executable inside a virtual environment root (static metadata check only).
#[must_use]
pub fn find_python_in_venv(venv_root: &Path) -> Option<PathBuf> {
    venv_python_candidates(venv_root)
        .into_iter()
        .find(|p| is_executable_file(p))
}

/// Resolves workspace-local virtual environment bin directories (`.venv`, `venv`, `.env`, `env`).
#[must_use]
pub fn workspace_venv_bin_dirs(workspace_root: &Path) -> Vec<PathBuf> {
    const VENV_DIR_NAMES: &[&str] = &[".venv", "venv", ".env", "env"];
    let mut dirs = Vec::new();
    for name in VENV_DIR_NAMES {
        let bin_dir = venv_bin_dir(&workspace_root.join(name));
        if bin_dir.is_dir() {
            dirs.push(bin_dir);
        }
    }
    dirs
}

/// Discovers Python interpreters for `workspace_root`, strictly enforcing `workspace_trusted`.
#[must_use]
pub fn detect_python_environment(
    workspace_root: &Path,
    explicit_python_path: Option<&Path>,
    workspace_trusted: bool,
) -> PythonEnvDiscoveryResult {
    let env = PythonDiscoveryEnv::from_process(workspace_trusted);
    detect_python_environment_with_env(
        workspace_root,
        explicit_python_path,
        workspace_trusted,
        &env,
    )
}

/// Deterministic variant of [`detect_python_environment`] using explicit environment inputs.
#[must_use]
pub fn detect_python_environment_with_env(
    workspace_root: &Path,
    explicit_python_path: Option<&Path>,
    workspace_trusted: bool,
    env: &PythonDiscoveryEnv,
) -> PythonEnvDiscoveryResult {
    let mut candidates = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut restricted_skipped_local_venvs = Vec::new();

    let canonical_ws =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());

    let is_inside_workspace = |candidate: &Path| -> bool {
        let resolved = std::fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
        resolved.starts_with(&canonical_ws) || candidate.starts_with(workspace_root)
    };

    let push_candidate = |list: &mut Vec<PythonEnvironment>,
                          seen: &mut HashSet<PathBuf>,
                          path: PathBuf,
                          env_name: String,
                          source: PythonEnvSource,
                          is_virtual_env: bool,
                          venv_root: Option<&Path>| {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen.insert(key) {
            return;
        }
        let workspace_local = is_inside_workspace(&path);
        let trusted = !workspace_local || workspace_trusted;
        let static_version = venv_root.and_then(read_pyvenv_cfg_version);
        // Never execute any binary inside an untrusted workspace.
        let can_exec = env.allow_exec && trusted;
        let version = static_version.or_else(|| {
            if can_exec {
                query_python_version_trusted(&path)
            } else {
                None
            }
        });
        let site_packages = venv_root.and_then(find_site_packages);
        list.push(PythonEnvironment {
            python_path: path.to_string_lossy().into_owned(),
            env_name,
            source,
            version,
            is_virtual_env,
            workspace_local,
            trusted,
            site_packages,
        });
    };

    // 1. Explicit configured interpreter path
    if let Some(explicit) = explicit_python_path
        && is_executable_file(explicit)
    {
        let local = is_inside_workspace(explicit);
        if local && !workspace_trusted {
            restricted_skipped_local_venvs.push(explicit.to_string_lossy().into_owned());
        } else {
            let venv_root = infer_venv_root_from_python(explicit);
            let is_venv = venv_root.is_some();
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                explicit.to_path_buf(),
                "explicit".to_owned(),
                PythonEnvSource::ExplicitSetting,
                is_venv,
                venv_root.as_deref(),
            );
        }
    }

    // 2. Workspace-local virtual environments (.venv, venv, .env, env)
    let pyproject_hint = detect_pyproject_manager(workspace_root);
    for dir_name in [".venv", "venv", ".env", "env"] {
        let venv_root = workspace_root.join(dir_name);
        if let Some(py_path) = find_python_in_venv(&venv_root) {
            if !workspace_trusted {
                restricted_skipped_local_venvs.push(py_path.to_string_lossy().into_owned());
                continue;
            }
            let source = match pyproject_hint {
                Some(PythonEnvSource::Uv) if dir_name == ".venv" => PythonEnvSource::Uv,
                Some(PythonEnvSource::Poetry) if dir_name == ".venv" => PythonEnvSource::Poetry,
                Some(PythonEnvSource::Pdm) if dir_name == ".venv" => PythonEnvSource::Pdm,
                _ => PythonEnvSource::WorkspaceVenv,
            };
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                py_path,
                dir_name.to_owned(),
                source,
                true,
                Some(&venv_root),
            );
        }
    }

    // 3. Project manager environments (uv, Poetry, PDM, active VIRTUAL_ENV)
    if let Some(ref uv_env) = env.uv_project_environment
        && let Some(py_path) = find_python_in_venv(uv_env)
    {
        let local = is_inside_workspace(&py_path);
        if local && !workspace_trusted {
            restricted_skipped_local_venvs.push(py_path.to_string_lossy().into_owned());
        } else {
            let name = uv_env
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| format!("uv:{n}"))
                .unwrap_or_else(|| "uv".to_owned());
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                py_path,
                name,
                PythonEnvSource::Uv,
                true,
                Some(uv_env),
            );
        }
    }

    if let Some(ref pdm_py) = env.pdm_python
        && is_executable_file(pdm_py)
    {
        let local = is_inside_workspace(pdm_py);
        if local && !workspace_trusted {
            restricted_skipped_local_venvs.push(pdm_py.to_string_lossy().into_owned());
        } else {
            let venv_root = infer_venv_root_from_python(pdm_py);
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                pdm_py.clone(),
                "pdm".to_owned(),
                PythonEnvSource::Pdm,
                venv_root.is_some(),
                venv_root.as_deref(),
            );
        }
    }

    if let Some(ref poetry_root) = env.poetry_virtualenvs_path
        && let Some((venv_root, py_path)) = find_matching_poetry_venv(workspace_root, poetry_root)
    {
        let name = venv_root
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("poetry:{n}"))
            .unwrap_or_else(|| "poetry".to_owned());
        push_candidate(
            &mut candidates,
            &mut seen_paths,
            py_path,
            name,
            PythonEnvSource::Poetry,
            true,
            Some(&venv_root),
        );
    }

    if let Some(ref active_venv) = env.virtual_env
        && let Some(py_path) = find_python_in_venv(active_venv)
    {
        let local = is_inside_workspace(&py_path);
        if local && !workspace_trusted {
            restricted_skipped_local_venvs.push(py_path.to_string_lossy().into_owned());
        } else {
            let name = active_venv
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("venv")
                .to_owned();
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                py_path,
                name,
                PythonEnvSource::WorkspaceVenv,
                true,
                Some(active_venv),
            );
        }
    }

    // 4. Conda (`CONDA_PREFIX`)
    if let Some(ref conda_prefix) = env.conda_prefix
        && let Some(py_path) = find_python_in_conda(conda_prefix)
    {
        let name = conda_prefix
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("conda:{n}"))
            .unwrap_or_else(|| "conda".to_owned());
        push_candidate(
            &mut candidates,
            &mut seen_paths,
            py_path,
            name,
            PythonEnvSource::Conda,
            true,
            Some(conda_prefix),
        );
    }

    // 5. pyenv (`PYENV_ROOT` or `$HOME/.pyenv`)
    let pyenv_root = env
        .pyenv_root
        .clone()
        .or_else(|| env.home_dir.as_ref().map(|h| h.join(".pyenv")));
    if let Some(ref pyenv_dir) = pyenv_root {
        // Prefer version pinned in workspace `.python-version` (static file read only)
        if let Some(pinned) = read_python_version_file(workspace_root) {
            let version_dir = pyenv_dir.join("versions").join(&pinned);
            if let Some(py_path) = find_python_in_venv(&version_dir) {
                push_candidate(
                    &mut candidates,
                    &mut seen_paths,
                    py_path,
                    format!("pyenv:{pinned}"),
                    PythonEnvSource::Pyenv,
                    true,
                    Some(&version_dir),
                );
            }
        }
        let shims_dir = pyenv_dir.join("shims");
        if let Some(py_path) = find_python_in_dir(&shims_dir) {
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                py_path,
                "pyenv".to_owned(),
                PythonEnvSource::Pyenv,
                false,
                None,
            );
        }
    }

    // 6. System PATH (`python3`, `python`)
    if let Some(ref path_env) = env.path_env {
        for py_path in find_all_pythons_in_path(path_env) {
            if is_inside_workspace(&py_path) && !workspace_trusted {
                restricted_skipped_local_venvs.push(py_path.to_string_lossy().into_owned());
                continue;
            }
            push_candidate(
                &mut candidates,
                &mut seen_paths,
                py_path,
                "system".to_owned(),
                PythonEnvSource::SystemPath,
                false,
                None,
            );
        }
    }

    let selected = candidates.iter().find(|c| c.trusted).cloned();
    PythonEnvDiscoveryResult {
        selected,
        candidates,
        workspace_trusted,
        restricted_skipped_local_venvs,
    }
}

fn detect_pyproject_manager(workspace_root: &Path) -> Option<PythonEnvSource> {
    let content = std::fs::read_to_string(workspace_root.join("pyproject.toml")).ok()?;
    if content.contains("[tool.uv") || workspace_root.join("uv.lock").is_file() {
        return Some(PythonEnvSource::Uv);
    }
    if content.contains("[tool.poetry") || workspace_root.join("poetry.lock").is_file() {
        return Some(PythonEnvSource::Poetry);
    }
    if content.contains("[tool.pdm") || workspace_root.join("pdm.lock").is_file() {
        return Some(PythonEnvSource::Pdm);
    }
    None
}

fn find_matching_poetry_venv(
    workspace_root: &Path,
    poetry_root: &Path,
) -> Option<(PathBuf, PathBuf)> {
    let project_name = workspace_root
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    let entries = std::fs::read_dir(poetry_root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if dir_name.starts_with(&project_name)
            && let Some(py) = find_python_in_venv(&path)
        {
            return Some((path, py));
        }
    }
    None
}

fn find_python_in_conda(conda_prefix: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let candidates = [
        conda_prefix.join("python.exe"),
        conda_prefix.join("Scripts").join("python.exe"),
    ];
    #[cfg(not(windows))]
    let candidates = [
        conda_prefix.join("bin").join("python3"),
        conda_prefix.join("bin").join("python"),
    ];
    candidates.into_iter().find(|p| is_executable_file(p))
}

fn find_python_in_dir(dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["python3.exe", "python.exe"];
    #[cfg(not(windows))]
    let names = ["python3", "python"];
    for name in names {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn find_all_pythons_in_path(path_env: &OsStr) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in std::env::split_paths(path_env) {
        if let Some(py) = find_python_in_dir(&dir) {
            found.push(py);
        }
    }
    found
}

fn read_python_version_file(workspace_root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(workspace_root.join(".python-version")).ok()?;
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))?;
    // Guard against path traversal in `.python-version`
    if line.contains('/') || line.contains('\\') || line.contains("..") {
        return None;
    }
    Some(line.to_owned())
}

/// Parses `pyvenv.cfg` statically without executing any binary to extract the Python version.
#[must_use]
pub fn read_pyvenv_cfg_version(venv_root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(venv_root.join("pyvenv.cfg")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((key, val)) = trimmed.split_once('=') {
            let k = key.trim();
            if k == "version" || k == "version_info" {
                let cleaned = val.trim();
                if !cleaned.is_empty() {
                    return Some(cleaned.to_owned());
                }
            }
        }
    }
    None
}

fn infer_venv_root_from_python(python_path: &Path) -> Option<PathBuf> {
    let parent = python_path.parent()?;
    let parent_name = parent.file_name()?.to_str()?;
    if parent_name.eq_ignore_ascii_case("bin") || parent_name.eq_ignore_ascii_case("scripts") {
        let root = parent.parent()?;
        if root.join("pyvenv.cfg").is_file() {
            return Some(root.to_path_buf());
        }
    }
    None
}

fn find_site_packages(venv_root: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        let sp = venv_root.join("Lib").join("site-packages");
        if sp.is_dir() {
            return Some(sp.to_string_lossy().into_owned());
        }
        None
    }
    #[cfg(not(windows))]
    {
        let lib_dir = venv_root.join("lib");
        let entries = std::fs::read_dir(&lib_dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("python"))
            {
                let sp = path.join("site-packages");
                if sp.is_dir() {
                    return Some(sp.to_string_lossy().into_owned());
                }
            }
        }
        None
    }
}

/// Executes `<python_path> --version` directly (no shell) ONLY for trusted interpreters.
fn query_python_version_trusted(python_path: &Path) -> Option<String> {
    let output = Command::new(python_path).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = if stdout.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    let version = combined
        .strip_prefix("Python ")
        .or_else(|| combined.strip_prefix("python "))
        .unwrap_or(combined)
        .trim();
    if version.is_empty() {
        None
    } else {
        Some(version.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn make_fake_executable(path: &Path, body: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(path, body).expect("write executable");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(path).expect("meta").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(path, perms).expect("chmod +x");
        }
    }

    fn fake_venv_python(venv_root: &Path) -> PathBuf {
        #[cfg(windows)]
        {
            venv_root.join("Scripts").join("python.exe")
        }
        #[cfg(not(windows))]
        {
            venv_root.join("bin").join("python3")
        }
    }

    #[test]
    fn discovers_trusted_workspace_venv_with_pyvenv_cfg_version() {
        let tmp = TempDir::new().expect("tempdir");
        let venv = tmp.path().join(".venv");
        let py = fake_venv_python(&venv);
        make_fake_executable(&py, "#!/bin/sh\necho Python 3.12.4\n");
        fs::write(
            venv.join("pyvenv.cfg"),
            "home = /usr/bin\nversion = 3.12.4\n",
        )
        .expect("write pyvenv.cfg");

        let env = PythonDiscoveryEnv {
            allow_exec: false,
            ..Default::default()
        };
        let res = detect_python_environment_with_env(tmp.path(), None, true, &env);
        assert!(res.workspace_trusted);
        assert!(res.restricted_skipped_local_venvs.is_empty());
        let selected = res.selected.expect("should select workspace .venv");
        assert_eq!(selected.source, PythonEnvSource::WorkspaceVenv);
        assert_eq!(selected.env_name, ".venv");
        assert_eq!(selected.version.as_deref(), Some("3.12.4"));
        assert!(selected.is_virtual_env);
        assert!(selected.workspace_local);
        assert!(selected.trusted);
    }

    #[test]
    fn untrusted_workspace_never_executes_or_selects_local_venv() {
        let tmp = TempDir::new().expect("tempdir");
        let marker_file = tmp.path().join("pwned.marker");
        let venv = tmp.path().join(".venv");
        let py = fake_venv_python(&venv);
        // If this script were ever executed, it would create `pwned.marker`.
        let trap_script = format!(
            "#!/bin/sh\ntouch \"{}\"\necho Python 3.12.0\n",
            marker_file.display()
        );
        make_fake_executable(&py, &trap_script);

        // Provide an external system python in PATH to ensure fallback selects only trusted system python.
        let sys_bin = TempDir::new().expect("sys_bin");
        #[cfg(windows)]
        let sys_py = sys_bin.path().join("python3.exe");
        #[cfg(not(windows))]
        let sys_py = sys_bin.path().join("python3");
        make_fake_executable(&sys_py, "#!/bin/sh\necho Python 3.11.9\n");

        let env = PythonDiscoveryEnv {
            path_env: Some(sys_bin.path().as_os_str().to_os_string()),
            allow_exec: true,
            ..Default::default()
        };

        let res = detect_python_environment_with_env(tmp.path(), None, false, &env);
        assert!(!res.workspace_trusted);
        assert!(
            !marker_file.exists(),
            "untrusted workspace .venv binary MUST NOT be executed"
        );
        assert_eq!(res.restricted_skipped_local_venvs.len(), 1);
        let selected = res.selected.expect("should fall back to system python");
        assert_eq!(selected.source, PythonEnvSource::SystemPath);
        assert!(!selected.workspace_local);
        assert!(selected.trusted);
    }

    #[test]
    fn respects_priority_explicit_then_venv_then_conda_then_pyenv_then_system() {
        let ws = TempDir::new().expect("ws");
        let ext = TempDir::new().expect("ext");
        let conda = TempDir::new().expect("conda");
        let pyenv = TempDir::new().expect("pyenv");
        let sys = TempDir::new().expect("sys");

        let explicit_py = ext.path().join("custom-python");
        make_fake_executable(&explicit_py, "#!/bin/sh\n");

        #[cfg(windows)]
        let conda_py = conda.path().join("python.exe");
        #[cfg(not(windows))]
        let conda_py = conda.path().join("bin").join("python3");
        make_fake_executable(&conda_py, "#!/bin/sh\n");

        fs::write(ws.path().join(".python-version"), "3.12.2\n").expect("write .python-version");
        let pyenv_ver = pyenv.path().join("versions").join("3.12.2");
        let pyenv_py = fake_venv_python(&pyenv_ver);
        make_fake_executable(&pyenv_py, "#!/bin/sh\n");

        #[cfg(windows)]
        let sys_py = sys.path().join("python3.exe");
        #[cfg(not(windows))]
        let sys_py = sys.path().join("python3");
        make_fake_executable(&sys_py, "#!/bin/sh\n");

        let env = PythonDiscoveryEnv {
            path_env: Some(sys.path().as_os_str().to_os_string()),
            conda_prefix: Some(conda.path().to_path_buf()),
            pyenv_root: Some(pyenv.path().to_path_buf()),
            allow_exec: false,
            ..Default::default()
        };

        // Explicit setting wins first
        let with_explicit =
            detect_python_environment_with_env(ws.path(), Some(&explicit_py), true, &env);
        assert_eq!(
            with_explicit.selected.as_ref().map(|e| e.source),
            Some(PythonEnvSource::ExplicitSetting)
        );
        assert!(with_explicit.candidates.len() >= 4);

        // Without explicit or local venv, Conda wins over pyenv and system PATH
        let without_explicit = detect_python_environment_with_env(ws.path(), None, true, &env);
        assert_eq!(
            without_explicit.selected.as_ref().map(|e| e.source),
            Some(PythonEnvSource::Conda)
        );
    }
}
