//! Data-driven Language Packs and Tree-sitter WASM runtime (`crates/dc-editor-core`).
//!
//! Supports:
//! - Declarative [`LanguagePackManifest`] describing file associations (extensions, filenames,
//!   shebangs), grammar bytecode (`.wasm` / `.wasm.gz`), queries (`highlights.scm`, `folds.scm`,
//!   `indents.scm`, `injections.scm`, `outline.scm`, `textobjects.scm`), editor comment/bracket
//!   config, and associated LSP server IDs.
//! - Real Tree-sitter WASM runtime via `tree_sitter::WasmStore` (`wasmtime` + Cranelift JIT)
//!   with lazy compilation, SHA-256 verification, in-memory caching, and thread-local WASM
//!   parser pooling.
//! - 19 bundled WASM language packs (Go, C, C++, C#, PHP, Ruby, Kotlin, Swift, Bash, YAML, TOML,
//!   Dockerfile, Vue, Svelte, GraphQL, Lua, Zig, Terraform/HCL, Protobuf) plus metadata for the
//!   10 compiled-in native grammars and dynamic extension packs registered via `dc-ext`.

use crate::ast::{AstNode, AstNodeKind};
use crate::folding::{FoldKind, FoldRange};
use crate::highlight::{HighlightSpan, LanguageId, TokenKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use tree_sitter::{Language, Parser, Query, QueryCursor, StreamingIterator, Tree, WasmStore};

mod builtins;
mod queries;
mod registry;
#[cfg(test)]
mod tests;

pub use builtins::{
    BUNDLED_WASM_PACK_IDS, is_wasm_builtin_language, language_id_for_pack_id,
    pack_id_for_language_id,
};
pub use queries::{
    capture_name_to_token_kind, extract_ast_nodes_with_pack_query, extract_folds_with_pack_query,
    extract_outline_symbols_for_pack, extract_outline_symbols_with_pack_query,
    highlight_line_str_with_pack_query, highlight_line_with_pack_query,
};
pub use registry::{
    detect_language_pack_id_for_path, editor_config_for_pack, get_or_load_wasm_pack,
    global_language_pack_registry, list_language_packs, parse_rope_with_wasm_pack,
    parse_str_with_wasm_pack, suggest_language_pack_for_path,
};

/// Maximum decompressed WASM grammar size permitted (32 MiB).
pub const MAX_WASM_GRAMMAR_BYTES: usize = 32 * 1024 * 1024;

/// Runtime mechanism supplying a language pack's Tree-sitter grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum GrammarRuntimeKind {
    Native,
    Wasm,
}

/// Origin of a registered language pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LanguagePackSource {
    BuiltInNative,
    BuiltInWasm,
    Extension,
}

/// File matching rules for a language pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageFileAssociations {
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
    #[serde(default)]
    pub shebangs: Vec<String>,
}

/// Grammar location, symbol name, and integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageGrammarSpec {
    pub kind: GrammarRuntimeKind,
    pub symbol_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub wasm_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sha256: Option<String>,
}

pub use crate::language_pack_runners::{
    LanguageEditorConfig, LanguagePackTestRunnerSpec, LanguageQueryPaths,
    validate_declarative_runner_id, validate_declarative_runner_program,
    validate_language_pack_test_runner,
};

/// Complete declarative manifest for a Dev Commander language pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePackManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub upstream: String,
    #[serde(default)]
    pub file_associations: LanguageFileAssociations,
    pub grammar: LanguageGrammarSpec,
    #[serde(default)]
    pub queries: LanguageQueryPaths,
    #[serde(default)]
    pub editor_config: LanguageEditorConfig,
    #[serde(default)]
    pub lsp_server_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_runners: Vec<LanguagePackTestRunnerSpec>,
    #[serde(default = "default_extension_source")]
    pub source: LanguagePackSource,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_extension_source() -> LanguagePackSource {
    LanguagePackSource::Extension
}

fn default_true() -> bool {
    true
}

