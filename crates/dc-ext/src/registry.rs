use crate::importer::{check_theme_tokens_contrast, import_vscode_theme_json, normalize_hex_color};
use crate::models::{
    ActiveContributions, AutoClosingPair, CURRENT_ENGINE_VERSION, CommandContribution,
    DEFAULT_PROFILE_ID, EXTENSION_MANIFEST_FILE_NAME, EXTENSIONS_STATE_FILE_NAME,
    ExtensionContributes, ExtensionEngines, ExtensionManifest, ExtensionPermission,
    ExtensionRegistryState, ExtensionSource, ExtensionValidationIssue, InstalledExtension,
    LanguageContribution, SnippetContribution, ThemeContribution, ValidationSeverity,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, ThemeMode, atomic_write_json, read_json_optional,
    read_text_preview,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Extension ID of the bundled built-in sample language & theme pack.
pub const SAMPLE_LANGUAGE_PACK_ID: &str = "dev-commander.sample-language-pack";

const MAX_README_BYTES: usize = 128 * 1024;
const MAX_COPY_DEPTH: usize = 16;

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

fn is_safe_relative_path(raw: &str) -> bool {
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

/// Returns the built-in extensions bundled with Dev Commander, including the verified
/// `dev-commander.sample-language-pack` reference extension.
pub fn builtin_extensions() -> Vec<InstalledExtension> {
    let mut aurora_tokens = BTreeMap::new();
    for (k, v) in [
        ("--dc-bg-canvas", "#12161f"),
        ("--dc-bg-surface", "#1a202c"),
        ("--dc-bg-surface-alt", "#222938"),
        ("--dc-bg-toolwindow", "#1a202c"),
        ("--dc-bg-hover", "#2a3346"),
        ("--dc-bg-selected", "#2d3f66"),
        ("--dc-bg-header", "#161b26"),
        ("--dc-border", "#323c52"),
        ("--dc-border-subtle", "#262f42"),
        ("--dc-text", "#edf2f7"),
        ("--dc-text-muted", "#a0aec0"),
        ("--dc-accent", "#63b3ed"),
        ("--dc-accent-fg", "#0f172a"),
        ("--dc-success", "#68d391"),
        ("--dc-warning", "#f6ad55"),
        ("--dc-danger", "#fc8181"),
        ("--ed-bg", "#151b26"),
        ("--ed-gutter-bg", "#121722"),
        ("--ed-gutter-fg", "#8b9ab2"),
        ("--ed-text", "#e2e8f0"),
        ("--ed-caret", "#63b3ed"),
        ("--ed-line-highlight", "#1e2738"),
        ("--ed-selection", "#2c446e"),
        ("--syn-keyword", "#c792ea"),
        ("--syn-string", "#a3e635"),
        ("--syn-number", "#f6ad55"),
        ("--syn-type", "#4fd1c5"),
        ("--syn-function", "#63b3ed"),
        ("--syn-property", "#90cdf4"),
        ("--syn-comment", "#8b9ab2"),
        ("--syn-operator", "#cbd5e1"),
    ] {
        aurora_tokens.insert(k.to_string(), v.to_string());
    }

    let manifest = ExtensionManifest {
        id: SAMPLE_LANGUAGE_PACK_ID.to_string(),
        name: "Sample Language Pack".to_string(),
        version: "0.1.0".to_string(),
        publisher: "dev-commander".to_string(),
        description: "Built-in reference extension contributing the Nordic Aurora theme, KDL/DCLang language definition, snippets, and live templates.".to_string(),
        license: "MIT".to_string(),
        icon: Some("puzzle".to_string()),
        readme_path: None,
        categories: vec![
            "Themes".to_string(),
            "Languages".to_string(),
            "Snippets".to_string(),
        ],
        engines: ExtensionEngines {
            dev_commander: ">=0.1.0".to_string(),
        },
        permissions: Vec::new(),
        contributes: ExtensionContributes {
            themes: vec![ThemeContribution {
                id: "nordic-aurora".to_string(),
                label: "Nordic Aurora".to_string(),
                mode: ThemeMode::Dark,
                path: None,
                tokens: aurora_tokens,
                description: Some("WCAG AA verified Arctic dark palette from the built-in Sample Language Pack".to_string()),
            }],
            icon_themes: Vec::new(),
            keymaps: Vec::new(),
            snippets: vec![
                SnippetContribution {
                    id: "dclang-node".to_string(),
                    language: "dclang".to_string(),
                    prefix: "dcnode".to_string(),
                    body: vec![
                        "${1:node} \"${2:name}\" {".to_string(),
                        "  ${0}".to_string(),
                        "}".to_string(),
                    ],
                    description: "Insert a DCLang / KDL configuration node".to_string(),
                    is_postfix: false,
                    reformat: true,
                    path: None,
                },
                SnippetContribution {
                    id: "ts-signal-computed".to_string(),
                    language: "typescript".to_string(),
                    prefix: "dcsig".to_string(),
                    body: vec![
                        "readonly ${1:state} = signal<${2:string}>(${3:''});".to_string(),
                        "readonly ${4:derived} = computed(() => this.${1:state}());$0".to_string(),
                    ],
                    description: "Angular zoneless signal + computed pair".to_string(),
                    is_postfix: false,
                    reformat: true,
                    path: None,
                },
            ],
            live_templates: vec![SnippetContribution {
                id: "dclang-profile".to_string(),
                language: "dclang".to_string(),
                prefix: "dcprof".to_string(),
                body: vec![
                    "profile \"${1:default}\" {".to_string(),
                    "  theme \"${2:nordic-aurora}\"".to_string(),
                    "  $0".to_string(),
                    "}".to_string(),
                ],
                description: "Create a workspace profile block".to_string(),
                is_postfix: false,
                reformat: true,
                path: None,
            }],
            languages: vec![LanguageContribution {
                id: "dclang".to_string(),
                aliases: vec!["Dev Commander Config".to_string(), "KDL".to_string()],
                extensions: vec![".dclang".to_string(), ".kdl".to_string()],
                filenames: vec!["dev-commander.kdl".to_string()],
                line_comment: Some("//".to_string()),
                block_comment: Some(["/*".to_string(), "*/".to_string()]),
                auto_closing_pairs: vec![
                    AutoClosingPair {
                        open: "{".to_string(),
                        close: "}".to_string(),
                    },
                    AutoClosingPair {
                        open: "[".to_string(),
                        close: "]".to_string(),
                    },
                    AutoClosingPair {
                        open: "(".to_string(),
                        close: ")".to_string(),
                    },
                    AutoClosingPair {
                        open: "\"".to_string(),
                        close: "\"".to_string(),
                    },
                ],
                grammar_path: None,
                grammar_format: Some("textmate".to_string()),
            }],
            language_servers: Vec::new(),
            mcp_servers: Vec::new(),
            commands: vec![CommandContribution {
                id: "dev-commander.sampleLanguagePack.insertHeader".to_string(),
                title: "Insert DCLang Config Header".to_string(),
                category: Some("Sample Language Pack".to_string()),
                icon: Some("file-code".to_string()),
                default_shortcut: None,
                when: Some("editor".to_string()),
            }],
            panels: Vec::new(),
        },
    };

    let issues = validate_manifest(&manifest);
    let valid = is_validation_passing(&issues);

    vec![InstalledExtension {
        manifest,
        source: ExtensionSource::BuiltIn,
        enabled: true,
        install_dir: None,
        readme_markdown: Some(
            "# Dev Commander Sample Language Pack\n\nBundled reference extension demonstrating declarative themes (`Nordic Aurora`), custom languages (`.dclang`, `.kdl`), snippets, and live templates.\n"
                .to_string(),
        ),
        issues,
        valid,
    }]
}

/// Parses `dc-extension.json` strictly from `dir`, returning a `DcError` on I/O or JSON errors.
pub fn load_manifest_from_dir(dir: &Path) -> DcResult<ExtensionManifest> {
    let manifest_path = dir.join(EXTENSION_MANIFEST_FILE_NAME);
    if !manifest_path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!("Missing {EXTENSION_MANIFEST_FILE_NAME} in extension directory"),
            &manifest_path,
        ));
    }
    let raw =
        fs::read_to_string(&manifest_path).map_err(|err| DcError::from_io(err, &manifest_path))?;
    serde_json::from_str::<ExtensionManifest>(&raw).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Invalid {EXTENSION_MANIFEST_FILE_NAME}: {err}"),
            &manifest_path,
        )
    })
}

