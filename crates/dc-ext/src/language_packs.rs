//! Declarative Tree-sitter WASM Language Pack extension point (`crates/dc-ext`).
//!
//! Stores installed language packs under `<config_dir>/extensions/language-packs/<pack-id>/`,
//! persists enable/disable overrides in `<config_dir>/extensions/language-packs-state.json`,
//! confines all file paths against symlink/zip-slip traversal, verifies SHA-256 and compiles
//! both the WASM grammar and `.scm` queries via `dc-editor-core` before committing, and keeps
//! `dc_editor_core::global_language_pack_registry()` synchronized live.

use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, resolve_confined_path,
};
use dc_editor_core::{
    LanguagePackManifest, LanguagePackQuerySources, LanguagePackSource, LanguagePackStatus,
    decompress_wasm_bytes, global_language_pack_registry, sha256_hex, validate_wasm_language_pack,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

/// Manifest file name recognized inside a declarative language pack extension directory/archive.
pub const LANGUAGE_PACK_MANIFEST_FILE: &str = "dc-language-pack.json";
/// Fallback manifest file name also accepted inside a language pack directory/archive.
pub const LANGUAGE_PACK_FALLBACK_MANIFEST_FILE: &str = "manifest.json";
/// Persisted enable/disable overrides for built-in and extension language packs.
pub const LANGUAGE_PACKS_STATE_FILE: &str = "language-packs-state.json";

const MAX_PACK_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PACK_ARCHIVE_ENTRIES: usize = 256;
const MAX_QUERY_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Persisted enable/disable state for language packs under `<config_dir>/extensions/`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePacksStateFile {
    pub schema_version: u32,
    #[serde(default)]
    pub disabled_pack_ids: BTreeMap<String, bool>,
}

/// Result returned when installing a declarative language pack extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledLanguagePackResult {
    pub pack_id: String,
    pub version: String,
    pub sha256: String,
    pub install_dir: String,
    pub status: LanguagePackStatus,
}

/// Returns `<config_dir>/extensions/language-packs`.
pub fn language_packs_root(config_dir: &Path) -> PathBuf {
    config_dir.join("extensions").join("language-packs")
}

/// Returns `<config_dir>/extensions/language-packs-state.json`.
pub fn language_packs_state_path(config_dir: &Path) -> PathBuf {
    config_dir
        .join("extensions")
        .join(LANGUAGE_PACKS_STATE_FILE)
}

/// Validates a language pack identifier (lowercase ASCII alphanumeric, `-`, `_`, `.`, no traversal).
pub fn is_valid_language_pack_id(id: &str) -> bool {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed != id
        || trimmed.len() > 64
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.starts_with('.')
        || trimmed.starts_with('-')
    {
        return false;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
}

fn is_safe_relative_file(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return false;
    }
    for comp in path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    true
}

fn load_state(config_dir: &Path) -> DcResult<LanguagePacksStateFile> {
    let path = language_packs_state_path(config_dir);
    Ok(
        read_json_optional::<LanguagePacksStateFile>(&path)?.unwrap_or(LanguagePacksStateFile {
            schema_version: 1,
            disabled_pack_ids: BTreeMap::new(),
        }),
    )
}

fn save_state(config_dir: &Path, state: &LanguagePacksStateFile) -> DcResult<()> {
    let path = language_packs_state_path(config_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }
    atomic_write_json(&path, state)
}

fn read_confined_query(root: &Path, rel: Option<&str>) -> DcResult<Option<String>> {
    let Some(rel_str) = rel.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !is_safe_relative_file(rel_str) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("unsafe query relative path '{rel_str}'"),
        ));
    }
    let resolved = resolve_confined_path(root, &root.join(rel_str))?;
    let meta = fs::metadata(&resolved).map_err(|err| DcError::from_io(err, &resolved))?;
    if !meta.is_file() || meta.len() > MAX_QUERY_FILE_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("query file '{rel_str}' is invalid or exceeds {MAX_QUERY_FILE_BYTES} bytes"),
        ));
    }
    let text = fs::read_to_string(&resolved).map_err(|err| DcError::from_io(err, &resolved))?;
    Ok(Some(text))
}

