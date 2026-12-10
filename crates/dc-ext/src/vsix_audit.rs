//! Honest Open VSX `.vsix` compatibility auditor & declarative bridge (`crates/dc-ext`).
//!
//! Dev Commander deliberately does NOT embed a Node.js VS Code extension host.
//! This module inspects `.vsix` archives or extracted directories to report transparently:
//! 1. Which declarative contributions ARE adopted (themes, icon themes, grammars, languages,
//!    snippets, keybindings).
//! 2. Which JS/TS runtime code entrypoints (`main`, `browser`, `.js`/`.cjs`/`.mjs` files,
//!    VS Code activation events) are NOT executed.

use crate::importer::strip_jsonc;
use crate::manifest_ext::VsixCompatibilityReport;
use crate::models::{
    EXTENSION_MANIFEST_FILE_NAME, ExtensionContributes, ExtensionEngines, ExtensionManifest,
    IconThemeContribution, LanguageContribution, SnippetContribution, ThemeContribution,
};
use dc_core::{DcError, DcErrorCode, DcResult, ThemeMode, atomic_write_json};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

/// Audits an already-extracted VSIX package directory (`<install_dir>/extension/package.json`).
pub fn audit_extracted_vsix_dir(
    package_id: &str,
    extracted_dir: &Path,
) -> DcResult<VsixCompatibilityReport> {
    let pkg_json_path = extracted_dir.join("extension").join("package.json");
    let raw_pkg = if pkg_json_path.is_file() {
        fs::read_to_string(&pkg_json_path).map_err(|err| DcError::from_io(err, &pkg_json_path))?
    } else {
        return Ok(VsixCompatibilityReport {
            package_id: package_id.to_string(),
            has_unexecuted_code: false,
            adopted_declarative: Vec::new(),
            ignored_code_parts: Vec::new(),
            summary: "No VS Code extension/package.json found in package directory.".to_string(),
        });
    };

    let mut js_file_count = 0usize;
    count_js_files_recursive(extracted_dir, 0, &mut js_file_count);
    audit_package_json_str(package_id, &raw_pkg, js_file_count)
}

/// Audits raw `.vsix` ZIP bytes in memory before extraction.
pub fn audit_vsix_archive_bytes(
    package_id: &str,
    vsix_bytes: &[u8],
) -> DcResult<VsixCompatibilityReport> {
    let cursor = Cursor::new(vsix_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VSIX/ZIP archive: {err}"),
        )
    })?;

    let mut package_json: Option<String> = None;
    let mut js_file_count = 0usize;

    for idx in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(idx) else {
            continue;
        };
        let name = entry.name().unwrap_or_default().replace('\\', "/");
        if name.eq_ignore_ascii_case("extension/package.json") {
            let mut buf = String::new();
            let _ = (&mut entry).take(1024 * 1024).read_to_string(&mut buf);
            package_json = Some(buf);
        } else if is_js_runtime_file(&name) {
            js_file_count += 1;
        }
    }

    let Some(raw_pkg) = package_json else {
        return Ok(VsixCompatibilityReport {
            package_id: package_id.to_string(),
            has_unexecuted_code: js_file_count > 0,
            adopted_declarative: Vec::new(),
            ignored_code_parts: if js_file_count > 0 {
                vec![format!(
                    "{js_file_count} JavaScript file(s) in archive will NOT be executed"
                )]
            } else {
                Vec::new()
            },
            summary: "VSIX archive does not contain extension/package.json.".to_string(),
        });
    };

    audit_package_json_str(package_id, &raw_pkg, js_file_count)
}

