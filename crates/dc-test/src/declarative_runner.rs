//! Declarative language-pack (`019`) test runner discovery, program security validation,
//! and polyglot live-watch path classification.

use crate::discovery::workspace_walker;
use crate::discovery_ext::DiscoveryOptions;
use crate::models::{
    DetectedFramework, TestFramework, TestNode, TestNodeKind, TestStatus, normalize_rel_path,
};
use crate::registry::{TestRunnerDescriptor, TestRunnerSource, list_registered_test_runners};
use dc_core::{DcError, DcErrorCode, DcResult};
use regex::RegexBuilder;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_RUNNER_ID_LEN: usize = 64;
const MAX_RUNNER_PROGRAM_LEN: usize = 128;
const MAX_RUNNER_REGEX_BYTES: usize = 64 * 1024;
const DECLARATIVE_DISCOVER_TIMEOUT: Duration = Duration::from_secs(10);

const DISALLOWED_SHELLS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "csh",
    "tcsh",
    "cmd",
    "cmd.exe",
    "powershell",
    "powershell.exe",
    "pwsh",
    "pwsh.exe",
];

/// Strictly validates a declarative test runner ID (`[a-zA-Z0-9_-]`, 1..=64 chars).
pub fn validate_declarative_runner_id(id: &str) -> DcResult<()> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_RUNNER_ID_LEN || trimmed != id {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid declarative test runner id '{id}'"),
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("declarative test runner id '{id}' contains disallowed characters"),
        ));
    }
    Ok(())
}

/// Strictly validates a declarative test runner executable name.
///
/// Rejects shell metacharacters, whitespace, path traversal (`..`), path separators (`/`, `\`),
/// relative workspace scripts (`./...`), and raw shell interpreters (`sh`, `bash`, `cmd`, `pwsh`).
pub fn validate_declarative_program(program: &str) -> DcResult<()> {
    let trimmed = program.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_RUNNER_PROGRAM_LEN || trimmed != program {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "invalid declarative test runner program '{program}': must be a bare executable name"
            ),
        ));
    }
    if trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.starts_with('.')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "unsafe declarative test runner program '{program}': path separators and relative paths are forbidden"
            ),
        ));
    }
    if trimmed.chars().any(|c| {
        c.is_whitespace()
            || c == '\0'
            || matches!(
                c,
                ';' | '|'
                    | '&'
                    | '$'
                    | '`'
                    | '>'
                    | '<'
                    | '('
                    | ')'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '*'
                    | '?'
                    | '\''
                    | '"'
                    | '!'
                    | '~'
            )
    }) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "unsafe declarative test runner program '{program}': shell metacharacters and whitespace are forbidden"
            ),
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("unsafe declarative test runner program '{program}': disallowed characters"),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if DISALLOWED_SHELLS.contains(&lower.as_str()) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "unsafe declarative test runner program '{program}': shell interpreters are forbidden"
            ),
        ));
    }
    Ok(())
}

/// Validates a complete declarative [`TestRunnerDescriptor`] before registration or execution.
pub fn validate_declarative_descriptor(desc: &TestRunnerDescriptor) -> DcResult<()> {
    validate_declarative_runner_id(&desc.id)?;
    if let Some(ref cmds) = desc.commands {
        validate_declarative_program(&cmds.program)?;
        if let Some(ref pat) = cmds.test_fn_regex {
            let trimmed = pat.trim();
            if !trimmed.is_empty() {
                RegexBuilder::new(trimmed)
                    .size_limit(MAX_RUNNER_REGEX_BYTES)
                    .build()
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!(
                                "declarative test runner '{}' has invalid testFnRegex: {err}",
                                desc.id
                            ),
                        )
                    })?;
            }
        }
    }
    Ok(())
}

/// Matches a filename or relative path against a simple glob pattern (`*_spec.rb`, `test_*.zig`,
/// `spec/*_spec.rb`, or exact name `Gemfile`).
pub fn matches_simple_glob(pattern: &str, file_name: &str, rel_path: &str) -> bool {
    let pat = pattern.trim().replace('\\', "/");
    if pat.is_empty() {
        return false;
    }
    let target = if pat.contains('/') {
        rel_path
    } else {
        file_name
    };
    if !pat.contains('*') {
        return target == pat;
    }
    let parts: Vec<&str> = pat.split('*').collect();
    let mut rest = target;
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            let Some(after) = rest.strip_prefix(part) else {
                return false;
            };
            rest = after;
        } else if idx == parts.len() - 1 {
            return rest.ends_with(part);
        } else if let Some(pos) = rest.find(part) {
            rest = &rest[pos + part.len()..];
        } else {
            return false;
        }
    }
    true
}

