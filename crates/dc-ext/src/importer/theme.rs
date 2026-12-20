use super::{slugify_id, strip_jsonc};
use crate::models::{ImportedThemeTokens, ThemeContrastCheck};
use dc_core::{DcError, DcErrorCode, DcResult, ThemeMode, contrast_ratio, relative_luminance};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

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
