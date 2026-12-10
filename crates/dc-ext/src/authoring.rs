//! Extension Authoring Toolchain (`dc ext new|build|test|publish`) (`crates/dc-ext`).
//!
//! Provides a complete end-to-end developer workflow for Dev Commander extensions:
//! - `scaffold_wit_extension`: generates a real, buildable Rust WebAssembly Component Model
//!   extension (`dc-extension.toml`, `Cargo.toml`, `wit/dc-extension-v1.wit`, `src/lib.rs`),
//!   a unified language pack, or a theme pack.
//! - `encode_wasm_component`: converts a `wasm32-unknown-unknown` core module (with embedded
//!   `wit-bindgen` component-type metadata) into a spec-compliant WebAssembly Component Model
//!   `.wasm` binary in-process via `wit_component::ComponentEncoder` (zero external CLI tools!).
//! - `build_extension_project`: runs `cargo build --target wasm32-unknown-unknown` and encodes
//!   the resulting Component `.wasm`, updating its verified SHA-256.
//! - `test_extension_project`: validates the manifest and runs the compiled Component inside
//!   the real `wasmtime` Component Model host in a temporary confined workspace.
//! - `publish_extension_to_registry`: packs a `.dc-ext` ZIP archive with SHA-256 and updates a
//!   static registry `index.json`.

use crate::host_manager::ExtensionHostManager;
use crate::manifest_ext::{
    EXTENSION_TOML_MANIFEST_FILE_NAME, ExtensionDocumentSnapshot, ExtensionPositionDto,
};
use crate::manifest_io::{
    load_unified_extension_from_dir, load_unified_manifest_from_dir, validate_unified_manifest,
};
use crate::marketplace::compute_sha256_hex;
use crate::models::{CURRENT_ENGINE_VERSION, ExtensionSource};
use crate::registry::is_validation_passing;
use crate::static_registry::{
    STATIC_REGISTRY_INDEX_FILE_NAME, StaticRegistryIndex, StaticRegistryPackage,
    StaticRegistryRelease,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, atomic_write_json};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// Embedded canonical WIT API v1 contract copied into newly scaffolded WASM extension projects.
pub const WIT_V1_CONTRACT_SOURCE: &str = include_str!("../wit/dc-extension-v1.wit");

/// WebAssembly Component Model binary header prefix (`\0asm\x0d\x00\x01\x00`).
pub const WASM_COMPONENT_HEADER: [u8; 8] = [0x00, b'a', b's', b'm', 0x0d, 0x00, 0x01, 0x00];

/// Result returned by [`build_extension_project`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionBuildReport {
    pub extension_id: String,
    pub version: String,
    pub wasm_output_path: Option<PathBuf>,
    pub wasm_sha256: Option<String>,
    pub wasm_bytes_len: usize,
}

/// Result returned by [`test_extension_project`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionTestReport {
    pub extension_id: String,
    pub manifest_valid: bool,
    pub wasm_activated: bool,
    pub registered_commands: Vec<String>,
    pub diagnostics_count: usize,
    pub completions_count: usize,
    pub status_bar_items: Vec<String>,
    pub fuel_consumed: u64,
}

/// Result returned by [`publish_extension_to_registry`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPublishReport {
    pub extension_id: String,
    pub version: String,
    pub archive_path: PathBuf,
    pub sha256: String,
    pub archive_bytes: usize,
    pub registry_index_path: Option<PathBuf>,
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

