//! Workspace-confined File-Path & Import-Alias Completion engine (Prompt 004).
//!
//! Triggers inside string literals for:
//! - JS/TS `import ... from '...'`, `export ... from '...'`, `import('...')`, `require('...')`
//! - CSS `url('...')` / `url("...")` / `url(...)` / `@import '...'`
//! - HTML `src="..."` / `href="..."`
//! - Markdown `[...](...)`
//! - Rust `include_str!("...")` / `include_bytes!("...")` / `#[path = "..."]`
//! - Any relative path string beginning with `./` or `../`
//!
//! Security: every resolved directory is strictly confined to `workspace_root` using
//! `dc_core::resolve_confined_path` — path traversal escaping the workspace root and symlink
//! escapes are rejected with zero filesystem leaks.

use crate::document::EditorPosition;
use crate::highlight::LanguageId;
use dc_core::{DcResult, resolve_confined_path, strip_jsonc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

const IGNORED_PATH_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    ".angular",
    ".next",
    "coverage",
    ".turbo",
    ".cache",
];

/// Detected string-literal path context at the caret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathCompletionContext {
    /// Full path text typed inside the string up to the caret (e.g. `"./utils/str"`).
    pub raw_prefix: String,
    /// Directory prefix before the final `/` (e.g. `"./utils/"`), or empty if none.
    pub dir_prefix: String,
    /// Current segment being typed after the last `/` (e.g. `"str"`).
    pub segment_prefix: String,
    /// Whether this is a JS/TS module specifier where `.ts`/`.tsx`/`.js`/`.jsx` extensions are omitted.
    pub strip_module_extension: bool,
    /// 1-based start position of `segment_prefix` to replace on completion accept.
    pub replace_start: EditorPosition,
    /// 1-based end position (caret position).
    pub replace_end: EditorPosition,
}

/// Single file or directory completion suggestion inside a string literal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathCompletionItem {
    pub label: String,
    pub insert_text: String,
    /// `"folder"` or `"file"` matching `CompletionItemKind`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub is_dir: bool,
    pub replace_start: EditorPosition,
    pub replace_end: EditorPosition,
}

/// Detects whether 1-based `pos` inside `text` is inside a path-completable string literal.
#[must_use]
pub fn detect_path_completion_context(
    text: &str,
    language: LanguageId,
    pos: EditorPosition,
) -> Option<PathCompletionContext> {
    let line_idx = pos.line.saturating_sub(1);
    let raw_line = text.split('\n').nth(line_idx)?;
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let chars: Vec<char> = line.chars().collect();
    let caret_col0 = pos.column.saturating_sub(1).min(chars.len());
    let before: String = chars[..caret_col0].iter().collect();

    // 1. Markdown link: `[label](path|`
    if language == LanguageId::Markdown
        && let Some(paren_idx) = before.rfind("](")
    {
        let raw_prefix = &before[paren_idx + 2..];
        if !raw_prefix.contains(')') && !raw_prefix.contains(' ') {
            return Some(build_context(raw_prefix, pos, false));
        }
    }

    // 2. Unquoted CSS `url(./path|`
    if language == LanguageId::Css
        && let Some(url_idx) = before.rfind("url(")
    {
        let after_url = &before[url_idx + 4..];
        if !after_url.contains(')')
            && !after_url.starts_with('\'')
            && !after_url.starts_with('"')
            && !after_url.contains("http://")
            && !after_url.contains("https://")
        {
            return Some(build_context(after_url.trim_start(), pos, false));
        }
    }

    // 3. Find enclosing open quote (`'`, `"`, or `` ` ``) before caret on the active line
    let (quote_start_col0, raw_prefix) = find_enclosing_string_prefix(&chars, caret_col0)?;
    let before_quote: String = chars[..quote_start_col0].iter().collect();
    let before_quote_trimmed = before_quote.trim_end();

    // Determine whether this string literal is a valid path context
    let is_ts_js_import = matches!(
        language,
        LanguageId::TypeScript | LanguageId::JavaScript | LanguageId::Svelte
    ) && (before_quote_trimmed.ends_with("from")
        || before_quote_trimmed.ends_with("import")
        || before_quote_trimmed.ends_with("require(")
        || before_quote_trimmed.ends_with("import("));

    let is_css_path = language == LanguageId::Css
        && (before_quote_trimmed.ends_with("url(") || before_quote_trimmed.ends_with("@import"));

    let is_html_attr = matches!(language, LanguageId::Html | LanguageId::Svelte)
        && (before_quote_trimmed.ends_with("src=") || before_quote_trimmed.ends_with("href="));

    let is_rust_path = language == LanguageId::Rust
        && (before_quote_trimmed.ends_with("include_str!(")
            || before_quote_trimmed.ends_with("include_bytes!(")
            || before_quote_trimmed.ends_with("path =")
            || before_quote_trimmed.ends_with("path="));

    let is_explicit_relative = raw_prefix.starts_with("./")
        || raw_prefix.starts_with("../")
        || raw_prefix == "."
        || raw_prefix == "..";

    if !(is_ts_js_import || is_css_path || is_html_attr || is_rust_path || is_explicit_relative) {
        return None;
    }

    Some(build_context(&raw_prefix, pos, is_ts_js_import))
}

