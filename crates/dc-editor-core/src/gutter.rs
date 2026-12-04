//! Extended editor gutter markers, line-number modes, and scrollbar overview stripes.

use crate::deco::{DecorationKind, FrameDecoration};
use crate::extras::{detect_runnable_script, extract_css_colors};
use crate::folding::FoldRange;
use crate::highlight::LanguageId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// Line numbering display strategy for the editor gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineNumberMode {
    #[default]
    Absolute,
    Relative,
    Hybrid,
}

/// Extensible gutter icon kinds rendered beside line numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GutterIconKind {
    FoldExpanded,
    FoldCollapsed,
    VcsAdded,
    VcsModified,
    VcsDeleted,
    CssColor,
    IntentionBulb,
    RunPlay,
}

/// A single gutter marker anchored to a 1-based line number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GutterMarker {
    /// 1-based line number.
    pub line_number: usize,
    pub kind: GutterIconKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

/// Category of a scrollbar overview stripe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverviewStripeKind {
    Error,
    Warning,
    Info,
    SearchHit,
    Bookmark,
    VcsAdded,
    VcsModified,
    VcsDeleted,
}

/// Normalized scrollbar overview stripe projected onto `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrollbarStripe {
    /// 1-based line number.
    pub line_number: usize,
    /// Vertical ratio in `[0.0, 1.0]`.
    pub position_ratio: f64,
    pub kind: OverviewStripeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// Computes the number shown in the gutter for 1-based `line` given `caret_line` and `mode`.
pub fn compute_gutter_display_number(
    mode: LineNumberMode,
    line: usize,
    caret_line: usize,
) -> usize {
    match mode {
        LineNumberMode::Absolute => line,
        LineNumberMode::Relative => line.abs_diff(caret_line),
        LineNumberMode::Hybrid => {
            if line == caret_line {
                line
            } else {
                line.abs_diff(caret_line)
            }
        }
    }
}

/// Extracts gutter markers for `text`, `lang`, optional `file_path`, and `folds`:
/// - Fold chevrons (`FoldExpanded` / `FoldCollapsed`)
/// - Runnable `package.json` scripts (`RunPlay`)
/// - Rust `fn main`, `#[test]`, `#[tokio::test]`, `#[async_std::test]` (`RunPlay`)
/// - SQL runnable statements (`RunPlay`)
/// - CSS color swatches (`CssColor`)
/// - Quick-fix intention hints (`IntentionBulb`)
pub fn extract_gutter_markers(
    text: &str,
    lang: LanguageId,
    file_path: Option<&str>,
    folds: &[FoldRange],
) -> Vec<GutterMarker> {
    let mut markers = Vec::new();
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    // 1. Fold chevrons (one per unique start line)
    let mut fold_seen = HashSet::new();
    for fold in folds {
        if fold_seen.insert(fold.start_line) {
            markers.push(GutterMarker {
                line_number: fold.start_line,
                kind: if fold.collapsed {
                    GutterIconKind::FoldCollapsed
                } else {
                    GutterIconKind::FoldExpanded
                },
                label: if fold.collapsed {
                    format!("Expand {}", fold.label)
                } else {
                    format!("Collapse {}", fold.label)
                },
                payload: Some(format!("{}:{}", fold.start_line, fold.end_line)),
            });
        }
    }

    // 2. Runnable `package.json` scripts
    let is_package_json = file_path.is_some_and(|p| {
        Path::new(p)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("package.json"))
    });
    if is_package_json {
        extract_package_json_scripts(&lines, &mut markers);
    }

    // 3. Rust runnable `fn main` and `#[test]` / `#[tokio::test]`
    if lang == LanguageId::Rust {
        extract_rust_runnables(&lines, &mut markers);
    }

    // 4. SQL runnable statements
    if lang == LanguageId::Sql {
        extract_sql_runnables(&lines, &mut markers);
    }

    // 5. CSS color swatches
    if matches!(
        lang,
        LanguageId::Css
            | LanguageId::Html
            | LanguageId::Svelte
            | LanguageId::TypeScript
            | LanguageId::JavaScript
            | LanguageId::Json
    ) {
        for (idx, line) in lines.iter().enumerate() {
            if let Some(swatch) = extract_css_colors(line).into_iter().next() {
                markers.push(GutterMarker {
                    line_number: idx + 1,
                    kind: GutterIconKind::CssColor,
                    label: format!("Color {}", swatch.raw),
                    payload: Some(swatch.hex),
                });
            }
        }
    }

    // 6. Lightweight intention bulbs (TODO/FIXME, `console.log`, Rust `.unwrap()`)
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.contains("TODO:") || trimmed.contains("FIXME:") {
            markers.push(GutterMarker {
                line_number: idx + 1,
                kind: GutterIconKind::IntentionBulb,
                label: "Review TODO/FIXME comment".to_owned(),
                payload: Some("todo".to_owned()),
            });
        } else if lang == LanguageId::Rust && trimmed.contains(".unwrap()") {
            markers.push(GutterMarker {
                line_number: idx + 1,
                kind: GutterIconKind::IntentionBulb,
                label: "Replace .unwrap() with ? or explicit error handling".to_owned(),
                payload: Some("replace-unwrap".to_owned()),
            });
        }
    }

    markers.sort_by_key(|m| (m.line_number, gutter_kind_order(m.kind)));
    markers
}

