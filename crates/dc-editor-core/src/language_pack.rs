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

/// Relative paths to Tree-sitter `.scm` query files in a language pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageQueryPaths {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub highlights: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub folds: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub indents: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub injections: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub outline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub textobjects: Option<String>,
}

/// Editor configuration contributed by a language pack (comments, brackets, indentation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LanguageEditorConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line_comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub block_comment: Option<[String; 2]>,
    #[serde(default)]
    pub brackets: Vec<[String; 2]>,
    #[serde(default)]
    pub auto_closing_pairs: Vec<[String; 2]>,
    #[serde(default = "default_tab_size")]
    pub tab_size: usize,
    #[serde(default)]
    pub use_tabs: bool,
}

fn default_tab_size() -> usize {
    4
}

impl Default for LanguageEditorConfig {
    fn default() -> Self {
        Self {
            line_comment: Some("//".to_owned()),
            block_comment: Some(["/*".to_owned(), "*/".to_owned()]),
            brackets: vec![
                ["{".to_owned(), "}".to_owned()],
                ["[".to_owned(), "]".to_owned()],
                ["(".to_owned(), ")".to_owned()],
            ],
            auto_closing_pairs: vec![
                ["{".to_owned(), "}".to_owned()],
                ["[".to_owned(), "]".to_owned()],
                ["(".to_owned(), ")".to_owned()],
                ["\"".to_owned(), "\"".to_owned()],
            ],
            tab_size: 4,
            use_tabs: false,
        }
    }
}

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

/// Maps a built-in `LanguageId` to its canonical language pack ID (when backed by a pack).
#[must_use]
pub const fn pack_id_for_language_id(lang: LanguageId) -> Option<&'static str> {
    match lang {
        LanguageId::TypeScript => Some("typescript"),
        LanguageId::JavaScript => Some("javascript"),
        LanguageId::Java => Some("java"),
        LanguageId::Rust => Some("rust"),
        LanguageId::Python => Some("python"),
        LanguageId::Sql => Some("sql"),
        LanguageId::Json => Some("json"),
        LanguageId::Html => Some("html"),
        LanguageId::Css => Some("css"),
        LanguageId::Markdown => Some("markdown"),
        LanguageId::Go => Some("go"),
        LanguageId::C => Some("c"),
        LanguageId::Cpp => Some("cpp"),
        LanguageId::CSharp => Some("csharp"),
        LanguageId::Php => Some("php"),
        LanguageId::Ruby => Some("ruby"),
        LanguageId::Kotlin => Some("kotlin"),
        LanguageId::Swift => Some("swift"),
        LanguageId::Bash => Some("bash"),
        LanguageId::Yaml => Some("yaml"),
        LanguageId::Toml => Some("toml"),
        LanguageId::Dockerfile => Some("dockerfile"),
        LanguageId::Vue => Some("vue"),
        LanguageId::Svelte => Some("svelte"),
        LanguageId::GraphQl => Some("graphql"),
        LanguageId::Lua => Some("lua"),
        LanguageId::Zig => Some("zig"),
        LanguageId::Hcl => Some("hcl"),
        LanguageId::Protobuf => Some("protobuf"),
        LanguageId::Xml | LanguageId::Http | LanguageId::PlainText => None,
    }
}

/// Maps a canonical language pack ID back to a built-in `LanguageId` when applicable.
#[must_use]
pub fn language_id_for_pack_id(pack_id: &str) -> LanguageId {
    match pack_id.to_ascii_lowercase().as_str() {
        "typescript" | "typescriptreact" | "ts" | "tsx" => LanguageId::TypeScript,
        "javascript" | "javascriptreact" | "js" | "jsx" => LanguageId::JavaScript,
        "java" => LanguageId::Java,
        "rust" | "rs" => LanguageId::Rust,
        "python" | "py" => LanguageId::Python,
        "sql" => LanguageId::Sql,
        "json" | "jsonc" => LanguageId::Json,
        "xml" => LanguageId::Xml,
        "html" => LanguageId::Html,
        "css" | "scss" | "less" => LanguageId::Css,
        "markdown" | "md" => LanguageId::Markdown,
        "http" => LanguageId::Http,
        "go" | "golang" => LanguageId::Go,
        "c" => LanguageId::C,
        "cpp" | "c++" | "cxx" => LanguageId::Cpp,
        "csharp" | "c_sharp" | "cs" => LanguageId::CSharp,
        "php" => LanguageId::Php,
        "ruby" | "rb" => LanguageId::Ruby,
        "kotlin" | "kt" => LanguageId::Kotlin,
        "swift" => LanguageId::Swift,
        "bash" | "sh" | "shell" | "shellscript" | "zsh" => LanguageId::Bash,
        "yaml" | "yml" => LanguageId::Yaml,
        "toml" => LanguageId::Toml,
        "dockerfile" | "containerfile" => LanguageId::Dockerfile,
        "vue" => LanguageId::Vue,
        "svelte" => LanguageId::Svelte,
        "graphql" | "gql" => LanguageId::GraphQl,
        "lua" => LanguageId::Lua,
        "zig" => LanguageId::Zig,
        "hcl" | "terraform" | "tf" => LanguageId::Hcl,
        "protobuf" | "proto" => LanguageId::Protobuf,
        _ => LanguageId::PlainText,
    }
}

/// Returns `true` when `lang` is backed by a WASM language pack rather than a native crate.
#[must_use]
pub const fn is_wasm_builtin_language(lang: LanguageId) -> bool {
    matches!(
        lang,
        LanguageId::Go
            | LanguageId::C
            | LanguageId::Cpp
            | LanguageId::CSharp
            | LanguageId::Php
            | LanguageId::Ruby
            | LanguageId::Kotlin
            | LanguageId::Swift
            | LanguageId::Bash
            | LanguageId::Yaml
            | LanguageId::Toml
            | LanguageId::Dockerfile
            | LanguageId::Vue
            | LanguageId::Svelte
            | LanguageId::GraphQl
            | LanguageId::Lua
            | LanguageId::Zig
            | LanguageId::Hcl
            | LanguageId::Protobuf
    )
}

/// The 19 bundled WASM language pack IDs required by Prompt 019.
pub const BUNDLED_WASM_PACK_IDS: &[&str] = &[
    "go",
    "c",
    "cpp",
    "csharp",
    "php",
    "ruby",
    "kotlin",
    "swift",
    "bash",
    "yaml",
    "toml",
    "dockerfile",
    "vue",
    "svelte",
    "graphql",
    "lua",
    "zig",
    "hcl",
    "protobuf",
];

fn parse_embedded_manifest(raw: &str) -> Option<LanguagePackManifest> {
    serde_json::from_str(raw).ok()
}

struct NativePackSpec<'a> {
    id: &'a str,
    name: &'a str,
    lang: LanguageId,
    extensions: &'a [&'a str],
    shebangs: &'a [&'a str],
    lsp_server_ids: &'a [&'a str],
    upstream: &'a str,
}