/// Discovers tests for all registered `TestRunnerSource::LanguagePack` descriptors using their
/// `config_markers`, `file_patterns`, `test_fn_regex`, and (only when trusted) `discover_args`.
pub fn discover_declarative_pack_tests(
    workspace_root: &Path,
    options: &DiscoveryOptions,
) -> (Vec<DetectedFramework>, Vec<TestNode>) {
    let descriptors: Vec<TestRunnerDescriptor> = list_registered_test_runners()
        .into_iter()
        .filter(|d| d.source == TestRunnerSource::LanguagePack && d.commands.is_some())
        .collect();
    if descriptors.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let mut all_files: Vec<(PathBuf, String, String)> = Vec::new();
    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path().to_path_buf();
        let Some(file_name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
        else {
            continue;
        };
        let rel = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        all_files.push((path, file_name, rel));
    }
    all_files.sort_by(|a, b| a.2.cmp(&b.2));

    let mut detected = Vec::new();
    let mut roots = Vec::new();

    for desc in descriptors {
        let Some(ref cmds) = desc.commands else {
            continue;
        };
        if validate_declarative_descriptor(&desc).is_err() {
            continue;
        }

        let marker_hit = if desc.config_markers.is_empty() {
            None
        } else {
            all_files.iter().find_map(|(_, fname, rel)| {
                desc.config_markers
                    .iter()
                    .any(|m| matches_simple_glob(m, fname, rel))
                    .then(|| rel.clone())
            })
        };

        let matching_files: Vec<&(PathBuf, String, String)> = all_files
            .iter()
            .filter(|(_, fname, rel)| {
                desc.file_patterns
                    .iter()
                    .any(|pat| matches_simple_glob(pat, fname, rel))
            })
            .collect();

        if marker_hit.is_none() && matching_files.is_empty() {
            continue;
        }

        let fw = desc.framework.unwrap_or(TestFramework::Pytest);
        let config_path = marker_hit
            .or_else(|| matching_files.first().map(|f| f.2.clone()))
            .unwrap_or_default();
        detected.push(DetectedFramework {
            framework: fw,
            runner_id: Some(desc.id.clone()),
            config_path,
            root_dir: String::new(),
        });

        let compiled_re = cmds
            .test_fn_regex
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|pat| {
                RegexBuilder::new(pat)
                    .size_limit(MAX_RUNNER_REGEX_BYTES)
                    .build()
                    .ok()
            });

        let live_names = if options.workspace_trusted
            && options.allow_live_collect
            && !cmds.discover_args.is_empty()
        {
            run_declarative_discover_command(workspace_root, &cmds.program, &cmds.discover_args)
        } else {
            Vec::new()
        };

        let mut file_nodes = Vec::new();
        let mut seen_names: BTreeSet<String> = BTreeSet::new();

        for (abs_path, file_name, rel_path) in &matching_files {
            let Ok(source) = fs::read_to_string(abs_path) else {
                continue;
            };
            let mut tests = Vec::new();
            if let Some(ref re) = compiled_re {
                for (idx, line) in source.lines().enumerate() {
                    if let Some(caps) = re.captures(line) {
                        let raw_name = caps
                            .get(1)
                            .or_else(|| caps.get(0))
                            .map(|m| m.as_str().trim())
                            .unwrap_or("");
                        if raw_name.is_empty() {
                            continue;
                        }
                        let full = format!("{rel_path}::{raw_name}");
                        seen_names.insert(raw_name.to_string());
                        seen_names.insert(full.clone());
                        tests.push(TestNode {
                            id: format!("pack:{}:{full}", desc.id),
                            label: raw_name.to_string(),
                            full_name: full,
                            kind: TestNodeKind::Test,
                            framework: fw,
                            runner_id: Some(desc.id.clone()),
                            file_path: Some(normalize_rel_path(rel_path)),
                            line: Some((idx + 1) as u32),
                            column: Some(1),
                            status: TestStatus::Pending,
                            duration_ms: None,
                            tags: vec![desc.id.clone()],
                            failure: None,
                            children: Vec::new(),
                        });
                    }
                }
            }

            if !tests.is_empty() {
                file_nodes.push(TestNode {
                    id: format!("file:pack:{}:{rel_path}", desc.id),
                    label: file_name.clone(),
                    full_name: rel_path.clone(),
                    kind: TestNodeKind::File,
                    framework: fw,
                    runner_id: Some(desc.id.clone()),
                    file_path: Some(normalize_rel_path(rel_path)),
                    line: Some(1),
                    column: Some(1),
                    status: TestStatus::Pending,
                    duration_ms: None,
                    tags: vec![desc.id.clone()],
                    failure: None,
                    children: tests,
                });
            }
        }

        // Merge any additional test IDs reported by trusted `discover_args`.
        let mut extra_by_file: BTreeMap<String, Vec<TestNode>> = BTreeMap::new();
        for item in live_names {
            if seen_names.contains(&item) {
                continue;
            }
            let (file_rel, label) = match item.split_once("::") {
                Some((f, t)) => (normalize_rel_path(f), t.to_string()),
                None => (String::new(), item.clone()),
            };
            let node = TestNode {
                id: format!("pack:{}:{item}", desc.id),
                label,
                full_name: item.clone(),
                kind: TestNodeKind::Test,
                framework: fw,
                runner_id: Some(desc.id.clone()),
                file_path: if file_rel.is_empty() {
                    None
                } else {
                    Some(file_rel.clone())
                },
                line: None,
                column: None,
                status: TestStatus::Pending,
                duration_ms: None,
                tags: vec![desc.id.clone(), "discovered".to_string()],
                failure: None,
                children: Vec::new(),
            };
            extra_by_file.entry(file_rel).or_default().push(node);
        }

        for (file_rel, extra_tests) in extra_by_file {
            if let Some(existing) = file_nodes
                .iter_mut()
                .find(|f| f.file_path.as_deref() == Some(file_rel.as_str()))
            {
                existing.children.extend(extra_tests);
            } else {
                let label = Path::new(&file_rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&desc.display_name)
                    .to_string();
                file_nodes.push(TestNode {
                    id: format!("file:pack:{}:{file_rel}", desc.id),
                    label,
                    full_name: if file_rel.is_empty() {
                        desc.id.clone()
                    } else {
                        file_rel.clone()
                    },
                    kind: TestNodeKind::File,
                    framework: fw,
                    runner_id: Some(desc.id.clone()),
                    file_path: if file_rel.is_empty() {
                        None
                    } else {
                        Some(file_rel)
                    },
                    line: Some(1),
                    column: Some(1),
                    status: TestStatus::Pending,
                    duration_ms: None,
                    tags: vec![desc.id.clone()],
                    failure: None,
                    children: extra_tests,
                });
            }
        }

        if !file_nodes.is_empty() {
            roots.push(TestNode {
                id: format!("pkg:pack:{}", desc.id),
                label: desc.display_name.clone(),
                full_name: desc.id.clone(),
                kind: TestNodeKind::Package,
                framework: fw,
                runner_id: Some(desc.id.clone()),
                file_path: None,
                line: None,
                column: None,
                status: TestStatus::Pending,
                duration_ms: None,
                tags: vec![desc.id.clone()],
                failure: None,
                children: file_nodes,
            });
        }
    }

    (detected, roots)
}

