mod import_graph;
mod rust_impact;
mod watcher;

pub use import_graph::{IncrementalImportGraph, extract_ts_js_imports};
pub use watcher::LiveTestWatcher;

use crate::discovery::{is_js_ts_file, is_rust_source_file};
use crate::models::{
    AffectedTestTarget, ImpactReason, LiveTestingPlan, TestFramework, TestNode, TestNodeKind,
    normalize_rel_path,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use import_graph::matches_js_naming_convention;
use rust_impact::{
    derive_rust_module_from_rel, find_crate_for_rel_path, index_workspace_rust_crates,
    is_crate_integration_test, rust_source_references_crate, rust_source_references_module,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;

/// Default file-save debounce window for Live Unit Testing background runs.
pub const DEFAULT_LIVE_DEBOUNCE_MS: u64 = 300;

struct DiscoveredFileInfo {
    framework: TestFramework,
    test_ids: Vec<String>,
}

struct MatchRecord {
    reason: ImpactReason,
    triggered_by: BTreeSet<String>,
}

/// Computes the minimal set of tests to re-run when `changed_files` are saved in `workspace_root`.
///
/// Traces:
/// 1. Direct edits to test files (`TestFileModified`),
/// 2. Naming conventions such as `foo.ts` -> `foo.spec.ts` / `foo.test.ts` (`NamingConvention`),
/// 3. Transitive ES/TS import and re-export dependency graphs (`ImportDependency`),
/// 4. Rust module references (`use crate::...`, `use <crate>::...`) and crate ownership
///    (`RustModuleOwnership`, `RustCrateMembership`),
/// 5. Root test configuration edits (`ConfigFallback`).
pub fn plan_affected_tests(
    changed_files: &[String],
    workspace_root: &Path,
    discovered_tests: &[TestNode],
) -> DcResult<LiveTestingPlan> {
    plan_affected_tests_inner(changed_files, workspace_root, discovered_tests, None)
}

/// Incremental variant of [`plan_affected_tests`] reusing a pre-built [`IncrementalImportGraph`]
/// so file saves avoid full workspace rescans.
pub fn plan_affected_tests_incremental(
    changed_files: &[String],
    workspace_root: &Path,
    discovered_tests: &[TestNode],
    graph: &mut IncrementalImportGraph,
) -> DcResult<LiveTestingPlan> {
    let rels: Vec<String> = changed_files
        .iter()
        .map(|p| to_workspace_rel_path(p, workspace_root))
        .filter(|p| !p.is_empty())
        .collect();
    graph.update_files(&rels);
    plan_affected_tests_inner(changed_files, workspace_root, discovered_tests, Some(graph))
}

fn plan_affected_tests_inner(
    changed_files: &[String],
    workspace_root: &Path,
    discovered_tests: &[TestNode],
    cached_graph: Option<&IncrementalImportGraph>,
) -> DcResult<LiveTestingPlan> {
    if !workspace_root.exists() || !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "workspace root does not exist or is not a directory",
            workspace_root,
        ));
    }

    let normalized_changed: Vec<String> = changed_files
        .iter()
        .map(|p| to_workspace_rel_path(p, workspace_root))
        .filter(|p| !p.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let mut discovered_by_file: BTreeMap<String, DiscoveredFileInfo> = BTreeMap::new();
    collect_discovered_files(discovered_tests, &mut discovered_by_file);

    if normalized_changed.is_empty() || discovered_by_file.is_empty() {
        return Ok(LiveTestingPlan {
            changed_files: normalized_changed,
            affected_files: Vec::new(),
            affected_test_ids: Vec::new(),
            targets: Vec::new(),
            frameworks: Vec::new(),
            full_rerun_required: false,
            debounce_ms: DEFAULT_LIVE_DEBOUNCE_MS,
        });
    }

    let mut matches: BTreeMap<String, MatchRecord> = BTreeMap::new();
    let mut full_rerun_required = false;

    // Step 1: Config-file fallback + Direct test file modifications
    for changed in &normalized_changed {
        if let Some(config_kind) = classify_config_file(changed) {
            full_rerun_required = true;
            for (test_file, info) in &discovered_by_file {
                let applies = match config_kind {
                    ConfigScope::JsTs => info.framework.is_js_ts(),
                    ConfigScope::Rust => info.framework.is_rust(),
                    ConfigScope::All => true,
                };
                if applies {
                    record_match(
                        &mut matches,
                        test_file,
                        ImpactReason::ConfigFallback,
                        changed,
                    );
                }
            }
        }

        if discovered_by_file.contains_key(changed) {
            record_match(
                &mut matches,
                changed,
                ImpactReason::TestFileModified,
                changed,
            );
        }
    }

    // Step 2: Naming conventions (`foo.ts` -> `foo.spec.ts` / `foo.test.ts` / `__tests__/foo.spec.ts`)
    let js_changed: Vec<&String> = normalized_changed
        .iter()
        .filter(|p| is_js_ts_file(Path::new(p)))
        .collect();
    if !js_changed.is_empty() {
        for changed in &js_changed {
            for (test_file, info) in &discovered_by_file {
                if !info.framework.is_js_ts() {
                    continue;
                }
                if matches_js_naming_convention(changed, test_file) {
                    record_match(
                        &mut matches,
                        test_file,
                        ImpactReason::NamingConvention,
                        changed,
                    );
                }
            }
        }

        // Step 3: Transitive ES/TS import graph tracing (incremental graph if cached, else one-shot)
        let owned_graph;
        let reverse_graph: &HashMap<String, Vec<String>> = match cached_graph {
            Some(g) => g.reverse_edges(),
            None => {
                owned_graph = IncrementalImportGraph::build(workspace_root);
                owned_graph.reverse_edges()
            }
        };
        for changed in &js_changed {
            let mut visited: HashSet<String> = HashSet::new();
            let mut queue: VecDeque<String> = VecDeque::new();
            visited.insert((*changed).clone());
            queue.push_back((*changed).clone());

            while let Some(current) = queue.pop_front() {
                if let Some(importers) = reverse_graph.get(&current) {
                    for importer in importers {
                        if visited.insert(importer.clone()) {
                            if discovered_by_file.contains_key(importer) {
                                record_match(
                                    &mut matches,
                                    importer,
                                    ImpactReason::ImportDependency,
                                    changed,
                                );
                            }
                            queue.push_back(importer.clone());
                        }
                    }
                }
            }
        }
    }

    // Step 4: Rust module ownership & crate membership
    let rust_changed: Vec<&String> = normalized_changed
        .iter()
        .filter(|p| is_rust_source_file(Path::new(p)))
        .collect();
    if !rust_changed.is_empty() {
        let rust_crates = index_workspace_rust_crates(workspace_root);
        let rust_test_files: Vec<(&String, &DiscoveredFileInfo)> = discovered_by_file
            .iter()
            .filter(|(_, info)| info.framework.is_rust())
            .collect();

        for changed in &rust_changed {
            let changed_crate = find_crate_for_rel_path(changed, &rust_crates);
            let changed_mod = changed_crate
                .as_ref()
                .and_then(|c| derive_rust_module_from_rel(changed, &c.root_rel));

            for (test_file, _) in &rust_test_files {
                if *test_file == *changed {
                    continue;
                }
                let test_crate = find_crate_for_rel_path(test_file, &rust_crates);
                let test_source = fs::read_to_string(workspace_root.join(test_file)).ok();

                if let (Some(cc), Some(tc)) = (&changed_crate, &test_crate) {
                    if cc.root_rel == tc.root_rel {
                        let explicitly_uses_mod = test_source.as_deref().is_some_and(|src| {
                            rust_source_references_module(
                                src,
                                &cc.crate_ident,
                                changed_mod.as_deref(),
                            )
                        });
                        if explicitly_uses_mod {
                            record_match(
                                &mut matches,
                                test_file,
                                ImpactReason::RustModuleOwnership,
                                changed,
                            );
                        } else if is_crate_integration_test(test_file, &cc.root_rel) {
                            record_match(
                                &mut matches,
                                test_file,
                                ImpactReason::RustCrateMembership,
                                changed,
                            );
                        }
                    } else if tc.dependencies.contains(&cc.package_name) {
                        let references_upstream = test_source.as_deref().is_some_and(|src| {
                            rust_source_references_crate(
                                src,
                                &cc.crate_ident,
                                changed_mod.as_deref(),
                            )
                        });
                        if references_upstream {
                            record_match(
                                &mut matches,
                                test_file,
                                ImpactReason::RustCrateMembership,
                                changed,
                            );
                        }
                    }
                }
            }
        }
    }

    // Step 5: Build deterministic minimal LiveTestingPlan
    let mut affected_files: Vec<String> = Vec::with_capacity(matches.len());
    let mut affected_test_id_set: BTreeSet<String> = BTreeSet::new();
    let mut framework_set: BTreeSet<TestFramework> = BTreeSet::new();
    let mut targets: Vec<AffectedTestTarget> = Vec::with_capacity(matches.len());

    for (test_file, record) in matches {
        let Some(info) = discovered_by_file.get(&test_file) else {
            continue;
        };
        affected_files.push(test_file.clone());
        framework_set.insert(info.framework);
        for id in &info.test_ids {
            affected_test_id_set.insert(id.clone());
        }
        targets.push(AffectedTestTarget {
            test_file,
            framework: info.framework,
            test_ids: info.test_ids.clone(),
            reason: record.reason,
            triggered_by: record.triggered_by.into_iter().collect(),
        });
    }

    Ok(LiveTestingPlan {
        changed_files: normalized_changed,
        affected_files,
        affected_test_ids: affected_test_id_set.into_iter().collect(),
        targets,
        frameworks: framework_set.into_iter().collect(),
        full_rerun_required,
        debounce_ms: DEFAULT_LIVE_DEBOUNCE_MS,
    })
}

