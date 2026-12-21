//! Cross-platform, Workspace-Trust-aware Jupyter kernel discovery.
//!
//! Discovers kernels from:
//! 1. Optional test/custom kernelspec directories (`DC_NOTEBOOK_EXTRA_KERNELSPECS_DIR` or explicit options)
//! 2. `jupyter kernelspec list --json` (bounded timeout)
//! 3. Standard Jupyter kernelspec directories on macOS, Linux, and Windows
//! 4. Workspace-local Python `.venv` / `venv` (ONLY when `workspace_trusted == true`)
//! 5. System `python3` / `python` with `ipykernel` installed

use crate::models::{NotebookKernelSource, NotebookKernelSpec};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Options controlling Jupyter kernel discovery.
#[derive(Debug, Clone, Default)]
pub struct KernelDiscoveryOptions {
    pub workspace_root: Option<PathBuf>,
    pub workspace_trusted: bool,
    pub extra_kernelspec_dirs: Vec<PathBuf>,
    /// When `false`, skips spawning `jupyter`/`python` subprocesses (useful in isolated unit tests).
    pub probe_external_binaries: bool,
}

impl KernelDiscoveryOptions {
    #[must_use]
    pub fn for_workspace(workspace_root: Option<PathBuf>, workspace_trusted: bool) -> Self {
        let mut extra_kernelspec_dirs = Vec::new();
        if let Some(raw) = std::env::var_os("DC_NOTEBOOK_EXTRA_KERNELSPECS_DIR") {
            for dir in std::env::split_paths(&raw) {
                if !dir.as_os_str().is_empty() {
                    extra_kernelspec_dirs.push(dir);
                }
            }
        }
        Self {
            workspace_root,
            workspace_trusted,
            extra_kernelspec_dirs,
            probe_external_binaries: true,
        }
    }
}

/// Discovers available Jupyter kernels for `workspace_root`, enforcing Workspace Trust so
/// workspace-local `.venv` interpreters are never surfaced in Restricted Mode.
#[must_use]
pub fn discover_kernels(
    workspace_root: Option<&Path>,
    workspace_trusted: bool,
) -> Vec<NotebookKernelSpec> {
    let opts = KernelDiscoveryOptions::for_workspace(
        workspace_root.map(Path::to_path_buf),
        workspace_trusted,
    );
    discover_kernels_with_options(&opts)
}