/// Inspects a parsed VS Code `package.json` string and classifies adopted declarative vs.
/// unexecuted JS/TS runtime parts honestly.
pub fn audit_package_json_str(
    package_id: &str,
    raw_package_json: &str,
    js_file_count: usize,
) -> DcResult<VsixCompatibilityReport> {
    let cleaned = strip_jsonc(raw_package_json);
    let parsed: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VSIX extension/package.json: {err}"),
        )
    })?;

    let mut adopted = Vec::new();
    let mut ignored = Vec::new();

    if let Some(contributes) = parsed.get("contributes").and_then(Value::as_object) {
        if let Some(arr) = contributes.get("themes").and_then(Value::as_array)
            && !arr.is_empty()
        {
            adopted.push(format!("Color Themes ({})", arr.len()));
        }
        if let Some(arr) = contributes.get("iconThemes").and_then(Value::as_array)
            && !arr.is_empty()
        {
            adopted.push(format!("Icon Themes ({})", arr.len()));
        }
        if let Some(arr) = contributes.get("grammars").and_then(Value::as_array)
            && !arr.is_empty()
        {
            adopted.push(format!("TextMate Grammars ({})", arr.len()));
        }
        if let Some(arr) = contributes.get("languages").and_then(Value::as_array)
            && !arr.is_empty()
        {
            adopted.push(format!("Language Definitions ({})", arr.len()));
        }
        if let Some(arr) = contributes.get("snippets").and_then(Value::as_array)
            && !arr.is_empty()
        {
            adopted.push(format!("Code Snippets ({})", arr.len()));
        }
        if let Some(arr) = contributes.get("keybindings").and_then(Value::as_array)
            && !arr.is_empty()
        {
            adopted.push(format!("Keybindings ({})", arr.len()));
        }
        if let Some(arr) = contributes.get("commands").and_then(Value::as_array)
            && !arr.is_empty()
            && has_code_entrypoint(&parsed)
        {
            ignored.push(format!(
                "JS-backed Commands ({}) require the VS Code Node API and are NOT executed",
                arr.len()
            ));
        }
        if let Some(arr) = contributes.get("views").and_then(Value::as_object)
            && !arr.is_empty()
            && has_code_entrypoint(&parsed)
        {
            ignored.push(format!(
                "JS-backed Views ({} container(s)) are NOT executed",
                arr.len()
            ));
        }
    }

    if let Some(main_entry) = parsed
        .get("main")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        ignored.push(format!(
            "Node.js entrypoint 'main': {main_entry} (not executed — Dev Commander uses WASM + open protocols)"
        ));
    }
    if let Some(browser_entry) = parsed
        .get("browser")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        ignored.push(format!(
            "Web worker entrypoint 'browser': {browser_entry} (not executed)"
        ));
    }
    if js_file_count > 0 {
        ignored.push(format!(
            "{js_file_count} bundled JS/CJS/MJS script file(s) will NOT be executed"
        ));
    }
    if let Some(act) = parsed.get("activationEvents").and_then(Value::as_array)
        && !act.is_empty()
        && has_code_entrypoint(&parsed)
    {
        ignored.push(format!(
            "{} VS Code activationEvent(s) ignored (no JS host)",
            act.len()
        ));
    }

    let has_unexecuted_code = !ignored.is_empty();
    let summary = match (adopted.is_empty(), has_unexecuted_code) {
        (false, false) => format!(
            "Purely declarative VSIX: all {} declarative contribution group(s) are adopted.",
            adopted.len()
        ),
        (false, true) => format!(
            "Partial declarative import: {} declarative group(s) adopted; JS/TS code is NOT executed.",
            adopted.len()
        ),
        (true, true) => {
            "Code-only VS Code extension: contains JS/TS code that is NOT executed by Dev Commander (use a WASM extension or open protocol LSP/DAP/MCP/ACP instead)."
                .to_string()
        }
        (true, false) => "No declarative contributions or executable code detected.".to_string(),
    };

    Ok(VsixCompatibilityReport {
        package_id: package_id.to_string(),
        has_unexecuted_code,
        adopted_declarative: adopted,
        ignored_code_parts: ignored,
        summary,
    })
}

