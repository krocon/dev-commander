use crate::error::{DcError, DcErrorCode, DcResult};
use crate::tasks::strip_jsonc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

// ---------------------------------------------------------------------------
// Multi-Build-System Auto-Discovery (CMake, Gradle, Maven, Make, Just)
// ---------------------------------------------------------------------------

/// Supported external build systems discovered automatically in a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum BuildSystemKind {
    Cmake,
    Gradle,
    Maven,
    Make,
    Just,
}

/// A single runnable build target discovered from a build system manifest with 1-based line info.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredBuildTarget {
    pub id: String,
    pub name: String,
    pub system: BuildSystemKind,
    pub command: String,
    pub args: Vec<String>,
    pub source_file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    pub problem_matcher: String,
}

/// Discovers runnable targets across `CMakePresets.json`, `CMakeLists.txt`, `build.gradle(.kts)`,
/// `pom.xml`, `Makefile`, and `justfile` inside `root`.
pub fn discover_build_systems(root: &Path) -> DcResult<Vec<DiscoveredBuildTarget>> {
    if !root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            root,
        ));
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }

    let mut targets = Vec::new();
    discover_cmake(root, &mut targets)?;
    discover_gradle(root, &mut targets)?;
    discover_maven(root, &mut targets)?;
    discover_make(root, &mut targets)?;
    discover_just(root, &mut targets)?;
    Ok(targets)
}

fn discover_cmake(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let presets_path = root.join("CMakePresets.json");
    if presets_path.is_file() {
        let raw = std::fs::read_to_string(&presets_path)
            .map_err(|err| DcError::from_io(err, &presets_path))?;
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&strip_jsonc(&raw)) {
            let sections = [
                ("configurePresets", "cmake", vec!["--preset"]),
                ("buildPresets", "cmake", vec!["--build", "--preset"]),
                ("testPresets", "ctest", vec!["--preset"]),
            ];
            for (section, cmd, prefix_args) in sections {
                if let Some(arr) = doc.get(section).and_then(serde_json::Value::as_array) {
                    for preset in arr {
                        let Some(name) = preset.get("name").and_then(serde_json::Value::as_str)
                        else {
                            continue;
                        };
                        let description = preset
                            .get("displayName")
                            .or_else(|| preset.get("description"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string);
                        let line = find_json_string_line(&raw, "name", name).unwrap_or(1);
                        let mut args: Vec<String> =
                            prefix_args.iter().map(|s| (*s).to_string()).collect();
                        args.push(name.to_string());
                        out.push(DiscoveredBuildTarget {
                            id: format!("cmake:{section}:{name}"),
                            name: name.to_string(),
                            system: BuildSystemKind::Cmake,
                            command: cmd.to_string(),
                            args,
                            source_file: "CMakePresets.json".to_string(),
                            line,
                            description,
                            problem_matcher: "$gcc".to_string(),
                        });
                    }
                }
            }
        }
    }

    let cmake_lists = root.join("CMakeLists.txt");
    if cmake_lists.is_file() {
        let raw = std::fs::read_to_string(&cmake_lists)
            .map_err(|err| DcError::from_io(err, &cmake_lists))?;
        if let Some(re) = re_cmake_target() {
            for (idx, line_text) in raw.lines().enumerate() {
                let trimmed = line_text.trim_start();
                if trimmed.starts_with('#') {
                    continue;
                }
                if let Some(caps) = re.captures(trimmed)
                    && let Some(name_match) = caps.get(2)
                {
                    let name = name_match.as_str();
                    out.push(DiscoveredBuildTarget {
                        id: format!("cmake:target:{name}"),
                        name: name.to_string(),
                        system: BuildSystemKind::Cmake,
                        command: "cmake".to_string(),
                        args: vec![
                            "--build".to_string(),
                            "build".to_string(),
                            "--target".to_string(),
                            name.to_string(),
                        ],
                        source_file: "CMakeLists.txt".to_string(),
                        line: idx + 1,
                        description: caps.get(1).map(|k| k.as_str().to_string()),
                        problem_matcher: "$gcc".to_string(),
                    });
                }
            }
        }
    }

    Ok(())
}