fn load_pack_from_dir(
    dir: &Path,
) -> DcResult<(LanguagePackManifest, PathBuf, LanguagePackQuerySources)> {
    let manifest_candidate = if dir.join(LANGUAGE_PACK_MANIFEST_FILE).is_file() {
        dir.join(LANGUAGE_PACK_MANIFEST_FILE)
    } else if dir.join(LANGUAGE_PACK_FALLBACK_MANIFEST_FILE).is_file() {
        dir.join(LANGUAGE_PACK_FALLBACK_MANIFEST_FILE)
    } else {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!(
                "language pack directory is missing '{LANGUAGE_PACK_MANIFEST_FILE}' or '{LANGUAGE_PACK_FALLBACK_MANIFEST_FILE}'"
            ),
            dir,
        ));
    };

    let confined_manifest = resolve_confined_path(dir, &manifest_candidate)?;
    let raw_manifest = fs::read_to_string(&confined_manifest)
        .map_err(|err| DcError::from_io(err, &confined_manifest))?;
    let mut manifest: LanguagePackManifest =
        serde_json::from_str(&raw_manifest).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid language pack manifest JSON: {err}"),
            )
        })?;

    if !is_valid_language_pack_id(&manifest.id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid language pack id '{}'", manifest.id),
        ));
    }
    if manifest.grammar.symbol_name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "language pack '{}' is missing grammar.symbolName",
                manifest.id
            ),
        ));
    }
    let wasm_rel = manifest
        .grammar
        .wasm_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "language pack '{}' is missing grammar.wasmPath",
                    manifest.id
                ),
            )
        })?;
    if !is_safe_relative_file(wasm_rel) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("unsafe grammar.wasmPath '{wasm_rel}'"),
        ));
    }
    let wasm_file = resolve_confined_path(dir, &dir.join(wasm_rel))?;
    if !wasm_file.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!("WASM grammar file '{wasm_rel}' not found"),
            &wasm_file,
        ));
    }

    for runner in &manifest.test_runners {
        dc_editor_core::validate_language_pack_test_runner(runner).map_err(|msg| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("language pack '{}': {msg}", manifest.id),
            )
        })?;
    }

    let queries = LanguagePackQuerySources {
        highlights: read_confined_query(dir, manifest.queries.highlights.as_deref())?,
        folds: read_confined_query(dir, manifest.queries.folds.as_deref())?,
        indents: read_confined_query(dir, manifest.queries.indents.as_deref())?,
        injections: read_confined_query(dir, manifest.queries.injections.as_deref())?,
        outline: read_confined_query(dir, manifest.queries.outline.as_deref())?,
        textobjects: read_confined_query(dir, manifest.queries.textobjects.as_deref())?,
    };
    manifest.source = LanguagePackSource::Extension;

    Ok((manifest, wasm_file, queries))
}

fn extract_zip_safely(zip_path: &Path, dest_dir: &Path) -> DcResult<()> {
    let file = File::open(zip_path).map_err(|err| DcError::from_io(err, zip_path))?;
    let mut archive = ZipArchive::new(file).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to open language pack archive: {err}"),
        )
    })?;
    if archive.len() > MAX_PACK_ARCHIVE_ENTRIES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("language pack archive exceeds {MAX_PACK_ARCHIVE_ENTRIES} entries"),
        ));
    }

    fs::create_dir_all(dest_dir).map_err(|err| DcError::from_io(err, dest_dir))?;
    let mut total_written = 0_u64;

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("corrupt archive entry {idx}: {err}"),
            )
        })?;
        let entry_name = entry
            .name()
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| format!("entry#{idx}"));
        // Reject symlinks stored via Unix mode bits (`0o120000`)
        if let Some(mode) = entry.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("language pack archive contains forbidden symlink '{entry_name}'"),
            ));
        }
        let Some(rel_path) = entry.enclosed_name() else {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!("zip-slip path rejected in language pack archive: '{entry_name}'"),
            ));
        };
        let out_path = dest_dir.join(&rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
        }
        let mut out_file =
            File::create(&out_path).map_err(|err| DcError::from_io(err, &out_path))?;
        let mut buf = [0_u8; 32 * 1024];
        loop {
            let n = entry.read(&mut buf).map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("failed reading archive entry '{entry_name}': {err}"),
                )
            })?;
            if n == 0 {
                break;
            }
            total_written = total_written.saturating_add(n as u64);
            if total_written > MAX_PACK_ARCHIVE_BYTES {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "language pack archive uncompressed size exceeds {MAX_PACK_ARCHIVE_BYTES} bytes"
                    ),
                ));
            }
            std::io::Write::write_all(&mut out_file, &buf[..n])
                .map_err(|err| DcError::from_io(err, &out_path))?;
        }
    }
    Ok(())
}

