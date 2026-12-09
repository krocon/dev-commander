use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::resolve_confined_path;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EDITORCONFIG_FILE_NAME: &str = ".editorconfig";

/// Resolved `.editorconfig` formatting properties for a single file path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct EditorConfigProps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_of_line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_trailing_whitespace: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insert_final_newline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_line_length: Option<u32>,
}

#[derive(Debug, Clone, Default)]
struct ParsedEditorConfig {
    is_root: bool,
    sections: Vec<EditorConfigSection>,
}

#[derive(Debug, Clone)]
struct EditorConfigSection {
    pattern: String,
    pairs: Vec<(String, String)>,
}

/// Resolves `.editorconfig` properties for `file_path` by walking up ancestor directories
/// until a file containing `root = true` (or filesystem root) is reached.
pub fn resolve_editorconfig(file_path: &Path) -> DcResult<EditorConfigProps> {
    resolve_editorconfig_with_boundary(None, file_path)
}

/// Resolves `.editorconfig` properties for `file_path` strictly confined inside `workspace_root`
/// when provided.
///
/// Enforces canonical/symlink containment via [`resolve_confined_path`] and stops ancestor
/// traversal at `workspace_root` so `.editorconfig` files outside the workspace are never read.
pub fn resolve_editorconfig_confined(
    workspace_root: Option<&Path>,
    file_path: &Path,
) -> DcResult<EditorConfigProps> {
    resolve_editorconfig_with_boundary(workspace_root, file_path)
}

fn resolve_editorconfig_with_boundary(
    workspace_root: Option<&Path>,
    file_path: &Path,
) -> DcResult<EditorConfigProps> {
    if file_path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "File path must not be empty",
        ));
    }

    let (abs_path, canonical_boundary) = if let Some(root) = workspace_root {
        let confined = resolve_confined_path(root, file_path)?;
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        (confined, Some(canon_root))
    } else if file_path.is_absolute() {
        (file_path.to_path_buf(), None)
    } else {
        match std::env::current_dir() {
            Ok(cwd) => (cwd.join(file_path), None),
            Err(_) => (file_path.to_path_buf(), None),
        }
    };

    let Some(start_dir) = abs_path.parent() else {
        return Ok(EditorConfigProps::default());
    };

    // Walk up from closest parent to outermost root, stopping once `root = true` or boundary is reached.
    let mut chain: Vec<(PathBuf, ParsedEditorConfig)> = Vec::new();
    let mut cursor = Some(start_dir);
    while let Some(dir) = cursor {
        if let Some(ref boundary) = canonical_boundary
            && !dir.starts_with(boundary)
        {
            break;
        }
        let candidate = dir.join(EDITORCONFIG_FILE_NAME);
        if candidate.is_file() {
            let safe_candidate = if let Some(ref boundary) = canonical_boundary {
                resolve_confined_path(boundary, &candidate)?
            } else {
                candidate
            };
            let raw = std::fs::read_to_string(&safe_candidate)
                .map_err(|err| DcError::from_io(err, &safe_candidate))?;
            let parsed = parse_editorconfig(&raw);
            let is_root = parsed.is_root;
            chain.push((dir.to_path_buf(), parsed));
            if is_root {
                break;
            }
        }
        if let Some(ref boundary) = canonical_boundary
            && dir == boundary.as_path()
        {
            break;
        }
        cursor = dir.parent();
    }

    // Apply from outermost `.editorconfig` down to closest directory so inner rules win.
    chain.reverse();

    let mut props = EditorConfigProps::default();
    let mut indent_size_is_tab = false;
    let mut tab_width_explicitly_unset = false;

    for (config_dir, parsed) in &chain {
        let Some(rel_path) = relative_posix_path(config_dir, &abs_path) else {
            continue;
        };

        for section in &parsed.sections {
            if matches_editorconfig_glob(&section.pattern, &rel_path) {
                apply_section_pairs(
                    &section.pairs,
                    &mut props,
                    &mut indent_size_is_tab,
                    &mut tab_width_explicitly_unset,
                );
            }
        }
    }

    // EditorConfig spec rules coupling `indent_size` and `tab_width`.
    if indent_size_is_tab {
        props.indent_size = props.tab_width;
    } else if props.indent_size.is_some()
        && props.tab_width.is_none()
        && !tab_width_explicitly_unset
    {
        props.tab_width = props.indent_size;
    }

    Ok(props)
}

