mod migration;
mod snippets;
mod theme;
mod vscode_configs;

pub use migration::{preview_vscode_migration, run_migration_import};
pub use snippets::{import_vscode_snippets_json, import_webstorm_live_templates_xml};
pub use theme::{check_theme_tokens_contrast, import_vscode_theme_json, normalize_hex_color};
pub use vscode_configs::{
    import_vscode_keybindings_json, import_vscode_launch_json, import_vscode_tasks_json,
};

/// Strips UTF-8 BOM, `//` line comments, `/* ... */` block comments, and trailing commas
/// outside JSON string literals so VS Code JSONC files parse cleanly with `serde_json`.
pub fn strip_jsonc(input: &str) -> String {
    let trimmed = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let chars: Vec<char> = trimmed.chars().collect();
    let len = chars.len();
    let mut without_comments = String::with_capacity(trimmed.len());

    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < len {
        let ch = chars[i];
        if in_string {
            without_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            without_comments.push(ch);
            i += 1;
        } else if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            i += 2;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    without_comments.push('\n');
                }
                i += 1;
            }
            if i + 1 < len {
                i += 2;
            } else {
                i = len;
            }
        } else {
            without_comments.push(ch);
            i += 1;
        }
    }

    // Second pass: remove trailing commas before `}` or `]` outside string literals.
    let clean_chars: Vec<char> = without_comments.chars().collect();
    let clean_len = clean_chars.len();
    let mut out = String::with_capacity(without_comments.len());
    let mut j = 0;
    in_string = false;
    escaped = false;

    while j < clean_len {
        let ch = clean_chars[j];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            j += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            j += 1;
        } else if ch == ',' {
            let mut look = j + 1;
            while look < clean_len && clean_chars[look].is_whitespace() {
                look += 1;
            }
            if look < clean_len && (clean_chars[look] == '}' || clean_chars[look] == ']') {
                j += 1;
            } else {
                out.push(',');
                j += 1;
            }
        } else {
            out.push(ch);
            j += 1;
        }
    }

    out
}

pub(super) fn slugify_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "imported".to_string()
    } else {
        out
    }
}
