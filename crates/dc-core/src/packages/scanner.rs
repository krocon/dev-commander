use super::{
    FrameworkKind, PackageManagerKind, PackageScript, WorkspacePackageInfo, WorkspacePackagesReport,
};
use crate::error::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

const SKIPPED_DIRS: &[&str] = &[
    "node_modules",
    "dist",
    "target",
    ".git",
    ".angular",
    ".nx",
    ".turbo",
    ".next",
    ".nuxt",
    ".cache",
    "build",
    "coverage",
];

/// Detects the primary JavaScript/TypeScript package manager for `root`.
pub fn detect_package_manager(root: &Path) -> PackageManagerKind {
    if root.join("pnpm-lock.yaml").is_file() || root.join("pnpm-workspace.yaml").is_file() {
        return PackageManagerKind::Pnpm;
    }
    if root.join("package-lock.json").is_file() || root.join("npm-shrinkwrap.json").is_file() {
        return PackageManagerKind::Npm;
    }
    if root.join("yarn.lock").is_file() {
        return PackageManagerKind::Yarn;
    }
    if root.join("bun.lock").is_file() || root.join("bun.lockb").is_file() {
        return PackageManagerKind::Bun;
    }

    let root_manifest = root.join("package.json");
    if let Ok(raw) = fs::read_to_string(&root_manifest)
        && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
        && let Some(pm_field) = parsed.get("packageManager").and_then(Value::as_str)
        && let Some(detected) = parse_package_manager_field(pm_field)
    {
        return detected;
    }

    PackageManagerKind::Npm
}

fn parse_package_manager_field(raw: &str) -> Option<PackageManagerKind> {
    let token = raw
        .trim()
        .split('@')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match token.as_str() {
        "pnpm" => Some(PackageManagerKind::Pnpm),
        "npm" => Some(PackageManagerKind::Npm),
        "yarn" => Some(PackageManagerKind::Yarn),
        "bun" => Some(PackageManagerKind::Bun),
        _ => None,
    }
}

/// Scans `root` for `package.json` manifests, scripts with 1-based line numbers, and frameworks.
pub fn scan_workspace_packages(root: &Path) -> DcResult<WorkspacePackagesReport> {
    if !root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            root,
        ));
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }

    let package_manager = detect_package_manager(root);
    let workspace_globs = collect_workspace_globs(root);

    let mut manifest_paths = Vec::new();
    collect_package_manifests(root, &mut manifest_paths)?;

    let mut packages = Vec::with_capacity(manifest_paths.len());
    for manifest_path in manifest_paths {
        if let Some(pkg) = parse_workspace_package(root, &manifest_path)? {
            packages.push(pkg);
        }
    }

    packages.sort_by(|a, b| {
        let a_is_root = a.rel_dir == ".";
        let b_is_root = b.rel_dir == ".";
        b_is_root
            .cmp(&a_is_root)
            .then_with(|| a.rel_dir.cmp(&b.rel_dir))
    });

    let is_monorepo = !workspace_globs.is_empty() || packages.len() > 1;

    Ok(WorkspacePackagesReport {
        package_manager,
        is_monorepo,
        workspace_globs,
        packages,
    })
}

fn collect_workspace_globs(root: &Path) -> Vec<String> {
    let mut globs = Vec::new();

    let pnpm_ws = root.join("pnpm-workspace.yaml");
    if let Ok(raw) = fs::read_to_string(&pnpm_ws) {
        for item in parse_pnpm_workspace_globs(&raw) {
            if !globs.contains(&item) {
                globs.push(item);
            }
        }
    }

    let root_manifest = root.join("package.json");
    if let Ok(raw) = fs::read_to_string(&root_manifest)
        && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
        && let Some(workspaces) = parsed.get("workspaces")
    {
        let array_opt = workspaces
            .as_array()
            .or_else(|| workspaces.get("packages").and_then(Value::as_array));
        if let Some(items) = array_opt {
            for item in items.iter().filter_map(Value::as_str) {
                let trimmed = item.trim();
                if !trimmed.is_empty() && !globs.iter().any(|existing| existing == trimmed) {
                    globs.push(trimmed.to_string());
                }
            }
        }
    }

    globs
}