fn native_pack_entry(spec: NativePackSpec<'_>) -> (String, RegisteredPackEntry) {
    let comment_style = crate::extras::comment_style_for(spec.lang);
    let default_indent = crate::session::IndentStyle::default_for_language(spec.lang);
    let editor_config = LanguageEditorConfig {
        line_comment: comment_style.line.map(str::to_owned),
        block_comment: comment_style
            .block
            .map(|(open, close)| [open.to_owned(), close.to_owned()]),
        tab_size: usize::from(default_indent.size),
        use_tabs: default_indent.use_tabs,
        ..LanguageEditorConfig::default()
    };

    let manifest = LanguagePackManifest {
        id: spec.id.to_owned(),
        name: spec.name.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        license: "MIT".to_owned(),
        upstream: spec.upstream.to_owned(),
        file_associations: LanguageFileAssociations {
            extensions: spec.extensions.iter().map(|s| (*s).to_owned()).collect(),
            filenames: Vec::new(),
            shebangs: spec.shebangs.iter().map(|s| (*s).to_owned()).collect(),
        },
        grammar: LanguageGrammarSpec {
            kind: GrammarRuntimeKind::Native,
            symbol_name: spec.id.to_owned(),
            wasm_path: None,
            sha256: None,
        },
        queries: LanguageQueryPaths::default(),
        editor_config,
        lsp_server_ids: spec
            .lsp_server_ids
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        source: LanguagePackSource::BuiltInNative,
        enabled: true,
    };
    (
        spec.id.to_owned(),
        RegisteredPackEntry {
            manifest,
            payload: LanguagePackPayload::Native(spec.lang),
        },
    )
}

macro_rules! register_embedded_wasm_pack {
    (
        $map:expr,
        dir: $dir:literal,
        wasm: $wasm:literal,
        highlights: $hi:expr,
        folds: $fo:expr,
        indents: $ind:expr,
        injections: $inj:expr,
        outline: $out:expr,
        textobjects: $to:expr
    ) => {
        if let Some(manifest) = parse_embedded_manifest(include_str!(concat!(
            "../data/language-packs/",
            $dir,
            "/manifest.json"
        ))) {
            $map.insert(
                manifest.id.clone(),
                RegisteredPackEntry {
                    manifest,
                    payload: LanguagePackPayload::EmbeddedWasm {
                        wasm_gz: include_bytes!(concat!(
                            "../data/language-packs/",
                            $dir,
                            "/",
                            $wasm
                        )),
                        queries: LanguagePackQuerySources {
                            highlights: $hi.map(str::to_owned),
                            folds: $fo.map(str::to_owned),
                            indents: $ind.map(str::to_owned),
                            injections: $inj.map(str::to_owned),
                            outline: $out.map(str::to_owned),
                            textobjects: $to.map(str::to_owned),
                        },
                    },
                },
            );
        }
    };
}