/// Scaffolds a new Dev Commander extension project (`wasm`, `language-pack`, or `theme`)
/// using unified `dc-extension.toml`.
pub fn scaffold_wit_extension(dir: &Path, name: &str, template: &str) -> DcResult<Vec<PathBuf>> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension name must not be empty",
        ));
    }
    let slug = slugify(clean_name);
    if slug.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension name must contain alphanumeric characters",
        ));
    }
    let crate_ident = slug.replace('-', "_");
    let ext_id = format!("local-dev.{slug}");
    let tpl = template.trim().to_ascii_lowercase();

    fs::create_dir_all(dir).map_err(|err| DcError::from_io(err, dir))?;
    let mut created = Vec::new();

    match tpl.as_str() {
        "wasm" | "wasm-plugin" => {
            let wit_path = dir.join("wit").join("dc-extension-v1.wit");
            atomic_write_bytes(&wit_path, WIT_V1_CONTRACT_SOURCE.as_bytes())?;
            created.push(wit_path);

            let cargo_toml = format!(
                "[package]\n\
name = \"{slug}\"\n\
version = \"0.1.0\"\n\
edition = \"2024\"\n\
\n\
[workspace]\n\
\n\
[lib]\n\
crate-type = [\"cdylib\"]\n\
\n\
[dependencies]\n\
wit-bindgen = \"0.36\"\n\
\n\
[profile.release]\n\
opt-level = \"s\"\n\
lto = true\n"
            );
            let cargo_path = dir.join("Cargo.toml");
            atomic_write_bytes(&cargo_path, cargo_toml.as_bytes())?;
            created.push(cargo_path);

            let lib_rs = format!(
                "wit_bindgen::generate!({{\n\
    path: \"wit\",\n\
    world: \"extension\",\n\
}});\n\
\n\
use dev_commander::extension::host;\n\
use dev_commander::extension::types::{{self, Severity, TextRange}};\n\
\n\
struct ExtensionImpl;\n\
\n\
impl Guest for ExtensionImpl {{\n\
    fn activate(_event: String) -> Result<(), String> {{\n\
        host::register_command(&types::CommandSpec {{\n\
            id: \"{crate_ident}.hello\".to_string(),\n\
            title: \"{clean_name}: Run Greeting\".to_string(),\n\
            category: Some(\"{clean_name}\".to_string()),\n\
        }})?;\n\
        host::set_status_bar(&types::StatusBarItem {{\n\
            id: \"{crate_ident}.status\".to_string(),\n\
            text: \"{clean_name}: Ready\".to_string(),\n\
            tooltip: Some(\"Activated via Dev Commander WASM Component Model v1\".to_string()),\n\
            command_id: Some(\"{crate_ident}.hello\".to_string()),\n\
        }})?;\n\
        Ok(())\n\
    }}\n\
\n\
    fn execute_command(\n\
        command_id: String,\n\
        _args_json: String,\n\
        _active_doc: Option<types::DocumentSnapshot>,\n\
    ) -> Result<types::CommandResult, String> {{\n\
        let msg = format!(\"Executed '{{command_id}}' from {clean_name}\");\n\
        host::show_notification(&types::Notification {{\n\
            level: Severity::Info,\n\
            title: \"{clean_name}\".to_string(),\n\
            detail: Some(msg.clone()),\n\
        }})?;\n\
        Ok(types::CommandResult {{\n\
            ok: true,\n\
            message: msg,\n\
            proposed_edits: Vec::new(),\n\
        }})\n\
    }}\n\
\n\
    fn analyze_document(doc: types::DocumentSnapshot) -> Result<Vec<Diagnostic>, String> {{\n\
        let mut out = Vec::new();\n\
        for (idx, line) in doc.text.lines().enumerate() {{\n\
            if let Some(col) = line.find(\"TODO\") {{\n\
                let line_num = (idx + 1) as u32;\n\
                let col_num = (col + 1) as u32;\n\
                out.push(Diagnostic {{\n\
                    file_path: doc.file_path.clone(),\n\
                    range: TextRange {{\n\
                        start: Position {{ line: line_num, column: col_num }},\n\
                        end: Position {{ line: line_num, column: col_num + 4 }},\n\
                    }},\n\
                    severity: Severity::Info,\n\
                    code: Some(\"TODO001\".to_string()),\n\
                    source: \"{slug}\".to_string(),\n\
                    message: \"TODO marker detected by WASM extension\".to_string(),\n\
                }});\n\
            }}\n\
        }}\n\
        Ok(out)\n\
    }}\n\
\n\
    fn provide_completions(\n\
        _doc: types::DocumentSnapshot,\n\
        _pos: Position,\n\
    ) -> Result<Vec<types::CompletionItem>, String> {{\n\
        Ok(Vec::new())\n\
    }}\n\
\n\
    fn provide_hover(\n\
        _doc: types::DocumentSnapshot,\n\
        _pos: Position,\n\
    ) -> Result<Option<types::HoverResult>, String> {{\n\
        Ok(None)\n\
    }}\n\
\n\
    fn provide_code_actions(\n\
        _doc: types::DocumentSnapshot,\n\
        _line: u32,\n\
    ) -> Result<Vec<types::CodeAction>, String> {{\n\
        Ok(Vec::new())\n\
    }}\n\
\n\
    fn handle_chat_slash_command(\n\
        name: String,\n\
        prompt: String,\n\
        _active_doc: Option<types::DocumentSnapshot>,\n\
    ) -> Result<types::ChatResponse, String> {{\n\
        Ok(types::ChatResponse {{\n\
            markdown: format!(\"Handled `/{{name}}` with prompt: {{prompt}}\"),\n\
            proposed_edits: Vec::new(),\n\
        }})\n\
    }}\n\
\n\
    fn resolve_chat_context(\n\
        _provider_id: String,\n\
        _query: String,\n\
        _active_doc: Option<types::DocumentSnapshot>,\n\
    ) -> Result<String, String> {{\n\
        Ok(String::new())\n\
    }}\n\
}}\n\
\n\
export!(ExtensionImpl);\n"
            );
            let src_path = dir.join("src").join("lib.rs");
            atomic_write_bytes(&src_path, lib_rs.as_bytes())?;
            created.push(src_path);

            let manifest_toml = format!(
                "id = \"{ext_id}\"\n\
name = \"{clean_name}\"\n\
version = \"0.1.0\"\n\
publisher = \"local-dev\"\n\
description = \"{clean_name} sandboxed WebAssembly Component extension for Dev Commander\"\n\
license = \"MIT\"\n\
readmePath = \"README.md\"\n\
categories = [\"Tools\"]\n\
activationEvents = [\"onStartup\", \"onCommand:{crate_ident}.hello\"]\n\
permissions = [\"workspaceRead\", \"wasmExecution\", \"editorIntelligence\"]\n\
\n\
[engines]\n\
devCommander = \">=0.1.0\"\n\
\n\
[wasm]\n\
entry = \"wasm/{crate_ident}.wasm\"\n\
witWorld = \"dev-commander:extension/extension@1.0.0\"\n\
maxFuel = 2000000\n\
maxMemoryMb = 16\n\
maxExecutionMs = 2000\n\
\n\
[[contributes.commands]]\n\
id = \"{crate_ident}.hello\"\n\
title = \"{clean_name}: Run Greeting\"\n\
category = \"{clean_name}\"\n"
            );
            let manifest_path = dir.join(EXTENSION_TOML_MANIFEST_FILE_NAME);
            atomic_write_bytes(&manifest_path, manifest_toml.as_bytes())?;
            created.push(manifest_path);
        }
        "language-pack" | "language" => {
            let query_path = dir.join("queries").join("highlights.scm");
            atomic_write_bytes(&query_path, b"(comment) @comment\n")?;
            created.push(query_path);

            let manifest_toml = format!(
                "id = \"{ext_id}\"\n\
name = \"{clean_name}\"\n\
version = \"0.1.0\"\n\
publisher = \"local-dev\"\n\
description = \"{clean_name} declarative language pack for Dev Commander\"\n\
license = \"MIT\"\n\
readmePath = \"README.md\"\n\
categories = [\"Languages\"]\n\
permissions = [\"spawnLanguageServer\"]\n\
\n\
[engines]\n\
devCommander = \">=0.1.0\"\n\
\n\
[[contributes.languages]]\n\
id = \"{slug}\"\n\
aliases = [\"{clean_name}\"]\n\
extensions = [\".{slug}\"]\n\
lineComment = \"//\"\n\
\n\
[[contributes.languageServers]]\n\
id = \"{slug}-lsp\"\n\
name = \"{clean_name} Language Server\"\n\
languages = [\"{slug}\"]\n\
command = \"{slug}-lsp\"\n\
args = [\"--stdio\"]\n"
            );
            let manifest_path = dir.join(EXTENSION_TOML_MANIFEST_FILE_NAME);
            atomic_write_bytes(&manifest_path, manifest_toml.as_bytes())?;
            created.push(manifest_path);
        }
        "theme" => {
            let manifest_toml = format!(
                "id = \"{ext_id}\"\n\
name = \"{clean_name}\"\n\
version = \"0.1.0\"\n\
publisher = \"local-dev\"\n\
description = \"{clean_name} color theme pack for Dev Commander\"\n\
license = \"MIT\"\n\
readmePath = \"README.md\"\n\
categories = [\"Themes\"]\n\
permissions = []\n\
\n\
[engines]\n\
devCommander = \">=0.1.0\"\n\
\n\
[[contributes.themes]]\n\
id = \"{slug}\"\n\
label = \"{clean_name}\"\n\
mode = \"dark\"\n\
\n\
[contributes.themes.tokens]\n\
\"--dc-bg-surface\" = \"#1a202c\"\n\
\"--dc-text\" = \"#edf2f7\"\n\
\"--dc-accent\" = \"#63b3ed\"\n\
\"--dc-accent-fg\" = \"#0f172a\"\n\
\"--ed-bg\" = \"#151b26\"\n\
\"--ed-text\" = \"#e2e8f0\"\n"
            );
            let manifest_path = dir.join(EXTENSION_TOML_MANIFEST_FILE_NAME);
            atomic_write_bytes(&manifest_path, manifest_toml.as_bytes())?;
            created.push(manifest_path);
        }
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Unsupported template '{other}'; expected one of: wasm, language-pack, theme"
                ),
            ));
        }
    }

    let readme_path = dir.join("README.md");
    let readme = format!(
        "# {clean_name}\n\nCreated with `dc ext new --template {tpl}`.\n\n## Build & Test\n\n```sh\ndc ext build .\ndc ext test .\ndc ext publish . --registry-dir ./registry\n```\n"
    );
    atomic_write_bytes(&readme_path, readme.as_bytes())?;
    created.push(readme_path);
    created.sort();
    Ok(created)
}