fn parse_pnpm_workspace_globs(yaml: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut in_packages = false;

    for raw_line in yaml.lines() {
        let line_no_comment = raw_line.split('#').next().unwrap_or_default();
        let trimmed = line_no_comment.trim();
        if trimmed.is_empty() {
            continue;
        }

        if !raw_line.starts_with(' ') && !raw_line.starts_with('\t') {
            in_packages = trimmed == "packages:";
            continue;
        }

        if in_packages && let Some(rest) = trimmed.strip_prefix('-') {
            let value = rest.trim().trim_matches('\'').trim_matches('"').trim();
            if !value.is_empty() {
                result.push(value.to_string());
            }
        }
    }

    result
}

fn collect_package_manifests(dir: &Path, out: &mut Vec<PathBuf>) -> DcResult<()> {
    let entries = fs::read_dir(dir).map_err(|err| DcError::from_io(err, dir))?;
    let mut subdirs = Vec::new();

    for entry_res in entries {
        let entry = entry_res.map_err(|err| DcError::from_io(err, dir))?;
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();

        let file_type = entry
            .file_type()
            .map_err(|err| DcError::from_io(err, &path))?;

        if file_type.is_symlink() {
            continue;
        }

        if file_type.is_file() && name == "package.json" {
            out.push(path);
        } else if file_type.is_dir() && !should_skip_dir(&name) {
            subdirs.push(path);
        }
    }

    subdirs.sort();
    for subdir in subdirs {
        collect_package_manifests(&subdir, out)?;
    }
    Ok(())
}

fn should_skip_dir(name: &str) -> bool {
    SKIPPED_DIRS.contains(&name)
}

fn parse_workspace_package(
    root: &Path,
    manifest_path: &Path,
) -> DcResult<Option<WorkspacePackageInfo>> {
    let raw =
        fs::read_to_string(manifest_path).map_err(|err| DcError::from_io(err, manifest_path))?;
    let parsed: Value = match serde_json::from_str(&raw) {
        Ok(val) => val,
        Err(_) => return Ok(None),
    };

    let Some(obj) = parsed.as_object() else {
        return Ok(None);
    };

    let pkg_dir = manifest_path.parent().unwrap_or(root);
    let rel_dir = normalize_rel_dir(root, pkg_dir);

    let fallback_name = pkg_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_name)
        .to_string();

    let version = obj
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let line_map = extract_script_line_numbers(&raw);
    let mut scripts = Vec::new();
    if let Some(scripts_obj) = obj.get("scripts").and_then(Value::as_object) {
        for (script_name, cmd_val) in scripts_obj {
            if let Some(command) = cmd_val.as_str() {
                let line_number = line_map.get(script_name).copied().unwrap_or(1);
                scripts.push(PackageScript {
                    name: script_name.clone(),
                    command: command.to_string(),
                    line_number,
                });
            }
        }
    }
    scripts.sort_by(|a, b| {
        a.line_number
            .cmp(&b.line_number)
            .then_with(|| a.name.cmp(&b.name))
    });

    let dependencies = extract_dependency_names(obj.get("dependencies"));
    let dev_dependencies = extract_dependency_names(obj.get("devDependencies"));
    let peer_dependencies = extract_dependency_names(obj.get("peerDependencies"));

    let frameworks = detect_frameworks(
        pkg_dir,
        &dependencies,
        &dev_dependencies,
        &peer_dependencies,
    );

    Ok(Some(WorkspacePackageInfo {
        name,
        version,
        manifest_path: manifest_path.to_string_lossy().into_owned(),
        rel_dir,
        scripts,
        dependencies,
        dev_dependencies,
        frameworks,
    }))
}