fn hydrate_theme_tokens_from_files(dir: &Path, manifest: &mut ExtensionManifest) {
    for theme in &mut manifest.contributes.themes {
        if !theme.tokens.is_empty() {
            continue;
        }
        let Some(ref rel_path) = theme.path else {
            continue;
        };
        if !is_safe_relative_path(rel_path) {
            continue;
        }
        let full_path = dir.join(rel_path);
        let Ok(raw) = fs::read_to_string(&full_path) else {
            continue;
        };
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw)
            && let Some(tokens_obj) = parsed.get("tokens").and_then(Value::as_object)
        {
            for (k, v) in tokens_obj {
                if let Some(s) = v.as_str() {
                    let clean = normalize_hex_color(s).unwrap_or_else(|| s.trim().to_string());
                    theme.tokens.insert(k.clone(), clean);
                }
            }
            continue;
        }
        if let Ok(imported) = import_vscode_theme_json(&raw, Some(&theme.label)) {
            theme.tokens = imported.all_tokens;
        }
    }
}

fn load_optional_readme(dir: &Path, manifest: &ExtensionManifest) -> Option<String> {
    let candidate = match manifest.readme_path {
        Some(ref rel) if is_safe_relative_path(rel) => dir.join(rel),
        _ => dir.join("README.md"),
    };
    if !candidate.is_file() {
        return None;
    }
    read_text_preview(&candidate, Some(MAX_README_BYTES))
        .ok()
        .filter(|p| !p.is_binary)
        .map(|p| p.content)
}