/// Discovers Jupyter kernels using explicit [`KernelDiscoveryOptions`].
#[must_use]
pub fn discover_kernels_with_options(opts: &KernelDiscoveryOptions) -> Vec<NotebookKernelSpec> {
    let mut specs: Vec<NotebookKernelSpec> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    // 1. Extra / test-injected kernelspec directories (highest precedence for deterministic E2E).
    for dir in &opts.extra_kernelspec_dirs {
        scan_kernelspec_parent_dir(
            dir,
            NotebookKernelSource::CustomExtraDir,
            false,
            &mut specs,
            &mut seen_ids,
        );
    }

    // 2. Workspace-local Python virtual environments (strictly gated on Workspace Trust).
    if opts.workspace_trusted
        && let Some(ws) = opts.workspace_root.as_deref()
    {
        for venv_name in [".venv", "venv", ".conda"] {
            let venv_dir = ws.join(venv_name);
            if let Some(py_bin) = venv_python_binary(&venv_dir) {
                let kernels_dir = venv_dir.join("share").join("jupyter").join("kernels");
                scan_kernelspec_parent_dir(
                    &kernels_dir,
                    NotebookKernelSource::WorkspaceVenv,
                    true,
                    &mut specs,
                    &mut seen_ids,
                );
                if opts.probe_external_binaries && python_has_ipykernel(&py_bin) {
                    let id = format!("venv:{venv_name}");
                    if seen_ids.insert(id.clone()) {
                        specs.push(NotebookKernelSpec {
                            id,
                            name: format!("python3-{venv_name}"),
                            display_name: format!("Python 3 ({venv_name})"),
                            language: "python".to_owned(),
                            argv: vec![
                                py_bin.to_string_lossy().into_owned(),
                                "-m".to_owned(),
                                "ipykernel_launcher".to_owned(),
                                "-f".to_owned(),
                                "{connection_file}".to_owned(),
                            ],
                            env: BTreeMap::new(),
                            spec_dir: venv_dir.to_string_lossy().into_owned(),
                            source: NotebookKernelSource::WorkspaceVenv,
                            workspace_local: true,
                        });
                    }
                }
            }
        }
    }

    // 3. `jupyter kernelspec list --json`
    if opts.probe_external_binaries {
        for (name, dir) in query_jupyter_kernelspec_list() {
            let kernel_json = dir.join("kernel.json");
            if let Some(spec) = parse_kernel_json(
                &name,
                &dir,
                &kernel_json,
                NotebookKernelSource::JupyterKernelspec,
                false,
            ) && seen_ids.insert(spec.id.clone())
            {
                specs.push(spec);
            }
        }
    }

    // 4. Standard OS kernelspec directories (works even if `jupyter` wrapper is not in PATH).
    for dir in standard_kernelspec_dirs() {
        scan_kernelspec_parent_dir(
            &dir,
            NotebookKernelSource::JupyterKernelspec,
            false,
            &mut specs,
            &mut seen_ids,
        );
    }

    // 5. System python3 / python with ipykernel installed.
    if opts.probe_external_binaries {
        for candidate in system_python_candidates() {
            if python_has_ipykernel(Path::new(&candidate)) {
                let id = format!("system:{candidate}");
                if seen_ids.insert(id.clone()) {
                    specs.push(NotebookKernelSpec {
                        id,
                        name: "python3".to_owned(),
                        display_name: format!("Python 3 ({candidate})"),
                        language: "python".to_owned(),
                        argv: vec![
                            (*candidate).to_owned(),
                            "-m".to_owned(),
                            "ipykernel_launcher".to_owned(),
                            "-f".to_owned(),
                            "{connection_file}".to_owned(),
                        ],
                        env: BTreeMap::new(),
                        spec_dir: String::new(),
                        source: NotebookKernelSource::SystemPython,
                        workspace_local: false,
                    });
                    break;
                }
            }
        }
    }

    specs
}

fn scan_kernelspec_parent_dir(
    parent: &Path,
    source: NotebookKernelSource,
    workspace_local: bool,
    out: &mut Vec<NotebookKernelSpec>,
    seen_ids: &mut HashSet<String>,
) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();

    for dir in dirs {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let kernel_json = dir.join("kernel.json");
        if kernel_json.is_file()
            && let Some(spec) = parse_kernel_json(name, &dir, &kernel_json, source, workspace_local)
            && seen_ids.insert(spec.id.clone())
        {
            out.push(spec);
        }
    }
}