fn build_context(
    raw_prefix: &str,
    pos: EditorPosition,
    strip_module_extension: bool,
) -> PathCompletionContext {
    let (dir_prefix, segment_prefix) = match raw_prefix.rfind('/') {
        Some(idx) => (&raw_prefix[..=idx], &raw_prefix[idx + 1..]),
        None => ("", raw_prefix),
    };
    let seg_chars = segment_prefix.chars().count();
    let replace_start = EditorPosition::new(pos.line, pos.column.saturating_sub(seg_chars).max(1));
    PathCompletionContext {
        raw_prefix: raw_prefix.to_owned(),
        dir_prefix: dir_prefix.to_owned(),
        segment_prefix: segment_prefix.to_owned(),
        strip_module_extension,
        replace_start,
        replace_end: pos,
    }
}

fn find_enclosing_string_prefix(chars: &[char], caret_col0: usize) -> Option<(usize, String)> {
    let mut in_quote: Option<(char, usize)> = None;
    let mut escaped = false;

    for (idx, &ch) in chars.iter().take(caret_col0).enumerate() {
        if let Some((q, _)) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '\'' || ch == '"' || ch == '`' {
            in_quote = Some((ch, idx));
        }
    }

    let (_, quote_idx) = in_quote?;
    let content: String = chars[quote_idx + 1..caret_col0].iter().collect();
    Some((quote_idx, content))
}

/// Resolves workspace-confined path completions for `file_path` at `pos` inside `workspace_root`.
///
/// Rejects any path traversal (`..`) escaping `workspace_root` and any symlink escapes via
/// `dc_core::resolve_confined_path`. Also resolves `tsconfig.json` `compilerOptions.paths` / `baseUrl`.
pub fn resolve_path_completions(
    workspace_root: &Path,
    file_path: &Path,
    text: &str,
    language: LanguageId,
    pos: EditorPosition,
) -> DcResult<Vec<PathCompletionItem>> {
    let Some(ctx) = detect_path_completion_context(text, language, pos) else {
        return Ok(Vec::new());
    };

    // Always verify workspace_root and confine file_path first
    let canon_root = dc_core::canonicalize(workspace_root)
        .map_err(|err| dc_core::DcError::from_io(err, workspace_root))?;
    let confined_file = resolve_confined_path(&canon_root, file_path)?;
    let current_dir = confined_file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| canon_root.clone());

    let raw = ctx.raw_prefix.as_str();

    // Reject NUL bytes or absolute filesystem root / Windows drive prefixes inside import strings
    if raw.contains('\0') || raw.starts_with('/') || raw.starts_with('\\') || has_drive_prefix(raw)
    {
        return Ok(Vec::new());
    }

    // Check `tsconfig.json` path aliases first when not starting with `.`
    if !raw.starts_with('.') {
        return resolve_tsconfig_alias_completions(&canon_root, &current_dir, &ctx);
    }

    // Relative path (`./...` or `../...`): normalize in memory relative to `canon_root` so
    // any `..` escaping above `canon_root` is rejected immediately before touching the filesystem,
    // then pass the `..`-free relative path to `dc_core::resolve_confined_path` for symlink verification.
    let rel_from_root =
        match normalize_relative_within_root(&canon_root, &current_dir, &ctx.dir_prefix) {
            Some(rel) => rel,
            None => return Ok(Vec::new()),
        };

    let target_dir = if rel_from_root.as_os_str().is_empty() {
        canon_root.clone()
    } else {
        match resolve_confined_path(&canon_root, &rel_from_root) {
            Ok(dir) => dir,
            Err(_) => return Ok(Vec::new()),
        }
    };

    list_confined_dir_entries(&canon_root, &target_dir, &ctx)
}

#[derive(Debug, Default)]
struct TsConfigPaths {
    tsconfig_dir: PathBuf,
    base_dir: PathBuf,
    paths: BTreeMap<String, Vec<String>>,
}