/// Loads and validates a single extension directory, converting malformed manifests into
/// structured invalid `InstalledExtension` diagnostics instead of aborting discovery.
pub fn load_extension_from_dir(
    dir: &Path,
    source: ExtensionSource,
    enabled: bool,
) -> InstalledExtension {
    let dir_str = dir.to_string_lossy().into_owned();
    let folder_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown-extension")
        .to_string();

    match load_manifest_from_dir(dir) {
        Ok(mut manifest) => {
            hydrate_theme_tokens_from_files(dir, &mut manifest);
            let readme_markdown = load_optional_readme(dir, &manifest);
            let issues = validate_manifest(&manifest);
            let valid = is_validation_passing(&issues);
            InstalledExtension {
                manifest,
                source,
                enabled: enabled && valid,
                install_dir: Some(dir_str),
                readme_markdown,
                issues,
                valid,
            }
        }
        Err(err) => {
            let placeholder_id = format!("invalid.{folder_name}");
            let placeholder = ExtensionManifest {
                id: placeholder_id.clone(),
                name: folder_name,
                version: "0.0.0".to_string(),
                publisher: "unknown".to_string(),
                description: String::new(),
                license: String::new(),
                icon: None,
                readme_path: None,
                categories: Vec::new(),
                engines: ExtensionEngines {
                    dev_commander: "*".to_string(),
                },
                permissions: Vec::new(),
                contributes: ExtensionContributes::default(),
            };
            InstalledExtension {
                manifest: placeholder,
                source,
                enabled: false,
                install_dir: Some(dir_str),
                readme_markdown: None,
                issues: vec![ExtensionValidationIssue {
                    extension_id: placeholder_id,
                    severity: ValidationSeverity::Error,
                    code: "malformedManifest".to_string(),
                    message: err.message,
                    field: Some(EXTENSION_MANIFEST_FILE_NAME.to_string()),
                }],
                valid: false,
            }
        }
    }
}