fn normalize_rel_dir(root: &Path, dir: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(rel) => {
            let parts: Vec<String> = rel
                .components()
                .filter_map(|comp| match comp {
                    Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect();
            if parts.is_empty() {
                ".".to_string()
            } else {
                parts.join("/")
            }
        }
        Err(_) => ".".to_string(),
    }
}

fn extract_dependency_names(section: Option<&Value>) -> Vec<String> {
    let Some(map) = section.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = map.keys().cloned().collect();
    keys.sort();
    keys
}

fn detect_frameworks(
    pkg_dir: &Path,
    deps: &[String],
    dev_deps: &[String],
    peer_deps: &[String],
) -> Vec<FrameworkKind> {
    let has_dep = |needle: &str| {
        deps.iter().any(|d| d == needle)
            || dev_deps.iter().any(|d| d == needle)
            || peer_deps.iter().any(|d| d == needle)
    };

    let mut found = BTreeSet::new();
    if has_dep("@angular/core") {
        found.insert(FrameworkKind::Angular);
    }
    if has_dep("@nestjs/core") {
        found.insert(FrameworkKind::NestJs);
    }
    if has_dep("vue") || has_dep("nuxt") {
        found.insert(FrameworkKind::Vue);
    }
    if has_dep("react") || has_dep("next") {
        found.insert(FrameworkKind::React);
    }
    if has_dep("@tauri-apps/api")
        || has_dep("@tauri-apps/cli")
        || pkg_dir.join("src-tauri").join("Cargo.toml").is_file()
    {
        found.insert(FrameworkKind::Tauri);
    }
    if pkg_dir.join("Cargo.toml").is_file() {
        found.insert(FrameworkKind::RustCargo);
    }

    found.into_iter().collect()
}

/// Extracts exact 1-based line numbers for each key inside the top-level `"scripts"` JSON object.
pub fn extract_script_line_numbers(raw_json: &str) -> HashMap<String, usize> {
    let mut result = HashMap::new();
    let bytes = raw_json.as_bytes();
    let len = bytes.len();
    let mut idx = 0;
    let mut line = 1usize;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut waiting_for_scripts_object = false;
    let mut in_scripts_object = false;

    while idx < len {
        let b = bytes[idx];
        match b {
            b'\n' => {
                line += 1;
                idx += 1;
            }
            b' ' | b'\t' | b'\r' => {
                idx += 1;
            }
            b'{' => {
                brace_depth += 1;
                if waiting_for_scripts_object && brace_depth == 2 && bracket_depth == 0 {
                    in_scripts_object = true;
                    waiting_for_scripts_object = false;
                }
                idx += 1;
            }
            b'}' => {
                if in_scripts_object && brace_depth == 2 && bracket_depth == 0 {
                    break;
                }
                brace_depth = brace_depth.saturating_sub(1);
                idx += 1;
            }
            b'[' => {
                bracket_depth += 1;
                waiting_for_scripts_object = false;
                idx += 1;
            }
            b']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                idx += 1;
            }
            b'"' => {
                let start_line = line;
                let (decoded, next_idx, newlines) = scan_json_string(raw_json, idx);
                line += newlines;
                idx = next_idx;

                let after_ws = skip_ws(bytes, idx);
                let is_key = after_ws < len && bytes[after_ws] == b':';

                if is_key && bracket_depth == 0 {
                    if brace_depth == 1 && !in_scripts_object {
                        waiting_for_scripts_object = decoded == "scripts";
                    } else if in_scripts_object && brace_depth == 2 {
                        result.entry(decoded).or_insert(start_line);
                    }
                }
            }
            b':' => {
                idx += 1;
            }
            _ => {
                if waiting_for_scripts_object && brace_depth == 1 {
                    waiting_for_scripts_object = false;
                }
                idx += 1;
            }
        }
    }

    result
}

fn skip_ws(bytes: &[u8], mut idx: usize) -> usize {
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t' | b'\r' | b'\n') {
        idx += 1;
    }
    idx
}

