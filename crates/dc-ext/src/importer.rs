use crate::models::{
    ImportItemKind, ImportPreviewItem, ImportSourceIde, ImportedKeybinding, ImportedLaunchConfig,
    ImportedSnippet, ImportedTaskConfig, ImportedThemeTokens, KeybindingImportResult,
    MigrationImportReport, ThemeContrastCheck,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, KeyBindingEntry, ThemeMode, contrast_ratio,
    detect_keymap_conflicts, normalize_chord, relative_luminance,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SCAN_DEPTH: usize = 4;
const SKIPPED_SCAN_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    ".angular",
    ".next",
    "coverage",
];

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

/// Normalizes `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` hex colors to lowercase 6- or 8-digit hex.
pub fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let b = hex.as_bytes();
            let expanded = format!(
                "#{0}{0}{1}{1}{2}{2}",
                char::from(b[0]).to_ascii_lowercase(),
                char::from(b[1]).to_ascii_lowercase(),
                char::from(b[2]).to_ascii_lowercase(),
            );
            Some(expanded)
        }
        4 => {
            let b = hex.as_bytes();
            let expanded = format!(
                "#{0}{0}{1}{1}{2}{2}{3}{3}",
                char::from(b[0]).to_ascii_lowercase(),
                char::from(b[1]).to_ascii_lowercase(),
                char::from(b[2]).to_ascii_lowercase(),
                char::from(b[3]).to_ascii_lowercase(),
            );
            Some(expanded)
        }
        6 | 8 => Some(format!("#{}", hex.to_ascii_lowercase())),
        _ => None,
    }
}

fn parse_hex_rgba(hex: &str) -> Option<(u8, u8, u8, u8)> {
    let normalized = normalize_hex_color(hex)?;
    let digits = normalized.strip_prefix('#')?;
    let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
    let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
    let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
    let a = if digits.len() == 8 {
        u8::from_str_radix(&digits[6..8], 16).ok()?
    } else {
        255
    };
    Some((r, g, b, a))
}

