mod coverage_live_runner_tests;
mod discovery_parsers_tests;
mod streaming_boundary_tests;

use std::fs;

pub(super) fn write_file(root: &std::path::Path, rel: &str, content: &str) {
    let full = root.join(rel);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(&full, content).expect("write fixture file");
}
