use super::{
    EXTENSION_ARCHIVE_FORMAT, EXTENSION_HOST_API_VERSION, HostCapability, WASM_MINIMAL_MODULE,
};
use crate::marketplace::compute_sha256_hex;
use crate::models::{
    EXTENSION_MANIFEST_FILE_NAME, ExtensionContributes, ExtensionEngines, ExtensionManifest,
    ExtensionPermission, LanguageContribution, SnippetContribution, ThemeContribution,
};
use crate::registry::{is_validation_passing, load_manifest_from_dir, validate_manifest};
use dc_core::{DcError, DcErrorCode, DcResult, ThemeMode, atomic_write_bytes, atomic_write_json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_PACK_FILES: usize = 256;
const MAX_PACK_TOTAL_BYTES: usize = 16 * 1024 * 1024;

/// Scaffolds a new Dev Commander extension project inside `dir` for template
/// `"theme"`, `"language"`, or `"wasm-plugin"`. Returns all created file paths.
pub fn scaffold_extension_template(
    dir: &Path,
    name: &str,
    template: &str,
) -> DcResult<Vec<PathBuf>> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension name must not be empty",
        ));
    }

    let slug = slugify_extension_name(clean_name);
    if slug.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension name must contain alphanumeric characters",
        ));
    }

    let tpl = template.trim().to_ascii_lowercase();
    if !matches!(tpl.as_str(), "theme" | "language" | "wasm-plugin") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Unsupported extension template '{template}'; expected one of: theme, language, wasm-plugin"
            ),
        ));
    }

    fs::create_dir_all(dir).map_err(|err| DcError::from_io(err, dir))?;
    let mut created_files: Vec<PathBuf> = Vec::new();
    let ext_id = format!("local-dev.{slug}");

    let manifest = match tpl.as_str() {
        "theme" => {
            let theme_rel = format!("themes/{slug}.json");
            let theme_path = dir.join(&theme_rel);
            let mut tokens = BTreeMap::new();
            tokens.insert("--dc-bg-primary".to_string(), "#1a1d24".to_string());
            tokens.insert("--dc-bg-secondary".to_string(), "#222631".to_string());
            tokens.insert("--dc-fg-primary".to_string(), "#edf2f7".to_string());
            tokens.insert("--dc-fg-secondary".to_string(), "#b6c2d2".to_string());
            tokens.insert("--dc-accent".to_string(), "#5fa8ff".to_string());
            tokens.insert("--ed-bg".to_string(), "#181b22".to_string());
            tokens.insert("--ed-fg".to_string(), "#f1f5f9".to_string());
            tokens.insert("--syn-keyword".to_string(), "#c792ea".to_string());
            tokens.insert("--syn-string".to_string(), "#c3e88d".to_string());
            tokens.insert("--syn-comment".to_string(), "#8fa0b5".to_string());
            atomic_write_json(&theme_path, &tokens)?;
            created_files.push(theme_path);

            ExtensionManifest {
                id: ext_id.clone(),
                name: clean_name.to_string(),
                version: "0.1.0".to_string(),
                publisher: "local-dev".to_string(),
                description: format!("{clean_name} color theme for Dev Commander"),
                license: "MIT".to_string(),
                icon: None,
                readme_path: Some("README.md".to_string()),
                categories: vec!["Themes".to_string()],
                engines: ExtensionEngines {
                    dev_commander: ">=0.1.0".to_string(),
                },
                contributes: ExtensionContributes {
                    themes: vec![ThemeContribution {
                        id: slug.clone(),
                        label: clean_name.to_string(),
                        mode: ThemeMode::Dark,
                        path: Some(theme_rel),
                        tokens,
                        description: Some(format!("Scaffolded dark theme for {clean_name}")),
                    }],
                    ..ExtensionContributes::default()
                },
                ..ExtensionManifest::default()
            }
        }
        "language" => {
            let grammar_rel = format!("grammars/{slug}.tmLanguage.json");
            let grammar_path = dir.join(&grammar_rel);
            let grammar_doc = serde_json::json!({
                "name": clean_name,
                "scopeName": format!("source.{slug}"),
                "patterns": [{ "name": "comment.line", "match": "//.*$" }]
            });
            atomic_write_json(&grammar_path, &grammar_doc)?;
            created_files.push(grammar_path);

            ExtensionManifest {
                id: ext_id.clone(),
                name: clean_name.to_string(),
                version: "0.1.0".to_string(),
                publisher: "local-dev".to_string(),
                description: format!(
                    "{clean_name} language grammar and snippets for Dev Commander"
                ),
                license: "MIT".to_string(),
                icon: None,
                readme_path: Some("README.md".to_string()),
                categories: vec!["Languages".to_string(), "Snippets".to_string()],
                engines: ExtensionEngines {
                    dev_commander: ">=0.1.0".to_string(),
                },
                contributes: ExtensionContributes {
                    languages: vec![LanguageContribution {
                        id: slug.clone(),
                        aliases: vec![clean_name.to_string()],
                        extensions: vec![format!(".{slug}")],
                        filenames: Vec::new(),
                        line_comment: Some("//".to_string()),
                        block_comment: Some(["/*".to_string(), "*/".to_string()]),
                        auto_closing_pairs: Vec::new(),
                        grammar_path: Some(grammar_rel),
                        grammar_format: Some("textmate".to_string()),
                    }],
                    snippets: vec![SnippetContribution {
                        id: format!("{slug}.main"),
                        language: slug.clone(),
                        prefix: "main".to_string(),
                        body: vec![
                            "fn main() {".to_string(),
                            "    $0".to_string(),
                            "}".to_string(),
                        ],
                        description: format!("Starter main snippet for {clean_name}"),
                        is_postfix: false,
                        reformat: true,
                        path: None,
                    }],
                    ..ExtensionContributes::default()
                },
                ..ExtensionManifest::default()
            }
        }
        _ => {
            // "wasm-plugin"
            let wasm_path = dir.join("plugin.wasm");
            atomic_write_bytes(&wasm_path, &WASM_MINIMAL_MODULE)?;
            created_files.push(wasm_path);

            let src_path = dir.join("src").join("lib.rs");
            let starter_rs = format!(
                "//! Starter Dev Commander sandboxed WASM plugin ({clean_name}) targeting {EXTENSION_HOST_API_VERSION}.\n\
                 pub fn activate() -> &'static str {{\n    \"{ext_id}:activated\"\n}}\n"
            );
            atomic_write_bytes(&src_path, starter_rs.as_bytes())?;
            created_files.push(src_path);

            let caps_path = dir.join("capabilities.json");
            let caps_doc = serde_json::json!({
                "apiVersion": EXTENSION_HOST_API_VERSION,
                "wasmEntry": "plugin.wasm",
                "capabilities": [
                    HostCapability::Commands,
                    HostCapability::StatusBar,
                    HostCapability::EditorDecorate
                ]
            });
            atomic_write_json(&caps_path, &caps_doc)?;
            created_files.push(caps_path);

            ExtensionManifest {
                id: ext_id.clone(),
                name: clean_name.to_string(),
                version: "0.1.0".to_string(),
                publisher: "local-dev".to_string(),
                description: format!("{clean_name} sandboxed WASM plugin for Dev Commander"),
                license: "MIT".to_string(),
                icon: None,
                readme_path: Some("README.md".to_string()),
                categories: vec!["Tools".to_string()],
                engines: ExtensionEngines {
                    dev_commander: ">=0.1.0".to_string(),
                },
                permissions: vec![ExtensionPermission::WorkspaceRead],
                ..ExtensionManifest::default()
            }
        }
    };

    let readme_path = dir.join("README.md");
    let readme =
        format!("# {clean_name}\n\nScaffolded with `dc ext init` using the `{tpl}` template.\n");
    atomic_write_bytes(&readme_path, readme.as_bytes())?;
    created_files.push(readme_path);

    let manifest_path = dir.join(EXTENSION_MANIFEST_FILE_NAME);
    atomic_write_json(&manifest_path, &manifest)?;
    created_files.push(manifest_path);

    created_files.sort();
    Ok(created_files)
}