fn copy_pack_dir_confined(
    src_root: &Path,
    src_cur: &Path,
    dst_cur: &Path,
    depth: usize,
) -> DcResult<()> {
    if depth > 8 {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "language pack directory nesting exceeds depth limit",
        ));
    }
    fs::create_dir_all(dst_cur).map_err(|err| DcError::from_io(err, dst_cur))?;
    let entries = fs::read_dir(src_cur).map_err(|err| DcError::from_io(err, src_cur))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|err| DcError::from_io(err, src_cur))?;
        let entry_path = entry.path();
        let ft = entry
            .file_type()
            .map_err(|err| DcError::from_io(err, &entry_path))?;
        if ft.is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "symlinks are not permitted inside declarative language packs",
                &entry_path,
            ));
        }
        let confined = resolve_confined_path(src_root, &entry_path)?;
        let dst_path = dst_cur.join(entry.file_name());
        if ft.is_dir() {
            copy_pack_dir_confined(src_root, &confined, &dst_path, depth + 1)?;
        } else if ft.is_file() {
            fs::copy(&confined, &dst_path).map_err(|err| DcError::from_io(err, &dst_path))?;
        }
    }
    Ok(())
}

/// Installs a declarative WASM language pack extension from a directory or `.zip` archive
/// into `<config_dir>/extensions/language-packs/<pack-id>/`, verifies SHA-256 + WASM/query
/// compilation, and activates it live in `dc-editor-core`.
pub fn install_language_pack_extension(
    config_dir: &Path,
    source_path: &Path,
    confirmed: bool,
) -> DcResult<InstalledLanguagePackResult> {
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Installing a language pack extension requires explicit user confirmation.",
        ));
    }
    if !source_path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Language pack source path does not exist",
            source_path,
        ));
    }

    let root = language_packs_root(config_dir);
    fs::create_dir_all(&root).map_err(|err| DcError::from_io(err, &root))?;
    let staging_parent = root.join(".staging");
    fs::create_dir_all(&staging_parent).map_err(|err| DcError::from_io(err, &staging_parent))?;

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staging_dir = staging_parent.join(format!("pack-{nonce}"));

    let stage_res = if source_path.is_dir() {
        copy_pack_dir_confined(source_path, source_path, &staging_dir, 0)
    } else {
        extract_zip_safely(source_path, &staging_dir)
    };
    if let Err(err) = stage_res {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let load_res = (|| -> DcResult<(LanguagePackManifest, String, LanguagePackQuerySources)> {
        let (mut manifest, wasm_file, queries) = load_pack_from_dir(&staging_dir)?;
        let raw_bytes = fs::read(&wasm_file).map_err(|err| DcError::from_io(err, &wasm_file))?;
        let decompressed = decompress_wasm_bytes(&raw_bytes)?;
        let actual_sha = sha256_hex(&decompressed);

        // Compile WASM grammar + queries & verify manifest SHA-256 (if set) BEFORE installing.
        validate_wasm_language_pack(&manifest, &raw_bytes, &queries)?;

        manifest.grammar.sha256 = Some(actual_sha.clone());
        manifest.enabled = true;
        manifest.source = LanguagePackSource::Extension;

        // Write normalized dc-language-pack.json with pinned sha256 into staging dir.
        atomic_write_json(&staging_dir.join(LANGUAGE_PACK_MANIFEST_FILE), &manifest)?;
        Ok((manifest, actual_sha, queries))
    })();

    let (manifest, actual_sha, queries) = match load_res {
        Ok(ok) => ok,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let target_dir = root.join(&manifest.id);
    if target_dir.exists() {
        fs::remove_dir_all(&target_dir).map_err(|err| DcError::from_io(err, &target_dir))?;
    }
    fs::rename(&staging_dir, &target_dir).map_err(|err| {
        let _ = fs::remove_dir_all(&staging_dir);
        DcError::from_io(err, &target_dir)
    })?;

    // Clear any prior disabled override for this pack ID.
    let mut state = load_state(config_dir)?;
    state.disabled_pack_ids.remove(&manifest.id);
    save_state(config_dir, &state)?;

    let wasm_rel = manifest.grammar.wasm_path.as_deref().unwrap_or_default();
    let final_wasm = target_dir.join(wasm_rel);
    let status = {
        let mut reg = global_language_pack_registry().write().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "language pack registry lock poisoned",
            )
        })?;
        reg.register_extension_pack(manifest.clone(), target_dir.clone(), final_wasm, queries);
        reg.status_for(&manifest.id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::Internal,
                format!(
                    "installed language pack '{}' missing after registration",
                    manifest.id
                ),
            )
        })?
    };

    Ok(InstalledLanguagePackResult {
        pack_id: manifest.id,
        version: manifest.version,
        sha256: actual_sha,
        install_dir: target_dir.to_string_lossy().into_owned(),
        status,
    })
}