fn flatten_hex_over_bg(fg_hex: &str, bg_hex: &str) -> Option<String> {
    let (fr, fg, fb, fa) = parse_hex_rgba(fg_hex)?;
    if fa == 255 {
        return Some(format!("#{fr:02x}{fg:02x}{fb:02x}"));
    }
    let (br, bg, bb, _) = parse_hex_rgba(bg_hex)?;
    let alpha = f64::from(fa) / 255.0;
    let inv = 1.0 - alpha;
    let r = (f64::from(fr) * alpha + f64::from(br) * inv).round() as u8;
    let g = (f64::from(fg) * alpha + f64::from(bg) * inv).round() as u8;
    let b = (f64::from(fb) * alpha + f64::from(bb) * inv).round() as u8;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Evaluates WCAG 2.1 AA contrast pairs across a Dev Commander token map (`--dc-*`, `--ed-*`).
pub fn check_theme_tokens_contrast(
    tokens: &BTreeMap<String, String>,
) -> (Vec<ThemeContrastCheck>, Vec<String>) {
    const PAIRS: &[(&str, &str, &str, f64)] = &[
        ("UI text on surface", "--dc-text", "--dc-bg-surface", 4.5),
        ("UI text on canvas", "--dc-text", "--dc-bg-canvas", 4.5),
        (
            "Muted text on surface",
            "--dc-text-muted",
            "--dc-bg-surface",
            4.5,
        ),
        ("Editor text on background", "--ed-text", "--ed-bg", 4.5),
        ("Accent on surface", "--dc-accent", "--dc-bg-surface", 3.0),
        (
            "Accent foreground on accent",
            "--dc-accent-fg",
            "--dc-accent",
            4.5,
        ),
    ];

    let mut checks = Vec::new();
    let mut warnings = Vec::new();

    for &(pair_label, fg_token, bg_token, min_required) in PAIRS {
        let (Some(raw_fg), Some(raw_bg)) = (tokens.get(fg_token), tokens.get(bg_token)) else {
            continue;
        };
        let Some(bg_flat) = flatten_hex_over_bg(raw_bg, "#000000") else {
            continue;
        };
        let Some(fg_flat) = flatten_hex_over_bg(raw_fg, &bg_flat) else {
            continue;
        };
        let Some(ratio) = contrast_ratio(&fg_flat, &bg_flat) else {
            continue;
        };
        let passes = ratio >= min_required;
        if !passes {
            warnings.push(format!(
                "WCAG AA contrast warning ({pair_label}): {fg_token} ({raw_fg}) on {bg_token} ({raw_bg}) has contrast {ratio:.2}:1 (minimum {min_required:.1}:1)"
            ));
        }
        checks.push(ThemeContrastCheck {
            pair_label: pair_label.to_string(),
            foreground_token: fg_token.to_string(),
            background_token: bg_token.to_string(),
            foreground: raw_fg.clone(),
            background: raw_bg.clone(),
            ratio,
            min_required,
            passes_wcag_aa: passes,
        });
    }

    (checks, warnings)
}

fn slugify_id(raw: &str) -> String {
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

/// Converts a VS Code Color Theme JSON/JSONC document into Dev Commander `--dc-*`, `--ed-*`,
/// and `--syn-*` CSS custom property tokens with automatic WCAG 2.1 AA contrast checks.
pub fn import_vscode_theme_json(
    raw_json: &str,
    fallback_name: Option<&str>,
) -> DcResult<ImportedThemeTokens> {
    let cleaned = strip_jsonc(raw_json);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code theme JSON: {err}"),
        )
    })?;

    let Some(obj) = root.as_object() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code theme root must be a JSON object",
        ));
    };

    if !obj.contains_key("colors") && !obj.contains_key("tokenColors") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code theme JSON must contain 'colors' or 'tokenColors'",
        ));
    }

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_name.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("Imported VS Code Theme")
        .to_string();
    let id = format!("vscode-{}", slugify_id(&name));

    let mut raw_colors: BTreeMap<String, String> = BTreeMap::new();
    if let Some(colors_obj) = obj.get("colors").and_then(Value::as_object) {
        for (key, val) in colors_obj {
            if let Some(color_str) = val.as_str()
                && let Some(hex) = normalize_hex_color(color_str)
            {
                raw_colors.insert(key.clone(), hex);
            }
        }
    }

    let mut consumed_keys: BTreeSet<String> = BTreeSet::new();
    let mut pick_color = |candidates: &[&str]| -> Option<String> {
        for &candidate in candidates {
            if let Some(color) = raw_colors.get(candidate) {
                consumed_keys.insert(candidate.to_string());
                return Some(color.clone());
            }
        }
        None
    };

    let mut ui_tokens = BTreeMap::new();
    let mut editor_tokens = BTreeMap::new();
    let mut syntax_tokens = BTreeMap::new();

    let ui_mappings: &[(&str, &[&str])] = &[
        (
            "--dc-bg-canvas",
            &[
                "activityBar.background",
                "titleBar.activeBackground",
                "sideBar.background",
                "editor.background",
            ],
        ),
        (
            "--dc-bg-surface",
            &[
                "sideBar.background",
                "panel.background",
                "editor.background",
            ],
        ),
        (
            "--dc-bg-surface-alt",
            &[
                "editorGroupHeader.tabsBackground",
                "sideBarSectionHeader.background",
                "panel.background",
                "sideBar.background",
            ],
        ),
        (
            "--dc-bg-toolwindow",
            &[
                "panel.background",
                "sideBar.background",
                "editor.background",
            ],
        ),
        (
            "--dc-bg-hover",
            &[
                "list.hoverBackground",
                "toolbar.hoverBackground",
                "editor.lineHighlightBackground",
            ],
        ),
        (
            "--dc-bg-selected",
            &[
                "list.activeSelectionBackground",
                "list.inactiveSelectionBackground",
                "editor.selectionBackground",
            ],
        ),
        (
            "--dc-bg-header",
            &[
                "titleBar.activeBackground",
                "editorGroupHeader.tabsBackground",
                "sideBar.background",
            ],
        ),
        (
            "--dc-border",
            &[
                "panel.border",
                "sideBar.border",
                "contrastBorder",
                "editorGroup.border",
            ],
        ),
        (
            "--dc-border-subtle",
            &[
                "editorGroup.border",
                "tab.border",
                "sideBar.border",
                "panel.border",
            ],
        ),
        (
            "--dc-text",
            &["foreground", "sideBar.foreground", "editor.foreground"],
        ),
        (
            "--dc-text-muted",
            &[
                "descriptionForeground",
                "tab.inactiveForeground",
                "editorLineNumber.foreground",
            ],
        ),
        (
            "--dc-accent",
            &[
                "focusBorder",
                "button.background",
                "textLink.foreground",
                "activityBarBadge.background",
            ],
        ),
        (
            "--dc-accent-fg",
            &[
                "button.foreground",
                "activityBarBadge.foreground",
                "badge.foreground",
            ],
        ),
        (
            "--dc-success",
            &[
                "gitDecoration.addedResourceForeground",
                "testing.iconPassed",
                "terminal.ansiGreen",
            ],
        ),
        (
            "--dc-warning",
            &[
                "editorWarning.foreground",
                "list.warningForeground",
                "terminal.ansiYellow",
            ],
        ),
        (
            "--dc-danger",
            &[
                "editorError.foreground",
                "errorForeground",
                "terminal.ansiRed",
            ],
        ),
    ];

    for &(token, candidates) in ui_mappings {
        if let Some(color) = pick_color(candidates) {
            ui_tokens.insert(token.to_string(), color);
        }
    }

    let editor_mappings: &[(&str, &[&str])] = &[
        ("--ed-bg", &["editor.background"]),
        ("--ed-text", &["editor.foreground", "foreground"]),
        (
            "--ed-gutter-bg",
            &["editorGutter.background", "editor.background"],
        ),
        (
            "--ed-gutter-fg",
            &["editorLineNumber.foreground", "descriptionForeground"],
        ),
        (
            "--ed-caret",
            &[
                "editorCursor.foreground",
                "focusBorder",
                "editor.foreground",
            ],
        ),
        (
            "--ed-line-highlight",
            &["editor.lineHighlightBackground", "list.hoverBackground"],
        ),
        (
            "--ed-selection",
            &[
                "editor.selectionBackground",
                "list.activeSelectionBackground",
            ],
        ),
    ];

    for &(token, candidates) in editor_mappings {
        if let Some(color) = pick_color(candidates) {
            editor_tokens.insert(token.to_string(), color);
        }
    }

    // Derive high-contrast `--dc-accent-fg` automatically if `--dc-accent` is defined without an explicit fg.
    if let Some(accent) = ui_tokens.get("--dc-accent")
        && !ui_tokens.contains_key("--dc-accent-fg")
        && let Some(flat_accent) = flatten_hex_over_bg(accent, "#000000")
    {
        let white_ratio = contrast_ratio("#ffffff", &flat_accent).unwrap_or(0.0);
        let dark_ratio = contrast_ratio("#0b1020", &flat_accent).unwrap_or(0.0);
        let chosen = if white_ratio >= dark_ratio {
            "#ffffff"
        } else {
            "#0b1020"
        };
        ui_tokens.insert("--dc-accent-fg".to_string(), chosen.to_string());
    }

    // Map TextMate `tokenColors` into `--syn-*` tokens using specificity ranking.
    if let Some(token_colors) = obj.get("tokenColors").and_then(Value::as_array) {
        map_token_colors(token_colors, &mut syntax_tokens);
    }

    let mode = detect_theme_mode(obj, &editor_tokens, &ui_tokens);

    let mut all_tokens = BTreeMap::new();
    for (k, v) in &ui_tokens {
        all_tokens.insert(k.clone(), v.clone());
    }
    for (k, v) in &editor_tokens {
        all_tokens.insert(k.clone(), v.clone());
    }
    for (k, v) in &syntax_tokens {
        all_tokens.insert(k.clone(), v.clone());
    }

    let (contrast_checks, wcag_aa_warnings) = check_theme_tokens_contrast(&all_tokens);

    let unmapped_keys = raw_colors
        .keys()
        .filter(|k| !consumed_keys.contains(*k))
        .cloned()
        .collect();

    Ok(ImportedThemeTokens {
        id,
        name,
        mode,
        ui_tokens,
        editor_tokens,
        syntax_tokens,
        all_tokens,
        contrast_checks,
        wcag_aa_warnings,
        unmapped_keys,
    })
}