/// Converts a core `.wasm` module containing `wit-bindgen` component-type metadata into a
/// spec-compliant WebAssembly Component Model `.wasm` binary (or passes through if already a component).
pub fn encode_wasm_component(bytes: &[u8]) -> DcResult<Vec<u8>> {
    if bytes.len() >= 8 && bytes[..8] == WASM_COMPONENT_HEADER {
        return Ok(bytes.to_vec());
    }
    wit_component::ComponentEncoder::default()
        .module(bytes)
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed parsing core WASM module for component encoding: {err}"),
            )
        })?
        .validate(true)
        .encode()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed encoding WebAssembly Component Model binary: {err}"),
            )
        })
}

/// Builds an extension project in `dir` (validates manifest; if `[wasm]` + `Cargo.toml` exist,
/// compiles for `wasm32-unknown-unknown` and encodes the WebAssembly Component binary).
pub fn build_extension_project(dir: &Path, release: bool) -> DcResult<ExtensionBuildReport> {
    let (manifest, _) = load_unified_manifest_from_dir(dir)?;
    let issues = validate_unified_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let msgs: Vec<&str> = issues.iter().map(|i| i.message.as_str()).collect();
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Manifest validation failed: {}", msgs.join("; ")),
        ));
    }

    let Some(ref wasm_spec) = manifest.wasm else {
        return Ok(ExtensionBuildReport {
            extension_id: manifest.id,
            version: manifest.version,
            wasm_output_path: None,
            wasm_sha256: None,
            wasm_bytes_len: 0,
        });
    };

    let cargo_toml = dir.join("Cargo.toml");
    if !cargo_toml.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "WASM extension requires Cargo.toml in project directory for `dc ext build`",
            &cargo_toml,
        ));
    }

    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--target")
        .arg("wasm32-unknown-unknown")
        .current_dir(dir);
    if release {
        cmd.arg("--release");
    }
    let output = cmd.output().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed executing `cargo build --target wasm32-unknown-unknown`: {err}"),
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DcError::new(
            DcErrorCode::Internal,
            format!("Rust WASM build failed:\n{stderr}"),
        ));
    }

    let profile_dir = if release { "release" } else { "debug" };
    let target_dir = dir
        .join("target")
        .join("wasm32-unknown-unknown")
        .join(profile_dir);
    let core_wasm_path = find_compiled_wasm_artifact(&target_dir)?;
    let core_bytes =
        fs::read(&core_wasm_path).map_err(|err| DcError::from_io(err, &core_wasm_path))?;
    let component_bytes = encode_wasm_component(&core_bytes)?;
    let sha256 = compute_sha256_hex(&component_bytes);

    let out_path = dir.join(&wasm_spec.entry);
    atomic_write_bytes(&out_path, &component_bytes)?;
    update_manifest_wasm_sha256(dir, &sha256)?;

    Ok(ExtensionBuildReport {
        extension_id: manifest.id,
        version: manifest.version,
        wasm_output_path: Some(out_path),
        wasm_sha256: Some(sha256),
        wasm_bytes_len: component_bytes.len(),
    })
}

