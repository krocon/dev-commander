use crate::importer::check_theme_tokens_contrast;
use crate::models::{
    CURRENT_ENGINE_VERSION, ExtensionContributes, ExtensionManifest, ExtensionPermission,
    ExtensionValidationIssue, ValidationSeverity,
};
use std::collections::BTreeSet;
use std::path::{Component, Path};

/// Parsed SemVer triple `(major, minor, patch)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Parses a `MAJOR.MINOR.PATCH` SemVer string (optional `-prerelease` / `+build` suffixes).
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split_once('+').map_or(trimmed, |(lhs, _)| lhs);
    let core = without_build
        .split_once('-')
        .map_or(without_build, |(lhs, _)| lhs);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

/// Evaluates whether `current` satisfies a SemVer requirement string (`*`, `>=`, `<=`, `>`, `<`,
/// `^`, `~`, `=`, exact, or whitespace/comma-separated conjunctions).
/// Returns `None` if `requirement` is syntactically invalid.
pub fn version_satisfies_requirement(current: SemVer, requirement: &str) -> Option<bool> {
    let trimmed = requirement.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "*" {
        return Some(true);
    }

    let clauses: Vec<&str> = trimmed
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if clauses.is_empty() {
        return None;
    }

    for clause in clauses {
        if clause == "*" {
            continue;
        }
        let matches = if let Some(rest) = clause.strip_prefix(">=") {
            current >= parse_semver(rest)?
        } else if let Some(rest) = clause.strip_prefix("<=") {
            current <= parse_semver(rest)?
        } else if let Some(rest) = clause.strip_prefix('>') {
            current > parse_semver(rest)?
        } else if let Some(rest) = clause.strip_prefix('<') {
            current < parse_semver(rest)?
        } else if let Some(rest) = clause.strip_prefix('^') {
            let req = parse_semver(rest)?;
            let upper = if req.major > 0 {
                SemVer {
                    major: req.major + 1,
                    minor: 0,
                    patch: 0,
                }
            } else if req.minor > 0 {
                SemVer {
                    major: 0,
                    minor: req.minor + 1,
                    patch: 0,
                }
            } else {
                SemVer {
                    major: 0,
                    minor: 0,
                    patch: req.patch + 1,
                }
            };
            current >= req && current < upper
        } else if let Some(rest) = clause.strip_prefix('~') {
            let req = parse_semver(rest)?;
            let upper = SemVer {
                major: req.major,
                minor: req.minor + 1,
                patch: 0,
            };
            current >= req && current < upper
        } else if let Some(rest) = clause.strip_prefix('=') {
            current == parse_semver(rest)?
        } else {
            current == parse_semver(clause)?
        };
        if !matches {
            return Some(false);
        }
    }

    Some(true)
}

/// Returns true when the issue list contains no `ValidationSeverity::Error` diagnostics.
pub fn is_validation_passing(issues: &[ExtensionValidationIssue]) -> bool {
    !issues
        .iter()
        .any(|issue| issue.severity == ValidationSeverity::Error)
}

/// Validates an extension manifest ID (`<publisher>.<name>`, lowercase ASCII alphanumeric/hyphens).
pub fn is_valid_extension_id(id: &str) -> bool {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed != id
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return false;
    }
    let segments: Vec<&str> = trimmed.split('.').collect();
    if segments.len() < 2 {
        return false;
    }
    segments.iter().all(|seg| {
        !seg.is_empty()
            && !seg.starts_with('-')
            && !seg.ends_with('-')
            && seg
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

pub(super) fn is_safe_relative_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return false;
    }
    for comp in path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    true
}

fn looks_like_raw_secret_arg(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.starts_with("sk-")
        || trimmed.starts_with("AIza")
        || trimmed.starts_with("ghp_")
        || trimmed.starts_with("Bearer ")
        || trimmed.contains("sk-ant-")
        || trimmed.contains("sk-proj-")
}

/// Validates an `ExtensionManifest` against engine compatibility, ID/version syntax, required
/// capability permissions, CSP hygiene, safe relative paths, and WCAG AA theme contrast.
pub fn validate_manifest(manifest: &ExtensionManifest) -> Vec<ExtensionValidationIssue> {
    validate_manifest_with_engine(manifest, CURRENT_ENGINE_VERSION)
}

