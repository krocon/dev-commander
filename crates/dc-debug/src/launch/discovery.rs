use crate::models::{
    AdapterDiscoverySource, AdapterTransportKind, DebugAdapterKind, DetectedDebugAdapter,
};
use crate::registry::{find_ide_managed_adapter, resolve_java_debug_plugin_jar};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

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
    const EXTENSIONS: &[&str] = &[".exe", ".cmd", ".bat", ""];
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

/// Searches `path_env` for an executable matching `binary`.
pub fn find_executable_in_path(path_env: &OsStr, binary: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_env) {
        if let Some(found) = resolve_executable_in_dir(&dir, binary) {
            return Some(found);
        }
    }
    None
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(any(unix, windows)))]
    let home: Option<std::ffi::OsString> = None;

    home.map(PathBuf::from)
}

/// Returns standard editor extension directories on the host (`~/.vscode/extensions`,
/// `~/.antigravity/extensions`, `~/.cursor/extensions`).
pub fn default_extension_search_dirs() -> Vec<PathBuf> {
    let Some(home) = user_home_dir() else {
        return Vec::new();
    };
    vec![
        home.join(".vscode").join("extensions"),
        home.join(".antigravity").join("extensions"),
        home.join(".cursor").join("extensions"),
    ]
}

fn find_codelldb_in_extensions(extensions_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in extensions_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.starts_with("vadimcn.vscode-lldb-"))
            {
                let adapter_dir = entry.path().join("adapter");
                if let Some(bin) = resolve_executable_in_dir(&adapter_dir, "codelldb") {
                    matches.push(bin);
                }
            }
        }
    }
    matches.sort();
    matches.pop()
}

fn find_js_debug_in_extensions(extensions_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in extensions_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.starts_with("ms-vscode.js-debug-"))
            {
                let server = entry.path().join("src").join("dapDebugServer.js");
                if server.is_file() {
                    matches.push(server);
                }
            }
        }
    }
    matches.sort();
    matches.pop()
}

fn find_debugpy_bundled_libs_in_extensions(extensions_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in extensions_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.starts_with("ms-python.debugpy-"))
            {
                let libs = entry.path().join("bundled").join("libs");
                if libs
                    .join("debugpy")
                    .join("adapter")
                    .join("__main__.py")
                    .is_file()
                {
                    matches.push(libs);
                }
            }
        }
    }
    matches.sort();
    matches.pop()
}

fn find_workspace_venv_python(workspace_root: &Path) -> Option<PathBuf> {
    for venv in [".venv", "venv"] {
        #[cfg(windows)]
        let candidate = workspace_root.join(venv).join("Scripts").join("python.exe");
        #[cfg(not(windows))]
        let candidate = workspace_root.join(venv).join("bin").join("python");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn probe_python_has_debugpy(python_exe: &Path) -> bool {
    std::process::Command::new(python_exe)
        .args([
            "-c",
            "import importlib.util; print('dc-debugpy-ok' if importlib.util.find_spec('debugpy') else '')",
        ])
        .output()
        .ok()
        .is_some_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains("dc-debugpy-ok")
        })
}

