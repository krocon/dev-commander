use super::*;

/// Ordered set of language servers applicable to a single document (primary + supplementary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentServerPlan {
    pub primary: LspServerKind,
    pub supplementary: Vec<LspServerKind>,
}

impl DocumentServerPlan {
    fn only(primary: LspServerKind) -> Self {
        Self {
            primary,
            supplementary: Vec::new(),
        }
    }

    /// Returns all server kinds in priority order (`[primary, supplementary...]`).
    #[must_use]
    pub fn all_kinds(&self) -> Vec<LspServerKind> {
        let mut out = Vec::with_capacity(1 + self.supplementary.len());
        out.push(self.primary);
        for &kind in &self.supplementary {
            if !out.contains(&kind) {
                out.push(kind);
            }
        }
        out
    }
}

/// Maps an editor language ID to its primary and supplementary LSP server kinds.
#[must_use]
pub fn server_kinds_for_language_id(language_id: &str) -> Option<DocumentServerPlan> {
    let plan = match language_id.trim().to_ascii_lowercase().as_str() {
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" | "ts" | "tsx"
        | "js" | "jsx" | "mjs" | "cjs" => DocumentServerPlan {
            primary: LspServerKind::TypeScript,
            supplementary: vec![
                LspServerKind::Eslint,
                LspServerKind::Angular,
                LspServerKind::Tailwind,
            ],
        },
        "angular" | "angular-html" => DocumentServerPlan {
            primary: LspServerKind::Angular,
            supplementary: vec![LspServerKind::Html, LspServerKind::Tailwind],
        },
        "vue" => DocumentServerPlan {
            primary: LspServerKind::Vue,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "rust" | "rs" => DocumentServerPlan::only(LspServerKind::RustAnalyzer),
        "java" => DocumentServerPlan::only(LspServerKind::Java),
        "html" | "htm" => DocumentServerPlan {
            primary: LspServerKind::Html,
            supplementary: vec![LspServerKind::Angular, LspServerKind::Tailwind],
        },
        "css" | "scss" | "less" => DocumentServerPlan {
            primary: LspServerKind::Css,
            supplementary: vec![LspServerKind::Tailwind],
        },
        "json" | "jsonc" => DocumentServerPlan::only(LspServerKind::Json),
        "svelte" => DocumentServerPlan {
            primary: LspServerKind::Svelte,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "sql" | "ddl" | "dml" => DocumentServerPlan::only(LspServerKind::Sql),
        "python" | "py" | "pyi" | "pyw" => DocumentServerPlan {
            primary: LspServerKind::Python,
            supplementary: vec![LspServerKind::PythonRuff],
        },
        "go" | "golang" => DocumentServerPlan::only(LspServerKind::Go),
        "c" | "cpp" | "c++" | "cxx" => DocumentServerPlan::only(LspServerKind::Clangd),
        "csharp" | "c_sharp" | "cs" => DocumentServerPlan::only(LspServerKind::CSharp),
        "php" => DocumentServerPlan::only(LspServerKind::Php),
        "ruby" | "rb" => DocumentServerPlan::only(LspServerKind::Ruby),
        "kotlin" | "kt" => DocumentServerPlan::only(LspServerKind::Kotlin),
        "swift" => DocumentServerPlan::only(LspServerKind::Swift),
        "bash" | "sh" | "shell" | "shellscript" | "zsh" => {
            DocumentServerPlan::only(LspServerKind::Bash)
        }
        "yaml" | "yml" => DocumentServerPlan::only(LspServerKind::Yaml),
        "toml" => DocumentServerPlan::only(LspServerKind::Toml),
        "dockerfile" | "containerfile" => DocumentServerPlan::only(LspServerKind::Dockerfile),
        "lua" => DocumentServerPlan::only(LspServerKind::Lua),
        "zig" => DocumentServerPlan::only(LspServerKind::Zig),
        "hcl" | "terraform" | "tf" => DocumentServerPlan::only(LspServerKind::Terraform),
        "graphql" | "gql" => DocumentServerPlan::only(LspServerKind::GraphQl),
        "protobuf" | "proto" => DocumentServerPlan::only(LspServerKind::Protobuf),
        _ => return None,
    };
    Some(plan)
}

/// Maps a file path (including extensionless well-known filenames like `Dockerfile`,
/// `Containerfile`, `Gemfile`, `Rakefile`) to its primary and supplementary LSP server kinds.
#[must_use]
pub fn server_kinds_for_path(path: &Path) -> Option<DocumentServerPlan> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower == "dockerfile"
            || lower.starts_with("dockerfile.")
            || lower == "containerfile"
            || lower.starts_with("containerfile.")
        {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Dockerfile,
                supplementary: Vec::new(),
            });
        }
        if matches!(
            lower.as_str(),
            "gemfile" | "rakefile" | "guardfile" | "vagrantfile"
        ) {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Ruby,
                supplementary: Vec::new(),
            });
        }
        if matches!(lower.as_str(), "go.mod" | "go.work") {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Go,
                supplementary: Vec::new(),
            });
        }
        if lower == "package.swift" {
            return Some(DocumentServerPlan {
                primary: LspServerKind::Swift,
                supplementary: Vec::new(),
            });
        }
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let plan = match ext.as_str() {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => DocumentServerPlan {
            primary: LspServerKind::TypeScript,
            supplementary: vec![
                LspServerKind::Eslint,
                LspServerKind::Angular,
                LspServerKind::Tailwind,
            ],
        },
        "vue" => DocumentServerPlan {
            primary: LspServerKind::Vue,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "rs" => DocumentServerPlan {
            primary: LspServerKind::RustAnalyzer,
            supplementary: Vec::new(),
        },
        "java" => DocumentServerPlan {
            primary: LspServerKind::Java,
            supplementary: Vec::new(),
        },
        "html" | "htm" => DocumentServerPlan {
            primary: LspServerKind::Html,
            supplementary: vec![LspServerKind::Angular, LspServerKind::Tailwind],
        },
        "css" | "scss" | "less" => DocumentServerPlan {
            primary: LspServerKind::Css,
            supplementary: vec![LspServerKind::Tailwind],
        },
        "json" | "jsonc" => DocumentServerPlan {
            primary: LspServerKind::Json,
            supplementary: Vec::new(),
        },
        "svelte" => DocumentServerPlan {
            primary: LspServerKind::Svelte,
            supplementary: vec![LspServerKind::Eslint, LspServerKind::Tailwind],
        },
        "sql" | "ddl" | "dml" => DocumentServerPlan {
            primary: LspServerKind::Sql,
            supplementary: Vec::new(),
        },
        "py" | "pyi" | "pyw" => DocumentServerPlan {
            primary: LspServerKind::Python,
            supplementary: vec![LspServerKind::PythonRuff],
        },
        "go" => DocumentServerPlan {
            primary: LspServerKind::Go,
            supplementary: Vec::new(),
        },
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => DocumentServerPlan {
            primary: LspServerKind::Clangd,
            supplementary: Vec::new(),
        },
        "cs" | "csx" => DocumentServerPlan {
            primary: LspServerKind::CSharp,
            supplementary: Vec::new(),
        },
        "php" | "phtml" | "php5" => DocumentServerPlan {
            primary: LspServerKind::Php,
            supplementary: Vec::new(),
        },
        "rb" | "rake" | "gemspec" | "ru" => DocumentServerPlan {
            primary: LspServerKind::Ruby,
            supplementary: Vec::new(),
        },
        "kt" | "kts" => DocumentServerPlan {
            primary: LspServerKind::Kotlin,
            supplementary: Vec::new(),
        },
        "swift" => DocumentServerPlan {
            primary: LspServerKind::Swift,
            supplementary: Vec::new(),
        },
        "sh" | "bash" | "zsh" | "ksh" => DocumentServerPlan {
            primary: LspServerKind::Bash,
            supplementary: Vec::new(),
        },
        "yaml" | "yml" => DocumentServerPlan {
            primary: LspServerKind::Yaml,
            supplementary: Vec::new(),
        },
        "toml" => DocumentServerPlan {
            primary: LspServerKind::Toml,
            supplementary: Vec::new(),
        },
        "dockerfile" | "containerfile" => DocumentServerPlan {
            primary: LspServerKind::Dockerfile,
            supplementary: Vec::new(),
        },
        "lua" => DocumentServerPlan {
            primary: LspServerKind::Lua,
            supplementary: Vec::new(),
        },
        "zig" | "zon" => DocumentServerPlan {
            primary: LspServerKind::Zig,
            supplementary: Vec::new(),
        },
        "tf" | "tfvars" | "hcl" => DocumentServerPlan {
            primary: LspServerKind::Terraform,
            supplementary: Vec::new(),
        },
        "graphql" | "gql" => DocumentServerPlan {
            primary: LspServerKind::GraphQl,
            supplementary: Vec::new(),
        },
        "proto" => DocumentServerPlan {
            primary: LspServerKind::Protobuf,
            supplementary: Vec::new(),
        },
        _ => return None,
    };
    Some(plan)
}

