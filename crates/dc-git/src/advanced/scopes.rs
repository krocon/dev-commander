//! Conventional Commits scope suggestion ranked by changed-path frequency.

use std::collections::HashMap;
use std::path::Path;

/// Suggests deduplicated Conventional Commit scopes ranked by frequency across `changed_paths`.
pub fn suggest_conventional_scopes(changed_paths: &[String]) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();

    for raw in changed_paths {
        let normalized = raw.trim().replace('\\', "/");
        let trimmed = normalized.trim_start_matches("./").trim_start_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
        if let Some(scope) = infer_scope_from_segments(&segments) {
            *counts.entry(scope).or_insert(0) += 1;
        }
    }

    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|(a_scope, a_count), (b_scope, b_count)| {
        b_count.cmp(a_count).then_with(|| a_scope.cmp(b_scope))
    });
    ranked.into_iter().map(|(scope, _)| scope).collect()
}

fn infer_scope_from_segments(segments: &[&str]) -> Option<String> {
    let first = *segments.first()?;
    let lower_first = first.to_ascii_lowercase();

    // Monorepo container directories -> child crate/package/app name.
    if matches!(
        lower_first.as_str(),
        "crates" | "packages" | "apps" | "libs" | "services" | "modules" | "plugins"
    ) && let Some(child) = segments.get(1)
    {
        return sanitize_scope_token(child);
    }

    if lower_first == ".github" {
        return Some("ci".to_string());
    }
    if lower_first == "docs" || lower_first == ".prompts" {
        return Some("docs".to_string());
    }
    if lower_first == "tests" || lower_first == "e2e" {
        return Some("tests".to_string());
    }
    if lower_first == "src" {
        if let Some(child) = segments.get(1) {
            let stem = Path::new(child)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(child);
            return sanitize_scope_token(stem);
        }
        return Some("core".to_string());
    }

    if segments.len() == 1 {
        return match lower_first.as_str() {
            "cargo.toml"
            | "cargo.lock"
            | "package.json"
            | "pnpm-lock.yaml"
            | "pnpm-workspace.yaml" => Some("deps".to_string()),
            "readme.md" | "changelog.md" | "agents.md" | "gemini.md" => Some("docs".to_string()),
            _ => {
                let stem = Path::new(first)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(first);
                sanitize_scope_token(stem)
            }
        };
    }

    sanitize_scope_token(first)
}

fn sanitize_scope_token(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('.')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