fn scan_extensions_root(root: &Path) -> DcResult<Vec<PathBuf>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Extensions root path is not a directory",
            root,
        ));
    }
    let mut dirs = Vec::new();
    let iter = fs::read_dir(root).map_err(|err| DcError::from_io(err, root))?;
    for entry_res in iter {
        let entry = entry_res.map_err(|err| DcError::from_io(err, root))?;
        let path = entry.path();
        if path.is_dir() && path.join(EXTENSION_MANIFEST_FILE_NAME).exists() {
            dirs.push(path);
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// Discovers, loads, and validates extensions across built-in, global, workspace, and local-dev
/// sources, detecting duplicate extension IDs and applying profile-aware enable/disable state.
pub fn discover_extensions(
    global_extensions_dir: Option<&Path>,
    workspace_extensions_dir: Option<&Path>,
    local_dev_dirs: &[PathBuf],
    state: &ExtensionRegistryState,
    profile_id: Option<&str>,
) -> DcResult<Vec<InstalledExtension>> {
    let effective_profile = profile_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&state.active_profile_id);

    let mut loaded: Vec<InstalledExtension> = Vec::new();

    for mut ext in builtin_extensions() {
        ext.enabled = ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
        loaded.push(ext);
    }

    if let Some(global_dir) = global_extensions_dir {
        for ext_dir in scan_extensions_root(global_dir)? {
            let mut ext = load_extension_from_dir(&ext_dir, ExtensionSource::Global, true);
            ext.enabled =
                ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
            loaded.push(ext);
        }
    }

    if let Some(workspace_dir) = workspace_extensions_dir {
        for ext_dir in scan_extensions_root(workspace_dir)? {
            let mut ext = load_extension_from_dir(&ext_dir, ExtensionSource::Workspace, true);
            ext.enabled =
                ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
            loaded.push(ext);
        }
    }

    let mut dev_paths: Vec<PathBuf> = local_dev_dirs.to_vec();
    for persisted_path in &state.local_dev_paths {
        let candidate = PathBuf::from(persisted_path);
        if !dev_paths.contains(&candidate) {
            dev_paths.push(candidate);
        }
    }
    for dev_dir in dev_paths {
        if dev_dir.is_dir() {
            let mut ext = load_extension_from_dir(&dev_dir, ExtensionSource::LocalDev, true);
            ext.enabled =
                ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
            loaded.push(ext);
        }
    }

    // Duplicate extension ID detection and cross-extension contribution collision warnings.
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut seen_theme_ids: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_command_ids: BTreeMap<String, String> = BTreeMap::new();

    for ext in &mut loaded {
        let id = ext.manifest.id.clone();
        if !seen_ids.insert(id.clone()) {
            ext.issues.push(ExtensionValidationIssue {
                extension_id: id.clone(),
                severity: ValidationSeverity::Error,
                code: "duplicateExtensionId".to_string(),
                message: format!("Duplicate extension id '{id}' is already registered"),
                field: Some("id".to_string()),
            });
            ext.valid = false;
            ext.enabled = false;
            continue;
        }

        if ext.valid && ext.enabled {
            for theme in &ext.manifest.contributes.themes {
                if let Some(owner) = seen_theme_ids.get(&theme.id) {
                    ext.issues.push(ExtensionValidationIssue {
                        extension_id: id.clone(),
                        severity: ValidationSeverity::Warning,
                        code: "duplicateContributionId".to_string(),
                        message: format!(
                            "Theme id '{}' is already contributed by extension '{owner}'",
                            theme.id
                        ),
                        field: Some("contributes.themes".to_string()),
                    });
                } else {
                    seen_theme_ids.insert(theme.id.clone(), id.clone());
                }
            }
            for cmd in &ext.manifest.contributes.commands {
                if let Some(owner) = seen_command_ids.get(&cmd.id) {
                    ext.issues.push(ExtensionValidationIssue {
                        extension_id: id.clone(),
                        severity: ValidationSeverity::Warning,
                        code: "duplicateContributionId".to_string(),
                        message: format!(
                            "Command id '{}' is already contributed by extension '{owner}'",
                            cmd.id
                        ),
                        field: Some("contributes.commands".to_string()),
                    });
                } else {
                    seen_command_ids.insert(cmd.id.clone(), id.clone());
                }
            }
        }
    }

    Ok(loaded)
}

/// Loads `extensions-state.json` from `config_dir`, returning defaults if missing.
pub fn load_registry_state(config_dir: &Path) -> DcResult<ExtensionRegistryState> {
    let path = config_dir.join(EXTENSIONS_STATE_FILE_NAME);
    match read_json_optional::<ExtensionRegistryState>(&path)? {
        Some(mut state) => {
            if state.active_profile_id.trim().is_empty() {
                state.active_profile_id = DEFAULT_PROFILE_ID.to_string();
            }
            normalize_state(&mut state);
            Ok(state)
        }
        None => Ok(ExtensionRegistryState::default()),
    }
}

/// Persists `extensions-state.json` atomically to `config_dir` via `dc_core::atomic_write_json`.
pub fn save_registry_state(
    config_dir: &Path,
    mut state: ExtensionRegistryState,
) -> DcResult<ExtensionRegistryState> {
    if state.active_profile_id.trim().is_empty() {
        state.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    }
    normalize_state(&mut state);
    let path = config_dir.join(EXTENSIONS_STATE_FILE_NAME);
    atomic_write_json(&path, &state)?;
    Ok(state)
}

fn normalize_state(state: &mut ExtensionRegistryState) {
    for list in state.disabled_by_profile.values_mut() {
        list.sort();
        list.dedup();
    }
    state.disabled_by_profile.retain(|_, list| !list.is_empty());

    for list in state.enabled_by_profile.values_mut() {
        list.sort();
        list.dedup();
    }
    state.enabled_by_profile.retain(|_, list| !list.is_empty());

    state.local_dev_paths.sort();
    state.local_dev_paths.dedup();
}

/// Returns whether `extension_id` is enabled in `profile_id` (enabled by default unless disabled).
pub fn is_extension_enabled(
    state: &ExtensionRegistryState,
    profile_id: &str,
    extension_id: &str,
) -> bool {
    let profile = if profile_id.trim().is_empty() {
        DEFAULT_PROFILE_ID
    } else {
        profile_id
    };
    state
        .disabled_by_profile
        .get(profile)
        .is_none_or(|disabled| !disabled.iter().any(|id| id == extension_id))
}

/// Toggles enable/disable state for `extension_id` in `profile_id` and persists atomically.
pub fn set_extension_enabled(
    config_dir: &Path,
    profile_id: &str,
    extension_id: &str,
    enabled: bool,
) -> DcResult<ExtensionRegistryState> {
    let clean_ext_id = extension_id.trim();
    if clean_ext_id.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension id must not be empty",
        ));
    }
    let profile = if profile_id.trim().is_empty() {
        DEFAULT_PROFILE_ID.to_string()
    } else {
        profile_id.trim().to_string()
    };

    let mut state = load_registry_state(config_dir)?;
    if enabled {
        if let Some(disabled) = state.disabled_by_profile.get_mut(&profile) {
            disabled.retain(|id| id != clean_ext_id);
        }
        let enabled_list = state.enabled_by_profile.entry(profile).or_default();
        if !enabled_list.iter().any(|id| id == clean_ext_id) {
            enabled_list.push(clean_ext_id.to_string());
        }
    } else {
        if let Some(enabled_list) = state.enabled_by_profile.get_mut(&profile) {
            enabled_list.retain(|id| id != clean_ext_id);
        }
        let disabled = state.disabled_by_profile.entry(profile).or_default();
        if !disabled.iter().any(|id| id == clean_ext_id) {
            disabled.push(clean_ext_id.to_string());
        }
    }

    save_registry_state(config_dir, state)
}