fn detect_theme_mode(
    root: &serde_json::Map<String, Value>,
    editor_tokens: &BTreeMap<String, String>,
    ui_tokens: &BTreeMap<String, String>,
) -> ThemeMode {
    if let Some(theme_type) = root.get("type").and_then(Value::as_str) {
        match theme_type.to_ascii_lowercase().as_str() {
            "light" | "hclight" | "hc-light" => return ThemeMode::Light,
            "dark" | "hc" | "hcdark" | "hc-dark" => return ThemeMode::Dark,
            _ => {}
        }
    }
    let sample_bg = editor_tokens
        .get("--ed-bg")
        .or_else(|| ui_tokens.get("--dc-bg-surface"))
        .or_else(|| ui_tokens.get("--dc-bg-canvas"));
    if let Some(bg) = sample_bg
        && let Some(flat) = flatten_hex_over_bg(bg, "#000000")
        && let Some(lum) = relative_luminance(&flat)
    {
        return if lum >= 0.45 {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
    }
    ThemeMode::Dark
}

fn map_token_colors(rules: &[Value], syntax_tokens: &mut BTreeMap<String, String>) {
    // Each entry: (target token, prioritized TextMate scope matchers).
    const SYNTAX_TARGETS: &[(&str, &[&str])] = &[
        (
            "--syn-comment",
            &["comment", "punctuation.definition.comment"],
        ),
        (
            "--syn-keyword",
            &[
                "keyword",
                "keyword.control",
                "storage.type",
                "storage.modifier",
            ],
        ),
        ("--syn-string", &["string", "string.quoted"]),
        ("--syn-number", &["constant.numeric", "constant.language"]),
        (
            "--syn-function",
            &[
                "entity.name.function",
                "support.function",
                "meta.function-call",
            ],
        ),
        (
            "--syn-type",
            &[
                "entity.name.type",
                "entity.name.class",
                "support.type",
                "support.class",
            ],
        ),
        (
            "--syn-property",
            &[
                "variable.other.property",
                "support.type.property-name",
                "meta.object-literal.key",
                "entity.name.tag",
            ],
        ),
        (
            "--syn-operator",
            &["keyword.operator", "punctuation.accessor"],
        ),
    ];

    let mut best_scores: BTreeMap<&str, (usize, String)> = BTreeMap::new();

    for rule in rules {
        let Some(rule_obj) = rule.as_object() else {
            continue;
        };
        let Some(fg_raw) = rule_obj
            .get("settings")
            .and_then(Value::as_object)
            .and_then(|s| s.get("foreground"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let Some(fg_hex) = normalize_hex_color(fg_raw) else {
            continue;
        };

        let scopes = extract_textmate_scopes(rule_obj.get("scope"));
        if scopes.is_empty() {
            continue;
        }

        for &(target_token, matchers) in SYNTAX_TARGETS {
            for scope in &scopes {
                if let Some(score) = score_scope_match(scope, matchers) {
                    let should_replace = best_scores
                        .get(target_token)
                        .is_none_or(|(prev_score, _)| score > *prev_score);
                    if should_replace {
                        best_scores.insert(target_token, (score, fg_hex.clone()));
                    }
                }
            }
        }
    }

    for (token, (_, color)) in best_scores {
        syntax_tokens.insert(token.to_string(), color);
    }
}

fn extract_textmate_scopes(scope_val: Option<&Value>) -> Vec<String> {
    let mut scopes = Vec::new();
    match scope_val {
        Some(Value::String(s)) => {
            for part in s.split(',') {
                let clean = part.trim().to_ascii_lowercase();
                if !clean.is_empty() {
                    scopes.push(clean);
                }
            }
        }
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    for part in s.split(',') {
                        let clean = part.trim().to_ascii_lowercase();
                        if !clean.is_empty() {
                            scopes.push(clean);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    scopes
}

fn score_scope_match(scope: &str, matchers: &[&str]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (priority_idx, &matcher) in matchers.iter().enumerate() {
        let priority_bonus = (matchers.len() - priority_idx) * 10;
        let candidate_score = if scope == matcher {
            // Exact match wins strongly over prefix matches.
            Some(1000 + priority_bonus)
        } else if scope
            .strip_prefix(matcher)
            .is_some_and(|rest| rest.starts_with('.'))
        {
            // Prevent `keyword.operator` from matching generic `keyword` when more specific.
            if matcher == "keyword" && scope.starts_with("keyword.operator") {
                None
            } else {
                Some(500 + priority_bonus)
            }
        } else {
            None
        };
        if let Some(score) = candidate_score {
            best = Some(best.map_or(score, |prev| prev.max(score)));
        }
    }
    best
}

/// Parses a VS Code `.code-snippets` JSONC document into normalized `ImportedSnippet` records.
pub fn import_vscode_snippets_json(
    raw_jsonc: &str,
    default_language: Option<&str>,
) -> DcResult<Vec<ImportedSnippet>> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code snippets JSON: {err}"),
        )
    })?;

    let Some(map) = root.as_object() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code snippets file must be a JSON object",
        ));
    };

    let fallback_lang = default_language
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("*")
        .to_ascii_lowercase();

    let mut ordered: BTreeMap<String, &Value> = BTreeMap::new();
    for (name, val) in map {
        ordered.insert(name.clone(), val);
    }

    let mut snippets = Vec::new();
    for (name, entry) in ordered {
        let Some(entry_obj) = entry.as_object() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Snippet '{name}' must be a JSON object"),
            ));
        };

        let prefixes = match entry_obj.get("prefix") {
            Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>(),
            _ => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Snippet '{name}' is missing a valid 'prefix'"),
                ));
            }
        };
        if prefixes.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Snippet '{name}' has an empty 'prefix' list"),
            ));
        }

        let body: Vec<String> = match entry_obj.get("body") {
            Some(Value::String(s)) => s
                .replace("\r\n", "\n")
                .split('\n')
                .map(ToOwned::to_owned)
                .collect(),
            Some(Value::Array(arr)) => arr
                .iter()
                .map(|v| {
                    v.as_str().map(|s| s.replace("\r\n", "\n")).ok_or_else(|| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Snippet '{name}' body array must contain only strings"),
                        )
                    })
                })
                .collect::<DcResult<Vec<_>>>()?,
            _ => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Snippet '{name}' is missing a valid 'body'"),
                ));
            }
        };

        let language = entry_obj
            .get("scope")
            .and_then(Value::as_str)
            .map(|scope| {
                scope
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_lang.clone());

        let description = entry_obj
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();

        let placeholders = extract_snippet_placeholders(&body);

        for (idx, prefix) in prefixes.into_iter().enumerate() {
            let id = if idx == 0 {
                format!("vscode-snippet-{}", slugify_id(&format!("{name}-{prefix}")))
            } else {
                format!(
                    "vscode-snippet-{}-{idx}",
                    slugify_id(&format!("{name}-{prefix}"))
                )
            };
            snippets.push(ImportedSnippet {
                id,
                name: name.clone(),
                prefix,
                language: language.clone(),
                body: body.clone(),
                description: description.clone(),
                source_ide: ImportSourceIde::VsCode,
                reformat: false,
                placeholders: placeholders.clone(),
            });
        }
    }

    Ok(snippets)
}