/// Updates `wasm.sha256` inside `dc-extension.toml` (or `dc-extension.json`) after a build.
fn update_manifest_wasm_sha256(dir: &Path, sha256: &str) -> DcResult<()> {
    let toml_path = dir.join(EXTENSION_TOML_MANIFEST_FILE_NAME);
    if toml_path.is_file() {
        let raw =
            fs::read_to_string(&toml_path).map_err(|err| DcError::from_io(err, &toml_path))?;
        let mut out_lines: Vec<String> = Vec::new();
        let mut in_wasm = false;
        let mut replaced = false;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                if in_wasm && !replaced {
                    out_lines.push(format!("sha256 = \"{sha256}\""));
                    replaced = true;
                }
                in_wasm = trimmed == "[wasm]";
            } else if in_wasm && trimmed.starts_with("sha256") && trimmed.contains('=') {
                out_lines.push(format!("sha256 = \"{sha256}\""));
                replaced = true;
                continue;
            }
            out_lines.push(line.to_string());
        }
        if in_wasm && !replaced {
            out_lines.push(format!("sha256 = \"{sha256}\""));
        }
        let mut updated = out_lines.join("\n");
        if raw.ends_with('\n') {
            updated.push('\n');
        }
        atomic_write_bytes(&toml_path, updated.as_bytes())?;
        return Ok(());
    }
    let json_path = dir.join(crate::models::EXTENSION_MANIFEST_FILE_NAME);
    if json_path.is_file() {
        let raw =
            fs::read_to_string(&json_path).map_err(|err| DcError::from_io(err, &json_path))?;
        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(wasm_obj) = val.get_mut("wasm").and_then(|v| v.as_object_mut())
        {
            wasm_obj.insert(
                "sha256".to_string(),
                serde_json::Value::String(sha256.to_string()),
            );
            dc_core::atomic_write_json(&json_path, &val)?;
        }
    }
    Ok(())
}