fn extract_package_json_scripts(lines: &[&str], markers: &mut Vec<GutterMarker>) {
    let mut in_scripts = false;
    let mut brace_depth = 0_usize;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if !in_scripts {
            if trimmed.starts_with("\"scripts\"") && trimmed.contains('{') {
                in_scripts = true;
                brace_depth = 1;
            }
            continue;
        }

        let opens = trimmed.bytes().filter(|&b| b == b'{').count();
        let closes = trimmed.bytes().filter(|&b| b == b'}').count();
        if brace_depth == 1
            && let Some(script_name) = detect_runnable_script(trimmed)
        {
            markers.push(GutterMarker {
                line_number: idx + 1,
                kind: GutterIconKind::RunPlay,
                label: format!("Run script '{script_name}'"),
                payload: Some(format!("npm:{script_name}")),
            });
        }
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);
        if brace_depth == 0 {
            in_scripts = false;
        }
    }
}

fn extract_rust_runnables(lines: &[&str], markers: &mut Vec<GutterMarker>) {
    let mut pending_test_attr = false;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let is_test_attr = is_rust_test_attribute(trimmed);
        if is_test_attr {
            pending_test_attr = true;
            // Handle single-line `#[test] fn foo()`
            if let Some(fn_name) = extract_rust_fn_name(trimmed) {
                markers.push(GutterMarker {
                    line_number: idx + 1,
                    kind: GutterIconKind::RunPlay,
                    label: format!("Run test '{fn_name}'"),
                    payload: Some(format!("cargo-test:{fn_name}")),
                });
                pending_test_attr = false;
            }
            continue;
        }

        if trimmed.starts_with("#[") || trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }

        if let Some(fn_name) = extract_rust_fn_name(trimmed) {
            if pending_test_attr {
                markers.push(GutterMarker {
                    line_number: idx + 1,
                    kind: GutterIconKind::RunPlay,
                    label: format!("Run test '{fn_name}'"),
                    payload: Some(format!("cargo-test:{fn_name}")),
                });
                pending_test_attr = false;
            } else if fn_name == "main" {
                markers.push(GutterMarker {
                    line_number: idx + 1,
                    kind: GutterIconKind::RunPlay,
                    label: "Run main".to_owned(),
                    payload: Some("cargo-run:main".to_owned()),
                });
            }
        } else {
            pending_test_attr = false;
        }
    }
}

fn is_rust_test_attribute(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    compact.starts_with("#[test]")
        || compact.starts_with("#[tokio::test")
        || compact.starts_with("#[async_std::test")
        || compact.starts_with("#[actix_rt::test")
}

fn extract_rust_fn_name(trimmed: &str) -> Option<&str> {
    let fn_pos = trimmed.find("fn ")?;
    // Ensure `fn` is not part of a larger identifier.
    if fn_pos > 0 {
        let prev = trimmed[..fn_pos].chars().next_back()?;
        if prev.is_ascii_alphanumeric() || prev == '_' {
            return None;
        }
    }
    let after = trimmed[fn_pos + 3..].trim_start();
    let end = after
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_alphanumeric() || *ch == '_')
        .last()
        .map(|(i, c)| i + c.len_utf8())?;
    let name = &after[..end];
    if name.is_empty() { None } else { Some(name) }
}

fn extract_sql_runnables(lines: &[&str], markers: &mut Vec<GutterMarker>) {
    let mut awaiting_statement = true;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("--") || trimmed.starts_with("/*") {
            continue;
        }
        if awaiting_statement {
            let first_word = trimmed
                .split(|c: char| c.is_whitespace() || c == '(' || c == ';')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            if matches!(
                first_word.as_str(),
                "SELECT" | "INSERT" | "UPDATE" | "DELETE" | "CREATE" | "ALTER" | "DROP" | "WITH"
            ) {
                markers.push(GutterMarker {
                    line_number: idx + 1,
                    kind: GutterIconKind::RunPlay,
                    label: format!("Run SQL {first_word}"),
                    payload: Some(format!("sql:line:{}", idx + 1)),
                });
                awaiting_statement = false;
            }
        }
        if trimmed.contains(';') {
            awaiting_statement = true;
        }
    }
}