fn discover_gradle(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let candidate_file = if root.join("build.gradle.kts").is_file() {
        Some("build.gradle.kts")
    } else if root.join("build.gradle").is_file() {
        Some("build.gradle")
    } else {
        None
    };

    let Some(file_name) = candidate_file else {
        return Ok(());
    };
    let path = root.join(file_name);
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;

    let command = if root.join("gradlew").is_file() {
        "./gradlew"
    } else if root.join("gradlew.bat").is_file() {
        "gradlew.bat"
    } else {
        "gradle"
    };

    let mut seen: HashSet<String> = HashSet::new();
    for (idx, line_text) in raw.lines().enumerate() {
        let trimmed = line_text.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        let maybe_name = re_gradle_register()
            .and_then(|re| re.captures(trimmed))
            .and_then(|c| c.get(1))
            .or_else(|| {
                re_gradle_groovy_task()
                    .and_then(|re| re.captures(trimmed))
                    .and_then(|c| c.get(1))
            })
            .map(|m| m.as_str().to_string());

        if let Some(name) = maybe_name
            && seen.insert(name.clone())
        {
            out.push(DiscoveredBuildTarget {
                id: format!("gradle:{name}"),
                name: name.clone(),
                system: BuildSystemKind::Gradle,
                command: command.to_string(),
                args: vec![name],
                source_file: file_name.to_string(),
                line: idx + 1,
                description: Some("Gradle task".to_string()),
                problem_matcher: "$gradle".to_string(),
            });
        }
    }

    for lifecycle in ["build", "test", "clean"] {
        if seen.insert(lifecycle.to_string()) {
            out.push(DiscoveredBuildTarget {
                id: format!("gradle:{lifecycle}"),
                name: lifecycle.to_string(),
                system: BuildSystemKind::Gradle,
                command: command.to_string(),
                args: vec![lifecycle.to_string()],
                source_file: file_name.to_string(),
                line: 1,
                description: Some("Gradle lifecycle task".to_string()),
                problem_matcher: "$gradle".to_string(),
            });
        }
    }

    Ok(())
}

fn discover_maven(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let pom_path = root.join("pom.xml");
    if !pom_path.is_file() {
        return Ok(());
    }
    let raw = std::fs::read_to_string(&pom_path).map_err(|err| DcError::from_io(err, &pom_path))?;
    let command = if root.join("mvnw").is_file() {
        "./mvnw"
    } else if root.join("mvnw.cmd").is_file() {
        "mvnw.cmd"
    } else {
        "mvn"
    };

    let project_line = raw
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("<project"))
        .map_or(1, |(i, _)| i + 1);

    let mut seen: HashSet<String> = HashSet::new();

    if let Some(re) = re_xml_default_goal() {
        for (idx, line_text) in raw.lines().enumerate() {
            if let Some(caps) = re.captures(line_text)
                && let Some(goal_m) = caps.get(1)
            {
                let goal = goal_m.as_str().trim();
                if !goal.is_empty() && seen.insert(goal.to_string()) {
                    out.push(DiscoveredBuildTarget {
                        id: format!("maven:default:{goal}"),
                        name: goal.to_string(),
                        system: BuildSystemKind::Maven,
                        command: command.to_string(),
                        args: goal.split_whitespace().map(str::to_string).collect(),
                        source_file: "pom.xml".to_string(),
                        line: idx + 1,
                        description: Some("Maven defaultGoal".to_string()),
                        problem_matcher: "$maven".to_string(),
                    });
                }
            }
        }
    }

    // Parse `<profile>` blocks to discover profile IDs with accurate line numbers.
    let mut in_profile = false;
    if let Some(re_id) = re_xml_id() {
        for (idx, line_text) in raw.lines().enumerate() {
            if line_text.contains("<profile>") {
                in_profile = true;
            }
            if in_profile
                && let Some(caps) = re_id.captures(line_text)
                && let Some(id_m) = caps.get(1)
            {
                let prof = id_m.as_str().trim();
                if !prof.is_empty() && seen.insert(format!("profile:{prof}")) {
                    out.push(DiscoveredBuildTarget {
                        id: format!("maven:profile:{prof}"),
                        name: format!("profile:{prof}"),
                        system: BuildSystemKind::Maven,
                        command: command.to_string(),
                        args: vec!["verify".to_string(), format!("-P{prof}")],
                        source_file: "pom.xml".to_string(),
                        line: idx + 1,
                        description: Some(format!("Maven profile {prof}")),
                        problem_matcher: "$maven".to_string(),
                    });
                }
                in_profile = false;
            }
            if line_text.contains("</profile>") {
                in_profile = false;
            }
        }
    }

    for goal in ["compile", "test", "package", "verify"] {
        if seen.insert(goal.to_string()) {
            out.push(DiscoveredBuildTarget {
                id: format!("maven:{goal}"),
                name: goal.to_string(),
                system: BuildSystemKind::Maven,
                command: command.to_string(),
                args: vec![goal.to_string()],
                source_file: "pom.xml".to_string(),
                line: project_line,
                description: Some("Maven lifecycle goal".to_string()),
                problem_matcher: "$maven".to_string(),
            });
        }
    }

    Ok(())
}