/// Returns the current UTC date formatted as `YYYY-MM-DD` using Howard Hinnant's civil-from-days algorithm.
fn current_utc_iso_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn find_compiled_wasm_artifact(target_dir: &Path) -> DcResult<PathBuf> {
    let entries = fs::read_dir(target_dir).map_err(|err| DcError::from_io(err, target_dir))?;
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("wasm") {
            return Ok(p);
        }
    }
    Err(DcError::with_path(
        DcErrorCode::NotFound,
        "No compiled .wasm cdylib artifact found in target/wasm32-unknown-unknown",
        target_dir,
    ))
}

/// Validates and tests an extension project in `dir` against the real `wasmtime` Component host.
pub fn test_extension_project(dir: &Path) -> DcResult<ExtensionTestReport> {
    let ext = load_unified_extension_from_dir(dir, ExtensionSource::LocalDev, true);
    if !ext.valid {
        let msgs: Vec<&str> = ext.issues.iter().map(|i| i.message.as_str()).collect();
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Extension manifest invalid: {}", msgs.join("; ")),
        ));
    }

    if ext.manifest.wasm.is_none() {
        return Ok(ExtensionTestReport {
            extension_id: ext.manifest.id,
            manifest_valid: true,
            wasm_activated: false,
            registered_commands: ext
                .manifest
                .contributes
                .commands
                .iter()
                .map(|c| c.id.clone())
                .collect(),
            diagnostics_count: 0,
            completions_count: 0,
            status_bar_items: Vec::new(),
            fuel_consumed: 0,
        });
    }

    let tmp_ws = std::env::temp_dir().join(format!(
        "dc-ext-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let tmp_cfg = tmp_ws.join("cfg");
    fs::create_dir_all(&tmp_cfg).map_err(|err| DcError::from_io(err, &tmp_cfg))?;
    fs::write(
        tmp_ws.join("sample.rs"),
        "// TODO: verify extension\nfn main() {}\n",
    )
    .map_err(|err| DcError::from_io(err, &tmp_ws))?;

    let host = ExtensionHostManager::new();
    let event = ext
        .manifest
        .activation_events
        .first()
        .cloned()
        .unwrap_or_else(|| "onStartup".to_string());
    let extensions = vec![ext.clone()];
    let snap = host.activate_for_event(&extensions, &event, &tmp_ws, &tmp_cfg, true)?;
    let status = snap
        .loaded_extensions
        .iter()
        .find(|s| s.extension_id == ext.manifest.id);
    if let Some(err_msg) = status.and_then(|s| s.last_error.as_deref()) {
        let _ = fs::remove_dir_all(&tmp_ws);
        return Err(DcError::new(
            DcErrorCode::Internal,
            format!("Extension activation error: {err_msg}"),
        ));
    }

    let doc = ExtensionDocumentSnapshot {
        file_path: "sample.rs".to_string(),
        language_id: "rust".to_string(),
        text: "// TODO: verify extension\nfn main() {}\n".to_string(),
    };
    let diags = host.analyze_document(&extensions, &doc, &tmp_ws, &tmp_cfg, true)?;
    let completions = host.provide_completions(
        &extensions,
        &doc,
        ExtensionPositionDto { line: 1, column: 8 },
        &tmp_ws,
        &tmp_cfg,
        true,
    )?;
    let final_snap = host.snapshot()?;
    let _ = fs::remove_dir_all(&tmp_ws);

    let fuel_consumed = final_snap
        .loaded_extensions
        .iter()
        .map(|s| s.fuel_consumed_total)
        .sum();

    Ok(ExtensionTestReport {
        extension_id: ext.manifest.id,
        manifest_valid: true,
        wasm_activated: true,
        registered_commands: final_snap.commands.into_iter().map(|c| c.id).collect(),
        diagnostics_count: diags.len(),
        completions_count: completions.len(),
        status_bar_items: final_snap
            .status_bar_items
            .into_iter()
            .map(|s| s.text)
            .collect(),
        fuel_consumed,
    })
}

/// Packs an extension directory into a deterministic `.dc-ext` ZIP archive with SHA-256 and
/// optionally publishes it into a local static registry directory (`index.json` + `packages/...`).
pub fn publish_extension_to_registry(
    dir: &Path,
    output_archive: Option<&Path>,
    registry_dir: Option<&Path>,
) -> DcResult<ExtensionPublishReport> {
    let (manifest, _) = load_unified_manifest_from_dir(dir)?;
    let issues = validate_unified_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let msgs: Vec<&str> = issues.iter().map(|i| i.message.as_str()).collect();
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Cannot publish invalid extension: {}", msgs.join("; ")),
        ));
    }

    let archive_path = match (output_archive, registry_dir) {
        (Some(out), _) => out.to_path_buf(),
        (None, Some(reg)) => reg
            .join("packages")
            .join(&manifest.id)
            .join(&manifest.version)
            .join(format!("{}-{}.dc-ext", manifest.id, manifest.version)),
        (None, None) => dir.join(format!("{}-{}.dc-ext", manifest.id, manifest.version)),
    };

    let archive_bytes = pack_dir_to_zip_bytes(dir)?;
    let sha256 = compute_sha256_hex(&archive_bytes);
    atomic_write_bytes(&archive_path, &archive_bytes)?;

    let registry_index_path = if let Some(reg_dir) = registry_dir {
        let reg_archive = reg_dir
            .join("packages")
            .join(&manifest.id)
            .join(&manifest.version)
            .join(format!("{}-{}.dc-ext", manifest.id, manifest.version));
        if reg_archive != archive_path {
            atomic_write_bytes(&reg_archive, &archive_bytes)?;
        }
        let rel_archive = format!(
            "packages/{}/{}/{}-{}.dc-ext",
            manifest.id, manifest.version, manifest.id, manifest.version
        );
        let today = current_utc_iso_date();
        let idx_path = reg_dir.join(STATIC_REGISTRY_INDEX_FILE_NAME);
        let mut index = if idx_path.is_file() {
            let raw =
                fs::read_to_string(&idx_path).map_err(|err| DcError::from_io(err, &idx_path))?;
            serde_json::from_str::<StaticRegistryIndex>(&raw).map_err(|err| {
                DcError::with_path(
                    DcErrorCode::InvalidInput,
                    format!("Corrupt static registry index: {err}"),
                    &idx_path,
                )
            })?
        } else {
            StaticRegistryIndex {
                schema_version: 1,
                registry_id: "local-static".to_string(),
                name: "Dev Commander Static Registry".to_string(),
                updated_at: today.clone(),
                packages: Vec::new(),
            }
        };
        index.updated_at = today.clone();

        let release = StaticRegistryRelease {
            version: manifest.version.clone(),
            engine_requirement: manifest.engines.dev_commander.clone(),
            archive_path: rel_archive,
            sha256: sha256.clone(),
            released_at: today,
            changelog: format!("Published via dc ext publish (engine {CURRENT_ENGINE_VERSION})"),
        };

        let mut summary = Vec::new();
        if !manifest.contributes.language_packs.is_empty() {
            summary.push(format!(
                "Language Packs ({})",
                manifest.contributes.language_packs.len()
            ));
        }
        if !manifest.contributes.commands.is_empty() {
            summary.push(format!(
                "Commands ({})",
                manifest.contributes.commands.len()
            ));
        }
        if !manifest.contributes.language_servers.is_empty() {
            summary.push(format!(
                "LSP ({})",
                manifest.contributes.language_servers.len()
            ));
        }
        if manifest.wasm.is_some() {
            summary.push("WASM Component (WIT v1)".to_string());
        }

        if let Some(existing) = index.packages.iter_mut().find(|p| p.id == manifest.id) {
            existing.name = manifest.name.clone();
            existing.description = manifest.description.clone();
            existing.latest_version = manifest.version.clone();
            existing.permissions = manifest.permissions.clone();
            existing.contributions_summary = summary;
            existing.has_wasm = manifest.wasm.is_some();
            existing.releases.retain(|r| r.version != manifest.version);
            existing.releases.push(release);
        } else {
            index.packages.push(StaticRegistryPackage {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                publisher: manifest.publisher.clone(),
                description: manifest.description.clone(),
                license: manifest.license.clone(),
                categories: manifest.categories.clone(),
                permissions: manifest.permissions.clone(),
                contributions_summary: summary,
                has_wasm: manifest.wasm.is_some(),
                latest_version: manifest.version.clone(),
                releases: vec![release],
            });
        }
        index.packages.sort_by(|a, b| a.id.cmp(&b.id));
        atomic_write_json(&idx_path, &index)?;
        Some(idx_path)
    } else {
        None
    };

    Ok(ExtensionPublishReport {
        extension_id: manifest.id,
        version: manifest.version,
        archive_path,
        sha256,
        archive_bytes: archive_bytes.len(),
        registry_index_path,
    })
}