impl LanguagePackRegistry {
    /// Creates a registry populated with all 10 native built-in and 19 bundled WASM language packs.
    pub fn with_builtins() -> Self {
        let mut packs: BTreeMap<String, RegisteredPackEntry> = BTreeMap::new();

        // 10 compiled-in native grammars
        for spec in [
            NativePackSpec {
                id: "typescript",
                name: "TypeScript / TSX",
                lang: LanguageId::TypeScript,
                extensions: &["ts", "mts", "cts", "tsx"],
                shebangs: &[],
                lsp_server_ids: &["vtsls", "typescript-language-server", "eslint"],
                upstream: "https://github.com/tree-sitter/tree-sitter-typescript",
            },
            NativePackSpec {
                id: "javascript",
                name: "JavaScript / JSX",
                lang: LanguageId::JavaScript,
                extensions: &["js", "mjs", "cjs", "jsx"],
                shebangs: &["node", "nodejs", "deno", "bun"],
                lsp_server_ids: &["vtsls", "typescript-language-server", "eslint"],
                upstream: "https://github.com/tree-sitter/tree-sitter-javascript",
            },
            NativePackSpec {
                id: "rust",
                name: "Rust",
                lang: LanguageId::Rust,
                extensions: &["rs"],
                shebangs: &[],
                lsp_server_ids: &["rust-analyzer"],
                upstream: "https://github.com/tree-sitter/tree-sitter-rust",
            },
            NativePackSpec {
                id: "python",
                name: "Python",
                lang: LanguageId::Python,
                extensions: &["py", "pyi", "pyw"],
                shebangs: &["python", "python3", "python2", "pypy", "pypy3"],
                lsp_server_ids: &["basedpyright", "ruff"],
                upstream: "https://github.com/tree-sitter/tree-sitter-python",
            },
            NativePackSpec {
                id: "java",
                name: "Java",
                lang: LanguageId::Java,
                extensions: &["java"],
                shebangs: &[],
                lsp_server_ids: &["jdtls"],
                upstream: "https://github.com/tree-sitter/tree-sitter-java",
            },
            NativePackSpec {
                id: "json",
                name: "JSON / JSONC",
                lang: LanguageId::Json,
                extensions: &["json", "jsonc"],
                shebangs: &[],
                lsp_server_ids: &["vscode-json-language-server"],
                upstream: "https://github.com/tree-sitter/tree-sitter-json",
            },
            NativePackSpec {
                id: "html",
                name: "HTML",
                lang: LanguageId::Html,
                extensions: &["html", "htm"],
                shebangs: &[],
                lsp_server_ids: &["vscode-html-language-server"],
                upstream: "https://github.com/tree-sitter/tree-sitter-html",
            },
            NativePackSpec {
                id: "css",
                name: "CSS / SCSS / Less",
                lang: LanguageId::Css,
                extensions: &["css", "scss", "less"],
                shebangs: &[],
                lsp_server_ids: &["vscode-css-language-server", "tailwindcss-language-server"],
                upstream: "https://github.com/tree-sitter/tree-sitter-css",
            },
            NativePackSpec {
                id: "sql",
                name: "SQL",
                lang: LanguageId::Sql,
                extensions: &["sql", "ddl", "dml"],
                shebangs: &[],
                lsp_server_ids: &["sql-language-server"],
                upstream: "https://github.com/DerekStride/tree-sitter-sql",
            },
            NativePackSpec {
                id: "markdown",
                name: "Markdown",
                lang: LanguageId::Markdown,
                extensions: &["md", "markdown", "mdx"],
                shebangs: &[],
                lsp_server_ids: &[],
                upstream: "https://github.com/tree-sitter-grammars/tree-sitter-markdown",
            },
        ] {
            let (id, entry) = native_pack_entry(spec);
            packs.insert(id, entry);
        }

        // 19 bundled WASM language packs (real tree-sitter WASM + compiled .scm queries)
        register_embedded_wasm_pack!(
            packs,
            dir: "go",
            wasm: "tree-sitter-go.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/go/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/go/folds.scm")),
            indents: Some(include_str!("../data/language-packs/go/indents.scm")),
            injections: Some(include_str!("../data/language-packs/go/injections.scm")),
            outline: Some(include_str!("../data/language-packs/go/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "c",
            wasm: "tree-sitter-c.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/c/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/c/folds.scm")),
            indents: Some(include_str!("../data/language-packs/c/indents.scm")),
            injections: Some(include_str!("../data/language-packs/c/injections.scm")),
            outline: Some(include_str!("../data/language-packs/c/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "cpp",
            wasm: "tree-sitter-cpp.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/cpp/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/cpp/folds.scm")),
            indents: Some(include_str!("../data/language-packs/cpp/indents.scm")),
            injections: Some(include_str!("../data/language-packs/cpp/injections.scm")),
            outline: Some(include_str!("../data/language-packs/cpp/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "csharp",
            wasm: "tree-sitter-c_sharp.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/csharp/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/csharp/folds.scm")),
            indents: None::<&str>,
            injections: Some(include_str!("../data/language-packs/csharp/injections.scm")),
            outline: Some(include_str!("../data/language-packs/csharp/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "php",
            wasm: "tree-sitter-php.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/php/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/php/folds.scm")),
            indents: Some(include_str!("../data/language-packs/php/indents.scm")),
            injections: Some(include_str!("../data/language-packs/php/injections.scm")),
            outline: Some(include_str!("../data/language-packs/php/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "ruby",
            wasm: "tree-sitter-ruby.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/ruby/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/ruby/folds.scm")),
            indents: Some(include_str!("../data/language-packs/ruby/indents.scm")),
            injections: Some(include_str!("../data/language-packs/ruby/injections.scm")),
            outline: Some(include_str!("../data/language-packs/ruby/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "kotlin",
            wasm: "tree-sitter-kotlin.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/kotlin/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/kotlin/folds.scm")),
            indents: None::<&str>,
            injections: Some(include_str!("../data/language-packs/kotlin/injections.scm")),
            outline: Some(include_str!("../data/language-packs/kotlin/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "swift",
            wasm: "tree-sitter-swift.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/swift/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/swift/folds.scm")),
            indents: Some(include_str!("../data/language-packs/swift/indents.scm")),
            injections: Some(include_str!("../data/language-packs/swift/injections.scm")),
            outline: Some(include_str!("../data/language-packs/swift/outline.scm")),
            textobjects: Some(include_str!("../data/language-packs/swift/textobjects.scm"))
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "bash",
            wasm: "tree-sitter-bash.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/bash/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/bash/folds.scm")),
            indents: Some(include_str!("../data/language-packs/bash/indents.scm")),
            injections: Some(include_str!("../data/language-packs/bash/injections.scm")),
            outline: Some(include_str!("../data/language-packs/bash/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "yaml",
            wasm: "tree-sitter-yaml.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/yaml/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/yaml/folds.scm")),
            indents: Some(include_str!("../data/language-packs/yaml/indents.scm")),
            injections: Some(include_str!("../data/language-packs/yaml/injections.scm")),
            outline: Some(include_str!("../data/language-packs/yaml/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "toml",
            wasm: "tree-sitter-toml.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/toml/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/toml/folds.scm")),
            indents: Some(include_str!("../data/language-packs/toml/indents.scm")),
            injections: Some(include_str!("../data/language-packs/toml/injections.scm")),
            outline: Some(include_str!("../data/language-packs/toml/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "dockerfile",
            wasm: "tree-sitter-dockerfile.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/dockerfile/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/dockerfile/folds.scm")),
            indents: None::<&str>,
            injections: Some(include_str!("../data/language-packs/dockerfile/injections.scm")),
            outline: Some(include_str!("../data/language-packs/dockerfile/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "vue",
            wasm: "tree-sitter-vue.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/vue/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/vue/folds.scm")),
            indents: Some(include_str!("../data/language-packs/vue/indents.scm")),
            injections: Some(include_str!("../data/language-packs/vue/injections.scm")),
            outline: Some(include_str!("../data/language-packs/vue/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "svelte",
            wasm: "tree-sitter-svelte.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/svelte/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/svelte/folds.scm")),
            indents: Some(include_str!("../data/language-packs/svelte/indents.scm")),
            injections: Some(include_str!("../data/language-packs/svelte/injections.scm")),
            outline: Some(include_str!("../data/language-packs/svelte/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "graphql",
            wasm: "tree-sitter-graphql.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/graphql/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/graphql/folds.scm")),
            indents: Some(include_str!("../data/language-packs/graphql/indents.scm")),
            injections: Some(include_str!("../data/language-packs/graphql/injections.scm")),
            outline: Some(include_str!("../data/language-packs/graphql/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "lua",
            wasm: "tree-sitter-lua.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/lua/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/lua/folds.scm")),
            indents: Some(include_str!("../data/language-packs/lua/indents.scm")),
            injections: Some(include_str!("../data/language-packs/lua/injections.scm")),
            outline: Some(include_str!("../data/language-packs/lua/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "zig",
            wasm: "tree-sitter-zig.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/zig/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/zig/folds.scm")),
            indents: Some(include_str!("../data/language-packs/zig/indents.scm")),
            injections: Some(include_str!("../data/language-packs/zig/injections.scm")),
            outline: Some(include_str!("../data/language-packs/zig/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "hcl",
            wasm: "tree-sitter-hcl.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/hcl/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/hcl/folds.scm")),
            indents: Some(include_str!("../data/language-packs/hcl/indents.scm")),
            injections: Some(include_str!("../data/language-packs/hcl/injections.scm")),
            outline: Some(include_str!("../data/language-packs/hcl/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "protobuf",
            wasm: "tree-sitter-proto.wasm.gz",
            highlights: Some(include_str!("../data/language-packs/protobuf/highlights.scm")),
            folds: Some(include_str!("../data/language-packs/protobuf/folds.scm")),
            indents: Some(include_str!("../data/language-packs/protobuf/indents.scm")),
            injections: Some(include_str!("../data/language-packs/protobuf/injections.scm")),
            outline: Some(include_str!("../data/language-packs/protobuf/outline.scm")),
            textobjects: None::<&str>
        );

        let builtins = packs.clone();
        Self {
            builtins,
            packs,
            compiled: HashMap::new(),
        }
    }

    /// Registers or replaces a disk-backed extension WASM language pack.
    pub fn register_extension_pack(
        &mut self,
        mut manifest: LanguagePackManifest,
        install_dir: PathBuf,
        wasm_file: PathBuf,
        queries: LanguagePackQuerySources,
    ) {
        manifest.source = LanguagePackSource::Extension;
        let id = manifest.id.clone();
        self.compiled.remove(&id);
        self.packs.insert(
            id,
            RegisteredPackEntry {
                manifest,
                payload: LanguagePackPayload::DiskWasm {
                    install_dir,
                    wasm_file,
                    queries,
                },
            },
        );
    }

    /// Unregisters an extension language pack. If the uninstalled extension shadowed a built-in
    /// pack ID, the original built-in pack is cleanly restored.
    pub fn unregister_extension_pack(&mut self, pack_id: &str) -> bool {
        if let Some(entry) = self.packs.get(pack_id)
            && entry.manifest.source == LanguagePackSource::Extension
        {
            self.packs.remove(pack_id);
            self.compiled.remove(pack_id);
            if let Some(builtin) = self.builtins.get(pack_id) {
                self.packs.insert(pack_id.to_owned(), builtin.clone());
            }
            return true;
        }
        false
    }

    /// Enables or disables any registered language pack.
    pub fn set_enabled(&mut self, pack_id: &str, enabled: bool) -> DcResult<LanguagePackStatus> {
        let entry = self.packs.get_mut(pack_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("language pack '{pack_id}' not found"),
            )
        })?;
        entry.manifest.enabled = enabled;
        if !enabled {
            self.compiled.remove(pack_id);
        }
        self.status_for(pack_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::Internal,
                format!("language pack '{pack_id}' vanished"),
            )
        })
    }

    /// Lists all registered language packs and their load state.
    #[must_use]
    pub fn list_statuses(&self) -> Vec<LanguagePackStatus> {
        self.packs
            .keys()
            .filter_map(|id| self.status_for(id))
            .collect()
    }

    #[must_use]
    pub fn status_for(&self, pack_id: &str) -> Option<LanguagePackStatus> {
        let entry = self.packs.get(pack_id)?;
        let (has_highlights, has_folds, has_outline, install_dir) = match &entry.payload {
            LanguagePackPayload::Native(_) => (true, true, true, None),
            LanguagePackPayload::EmbeddedWasm { queries, .. } => (
                queries.highlights.is_some(),
                queries.folds.is_some(),
                queries.outline.is_some(),
                None,
            ),
            LanguagePackPayload::DiskWasm {
                install_dir,
                queries,
                ..
            } => (
                queries.highlights.is_some(),
                queries.folds.is_some(),
                queries.outline.is_some(),
                Some(install_dir.to_string_lossy().into_owned()),
            ),
        };
        Some(LanguagePackStatus {
            manifest: entry.manifest.clone(),
            loaded: matches!(entry.payload, LanguagePackPayload::Native(_))
                || self.compiled.contains_key(pack_id),
            has_highlights_query: has_highlights,
            has_folds_query: has_folds,
            has_outline_query: has_outline,
            install_dir,
        })
    }

    /// Returns manifest for `pack_id` if registered.
    #[must_use]
    pub fn manifest(&self, pack_id: &str) -> Option<&LanguagePackManifest> {
        self.packs.get(pack_id).map(|e| &e.manifest)
    }

    /// Detects the best matching enabled language pack ID for a path and optional shebang line.
    #[must_use]
    pub fn detect_pack_id(&self, path: Option<&Path>, first_line: Option<&str>) -> Option<String> {
        self.match_pack_id(path, first_line, true)
    }

    fn match_pack_id(
        &self,
        path: Option<&Path>,
        first_line: Option<&str>,
        only_enabled: bool,
    ) -> Option<String> {
        if let Some(p) = path {
            let file_name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let file_name_lower = file_name.to_ascii_lowercase();
            let ext_lower = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
                .unwrap_or_default();

            // Prefer extension-installed packs over built-ins when overriding file types.
            for pass in [true, false] {
                for entry in self.packs.values() {
                    if only_enabled && !entry.manifest.enabled {
                        continue;
                    }
                    let is_ext = entry.manifest.source == LanguagePackSource::Extension;
                    if is_ext != pass {
                        continue;
                    }
                    if filename_matches(
                        &entry.manifest.file_associations.filenames,
                        &file_name_lower,
                    ) {
                        return Some(entry.manifest.id.clone());
                    }
                }
            }
            if !ext_lower.is_empty() {
                for pass in [true, false] {
                    for entry in self.packs.values() {
                        if only_enabled && !entry.manifest.enabled {
                            continue;
                        }
                        let is_ext = entry.manifest.source == LanguagePackSource::Extension;
                        if is_ext != pass {
                            continue;
                        }
                        if entry
                            .manifest
                            .file_associations
                            .extensions
                            .iter()
                            .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext_lower))
                        {
                            return Some(entry.manifest.id.clone());
                        }
                    }
                }
            }
        }

        if let Some(line) = first_line
            && let Some(interp) = extract_shebang_interpreter(line)
        {
            for entry in self.packs.values() {
                if only_enabled && !entry.manifest.enabled {
                    continue;
                }
                if entry
                    .manifest
                    .file_associations
                    .shebangs
                    .iter()
                    .any(|s| interp.eq_ignore_ascii_case(s) || interp.starts_with(&format!("{s}.")))
                {
                    return Some(entry.manifest.id.clone());
                }
            }
        }
        None
    }

    /// Returns a suggestion for a file path when no active language pack handles it.
    #[must_use]
    pub fn suggest_for_path(&self, path: &Path) -> LanguagePackSuggestion {
        let file_path = path.to_string_lossy().into_owned();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());

        if let Some(active_id) = self.match_pack_id(Some(path), None, true) {
            let name = self
                .packs
                .get(&active_id)
                .map(|p| p.manifest.name.clone())
                .unwrap_or_else(|| active_id.clone());
            return LanguagePackSuggestion {
                file_path,
                extension: ext,
                active_pack_id: Some(active_id),
                disabled_pack_id: None,
                suggested_pack_name: Some(name),
                can_install_via_extensions: false,
                message: "Active language pack matched.".to_owned(),
            };
        }

        if let Some(disabled_id) = self.match_pack_id(Some(path), None, false) {
            let name = self
                .packs
                .get(&disabled_id)
                .map(|p| p.manifest.name.clone())
                .unwrap_or_else(|| disabled_id.clone());
            return LanguagePackSuggestion {
                file_path,
                extension: ext,
                active_pack_id: None,
                disabled_pack_id: Some(disabled_id),
                suggested_pack_name: Some(name.clone()),
                can_install_via_extensions: true,
                message: format!(
                    "Language pack '{name}' is installed but disabled. Enable it to activate Tree-sitter highlighting and outline."
                ),
            };
        }

        let suggested_name = ext.as_deref().and_then(known_community_pack_name);
        let message = match (&ext, suggested_name) {
            (Some(e), Some(name)) => format!(
                "No language pack is installed for '.{e}' ({name}). Install a declarative Tree-sitter WASM language pack via Settings > Languages & LSP or Extensions."
            ),
            (Some(e), None) => format!(
                "Unknown file type '.{e}'. Install a declarative Tree-sitter WASM language pack via Extensions to enable syntax highlighting and symbol outline."
            ),
            (None, _) => {
                "No language pack matched this file. Install a declarative language pack via Extensions."
                    .to_owned()
            }
        };
        LanguagePackSuggestion {
            file_path,
            extension: ext,
            active_pack_id: None,
            disabled_pack_id: None,
            suggested_pack_name: suggested_name.map(str::to_owned),
            can_install_via_extensions: true,
            message,
        }
    }

    /// Loads (or returns cached) compiled WASM language pack for `pack_id`.
    pub fn get_or_load_wasm(
        &mut self,
        pack_id: &str,
    ) -> DcResult<Option<Arc<CompiledLanguagePack>>> {
        let Some(entry) = self.packs.get(pack_id) else {
            return Ok(None);
        };
        if !entry.manifest.enabled {
            return Ok(None);
        }
        if let Some(cached) = self.compiled.get(pack_id) {
            return Ok(Some(Arc::clone(cached)));
        }

        let compiled = match &entry.payload {
            LanguagePackPayload::Native(_) => return Ok(None),
            LanguagePackPayload::EmbeddedWasm { wasm_gz, queries } => {
                compile_wasm_pack(&entry.manifest, wasm_gz, queries)?
            }
            LanguagePackPayload::DiskWasm {
                wasm_file, queries, ..
            } => {
                let raw =
                    std::fs::read(wasm_file).map_err(|err| DcError::from_io(err, wasm_file))?;
                compile_wasm_pack(&entry.manifest, &raw, queries)?
            }
        };

        let arc = Arc::new(compiled);
        self.compiled.insert(pack_id.to_owned(), Arc::clone(&arc));
        Ok(Some(arc))
    }

    /// Clears all cached compiled WASM packs (useful for cold-load benchmarks and tests).
    pub fn clear_compiled_cache(&mut self) {
        self.compiled.clear();
    }
}