/// Checks whether an `.editorconfig` section glob matches a forward-slash relative file path.
pub fn matches_editorconfig_glob(pattern: &str, rel_path: &str) -> bool {
    let normalized_path = rel_path.replace('\\', "/");
    let trimmed_path = normalized_path.trim_start_matches('/');
    if pattern.is_empty() || trimmed_path.is_empty() {
        return false;
    }

    let Ok(regex) = compile_editorconfig_glob(pattern) else {
        return false;
    };
    regex.is_match(trimmed_path)
}

fn parse_editorconfig(content: &str) -> ParsedEditorConfig {
    let mut parsed = ParsedEditorConfig::default();
    let stripped = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut current_section: Option<EditorConfigSection> = None;

    for raw_line in stripped.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }

        if let Some(pattern) = parse_section_header(line) {
            if let Some(section) = current_section.take() {
                parsed.sections.push(section);
            }
            current_section = Some(EditorConfigSection {
                pattern: pattern.to_string(),
                pairs: Vec::new(),
            });
            continue;
        }

        if let Some((key, value)) = parse_key_value(line) {
            match &mut current_section {
                None => {
                    if key == "root" && value.eq_ignore_ascii_case("true") {
                        parsed.is_root = true;
                    }
                }
                Some(section) => {
                    section.pairs.push((key, value));
                }
            }
        }
    }

    if let Some(section) = current_section {
        parsed.sections.push(section);
    }

    parsed
}

fn parse_section_header(line: &str) -> Option<&str> {
    if !line.starts_with('[') {
        return None;
    }
    let end = line.rfind(']')?;
    if end == 0 {
        return None;
    }
    let trailing = line[end + 1..].trim();
    if !trailing.is_empty() && !trailing.starts_with('#') && !trailing.starts_with(';') {
        return None;
    }
    Some(&line[1..end])
}

fn parse_key_value(line: &str) -> Option<(String, String)> {
    let eq_idx = line.find('=').or_else(|| line.find(':'))?;
    let key = line[..eq_idx].trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let value = strip_inline_comment(line[eq_idx + 1..].trim()).to_string();
    Some((key, value))
}

fn strip_inline_comment(raw: &str) -> &str {
    // Strip trailing inline comments preceded by whitespace (`foo = bar # comment`).
    let bytes = raw.as_bytes();
    for idx in 1..bytes.len() {
        if (bytes[idx] == b'#' || bytes[idx] == b';') && bytes[idx - 1].is_ascii_whitespace() {
            return raw[..idx].trim_end();
        }
    }
    raw
}

