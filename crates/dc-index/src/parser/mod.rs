mod comments;
mod css;
mod imports;
mod symbols;

pub(crate) use comments::{count_brace_delta, rust_char_literal_end, strip_c_style_comments_line};
pub use css::extract_css_variables;
pub use imports::extract_imports;
pub use symbols::extract_symbols;

use dc_core::{DcError, DcErrorCode, DcResult};
use ignore::WalkBuilder;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Maximum file size indexed by default (2 MiB).
pub const DEFAULT_MAX_INDEX_FILE_BYTES: u64 = 2 * 1024 * 1024;

const IGNORED_DIR_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".angular",
    ".cache",
    "coverage",
];

/// Normalizes a workspace-relative path to forward-slash separators without leading `./` or `/`.
pub fn normalize_rel_path(rel: &str) -> String {
    let replaced = rel.replace('\\', "/");
    let mut trimmed = replaced.as_str();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    while let Some(rest) = trimmed.strip_prefix('/') {
        trimmed = rest;
    }
    trimmed.to_string()
}

/// Converts an absolute file path inside `workspace_root` into a normalized relative path.
pub fn to_rel_path(workspace_root: &Path, abs_path: &Path) -> Option<String> {
    let rel = abs_path.strip_prefix(workspace_root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy();
        if !s.is_empty() && s != "." {
            parts.push(s.into_owned());
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// Detects a canonical language identifier from a file path or extension.
pub fn detect_language(rel_path: &str) -> &'static str {
    let lower = rel_path.to_ascii_lowercase();
    let path = Path::new(&lower);
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if name == "dockerfile"
            || name.starts_with("dockerfile.")
            || name == "containerfile"
            || name.starts_with("containerfile.")
        {
            return "dockerfile";
        }
        if matches!(name, "gemfile" | "rakefile" | "guardfile" | "vagrantfile") {
            return "ruby";
        }
        if matches!(name, "go.mod" | "go.work") {
            return "go";
        }
        if name == "package.swift" {
            return "swift";
        }
        if name == "build.zig" || name == "build.zig.zon" {
            return "zig";
        }
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    match ext {
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "rs" => "rust",
        "java" => "java",
        "sql" | "ddl" | "dml" => "sql",
        "css" => "css",
        "scss" | "sass" | "less" => "scss",
        "html" | "htm" => "html",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "xml" | "svg" => "xml",
        "md" | "markdown" | "mdx" => "markdown",
        "sh" | "bash" | "zsh" | "ksh" => "bash",
        "py" | "pyi" | "pyw" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" | "csx" => "csharp",
        "php" | "phtml" => "php",
        "rb" | "rake" | "gemspec" => "ruby",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "dockerfile" | "containerfile" => "dockerfile",
        "vue" => "vue",
        "svelte" => "svelte",
        "graphql" | "gql" => "graphql",
        "lua" => "lua",
        "zig" | "zon" => "zig",
        "tf" | "tfvars" | "hcl" => "hcl",
        "proto" => "protobuf",
        _ => "text",
    }
}

/// Returns `true` if the byte slice appears to be binary (contains NUL bytes or invalid UTF-8).
pub fn is_binary_bytes(bytes: &[u8]) -> bool {
    let probe_len = bytes.len().min(8192);
    if bytes[..probe_len].contains(&0) {
        return true;
    }
    std::str::from_utf8(bytes).is_err()
}

/// Computes a lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Counts lines in `text` (0 for empty string).
pub fn count_lines(text: &str) -> u32 {
    if text.is_empty() {
        return 0;
    }
    let newlines = text.bytes().filter(|&b| b == b'\n').count();
    let total = if text.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    };
    u32::try_from(total).unwrap_or(u32::MAX)
}

/// Walks `workspace_root` respecting `.gitignore` and skipping common build/VCS directories.
pub fn walk_workspace_paths(workspace_root: &Path) -> DcResult<Vec<(String, PathBuf)>> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            workspace_root,
        ));
    }

    let mut builder = WalkBuilder::new(workspace_root);
    builder
        .standard_filters(true)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .require_git(false)
        .hidden(true)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_some_and(|ft| ft.is_dir())
                && let Some(name) = entry.file_name().to_str()
                && IGNORED_DIR_NAMES.contains(&name)
            {
                return false;
            }
            true
        });

    let mut results = Vec::new();
    for entry_res in builder.build() {
        let Ok(entry) = entry_res else {
            continue;
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.into_path();
        if let Some(rel) = to_rel_path(workspace_root, &path) {
            results.push((rel, path));
        }
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(results)
}

/// Collects readable, non-binary workspace text files as `(rel_path, content)` pairs.
pub fn collect_workspace_text_files(workspace_root: &Path) -> DcResult<Vec<(String, String)>> {
    let entries = walk_workspace_paths(workspace_root)?;
    let mut out = Vec::with_capacity(entries.len());
    for (rel, abs) in entries {
        let Ok(meta) = std::fs::metadata(&abs) else {
            continue;
        };
        if meta.len() > DEFAULT_MAX_INDEX_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&abs) else {
            continue;
        };
        if is_binary_bytes(&bytes) {
            continue;
        }
        if let Ok(text) = String::from_utf8(bytes) {
            out.push((rel, text));
        }
    }
    Ok(out)
}