/// Synthesizes a declarative `dc-extension.json` bridge inside `extracted_dir` from
/// `extension/package.json` so declarative Open VSX packages (themes, snippets, languages)
/// participate seamlessly in the unified extension registry.
pub fn write_declarative_bridge_for_vsix(
    package_id: &str,
    extracted_dir: &Path,
) -> DcResult<Option<ExtensionManifest>> {
    let pkg_path = extracted_dir.join("extension").join("package.json");
    if !pkg_path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&pkg_path).map_err(|err| DcError::from_io(err, &pkg_path))?;
    let parsed: Value = serde_json::from_str(&strip_jsonc(&raw)).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VSIX package.json: {err}"),
        )
    })?;

    let mut contributes = ExtensionContributes::default();
    if let Some(c) = parsed.get("contributes").and_then(Value::as_object) {
        if let Some(themes) = c.get("themes").and_then(Value::as_array) {
            for (idx, t) in themes.iter().enumerate() {
                let label = t
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("Imported Theme");
                let rel = t
                    .get("path")
                    .and_then(Value::as_str)
                    .map(|p| format!("extension/{}", p.trim_start_matches("./")));
                let ui_theme = t
                    .get("uiTheme")
                    .and_then(Value::as_str)
                    .unwrap_or("vs-dark");
                let mode = if ui_theme == "vs" {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                contributes.themes.push(ThemeContribution {
                    id: format!("vsix-theme-{idx}"),
                    label: label.to_string(),
                    mode,
                    path: rel,
                    tokens: BTreeMap::new(),
                    description: Some("Declarative theme imported from Open VSX VSIX".to_string()),
                });
            }
        }
        if let Some(icons) = c.get("iconThemes").and_then(Value::as_array) {
            for (idx, it) in icons.iter().enumerate() {
                if let Some(path) = it.get("path").and_then(Value::as_str) {
                    contributes.icon_themes.push(IconThemeContribution {
                        id: it
                            .get("id")
                            .and_then(Value::as_str)
                            .map(String::from)
                            .unwrap_or_else(|| format!("vsix-icons-{idx}")),
                        label: it
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("Imported Icons")
                            .to_string(),
                        path: format!("extension/{}", path.trim_start_matches("./")),
                        description: None,
                    });
                }
            }
        }
        if let Some(langs) = c.get("languages").and_then(Value::as_array) {
            for l in langs {
                if let Some(id) = l.get("id").and_then(Value::as_str) {
                    contributes.languages.push(LanguageContribution {
                        id: id.to_string(),
                        aliases: string_array(l.get("aliases")),
                        extensions: string_array(l.get("extensions")),
                        filenames: string_array(l.get("filenames")),
                        line_comment: None,
                        block_comment: None,
                        auto_closing_pairs: Vec::new(),
                        grammar_path: None,
                        grammar_format: Some("textmate".to_string()),
                    });
                }
            }
        }
        if let Some(snips) = c.get("snippets").and_then(Value::as_array) {
            for (idx, s) in snips.iter().enumerate() {
                if let Some(path) = s.get("path").and_then(Value::as_str) {
                    contributes.snippets.push(SnippetContribution {
                        id: format!("vsix-snippet-{idx}"),
                        language: s
                            .get("language")
                            .and_then(Value::as_str)
                            .unwrap_or("*")
                            .to_string(),
                        prefix: String::new(),
                        body: Vec::new(),
                        description: "Declarative snippet file from Open VSX VSIX".to_string(),
                        is_postfix: false,
                        reformat: false,
                        path: Some(format!("extension/{}", path.trim_start_matches("./"))),
                    });
                }
            }
        }
    }

    let normalized_id = package_id.to_ascii_lowercase().replace('_', "-");
    let publisher = normalized_id
        .split('.')
        .next()
        .unwrap_or("openvsx")
        .to_string();
    let manifest = ExtensionManifest {
        id: normalized_id,
        name: parsed
            .get("displayName")
            .or_else(|| parsed.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(package_id)
            .to_string(),
        version: parsed
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.1.0")
            .to_string(),
        publisher,
        description: parsed
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("Declarative contributions extracted from Open VSX VSIX")
            .to_string(),
        license: parsed
            .get("license")
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
            .to_string(),
        icon: None,
        readme_path: None,
        categories: vec!["Open VSX".to_string()],
        engines: ExtensionEngines {
            dev_commander: ">=0.1.0".to_string(),
        },
        activation_events: Vec::new(),
        permissions: Vec::new(),
        allowed_network_hosts: Vec::new(),
        allowed_processes: Vec::new(),
        wasm: None,
        contributes,
    };

    atomic_write_json(&extracted_dir.join(EXTENSION_MANIFEST_FILE_NAME), &manifest)?;
    Ok(Some(manifest))
}

/// Resolves the actual Open VSX extracted directory for `package_id` under `<config_dir>/marketplace/`:
/// 1. `<config_dir>/marketplace/packages/<id>/<locked_version>/` (exact match from `lockfile.json`,
///    matching `OpenVsxClient::download_and_install_vsix`)
/// 2. Latest extracted version subdirectory under `<config_dir>/marketplace/packages/<sanitized_id>/*`
/// 3. Legacy fallback `<config_dir>/marketplace/installed/<sanitized_id>` (if present).
pub fn resolve_installed_vsix_dir(
    config_dir: &Path,
    package_id: &str,
) -> Option<std::path::PathBuf> {
    let storage = config_dir.join("marketplace");
    let sanitized = package_id.trim().replace(['/', '\\'], "_");
    if sanitized.is_empty() || sanitized.contains("..") {
        return None;
    }

    if let Ok(locks) = crate::open_vsx::list_installed_marketplace_locks(&storage)
        && let Some(lock) = locks
            .into_iter()
            .find(|l| l.id.eq_ignore_ascii_case(package_id.trim()))
    {
        let locked_dir = storage.join("packages").join(&lock.id).join(&lock.version);
        if locked_dir.is_dir() {
            return Some(locked_dir);
        }
    }

    let pkg_root = storage.join("packages").join(&sanitized);
    if pkg_root.is_dir()
        && let Ok(entries) = fs::read_dir(&pkg_root)
    {
        let mut versions: Vec<std::path::PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return Some(latest);
        }
    }

    let legacy = storage.join("installed").join(&sanitized);
    if legacy.is_dir() {
        return Some(legacy);
    }

    None
}