fn apply_section_pairs(
    pairs: &[(String, String)],
    props: &mut EditorConfigProps,
    indent_size_is_tab: &mut bool,
    tab_width_explicitly_unset: &mut bool,
) {
    for (key, raw_value) in pairs {
        let lower = raw_value.to_ascii_lowercase();
        let is_unset = lower == "unset";

        match key.as_str() {
            "indent_style" => {
                if is_unset {
                    props.indent_style = None;
                } else if lower == "space" || lower == "tab" {
                    props.indent_style = Some(lower);
                }
            }
            "indent_size" => {
                if is_unset {
                    props.indent_size = None;
                    *indent_size_is_tab = false;
                } else if lower == "tab" {
                    *indent_size_is_tab = true;
                } else if let Ok(n) = lower.parse::<u32>()
                    && n > 0
                {
                    props.indent_size = Some(n);
                    *indent_size_is_tab = false;
                }
            }
            "tab_width" => {
                if is_unset {
                    props.tab_width = None;
                    *tab_width_explicitly_unset = true;
                } else if let Ok(n) = lower.parse::<u32>()
                    && n > 0
                {
                    props.tab_width = Some(n);
                    *tab_width_explicitly_unset = false;
                }
            }
            "end_of_line" => {
                if is_unset {
                    props.end_of_line = None;
                } else if matches!(lower.as_str(), "lf" | "crlf" | "cr") {
                    props.end_of_line = Some(lower);
                }
            }
            "charset" => {
                if is_unset {
                    props.charset = None;
                } else if matches!(
                    lower.as_str(),
                    "latin1" | "utf-8" | "utf-8-bom" | "utf-16be" | "utf-16le"
                ) {
                    props.charset = Some(lower);
                }
            }
            "trim_trailing_whitespace" => {
                if is_unset {
                    props.trim_trailing_whitespace = None;
                } else if let Some(b) = parse_bool(&lower) {
                    props.trim_trailing_whitespace = Some(b);
                }
            }
            "insert_final_newline" => {
                if is_unset {
                    props.insert_final_newline = None;
                } else if let Some(b) = parse_bool(&lower) {
                    props.insert_final_newline = Some(b);
                }
            }
            "max_line_length" => {
                if is_unset || lower == "off" {
                    props.max_line_length = None;
                } else if let Ok(n) = lower.parse::<u32>()
                    && n > 0
                {
                    props.max_line_length = Some(n);
                }
            }
            _ => {}
        }
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn relative_posix_path(base_dir: &Path, file_path: &Path) -> Option<String> {
    let rel = file_path.strip_prefix(base_dir).ok()?;
    let joined = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

fn compile_editorconfig_glob(raw_pattern: &str) -> Result<Regex, regex::Error> {
    let has_slash = raw_pattern.contains('/');
    let pattern = raw_pattern.strip_prefix('/').unwrap_or(raw_pattern);

    let mut regex_src = String::from("^");
    if !has_slash {
        regex_src.push_str("(?:.*/)?");
    }

    let chars: Vec<char> = pattern.chars().collect();
    translate_glob_fragment(&chars, &mut regex_src);
    regex_src.push('$');

    Regex::new(&regex_src)
}

fn translate_glob_fragment(chars: &[char], out: &mut String) {
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                if i + 1 < chars.len() {
                    push_escaped_char(chars[i + 1], out);
                    i += 2;
                } else {
                    out.push_str(r"\\");
                    i += 1;
                }
            }
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    while i < chars.len() && chars[i] == '*' {
                        i += 1;
                    }
                    if i < chars.len() && chars[i] == '/' {
                        // `**/` matches zero or more path directories.
                        out.push_str("(?:.*/)?");
                        i += 1;
                    } else {
                        out.push_str(".*");
                    }
                } else {
                    out.push_str("[^/]*");
                    i += 1;
                }
            }
            '?' => {
                out.push_str("[^/]");
                i += 1;
            }
            '[' => {
                if let Some((class_regex, next_idx)) = parse_char_class(chars, i) {
                    out.push_str(&class_regex);
                    i = next_idx;
                } else {
                    out.push_str(r"\[");
                    i += 1;
                }
            }
            '{' => {
                if let Some((brace_regex, next_idx)) = parse_brace_group(chars, i) {
                    out.push_str(&brace_regex);
                    i = next_idx;
                } else {
                    out.push_str(r"\{");
                    i += 1;
                }
            }
            ch => {
                push_escaped_char(ch, out);
                i += 1;
            }
        }
    }
}

fn parse_char_class(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut idx = start + 1;
    if idx >= chars.len() {
        return None;
    }

    let negated = chars[idx] == '!' || chars[idx] == '^';
    if negated {
        idx += 1;
    }

    let content_start = idx;
    while idx < chars.len() {
        if chars[idx] == '\\' && idx + 1 < chars.len() {
            idx += 2;
            continue;
        }
        if chars[idx] == ']' && idx > content_start {
            let mut out = String::from("[");
            if negated {
                out.push('^');
            }
            for &ch in &chars[content_start..idx] {
                if ch == '[' {
                    out.push_str(r"\[");
                } else {
                    out.push(ch);
                }
            }
            out.push(']');
            return Some((out, idx + 1));
        }
        if chars[idx] == '/' {
            // EditorConfig character classes do not match slashes.
            return None;
        }
        idx += 1;
    }
    None
}