fn parse_kernel_json(
    name: &str,
    spec_dir: &Path,
    kernel_json_path: &Path,
    source: NotebookKernelSource,
    workspace_local: bool,
) -> Option<NotebookKernelSpec> {
    let raw = fs::read_to_string(kernel_json_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let obj = val.as_object()?;
    let argv: Vec<String> = obj
        .get("argv")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if argv.is_empty() {
        return None;
    }
    let display_name = obj
        .get("display_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
        .to_owned();
    let language = obj
        .get("language")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("python")
        .to_owned();
    let mut env = BTreeMap::new();
    if let Some(env_obj) = obj.get("env").and_then(Value::as_object) {
        for (k, v) in env_obj {
            if let Some(s) = v.as_str() {
                env.insert(k.clone(), s.to_owned());
            }
        }
    }

    let id = format!(
        "{}:{}",
        match source {
            NotebookKernelSource::CustomExtraDir => "extra",
            NotebookKernelSource::WorkspaceVenv => "venv",
            NotebookKernelSource::JupyterKernelspec => "kernelspec",
            NotebookKernelSource::SystemPython => "system",
        },
        name
    );

    Some(NotebookKernelSpec {
        id,
        name: name.to_owned(),
        display_name,
        language,
        argv,
        env,
        spec_dir: spec_dir.to_string_lossy().into_owned(),
        source,
        workspace_local,
    })
}

fn query_jupyter_kernelspec_list() -> Vec<(String, PathBuf)> {
    let Some(stdout) = run_bounded_output("jupyter", &["kernelspec", "list", "--json"]) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&stdout) else {
        return Vec::new();
    };
    let Some(specs) = val.get("kernelspecs").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, entry) in specs {
        if let Some(dir) = entry.get("resource_dir").and_then(Value::as_str) {
            out.push((name.clone(), PathBuf::from(dir)));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn python_has_ipykernel(python_bin: &Path) -> bool {
    run_bounded_output(
        python_bin.to_string_lossy().as_ref(),
        &["-c", "import ipykernel_launcher"],
    )
    .is_some()
}

fn run_bounded_output(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    configure_hidden_command(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let output = child.wait_with_output().ok()?;
                return String::from_utf8(output.stdout).ok();
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(windows)]
fn configure_hidden_command(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn configure_hidden_command(_cmd: &mut Command) {}

fn venv_python_binary(venv_dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let candidates = [venv_dir.join("Scripts").join("python.exe")];
    #[cfg(not(windows))]
    let candidates = [
        venv_dir.join("bin").join("python3"),
        venv_dir.join("bin").join("python"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn system_python_candidates() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["python", "python3"]
    }
    #[cfg(not(windows))]
    {
        &["python3", "python"]
    }
}

fn standard_kernelspec_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(jpath) = std::env::var_os("JUPYTER_PATH") {
        for p in std::env::split_paths(&jpath) {
            dirs.push(p.join("kernels"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join("Library/Jupyter/kernels"));
        }
        dirs.push(PathBuf::from("/usr/local/share/jupyter/kernels"));
        dirs.push(PathBuf::from("/opt/homebrew/share/jupyter/kernels"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
            dirs.push(xdg.join("jupyter/kernels"));
        } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".local/share/jupyter/kernels"));
        }
        dirs.push(PathBuf::from("/usr/local/share/jupyter/kernels"));
        dirs.push(PathBuf::from("/usr/share/jupyter/kernels"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            dirs.push(appdata.join("jupyter").join("kernels"));
        }
        if let Some(progdata) = std::env::var_os("PROGRAMDATA").map(PathBuf::from) {
            dirs.push(progdata.join("jupyter").join("kernels"));
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn write_kernelspec(parent: &Path, name: &str, display: &str) {
        let dir = parent.join(name);
        fs::create_dir_all(&dir).expect("dir");
        fs::write(
            dir.join("kernel.json"),
            serde_json::to_string(&json!({
                "argv": ["python3", "-m", "ipykernel_launcher", "-f", "{connection_file}"],
                "display_name": display,
                "language": "python"
            }))
            .expect("json"),
        )
        .expect("write");
    }

    #[test]
    fn workspace_local_venv_kernels_are_hidden_in_restricted_mode() {
        let tmp = TempDir::new().expect("tmp");
        let venv_dir = tmp.path().join(".venv");
        #[cfg(windows)]
        let py_bin = venv_dir.join("Scripts").join("python.exe");
        #[cfg(not(windows))]
        let py_bin = venv_dir.join("bin").join("python3");
        fs::create_dir_all(py_bin.parent().expect("parent")).expect("mkdir");
        fs::write(&py_bin, b"stub").expect("py");
        write_kernelspec(
            &venv_dir.join("share").join("jupyter").join("kernels"),
            "project-py",
            "Project Venv Python",
        );

        let extra_dir = tmp.path().join("extra-kernels");
        write_kernelspec(&extra_dir, "safe-global", "Safe Global Python");

        let untrusted = discover_kernels_with_options(&KernelDiscoveryOptions {
            workspace_root: Some(tmp.path().to_path_buf()),
            workspace_trusted: false,
            extra_kernelspec_dirs: vec![extra_dir.clone()],
            probe_external_binaries: false,
        });
        assert!(
            untrusted.iter().all(|k| !k.workspace_local),
            "workspace-local kernels must be excluded in Restricted Mode: {untrusted:?}"
        );
        assert!(untrusted.iter().any(|k| k.name == "safe-global"));

        let trusted = discover_kernels_with_options(&KernelDiscoveryOptions {
            workspace_root: Some(tmp.path().to_path_buf()),
            workspace_trusted: true,
            extra_kernelspec_dirs: vec![extra_dir],
            probe_external_binaries: false,
        });
        assert!(
            trusted
                .iter()
                .any(|k| k.name == "project-py" && k.workspace_local),
            "trusted workspace must include workspace-local venv kernelspec"
        );
    }
}