#[cfg(target_os = "macos")]
fn find_macos_xcode_lldb_dap() -> Option<PathBuf> {
    for fixed in [
        "/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap",
        "/Library/Developer/CommandLineTools/usr/bin/lldb-dap",
    ] {
        let candidate = PathBuf::from(fixed);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let output = std::process::Command::new("xcrun")
        .args(["--find", "lldb-dap"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let found = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if found.is_file() { Some(found) } else { None }
}

#[cfg(not(target_os = "macos"))]
fn find_macos_xcode_lldb_dap() -> Option<PathBuf> {
    None
}

fn find_host_go_bin_dlv() -> Option<PathBuf> {
    if let Some(gopath) = std::env::var_os("GOPATH") {
        for dir in std::env::split_paths(&gopath) {
            if let Some(found) = resolve_executable_in_dir(&dir.join("bin"), "dlv") {
                return Some(found);
            }
        }
    }
    if let Some(home) = user_home_dir()
        && let Some(found) = resolve_executable_in_dir(&home.join("go").join("bin"), "dlv")
    {
        return Some(found);
    }
    None
}

/// Discovers available debug adapters across the IDE-managed adapters directory,
/// workspace `node_modules/.bin`, system `PATH`, Xcode toolchain (macOS), and editor extensions.
pub fn detect_debug_adapters(workspace_root: &Path) -> Vec<DetectedDebugAdapter> {
    detect_debug_adapters_with_adapters_dir(workspace_root, None)
}

/// Discovers available debug adapters including IDE-managed installations under `adapters_dir`.
pub fn detect_debug_adapters_with_adapters_dir(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
) -> Vec<DetectedDebugAdapter> {
    let path_env = std::env::var_os("PATH");
    let ext_dirs = default_extension_search_dirs();
    detect_debug_adapters_internal(
        workspace_root,
        adapters_dir,
        path_env.as_deref(),
        &ext_dirs,
        true,
    )
}

/// Deterministic variant of [`detect_debug_adapters`] taking explicit `PATH` and VS Code extension
/// directory values for cross-platform unit testing without mutating global environment variables.
pub fn detect_debug_adapters_with_env(
    workspace_root: &Path,
    path_env: Option<&OsStr>,
    vscode_extensions_dir: Option<&Path>,
) -> Vec<DetectedDebugAdapter> {
    let ext_dirs: Vec<PathBuf> = vscode_extensions_dir
        .into_iter()
        .map(Path::to_path_buf)
        .collect();
    detect_debug_adapters_internal(workspace_root, None, path_env, &ext_dirs, false)
}

/// Deterministic discovery taking explicit IDE `adapters_dir`, `PATH`, and extension search directories.
pub fn detect_debug_adapters_in_dirs(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    path_env: Option<&OsStr>,
    extension_dirs: &[PathBuf],
) -> Vec<DetectedDebugAdapter> {
    detect_debug_adapters_internal(workspace_root, adapters_dir, path_env, extension_dirs, true)
}

fn detect_debug_adapters_internal(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    path_env: Option<&OsStr>,
    extension_dirs: &[PathBuf],
    allow_host_probes: bool,
) -> Vec<DetectedDebugAdapter> {
    let mut adapters = Vec::new();
    let local_bin = workspace_root.join("node_modules").join(".bin");
    let node_bin = path_env.and_then(|p| find_executable_in_path(p, "node"));
    let python_bin = find_workspace_venv_python(workspace_root).or_else(|| {
        path_env.and_then(|p| {
            find_executable_in_path(p, "python3").or_else(|| find_executable_in_path(p, "python"))
        })
    });

    // 1. JavaScript / TypeScript + Browser (`vscode-js-debug`, TCP DAP server).
    // Never fall back to `node --inspect-brk=0`, which speaks CDP/WebSocket, not DAP.
    let mut js_debug_resolved: Option<DetectedDebugAdapter> = None;

    if let (Some(node_exe), Some(managed)) = (
        node_bin.as_ref(),
        adapters_dir.and_then(|d| find_ide_managed_adapter(d, "vscode-js-debug")),
    ) {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: format!("vscode-js-debug v{} (IDE Registry)", managed.version),
            command: node_exe.clone(),
            args: vec![
                managed.entrypoint.to_string_lossy().into_owned(),
                "0".to_owned(),
                "127.0.0.1".to_owned(),
            ],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: Some(managed.version),
            description: Some(
                "IDE-managed vscode-js-debug TCP DAP server for Node.js, TypeScript, and Browser."
                    .to_owned(),
            ),
        });
    } else if let Some(js_debug) = resolve_executable_in_dir(&local_bin, "js-debug-dap")
        .or_else(|| resolve_executable_in_dir(&local_bin, "js-debug-adapter"))
    {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap (workspace)".to_owned(),
            command: js_debug,
            args: vec!["0".to_owned(), "127.0.0.1".to_owned()],
            source: AdapterDiscoverySource::WorkspaceNodeModules,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some("Workspace-local JavaScript/TypeScript TCP DAP server".to_owned()),
        });
    } else if let Some(js_debug) = path_env.and_then(|p| {
        find_executable_in_path(p, "js-debug-dap")
            .or_else(|| find_executable_in_path(p, "js-debug-adapter"))
    }) {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap".to_owned(),
            command: js_debug,
            args: vec!["0".to_owned(), "127.0.0.1".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some("System JavaScript/TypeScript TCP DAP server via PATH".to_owned()),
        });
    } else if let (Some(node_exe), Some(dap_server_js)) = (
        node_bin.as_ref(),
        find_js_debug_in_extensions(extension_dirs),
    ) {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "vscode-js-debug (editor extension)".to_owned(),
            command: node_exe.clone(),
            args: vec![
                dap_server_js.to_string_lossy().into_owned(),
                "0".to_owned(),
                "127.0.0.1".to_owned(),
            ],
            source: AdapterDiscoverySource::VsCodeExtension,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some(
                "JavaScript/TypeScript TCP DAP server from editor extensions (ms-vscode.js-debug)"
                    .to_owned(),
            ),
        });
    }

    if let Some(node_adapter) = js_debug_resolved {
        let mut browser_adapter = node_adapter.clone();
        browser_adapter.kind = DebugAdapterKind::Browser;
        browser_adapter.name = format!("{} (Chrome / Edge)", node_adapter.name);
        adapters.push(node_adapter);
        adapters.push(browser_adapter);
    } else {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "vscode-js-debug (not installed)".to_owned(),
            command: node_bin.unwrap_or_else(|| PathBuf::from("js-debug-dap")),
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: false,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some(
                "Install 'vscode-js-debug' via the Debug Adapter Registry for JS/TS/Node/Browser debugging."
                    .to_owned(),
            ),
        });
    }

    // 2. Python (`debugpy`, stdio DAP adapter)
    if let (Some(py_exe), Some(managed)) = (
        python_bin.as_ref(),
        adapters_dir.and_then(|d| find_ide_managed_adapter(d, "debugpy")),
    ) {
        let mut env = BTreeMap::new();
        env.insert(
            "PYTHONPATH".to_owned(),
            managed.install_dir.to_string_lossy().into_owned(),
        );
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Python,
            name: format!("debugpy v{} (IDE Registry)", managed.version),
            command: py_exe.clone(),
            args: vec!["-m".to_owned(), "debugpy.adapter".to_owned()],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::Stdio,
            env,
            available: true,
            adapter_id: Some("debugpy".to_owned()),
            version: Some(managed.version),
            description: Some("IDE-managed Python debugpy DAP adapter".to_owned()),
        });
    } else if let (Some(py_exe), Some(bundled_libs)) = (
        python_bin.as_ref(),
        find_debugpy_bundled_libs_in_extensions(extension_dirs),
    ) {
        let mut env = BTreeMap::new();
        env.insert(
            "PYTHONPATH".to_owned(),
            bundled_libs.to_string_lossy().into_owned(),
        );
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Python,
            name: "debugpy (editor extension)".to_owned(),
            command: py_exe.clone(),
            args: vec!["-m".to_owned(), "debugpy.adapter".to_owned()],
            source: AdapterDiscoverySource::VsCodeExtension,
            transport: AdapterTransportKind::Stdio,
            env,
            available: true,
            adapter_id: Some("debugpy".to_owned()),
            version: None,
            description: Some(
                "Python debugpy DAP adapter bundled in ms-python.debugpy extension".to_owned(),
            ),
        });
    } else if let Some(py_exe) = python_bin.as_ref()
        && allow_host_probes
        && probe_python_has_debugpy(py_exe)
    {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Python,
            name: "debugpy (Python environment)".to_owned(),
            command: py_exe.clone(),
            args: vec!["-m".to_owned(), "debugpy.adapter".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("debugpy".to_owned()),
            version: None,
            description: Some(
                "Python debugpy module installed in active Python runtime".to_owned(),
            ),
        });
    }

    // 3. CodeLLDB (Rust / C / C++, TCP DAP server with `--port 0`)
    if let Some(managed) = adapters_dir.and_then(|d| find_ide_managed_adapter(d, "codelldb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: format!("CodeLLDB v{} (IDE Registry)", managed.version),
            command: managed.entrypoint,
            args: vec!["--port".to_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("codelldb".to_owned()),
            version: Some(managed.version),
            description: Some("IDE-managed CodeLLDB TCP DAP server".to_owned()),
        });
    } else if let Some(codelldb) = path_env.and_then(|p| find_executable_in_path(p, "codelldb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: "CodeLLDB".to_owned(),
            command: codelldb,
            args: vec!["--port".to_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("codelldb".to_owned()),
            version: None,
            description: Some("Native Rust/LLVM debug adapter via PATH".to_owned()),
        });
    } else if let Some(codelldb) = find_codelldb_in_extensions(extension_dirs) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: "CodeLLDB (editor extension)".to_owned(),
            command: codelldb,
            args: vec!["--port".to_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::VsCodeExtension,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("codelldb".to_owned()),
            version: None,
            description: Some("Native Rust/LLVM debug adapter from editor extensions".to_owned()),
        });
    }

    // 4. LLVM lldb-dap (PATH or macOS Xcode toolchain, stdio)
    if let Some(lldb_dap) = path_env.and_then(|p| {
        find_executable_in_path(p, "lldb-dap").or_else(|| find_executable_in_path(p, "lldb-vscode"))
    }) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::LldbDap,
            name: "LLDB-DAP".to_owned(),
            command: lldb_dap,
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("lldb-dap".to_owned()),
            version: None,
            description: Some("LLVM native DAP server via PATH".to_owned()),
        });
    } else if allow_host_probes && let Some(xcode_lldb) = find_macos_xcode_lldb_dap() {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::LldbDap,
            name: "LLDB-DAP (Xcode Toolchain)".to_owned(),
            command: xcode_lldb,
            args: Vec::new(),
            source: AdapterDiscoverySource::XcodeToolchain,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("lldb-dap".to_owned()),
            version: None,
            description: Some("LLVM native DAP server from macOS Xcode toolchain".to_owned()),
        });
    }

    // 5. GNU GDB with native DAP interpreter (GDB 14+, stdio)
    if let Some(gdb) = path_env.and_then(|p| find_executable_in_path(p, "gdb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Gdb,
            name: "GDB (--interpreter=dap)".to_owned(),
            command: gdb,
            args: vec!["--interpreter=dap".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: None,
            version: None,
            description: Some("GNU Debugger DAP mode".to_owned()),
        });
    }

    // 6. Go Delve (`dlv dap --listen=127.0.0.1:0`, TCP DAP server)
    if let Some(managed) = adapters_dir.and_then(|d| find_ide_managed_adapter(d, "delve")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Go,
            name: format!("Delve v{} (IDE Registry)", managed.version),
            command: managed.entrypoint,
            args: vec!["dap".to_owned(), "--listen=127.0.0.1:0".to_owned()],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("delve".to_owned()),
            version: Some(managed.version),
            description: Some("IDE-managed Go Delve DAP server".to_owned()),
        });
    } else if let Some(dlv) = path_env
        .and_then(|p| find_executable_in_path(p, "dlv"))
        .or_else(|| {
            if allow_host_probes {
                find_host_go_bin_dlv()
            } else {
                None
            }
        })
    {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Go,
            name: "Delve (dlv dap)".to_owned(),
            command: dlv,
            args: vec!["dap".to_owned(), "--listen=127.0.0.1:0".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("delve".to_owned()),
            version: None,
            description: Some("Go Delve native DAP server".to_owned()),
        });
    }

    // 7. Java Debug Server (`com.microsoft.java.debug.plugin-*.jar` for jdtls)
    if let Some(jar) = resolve_java_debug_plugin_jar(adapters_dir, extension_dirs) {
        let java_bin = path_env.and_then(|p| find_executable_in_path(p, "java"));
        let source = if adapters_dir
            .and_then(|d| find_ide_managed_adapter(d, "java-debug"))
            .is_some()
        {
            AdapterDiscoverySource::IdeManaged
        } else {
            AdapterDiscoverySource::VsCodeExtension
        };
        let version = adapters_dir
            .and_then(|d| find_ide_managed_adapter(d, "java-debug"))
            .map(|m| m.version);
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Java,
            name: "Java Debug Server (jdtls bundle)".to_owned(),
            command: java_bin.clone().unwrap_or_else(|| PathBuf::from("java")),
            args: vec![jar.to_string_lossy().into_owned()],
            source,
            transport: AdapterTransportKind::TcpAttach,
            env: BTreeMap::new(),
            available: java_bin.is_some(),
            adapter_id: Some("java-debug".to_owned()),
            version,
            description: Some("Java Debug Server OSGi bundle JAR for Eclipse jdtls".to_owned()),
        });
    }

    adapters
}