fn load_nearest_tsconfig_paths(workspace_root: &Path, start_dir: &Path) -> Option<TsConfigPaths> {
    let mut cur = start_dir.to_path_buf();
    loop {
        for filename in ["tsconfig.json", "tsconfig.base.json"] {
            let candidate = cur.join(filename);
            if candidate.is_file()
                && let Ok(confined) = resolve_confined_path(workspace_root, &candidate)
                && let Ok(raw) = std::fs::read_to_string(&confined)
            {
                let stripped = strip_jsonc(&raw);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stripped)
                    && let Some(compiler) = json.get("compilerOptions")
                {
                    let base_url = compiler
                        .get("baseUrl")
                        .and_then(|v| v.as_str())
                        .unwrap_or(".");
                    let base_rel = normalize_relative_within_root(workspace_root, &cur, base_url)?;
                    let base_dir = if base_rel.as_os_str().is_empty() {
                        workspace_root.to_path_buf()
                    } else {
                        resolve_confined_path(workspace_root, &base_rel).ok()?
                    };
                    let mut paths = BTreeMap::new();
                    if let Some(obj) = compiler.get("paths").and_then(|v| v.as_object()) {
                        for (pattern, targets) in obj {
                            if let Some(arr) = targets.as_array() {
                                let list: Vec<String> = arr
                                    .iter()
                                    .filter_map(|v| v.as_str().map(str::to_owned))
                                    .collect();
                                if !list.is_empty() {
                                    paths.insert(pattern.clone(), list);
                                }
                            }
                        }
                    }
                    if !paths.is_empty() || base_url != "." {
                        return Some(TsConfigPaths {
                            tsconfig_dir: cur,
                            base_dir,
                            paths,
                        });
                    }
                }
            }
        }
        if cur == workspace_root {
            break;
        }
        let Some(parent) = cur.parent() else {
            break;
        };
        if !parent.starts_with(workspace_root) {
            break;
        }
        cur = parent.to_path_buf();
    }
    None
}

fn resolve_tsconfig_alias_completions(
    workspace_root: &Path,
    current_dir: &Path,
    ctx: &PathCompletionContext,
) -> DcResult<Vec<PathCompletionItem>> {
    let Some(tsconfig) = load_nearest_tsconfig_paths(workspace_root, current_dir) else {
        return Ok(Vec::new());
    };

    let mut items = Vec::new();
    let raw = ctx.raw_prefix.as_str();

    // 1. Suggest matching alias roots when user hasn't typed past the alias prefix yet (e.g. `@` or `@dev`)
    for (pattern, targets) in &tsconfig.paths {
        let prefix_part = pattern.trim_end_matches('*');
        if prefix_part.is_empty() {
            continue;
        }
        if let Some(suffix) = raw.strip_prefix(prefix_part) {
            // User is inside an alias (e.g. `@/components/` or `@dev-commander/ui-kit/`)
            let (sub_dir, seg) = match suffix.rfind('/') {
                Some(idx) => (&suffix[..=idx], &suffix[idx + 1..]),
                None => ("", suffix),
            };
            let mut sub_ctx = ctx.clone();
            sub_ctx.segment_prefix = seg.to_owned();
            sub_ctx.replace_start = EditorPosition::new(
                ctx.replace_end.line,
                ctx.replace_end
                    .column
                    .saturating_sub(seg.chars().count())
                    .max(1),
            );
            for target in targets {
                let target_base = target.trim_end_matches('*');
                let combined = format!("{target_base}{sub_dir}");
                if let Some(rel) =
                    normalize_relative_within_root(workspace_root, &tsconfig.base_dir, &combined)
                {
                    let resolved = if rel.as_os_str().is_empty() {
                        workspace_root.to_path_buf()
                    } else {
                        match resolve_confined_path(workspace_root, &rel) {
                            Ok(p) => p,
                            Err(_) => continue,
                        }
                    };
                    let listed = list_confined_dir_entries(workspace_root, &resolved, &sub_ctx)?;
                    items.extend(listed);
                }
            }
        } else if prefix_part
            .to_ascii_lowercase()
            .starts_with(&raw.to_ascii_lowercase())
        {
            let target_hint = targets.first().cloned();
            let replace_start = EditorPosition::new(
                ctx.replace_end.line,
                ctx.replace_end
                    .column
                    .saturating_sub(raw.chars().count())
                    .max(1),
            );
            let is_dir = prefix_part.ends_with('/');
            items.push(PathCompletionItem {
                label: prefix_part.to_owned(),
                insert_text: prefix_part.to_owned(),
                kind: if is_dir { "folder" } else { "module" }.to_owned(),
                detail: target_hint.map(|t| format!("tsconfig path -> {t}")),
                is_dir,
                replace_start,
                replace_end: ctx.replace_end,
            });
        }
    }

    // 2. Fallback to `baseUrl` directory if nothing matched in `paths` and `baseUrl != "."`
    if items.is_empty()
        && tsconfig.base_dir != tsconfig.tsconfig_dir
        && let Some(rel) =
            normalize_relative_within_root(workspace_root, &tsconfig.base_dir, &ctx.dir_prefix)
    {
        let resolved = if rel.as_os_str().is_empty() {
            workspace_root.to_path_buf()
        } else {
            match resolve_confined_path(workspace_root, &rel) {
                Ok(p) => p,
                Err(_) => return Ok(items),
            }
        };
        items.extend(list_confined_dir_entries(workspace_root, &resolved, ctx)?);
    }

    Ok(items)
}