fn filename_matches(patterns: &[String], lower_name: &str) -> bool {
    for pat in patterns {
        let p = pat.to_ascii_lowercase();
        if let Some(prefix) = p.strip_suffix('*') {
            if lower_name.starts_with(prefix) {
                return true;
            }
        } else if lower_name == p {
            return true;
        }
    }
    false
}

fn extract_shebang_interpreter(first_line: &str) -> Option<String> {
    let trimmed = first_line.trim_start_matches('\u{feff}').trim();
    let rest = trimmed.strip_prefix("#!")?.trim();
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let first = *tokens.first()?;
    let bin_name = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let effective = if bin_name == "env" {
        tokens
            .iter()
            .skip(1)
            .find(|tok| !tok.starts_with('-'))
            .copied()?
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
    } else {
        bin_name
    };
    if effective.is_empty() {
        None
    } else {
        Some(effective.to_ascii_lowercase())
    }
}

fn known_community_pack_name(ext: &str) -> Option<&'static str> {
    match ext {
        "ex" | "exs" => Some("Elixir"),
        "erl" | "hrl" => Some("Erlang"),
        "dart" => Some("Dart"),
        "scala" | "sc" => Some("Scala"),
        "hs" => Some("Haskell"),
        "ml" | "mli" => Some("OCaml"),
        "nix" => Some("Nix"),
        "gleam" => Some("Gleam"),
        "astro" => Some("Astro"),
        "prisma" => Some("Prisma"),
        "sol" => Some("Solidity"),
        "r" => Some("R"),
        "jl" => Some("Julia"),
        "clj" | "cljs" => Some("Clojure"),
        "cmake" => Some("CMake"),
        _ => None,
    }
}