fn parse_brace_group(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut depth = 0usize;
    let mut idx = start;
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut part_start = start + 1;

    while idx < chars.len() {
        if chars[idx] == '\\' && idx + 1 < chars.len() {
            idx += 2;
            continue;
        }
        match chars[idx] {
            '{' => {
                depth += 1;
            }
            ',' if depth == 1 => {
                parts.push((part_start, idx));
                part_start = idx + 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    parts.push((part_start, idx));
                    let inner: String = chars[start + 1..idx].iter().collect();

                    // Numeric range `{num1..num2}` when there are no commas.
                    if parts.len() == 1 {
                        if let Some(range_regex) = try_numeric_range(&inner) {
                            return Some((range_regex, idx + 1));
                        }
                        // Single-item `{foo}` without comma or range is literal per EditorConfig spec.
                        return None;
                    }

                    let mut out = String::from("(?:");
                    for (p_idx, (a, b)) in parts.iter().enumerate() {
                        if p_idx > 0 {
                            out.push('|');
                        }
                        translate_glob_fragment(&chars[*a..*b], &mut out);
                    }
                    out.push(')');
                    return Some((out, idx + 1));
                }
            }
            _ => {}
        }
        idx += 1;
    }
    None
}

fn try_numeric_range(inner: &str) -> Option<String> {
    let (left, right) = inner.split_once("..")?;
    if left.contains("..") || right.contains("..") {
        return None;
    }
    let start = left.parse::<i64>().ok()?;
    let end = right.parse::<i64>().ok()?;
    if (end - start).abs() > 10_000 {
        return None;
    }

    let step = if start <= end { 1 } else { -1 };
    let mut out = String::from("(?:");
    let mut val = start;
    let mut first = true;
    loop {
        if !first {
            out.push('|');
        }
        first = false;
        out.push_str(&regex::escape(&val.to_string()));
        if val == end {
            break;
        }
        val += step;
    }
    out.push(')');
    Some(out)
}