fn pack_dir_to_zip_bytes(dir: &Path) -> DcResult<Vec<u8>> {
    let mut files = Vec::new();
    collect_packable_files(dir, dir, 0, &mut files)?;
    files.sort();

    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (rel, abs) in files {
            let data = fs::read(&abs).map_err(|err| DcError::from_io(err, &abs))?;
            zip.start_file(&rel, opts).map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed writing zip entry '{rel}': {err}"),
                )
            })?;
            zip.write_all(&data).map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed writing zip payload '{rel}': {err}"),
                )
            })?;
        }
        zip.finish().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed finalizing .dc-ext archive: {err}"),
            )
        })?;
    }
    Ok(cursor.into_inner())
}

fn collect_packable_files(
    root: &Path,
    cur: &Path,
    depth: usize,
    out: &mut Vec<(String, PathBuf)>,
) -> DcResult<()> {
    if depth > 10 {
        return Ok(());
    }
    let entries = fs::read_dir(cur).map_err(|err| DcError::from_io(err, cur))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|err| DcError::from_io(err, cur))?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "target"
            || name_str == ".git"
            || name_str == "node_modules"
            || name_str.ends_with(".dc-ext")
        {
            continue;
        }
        let path = entry.path();
        let ft = entry
            .file_type()
            .map_err(|err| DcError::from_io(err, &path))?;
        if ft.is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Symlinks are forbidden in .dc-ext packages",
                &path,
            ));
        }
        if ft.is_dir() {
            collect_packable_files(root, &path, depth + 1, out)?;
        } else if ft.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push((rel.to_string_lossy().replace('\\', "/"), path));
        }
    }
    Ok(())
}