/// Returns a reference to the process-wide [`LanguagePackRegistry`].
pub fn global_language_pack_registry() -> &'static RwLock<LanguagePackRegistry> {
    GLOBAL_REGISTRY.get_or_init(|| RwLock::new(LanguagePackRegistry::with_builtins()))
}

/// Lists all registered language packs from the global registry.
pub fn list_language_packs() -> Vec<LanguagePackStatus> {
    global_language_pack_registry()
        .read()
        .map(|reg| reg.list_statuses())
        .unwrap_or_default()
}

/// Detects the active language pack ID for `path` and optional first line.
#[must_use]
pub fn detect_language_pack_id_for_path(
    path: Option<&Path>,
    first_line: Option<&str>,
) -> Option<String> {
    global_language_pack_registry()
        .read()
        .ok()
        .and_then(|reg| reg.detect_pack_id(path, first_line))
}

/// Returns the [`LanguageEditorConfig`] (comments, brackets, tab size, use_tabs) for an active
/// language pack in the global registry.
#[must_use]
pub fn editor_config_for_pack(pack_id: &str) -> Option<LanguageEditorConfig> {
    global_language_pack_registry().read().ok().and_then(|reg| {
        let m = reg.manifest(pack_id)?;
        m.enabled.then(|| m.editor_config.clone())
    })
}

/// Returns a language pack suggestion for `path`.
#[must_use]
pub fn suggest_language_pack_for_path(path: &Path) -> LanguagePackSuggestion {
    global_language_pack_registry()
        .read()
        .map(|reg| reg.suggest_for_path(path))
        .unwrap_or_else(|_| LanguagePackSuggestion {
            file_path: path.to_string_lossy().into_owned(),
            extension: None,
            active_pack_id: None,
            disabled_pack_id: None,
            suggested_pack_name: None,
            can_install_via_extensions: true,
            message: "Language pack registry unavailable.".to_owned(),
        })
}

/// Retrieves (or lazily compiles) a WASM language pack by ID from the global registry.
pub fn get_or_load_wasm_pack(pack_id: &str) -> DcResult<Option<Arc<CompiledLanguagePack>>> {
    if let Ok(read) = global_language_pack_registry().read() {
        if let Some(entry) = read.packs.get(pack_id) {
            if !entry.manifest.enabled || matches!(entry.payload, LanguagePackPayload::Native(_)) {
                return Ok(None);
            }
            if let Some(cached) = read.compiled.get(pack_id) {
                return Ok(Some(Arc::clone(cached)));
            }
        } else {
            return Ok(None);
        }
    }
    let mut write = global_language_pack_registry().write().map_err(|_| {
        DcError::new(
            DcErrorCode::Internal,
            "language pack registry lock poisoned",
        )
    })?;
    write.get_or_load_wasm(pack_id)
}

/// Parses `text` using the WASM language pack identified by `pack_id`.
pub fn parse_str_with_wasm_pack(
    pack_id: &str,
    text: &str,
    old_tree: Option<&Tree>,
) -> DcResult<Option<(Arc<CompiledLanguagePack>, Tree)>> {
    let Some(pack) = get_or_load_wasm_pack(pack_id)? else {
        return Ok(None);
    };
    let parsed = with_wasm_parser(&pack.language, |parser| parser.parse(text, old_tree))?;
    Ok(parsed.map(|tree| (pack, tree)))
}

/// Parses a `ropey::Rope` incrementally without allocating a full-document copy.
pub fn parse_rope_with_wasm_pack(
    pack_id: &str,
    rope: &ropey::Rope,
    old_tree: Option<&Tree>,
) -> DcResult<Option<(Arc<CompiledLanguagePack>, Tree)>> {
    let Some(pack) = get_or_load_wasm_pack(pack_id)? else {
        return Ok(None);
    };
    let parsed = with_wasm_parser(&pack.language, |parser| {
        parser.parse_with_options(
            &mut |byte_offset, _pos| {
                if byte_offset >= rope.len_bytes() {
                    return &[][..];
                }
                let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_offset);
                let rel = byte_offset.saturating_sub(chunk_byte_idx);
                &chunk.as_bytes()[rel..]
            },
            old_tree,
            None,
        )
    })?;
    Ok(parsed.map(|tree| (pack, tree)))
}

/// Maps standard Tree-sitter highlight capture names (nvim-treesitter / Helix / Zed)
/// to Dev Commander's [`TokenKind`] (`--syn-*` design tokens).
#[must_use]
pub fn capture_name_to_token_kind(capture: &str) -> TokenKind {
    let root = capture.split('.').next().unwrap_or(capture);
    match capture {
        "none" | "nospell" | "spell" => return TokenKind::Plain,
        "variable.builtin" | "variable.parameter.builtin" => return TokenKind::Keyword,
        "variable.member" | "variable.field" => return TokenKind::Property,
        "constant.builtin" => return TokenKind::Keyword,
        "text.title" | "markup.heading" => return TokenKind::Keyword,
        "text.uri" | "markup.link.url" => return TokenKind::String,
        "text.literal" | "markup.raw" => return TokenKind::String,
        _ => {}
    }
    match root {
        "keyword" | "conditional" | "repeat" | "include" | "exception" | "storageclass"
        | "preproc" | "define" | "boolean" => TokenKind::Keyword,
        "string" | "character" | "text" | "markup" => TokenKind::String,
        "number" | "float" => TokenKind::Number,
        "type" | "constructor" | "module" | "namespace" | "tag" | "label" => TokenKind::Type,
        "function" | "method" => TokenKind::Function,
        "property" | "field" | "attribute" | "constant" => TokenKind::Property,
        "comment" => TokenKind::Comment,
        "operator" | "punctuation" => TokenKind::Operator,
        _ => TokenKind::Plain,
    }
}

/// Highlights a single line using a compiled language pack's `highlights.scm` query.
///
/// Restricted strictly to `line_start_byte..line_end_byte` via `QueryCursor::set_byte_range`
/// so highlighting stays `O(line)` regardless of total document size.
#[must_use]
pub fn highlight_line_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    rope: &ropey::Rope,
    line_idx: usize,
    line_text: &str,
) -> Vec<HighlightSpan> {
    if line_text.is_empty() {
        return Vec::new();
    }
    let Some(query) = pack.highlights.as_ref() else {
        return Vec::new();
    };
    if line_idx >= rope.len_lines() {
        return Vec::new();
    }
    let line_start_byte = rope.line_to_byte(line_idx);
    let line_end_byte = line_start_byte.saturating_add(line_text.len());
    if line_end_byte <= line_start_byte {
        return Vec::new();
    }

    let char_count = line_text.chars().count();
    let mut cell_kinds = vec![TokenKind::Plain; char_count];

    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(line_start_byte..line_end_byte);
    let capture_names = query.capture_names();

    let provider = |node: tree_sitter::Node<'_>| {
        let start = node.start_byte();
        let end = node.end_byte();
        let slice = if start < end && end <= rope.len_bytes() {
            rope.byte_slice(start..end).to_string()
        } else {
            String::new()
        };
        std::iter::once(slice.into_bytes())
    };

    let mut captures = cursor.captures(query, tree.root_node(), provider);
    while let Some((m, cap_idx)) = captures.next() {
        let cap = m.captures[*cap_idx];
        let Some(name) = capture_names.get(cap.index as usize) else {
            continue;
        };
        if name.starts_with('_') {
            continue;
        }
        let kind = capture_name_to_token_kind(name);
        if kind == TokenKind::Plain {
            continue;
        }
        let node = cap.node;
        let s_byte = node.start_byte().max(line_start_byte);
        let e_byte = node.end_byte().min(line_end_byte);
        if e_byte <= s_byte {
            continue;
        }
        let rel_start = s_byte - line_start_byte;
        let rel_end = e_byte - line_start_byte;
        let start_col = byte_to_char_col(line_text, rel_start);
        let end_col = byte_to_char_col(line_text, rel_end).min(char_count);
        for slot in cell_kinds.iter_mut().take(end_col).skip(start_col) {
            *slot = kind;
        }
    }

    collapse_cell_kinds(&cell_kinds)
}