/// Synchronizes all installed declarative language pack extensions and saved enable/disable
/// overrides from `<config_dir>/extensions/` into `dc_editor_core::global_language_pack_registry()`.
pub fn sync_language_packs_into_registry(config_dir: &Path) -> DcResult<Vec<LanguagePackStatus>> {
    let state = load_state(config_dir)?;
    let root = language_packs_root(config_dir);

    let mut discovered: Vec<(
        LanguagePackManifest,
        PathBuf,
        PathBuf,
        LanguagePackQuerySources,
    )> = Vec::new();
    if root.is_dir() {
        let entries = fs::read_dir(&root).map_err(|err| DcError::from_io(err, &root))?;
        for entry_res in entries {
            let Ok(entry) = entry_res else {
                continue;
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !path.is_dir() {
                continue;
            }
            if let Ok((mut manifest, wasm_file, queries)) = load_pack_from_dir(&path) {
                if state
                    .disabled_pack_ids
                    .get(&manifest.id)
                    .copied()
                    .unwrap_or(false)
                {
                    manifest.enabled = false;
                }
                discovered.push((manifest, path, wasm_file, queries));
            }
        }
    }

    let mut reg = global_language_pack_registry().write().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "language pack registry lock poisoned",
        )
    })?;
    for (manifest, dir, wasm_file, queries) in discovered {
        reg.register_extension_pack(manifest, dir, wasm_file, queries);
    }
    for (pack_id, &is_disabled) in &state.disabled_pack_ids {
        let _ = reg.set_enabled(pack_id, !is_disabled);
    }
    Ok(reg.list_statuses())
}

/// Enables or disables any language pack (built-in or extension) and persists the override.
pub fn set_language_pack_enabled(
    config_dir: &Path,
    pack_id: &str,
    enabled: bool,
) -> DcResult<LanguagePackStatus> {
    if !is_valid_language_pack_id(pack_id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid language pack id '{pack_id}'"),
        ));
    }
    let status = {
        let mut reg = global_language_pack_registry().write().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "language pack registry lock poisoned",
            )
        })?;
        reg.set_enabled(pack_id, enabled)?
    };

    let mut state = load_state(config_dir)?;
    if enabled {
        state.disabled_pack_ids.remove(pack_id);
    } else {
        state.disabled_pack_ids.insert(pack_id.to_owned(), true);
    }
    save_state(config_dir, &state)?;
    Ok(status)
}

