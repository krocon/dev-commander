use super::*;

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

pub(super) fn parse_embedded_manifest(raw: &str) -> Option<LanguagePackManifest> {
    serde_json::from_str(raw).ok()
}

pub(super) struct NativePackSpec<'a> {
    id: &'a str,
    name: &'a str,
    lang: LanguageId,
    extensions: &'a [&'a str],
    shebangs: &'a [&'a str],
    lsp_server_ids: &'a [&'a str],
    upstream: &'a str,
}

pub(super) fn native_pack_entry(spec: NativePackSpec<'_>) -> (String, RegisteredPackEntry) {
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
        test_runners: Vec::new(),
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
            "../../data/language-packs/",
            $dir,
            "/manifest.json"
        ))) {
            $map.insert(
                manifest.id.clone(),
                RegisteredPackEntry {
                    manifest,
                    payload: LanguagePackPayload::EmbeddedWasm {
                        wasm_gz: include_bytes!(concat!(
                            "../../data/language-packs/",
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
            highlights: Some(include_str!("../../data/language-packs/go/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/go/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/go/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/go/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/go/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "c",
            wasm: "tree-sitter-c.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/c/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/c/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/c/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/c/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/c/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "cpp",
            wasm: "tree-sitter-cpp.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/cpp/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/cpp/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/cpp/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/cpp/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/cpp/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "csharp",
            wasm: "tree-sitter-c_sharp.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/csharp/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/csharp/folds.scm")),
            indents: None::<&str>,
            injections: Some(include_str!("../../data/language-packs/csharp/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/csharp/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "php",
            wasm: "tree-sitter-php.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/php/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/php/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/php/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/php/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/php/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "ruby",
            wasm: "tree-sitter-ruby.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/ruby/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/ruby/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/ruby/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/ruby/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/ruby/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "kotlin",
            wasm: "tree-sitter-kotlin.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/kotlin/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/kotlin/folds.scm")),
            indents: None::<&str>,
            injections: Some(include_str!("../../data/language-packs/kotlin/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/kotlin/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "swift",
            wasm: "tree-sitter-swift.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/swift/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/swift/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/swift/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/swift/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/swift/outline.scm")),
            textobjects: Some(include_str!("../../data/language-packs/swift/textobjects.scm"))
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "bash",
            wasm: "tree-sitter-bash.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/bash/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/bash/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/bash/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/bash/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/bash/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "yaml",
            wasm: "tree-sitter-yaml.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/yaml/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/yaml/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/yaml/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/yaml/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/yaml/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "toml",
            wasm: "tree-sitter-toml.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/toml/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/toml/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/toml/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/toml/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/toml/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "dockerfile",
            wasm: "tree-sitter-dockerfile.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/dockerfile/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/dockerfile/folds.scm")),
            indents: None::<&str>,
            injections: Some(include_str!("../../data/language-packs/dockerfile/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/dockerfile/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "vue",
            wasm: "tree-sitter-vue.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/vue/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/vue/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/vue/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/vue/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/vue/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "svelte",
            wasm: "tree-sitter-svelte.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/svelte/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/svelte/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/svelte/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/svelte/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/svelte/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "graphql",
            wasm: "tree-sitter-graphql.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/graphql/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/graphql/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/graphql/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/graphql/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/graphql/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "lua",
            wasm: "tree-sitter-lua.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/lua/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/lua/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/lua/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/lua/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/lua/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "zig",
            wasm: "tree-sitter-zig.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/zig/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/zig/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/zig/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/zig/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/zig/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "hcl",
            wasm: "tree-sitter-hcl.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/hcl/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/hcl/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/hcl/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/hcl/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/hcl/outline.scm")),
            textobjects: None::<&str>
        );
        register_embedded_wasm_pack!(
            packs,
            dir: "protobuf",
            wasm: "tree-sitter-proto.wasm.gz",
            highlights: Some(include_str!("../../data/language-packs/protobuf/highlights.scm")),
            folds: Some(include_str!("../../data/language-packs/protobuf/folds.scm")),
            indents: Some(include_str!("../../data/language-packs/protobuf/indents.scm")),
            injections: Some(include_str!("../../data/language-packs/protobuf/injections.scm")),
            outline: Some(include_str!("../../data/language-packs/protobuf/outline.scm")),
            textobjects: None::<&str>
        );

        let builtins = packs.clone();
        Self {
            builtins,
            packs,
            compiled: HashMap::new(),
        }
    }
}