fn extract_snippet_placeholders(body: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    let joined = body.join("\n");
    let chars: Vec<char> = joined.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '\\' && i + 1 < len {
            i += 2;
            continue;
        }
        if chars[i] == '$' && i + 1 < len {
            if chars[i + 1] == '{' {
                let start = i + 2;
                let mut end = start;
                while end < len && chars[end] != '}' {
                    end += 1;
                }
                if end < len {
                    let inner: String = chars[start..end].iter().collect();
                    let label = inner
                        .split_once(':')
                        .map(|(_, rhs)| rhs)
                        .or_else(|| inner.split_once('|').map(|(lhs, _)| lhs))
                        .unwrap_or(&inner)
                        .trim()
                        .to_string();
                    if !label.is_empty() && seen.insert(label.clone()) {
                        result.push(label);
                    }
                    i = end + 1;
                    continue;
                }
            } else if chars[i + 1].is_ascii_alphanumeric() || chars[i + 1] == '_' {
                let start = i + 1;
                let mut end = start;
                while end < len && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                let ident: String = chars[start..end].iter().collect();
                if ident != "0" && seen.insert(ident.clone()) {
                    result.push(ident);
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }

    result
}

/// Parses a WebStorm / IntelliJ Live Templates XML document (`<templateSet>`) into normalized
/// Dev Commander `ImportedSnippet` records, converting `$VAR$` placeholders cleanly.
pub fn import_webstorm_live_templates_xml(
    raw_xml: &str,
    default_language: Option<&str>,
) -> DcResult<Vec<ImportedSnippet>> {
    let without_bom = raw_xml.strip_prefix('\u{FEFF}').unwrap_or(raw_xml).trim();
    if without_bom.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "WebStorm Live Templates XML is empty",
        ));
    }

    let cleaned = strip_xml_comments(without_bom);
    if !cleaned.contains("<templateSet") && !cleaned.contains("<template") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Expected WebStorm Live Templates XML containing <templateSet> or <template>",
        ));
    }

    let group_lang = extract_first_tag_attrs(&cleaned, "templateSet")
        .and_then(|attrs| attrs.get("group").cloned())
        .map(|g| normalize_webstorm_language(&g))
        .filter(|s| !s.is_empty());

    let fallback_lang = group_lang
        .or_else(|| {
            default_language
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
        })
        .unwrap_or_else(|| "*".to_string());

    let mut snippets = Vec::new();
    let mut cursor = 0;

    while let Some(rel_start) = cleaned[cursor..].find("<template") {
        let start = cursor + rel_start;
        let after_name = start + "<template".len();
        let next_byte = cleaned.as_bytes().get(after_name).copied();
        // Skip `<templateSet` or `<templateFoo`.
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')) {
            cursor = after_name;
            continue;
        }

        let Some((tag_end, self_closing)) = find_xml_tag_end(&cleaned, after_name) else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Unterminated <template> tag in WebStorm XML",
            ));
        };

        let attr_slice = if self_closing {
            &cleaned[after_name..tag_end.saturating_sub(1)]
        } else {
            &cleaned[after_name..tag_end]
        };
        let attrs = parse_xml_attributes(attr_slice);

        let (inner_body, next_cursor) = if self_closing {
            ("", tag_end + 1)
        } else {
            let body_start = tag_end + 1;
            let Some(rel_close) = cleaned[body_start..].find("</template>") else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Missing closing </template> tag in WebStorm XML",
                ));
            };
            let close_pos = body_start + rel_close;
            (
                &cleaned[body_start..close_pos],
                close_pos + "</template>".len(),
            )
        };
        cursor = next_cursor;

        let Some(prefix) = attrs
            .get("name")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "WebStorm <template> is missing required 'name' attribute",
            ));
        };

        let Some(raw_value) = attrs.get("value") else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("WebStorm <template name=\"{prefix}\"> is missing 'value' attribute"),
            ));
        };

        let description = attrs
            .get("description")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let reformat = attrs
            .get("toReformat")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));

        let var_defaults = extract_webstorm_variable_defaults(inner_body);
        let context_langs = extract_webstorm_context_languages(inner_body);
        let language = if context_langs.is_empty() {
            fallback_lang.clone()
        } else {
            context_langs.join(",")
        };

        let (converted_body, placeholders) =
            convert_webstorm_template_body(raw_value, &var_defaults);

        snippets.push(ImportedSnippet {
            id: format!(
                "webstorm-live-template-{}",
                slugify_id(&format!("{language}-{prefix}"))
            ),
            name: if description.is_empty() {
                prefix.clone()
            } else {
                description.clone()
            },
            prefix,
            language,
            body: converted_body,
            description,
            source_ide: ImportSourceIde::WebStorm,
            reformat,
            placeholders,
        });
    }

    Ok(snippets)
}