/// Projects diagnostics, search hits, bookmarks, and VCS diff lines into normalized scrollbar stripes.
pub fn compute_overview_stripes(
    total_lines: usize,
    decorations: &[FrameDecoration],
    search_lines: &[usize],
    bookmark_lines: &[usize],
    vcs_lines: &[(usize, GutterIconKind)],
) -> Vec<ScrollbarStripe> {
    let mut stripes = Vec::new();
    let ratio_for = |line: usize| -> f64 {
        if total_lines <= 1 {
            0.0
        } else {
            ((line.saturating_sub(1)) as f64 / (total_lines - 1) as f64).clamp(0.0, 1.0)
        }
    };

    for deco in decorations {
        let kind = match deco.kind {
            DecorationKind::Error => OverviewStripeKind::Error,
            DecorationKind::Warning => OverviewStripeKind::Warning,
            DecorationKind::SearchHit => OverviewStripeKind::SearchHit,
            DecorationKind::Info
            | DecorationKind::Hint
            | DecorationKind::Deprecated
            | DecorationKind::Unused => OverviewStripeKind::Info,
        };
        stripes.push(ScrollbarStripe {
            line_number: deco.line_number,
            position_ratio: ratio_for(deco.line_number),
            kind,
            tooltip: deco.message.clone(),
        });
    }

    for &line in search_lines {
        if line >= 1 {
            stripes.push(ScrollbarStripe {
                line_number: line,
                position_ratio: ratio_for(line),
                kind: OverviewStripeKind::SearchHit,
                tooltip: Some("Search match".to_owned()),
            });
        }
    }

    for &line in bookmark_lines {
        if line >= 1 {
            stripes.push(ScrollbarStripe {
                line_number: line,
                position_ratio: ratio_for(line),
                kind: OverviewStripeKind::Bookmark,
                tooltip: Some("Bookmark".to_owned()),
            });
        }
    }

    for &(line, vcs_kind) in vcs_lines {
        let stripe_kind = match vcs_kind {
            GutterIconKind::VcsAdded => OverviewStripeKind::VcsAdded,
            GutterIconKind::VcsModified => OverviewStripeKind::VcsModified,
            GutterIconKind::VcsDeleted => OverviewStripeKind::VcsDeleted,
            _ => continue,
        };
        if line >= 1 {
            stripes.push(ScrollbarStripe {
                line_number: line,
                position_ratio: ratio_for(line),
                kind: stripe_kind,
                tooltip: Some(match stripe_kind {
                    OverviewStripeKind::VcsAdded => "Git added".to_owned(),
                    OverviewStripeKind::VcsModified => "Git modified".to_owned(),
                    OverviewStripeKind::VcsDeleted => "Git deleted".to_owned(),
                    _ => String::new(),
                }),
            });
        }
    }

    stripes.sort_by_key(|s| (s.line_number, stripe_priority(s.kind)));
    let mut seen = HashSet::new();
    stripes.retain(|s| seen.insert((s.line_number, s.kind)));
    stripes
}

fn gutter_kind_order(kind: GutterIconKind) -> u8 {
    match kind {
        GutterIconKind::VcsAdded | GutterIconKind::VcsModified | GutterIconKind::VcsDeleted => 0,
        GutterIconKind::RunPlay => 1,
        GutterIconKind::IntentionBulb => 2,
        GutterIconKind::CssColor => 3,
        GutterIconKind::FoldExpanded | GutterIconKind::FoldCollapsed => 4,
    }
}

fn stripe_priority(kind: OverviewStripeKind) -> u8 {
    match kind {
        OverviewStripeKind::Error => 0,
        OverviewStripeKind::Warning => 1,
        OverviewStripeKind::SearchHit => 2,
        OverviewStripeKind::Bookmark => 3,
        OverviewStripeKind::Info => 4,
        OverviewStripeKind::VcsAdded
        | OverviewStripeKind::VcsModified
        | OverviewStripeKind::VcsDeleted => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folding::compute_fold_ranges;

    #[test]
    fn computes_absolute_relative_and_hybrid_line_numbers() {
        assert_eq!(
            compute_gutter_display_number(LineNumberMode::Absolute, 12, 10),
            12
        );
        assert_eq!(
            compute_gutter_display_number(LineNumberMode::Relative, 10, 10),
            0
        );
        assert_eq!(
            compute_gutter_display_number(LineNumberMode::Relative, 13, 10),
            3
        );
        assert_eq!(
            compute_gutter_display_number(LineNumberMode::Relative, 7, 10),
            3
        );
        assert_eq!(
            compute_gutter_display_number(LineNumberMode::Hybrid, 10, 10),
            10
        );
        assert_eq!(
            compute_gutter_display_number(LineNumberMode::Hybrid, 13, 10),
            3
        );
    }

    #[test]
    fn detects_package_json_runnable_scripts() {
        let pkg = r#"{
  "name": "demo",
  "scripts": {
    "dev": "vite",
    "test": "vitest run"
  },
  "dependencies": {
    "lodash": "4.17.21"
  }
}"#;
        let folds = compute_fold_ranges(pkg, LanguageId::Json);
        let markers =
            extract_gutter_markers(pkg, LanguageId::Json, Some("/repo/package.json"), &folds);
        let runs: Vec<&GutterMarker> = markers
            .iter()
            .filter(|m| m.kind == GutterIconKind::RunPlay)
            .collect();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].line_number, 4);
        assert_eq!(runs[0].payload.as_deref(), Some("npm:dev"));
        assert_eq!(runs[1].line_number, 5);
        assert_eq!(runs[1].payload.as_deref(), Some("npm:test"));
    }

    #[test]
    fn detects_rust_main_and_tests_in_gutter() {
        let rs = r#"fn main() {
    println!("hi");
}