pub(super) fn find_containing_workspace_folder<'a>(
    file_path: &Path,
    workspace_folders: &'a [PathBuf],
) -> Option<&'a Path> {
    workspace_folders
        .iter()
        .filter(|folder| file_path.starts_with(folder.as_path()))
        .max_by_key(|folder| folder.components().count())
        .map(PathBuf::as_path)
}

pub(super) fn find_nearest_marker_within(
    start_dir: &Path,
    boundary: Option<&Path>,
    markers: &[&str],
) -> Option<PathBuf> {
    for ancestor in start_dir.ancestors() {
        if markers.iter().any(|m| ancestor.join(m).is_file()) {
            return Some(ancestor.to_path_buf());
        }
        if let Some(bound) = boundary
            && ancestor == bound
        {
            break;
        }
    }
    None
}

/// Resolves the most specific project root directory for a custom LSP server using its
/// declared `root_markers` (matching either files or directories such as `.git`).
#[must_use]
pub fn detect_project_root_for_custom_markers(
    file_path: &Path,
    root_markers: &[String],
    workspace_folders: &[PathBuf],
) -> PathBuf {
    let start_dir = if file_path.is_dir() {
        file_path
    } else {
        file_path.parent().unwrap_or(file_path)
    };
    let boundary = find_containing_workspace_folder(file_path, workspace_folders);
    let fallback = boundary
        .map(Path::to_path_buf)
        .or_else(|| workspace_folders.first().cloned())
        .unwrap_or_else(|| start_dir.to_path_buf());
    if root_markers.is_empty() {
        return fallback;
    }
    for ancestor in start_dir.ancestors() {
        if root_markers
            .iter()
            .any(|m| !m.trim().is_empty() && ancestor.join(m).exists())
        {
            return ancestor.to_path_buf();
        }
        if let Some(bound) = boundary
            && ancestor == bound
        {
            break;
        }
    }
    fallback
}