fn strip_xml_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find("<!--") {
        let start = cursor + rel;
        out.push_str(&input[cursor..start]);
        if let Some(end_rel) = input[start + 4..].find("-->") {
            cursor = start + 4 + end_rel + 3;
        } else {
            return out;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn find_xml_tag_end(input: &str, start: usize) -> Option<(usize, bool)> {
    let bytes = input.as_bytes();
    let mut i = start;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => {
                let self_closing = i > start && bytes[i - 1] == b'/';
                return Some((i, self_closing));
            }
            None => {}
        }
        i += 1;
    }
    None
}

fn extract_first_tag_attrs(xml: &str, tag_name: &str) -> Option<BTreeMap<String, String>> {
    let needle = format!("<{tag_name}");
    let start = xml.find(&needle)?;
    let after = start + needle.len();
    let (end, self_closing) = find_xml_tag_end(xml, after)?;
    let slice = if self_closing {
        &xml[after..end.saturating_sub(1)]
    } else {
        &xml[after..end]
    };
    Some(parse_xml_attributes(slice))
}

fn parse_xml_attributes(input: &str) -> BTreeMap<String, String> {
    let mut attrs = BTreeMap::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        while i < len && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        if i >= len {
            break;
        }
        let name_start = i;
        while i < len && !chars[i].is_whitespace() && chars[i] != '=' && chars[i] != '/' {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect();
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len || chars[i] != '=' {
            continue;
        }
        i += 1; // skip '='
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let quote = chars[i];
        if quote != '"' && quote != '\'' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < len && chars[i] != quote {
            i += 1;
        }
        let raw_val: String = chars[val_start..i].iter().collect();
        if i < len {
            i += 1; // skip closing quote
        }
        if !name.is_empty() {
            attrs.insert(name, decode_xml_entities(&raw_val));
        }
    }

    attrs
}

fn decode_xml_entities(raw: &str) -> String {
    let step = raw
        .replace("&#13;&#10;", "\n")
        .replace("&#x0D;&#x0A;", "\n")
        .replace("&#10;", "\n")
        .replace("&#x0A;", "\n")
        .replace("&#xA;", "\n")
        .replace("&#13;", "\r")
        .replace("&#x0D;", "\r")
        .replace("&#9;", "\t")
        .replace("&#x09;", "\t")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    step.replace("&amp;", "&")
}

fn extract_webstorm_variable_defaults(inner_xml: &str) -> BTreeMap<String, String> {
    let mut defaults = BTreeMap::new();
    let mut cursor = 0;
    while let Some(rel) = inner_xml[cursor..].find("<variable") {
        let start = cursor + rel;
        let after = start + "<variable".len();
        let Some((end, self_closing)) = find_xml_tag_end(inner_xml, after) else {
            break;
        };
        let slice = if self_closing {
            &inner_xml[after..end.saturating_sub(1)]
        } else {
            &inner_xml[after..end]
        };
        let attrs = parse_xml_attributes(slice);
        if let Some(var_name) = attrs
            .get("name")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            && let Some(raw_default) = attrs.get("defaultValue")
        {
            let cleaned = strip_surrounding_quotes(raw_default.trim());
            if !cleaned.is_empty() {
                defaults.insert(var_name.to_string(), cleaned);
            }
        }
        cursor = end + 1;
    }
    defaults
}

fn strip_surrounding_quotes(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn extract_webstorm_context_languages(inner_xml: &str) -> Vec<String> {
    let mut langs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut cursor = 0;
    while let Some(rel) = inner_xml[cursor..].find("<option") {
        let start = cursor + rel;
        let after = start + "<option".len();
        let Some((end, self_closing)) = find_xml_tag_end(inner_xml, after) else {
            break;
        };
        let slice = if self_closing {
            &inner_xml[after..end.saturating_sub(1)]
        } else {
            &inner_xml[after..end]
        };
        let attrs = parse_xml_attributes(slice);
        let enabled = attrs
            .get("value")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
        if enabled && let Some(ctx_name) = attrs.get("name") {
            let lang = normalize_webstorm_language(ctx_name);
            if !lang.is_empty() && seen.insert(lang.clone()) {
                langs.push(lang);
            }
        }
        cursor = end + 1;
    }
    langs
}

fn normalize_webstorm_language(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "typescript" | "tsx" | "ts" | "type_script" => "typescript".to_string(),
        "javascript" | "java_script" | "js" | "ecmascript6" | "jsx_html" | "jsx" => {
            "javascript".to_string()
        }
        "html" | "html_text" => "html".to_string(),
        "css" | "scss" | "sass" | "less" => "css".to_string(),
        "json" => "json".to_string(),
        "xml" => "xml".to_string(),
        "sql" => "sql".to_string(),
        "rust" => "rust".to_string(),
        "markdown" | "md" => "markdown".to_string(),
        "shell" | "bash" | "sh" => "shell".to_string(),
        "python" => "python".to_string(),
        "go" => "go".to_string(),
        "java" => "java".to_string(),
        "kotlin" => "kotlin".to_string(),
        "other" | "general" | "all" | "" => "*".to_string(),
        other => other.to_string(),
    }
}