fn run_declarative_discover_command(
    workspace_root: &Path,
    program: &str,
    discover_args: &[String],
) -> Vec<String> {
    if validate_declarative_program(program).is_err() {
        return Vec::new();
    }
    let Ok(mut child) = Command::new(program)
        .args(discover_args)
        .current_dir(workspace_root)
        .env("CI", "true")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let deadline = Instant::now() + DECLARATIVE_DISCOVER_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    let Ok(output) = child.wait_with_output() else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(ToString::to_string)
        .collect()
}

/// Returns `true` when `dir_name` should be excluded from `LiveTestWatcher` notifications
/// across JS/TS, Rust, Python, Java/Gradle, Go, .NET, and PHP projects.
pub fn is_ignored_polyglot_watch_dir(dir_name: &str) -> bool {
    matches!(
        dir_name,
        ".git"
            | "node_modules"
            | "target"
            | "dist"
            | ".angular"
            | ".next"
            | "coverage"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".pytest_cache"
            | ".gradle"
            | "vendor"
            | "obj"
            | "bin"
    )
}

/// Returns `true` when a modified workspace-relative file should trigger test re-discovery
/// inside `LiveTestWatcher` (covering JS/TS, Rust, Python, Java, Go, .NET, PHP, and language packs).
pub fn should_rediscover_on_change(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/");
    let file_name = Path::new(&norm)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&norm);
    if norm.contains(".spec.")
        || norm.contains(".test.")
        || norm.ends_with(".rs")
        || norm.ends_with(".py")
        || norm.ends_with(".java")
        || norm.ends_with("_test.go")
        || norm.ends_with(".go")
        || norm.ends_with(".cs")
        || norm.ends_with(".php")
        || matches!(
            file_name,
            "Cargo.toml"
                | "package.json"
                | "pom.xml"
                | "build.gradle"
                | "build.gradle.kts"
                | "settings.gradle"
                | "settings.gradle.kts"
                | "go.mod"
                | "go.work"
                | "pyproject.toml"
                | "pytest.ini"
                | "conftest.py"
                | "phpunit.xml"
                | "phpunit.xml.dist"
        )
    {
        return true;
    }

    list_registered_test_runners().iter().any(|desc| {
        desc.source == TestRunnerSource::LanguagePack
            && (desc
                .config_markers
                .iter()
                .any(|m| matches_simple_glob(m, file_name, &norm))
                || desc
                    .file_patterns
                    .iter()
                    .any(|p| matches_simple_glob(p, file_name, &norm)))
    })
}