fn list_confined_dir_entries(
    workspace_root: &Path,
    target_dir: &Path,
    ctx: &PathCompletionContext,
) -> DcResult<Vec<PathCompletionItem>> {
    if !target_dir.is_dir() {
        return Ok(Vec::new());
    }
    let Ok(read_dir) = std::fs::read_dir(target_dir) else {
        return Ok(Vec::new());
    };
    let seg_lower = ctx.segment_prefix.to_ascii_lowercase();
    let mut entries: Vec<PathCompletionItem> = Vec::new();

    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_PATH_DIRS.contains(&name.as_str()) {
            continue;
        }
        if !seg_lower.is_empty() && !name.to_ascii_lowercase().starts_with(&seg_lower) {
            continue;
        }

        // Verify every candidate entry (including symlinks) stays inside `workspace_root`
        let entry_path = entry.path();
        let Ok(confined_entry) = resolve_confined_path(workspace_root, &entry_path) else {
            continue;
        };
        let is_dir = confined_entry.is_dir();
        let label = if is_dir {
            format!("{name}/")
        } else {
            name.clone()
        };
        let insert_text = if is_dir {
            format!("{name}/")
        } else if ctx.strip_module_extension {
            strip_ts_js_ext(&name)
        } else {
            name.clone()
        };
        let rel_detail = confined_entry
            .strip_prefix(workspace_root)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"));

        entries.push(PathCompletionItem {
            label,
            insert_text,
            kind: if is_dir { "folder" } else { "file" }.to_owned(),
            detail: rel_detail,
            is_dir,
            replace_start: ctx.replace_start,
            replace_end: ctx.replace_end,
        });
    }

    // Folders first, then files, case-insensitively by label
    entries.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            a.label
                .to_ascii_lowercase()
                .cmp(&b.label.to_ascii_lowercase())
        })
    });
    entries.truncate(120);
    Ok(entries)
}

/// Resolves `rel_dir` from `start_dir` purely in memory and returns a `..`-free path relative
/// to `canon_root`, or `None` if `..` would escape above `canon_root`.
fn normalize_relative_within_root(
    canon_root: &Path,
    start_dir: &Path,
    rel_dir: &str,
) -> Option<PathBuf> {
    let start_rel = start_dir.strip_prefix(canon_root).ok()?;
    let mut stack: Vec<String> = Vec::new();
    for comp in start_rel.components() {
        if let Component::Normal(seg) = comp {
            stack.push(seg.to_string_lossy().to_string());
        }
    }

    let normalized = rel_dir.replace('\\', "/");
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            stack.pop()?; // Attempting to pop above workspace_root -> REJECT!
        } else if has_drive_prefix(seg) || seg.contains('\0') {
            return None;
        } else {
            stack.push(seg.to_owned());
        }
    }

    let mut out = PathBuf::new();
    for seg in stack {
        out.push(seg);
    }
    Some(out)
}

fn strip_ts_js_ext(name: &str) -> String {
    for ext in [
        ".d.ts", ".tsx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs",
    ] {
        if let Some(stem) = name.strip_suffix(ext)
            && !stem.is_empty()
        {
            return stem.to_owned();
        }
    }
    name.to_owned()
}