/// Validates an `ExtensionManifest` against an explicit host engine version string.
pub fn validate_manifest_with_engine(
    manifest: &ExtensionManifest,
    engine_version: &str,
) -> Vec<ExtensionValidationIssue> {
    let mut issues = Vec::new();
    let ext_id = if manifest.id.trim().is_empty() {
        "<missing-id>".to_string()
    } else {
        manifest.id.clone()
    };

    if !is_valid_extension_id(&manifest.id) {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "invalidId".to_string(),
            message: format!(
                "Extension id '{}' must use lowercase '<publisher>.<name>' format without path separators",
                manifest.id
            ),
            field: Some("id".to_string()),
        });
    }

    if manifest.name.trim().is_empty() {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingField".to_string(),
            message: "Extension 'name' must not be empty".to_string(),
            field: Some("name".to_string()),
        });
    }

    if manifest.publisher.trim().is_empty() {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingField".to_string(),
            message: "Extension 'publisher' must not be empty".to_string(),
            field: Some("publisher".to_string()),
        });
    }

    if parse_semver(&manifest.version).is_none() {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "invalidVersion".to_string(),
            message: format!(
                "Extension version '{}' is not valid SemVer (expected MAJOR.MINOR.PATCH)",
                manifest.version
            ),
            field: Some("version".to_string()),
        });
    }

    if let Some(current_ver) = parse_semver(engine_version) {
        match version_satisfies_requirement(current_ver, &manifest.engines.dev_commander) {
            None => issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "invalidEngineRange".to_string(),
                message: format!(
                    "Invalid engines.devCommander range '{}'",
                    manifest.engines.dev_commander
                ),
                field: Some("engines.devCommander".to_string()),
            }),
            Some(false) => issues.push(ExtensionValidationIssue {
                extension_id: ext_id.clone(),
                severity: ValidationSeverity::Error,
                code: "incompatibleEngine".to_string(),
                message: format!(
                    "Extension requires Dev Commander '{}', but current engine is '{}'",
                    manifest.engines.dev_commander, engine_version
                ),
                field: Some("engines.devCommander".to_string()),
            }),
            Some(true) => {}
        }
    }

    if let Some(ref readme_path) = manifest.readme_path
        && !is_safe_relative_path(readme_path)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "unsafePath".to_string(),
            message: format!("readmePath '{readme_path}' must be a safe relative path"),
            field: Some("readmePath".to_string()),
        });
    }

    let perms: BTreeSet<ExtensionPermission> = manifest.permissions.iter().copied().collect();

    if !manifest.contributes.language_servers.is_empty()
        && !perms.contains(&ExtensionPermission::SpawnLanguageServer)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message: "Contributing 'languageServers' requires the 'spawnLanguageServer' permission"
                .to_string(),
            field: Some("permissions".to_string()),
        });
    }

    if !manifest.contributes.mcp_servers.is_empty()
        && !perms.contains(&ExtensionPermission::McpServer)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message: "Contributing 'mcpServers' requires the 'mcpServer' permission".to_string(),
            field: Some("permissions".to_string()),
        });
    }

    if !manifest.contributes.panels.is_empty()
        && !perms.contains(&ExtensionPermission::WebviewPanel)
    {
        issues.push(ExtensionValidationIssue {
            extension_id: ext_id.clone(),
            severity: ValidationSeverity::Error,
            code: "missingPermission".to_string(),
            message: "Contributing 'panels' requires the 'webviewPanel' permission".to_string(),
            field: Some("permissions".to_string()),
        });
    }

    validate_contributions(&ext_id, &manifest.contributes, &mut issues);

    issues
}