/// Runtime status summary of a language pack returned to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePackStatus {
    pub manifest: LanguagePackManifest,
    pub loaded: bool,
    pub has_highlights_query: bool,
    pub has_folds_query: bool,
    pub has_outline_query: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub install_dir: Option<String>,
}

/// Recommendation returned when opening a file whose type has no active language pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePackSuggestion {
    pub file_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub extension: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub active_pack_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub disabled_pack_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub suggested_pack_name: Option<String>,
    pub can_install_via_extensions: bool,
    pub message: String,
}

/// Generic outline/symbol record extracted from a language pack's `outline.scm` query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackOutlineSymbol {
    pub name: String,
    pub kind: String,
    pub signature: String,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub start_byte: usize,
    pub end_byte: usize,
}

/// Raw query texts loaded from embedded assets or an extension directory.
#[derive(Debug, Clone, Default)]
pub struct LanguagePackQuerySources {
    pub highlights: Option<String>,
    pub folds: Option<String>,
    pub indents: Option<String>,
    pub injections: Option<String>,
    pub outline: Option<String>,
    pub textobjects: Option<String>,
}

/// Backing payload for a registered language pack (embedded bytes or disk path).
#[derive(Debug, Clone)]
pub enum LanguagePackPayload {
    Native(LanguageId),
    EmbeddedWasm {
        wasm_gz: &'static [u8],
        queries: LanguagePackQuerySources,
    },
    DiskWasm {
        install_dir: PathBuf,
        wasm_file: PathBuf,
        queries: LanguagePackQuerySources,
    },
}

/// Compiled Tree-sitter `Language` and pre-compiled `Query` objects cached per pack ID.
pub struct CompiledLanguagePack {
    pub id: String,
    pub language: Language,
    pub highlights: Option<Query>,
    pub folds: Option<Query>,
    pub indents: Option<Query>,
    pub injections: Option<Query>,
    pub outline: Option<Query>,
    pub textobjects: Option<Query>,
}

impl std::fmt::Debug for CompiledLanguagePack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledLanguagePack")
            .field("id", &self.id)
            .field("is_wasm", &self.language.is_wasm())
            .field("has_highlights", &self.highlights.is_some())
            .field("has_folds", &self.folds.is_some())
            .field("has_outline", &self.outline.is_some())
            .finish()
    }
}

#[derive(Clone)]
struct RegisteredPackEntry {
    manifest: LanguagePackManifest,
    payload: LanguagePackPayload,
}

/// Registry owning all language pack manifests and lazily compiled Tree-sitter WASM grammars.
pub struct LanguagePackRegistry {
    builtins: BTreeMap<String, RegisteredPackEntry>,
    packs: BTreeMap<String, RegisteredPackEntry>,
    compiled: HashMap<String, Arc<CompiledLanguagePack>>,
}

static WASMTIME_ENGINE: OnceLock<tree_sitter::wasmtime::Engine> = OnceLock::new();
static GLOBAL_REGISTRY: OnceLock<RwLock<LanguagePackRegistry>> = OnceLock::new();

fn shared_wasm_engine() -> &'static tree_sitter::wasmtime::Engine {
    WASMTIME_ENGINE.get_or_init(tree_sitter::wasmtime::Engine::default)
}

thread_local! {
    static THREAD_WASM_PARSER: RefCell<Option<Parser>> = const { RefCell::new(None) };
}

/// Executes `f` with a thread-local `tree_sitter::Parser` configured with a persistent
/// `WasmStore` sharing the global `wasmtime::Engine`.
pub fn with_wasm_parser<T, F>(language: &Language, f: F) -> DcResult<T>
where
    F: FnOnce(&mut Parser) -> T,
{
    THREAD_WASM_PARSER.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            let mut parser = Parser::new();
            let store = WasmStore::new(shared_wasm_engine()).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("failed to initialize tree-sitter WasmStore: {err}"),
                )
            })?;
            parser.set_wasm_store(store).map_err(|err| {
                DcError::new(
                    DcErrorCode::Internal,
                    format!("failed to attach WasmStore to parser: {err}"),
                )
            })?;
            *guard = Some(parser);
        }
        let parser = guard.as_mut().ok_or_else(|| {
            DcError::new(DcErrorCode::Internal, "thread-local parser unavailable")
        })?;
        parser.set_language(language).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("failed to bind tree-sitter language to parser: {err}"),
            )
        })?;
        Ok(f(parser))
    })
}