/// Highlights a single line when the full document text is available as `&str`.
#[must_use]
pub fn highlight_line_str_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
    line_start_byte: usize,
    line_text: &str,
) -> Vec<HighlightSpan> {
    if line_text.is_empty() {
        return Vec::new();
    }
    let Some(query) = pack.highlights.as_ref() else {
        return Vec::new();
    };
    let line_end_byte = line_start_byte
        .saturating_add(line_text.len())
        .min(source.len());
    if line_end_byte <= line_start_byte {
        return Vec::new();
    }

    let char_count = line_text.chars().count();
    let mut cell_kinds = vec![TokenKind::Plain; char_count];

    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(line_start_byte..line_end_byte);
    let capture_names = query.capture_names();
    let source_bytes = source.as_bytes();

    let mut captures = cursor.captures(query, tree.root_node(), source_bytes);
    while let Some((m, cap_idx)) = captures.next() {
        let cap = m.captures[*cap_idx];
        let Some(name) = capture_names.get(cap.index as usize) else {
            continue;
        };
        if name.starts_with('_') {
            continue;
        }
        let kind = capture_name_to_token_kind(name);
        if kind == TokenKind::Plain {
            continue;
        }
        let node = cap.node;
        let s_byte = node.start_byte().max(line_start_byte);
        let e_byte = node.end_byte().min(line_end_byte);
        if e_byte <= s_byte {
            continue;
        }
        let rel_start = s_byte - line_start_byte;
        let rel_end = e_byte - line_start_byte;
        let start_col = byte_to_char_col(line_text, rel_start);
        let end_col = byte_to_char_col(line_text, rel_end).min(char_count);
        for slot in cell_kinds.iter_mut().take(end_col).skip(start_col) {
            *slot = kind;
        }
    }

    collapse_cell_kinds(&cell_kinds)
}

/// Extracts folding ranges using a compiled language pack's `folds.scm` query.
#[must_use]
pub fn extract_folds_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
) -> Vec<FoldRange> {
    let Some(query) = pack.folds.as_ref() else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let mut seen_starts = std::collections::BTreeSet::new();
    let mut folds = Vec::new();
    let capture_names = query.capture_names();
    let mut captures = cursor.captures(query, tree.root_node(), source.as_bytes());
    while let Some((m, cap_idx)) = captures.next() {
        let cap = m.captures[*cap_idx];
        let Some(name) = capture_names.get(cap.index as usize) else {
            continue;
        };
        if *name != "fold" {
            continue;
        }
        let node = cap.node;
        let start_line = node.start_position().row + 1;
        let end_line = node.end_position().row + 1;
        if end_line <= start_line || !seen_starts.insert(start_line) {
            continue;
        }
        let kind = if node.kind().contains("comment") {
            FoldKind::Comment
        } else if node.kind().contains("import") {
            FoldKind::Imports
        } else {
            FoldKind::Block
        };
        folds.push(FoldRange {
            start_line,
            end_line,
            kind,
            label: format!("... ({} lines)", end_line.saturating_sub(start_line)),
            collapsed: false,
        });
    }
    folds.sort_by_key(|f| (f.start_line, f.end_line));
    folds
}

/// Extracts outline symbols using a compiled language pack's `outline.scm` query.
#[must_use]
pub fn extract_outline_symbols_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
) -> Vec<PackOutlineSymbol> {
    let Some(query) = pack.outline.as_ref() else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let capture_names = query.capture_names();
    let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();

    while let Some(m) = matches.next() {
        let mut def_node = None;
        let mut def_kind = "symbol";
        let mut name_node = None;

        for cap in m.captures {
            let Some(cap_name) = capture_names.get(cap.index as usize) else {
                continue;
            };
            if *cap_name == "name" {
                name_node = Some(cap.node);
            } else if let Some(rest) = cap_name.strip_prefix("definition.") {
                def_node = Some(cap.node);
                def_kind = rest;
            } else if *cap_name == "item" && def_node.is_none() {
                def_node = Some(cap.node);
            }
        }

        let Some(item_node) = def_node.or(name_node) else {
            continue;
        };
        let raw_name = name_node
            .and_then(|n| source.get(n.byte_range()))
            .or_else(|| {
                let text = source.get(item_node.byte_range())?;
                text.lines().next()
            })
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_owned();
        if raw_name.is_empty() {
            continue;
        }
        let start = item_node.start_position();
        let end = item_node.end_position();
        let key = (start.row, start.column, raw_name.clone());
        if !seen.insert(key) {
            continue;
        }

        let sig_raw = source.get(item_node.byte_range()).unwrap_or("");
        let first_line = sig_raw
            .split(['{', '\n'])
            .next()
            .unwrap_or(sig_raw)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let signature = if first_line.chars().count() <= 160 {
            first_line
        } else {
            let mut s: String = first_line.chars().take(157).collect();
            s.push_str("...");
            s
        };

        out.push(PackOutlineSymbol {
            name: raw_name,
            kind: def_kind.to_owned(),
            signature,
            start_line: start.row + 1,
            start_col: start.column,
            end_line: end.row + 1,
            end_col: end.column,
            start_byte: item_node.start_byte(),
            end_byte: item_node.end_byte(),
        });
    }

    out.sort_by_key(|s| (s.start_line, s.start_col));
    out
}

/// High-level helper used by `dc-index`: parses `text` with `pack_id` and extracts symbols
/// generically via the pack's `outline.scm` query.
pub fn extract_outline_symbols_for_pack(
    pack_id: &str,
    text: &str,
) -> Option<Vec<PackOutlineSymbol>> {
    let (pack, tree) = parse_str_with_wasm_pack(pack_id, text, None).ok()??;
    Some(extract_outline_symbols_with_pack_query(&pack, &tree, text))
}

/// Projects `outline.scm` symbols into [`AstNode`] entries for the Super-Editor Structure panel.
#[must_use]
pub fn extract_ast_nodes_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
) -> Vec<AstNode> {
    extract_outline_symbols_with_pack_query(pack, tree, source)
        .into_iter()
        .enumerate()
        .map(|(idx, sym)| {
            let kind = match sym.kind.as_str() {
                "function" => AstNodeKind::Function,
                "method" => AstNodeKind::Method,
                "class" | "service" | "resource" => AstNodeKind::Class,
                "struct" => AstNodeKind::Struct,
                "interface" => AstNodeKind::Interface,
                "enum" => AstNodeKind::Enum,
                "type" => AstNodeKind::Struct,
                "module" | "section" => AstNodeKind::Module,
                "constant" => AstNodeKind::Constant,
                "field" | "property" => AstNodeKind::Property,
                _ => AstNodeKind::Block,
            };
            AstNode {
                id: idx + 1,
                kind,
                name: Some(sym.name),
                signature: Some(sym.signature),
                start_line: sym.start_line,
                end_line: sym.end_line,
                start_col: sym.start_col,
                end_col: sym.end_col,
                start_byte: sym.start_byte,
                end_byte: sym.end_byte,
                children: Vec::new(),
            }
        })
        .collect()
}

