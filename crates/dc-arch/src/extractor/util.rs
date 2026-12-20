use crate::models::{ArchEdgeKind, ArchGraphLevel, ArchGraphReport, LayoutMode};

pub(super) fn empty_report(level: ArchGraphLevel) -> ArchGraphReport {
    ArchGraphReport {
        level,
        layout: LayoutMode::Layered,
        nodes: Vec::new(),
        edges: Vec::new(),
        cycles: Vec::new(),
        coupling: Vec::new(),
        violations: Vec::new(),
    }
}

pub(super) fn derive_file_group(rel_path: &str) -> String {
    let segs: Vec<&str> = rel_path.split('/').collect();
    if segs.len() >= 2 && matches!(segs[0], "packages" | "apps" | "crates") {
        format!("{}/{}", segs[0], segs[1])
    } else if segs.len() >= 2 {
        segs[0].to_string()
    } else {
        "root".to_string()
    }
}

pub(super) fn parent_dir(rel_path: &str) -> &str {
    match rel_path.rfind('/') {
        Some(idx) => &rel_path[..idx],
        None => "",
    }
}

pub(super) fn join_posix(dir: &str, child: &str) -> String {
    let d = if dir == "." { "" } else { dir };
    let c = if child == "." { "" } else { child };
    if d.is_empty() {
        c.to_string()
    } else if c.is_empty() {
        d.to_string()
    } else {
        format!("{d}/{c}")
    }
}

pub(super) fn resolve_relative_posix(base_dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

pub(super) fn rust_crate_src_dir(rel_path: &str) -> &str {
    if let Some(idx) = rel_path.find("/src/") {
        &rel_path[..idx + 4]
    } else if rel_path.starts_with("src/") {
        "src"
    } else {
        parent_dir(rel_path)
    }
}

pub(super) fn find_line_containing(text: &str, needle: &str) -> u32 {
    for (idx, line) in text.lines().enumerate() {
        if line.contains(needle) {
            return u32::try_from(idx + 1).unwrap_or(1);
        }
    }
    1
}

pub(super) fn edge_kind_label(kind: ArchEdgeKind) -> &'static str {
    match kind {
        ArchEdgeKind::RuntimeDep => "dep",
        ArchEdgeKind::DevDep => "devDep",
        ArchEdgeKind::PeerDep => "peerDep",
        ArchEdgeKind::Import => "import",
        ArchEdgeKind::ReExport => "re-export",
        ArchEdgeKind::RustUse => "use",
        ArchEdgeKind::RustMod => "mod",
        ArchEdgeKind::Extends => "extends",
        ArchEdgeKind::Implements => "implements",
        ArchEdgeKind::InjectDi => "inject",
        ArchEdgeKind::Composition => "has",
        ArchEdgeKind::ExternalTransitive => "transitive",
    }
}