fn scan_json_string(raw: &str, start_quote_idx: usize) -> (String, usize, usize) {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut idx = start_quote_idx + 1;
    let mut newlines = 0usize;
    let mut escaped = false;

    while idx < len {
        let b = bytes[idx];
        if b == b'\n' {
            newlines += 1;
        }
        if escaped {
            escaped = false;
            idx += 1;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            idx += 1;
            continue;
        }
        if b == b'"' {
            let slice = &raw[start_quote_idx..=idx];
            let decoded = serde_json::from_str::<String>(slice)
                .unwrap_or_else(|_| raw[start_quote_idx + 1..idx].to_string());
            return (decoded, idx + 1, newlines);
        }
        idx += 1;
    }

    let fallback = raw[start_quote_idx.saturating_add(1)..].to_string();
    (fallback, len, newlines)
}

/// Resolves companion files for quick navigation (Angular `.ts/.html/.css/.scss/.spec.ts`,
/// NestJS `*.controller.ts/*.service.ts/*.module.ts`, React/Vue companions).
pub fn find_linked_files(file_path: &Path) -> Vec<String> {
    let Some(parent) = file_path.parent() else {
        return Vec::new();
    };
    let Some(file_name) = file_path.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };

    let mut candidates = BTreeSet::new();

    // 1. NestJS companion group: <stem>.controller.ts <-> <stem>.service.ts <-> <stem>.module.ts
    const NEST_SUFFIXES: &[&str] = &[
        ".controller.ts",
        ".controller.spec.ts",
        ".service.ts",
        ".service.spec.ts",
        ".module.ts",
        ".dto.ts",
    ];
    for suffix in NEST_SUFFIXES {
        if let Some(stem) = file_name.strip_suffix(suffix) {
            for target_suffix in NEST_SUFFIXES {
                candidates.insert(format!("{stem}{target_suffix}"));
            }
            candidates.insert(format!("create-{stem}.dto.ts"));
        }
    }
    if let Some(rest) = file_name.strip_prefix("create-")
        && let Some(stem) = rest.strip_suffix(".dto.ts")
    {
        for target_suffix in NEST_SUFFIXES {
            candidates.insert(format!("{stem}{target_suffix}"));
        }
    }

    // 2. Angular component / directive / pipe / guard / plain quad: .ts <-> .html <-> .css <-> .scss <-> .spec.ts
    const ANGULAR_EXTS: &[&str] = &[".spec.ts", ".ts", ".html", ".css", ".scss", ".less"];
    for ext in ANGULAR_EXTS {
        if let Some(base) = file_name.strip_suffix(ext) {
            for target_ext in ANGULAR_EXTS {
                candidates.insert(format!("{base}{target_ext}"));
            }
            break;
        }
    }

    // 3. React & Vue companions
    const REACT_EXTS: &[&str] = &[".test.tsx", ".spec.tsx", ".tsx", ".module.css", ".css"];
    for ext in REACT_EXTS {
        if let Some(base) = file_name.strip_suffix(ext) {
            for target_ext in REACT_EXTS {
                candidates.insert(format!("{base}{target_ext}"));
            }
            break;
        }
    }
    if let Some(base) = file_name.strip_suffix(".vue") {
        candidates.insert(format!("{base}.spec.ts"));
        candidates.insert(format!("{base}.test.ts"));
    } else if let Some(base) = file_name
        .strip_suffix(".spec.ts")
        .or_else(|| file_name.strip_suffix(".test.ts"))
    {
        candidates.insert(format!("{base}.vue"));
    }

    let mut linked = Vec::new();
    for candidate_name in candidates {
        if candidate_name == file_name {
            continue;
        }
        let candidate_path = parent.join(&candidate_name);
        if candidate_path.is_file() {
            linked.push(candidate_path.to_string_lossy().into_owned());
        }
    }
    linked.sort();
    linked.dedup();
    linked
}