fn byte_to_char_col(line: &str, byte_col: usize) -> usize {
    let mut safe = byte_col.min(line.len());
    while safe > 0 && !line.is_char_boundary(safe) {
        safe -= 1;
    }
    line[..safe].chars().count()
}

fn collapse_cell_kinds(cells: &[TokenKind]) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let mut idx = 0_usize;
    while idx < cells.len() {
        let kind = cells[idx];
        let start = idx;
        while idx < cells.len() && cells[idx] == kind {
            idx += 1;
        }
        if kind != TokenKind::Plain {
            spans.push(HighlightSpan {
                start_col: start,
                end_col: idx,
                token_kind: kind,
            });
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const FIXTURES: &[(&str, &str)] = &[
        (
            "go",
            "package main\n\nimport \"fmt\"\n\ntype Config struct {\n\tPort int\n}\n\nfunc Serve(cfg Config) string {\n\t// start server\n\tfmt.Println(cfg.Port)\n\treturn \"ok\"\n}\n",
        ),
        (
            "c",
            "#include <stdio.h>\n\nstruct Point {\n    int x;\n    int y;\n};\n\nint add(int a, int b) {\n    /* sum */\n    return a + b;\n}\n",
        ),
        (
            "cpp",
            "namespace demo {\nclass Greeter {\npublic:\n    int count = 42;\n    void hello() {\n        // greet\n    }\n};\n}\n",
        ),
        (
            "csharp",
            "namespace DemoApp {\n    public class Worker {\n        public int Run(string label) {\n            // execute\n            return 42;\n        }\n    }\n}\n",
        ),
        (
            "php",
            "<?php\nnamespace App;\nclass Service {\n    public function compute(int $x): int {\n        // comment\n        return $x + 1;\n    }\n}\n",
        ),
        (
            "ruby",
            "module Billing\n  class Invoice\n    def total(amount)\n      # compute\n      amount * 2\n    end\n  end\nend\n",
        ),
        (
            "kotlin",
            "package demo\n\nclass Engine {\n    fun start(port: Int): String {\n        // boot\n        return \"ready\"\n    }\n}\n",
        ),
        (
            "swift",
            "protocol Runnable {\n    func run()\n}\n\nclass Runner: Runnable {\n    func run() {\n        let msg = \"ok\"\n        print(msg)\n    }\n}\n",
        ),
        (
            "bash",
            "#!/usr/bin/env bash\nAPP_NAME=\"demo\"\ndeploy() {\n  # deploy app\n  echo \"$APP_NAME\"\n}\n",
        ),
        (
            "yaml",
            "# service config\nservice:\n  name: api\n  replicas: 3\n  enabled: true\n",
        ),
        (
            "toml",
            "# package manifest\n[package]\nname = \"dev-commander\"\nversion = \"1.0.0\"\nport = 1460\n",
        ),
        (
            "dockerfile",
            "# syntax=docker/dockerfile:1\nFROM rust:1.88-slim AS builder\nARG PROFILE=release\nENV RUST_LOG=info\nWORKDIR /app\nRUN cargo build --release\n",
        ),
        (
            "vue",
            "<template>\n  <div class=\"card\" @click=\"save\">{{ title }}</div>\n</template>\n<script setup>\nconst title = 'hello';\n</script>\n<style scoped>\n.card { color: red; }\n</style>\n",
        ),
        (
            "svelte",
            "<script>\n  let count = 0;\n</script>\n<section class=\"box\">\n  <h1>Hello</h1>\n</section>\n<style>\n  .box { padding: 8px; }\n</style>\n",
        ),
        (
            "graphql",
            "type User {\n  id: ID!\n  name: String!\n}\n\nquery GetUser {\n  user {\n    id\n  }\n}\n",
        ),
        (
            "lua",
            "-- helper\nlocal function greet(name)\n  return \"hi \" .. name\nend\n",
        ),
        (
            "zig",
            "const std = @import(\"std\");\n\npub fn add(a: i32, b: i32) i32 {\n    // sum\n    return a + b;\n}\n",
        ),
        (
            "hcl",
            "# infra\nresource \"aws_s3_bucket\" \"assets\" {\n  bucket = \"my-assets\"\n  force_destroy = true\n}\n",
        ),
        (
            "protobuf",
            "syntax = \"proto3\";\npackage acme.v1;\n\nmessage User {\n  string id = 1;\n}\n\nservice UserService {\n  rpc GetUser (User) returns (User);\n}\n",
        ),
    ];

    #[test]
    fn all_19_bundled_wasm_packs_load_parse_compile_queries_and_highlight() {
        assert_eq!(FIXTURES.len(), 19);
        assert_eq!(BUNDLED_WASM_PACK_IDS.len(), 19);

        let mut registry = LanguagePackRegistry::with_builtins();
        for &(pack_id, fixture) in FIXTURES {
            let pack = registry
                .get_or_load_wasm(pack_id)
                .unwrap_or_else(|err| panic!("failed to load WASM pack '{pack_id}': {err}"))
                .unwrap_or_else(|| panic!("WASM pack '{pack_id}' missing from registry"));

            assert!(
                pack.language.is_wasm(),
                "pack '{pack_id}' must be a real WASM language"
            );
            assert!(
                pack.highlights.is_some(),
                "pack '{pack_id}' must compile highlights.scm"
            );
            assert!(
                pack.folds.is_some(),
                "pack '{pack_id}' must compile folds.scm"
            );
            assert!(
                pack.outline.is_some(),
                "pack '{pack_id}' must compile outline.scm"
            );

            let tree = with_wasm_parser(&pack.language, |parser| parser.parse(fixture, None))
                .unwrap_or_else(|err| panic!("parser setup failed for '{pack_id}': {err}"))
                .unwrap_or_else(|| panic!("parser returned None for '{pack_id}'"));

            assert!(
                !tree.root_node().has_error(),
                "fixture for '{pack_id}' parsed with AST errors: {}",
                tree.root_node().to_sexp()
            );

            let mut total_spans = 0_usize;
            let mut byte_offset = 0_usize;
            for line in fixture.split_inclusive('\n') {
                let clean = line.trim_end_matches(['\r', '\n']);
                let spans =
                    highlight_line_str_with_pack_query(&pack, &tree, fixture, byte_offset, clean);
                total_spans += spans.len();
                byte_offset += line.len();
            }
            assert!(
                total_spans > 0,
                "pack '{pack_id}' must produce non-empty highlight spans"
            );

            let outline = extract_outline_symbols_with_pack_query(&pack, &tree, fixture);
            assert!(
                !outline.is_empty(),
                "pack '{pack_id}' must extract non-empty outline symbols via outline.scm"
            );
        }
    }

    #[test]
    fn editor_session_highlights_yaml_toml_dockerfile_and_go_via_real_wasm_ast() {
        let cases = [
            (
                "config.yaml",
                LanguageId::Yaml,
                "yaml",
                "# svc\nservice:\n  port: 8080\n  enabled: true\n",
            ),
            (
                "Cargo.toml",
                LanguageId::Toml,
                "toml",
                "# manifest\n[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
            ),
            (
                "Dockerfile",
                LanguageId::Dockerfile,
                "dockerfile",
                "# build\nFROM rust:1.88 AS builder\nWORKDIR /app\nRUN cargo build\n",
            ),
            (
                "main.go",
                LanguageId::Go,
                "go",
                "package main\n\nfunc main() {\n\tprintln(\"hi\")\n}\n",
            ),
        ];

        for (file, expected_lang, expected_pack, source) in cases {
            let doc = crate::document::Document::from_text(source).with_path(file);
            let mut session = crate::session::EditorSession::from_document(doc);
            let frame = session.viewport_frame(1, 20, 0, 120);
            assert_eq!(frame.language, expected_lang, "file={file}");
            assert_eq!(
                frame.language_pack_id.as_deref(),
                Some(expected_pack),
                "file={file}"
            );
            let total_spans: usize = frame.spans.iter().map(Vec::len).sum();
            assert!(
                total_spans >= 4,
                "expected rich WASM AST highlight spans for {file}, got {total_spans}"
            );
            assert!(
                session
                    .ts_state
                    .compiled_pack()
                    .is_some_and(|p| p.language.is_wasm()),
                "session for {file} must hold a real WASM CompiledLanguagePack"
            );
            let _ = session.fold_ranges();
        }
    }

    #[test]
    fn suggest_for_path_reports_active_disabled_and_unknown_types() {
        let mut reg = LanguagePackRegistry::with_builtins();
        let go_active = reg.suggest_for_path(Path::new("main.go"));
        assert_eq!(go_active.active_pack_id.as_deref(), Some("go"));
        assert!(!go_active.can_install_via_extensions);

        reg.set_enabled("go", false).expect("disable go");
        let go_disabled = reg.suggest_for_path(Path::new("main.go"));
        assert_eq!(go_disabled.active_pack_id, None);
        assert_eq!(go_disabled.disabled_pack_id.as_deref(), Some("go"));
        assert!(go_disabled.can_install_via_extensions);

        let unknown = reg.suggest_for_path(Path::new("module.ex"));
        assert_eq!(unknown.active_pack_id, None);
        assert_eq!(unknown.suggested_pack_name.as_deref(), Some("Elixir"));
        assert!(unknown.can_install_via_extensions);
    }

    /// Real benchmark comparing WASM grammar (Go & YAML) load time (cold vs warm) and
    /// highlight throughput (lines/sec & ms per 50-line frame) against native compiled-in
    /// Rust & TypeScript grammars.
    ///
    /// Run: `cargo test -p dc-editor-core --release -- --ignored measure_wasm_grammar --nocapture`
    #[test]
    #[ignore]
    fn measure_wasm_grammar_load_and_highlight_vs_native() {
        // Generate 2,000-line realistic Go and Rust fixtures
        let mut go_src = String::from("package bench\n\nimport \"fmt\"\n\n");
        let mut rust_src = String::from("use std::fmt::Write;\n\n");
        for i in 0..400 {
            go_src.push_str(&format!(
                "// Worker {i}\nfunc Compute{i}(x int, label string) int {{\n\tif x > {i} {{\n\t\tfmt.Println(label)\n\t\treturn x + {i}\n\t}}\n\treturn x * 2\n}}\n"
            ));
            rust_src.push_str(&format!(
                "// Worker {i}\npub fn compute_{i}(x: i64, label: &str) -> i64 {{\n    if x > {i} {{\n        let _ = label;\n        return x + {i};\n    }}\n    x * 2\n}}\n"
            ));
        }
        let go_lines: Vec<&str> = go_src.lines().collect();
        let rust_lines: Vec<&str> = rust_src.lines().collect();

        // 1. Cold WASM load (fresh registry + fresh Engine compile)
        let mut reg = LanguagePackRegistry::with_builtins();
        let t_cold_go = Instant::now();
        let go_pack = reg
            .get_or_load_wasm("go")
            .expect("load go")
            .expect("go pack");
        let cold_go_ms = t_cold_go.elapsed().as_secs_f64() * 1000.0;

        let t_cold_yaml = Instant::now();
        let _yaml_pack = reg
            .get_or_load_wasm("yaml")
            .expect("load yaml")
            .expect("yaml pack");
        let cold_yaml_ms = t_cold_yaml.elapsed().as_secs_f64() * 1000.0;

        // 2. Warm/cached WASM load
        let t_warm_go = Instant::now();
        for _ in 0..1000 {
            let _ = reg.get_or_load_wasm("go").expect("warm go");
        }
        let warm_go_us = t_warm_go.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0;

        // 3. Parse + Highlight throughput: WASM Go vs Native Rust
        let t_parse_go = Instant::now();
        let go_tree = with_wasm_parser(&go_pack.language, |p| p.parse(&go_src, None))
            .expect("parse go")
            .expect("go tree");
        let go_parse_ms = t_parse_go.elapsed().as_secs_f64() * 1000.0;

        let t_hi_go = Instant::now();
        let mut go_spans = 0_usize;
        let mut off = 0_usize;
        for line in go_src.split_inclusive('\n') {
            let clean = line.trim_end_matches(['\r', '\n']);
            go_spans +=
                highlight_line_str_with_pack_query(&go_pack, &go_tree, &go_src, off, clean).len();
            off += line.len();
        }
        let go_hi_secs = t_hi_go.elapsed().as_secs_f64();
        let go_lines_per_sec = go_lines.len() as f64 / go_hi_secs.max(1e-9);
        let go_ms_per_50_line_frame = (go_hi_secs * 1000.0) * (50.0 / go_lines.len() as f64);

        // Native Rust parse + highlight
        let t_parse_rs = Instant::now();
        let rs_tree = crate::treesitter::parse_with_tree_sitter(&rust_src, LanguageId::Rust, None)
            .expect("rust tree");
        let rs_parse_ms = t_parse_rs.elapsed().as_secs_f64() * 1000.0;

        let t_hi_rs = Instant::now();
        let mut rs_spans = 0_usize;
        for (idx, line) in rust_lines.iter().enumerate() {
            rs_spans +=
                crate::treesitter::ts_highlight_line(&rs_tree, line, idx, LanguageId::Rust).len();
        }
        let rs_hi_secs = t_hi_rs.elapsed().as_secs_f64();
        let rs_lines_per_sec = rust_lines.len() as f64 / rs_hi_secs.max(1e-9);
        let rs_ms_per_50_line_frame = (rs_hi_secs * 1000.0) * (50.0 / rust_lines.len() as f64);

        println!("=== Prompt 019 WASM vs Native Tree-sitter Benchmark ===");
        println!("WASM Go cold load:      {cold_go_ms:.2} ms");
        println!("WASM YAML cold load:    {cold_yaml_ms:.2} ms");
        println!("WASM Go warm lookup:    {warm_go_us:.3} us");
        println!(
            "WASM Go ({} lines): parse={go_parse_ms:.2} ms, highlight={:.2} ms ({go_lines_per_sec:.0} lines/s, {go_ms_per_50_line_frame:.3} ms / 50-line frame, spans={go_spans})",
            go_lines.len(),
            go_hi_secs * 1000.0
        );
        println!(
            "Native Rust ({} lines): parse={rs_parse_ms:.2} ms, highlight={:.2} ms ({rs_lines_per_sec:.0} lines/s, {rs_ms_per_50_line_frame:.3} ms / 50-line frame, spans={rs_spans})",
            rust_lines.len(),
            rs_hi_secs * 1000.0
        );
        assert!(go_spans > 1000);
        assert!(rs_spans > 1000);
    }
}