fn discover_make(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let candidate = ["Makefile", "makefile", "GNUmakefile"]
        .into_iter()
        .find(|name| root.join(name).is_file());
    let Some(file_name) = candidate else {
        return Ok(());
    };
    let path = root.join(file_name);
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
    let mut seen: HashSet<String> = HashSet::new();

    for (idx, line_text) in raw.lines().enumerate() {
        if line_text.starts_with(['\t', ' ', '#']) || line_text.trim().is_empty() {
            continue;
        }
        let Some((lhs, rhs)) = line_text.split_once(':') else {
            continue;
        };
        if rhs.starts_with('=') {
            continue;
        }
        let target_name = lhs.trim();
        if target_name.is_empty()
            || target_name.starts_with('.')
            || target_name.contains(['%', '=', '$', ' ', '\t'])
        {
            continue;
        }
        if !seen.insert(target_name.to_string()) {
            continue;
        }
        let description = rhs
            .split_once("##")
            .map(|(_, desc)| desc.trim().to_string())
            .filter(|d| !d.is_empty());

        out.push(DiscoveredBuildTarget {
            id: format!("make:{target_name}"),
            name: target_name.to_string(),
            system: BuildSystemKind::Make,
            command: "make".to_string(),
            args: vec![target_name.to_string()],
            source_file: file_name.to_string(),
            line: idx + 1,
            description,
            problem_matcher: "$make".to_string(),
        });
    }

    Ok(())
}

fn discover_just(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let candidate = ["justfile", "Justfile", ".justfile"]
        .into_iter()
        .find(|name| root.join(name).is_file());
    let Some(file_name) = candidate else {
        return Ok(());
    };
    let path = root.join(file_name);
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;

    let lines: Vec<&str> = raw.lines().collect();
    let mut seen: HashSet<String> = HashSet::new();

    for (idx, &line_text) in lines.iter().enumerate() {
        if line_text.starts_with([' ', '\t', '#', '[']) || line_text.trim().is_empty() {
            continue;
        }
        let stripped = line_text.strip_prefix('@').unwrap_or(line_text);
        let Some((lhs, rhs)) = stripped.split_once(':') else {
            continue;
        };
        if rhs.starts_with('=') {
            continue;
        }
        let Some(recipe_name) = lhs.split_whitespace().next() else {
            continue;
        };
        if matches!(recipe_name, "set" | "alias" | "export" | "mod" | "import") {
            continue;
        }
        if !recipe_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            continue;
        }
        if !seen.insert(recipe_name.to_string()) {
            continue;
        }

        let description = if idx > 0 {
            lines[idx - 1]
                .trim()
                .strip_prefix('#')
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
        } else {
            None
        };

        out.push(DiscoveredBuildTarget {
            id: format!("just:{recipe_name}"),
            name: recipe_name.to_string(),
            system: BuildSystemKind::Just,
            command: "just".to_string(),
            args: vec![recipe_name.to_string()],
            source_file: file_name.to_string(),
            line: idx + 1,
            description,
            problem_matcher: "$make".to_string(),
        });
    }

    Ok(())
}

fn find_json_string_line(raw: &str, key: &str, value: &str) -> Option<usize> {
    let key_needle = format!("\"{key}\"");
    let val_needle = format!("\"{value}\"");
    for (idx, line) in raw.lines().enumerate() {
        if line.contains(&key_needle) && line.contains(&val_needle) {
            return Some(idx + 1);
        }
    }
    None
}

fn re_cmake_target() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(add_executable|add_library|add_custom_target)\s*\(\s*([A-Za-z0-9_.-]+)")
            .ok()
    })
    .as_ref()
}

fn re_gradle_register() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"tasks\.(?:register|named)(?:<[^>]+>)?\s*\(\s*["']([^"']+)["']"#).ok()
    })
    .as_ref()
}

fn re_gradle_groovy_task() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"^task\s+([A-Za-z0-9_-]+)"#).ok())
        .as_ref()
}

fn re_xml_default_goal() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<defaultGoal>\s*([^<]+?)\s*</defaultGoal>").ok())
        .as_ref()
}

fn re_xml_id() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<id>\s*([^<]+?)\s*</id>").ok())
        .as_ref()
}