fn convert_webstorm_template_body(
    raw_value: &str,
    var_defaults: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<String>) {
    let normalized = raw_value.replace("\r\n", "\n");
    let chars: Vec<char> = normalized.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(normalized.len() + 16);
    let mut var_indices: BTreeMap<String, usize> = BTreeMap::new();
    let mut placeholders: Vec<String> = Vec::new();
    let mut next_index: usize = 1;

    let mut i = 0;
    while i < len {
        if chars[i] == '$' {
            if i + 1 < len && chars[i + 1] == '$' {
                out.push_str("\\$");
                i += 2;
                continue;
            }
            let start = i + 1;
            let mut end = start;
            while end < len && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                end += 1;
            }
            if end > start && end < len && chars[end] == '$' {
                let var_name: String = chars[start..end].iter().collect();
                match var_name.as_str() {
                    "END" => out.push_str("$0"),
                    "SELECTION" => out.push_str("$TM_SELECTED_TEXT"),
                    _ => {
                        if let Some(&existing_idx) = var_indices.get(&var_name) {
                            out.push_str(&format!("${existing_idx}"));
                        } else {
                            let idx = next_index;
                            next_index += 1;
                            var_indices.insert(var_name.clone(), idx);
                            placeholders.push(var_name.clone());
                            let default_text = var_defaults
                                .get(&var_name)
                                .map(String::as_str)
                                .unwrap_or(&var_name);
                            out.push_str(&format!("${{{idx}:{default_text}}}"));
                        }
                    }
                }
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    let lines = out.split('\n').map(ToOwned::to_owned).collect();
    (lines, placeholders)
}

/// Imports a VS Code `keybindings.json` (JSONC) array, normalizes shortcuts, translates common
/// VS Code commands to Dev Commander action IDs, and reports conflicts against `existing_bindings`.
pub fn import_vscode_keybindings_json(
    raw_jsonc: &str,
    existing_bindings: &[KeyBindingEntry],
) -> DcResult<KeybindingImportResult> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code keybindings JSON: {err}"),
        )
    })?;

    let Some(items) = root.as_array() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code keybindings.json must be a JSON array",
        ));
    };

    let mut bindings = Vec::new();
    let mut warnings = Vec::new();
    let mut all_entries_for_conflict_check: Vec<KeyBindingEntry> = existing_bindings.to_vec();

    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            warnings.push(format!(
                "Skipped keybinding entry #{}: expected JSON object",
                idx + 1
            ));
            continue;
        };

        let raw_key = obj
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let raw_command = obj
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if raw_key.is_empty() || raw_command.is_empty() {
            warnings.push(format!(
                "Skipped keybinding entry #{}: missing 'key' or 'command'",
                idx + 1
            ));
            continue;
        }

        let (is_removal, clean_command) = match raw_command.strip_prefix('-') {
            Some(stripped) => (true, stripped.trim()),
            None => (false, raw_command),
        };

        let (action_id, mapped) = map_vscode_command_to_action(clean_command);
        if !mapped {
            warnings.push(format!(
                "Unmapped VS Code command '{clean_command}' preserved as '{action_id}'"
            ));
        }

        let shortcut = normalize_vscode_chord(raw_key);
        let when = translate_vscode_when(obj.get("when").and_then(Value::as_str));

        if !is_removal && !shortcut.is_empty() {
            all_entries_for_conflict_check.push(KeyBindingEntry {
                action_id: action_id.clone(),
                shortcut: shortcut.clone(),
                when: when.clone(),
            });
        }

        bindings.push(ImportedKeybinding {
            source_command: clean_command.to_string(),
            action_id,
            raw_key: raw_key.to_string(),
            shortcut,
            when,
            is_removal,
            mapped,
        });
    }

    let conflicts = detect_keymap_conflicts(&all_entries_for_conflict_check);

    Ok(KeybindingImportResult {
        bindings,
        conflicts,
        warnings,
    })
}

fn normalize_vscode_chord(raw: &str) -> String {
    let rewritten = raw
        .replace("win+", "cmd+")
        .replace("Win+", "Cmd+")
        .replace("WIN+", "Cmd+")
        .replace("oem_plus", "Plus")
        .replace("oem_minus", "Minus");
    normalize_chord(&rewritten)
}

fn translate_vscode_when(raw_when: Option<&str>) -> String {
    let Some(expr) = raw_when.map(str::trim).filter(|s| !s.is_empty()) else {
        return "global".to_string();
    };
    let lower = expr.to_ascii_lowercase();
    if lower.contains("terminalfocus") || lower.contains("terminal") {
        "terminal".to_string()
    } else if lower.contains("editortextfocus") || lower.contains("editorfocus") {
        "editor".to_string()
    } else if lower.contains("explorer") || lower.contains("filesexplorerfocus") {
        "explorer".to_string()
    } else if lower.contains("scm") || lower.contains("git") {
        "git".to_string()
    } else {
        "global".to_string()
    }
}