/// Computes lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Decompresses a `.wasm.gz` payload with a strict upper bound (`MAX_WASM_GRAMMAR_BYTES`).
pub fn decompress_wasm_bytes(raw: &[u8]) -> DcResult<Vec<u8>> {
    // Gzip magic bytes: 0x1f 0x8b
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let decoder = GzDecoder::new(raw);
        let mut limited = decoder.take((MAX_WASM_GRAMMAR_BYTES + 1) as u64);
        let mut out = Vec::new();
        limited.read_to_end(&mut out).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("failed to decompress WASM grammar: {err}"),
            )
        })?;
        if out.len() > MAX_WASM_GRAMMAR_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("decompressed WASM grammar exceeds {MAX_WASM_GRAMMAR_BYTES} bytes"),
            ));
        }
        Ok(out)
    } else {
        if raw.len() > MAX_WASM_GRAMMAR_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("WASM grammar exceeds {MAX_WASM_GRAMMAR_BYTES} bytes"),
            ));
        }
        Ok(raw.to_vec())
    }
}

fn compile_wasm_pack(
    manifest: &LanguagePackManifest,
    raw_bytes: &[u8],
    queries: &LanguagePackQuerySources,
) -> DcResult<CompiledLanguagePack> {
    let wasm_bytes = decompress_wasm_bytes(raw_bytes)?;
    if let Some(expected_sha) = manifest
        .grammar
        .sha256
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let actual_sha = sha256_hex(&wasm_bytes);
        if !actual_sha.eq_ignore_ascii_case(expected_sha.trim()) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "SHA-256 mismatch for WASM grammar '{}': expected {}, got {}",
                    manifest.id, expected_sha, actual_sha
                ),
            ));
        }
    }

    let mut store = WasmStore::new(shared_wasm_engine()).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!(
                "failed to create WasmStore for language pack '{}': {err}",
                manifest.id
            ),
        )
    })?;
    let language = store
        .load_language(&manifest.grammar.symbol_name, &wasm_bytes)
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "failed to load WASM grammar '{}' (symbol '{}'): {err}",
                    manifest.id, manifest.grammar.symbol_name
                ),
            )
        })?;

    let compile_opt = |kind: &str, src: &Option<String>| -> DcResult<Option<Query>> {
        match src.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(q) => Query::new(&language, q).map(Some).map_err(|err| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "failed to compile {kind} query for language pack '{}': {err}",
                        manifest.id
                    ),
                )
            }),
            None => Ok(None),
        }
    };

    let highlights = compile_opt("highlights", &queries.highlights)?;
    let folds = compile_opt("folds", &queries.folds)?;
    let indents = compile_opt("indents", &queries.indents)?;
    let injections = compile_opt("injections", &queries.injections)?;
    let outline = compile_opt("outline", &queries.outline)?;
    let textobjects = compile_opt("textobjects", &queries.textobjects)?;

    Ok(CompiledLanguagePack {
        id: manifest.id.clone(),
        language,
        highlights,
        folds,
        indents,
        injections,
        outline,
        textobjects,
    })
}

/// Validates a WASM grammar and its queries without mutating the global registry.
/// Used by `dc-ext` before committing an extension language pack installation.
pub fn validate_wasm_language_pack(
    manifest: &LanguagePackManifest,
    raw_wasm_bytes: &[u8],
    queries: &LanguagePackQuerySources,
) -> DcResult<()> {
    let _ = compile_wasm_pack(manifest, raw_wasm_bytes, queries)?;
    Ok(())
}
