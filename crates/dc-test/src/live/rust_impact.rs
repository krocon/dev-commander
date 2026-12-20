use crate::discovery::{extract_cargo_package_name, workspace_walker};
use crate::models::normalize_rel_path;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub(super) struct RustCrateInfo {
    pub(super) root_rel: String,
    pub(super) package_name: String,
    pub(super) crate_ident: String,
    pub(super) dependencies: HashSet<String>,
}

pub(super) fn index_workspace_rust_crates(workspace_root: &Path) -> Vec<RustCrateInfo> {
    let mut crates = Vec::new();

    for entry in workspace_walker(workspace_root).build().flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if path.file_name().and_then(|n| n.to_str()) != Some("Cargo.toml") {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let Some(pkg_name) = extract_cargo_package_name(&content) else {
            continue;
        };
        let root_rel = path
            .parent()
            .and_then(|p| p.strip_prefix(workspace_root).ok())
            .map(|p| normalize_rel_path(&p.to_string_lossy()))
            .unwrap_or_default();
        let deps = extract_cargo_dependency_names(&content);

        crates.push(RustCrateInfo {
            root_rel,
            crate_ident: pkg_name.replace('-', "_"),
            package_name: pkg_name,
            dependencies: deps,
        });
    }

    // Sort deepest crate roots first so nested sub-crates match before root.
    crates.sort_by_key(|a| std::cmp::Reverse(a.root_rel.len()));
    crates
}

fn extract_cargo_dependency_names(cargo_toml: &str) -> HashSet<String> {
    let mut deps = HashSet::new();
    let mut in_deps = false;
    for raw_line in cargo_toml.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_deps = line == "[dependencies]"
                || line == "[dev-dependencies]"
                || line == "[build-dependencies]"
                || line.ends_with(".dependencies]")
                || line.ends_with(".dev-dependencies]");
            continue;
        }
        if in_deps && let Some((lhs, _rhs)) = line.split_once('=') {
            let key = lhs.trim();
            let dep_name = key.split('.').next().unwrap_or(key).trim();
            if !dep_name.is_empty() {
                deps.insert(dep_name.to_string());
            }
        }
    }
    deps
}

pub(super) fn find_crate_for_rel_path<'a>(
    rel_path: &str,
    crates: &'a [RustCrateInfo],
) -> Option<&'a RustCrateInfo> {
    crates.iter().find(|c| {
        if c.root_rel.is_empty() {
            true
        } else {
            rel_path == c.root_rel || rel_path.starts_with(&format!("{}/", c.root_rel))
        }
    })
}

pub(super) fn derive_rust_module_from_rel(rel_path: &str, crate_root_rel: &str) -> Option<String> {
    let within_crate = if crate_root_rel.is_empty() {
        rel_path
    } else {
        rel_path.strip_prefix(&format!("{crate_root_rel}/"))?
    };
    let within_src = within_crate.strip_prefix("src/")?;
    let no_ext = within_src.strip_suffix(".rs")?;
    let mut segments: Vec<&str> = no_ext.split('/').collect();
    if let Some(&last) = segments.last()
        && matches!(last, "lib" | "main" | "mod")
    {
        segments.pop();
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("::"))
    }
}

pub(super) fn is_crate_integration_test(test_rel: &str, crate_root_rel: &str) -> bool {
    let within_crate = if crate_root_rel.is_empty() {
        test_rel
    } else {
        let Some(rest) = test_rel.strip_prefix(&format!("{crate_root_rel}/")) else {
            return false;
        };
        rest
    };
    within_crate.starts_with("tests/")
}

pub(super) fn rust_source_references_module(
    source: &str,
    crate_ident: &str,
    module_path: Option<&str>,
) -> bool {
    let Some(mod_path) = module_path else {
        // `lib.rs` or `main.rs` changed: match tests importing `crate::` or `<crate_ident>::`
        return source.contains(&format!("{crate_ident}::")) || source.contains("crate::");
    };

    let leaf = mod_path.rsplit("::").next().unwrap_or(mod_path);
    let patterns = [
        format!("crate::{mod_path}"),
        format!("{crate_ident}::{mod_path}"),
        format!("super::{leaf}"),
        format!("self::{leaf}"),
        format!("mod {leaf};"),
    ];
    patterns.iter().any(|p| source.contains(p.as_str()))
}

pub(super) fn rust_source_references_crate(
    source: &str,
    crate_ident: &str,
    module_path: Option<&str>,
) -> bool {
    if let Some(mod_path) = module_path
        && source.contains(&format!("{crate_ident}::{mod_path}"))
    {
        return true;
    }
    source.contains(&format!("{crate_ident}::")) || source.contains(&format!("use {crate_ident};"))
}