fn has_drive_prefix(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolves_relative_workspace_paths_and_filters_ignored_dirs() {
        let dir = TempDir::new().expect("temp dir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/components")).expect("mkdir components");
        std::fs::create_dir_all(root.join("src/node_modules/pkg")).expect("mkdir node_modules");
        std::fs::create_dir_all(root.join(".git")).expect("mkdir .git");
        std::fs::create_dir_all(root.join("target")).expect("mkdir target");
        std::fs::write(root.join("src/app.ts"), "").expect("write app.ts");
        std::fs::write(root.join("src/utils.ts"), "").expect("write utils.ts");
        std::fs::write(root.join("src/components/button.ts"), "").expect("write button.ts");

        let src = "import { x } from './'";
        let items = resolve_path_completions(
            root,
            &root.join("src/app.ts"),
            src,
            LanguageId::TypeScript,
            EditorPosition::new(1, 22),
        )
        .expect("resolve paths");

        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"components/"));
        assert!(labels.contains(&"utils.ts"));
        assert!(!labels.contains(&"node_modules/"));
        assert!(!labels.contains(&".git/"));
        assert!(!labels.contains(&"target/"));

        let utils = items.iter().find(|i| i.label == "utils.ts").expect("utils");
        assert_eq!(utils.insert_text, "utils");
        assert_eq!(utils.kind, "file");
        let comp_dir = items
            .iter()
            .find(|i| i.label == "components/")
            .expect("components/");
        assert_eq!(comp_dir.kind, "folder");
        assert!(comp_dir.is_dir);
    }

    #[test]
    fn blocks_path_traversal_escaping_workspace_root() {
        let dir = TempDir::new().expect("temp dir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/index.ts"), "").expect("write index.ts");

        let traversal = "import x from '../../../../etc/'";
        let items = resolve_path_completions(
            root,
            &root.join("src/index.ts"),
            traversal,
            LanguageId::TypeScript,
            EditorPosition::new(1, 32),
        )
        .expect("confined call should return empty, not leak host files");
        assert!(items.is_empty());

        let abs_escape = "import x from '/etc/'";
        let abs_items = resolve_path_completions(
            root,
            &root.join("src/index.ts"),
            abs_escape,
            LanguageId::TypeScript,
            EditorPosition::new(1, 21),
        )
        .expect("abs escape blocked");
        assert!(abs_items.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn blocks_symlink_escaping_workspace_root() {
        use std::os::unix::fs::symlink;

        let outside = TempDir::new().expect("outside dir");
        std::fs::write(outside.path().join("secret.txt"), "top-secret").expect("write secret");

        let ws = TempDir::new().expect("workspace dir");
        let root = ws.path();
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::write(root.join("src/app.ts"), "").expect("write app.ts");
        std::fs::write(root.join("src/safe.ts"), "").expect("write safe.ts");
        symlink(outside.path(), root.join("src/escape_link")).expect("create escape symlink");

        let items = resolve_path_completions(
            root,
            &root.join("src/app.ts"),
            "import x from './'",
            LanguageId::TypeScript,
            EditorPosition::new(1, 18),
        )
        .expect("resolve paths");
        assert!(items.iter().any(|i| i.label == "safe.ts"));
        assert!(!items.iter().any(|i| i.label.starts_with("escape_link")));

        let traversed = resolve_path_completions(
            root,
            &root.join("src/app.ts"),
            "import x from './escape_link/'",
            LanguageId::TypeScript,
            EditorPosition::new(1, 30),
        )
        .expect("symlink escape blocked");
        assert!(traversed.is_empty());
    }

    #[test]
    fn resolves_tsconfig_paths_aliases_and_rust_include_str() {
        let dir = TempDir::new().expect("temp dir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/shared")).expect("mkdir shared");
        std::fs::write(root.join("src/shared/theme.ts"), "").expect("write theme.ts");
        std::fs::write(root.join("src/main.ts"), "").expect("write main.ts");
        std::fs::write(
            root.join("tsconfig.json"),
            r#"{
              // JSONC comment supported
              "compilerOptions": {
                "baseUrl": ".",
                "paths": {
                  "@shared/*": ["src/shared/*"]
                }
              }
            }"#,
        )
        .expect("write tsconfig.json");

        let alias_src = "import { t } from '@shared/'";
        let items = resolve_path_completions(
            root,
            &root.join("src/main.ts"),
            alias_src,
            LanguageId::TypeScript,
            EditorPosition::new(1, 28),
        )
        .expect("alias completions");
        assert!(
            items
                .iter()
                .any(|i| i.label == "theme.ts" && i.insert_text == "theme")
        );

        // Rust include_str! keeps file extension intact
        std::fs::write(root.join("src/prompt.txt"), "hello").expect("write prompt.txt");
        std::fs::write(root.join("src/lib.rs"), "").expect("write lib.rs");
        let rust_src = r#"const TXT: &str = include_str!("./pr");"#;
        let rust_items = resolve_path_completions(
            root,
            &root.join("src/lib.rs"),
            rust_src,
            LanguageId::Rust,
            EditorPosition::new(1, 37),
        )
        .expect("rust include_str completions");
        assert_eq!(rust_items.len(), 1);
        assert_eq!(rust_items[0].insert_text, "prompt.txt");
    }
}