fn record_match(
    matches: &mut BTreeMap<String, MatchRecord>,
    test_file: &str,
    reason: ImpactReason,
    triggered_by: &str,
) {
    let entry = matches
        .entry(test_file.to_string())
        .or_insert_with(|| MatchRecord {
            reason,
            triggered_by: BTreeSet::new(),
        });
    // Keep highest-priority (lowest enum discriminant) impact reason.
    if reason < entry.reason {
        entry.reason = reason;
    }
    entry.triggered_by.insert(triggered_by.to_string());
}

fn collect_discovered_files(nodes: &[TestNode], out: &mut BTreeMap<String, DiscoveredFileInfo>) {
    for node in nodes {
        match node.kind {
            TestNodeKind::File => {
                if let Some(ref fp) = node.file_path {
                    let norm = normalize_rel_path(fp);
                    let mut tests = Vec::new();
                    node.collect_tests(&mut tests);
                    let entry = out.entry(norm).or_insert_with(|| DiscoveredFileInfo {
                        framework: node.framework,
                        test_ids: Vec::new(),
                    });
                    for t in tests {
                        if !entry.test_ids.contains(&t.id) {
                            entry.test_ids.push(t.id.clone());
                        }
                    }
                }
            }
            TestNodeKind::Test => {
                if let Some(ref fp) = node.file_path {
                    let norm = normalize_rel_path(fp);
                    let entry = out.entry(norm).or_insert_with(|| DiscoveredFileInfo {
                        framework: node.framework,
                        test_ids: Vec::new(),
                    });
                    if !entry.test_ids.contains(&node.id) {
                        entry.test_ids.push(node.id.clone());
                    }
                }
            }
            TestNodeKind::Workspace | TestNodeKind::Package | TestNodeKind::Suite => {
                collect_discovered_files(&node.children, out);
            }
        }
    }
}

pub(super) fn to_workspace_rel_path(input: &str, workspace_root: &Path) -> String {
    let raw_path = Path::new(input);
    if raw_path.is_absolute()
        && let Ok(stripped) = raw_path.strip_prefix(workspace_root)
    {
        return normalize_rel_path(&stripped.to_string_lossy());
    }
    normalize_rel_path(input)
}

#[derive(Clone, Copy)]
enum ConfigScope {
    JsTs,
    Rust,
    All,
}

fn classify_config_file(rel_path: &str) -> Option<ConfigScope> {
    let file_name = Path::new(rel_path).file_name()?.to_str()?;
    if file_name.starts_with("vitest.config.")
        || file_name.starts_with("jest.config.")
        || file_name.starts_with("playwright.config.")
        || file_name == "tsconfig.json"
    {
        return Some(ConfigScope::JsTs);
    }
    if file_name == "nextest.toml" || rel_path == "Cargo.toml" {
        return Some(ConfigScope::Rust);
    }
    if file_name == "pnpm-workspace.yaml" {
        return Some(ConfigScope::All);
    }
    None
}