#[test]
fn parses_fast() {
    assert_eq!(1, 1);
}

#[tokio::test]
async fn handles_async() {
    assert!(true);
}"#;
        let folds = compute_fold_ranges(rs, LanguageId::Rust);
        let markers = extract_gutter_markers(rs, LanguageId::Rust, Some("src/main.rs"), &folds);
        let runs: Vec<&GutterMarker> = markers
            .iter()
            .filter(|m| m.kind == GutterIconKind::RunPlay)
            .collect();
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].line_number, 1);
        assert_eq!(runs[0].payload.as_deref(), Some("cargo-run:main"));
        assert_eq!(runs[1].line_number, 6);
        assert_eq!(runs[1].payload.as_deref(), Some("cargo-test:parses_fast"));
        assert_eq!(runs[2].line_number, 11);
        assert_eq!(runs[2].payload.as_deref(), Some("cargo-test:handles_async"));
    }

    #[test]
    fn detects_sql_runnables_and_css_color_swatches() {
        let sql = "SELECT * FROM users;\n\nUPDATE users SET active = true;";
        let sql_markers = extract_gutter_markers(sql, LanguageId::Sql, Some("q.sql"), &[]);
        assert_eq!(
            sql_markers
                .iter()
                .filter(|m| m.kind == GutterIconKind::RunPlay)
                .count(),
            2
        );

        let css = ".btn {\n  background: #2563eb;\n}";
        let folds = compute_fold_ranges(css, LanguageId::Css);
        let css_markers = extract_gutter_markers(css, LanguageId::Css, Some("a.css"), &folds);
        assert!(
            css_markers
                .iter()
                .any(|m| m.kind == GutterIconKind::FoldExpanded && m.line_number == 1)
        );
        assert!(
            css_markers
                .iter()
                .any(|m| m.kind == GutterIconKind::CssColor
                    && m.line_number == 2
                    && m.payload.as_deref() == Some("#2563eb"))
        );
    }

    #[test]
    fn computes_overview_stripes_with_normalized_ratios() {
        let decos = vec![
            FrameDecoration {
                line_number: 1,
                start_col: 0,
                end_col: 4,
                kind: DecorationKind::Error,
                owner: "lsp".to_owned(),
                message: Some("syntax error".to_owned()),
                gutter: None,
                whole_line: false,
            },
            FrameDecoration {
                line_number: 6,
                start_col: 0,
                end_col: 3,
                kind: DecorationKind::Warning,
                owner: "lsp".to_owned(),
                message: Some("unused".to_owned()),
                gutter: None,
                whole_line: false,
            },
        ];

        let stripes =
            compute_overview_stripes(11, &decos, &[6], &[11], &[(3, GutterIconKind::VcsAdded)]);
        assert_eq!(stripes.len(), 5);
        assert_eq!(stripes[0].line_number, 1);
        assert!((stripes[0].position_ratio - 0.0).abs() < f64::EPSILON);
        assert_eq!(stripes[0].kind, OverviewStripeKind::Error);

        assert_eq!(stripes[1].line_number, 3);
        assert!((stripes[1].position_ratio - 0.2).abs() < 1e-6);
        assert_eq!(stripes[1].kind, OverviewStripeKind::VcsAdded);

        assert_eq!(stripes[2].line_number, 6);
        assert!((stripes[2].position_ratio - 0.5).abs() < 1e-6);
        assert_eq!(stripes[2].kind, OverviewStripeKind::Warning);

        assert_eq!(stripes[3].line_number, 6);
        assert_eq!(stripes[3].kind, OverviewStripeKind::SearchHit);

        assert_eq!(stripes[4].line_number, 11);
        assert!((stripes[4].position_ratio - 1.0).abs() < f64::EPSILON);
        assert_eq!(stripes[4].kind, OverviewStripeKind::Bookmark);
    }
}