fn map_vscode_command_to_action(command: &str) -> (String, bool) {
    let mapped = match command {
        "workbench.action.showCommands" => Some("navigation.commandPalette"),
        "workbench.action.quickOpen" => Some("navigation.goToFile"),
        "workbench.action.gotoSymbol" => Some("navigation.goToSymbol"),
        "workbench.action.files.save" => Some("file.save"),
        "workbench.action.files.saveAll" => Some("file.saveAll"),
        "workbench.action.closeActiveEditor" => Some("file.closeTab"),
        "workbench.action.findInFiles" => Some("search.findInFiles"),
        "workbench.action.replaceInFiles" => Some("search.replaceInFiles"),
        "workbench.action.terminal.toggleTerminal" => Some("view.toggleTerminal"),
        "workbench.action.toggleSidebarVisibility" => Some("view.toggleProjectExplorer"),
        "workbench.action.openSettings" => Some("settings.open"),
        "editor.action.formatDocument" => Some("code.reformat"),
        "editor.action.commentLine" => Some("code.commentLine"),
        "editor.action.copyLinesDownAction" => Some("edit.duplicateLine"),
        "editor.action.deleteLines" => Some("edit.deleteLine"),
        "editor.action.triggerSuggest" => Some("code.completion"),
        "editor.action.quickFix" => Some("code.quickFix"),
        "editor.action.rename" => Some("refactor.rename"),
        "editor.action.revealDefinition" => Some("navigation.goToDefinition"),
        "editor.action.referenceSearch.trigger" => Some("navigation.findUsages"),
        "actions.find" => Some("search.findInFile"),
        "editor.action.startFindReplaceAction" => Some("search.replaceInFile"),
        _ => None,
    };

    match mapped {
        Some(action_id) => (action_id.to_string(), true),
        None => (format!("vscode.{command}"), false),
    }
}

/// Imports debug/run configurations from a VS Code `.vscode/launch.json` (JSONC) document.
pub fn import_vscode_launch_json(raw_jsonc: &str) -> DcResult<Vec<ImportedLaunchConfig>> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code launch.json: {err}"),
        )
    })?;

    let Some(configs) = root.get("configurations").and_then(Value::as_array) else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code launch.json must contain a 'configurations' array",
        ));
    };

    let mut out = Vec::new();
    for item in configs {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let request = obj
            .get("request")
            .and_then(Value::as_str)
            .unwrap_or("launch")
            .to_string();
        let adapter_type = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("node")
            .to_string();
        let program = obj
            .get("program")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let cwd = obj
            .get("cwd")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let mut env = BTreeMap::new();
        if let Some(env_obj) = obj.get("env").and_then(Value::as_object) {
            for (k, v) in env_obj {
                if let Some(s) = v.as_str() {
                    env.insert(k.clone(), s.to_string());
                }
            }
        }
        let pre_launch_task = obj
            .get("preLaunchTask")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        out.push(ImportedLaunchConfig {
            name: name.to_string(),
            request,
            adapter_type,
            program,
            args,
            cwd,
            env,
            pre_launch_task,
        });
    }

    Ok(out)
}

/// Imports workspace tasks from a VS Code `.vscode/tasks.json` (JSONC) document.
pub fn import_vscode_tasks_json(raw_jsonc: &str) -> DcResult<Vec<ImportedTaskConfig>> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code tasks.json: {err}"),
        )
    })?;

    let Some(tasks) = root.get("tasks").and_then(Value::as_array) else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code tasks.json must contain a 'tasks' array",
        ));
    };

    let mut out = Vec::new();
    for item in tasks {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(label) = obj
            .get("label")
            .or_else(|| obj.get("script"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let task_type = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("shell")
            .to_string();
        let command = obj
            .get("command")
            .or_else(|| obj.get("script"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let group = match obj.get("group") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Object(g)) => g.get("kind").and_then(Value::as_str).map(ToOwned::to_owned),
            _ => None,
        };
        let is_background = obj
            .get("isBackground")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let depends_on = match obj.get("dependsOn") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        let problem_matcher = match obj.get("problemMatcher") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect(),
            _ => Vec::new(),
        };

        out.push(ImportedTaskConfig {
            label: label.to_string(),
            task_type,
            command,
            args,
            group,
            is_background,
            depends_on,
            problem_matcher,
        });
    }

    Ok(out)
}

/// Scans ONLY the caller-provided directory for importable VS Code and WebStorm configuration
/// files and returns preview entries. Never accesses user home directories automatically.
pub fn preview_vscode_migration(dir: &Path) -> DcResult<Vec<ImportPreviewItem>> {
    validate_scan_dir(dir)?;
    let mut files = Vec::new();
    collect_candidate_files(dir, 0, &mut files)?;
    files.sort();

    let mut previews = Vec::new();
    for path in files {
        if let Some(preview) = inspect_candidate_file(dir, &path) {
            previews.push(preview);
        }
    }

    Ok(previews)
}