/// Installs an extension from a local folder into `global_extensions_dir` after validating its
/// `dc-extension.json` manifest (rejecting error-level issues and built-in ID collisions).
pub fn install_extension_from_dir(
    source_dir: &Path,
    global_extensions_dir: &Path,
) -> DcResult<InstalledExtension> {
    if !source_dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Extension source folder does not exist or is not a directory",
            source_dir,
        ));
    }

    let mut manifest = load_manifest_from_dir(source_dir)?;
    hydrate_theme_tokens_from_files(source_dir, &mut manifest);
    let issues = validate_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let error_summary = issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .map(|i| format!("{}: {}", i.code, i.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Extension manifest validation failed: {error_summary}"),
            source_dir,
        ));
    }

    let is_builtin = builtin_extensions()
        .iter()
        .any(|ext| ext.manifest.id == manifest.id);
    if is_builtin {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("Cannot overwrite built-in extension '{}'", manifest.id),
            source_dir,
        ));
    }

    fs::create_dir_all(global_extensions_dir)
        .map_err(|err| DcError::from_io(err, global_extensions_dir))?;

    let target_dir = global_extensions_dir.join(&manifest.id);
    if target_dir.exists() {
        fs::remove_dir_all(&target_dir).map_err(|err| DcError::from_io(err, &target_dir))?;
    }
    copy_dir_safely(source_dir, &target_dir, 0)?;

    Ok(load_extension_from_dir(
        &target_dir,
        ExtensionSource::Global,
        true,
    ))
}

fn copy_dir_safely(src: &Path, dst: &Path, depth: usize) -> DcResult<()> {
    if depth > MAX_COPY_DEPTH {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "Extension directory nesting exceeds maximum allowed depth",
            src,
        ));
    }
    fs::create_dir_all(dst).map_err(|err| DcError::from_io(err, dst))?;
    let iter = fs::read_dir(src).map_err(|err| DcError::from_io(err, src))?;
    for entry_res in iter {
        let entry = entry_res.map_err(|err| DcError::from_io(err, src))?;
        let src_path = entry.path();
        let meta =
            fs::symlink_metadata(&src_path).map_err(|err| DcError::from_io(err, &src_path))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let dst_path = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_safely(&src_path, &dst_path, depth + 1)?;
        } else if meta.is_file() {
            fs::copy(&src_path, &dst_path).map_err(|err| DcError::from_io(err, &dst_path))?;
        }
    }
    Ok(())
}

