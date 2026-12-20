use super::validate::{is_validation_passing, validate_manifest};
use crate::models::{
    AutoClosingPair, CommandContribution, ExtensionContributes, ExtensionEngines,
    ExtensionManifest, ExtensionSource, InstalledExtension, LanguageContribution,
    SnippetContribution, ThemeContribution,
};
use dc_core::ThemeMode;
use std::collections::BTreeMap;

/// Extension ID of the bundled built-in sample language & theme pack.
pub const SAMPLE_LANGUAGE_PACK_ID: &str = "dev-commander.sample-language-pack";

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
            ..ExtensionContributes::default()
        },
        ..ExtensionManifest::default()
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