/// Executes migration import over ONLY the caller-provided directory (optionally filtered to
/// `selected_ids` from `preview_vscode_migration`) and produces a `MigrationImportReport`.
pub fn run_migration_import(
    dir: &Path,
    selected_ids: Option<&[String]>,
    existing_bindings: &[KeyBindingEntry],
) -> DcResult<MigrationImportReport> {
    let preview_items = preview_vscode_migration(dir)?;
    let selected_set: Option<BTreeSet<&str>> =
        selected_ids.map(|ids| ids.iter().map(String::as_str).collect());

    let mut report = MigrationImportReport {
        source_dir: dir.to_string_lossy().into_owned(),
        preview_items: preview_items
            .iter()
            .cloned()
            .map(|mut item| {
                if let Some(ref filter) = selected_set {
                    item.selected = filter.contains(item.id.as_str());
                }
                item
            })
            .collect(),
        ..MigrationImportReport::default()
    };

    let mut combined_bindings = existing_bindings.to_vec();

    for item in &report.preview_items {
        if !item.selected {
            continue;
        }
        let path = PathBuf::from(&item.source_path);
        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(err) => {
                report
                    .errors
                    .push(format!("Failed to read '{}': {}", item.source_path, err));
                continue;
            }
        };

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty());

        match item.kind {
            ImportItemKind::VscodeTheme => match import_vscode_theme_json(&content, stem) {
                Ok(theme) => {
                    report
                        .warnings
                        .extend(theme.wcag_aa_warnings.iter().cloned());
                    report.themes.push(theme);
                }
                Err(err) => report
                    .errors
                    .push(format!("Theme '{}': {}", item.label, err.message)),
            },
            ImportItemKind::VscodeSnippets => match import_vscode_snippets_json(&content, stem) {
                Ok(snips) => report.snippets.extend(snips),
                Err(err) => report
                    .errors
                    .push(format!("Snippets '{}': {}", item.label, err.message)),
            },
            ImportItemKind::WebstormLiveTemplates => {
                match import_webstorm_live_templates_xml(&content, stem) {
                    Ok(snips) => report.snippets.extend(snips),
                    Err(err) => report
                        .errors
                        .push(format!("Live templates '{}': {}", item.label, err.message)),
                }
            }
            ImportItemKind::VscodeKeybindings => {
                match import_vscode_keybindings_json(&content, &combined_bindings) {
                    Ok(res) => {
                        for b in &res.bindings {
                            if !b.is_removal && !b.shortcut.is_empty() {
                                combined_bindings.push(KeyBindingEntry {
                                    action_id: b.action_id.clone(),
                                    shortcut: b.shortcut.clone(),
                                    when: b.when.clone(),
                                });
                            }
                        }
                        report.warnings.extend(res.warnings);
                        report.keybindings.extend(res.bindings);
                    }
                    Err(err) => report
                        .errors
                        .push(format!("Keybindings '{}': {}", item.label, err.message)),
                }
            }
            ImportItemKind::VscodeLaunch => match import_vscode_launch_json(&content) {
                Ok(launches) => report.launch_configs.extend(launches),
                Err(err) => report
                    .errors
                    .push(format!("Launch '{}': {}", item.label, err.message)),
            },
            ImportItemKind::VscodeTasks => match import_vscode_tasks_json(&content) {
                Ok(tasks) => report.task_configs.extend(tasks),
                Err(err) => report
                    .errors
                    .push(format!("Tasks '{}': {}", item.label, err.message)),
            },
        }
    }

    if !report.keybindings.is_empty() {
        report.keybinding_conflicts = detect_keymap_conflicts(&combined_bindings);
    }

    Ok(report)
}

fn validate_scan_dir(dir: &Path) -> DcResult<()> {
    if !dir.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Migration source directory does not exist",
            dir,
        ));
    }
    if !dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Migration source path is not a directory",
            dir,
        ));
    }
    Ok(())
}

fn collect_candidate_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> DcResult<()> {
    if depth > MAX_SCAN_DEPTH {
        return Ok(());
    }
    let iter = fs::read_dir(dir).map_err(|err| DcError::from_io(err, dir))?;
    for entry_res in iter {
        let entry = entry_res.map_err(|err| DcError::from_io(err, dir))?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if SKIPPED_SCAN_DIRS.contains(&name.as_str()) {
                continue;
            }
            collect_candidate_files(&path, depth + 1, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn inspect_candidate_file(root: &Path, path: &Path) -> Option<ImportPreviewItem> {
    let file_name = path.file_name()?.to_str()?;
    let lower_name = file_name.to_ascii_lowercase();
    let rel_path = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let stem = path.file_stem().and_then(|s| s.to_str());
    let id_slug = slugify_id(&rel_path);

    if lower_name == "keybindings.json" {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_keybindings_json(&content, &[]) {
            Ok(res) => (res.bindings.len(), res.warnings),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("keybindings-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeKeybindings,
            label: format!("VS Code Keybindings ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name == "launch.json" {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_launch_json(&content) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("launch-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeLaunch,
            label: format!("VS Code Launch Configs ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name == "tasks.json" {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_tasks_json(&content) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("tasks-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeTasks,
            label: format!("VS Code Tasks ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name.ends_with(".code-snippets")
        || (lower_name.ends_with(".json") && rel_path.to_ascii_lowercase().contains("snippets/"))
    {
        let content = fs::read_to_string(path).ok()?;
        let (count, warnings) = match import_vscode_snippets_json(&content, stem) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("snippets-{id_slug}"),
            source_ide: ImportSourceIde::VsCode,
            kind: ImportItemKind::VscodeSnippets,
            label: format!("VS Code Snippets ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name.ends_with(".xml") {
        let content = fs::read_to_string(path).ok()?;
        if !content.contains("<templateSet") && !content.contains("<template") {
            return None;
        }
        let (count, warnings) = match import_webstorm_live_templates_xml(&content, stem) {
            Ok(items) => (items.len(), Vec::new()),
            Err(err) => (0, vec![err.message]),
        };
        return Some(ImportPreviewItem {
            id: format!("webstorm-templates-{id_slug}"),
            source_ide: ImportSourceIde::WebStorm,
            kind: ImportItemKind::WebstormLiveTemplates,
            label: format!("WebStorm Live Templates ({rel_path})"),
            source_path: path.to_string_lossy().into_owned(),
            item_count: count,
            selected: count > 0,
            warnings,
        });
    }

    if lower_name.ends_with(".json")
        && lower_name != "dc-extension.json"
        && lower_name != "package.json"
        && lower_name != "settings.json"
    {
        let content = fs::read_to_string(path).ok()?;
        if let Ok(theme) = import_vscode_theme_json(&content, stem) {
            return Some(ImportPreviewItem {
                id: format!("theme-{id_slug}"),
                source_ide: ImportSourceIde::VsCode,
                kind: ImportItemKind::VscodeTheme,
                label: format!("VS Code Theme: {} ({rel_path})", theme.name),
                source_path: path.to_string_lossy().into_owned(),
                item_count: theme.all_tokens.len(),
                selected: true,
                warnings: theme.wcag_aa_warnings,
            });
        }
    }

    None
}