/// Uninstalls an extension by ID from `global_extensions_dir` and cleans persisted state entries.
/// Built-in extensions cannot be uninstalled and return `DcErrorCode::PermissionDenied`.
pub fn uninstall_extension(
    extension_id: &str,
    global_extensions_dir: &Path,
    config_dir: &Path,
) -> DcResult<bool> {
    if !is_valid_extension_id(extension_id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid extension id '{extension_id}'"),
        ));
    }

    if builtin_extensions()
        .iter()
        .any(|ext| ext.manifest.id == extension_id)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Built-in extension '{extension_id}' cannot be uninstalled; disable it instead"
            ),
        ));
    }

    let mut removed = false;
    let direct_path = global_extensions_dir.join(extension_id);
    if direct_path.is_dir() {
        fs::remove_dir_all(&direct_path).map_err(|err| DcError::from_io(err, &direct_path))?;
        removed = true;
    } else if global_extensions_dir.is_dir() {
        for candidate in scan_extensions_root(global_extensions_dir)? {
            if let Ok(manifest) = load_manifest_from_dir(&candidate)
                && manifest.id == extension_id
            {
                fs::remove_dir_all(&candidate).map_err(|err| DcError::from_io(err, &candidate))?;
                removed = true;
                break;
            }
        }
    }

    let state_path = config_dir.join(EXTENSIONS_STATE_FILE_NAME);
    if state_path.exists() {
        let mut state = load_registry_state(config_dir)?;
        for list in state.disabled_by_profile.values_mut() {
            list.retain(|id| id != extension_id);
        }
        for list in state.enabled_by_profile.values_mut() {
            list.retain(|id| id != extension_id);
        }
        save_registry_state(config_dir, state)?;
    }

    Ok(removed)
}

/// Aggregates all contributions from valid and currently enabled extensions.
pub fn collect_active_contributions(
    extensions: &[InstalledExtension],
    profile_id: &str,
) -> ActiveContributions {
    let mut active = ActiveContributions {
        profile_id: if profile_id.trim().is_empty() {
            DEFAULT_PROFILE_ID.to_string()
        } else {
            profile_id.to_string()
        },
        ..ActiveContributions::default()
    };

    for ext in extensions {
        if !ext.valid || !ext.enabled {
            continue;
        }
        push_extension_contributions(&mut active, ext);
    }

    active
}

/// Aggregates contributions for a specific `profile_id` using `state` without reloading from disk.
pub fn collect_active_contributions_for_profile(
    extensions: &[InstalledExtension],
    state: &ExtensionRegistryState,
    profile_id: &str,
) -> ActiveContributions {
    let effective = if profile_id.trim().is_empty() {
        DEFAULT_PROFILE_ID
    } else {
        profile_id
    };
    let mut active = ActiveContributions {
        profile_id: effective.to_string(),
        ..ActiveContributions::default()
    };

    for ext in extensions {
        if !ext.valid || !is_extension_enabled(state, effective, &ext.manifest.id) {
            continue;
        }
        push_extension_contributions(&mut active, ext);
    }

    active
}

fn push_extension_contributions(active: &mut ActiveContributions, ext: &InstalledExtension) {
    active.active_extension_ids.push(ext.manifest.id.clone());
    let c = &ext.manifest.contributes;
    active.themes.extend(c.themes.iter().cloned());
    active.icon_themes.extend(c.icon_themes.iter().cloned());
    active.keymaps.extend(c.keymaps.iter().cloned());
    active.snippets.extend(c.snippets.iter().cloned());
    active
        .live_templates
        .extend(c.live_templates.iter().cloned());
    active.languages.extend(c.languages.iter().cloned());
    active
        .language_servers
        .extend(c.language_servers.iter().cloned());
    active.mcp_servers.extend(c.mcp_servers.iter().cloned());
    active.commands.extend(c.commands.iter().cloned());
    active.panels.extend(c.panels.iter().cloned());
}