/// Resolves the most specific project root directory for `file_path` and `kind` within
/// `workspace_folders`, supporting monorepos with independent sub-projects
/// (`Cargo.toml`, `tsconfig.json`, `pyproject.toml`, `pom.xml`, etc.).
#[must_use]
pub fn detect_project_root_for_file(
    file_path: &Path,
    kind: LspServerKind,
    workspace_folders: &[PathBuf],
) -> PathBuf {
    let start_dir = if file_path.is_dir() {
        file_path
    } else {
        file_path.parent().unwrap_or(file_path)
    };
    let boundary = find_containing_workspace_folder(file_path, workspace_folders);
    let fallback = boundary
        .map(Path::to_path_buf)
        .or_else(|| workspace_folders.first().cloned())
        .unwrap_or_else(|| start_dir.to_path_buf());

    match kind {
        LspServerKind::RustAnalyzer => {
            if let Some(cargo_root) = detect_cargo_workspace_root(file_path) {
                if let Some(bound) = boundary {
                    if cargo_root.starts_with(bound) {
                        return cargo_root;
                    }
                } else {
                    return cargo_root;
                }
            }
            find_nearest_marker_within(start_dir, boundary, &["Cargo.toml"]).unwrap_or(fallback)
        }
        LspServerKind::TypeScript => {
            find_nearest_marker_within(start_dir, boundary, &["tsconfig.json", "jsconfig.json"])
                .or_else(|| find_nearest_marker_within(start_dir, boundary, &["package.json"]))
                .unwrap_or(fallback)
        }
        LspServerKind::Eslint => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "eslint.config.mjs",
                "eslint.config.js",
                "eslint.config.cjs",
                "eslint.config.ts",
                ".eslintrc.json",
                ".eslintrc.js",
                ".eslintrc.cjs",
                ".eslintrc.yml",
                ".eslintrc.yaml",
                ".eslintrc",
            ],
        )
        .or_else(|| find_nearest_marker_within(start_dir, boundary, &["package.json"]))
        .unwrap_or(fallback),
        LspServerKind::Angular => {
            find_nearest_marker_within(start_dir, boundary, &["angular.json", "tsconfig.json"])
                .unwrap_or(fallback)
        }
        LspServerKind::Tailwind => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "tailwind.config.js",
                "tailwind.config.ts",
                "tailwind.config.mjs",
                "tailwind.config.cjs",
            ],
        )
        .or_else(|| find_nearest_marker_within(start_dir, boundary, &["package.json"]))
        .unwrap_or(fallback),
        LspServerKind::Vue
        | LspServerKind::Svelte
        | LspServerKind::Html
        | LspServerKind::Css
        | LspServerKind::Json => {
            find_nearest_marker_within(start_dir, boundary, &["package.json"]).unwrap_or(fallback)
        }
        LspServerKind::Python => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "pyproject.toml",
                "pyrightconfig.json",
                "setup.cfg",
                "requirements.txt",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::PythonRuff => find_nearest_marker_within(
            start_dir,
            boundary,
            &["ruff.toml", ".ruff.toml", "pyproject.toml"],
        )
        .unwrap_or(fallback),
        LspServerKind::Java => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "pom.xml",
                "build.gradle",
                "build.gradle.kts",
                "settings.gradle",
                "settings.gradle.kts",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::Sql => fallback,
        LspServerKind::Go => {
            find_nearest_marker_within(start_dir, boundary, &["go.work", "go.mod"])
                .unwrap_or(fallback)
        }
        LspServerKind::Clangd => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "compile_commands.json",
                "CMakeLists.txt",
                ".clangd",
                "Makefile",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::CSharp => find_nearest_marker_within(
            start_dir,
            boundary,
            &["global.json", "Directory.Build.props"],
        )
        .unwrap_or(fallback),
        LspServerKind::Php => {
            find_nearest_marker_within(start_dir, boundary, &["composer.json"]).unwrap_or(fallback)
        }
        LspServerKind::Ruby => {
            find_nearest_marker_within(start_dir, boundary, &["Gemfile", ".ruby-version"])
                .unwrap_or(fallback)
        }
        LspServerKind::Kotlin => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                "settings.gradle.kts",
                "build.gradle.kts",
                "build.gradle",
                "pom.xml",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::Swift => {
            find_nearest_marker_within(start_dir, boundary, &["Package.swift"]).unwrap_or(fallback)
        }
        LspServerKind::Toml => find_nearest_marker_within(
            start_dir,
            boundary,
            &[".taplo.toml", "Cargo.toml", "pyproject.toml"],
        )
        .unwrap_or(fallback),
        LspServerKind::Lua => find_nearest_marker_within(
            start_dir,
            boundary,
            &[".luarc.json", ".luarc.jsonc", ".stylua.toml"],
        )
        .unwrap_or(fallback),
        LspServerKind::Zig => {
            find_nearest_marker_within(start_dir, boundary, &["build.zig", "build.zig.zon"])
                .unwrap_or(fallback)
        }
        LspServerKind::Terraform => {
            find_nearest_marker_within(start_dir, boundary, &["main.tf", "versions.tf"])
                .unwrap_or(fallback)
        }
        LspServerKind::GraphQl => find_nearest_marker_within(
            start_dir,
            boundary,
            &[
                ".graphqlrc",
                ".graphqlrc.json",
                ".graphqlrc.yml",
                "graphql.config.ts",
            ],
        )
        .unwrap_or(fallback),
        LspServerKind::Protobuf => {
            find_nearest_marker_within(start_dir, boundary, &["buf.yaml", "protols.toml"])
                .unwrap_or(fallback)
        }
        LspServerKind::Bash
        | LspServerKind::Yaml
        | LspServerKind::Dockerfile
        | LspServerKind::Custom => fallback,
    }
}

// ---------------------------------------------------------------------------