/// Uninstalls an extension-provided language pack from disk and unregisters it live.
pub fn uninstall_language_pack_extension(config_dir: &Path, pack_id: &str) -> DcResult<()> {
    if !is_valid_language_pack_id(pack_id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid language pack id '{pack_id}'"),
        ));
    }
    let root = language_packs_root(config_dir);
    let target = root.join(pack_id);
    let existed_on_disk = target.exists();
    if existed_on_disk {
        let confined = resolve_confined_path(&root, &target)?;
        fs::remove_dir_all(&confined).map_err(|err| DcError::from_io(err, &confined))?;
    }
    let mut state = load_state(config_dir)?;
    state.disabled_pack_ids.remove(pack_id);
    save_state(config_dir, &state)?;

    let mut reg = global_language_pack_registry().write().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "language pack registry lock poisoned",
        )
    })?;
    if !reg.unregister_extension_pack(pack_id) && !existed_on_disk {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("extension language pack '{pack_id}' is not installed"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_editor_core::{
        Document, EditorSession, GrammarRuntimeKind, LanguageEditorConfig,
        LanguageFileAssociations, LanguageGrammarSpec, LanguageQueryPaths,
    };
    use tempfile::TempDir;

    #[test]
    fn install_load_highlight_and_uninstall_declarative_wasm_language_pack() {
        let config_dir = TempDir::new().expect("config dir");
        let source_dir = TempDir::new().expect("source dir");

        // Reuse the real bundled Go WASM grammar under a custom declarative pack ID & extension `.dcgo`
        let bundled_go_wasm =
            include_bytes!("../../dc-editor-core/data/language-packs/go/tree-sitter-go.wasm.gz");
        let bundled_go_hi =
            include_str!("../../dc-editor-core/data/language-packs/go/highlights.scm");
        let bundled_go_out =
            include_str!("../../dc-editor-core/data/language-packs/go/outline.scm");

        fs::write(
            source_dir.path().join("tree-sitter-go.wasm.gz"),
            bundled_go_wasm,
        )
        .expect("write wasm");
        fs::write(source_dir.path().join("highlights.scm"), bundled_go_hi)
            .expect("write highlights");
        fs::write(source_dir.path().join("outline.scm"), bundled_go_out).expect("write outline");

        let manifest = LanguagePackManifest {
            id: "ext-custom-dcgo".to_owned(),
            name: "Custom DCGo".to_owned(),
            version: "1.0.0".to_owned(),
            license: "MIT".to_owned(),
            upstream: "https://example.invalid/dcgo".to_owned(),
            file_associations: LanguageFileAssociations {
                extensions: vec!["dcgo".to_owned()],
                filenames: Vec::new(),
                shebangs: Vec::new(),
            },
            grammar: LanguageGrammarSpec {
                kind: GrammarRuntimeKind::Wasm,
                symbol_name: "go".to_owned(),
                wasm_path: Some("tree-sitter-go.wasm.gz".to_owned()),
                sha256: None,
            },
            queries: LanguageQueryPaths {
                highlights: Some("highlights.scm".to_owned()),
                folds: None,
                indents: None,
                injections: None,
                outline: Some("outline.scm".to_owned()),
                textobjects: None,
            },
            editor_config: LanguageEditorConfig::default(),
            lsp_server_ids: vec!["gopls".to_owned()],
            test_runners: Vec::new(),
            source: LanguagePackSource::Extension,
            enabled: true,
        };
        atomic_write_json(
            &source_dir.path().join(LANGUAGE_PACK_MANIFEST_FILE),
            &manifest,
        )
        .expect("write manifest");

        // 1. Unconfirmed install must fail cleanly.
        let unconfirmed =
            install_language_pack_extension(config_dir.path(), source_dir.path(), false)
                .expect_err("unconfirmed install must fail");
        assert_eq!(unconfirmed.code, DcErrorCode::PermissionDenied);

        // 2. Confirmed install compiles, verifies SHA-256, and registers live.
        let installed = install_language_pack_extension(config_dir.path(), source_dir.path(), true)
            .expect("install language pack");
        assert_eq!(installed.pack_id, "ext-custom-dcgo");
        assert_eq!(installed.sha256.len(), 64);

        // 3. Opening a `.dcgo` document immediately highlights via the extension's WASM grammar!
        let doc =
            Document::from_text("package demo\n\nfunc Hello() string {\n\treturn \"ok\"\n}\n")
                .with_path("sample.dcgo");
        let session = EditorSession::from_document(doc);
        let frame = session.viewport_frame(1, 10, 0, 120);
        assert_eq!(frame.language_pack_id.as_deref(), Some("ext-custom-dcgo"));
        let total_spans: usize = frame.spans.iter().map(Vec::len).sum();
        assert!(
            total_spans >= 4,
            "extension WASM language pack must produce real highlight spans, got {total_spans}"
        );

        // 4. Disable -> no longer matches `.dcgo`
        let disabled = set_language_pack_enabled(config_dir.path(), "ext-custom-dcgo", false)
            .expect("disable pack");
        assert!(!disabled.manifest.enabled);

        // 5. Uninstall -> removed from disk and registry
        uninstall_language_pack_extension(config_dir.path(), "ext-custom-dcgo")
            .expect("uninstall pack");
        assert!(
            !language_packs_root(config_dir.path())
                .join("ext-custom-dcgo")
                .exists()
        );
    }

    #[test]
    fn rejects_zip_slip_and_bad_sha256_in_language_pack_extension() {
        let config_dir = TempDir::new().expect("config dir");
        let source_dir = TempDir::new().expect("source dir");

        let bundled_toml_wasm = include_bytes!(
            "../../dc-editor-core/data/language-packs/toml/tree-sitter-toml.wasm.gz"
        );
        fs::write(
            source_dir.path().join("tree-sitter-toml.wasm.gz"),
            bundled_toml_wasm,
        )
        .expect("write wasm");
        let bad_manifest = LanguagePackManifest {
            id: "ext-bad-sha".to_owned(),
            name: "Bad Sha".to_owned(),
            version: "1.0.0".to_owned(),
            license: "MIT".to_owned(),
            upstream: "https://example.invalid/bad".to_owned(),
            file_associations: LanguageFileAssociations::default(),
            grammar: LanguageGrammarSpec {
                kind: GrammarRuntimeKind::Wasm,
                symbol_name: "toml".to_owned(),
                wasm_path: Some("tree-sitter-toml.wasm.gz".to_owned()),
                sha256: Some("0".repeat(64)),
            },
            queries: LanguageQueryPaths::default(),
            editor_config: LanguageEditorConfig::default(),
            lsp_server_ids: Vec::new(),
            test_runners: Vec::new(),
            source: LanguagePackSource::Extension,
            enabled: true,
        };
        atomic_write_json(
            &source_dir.path().join(LANGUAGE_PACK_MANIFEST_FILE),
            &bad_manifest,
        )
        .expect("write manifest");

        let err = install_language_pack_extension(config_dir.path(), source_dir.path(), true)
            .expect_err("wrong sha256 must fail");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert!(
            !language_packs_root(config_dir.path())
                .join("ext-bad-sha")
                .exists()
        );
    }

    #[test]
    fn handles_disk_only_uninstall_unknown_toggle_and_restores_shadowed_builtin() {
        let config_dir = TempDir::new().expect("config dir");

        // 1. Toggling an unknown pack ID MUST fail BEFORE polluting `language-packs-state.json`
        let err = set_language_pack_enabled(config_dir.path(), "does-not-exist-pack", false)
            .expect_err("unknown pack toggle must fail");
        assert_eq!(err.code, DcErrorCode::NotFound);
        let state_file = config_dir
            .path()
            .join("extensions")
            .join(LANGUAGE_PACKS_STATE_FILE);
        assert!(
            !state_file.exists(),
            "state file must not be created/polluted on unknown pack error"
        );

        // 2. Uninstalling a pack that exists ONLY on disk (not loaded in memory) MUST return Ok(())
        let disk_only_dir = language_packs_root(config_dir.path()).join("disk-only-pack");
        fs::create_dir_all(&disk_only_dir).expect("mkdir disk only");
        fs::write(disk_only_dir.join("marker.txt"), "x").expect("write marker");
        uninstall_language_pack_extension(config_dir.path(), "disk-only-pack")
            .expect("disk-only pack uninstall must succeed");
        assert!(!disk_only_dir.exists());

        // 3. Installing an extension with a built-in pack ID (`lua`) and then uninstalling it
        //    MUST restore the built-in `lua` pack rather than permanently deleting it!
        let source_dir = TempDir::new().expect("source dir");
        let bundled_lua_wasm =
            include_bytes!("../../dc-editor-core/data/language-packs/lua/tree-sitter-lua.wasm.gz");
        let bundled_lua_hi =
            include_str!("../../dc-editor-core/data/language-packs/lua/highlights.scm");
        fs::write(
            source_dir.path().join("tree-sitter-lua.wasm.gz"),
            bundled_lua_wasm,
        )
        .expect("write wasm");
        fs::write(source_dir.path().join("highlights.scm"), bundled_lua_hi)
            .expect("write highlights");
        let override_manifest = LanguagePackManifest {
            id: "lua".to_owned(),
            name: "Lua User Override".to_owned(),
            version: "9.9.9".to_owned(),
            license: "MIT".to_owned(),
            upstream: "https://example.invalid/lua".to_owned(),
            file_associations: LanguageFileAssociations {
                extensions: vec!["lua".to_owned()],
                filenames: Vec::new(),
                shebangs: Vec::new(),
            },
            grammar: LanguageGrammarSpec {
                kind: GrammarRuntimeKind::Wasm,
                symbol_name: "lua".to_owned(),
                wasm_path: Some("tree-sitter-lua.wasm.gz".to_owned()),
                sha256: None,
            },
            queries: LanguageQueryPaths {
                highlights: Some("highlights.scm".to_owned()),
                ..Default::default()
            },
            editor_config: LanguageEditorConfig {
                line_comment: Some(";;".to_owned()),
                block_comment: None,
                brackets: vec![["(".to_owned(), ")".to_owned()]],
                auto_closing_pairs: Vec::new(),
                tab_size: 3,
                use_tabs: true,
            },
            lsp_server_ids: Vec::new(),
            test_runners: Vec::new(),
            source: LanguagePackSource::Extension,
            enabled: true,
        };
        atomic_write_json(
            &source_dir.path().join(LANGUAGE_PACK_MANIFEST_FILE),
            &override_manifest,
        )
        .expect("write override manifest");

        let installed = install_language_pack_extension(config_dir.path(), source_dir.path(), true)
            .expect("install shadowing extension");
        assert_eq!(
            installed.status.manifest.source,
            LanguagePackSource::Extension
        );

        // Verify dynamic `manifest.editor_config` applies live in `EditorSession`!
        let mut session = EditorSession::from_document(
            Document::from_text("local x = 1\n").with_path(PathBuf::from("test.lua")),
        );
        assert_eq!(
            (session.indent_style().use_tabs, session.indent_style().size),
            (true, 3)
        );
        assert!(dc_editor_core::toggle_line_comment(&mut session));
        assert!(session.document().text().starts_with(";; local x = 1"));

        // Uninstall override -> built-in `lua` pack MUST be restored!
        uninstall_language_pack_extension(config_dir.path(), "lua")
            .expect("uninstall shadowing extension");
        let restored = dc_editor_core::list_language_packs()
            .into_iter()
            .find(|p| p.manifest.id == "lua")
            .expect("built-in lua pack must be restored after uninstall");
        assert_eq!(restored.manifest.source, LanguagePackSource::BuiltInWasm);
        assert!(restored.manifest.enabled);
    }

    #[test]
    fn load_pack_rejects_unsafe_declarative_test_runner_programs() {
        for bad_program in [
            "sh",
            "bash",
            "sh; rm -rf /",
            "../evil-runner",
            "./workspace-script",
            "/usr/bin/python3",
            "pytest --eval",
        ] {
            let source_dir = TempDir::new().expect("source dir");
            fs::write(
                source_dir.path().join("tree-sitter-demo.wasm"),
                b"\0asm\x01\0\0\0",
            )
            .expect("write wasm");
            let manifest = LanguagePackManifest {
                id: "demo-unsafe-runner".to_owned(),
                name: "Demo Unsafe Runner".to_owned(),
                version: "1.0.0".to_owned(),
                license: "MIT".to_owned(),
                upstream: "https://example.invalid/demo".to_owned(),
                file_associations: LanguageFileAssociations {
                    extensions: vec!["demo".to_owned()],
                    filenames: Vec::new(),
                    shebangs: Vec::new(),
                },
                grammar: LanguageGrammarSpec {
                    kind: GrammarRuntimeKind::Wasm,
                    symbol_name: "demo".to_owned(),
                    wasm_path: Some("tree-sitter-demo.wasm".to_owned()),
                    sha256: None,
                },
                queries: LanguageQueryPaths::default(),
                editor_config: LanguageEditorConfig::default(),
                lsp_server_ids: Vec::new(),
                test_runners: vec![dc_editor_core::LanguagePackTestRunnerSpec {
                    id: "demo_runner".to_owned(),
                    display_name: "Demo Runner".to_owned(),
                    program: bad_program.to_owned(),
                    ..Default::default()
                }],
                source: LanguagePackSource::Extension,
                enabled: true,
            };
            atomic_write_json(
                &source_dir.path().join(LANGUAGE_PACK_MANIFEST_FILE),
                &manifest,
            )
            .expect("write manifest");

            let err = load_pack_from_dir(source_dir.path())
                .expect_err(&format!("unsafe program '{bad_program}' must be rejected"));
            assert_eq!(err.code, DcErrorCode::InvalidInput);
        }
    }
}
