use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{
    atomic_write_bytes, atomic_write_json, read_json_optional, resolve_confined_relative_path,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const RUN_CONFIGS_FILE_NAME: &str = "run_configs.json";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum PackageManagerKind {
    Pnpm,
    Npm,
    Yarn,
    Bun,
}

impl PackageManagerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm",
            Self::Npm => "npm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }

    pub fn run_script_command(self, script_name: &str) -> String {
        match self {
            Self::Pnpm => format!("pnpm run {script_name}"),
            Self::Npm => format!("npm run {script_name}"),
            Self::Yarn => format!("yarn run {script_name}"),
            Self::Bun => format!("bun run {script_name}"),
        }
    }

    pub fn install_command(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm install",
            Self::Npm => "npm install",
            Self::Yarn => "yarn install",
            Self::Bun => "bun install",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum FrameworkKind {
    Angular,
    NestJs,
    Vue,
    React,
    Tauri,
    RustCargo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PackageScript {
    pub name: String,
    pub command: String,
    pub line_number: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePackageInfo {
    pub name: String,
    pub version: String,
    pub manifest_path: String,
    pub rel_dir: String,
    pub scripts: Vec<PackageScript>,
    pub dependencies: Vec<String>,
    pub dev_dependencies: Vec<String>,
    pub frameworks: Vec<FrameworkKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePackagesReport {
    pub package_manager: PackageManagerKind,
    pub is_monorepo: bool,
    pub workspace_globs: Vec<String>,
    pub packages: Vec<WorkspacePackageInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunConfigKind {
    NpmScript,
    NodeTsx,
    Cargo,
    Compound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunConfiguration {
    pub id: String,
    pub name: String,
    pub kind: RunConfigKind,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_manager: Option<PackageManagerKind>,
    #[serde(default)]
    pub compound_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameworkGeneratorKind {
    AngularComponent,
    AngularService,
    AngularDirective,
    AngularPipe,
    AngularGuard,
    NestModule,
    NestController,
    NestService,
    NestDto,
    VueComponent,
    VueComposable,
    VuePiniaStore,
    ReactComponent,
    ReactHook,
    ReactContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedFile {
    pub rel_path: String,
    pub content: String,
}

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

/// Loads saved run configurations from `path` (typically `run_configs.json`).
pub fn load_run_configurations(path: &Path) -> DcResult<Vec<RunConfiguration>> {
    let loaded: Option<Vec<RunConfiguration>> = read_json_optional(path)?;
    Ok(loaded.unwrap_or_default())
}

/// Atomically persists run configurations to `path` (typically `run_configs.json`).
pub fn save_run_configurations(path: &Path, configs: &[RunConfiguration]) -> DcResult<()> {
    atomic_write_json(path, &configs)
}

/// Generates clean framework scaffold files for Angular 22, NestJS, Vue 3, or React.
pub fn generate_framework_files(
    kind: FrameworkGeneratorKind,
    name: &str,
    target_dir: &str,
) -> DcResult<Vec<GeneratedFile>> {
    let words = split_identifier_words(name);
    if words.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Artifact name must contain at least one ASCII letter or digit",
        ));
    }

    let clean_dir = sanitize_target_dir(target_dir)?;
    let kebab = words.join("-");
    let pascal = words
        .iter()
        .map(|w| capitalize_word(w.as_str()))
        .collect::<Vec<String>>()
        .join("");
    let camel = to_camel_case(&words);

    let join_rel = |file_name: String| -> String {
        if clean_dir.is_empty() {
            file_name
        } else {
            format!("{clean_dir}/{file_name}")
        }
    };

    let files = match kind {
        FrameworkGeneratorKind::AngularComponent => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.component.ts")),
                content: format!(
                    concat!(
                        "import {{ Component, computed, input, output, signal }} from '@angular/core';\n",
                        "\n",
                        "@Component({{\n",
                        "  selector: 'dc-{kebab}',\n",
                        "  template: `\n",
                        "    <section class=\"dc-{kebab}\" [attr.aria-label]=\"title()\">\n",
                        "      <header class=\"dc-{kebab}-header\">\n",
                        "        <h2 class=\"dc-{kebab}-title\">{{{{ title() }}}}</h2>\n",
                        "        <button type=\"button\" class=\"dc-{kebab}-btn\" (click)=\"onAction()\">\n",
                        "          Count: {{{{ countLabel() }}}}\n",
                        "        </button>\n",
                        "      </header>\n",
                        "    </section>\n",
                        "  `,\n",
                        "  styles: `\n",
                        "    :host {{\n",
                        "      display: block;\n",
                        "    }}\n",
                        "\n",
                        "    .dc-{kebab} {{\n",
                        "      padding: 12px;\n",
                        "      border-radius: var(--dc-radius-md);\n",
                        "      border: 1px solid var(--dc-border);\n",
                        "      background: var(--dc-bg-surface);\n",
                        "      color: var(--dc-text);\n",
                        "    }}\n",
                        "\n",
                        "    .dc-{kebab}-btn {{\n",
                        "      padding: 4px 10px;\n",
                        "      border-radius: var(--dc-radius-sm);\n",
                        "      border: 1px solid var(--dc-border);\n",
                        "      background: var(--dc-bg-surface-alt);\n",
                        "      color: var(--dc-text);\n",
                        "      cursor: pointer;\n",
                        "    }}\n",
                        "  `,\n",
                        "}})\n",
                        "export class {pascal}Component {{\n",
                        "  readonly title = input<string>('{pascal}');\n",
                        "  readonly activated = output<number>();\n",
                        "\n",
                        "  readonly count = signal<number>(0);\n",
                        "  readonly countLabel = computed(() => `${{this.count()}}`);\n",
                        "\n",
                        "  onAction(): void {{\n",
                        "    this.count.update((value) => value + 1);\n",
                        "    this.activated.emit(this.count());\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.component.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ describe, expect, it }} from 'vitest';\n",
                        "import {{ {pascal}Component }} from './{kebab}.component';\n",
                        "\n",
                        "describe('{pascal}Component', () => {{\n",
                        "  it('increments count signal on action', () => {{\n",
                        "    const component = new {pascal}Component();\n",
                        "    expect(component.count()).toBe(0);\n",
                        "    component.onAction();\n",
                        "    expect(component.count()).toBe(1);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::AngularService => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.ts")),
                content: format!(
                    concat!(
                        "import {{ Injectable, computed, signal }} from '@angular/core';\n",
                        "\n",
                        "export interface {pascal}Item {{\n",
                        "  readonly id: string;\n",
                        "  readonly label: string;\n",
                        "}}\n",
                        "\n",
                        "@Injectable({{ providedIn: 'root' }})\n",
                        "export class {pascal}Service {{\n",
                        "  private readonly itemsState = signal<readonly {pascal}Item[]>([]);\n",
                        "\n",
                        "  readonly items = this.itemsState.asReadonly();\n",
                        "  readonly count = computed(() => this.itemsState().length);\n",
                        "\n",
                        "  add(item: {pascal}Item): void {{\n",
                        "    this.itemsState.update((current) => [...current, item]);\n",
                        "  }}\n",
                        "\n",
                        "  clear(): void {{\n",
                        "    this.itemsState.set([]);\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ describe, expect, it }} from 'vitest';\n",
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "\n",
                        "describe('{pascal}Service', () => {{\n",
                        "  it('manages signal items cleanly', () => {{\n",
                        "    const service = new {pascal}Service();\n",
                        "    service.add({{ id: '1', label: 'First' }});\n",
                        "    expect(service.count()).toBe(1);\n",
                        "    service.clear();\n",
                        "    expect(service.count()).toBe(0);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::AngularDirective => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.directive.ts")),
            content: format!(
                concat!(
                    "import {{ Directive, input, signal }} from '@angular/core';\n",
                    "\n",
                    "@Directive({{\n",
                    "  selector: '[dc{pascal}]',\n",
                    "  host: {{\n",
                    "    '[attr.data-dc-{kebab}]': 'active()',\n",
                    "    '(mouseenter)': 'active.set(true)',\n",
                    "    '(mouseleave)': 'active.set(false)',\n",
                    "  }},\n",
                    "}})\n",
                    "export class {pascal}Directive {{\n",
                    "  readonly dc{pascal} = input<string>('');\n",
                    "  readonly active = signal<boolean>(false);\n",
                    "}}\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::AngularPipe => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.pipe.ts")),
            content: format!(
                concat!(
                    "import {{ Pipe, PipeTransform }} from '@angular/core';\n",
                    "\n",
                    "@Pipe({{\n",
                    "  name: '{camel}',\n",
                    "}})\n",
                    "export class {pascal}Pipe implements PipeTransform {{\n",
                    "  transform(value: string | null | undefined): string {{\n",
                    "    return (value ?? '').trim();\n",
                    "  }}\n",
                    "}}\n",
                ),
                camel = camel,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::AngularGuard => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.guard.ts")),
            content: format!(
                concat!(
                    "import {{ CanActivateFn }} from '@angular/router';\n",
                    "\n",
                    "export const {camel}Guard: CanActivateFn = (_route, _state) => {{\n",
                    "  return true;\n",
                    "}};\n",
                ),
                camel = camel
            ),
        }],
        FrameworkGeneratorKind::NestModule => vec![GeneratedFile {
            rel_path: join_rel(format!("{kebab}.module.ts")),
            content: format!(
                concat!(
                    "import {{ Module }} from '@nestjs/common';\n",
                    "import {{ {pascal}Controller }} from './{kebab}.controller';\n",
                    "import {{ {pascal}Service }} from './{kebab}.service';\n",
                    "\n",
                    "@Module({{\n",
                    "  controllers: [{pascal}Controller],\n",
                    "  providers: [{pascal}Service],\n",
                    "  exports: [{pascal}Service],\n",
                    "}})\n",
                    "export class {pascal}Module {{}}\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::NestController => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.controller.ts")),
                content: format!(
                    concat!(
                        "import {{ Body, Controller, Get, Post }} from '@nestjs/common';\n",
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "import {{ Create{pascal}Dto }} from './create-{kebab}.dto';\n",
                        "\n",
                        "@Controller('{kebab}')\n",
                        "export class {pascal}Controller {{\n",
                        "  constructor(private readonly {camel}Service: {pascal}Service) {{}}\n",
                        "\n",
                        "  @Get()\n",
                        "  findAll() {{\n",
                        "    return this.{camel}Service.findAll();\n",
                        "  }}\n",
                        "\n",
                        "  @Post()\n",
                        "  create(@Body() dto: Create{pascal}Dto) {{\n",
                        "    return this.{camel}Service.create(dto);\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    camel = camel,
                    kebab = kebab,
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.controller.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ {pascal}Controller }} from './{kebab}.controller';\n",
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "\n",
                        "describe('{pascal}Controller', () => {{\n",
                        "  it('delegates findAll to service', () => {{\n",
                        "    const service = new {pascal}Service();\n",
                        "    const controller = new {pascal}Controller(service);\n",
                        "    expect(controller.findAll()).toEqual([]);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::NestService => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.ts")),
                content: format!(
                    concat!(
                        "import {{ Injectable }} from '@nestjs/common';\n",
                        "import {{ Create{pascal}Dto }} from './create-{kebab}.dto';\n",
                        "\n",
                        "export interface {pascal}Record {{\n",
                        "  readonly id: string;\n",
                        "  readonly name: string;\n",
                        "}}\n",
                        "\n",
                        "@Injectable()\n",
                        "export class {pascal}Service {{\n",
                        "  private readonly records: {pascal}Record[] = [];\n",
                        "\n",
                        "  findAll(): readonly {pascal}Record[] {{\n",
                        "    return this.records;\n",
                        "  }}\n",
                        "\n",
                        "  create(dto: Create{pascal}Dto): {pascal}Record {{\n",
                        "    const created: {pascal}Record = {{\n",
                        "      id: String(this.records.length + 1),\n",
                        "      name: dto.name,\n",
                        "    }};\n",
                        "    this.records.push(created);\n",
                        "    return created;\n",
                        "  }}\n",
                        "}}\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{kebab}.service.spec.ts")),
                content: format!(
                    concat!(
                        "import {{ {pascal}Service }} from './{kebab}.service';\n",
                        "\n",
                        "describe('{pascal}Service', () => {{\n",
                        "  it('creates and lists records', () => {{\n",
                        "    const service = new {pascal}Service();\n",
                        "    service.create({{ name: 'Sample' }});\n",
                        "    expect(service.findAll()).toHaveLength(1);\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    kebab = kebab,
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::NestDto => vec![GeneratedFile {
            rel_path: join_rel(format!("create-{kebab}.dto.ts")),
            content: format!(
                concat!(
                    "export class Create{pascal}Dto {{\n",
                    "  readonly name!: string;\n",
                    "  readonly description?: string;\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::VueComponent => vec![GeneratedFile {
            rel_path: join_rel(format!("{pascal}.vue")),
            content: format!(
                concat!(
                    "<script setup lang=\"ts\">\n",
                    "import {{ computed, ref }} from 'vue';\n",
                    "\n",
                    "const props = withDefaults(\n",
                    "  defineProps<{{ title?: string }}>(),\n",
                    "  {{ title: '{pascal}' }},\n",
                    ");\n",
                    "\n",
                    "const emit = defineEmits<{{ (event: 'activated', count: number): void }}>();\n",
                    "\n",
                    "const count = ref(0);\n",
                    "const label = computed(() => `${{props.title}} (${{count.value}})`);\n",
                    "\n",
                    "function handleClick(): void {{\n",
                    "  count.value += 1;\n",
                    "  emit('activated', count.value);\n",
                    "}}\n",
                    "</script>\n",
                    "\n",
                    "<template>\n",
                    "  <section class=\"{kebab}\">\n",
                    "    <h2>{{{{ label }}}}</h2>\n",
                    "    <button type=\"button\" @click=\"handleClick\">Increment</button>\n",
                    "  </section>\n",
                    "</template>\n",
                    "\n",
                    "<style scoped>\n",
                    ".{kebab} {{\n",
                    "  display: flex;\n",
                    "  flex-direction: column;\n",
                    "  gap: 8px;\n",
                    "}}\n",
                    "</style>\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::VueComposable => vec![GeneratedFile {
            rel_path: join_rel(format!("use{pascal}.ts")),
            content: format!(
                concat!(
                    "import {{ computed, ref }} from 'vue';\n",
                    "\n",
                    "export function use{pascal}(initialValue = 0) {{\n",
                    "  const value = ref(initialValue);\n",
                    "  const isPositive = computed(() => value.value > 0);\n",
                    "\n",
                    "  function increment(): void {{\n",
                    "    value.value += 1;\n",
                    "  }}\n",
                    "\n",
                    "  function reset(): void {{\n",
                    "    value.value = initialValue;\n",
                    "  }}\n",
                    "\n",
                    "  return {{ value, isPositive, increment, reset }};\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::VuePiniaStore => vec![GeneratedFile {
            rel_path: join_rel(format!("{camel}.store.ts")),
            content: format!(
                concat!(
                    "import {{ defineStore }} from 'pinia';\n",
                    "import {{ computed, ref }} from 'vue';\n",
                    "\n",
                    "export const use{pascal}Store = defineStore('{kebab}', () => {{\n",
                    "  const items = ref<string[]>([]);\n",
                    "  const count = computed(() => items.value.length);\n",
                    "\n",
                    "  function add(item: string): void {{\n",
                    "    items.value = [...items.value, item];\n",
                    "  }}\n",
                    "\n",
                    "  function clear(): void {{\n",
                    "    items.value = [];\n",
                    "  }}\n",
                    "\n",
                    "  return {{ items, count, add, clear }};\n",
                    "}});\n",
                ),
                kebab = kebab,
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::ReactComponent => vec![
            GeneratedFile {
                rel_path: join_rel(format!("{pascal}.tsx")),
                content: format!(
                    concat!(
                        "import {{ useState }} from 'react';\n",
                        "\n",
                        "export interface {pascal}Props {{\n",
                        "  readonly title?: string;\n",
                        "  readonly onActivated?: (count: number) => void;\n",
                        "}}\n",
                        "\n",
                        "export function {pascal}({{ title = '{pascal}', onActivated }}: {pascal}Props) {{\n",
                        "  const [count, setCount] = useState(0);\n",
                        "\n",
                        "  const handleClick = () => {{\n",
                        "    const next = count + 1;\n",
                        "    setCount(next);\n",
                        "    onActivated?.(next);\n",
                        "  }};\n",
                        "\n",
                        "  return (\n",
                        "    <section aria-label={{title}}>\n",
                        "      <h2>{{title}}</h2>\n",
                        "      <button type=\"button\" onClick={{handleClick}}>\n",
                        "        Count: {{count}}\n",
                        "      </button>\n",
                        "    </section>\n",
                        "  );\n",
                        "}}\n",
                    ),
                    pascal = pascal
                ),
            },
            GeneratedFile {
                rel_path: join_rel(format!("{pascal}.test.tsx")),
                content: format!(
                    concat!(
                        "import {{ describe, expect, it }} from 'vitest';\n",
                        "import {{ {pascal} }} from './{pascal}';\n",
                        "\n",
                        "describe('{pascal}', () => {{\n",
                        "  it('exports a React function component', () => {{\n",
                        "    expect(typeof {pascal}).toBe('function');\n",
                        "  }});\n",
                        "}});\n",
                    ),
                    pascal = pascal
                ),
            },
        ],
        FrameworkGeneratorKind::ReactHook => vec![GeneratedFile {
            rel_path: join_rel(format!("use{pascal}.ts")),
            content: format!(
                concat!(
                    "import {{ useCallback, useState }} from 'react';\n",
                    "\n",
                    "export function use{pascal}(initialValue = 0) {{\n",
                    "  const [value, setValue] = useState(initialValue);\n",
                    "\n",
                    "  const increment = useCallback(() => {{\n",
                    "    setValue((prev) => prev + 1);\n",
                    "  }}, []);\n",
                    "\n",
                    "  const reset = useCallback(() => {{\n",
                    "    setValue(initialValue);\n",
                    "  }}, [initialValue]);\n",
                    "\n",
                    "  return {{ value, increment, reset }};\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
        FrameworkGeneratorKind::ReactContext => vec![GeneratedFile {
            rel_path: join_rel(format!("{pascal}Context.tsx")),
            content: format!(
                concat!(
                    "import {{ createContext, useContext, useMemo, useState, type ReactNode }} from 'react';\n",
                    "\n",
                    "export interface {pascal}ContextValue {{\n",
                    "  readonly value: string;\n",
                    "  readonly setValue: (next: string) => void;\n",
                    "}}\n",
                    "\n",
                    "const {pascal}Context = createContext<{pascal}ContextValue | null>(null);\n",
                    "\n",
                    "export function {pascal}Provider({{ children }}: {{ readonly children: ReactNode }}) {{\n",
                    "  const [value, setValue] = useState('');\n",
                    "  const contextValue = useMemo(() => ({{ value, setValue }}), [value]);\n",
                    "  return (\n",
                    "    <{pascal}Context.Provider value={{contextValue}}>\n",
                    "      {{children}}\n",
                    "    </{pascal}Context.Provider>\n",
                    "  );\n",
                    "}}\n",
                    "\n",
                    "export function use{pascal}Context(): {pascal}ContextValue {{\n",
                    "  const ctx = useContext({pascal}Context);\n",
                    "  if (!ctx) {{\n",
                    "    throw new Error('use{pascal}Context must be used inside {pascal}Provider');\n",
                    "  }}\n",
                    "  return ctx;\n",
                    "}}\n",
                ),
                pascal = pascal
            ),
        }],
    };

    Ok(files)
}

/// Writes generated files atomically inside `workspace_root`, rejecting path traversal and existing files.
pub fn write_generated_files(
    workspace_root: &Path,
    files: &[GeneratedFile],
) -> DcResult<Vec<String>> {
    let mut written = Vec::with_capacity(files.len());
    for file in files {
        let rel = sanitize_rel_file_path(&file.rel_path)?;
        let full_path = resolve_confined_relative_path(workspace_root, &rel)?;
        if std::fs::symlink_metadata(&full_path).is_ok() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Target file already exists",
                &full_path,
            ));
        }
        atomic_write_bytes(&full_path, file.content.as_bytes())?;
        written.push(full_path.to_string_lossy().into_owned());
    }
    Ok(written)
}

fn has_drive_prefix(raw: &str) -> bool {
    let b = raw.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn sanitize_target_dir(target_dir: &str) -> DcResult<String> {
    let trimmed = target_dir.trim();
    if trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_drive_prefix(trimmed)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target directory must be a relative workspace path without drive prefixes",
        ));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut parts = Vec::new();
    for segment in normalized.split('/') {
        let seg = segment.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || has_drive_prefix(seg) {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Target directory must not contain '..' traversal or drive segments",
            ));
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

fn sanitize_rel_file_path(rel_path: &str) -> DcResult<PathBuf> {
    let trimmed = rel_path.trim();
    if trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_drive_prefix(trimmed)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Generated file path must be relative and must not contain drive prefixes",
        ));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut out = PathBuf::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." || has_drive_prefix(segment) {
            return Err(DcError::new(
                DcErrorCode::InvalidPath,
                "Generated file path must not contain '..' or drive prefixes",
            ));
        }
        out.push(segment);
    }
    if out.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Generated file path cannot be empty",
        ));
    }
    Ok(out)
}

fn split_identifier_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_was_lower = false;

    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && prev_was_lower && !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            current.push(ch.to_ascii_lowercase());
            prev_was_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
            prev_was_lower = false;
        }
    }
    if !current.is_empty() {
        words.push(current);
    }

    words
}

fn capitalize_word(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(word.len());
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

fn to_camel_case(words: &[String]) -> String {
    let mut out = String::new();
    for (idx, word) in words.iter().enumerate() {
        if idx == 0 {
            out.push_str(word);
        } else {
            out.push_str(&capitalize_word(word));
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn detects_package_managers_from_lockfiles_and_manifest_field() {
        let pnpm_dir = TempDir::new().expect("pnpm temp dir");
        fs::write(
            pnpm_dir.path().join("pnpm-lock.yaml"),
            "lockfileVersion: '9.0'\n",
        )
        .expect("write pnpm lock");
        assert_eq!(
            detect_package_manager(pnpm_dir.path()),
            PackageManagerKind::Pnpm
        );

        let npm_dir = TempDir::new().expect("npm temp dir");
        fs::write(npm_dir.path().join("package-lock.json"), "{}").expect("write npm lock");
        assert_eq!(
            detect_package_manager(npm_dir.path()),
            PackageManagerKind::Npm
        );

        let yarn_dir = TempDir::new().expect("yarn temp dir");
        fs::write(yarn_dir.path().join("yarn.lock"), "# yarn").expect("write yarn lock");
        assert_eq!(
            detect_package_manager(yarn_dir.path()),
            PackageManagerKind::Yarn
        );

        let bun_dir = TempDir::new().expect("bun temp dir");
        fs::write(bun_dir.path().join("bun.lock"), "{}").expect("write bun lock");
        assert_eq!(
            detect_package_manager(bun_dir.path()),
            PackageManagerKind::Bun
        );

        let field_dir = TempDir::new().expect("packageManager field dir");
        fs::write(
            field_dir.path().join("package.json"),
            r#"{"name":"demo","packageManager":"pnpm@10.28.0"}"#,
        )
        .expect("write package.json");
        assert_eq!(
            detect_package_manager(field_dir.path()),
            PackageManagerKind::Pnpm
        );
    }

    #[test]
    fn scans_pnpm_monorepo_detects_frameworks_and_extracts_exact_script_line_numbers() {
        let root = TempDir::new().expect("workspace temp dir");
        fs::write(
            root.path().join("pnpm-workspace.yaml"),
            "packages:\n  - 'apps/*'\n  - \"packages/*\"\n",
        )
        .expect("write pnpm-workspace.yaml");
        fs::write(
            root.path().join("package.json"),
            "{\n\
  \"name\": \"dev-commander\",\n\
  \"version\": \"0.1.0\",\n\
  \"scripts\": {\n\
    \"start\": \"pnpm --filter web start\",\n\
    \"build\": \"pnpm -r build\",\n\
    \"check\": \"pnpm lint && pnpm test\"\n\
  },\n\
  \"dependencies\": {\n\
    \"start\": \"1.0.0\"\n\
  }\n\
}\n",
        )
        .expect("write root package.json");

        // Angular app
        let ng_dir = root.path().join("apps").join("angular-app");
        fs::create_dir_all(&ng_dir).expect("create angular dir");
        fs::write(
            ng_dir.join("package.json"),
            r#"{"name":"@ws/angular-app","version":"1.0.0","dependencies":{"@angular/core":"^22.0.0"},"scripts":{"dev":"ng serve"}}"#,
        )
        .expect("write angular package.json");

        // NestJS API
        let nest_dir = root.path().join("apps").join("nest-api");
        fs::create_dir_all(&nest_dir).expect("create nest dir");
        fs::write(
            nest_dir.join("package.json"),
            r#"{"name":"@ws/nest-api","version":"1.0.0","dependencies":{"@nestjs/core":"^11.0.0"}}"#,
        )
        .expect("write nest package.json");

        // Vue app
        let vue_dir = root.path().join("packages").join("vue-widget");
        fs::create_dir_all(&vue_dir).expect("create vue dir");
        fs::write(
            vue_dir.join("package.json"),
            r#"{"name":"@ws/vue-widget","version":"1.0.0","dependencies":{"vue":"^3.5.0"}}"#,
        )
        .expect("write vue package.json");

        // React app
        let react_dir = root.path().join("packages").join("react-ui");
        fs::create_dir_all(&react_dir).expect("create react dir");
        fs::write(
            react_dir.join("package.json"),
            r#"{"name":"@ws/react-ui","version":"1.0.0","dependencies":{"react":"^19.0.0"}}"#,
        )
        .expect("write react package.json");

        // Ignored node_modules package must be skipped
        let ignored = root.path().join("node_modules").join("fake-pkg");
        fs::create_dir_all(&ignored).expect("create node_modules");
        fs::write(ignored.join("package.json"), r#"{"name":"should-skip"}"#)
            .expect("write skipped package.json");

        let report = scan_workspace_packages(root.path()).expect("scan workspace");
        assert_eq!(report.package_manager, PackageManagerKind::Pnpm);
        assert!(report.is_monorepo);
        assert_eq!(report.workspace_globs, vec!["apps/*", "packages/*"]);
        assert_eq!(report.packages.len(), 5);

        let root_pkg = &report.packages[0];
        assert_eq!(root_pkg.rel_dir, ".");
        assert_eq!(root_pkg.scripts.len(), 3);
        assert_eq!(root_pkg.scripts[0].name, "start");
        assert_eq!(root_pkg.scripts[0].line_number, 5);
        assert_eq!(root_pkg.scripts[1].name, "build");
        assert_eq!(root_pkg.scripts[1].line_number, 6);
        assert_eq!(root_pkg.scripts[2].name, "check");
        assert_eq!(root_pkg.scripts[2].line_number, 7);

        let find_pkg = |rel: &str| {
            report
                .packages
                .iter()
                .find(|p| p.rel_dir == rel)
                .expect("find package")
        };
        assert!(
            find_pkg("apps/angular-app")
                .frameworks
                .contains(&FrameworkKind::Angular)
        );
        assert!(
            find_pkg("apps/nest-api")
                .frameworks
                .contains(&FrameworkKind::NestJs)
        );
        assert!(
            find_pkg("packages/vue-widget")
                .frameworks
                .contains(&FrameworkKind::Vue)
        );
        assert!(
            find_pkg("packages/react-ui")
                .frameworks
                .contains(&FrameworkKind::React)
        );
    }

    #[test]
    fn persists_and_loads_run_configurations_atomically() {
        let dir = TempDir::new().expect("temp dir");
        let cfg_path = dir.path().join(RUN_CONFIGS_FILE_NAME);

        let initial = load_run_configurations(&cfg_path).expect("load missing");
        assert!(initial.is_empty());

        let configs = vec![
            RunConfiguration {
                id: "run-web".to_string(),
                name: "IDE Dev".to_string(),
                kind: RunConfigKind::NpmScript,
                command: "start".to_string(),
                args: vec!["--port".to_string(), "1460".to_string()],
                cwd: ".".to_string(),
                package_manager: Some(PackageManagerKind::Pnpm),
                compound_ids: vec![],
            },
            RunConfiguration {
                id: "run-stack".to_string(),
                name: "Full Stack".to_string(),
                kind: RunConfigKind::Compound,
                command: String::new(),
                args: vec![],
                cwd: ".".to_string(),
                package_manager: None,
                compound_ids: vec!["run-web".to_string()],
            },
        ];

        save_run_configurations(&cfg_path, &configs).expect("save configs");
        let loaded = load_run_configurations(&cfg_path).expect("load configs");
        assert_eq!(loaded, configs);
    }

    #[test]
    fn generates_angular_nest_vue_and_react_files_cleanly() {
        let ng = generate_framework_files(
            FrameworkGeneratorKind::AngularComponent,
            "UserProfile",
            "apps/ide/src/app/users",
        )
        .expect("generate angular component");
        assert_eq!(ng.len(), 2);
        assert_eq!(
            ng[0].rel_path,
            "apps/ide/src/app/users/user-profile.component.ts"
        );
        assert!(!ng[0].content.contains("standalone: true"));
        assert!(!ng[0].content.contains("ChangeDetectionStrategy"));
        assert!(ng[0].content.contains("signal<number>"));
        assert!(ng[0].content.contains("selector: 'dc-user-profile'"));

        let nest = generate_framework_files(
            FrameworkGeneratorKind::NestController,
            "billing-item",
            "apps/api/src/billing",
        )
        .expect("generate nest controller");
        assert_eq!(
            nest[0].rel_path,
            "apps/api/src/billing/billing-item.controller.ts"
        );
        assert!(nest[0].content.contains("@Controller('billing-item')"));

        let vue = generate_framework_files(
            FrameworkGeneratorKind::VueComponent,
            "status-badge",
            "packages/ui/src",
        )
        .expect("generate vue component");
        assert_eq!(vue[0].rel_path, "packages/ui/src/StatusBadge.vue");
        assert!(vue[0].content.contains("<script setup lang=\"ts\">"));

        let react = generate_framework_files(
            FrameworkGeneratorKind::ReactComponent,
            "data_card",
            "packages/web/src",
        )
        .expect("generate react component");
        assert_eq!(react[0].rel_path, "packages/web/src/DataCard.tsx");
        assert!(react[0].content.contains("export function DataCard"));

        let invalid = generate_framework_files(FrameworkGeneratorKind::ReactHook, "   ", "src");
        assert!(invalid.is_err());

        let traversal = generate_framework_files(
            FrameworkGeneratorKind::VueComposable,
            "counter",
            "../outside",
        );
        assert!(traversal.is_err());
    }

    #[test]
    fn finds_linked_files_for_angular_and_nestjs() {
        let dir = TempDir::new().expect("linked files dir");

        // Angular component quad
        let ng_ts = dir.path().join("hero-card.component.ts");
        let ng_html = dir.path().join("hero-card.component.html");
        let ng_css = dir.path().join("hero-card.component.css");
        let ng_spec = dir.path().join("hero-card.component.spec.ts");
        fs::write(&ng_ts, "").expect("write ts");
        fs::write(&ng_html, "").expect("write html");
        fs::write(&ng_css, "").expect("write css");
        fs::write(&ng_spec, "").expect("write spec");

        let ng_linked = find_linked_files(&ng_ts);
        assert_eq!(ng_linked.len(), 3);
        assert!(
            ng_linked
                .iter()
                .any(|p| p.ends_with("hero-card.component.html"))
        );
        assert!(
            ng_linked
                .iter()
                .any(|p| p.ends_with("hero-card.component.css"))
        );
        assert!(
            ng_linked
                .iter()
                .any(|p| p.ends_with("hero-card.component.spec.ts"))
        );

        // NestJS controller <-> service <-> module
        let nest_ctrl = dir.path().join("orders.controller.ts");
        let nest_svc = dir.path().join("orders.service.ts");
        let nest_mod = dir.path().join("orders.module.ts");
        fs::write(&nest_ctrl, "").expect("write ctrl");
        fs::write(&nest_svc, "").expect("write svc");
        fs::write(&nest_mod, "").expect("write mod");

        let nest_linked = find_linked_files(&nest_ctrl);
        assert_eq!(nest_linked.len(), 2);
        assert!(nest_linked.iter().any(|p| p.ends_with("orders.service.ts")));
        assert!(nest_linked.iter().any(|p| p.ends_with("orders.module.ts")));
    }

    #[test]
    fn writes_generated_files_atomically_and_refuses_overwrite() {
        let dir = TempDir::new().expect("write gen dir");
        let files =
            generate_framework_files(FrameworkGeneratorKind::AngularPipe, "trimText", "src/pipes")
                .expect("generate pipe");
        let written = write_generated_files(dir.path(), &files).expect("write files");
        assert_eq!(written.len(), 1);
        assert!(dir.path().join("src/pipes/trim-text.pipe.ts").is_file());

        let duplicate = write_generated_files(dir.path(), &files);
        assert!(duplicate.is_err());

        let drive_err = write_generated_files(
            dir.path(),
            &[GeneratedFile {
                rel_path: "C:\\Windows\\evil.ts".to_string(),
                content: "export {};".to_string(),
            }],
        );
        assert!(drive_err.is_err());
    }
}