/// Deterministic packed `.dc-ext` archive representation with SHA-256 content digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackedExtensionArchive {
    pub archive_format: String,
    pub extension_id: String,
    pub version: String,
    pub sha256: String,
    pub total_bytes: usize,
    pub files: BTreeMap<String, String>,
    pub manifest: ExtensionManifest,
}

/// Validates an extension directory's `dc-extension.json`, packs all contained files
/// deterministically, computes its SHA-256 checksum, and writes the `.dc-ext` archive to `output_file`.
pub fn pack_extension_manifest_archive(
    extension_dir: &Path,
    output_file: &Path,
) -> DcResult<PackedExtensionArchive> {
    let manifest = load_manifest_from_dir(extension_dir)?;
    let issues = validate_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let msgs: Vec<String> = issues
            .into_iter()
            .map(|i| format!("{}: {}", i.code, i.message))
            .collect();
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Extension manifest validation failed: {}", msgs.join("; ")),
            extension_dir,
        ));
    }

    let mut abs_files = Vec::new();
    collect_extension_files(extension_dir, &mut abs_files)?;
    abs_files.sort();

    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut canonical_bytes = Vec::new();
    let mut total_bytes = 0usize;

    for abs_path in abs_files {
        let rel = abs_path.strip_prefix(extension_dir).map_err(|_| {
            DcError::with_path(DcErrorCode::InvalidPath, "Invalid relative path", &abs_path)
        })?;
        let rel_key = rel.to_string_lossy().replace('\\', "/");
        let raw = fs::read(&abs_path).map_err(|err| DcError::from_io(err, &abs_path))?;
        total_bytes = total_bytes.saturating_add(raw.len());
        if total_bytes > MAX_PACK_TOTAL_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Extension directory exceeds maximum 16 MB pack size",
                extension_dir,
            ));
        }

        canonical_bytes.extend_from_slice(rel_key.as_bytes());
        canonical_bytes.push(0);
        canonical_bytes.extend_from_slice(&raw);
        canonical_bytes.push(0);

        files.insert(rel_key, encode_hex(&raw));
    }

    let sha256 = compute_sha256_hex(&canonical_bytes);
    let archive = PackedExtensionArchive {
        archive_format: EXTENSION_ARCHIVE_FORMAT.to_string(),
        extension_id: manifest.id.clone(),
        version: manifest.version.clone(),
        sha256,
        total_bytes,
        files,
        manifest,
    };

    atomic_write_json(output_file, &archive)?;
    Ok(archive)
}

fn collect_extension_files(current: &Path, out: &mut Vec<PathBuf>) -> DcResult<()> {
    let entries = fs::read_dir(current).map_err(|err| DcError::from_io(err, current))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DcError::from_io(err, current))?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        if out.len() >= MAX_PACK_FILES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "Extension directory exceeds maximum file count for packing",
                current,
            ));
        }
        let meta = fs::symlink_metadata(&path).map_err(|err| DcError::from_io(err, &path))?;
        if meta.file_type().is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Symlinks are not permitted inside packed extension archives",
                &path,
            ));
        }
        if meta.is_dir() {
            collect_extension_files(&path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn slugify_extension_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}