fn validate_contributions(
    ext_id: &str,
    contributes: &ExtensionContributes,
    issues: &mut Vec<ExtensionValidationIssue>,
) {
    for theme in &contributes.themes {
        if theme.id.trim().is_empty() || theme.label.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: "Theme contribution requires non-empty 'id' and 'label'".to_string(),
                field: Some("contributes.themes".to_string()),
            });
        }
        if let Some(ref path) = theme.path
            && !is_safe_relative_path(path)
        {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafePath".to_string(),
                message: format!(
                    "Theme '{}' path '{path}' must be a safe relative path",
                    theme.id
                ),
                field: Some("contributes.themes".to_string()),
            });
        }
        let (_, contrast_warnings) = check_theme_tokens_contrast(&theme.tokens);
        for warning in contrast_warnings {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Warning,
                code: "wcagContrastWarning".to_string(),
                message: format!("Theme '{}': {warning}", theme.id),
                field: Some("contributes.themes".to_string()),
            });
        }
    }

    for icon_theme in &contributes.icon_themes {
        if icon_theme.id.trim().is_empty() || !is_safe_relative_path(&icon_theme.path) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: format!(
                    "Icon theme '{}' requires non-empty 'id' and safe relative 'path'",
                    icon_theme.id
                ),
                field: Some("contributes.iconThemes".to_string()),
            });
        }
    }

    for keymap in &contributes.keymaps {
        if keymap.id.trim().is_empty() || keymap.label.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: "Keymap contribution requires non-empty 'id' and 'label'".to_string(),
                field: Some("contributes.keymaps".to_string()),
            });
        }
    }

    for snippet in contributes
        .snippets
        .iter()
        .chain(contributes.live_templates.iter())
    {
        if snippet.prefix.trim().is_empty() && snippet.path.is_none() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: "Snippet contribution requires a non-empty 'prefix' or 'path'".to_string(),
                field: Some("contributes.snippets".to_string()),
            });
        }
        if let Some(ref path) = snippet.path
            && !is_safe_relative_path(path)
        {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafePath".to_string(),
                message: format!("Snippet path '{path}' must be a safe relative path"),
                field: Some("contributes.snippets".to_string()),
            });
        }
    }

    for language in &contributes.languages {
        if language.id.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: "Language contribution requires non-empty 'id'".to_string(),
                field: Some("contributes.languages".to_string()),
            });
        }
        if let Some(ref grammar_path) = language.grammar_path
            && !is_safe_relative_path(grammar_path)
        {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafePath".to_string(),
                message: format!(
                    "Language '{}' grammarPath '{grammar_path}' must be a safe relative path",
                    language.id
                ),
                field: Some("contributes.languages".to_string()),
            });
        }
    }

    for lsp in &contributes.language_servers {
        if lsp.id.trim().is_empty() || lsp.command.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: format!(
                    "Language server '{}' requires non-empty 'id' and 'command'",
                    lsp.id
                ),
                field: Some("contributes.languageServers".to_string()),
            });
        }
    }

    for mcp in &contributes.mcp_servers {
        if mcp.id.trim().is_empty() || mcp.command.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: format!(
                    "MCP server '{}' requires non-empty 'id' and 'command'",
                    mcp.id
                ),
                field: Some("contributes.mcpServers".to_string()),
            });
        }
        if mcp.args.iter().any(|arg| looks_like_raw_secret_arg(arg)) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "secretInArgs".to_string(),
                message: format!(
                    "MCP server '{}' must not embed raw API secrets in command arguments",
                    mcp.id
                ),
                field: Some("contributes.mcpServers".to_string()),
            });
        }
    }

    for cmd in &contributes.commands {
        if cmd.id.trim().is_empty() || cmd.title.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: "Command contribution requires non-empty 'id' and 'title'".to_string(),
                field: Some("contributes.commands".to_string()),
            });
        }
    }

    for panel in &contributes.panels {
        if panel.id.trim().is_empty() || panel.title.trim().is_empty() {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "invalidContribution".to_string(),
                message: "Panel contribution requires non-empty 'id' and 'title'".to_string(),
                field: Some("contributes.panels".to_string()),
            });
        }
        if !is_safe_relative_path(&panel.entry_html) {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafePath".to_string(),
                message: format!(
                    "Panel '{}' entryHtml '{}' must be a safe relative path",
                    panel.id, panel.entry_html
                ),
                field: Some("contributes.panels".to_string()),
            });
        }
        let csp_lower = panel.csp.trim().to_ascii_lowercase();
        if csp_lower.is_empty()
            || !csp_lower.contains("default-src")
            || csp_lower.contains("unsafe-eval")
        {
            issues.push(ExtensionValidationIssue {
                extension_id: ext_id.to_string(),
                severity: ValidationSeverity::Error,
                code: "unsafeCsp".to_string(),
                message: format!(
                    "Panel '{}' requires a strict CSP containing 'default-src' and forbidding 'unsafe-eval'",
                    panel.id
                ),
                field: Some("contributes.panels".to_string()),
            });
        }
    }
}