/// Lists latest extracted VSIX package directories under `<config_dir>/marketplace/packages/<id>/<ver>/`
/// that contain a synthesized declarative `dc-extension.json` bridge.
pub fn list_vsix_declarative_bridge_dirs(config_dir: &Path) -> Vec<std::path::PathBuf> {
    let storage = config_dir.join("marketplace");
    let packages_root = storage.join("packages");
    if !packages_root.is_dir() {
        return Vec::new();
    }

    let mut locked_versions: BTreeMap<String, String> = BTreeMap::new();
    if let Ok(locks) = crate::open_vsx::list_installed_marketplace_locks(&storage) {
        for lock in locks {
            locked_versions.insert(lock.id.to_ascii_lowercase(), lock.version);
        }
    }

    let Ok(pkg_entries) = fs::read_dir(&packages_root) else {
        return Vec::new();
    };
    let mut pkg_dirs: Vec<std::path::PathBuf> = pkg_entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    pkg_dirs.sort();

    let mut result = Vec::new();
    for pkg_dir in pkg_dirs {
        let pkg_name = pkg_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let chosen = locked_versions
            .get(&pkg_name)
            .map(|ver| pkg_dir.join(ver))
            .filter(|p| p.is_dir() && p.join(EXTENSION_MANIFEST_FILE_NAME).is_file())
            .or_else(|| {
                let mut versions: Vec<std::path::PathBuf> = fs::read_dir(&pkg_dir)
                    .ok()?
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_dir() && p.join(EXTENSION_MANIFEST_FILE_NAME).is_file())
                    .collect();
                versions.sort();
                versions.pop()
            });
        if let Some(dir) = chosen {
            result.push(dir);
        }
    }
    result
}

/// Ensures an Open VSX VSIX bridge manifest only carries declarative contributions (themes,
/// icon themes, languages, snippets, keymaps) and zero executable code, servers, or permissions.
pub fn is_declarative_only_vsix_manifest(manifest: &ExtensionManifest) -> bool {
    manifest.wasm.is_none()
        && manifest.permissions.is_empty()
        && manifest.allowed_network_hosts.is_empty()
        && manifest.allowed_processes.is_empty()
        && manifest.contributes.commands.is_empty()
        && manifest.contributes.panels.is_empty()
        && manifest.contributes.language_packs.is_empty()
        && manifest.contributes.language_servers.is_empty()
        && manifest.contributes.debug_adapters.is_empty()
        && manifest.contributes.mcp_servers.is_empty()
        && manifest.contributes.acp_agents.is_empty()
        && manifest.contributes.test_runners.is_empty()
        && manifest.contributes.chat_slash_commands.is_empty()
        && manifest.contributes.chat_context_providers.is_empty()
}

fn has_code_entrypoint(parsed: &Value) -> bool {
    parsed
        .get("main")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
        || parsed
            .get("browser")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
}

fn is_js_runtime_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".js") || lower.ends_with(".cjs") || lower.ends_with(".mjs")
}

fn count_js_files_recursive(dir: &Path, depth: usize, count: &mut usize) {
    if depth > 10 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            count_js_files_recursive(&p, depth + 1, count);
        } else if ft.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_js_runtime_file)
        {
            *count += 1;
        }
    }
}

fn string_array(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}