fn push_escaped_char(ch: char, out: &mut String) {
    match ch {
        '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '[' | ']' | '\\' | '*' | '?' => {
            out.push('\\');
            out.push(ch);
        }
        _ => out.push(ch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn resolves_nested_editorconfig_and_stops_at_root_true() {
        let outer = TempDir::new().expect("outer temp dir");
        let repo = outer.path().join("repo");
        let src = repo.join("src");
        let nested = src.join("components");
        fs::create_dir_all(&nested).expect("create nested dirs");

        // Outer config outside `root = true` must be ignored.
        fs::write(
            outer.path().join(".editorconfig"),
            "[*]\nindent_size = 8\nmax_line_length = 72\n",
        )
        .expect("write outer editorconfig");

        // Repo root config stops inheritance.
        fs::write(
            repo.join(".editorconfig"),
            concat!(
                "root = true\n",
                "\n",
                "[*]\n",
                "charset = utf-8\n",
                "end_of_line = lf\n",
                "indent_style = space\n",
                "indent_size = 2\n",
                "trim_trailing_whitespace = true\n",
                "insert_final_newline = true\n",
                "max_line_length = 100\n",
                "\n",
                "[**.rs]\n",
                "indent_size = 4\n",
                "\n",
                "[*.{ts,js}]\n",
                "indent_size = 2\n",
                "max_line_length = 120\n",
                "\n",
                "[Makefile]\n",
                "indent_style = tab\n",
                "indent_size = tab\n",
                "tab_width = 4\n",
            ),
        )
        .expect("write repo editorconfig");

        // Inner override for components directory.
        fs::write(
            nested.join(".editorconfig"),
            "[*.?s]\ntrim_trailing_whitespace = false\nmax_line_length = off\n",
        )
        .expect("write nested editorconfig");

        let ts_props = resolve_editorconfig(&nested.join("button.ts")).expect("resolve ts");
        assert_eq!(ts_props.charset.as_deref(), Some("utf-8"));
        assert_eq!(ts_props.end_of_line.as_deref(), Some("lf"));
        assert_eq!(ts_props.indent_style.as_deref(), Some("space"));
        assert_eq!(ts_props.indent_size, Some(2));
        assert_eq!(ts_props.tab_width, Some(2));
        assert_eq!(ts_props.trim_trailing_whitespace, Some(false));
        assert_eq!(ts_props.insert_final_newline, Some(true));
        assert_eq!(ts_props.max_line_length, None);

        let rs_props = resolve_editorconfig(&src.join("lib.rs")).expect("resolve rs");
        assert_eq!(rs_props.indent_size, Some(4));
        assert_eq!(rs_props.tab_width, Some(4));
        assert_eq!(rs_props.max_line_length, Some(100));

        let make_props = resolve_editorconfig(&repo.join("Makefile")).expect("resolve Makefile");
        assert_eq!(make_props.indent_style.as_deref(), Some("tab"));
        assert_eq!(make_props.indent_size, Some(4));
        assert_eq!(make_props.tab_width, Some(4));
    }

    #[test]
    fn supports_glob_patterns_ranges_and_unset() {
        assert!(matches_editorconfig_glob("*.{ts,js}", "src/app.ts"));
        assert!(matches_editorconfig_glob("*.{ts,js}", "app.js"));
        assert!(!matches_editorconfig_glob("*.{ts,js}", "src/app.tsx"));
        assert!(matches_editorconfig_glob(
            "**.rs",
            "crates/dc-core/src/lib.rs"
        ));
        assert!(matches_editorconfig_glob("src/**/*.rs", "src/lib.rs"));
        assert!(matches_editorconfig_glob("src/**/*.rs", "src/a/b/mod.rs"));
        assert!(!matches_editorconfig_glob("src/**/*.rs", "tests/a.rs"));
        assert!(matches_editorconfig_glob("file?.txt", "dir/file1.txt"));
        assert!(!matches_editorconfig_glob("file?.txt", "dir/file12.txt"));
        assert!(matches_editorconfig_glob("item-{1..3}.json", "item-2.json"));
        assert!(!matches_editorconfig_glob(
            "item-{1..3}.json",
            "item-4.json"
        ));

        let dir = TempDir::new().expect("temp dir");
        fs::write(
            dir.path().join(".editorconfig"),
            "root = true\n[*]\nindent_size = 4\n[*.md]\nindent_size = unset\ntab_width = unset\n",
        )
        .expect("write config");

        let md_props = resolve_editorconfig(&dir.path().join("README.md")).expect("resolve md");
        assert_eq!(md_props.indent_size, None);
        assert_eq!(md_props.tab_width, None);
    }

    #[test]
    fn rejects_empty_path() {
        let err = resolve_editorconfig(Path::new("")).expect_err("empty path error");
        assert_eq!(err.code, DcErrorCode::InvalidPath);
    }

    #[test]
    fn confined_resolution_stops_at_workspace_root_and_blocks_escape() {
        let outer = TempDir::new().expect("outer temp dir");
        let workspace = outer.path().join("workspace");
        let src = workspace.join("src");
        fs::create_dir_all(&src).expect("create src");

        // Parent outside workspace sets tab_width = 8 (must NEVER leak into confined workspace!)
        fs::write(
            outer.path().join(".editorconfig"),
            "[*]\nindent_size = 8\ntab_width = 8\n",
        )
        .expect("write outer editorconfig");

        // Workspace sets tab_width = 4 for .rs without `root = true`
        fs::write(
            workspace.join(".editorconfig"),
            "[*.rs]\nindent_style = tab\nindent_size = 4\ntab_width = 4\n",
        )
        .expect("write workspace editorconfig");

        let ts_props = resolve_editorconfig_confined(Some(&workspace), &src.join("app.ts"))
            .expect("resolve confined ts");
        assert_eq!(
            ts_props.tab_width, None,
            "outer .editorconfig must not leak"
        );

        let rs_props = resolve_editorconfig_confined(Some(&workspace), &src.join("lib.rs"))
            .expect("resolve confined rs");
        assert_eq!(rs_props.indent_style.as_deref(), Some("tab"));
        assert_eq!(rs_props.indent_size, Some(4));
        assert_eq!(rs_props.tab_width, Some(4));

        // Traversal outside workspace must fail with PermissionDenied / InvalidPath
        let escape_err =
            resolve_editorconfig_confined(Some(&workspace), &workspace.join("../outside.ts"))
                .expect_err("traversal outside workspace must be rejected");
        assert!(matches!(
            escape_err.code,
            DcErrorCode::PermissionDenied | DcErrorCode::InvalidPath
        ));
    }
}
