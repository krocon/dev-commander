use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Component, Path};

pub const WORKSPACE_FILE_NAME: &str = "workspace.json";
pub const MAX_RECENT_PROJECTS: usize = 20;

const PROJECT_ACCENT_PALETTE: &[&str] = &[
    "#2563eb", "#0891b2", "#059669", "#7c3aed", "#d97706", "#db2777", "#4f46e5", "#0d9488",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryMark {
    SourcesRoot,
    TestSourcesRoot,
    Resources,
    Excluded,
    LibraryRoot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMetadata {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub monogram: String,
    pub accent_color: String,
    #[serde(default)]
    pub marks: BTreeMap<String, DirectoryMark>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceState {
    pub open_projects: Vec<ProjectMetadata>,
    pub active_project_id: Option<String>,
    pub recent_projects: Vec<ProjectMetadata>,
}

/// Derives a 2-character uppercase monogram badge from a project name.
pub fn derive_monogram(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|segment| !segment.is_empty())
        .collect();

    if words.len() >= 2 {
        let mut chars = String::with_capacity(2);
        if let Some(first) = words[0].chars().next() {
            chars.extend(first.to_uppercase());
        }
        if let Some(second) = words[1].chars().next() {
            chars.extend(second.to_uppercase());
        }
        if !chars.is_empty() {
            return chars;
        }
    }

    if let Some(word) = words.first() {
        let chars: String = word
            .chars()
            .take(2)
            .flat_map(|c| c.to_uppercase())
            .collect();
        if !chars.is_empty() {
            return chars;
        }
    }

    "PR".to_string()
}

/// Deterministically selects a project toolbar accent color from a seed string.
pub fn derive_accent_color(seed: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(seed.as_bytes());
    let digest = hasher.finalize();
    let idx = (digest[0] as usize) % PROJECT_ACCENT_PALETTE.len();
    PROJECT_ACCENT_PALETTE[idx].to_string()
}

/// Computes a stable, cross-platform project identifier from a root path.
pub fn derive_project_id(root_path: &Path) -> String {
    let normalized = normalize_project_root_string(root_path);
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(12);
    for byte in &digest[..6] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    format!("proj-{hex}")
}

fn validate_project_directory(root_path: &Path) -> DcResult<std::path::PathBuf> {
    if root_path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Project root path must not be empty",
        ));
    }
    if !root_path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Project directory does not exist",
            root_path,
        ));
    }
    if !root_path.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Project root path is not a directory",
            root_path,
        ));
    }
    let resolved = crate::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    Ok(resolved)
}

fn normalize_project_root_string(root_path: &Path) -> String {
    let raw = root_path.to_string_lossy();
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        raw.into_owned()
    } else {
        trimmed.to_string()
    }
}

fn normalize_relative_dir(relative_dir: &str) -> DcResult<String> {
    let unified = relative_dir.trim().replace('\\', "/");
    let trimmed = unified.trim_start_matches("./").trim_matches('/');
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Relative directory path must not be empty",
        ));
    }

    let mut parts = Vec::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DcError::with_path(
                    DcErrorCode::InvalidPath,
                    "Relative directory path cannot escape project root",
                    relative_dir,
                ));
            }
        }
    }

    if parts.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Relative directory path must not be empty",
        ));
    }
    Ok(parts.join("/"))
}

fn build_or_reuse_metadata(state: &WorkspaceState, resolved_root: &Path) -> ProjectMetadata {
    let id = derive_project_id(resolved_root);
    let root_str = normalize_project_root_string(resolved_root);

    if let Some(existing) = state
        .open_projects
        .iter()
        .chain(state.recent_projects.iter())
        .find(|project| project.id == id || project.root_path == root_str)
    {
        let mut reused = existing.clone();
        reused.id = id;
        reused.root_path = root_str;
        return reused;
    }

    let name = resolved_root
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Project")
        .to_string();

    ProjectMetadata {
        monogram: derive_monogram(&name),
        accent_color: derive_accent_color(&root_str),
        id,
        name,
        root_path: root_str,
        marks: BTreeMap::new(),
    }
}

fn upsert_recent_project(state: &mut WorkspaceState, project: &ProjectMetadata) {
    state
        .recent_projects
        .retain(|item| item.id != project.id && item.root_path != project.root_path);
    state.recent_projects.insert(0, project.clone());
    if state.recent_projects.len() > MAX_RECENT_PROJECTS {
        state.recent_projects.truncate(MAX_RECENT_PROJECTS);
    }
}

/// Opens a project as the sole active project in the workspace, preserving recent history.
pub fn open_project(state: &mut WorkspaceState, root_path: &Path) -> DcResult<ProjectMetadata> {
    let resolved = validate_project_directory(root_path)?;
    let project = build_or_reuse_metadata(state, &resolved);

    state.open_projects = vec![project.clone()];
    state.active_project_id = Some(project.id.clone());
    upsert_recent_project(state, &project);
    Ok(project)
}

/// Attaches an additional project to the current multi-project workspace.
pub fn attach_project(state: &mut WorkspaceState, root_path: &Path) -> DcResult<ProjectMetadata> {
    let resolved = validate_project_directory(root_path)?;
    let project = build_or_reuse_metadata(state, &resolved);

    if let Some(existing) = state
        .open_projects
        .iter()
        .find(|item| item.id == project.id || item.root_path == project.root_path)
        .cloned()
    {
        state.active_project_id = Some(existing.id.clone());
        upsert_recent_project(state, &existing);
        return Ok(existing);
    }

    state.open_projects.push(project.clone());
    state.active_project_id = Some(project.id.clone());
    upsert_recent_project(state, &project);
    Ok(project)
}

/// Closes a single open project by ID. Returns `true` if a project was closed.
pub fn close_project(state: &mut WorkspaceState, project_id: &str) -> DcResult<bool> {
    let before = state.open_projects.len();
    state.open_projects.retain(|item| item.id != project_id);
    let removed = state.open_projects.len() < before;

    if removed && state.active_project_id.as_deref() == Some(project_id) {
        state.active_project_id = state.open_projects.first().map(|item| item.id.clone());
    }
    Ok(removed)
}

/// Closes all open projects except `keep_project_id`. Returns the number of closed projects.
pub fn close_other_projects(state: &mut WorkspaceState, keep_project_id: &str) -> DcResult<usize> {
    if !state
        .open_projects
        .iter()
        .any(|item| item.id == keep_project_id)
    {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("Open project not found: {keep_project_id}"),
        ));
    }

    let before = state.open_projects.len();
    state
        .open_projects
        .retain(|item| item.id == keep_project_id);
    state.active_project_id = Some(keep_project_id.to_string());
    Ok(before.saturating_sub(state.open_projects.len()))
}

/// Closes every open project in the workspace while preserving recent projects.
pub fn close_all_projects(state: &mut WorkspaceState) -> usize {
    let count = state.open_projects.len();
    state.open_projects.clear();
    state.active_project_id = None;
    count
}

/// Removes a single entry from `recent_projects` by project ID without modifying
/// `open_projects` or touching any files on disk. Returns `true` if an entry was removed.
pub fn remove_recent_project(state: &mut WorkspaceState, project_id: &str) -> bool {
    let trimmed = project_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    let before = state.recent_projects.len();
    state.recent_projects.retain(|item| item.id != trimmed);
    state.recent_projects.len() < before
}

/// Clears every entry from `recent_projects` without modifying `open_projects` or
/// touching any files on disk. Returns the number of removed entries.
pub fn clear_recent_projects(state: &mut WorkspaceState) -> usize {
    let count = state.recent_projects.len();
    state.recent_projects.clear();
    count
}

/// Removes entries from `recent_projects` whose `root_path` no longer exists as a
/// directory on disk without modifying `open_projects`. Returns the number of removed entries.
pub fn prune_missing_recent_projects(state: &mut WorkspaceState) -> usize {
    let before = state.recent_projects.len();
    state
        .recent_projects
        .retain(|item| !item.root_path.trim().is_empty() && Path::new(&item.root_path).is_dir());
    before.saturating_sub(state.recent_projects.len())
}

/// Renames a project (updating its display name and monogram badge in open and recent lists).
pub fn rename_project(
    state: &mut WorkspaceState,
    project_id: &str,
    new_name: &str,
) -> DcResult<ProjectMetadata> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Project name must not be empty",
        ));
    }

    let monogram = derive_monogram(trimmed);
    let mut updated: Option<ProjectMetadata> = None;

    for project in &mut state.open_projects {
        if project.id == project_id {
            project.name = trimmed.to_string();
            project.monogram = monogram.clone();
            updated = Some(project.clone());
        }
    }

    for project in &mut state.recent_projects {
        if project.id == project_id {
            project.name = trimmed.to_string();
            project.monogram = monogram.clone();
            if updated.is_none() {
                updated = Some(project.clone());
            }
        }
    }

    updated.ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("Project not found: {project_id}"),
        )
    })
}

/// Sets or clears a `DirectoryMark` on a project-relative directory path.
pub fn mark_directory(
    state: &mut WorkspaceState,
    project_id: &str,
    relative_dir: &str,
    mark: Option<DirectoryMark>,
) -> DcResult<ProjectMetadata> {
    let clean_dir = normalize_relative_dir(relative_dir)?;
    let mut updated: Option<ProjectMetadata> = None;

    for project in &mut state.open_projects {
        if project.id == project_id {
            match mark {
                Some(m) => {
                    project.marks.insert(clean_dir.clone(), m);
                }
                None => {
                    project.marks.remove(&clean_dir);
                }
            }
            updated = Some(project.clone());
        }
    }

    for project in &mut state.recent_projects {
        if project.id == project_id {
            match mark {
                Some(m) => {
                    project.marks.insert(clean_dir.clone(), m);
                }
                None => {
                    project.marks.remove(&clean_dir);
                }
            }
            if updated.is_none() {
                updated = Some(project.clone());
            }
        }
    }

    updated.ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("Project not found: {project_id}"),
        )
    })
}

/// Loads persisted `WorkspaceState` from `config_dir/workspace.json`, defaulting if absent.
pub fn load_workspace_state(config_dir: &Path) -> DcResult<WorkspaceState> {
    let path = config_dir.join(WORKSPACE_FILE_NAME);
    let mut state = read_json_optional::<WorkspaceState>(&path)?.unwrap_or_default();

    let active_valid = state
        .active_project_id
        .as_deref()
        .is_some_and(|id| state.open_projects.iter().any(|p| p.id == id));
    if !active_valid {
        state.active_project_id = state.open_projects.first().map(|p| p.id.clone());
    }
    Ok(state)
}

/// Persists `WorkspaceState` atomically to `config_dir/workspace.json`.
pub fn save_workspace_state(config_dir: &Path, state: &WorkspaceState) -> DcResult<()> {
    let path = config_dir.join(WORKSPACE_FILE_NAME);
    atomic_write_json(&path, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn derives_clean_monograms_and_deterministic_accent_colors() {
        assert_eq!(derive_monogram("dev-commander"), "DC");
        assert_eq!(derive_monogram("my_cool_app"), "MC");
        assert_eq!(derive_monogram("backend"), "BA");
        assert_eq!(derive_monogram("x"), "X");
        assert_eq!(derive_monogram("   "), "PR");

        let color_a = derive_accent_color("/workspace/alpha");
        let color_b = derive_accent_color("/workspace/alpha");
        assert_eq!(color_a, color_b);
        assert!(color_a.starts_with('#'));
        assert_eq!(color_a.len(), 7);
    }

    #[test]
    fn open_attach_close_and_rename_multi_project_lifecycle() {
        let root = TempDir::new().expect("create temp root");
        let proj_a_dir = root.path().join("dev-commander");
        let proj_b_dir = root.path().join("super-editor");
        let proj_c_dir = root.path().join("git-browser");
        fs::create_dir(&proj_a_dir).expect("create proj a");
        fs::create_dir(&proj_b_dir).expect("create proj b");
        fs::create_dir(&proj_c_dir).expect("create proj c");

        let mut state = WorkspaceState::default();
        let proj_a = open_project(&mut state, &proj_a_dir).expect("open a");
        assert_eq!(proj_a.monogram, "DC");
        assert_eq!(state.open_projects.len(), 1);
        assert_eq!(state.active_project_id.as_deref(), Some(proj_a.id.as_str()));

        let proj_b = attach_project(&mut state, &proj_b_dir).expect("attach b");
        let proj_c = attach_project(&mut state, &proj_c_dir).expect("attach c");
        assert_eq!(state.open_projects.len(), 3);
        assert_eq!(state.active_project_id.as_deref(), Some(proj_c.id.as_str()));

        // Re-attaching an already open project activates it without duplicating.
        let proj_b_again = attach_project(&mut state, &proj_b_dir).expect("re-attach b");
        assert_eq!(proj_b_again.id, proj_b.id);
        assert_eq!(state.open_projects.len(), 3);
        assert_eq!(state.active_project_id.as_deref(), Some(proj_b.id.as_str()));

        // Rename project updates monogram and mirrors to recent_projects.
        let renamed = rename_project(&mut state, &proj_a.id, "Alpha Studio").expect("rename a");
        assert_eq!(renamed.name, "Alpha Studio");
        assert_eq!(renamed.monogram, "AS");
        assert!(
            state
                .recent_projects
                .iter()
                .any(|p| p.id == proj_a.id && p.name == "Alpha Studio")
        );

        // Close single project.
        assert!(close_project(&mut state, &proj_b.id).expect("close b"));
        assert_eq!(state.open_projects.len(), 2);
        assert_eq!(state.active_project_id.as_deref(), Some(proj_a.id.as_str()));

        // Close other projects.
        let closed_others = close_other_projects(&mut state, &proj_c.id).expect("close others");
        assert_eq!(closed_others, 1);
        assert_eq!(state.open_projects.len(), 1);
        assert_eq!(state.active_project_id.as_deref(), Some(proj_c.id.as_str()));

        // Close all projects preserves recent projects.
        let closed_all = close_all_projects(&mut state);
        assert_eq!(closed_all, 1);
        assert!(state.open_projects.is_empty());
        assert!(state.active_project_id.is_none());
        assert_eq!(state.recent_projects.len(), 3);
    }

    #[test]
    fn marks_and_unmarks_directories_and_rejects_path_traversal() {
        let root = TempDir::new().expect("temp root");
        let proj_dir = root.path().join("demo");
        fs::create_dir(&proj_dir).expect("create proj dir");

        let mut state = WorkspaceState::default();
        let proj = open_project(&mut state, &proj_dir).expect("open proj");

        let marked = mark_directory(
            &mut state,
            &proj.id,
            "./src/",
            Some(DirectoryMark::SourcesRoot),
        )
        .expect("mark src");
        assert_eq!(marked.marks.get("src"), Some(&DirectoryMark::SourcesRoot));

        let marked = mark_directory(
            &mut state,
            &proj.id,
            "node_modules",
            Some(DirectoryMark::LibraryRoot),
        )
        .expect("mark node_modules");
        assert_eq!(
            marked.marks.get("node_modules"),
            Some(&DirectoryMark::LibraryRoot)
        );

        let unmarked = mark_directory(&mut state, &proj.id, "src", None).expect("unmark src");
        assert!(!unmarked.marks.contains_key("src"));

        let err = mark_directory(
            &mut state,
            &proj.id,
            "../outside",
            Some(DirectoryMark::Excluded),
        )
        .expect_err("reject traversal");
        assert_eq!(err.code, DcErrorCode::InvalidPath);
    }

    #[test]
    fn saves_and_loads_workspace_state_atomically() {
        let config_dir = TempDir::new().expect("config dir");
        let proj_root = TempDir::new().expect("proj root");

        let empty = load_workspace_state(config_dir.path()).expect("load default");
        assert!(empty.open_projects.is_empty());

        let mut state = WorkspaceState::default();
        let proj = open_project(&mut state, proj_root.path()).expect("open");
        mark_directory(&mut state, &proj.id, "dist", Some(DirectoryMark::Excluded))
            .expect("mark dist");
        save_workspace_state(config_dir.path(), &state).expect("save workspace");

        let reloaded = load_workspace_state(config_dir.path()).expect("reload workspace");
        assert_eq!(reloaded, state);
        assert_eq!(
            reloaded.open_projects[0].marks.get("dist"),
            Some(&DirectoryMark::Excluded)
        );
    }

    #[test]
    fn rejects_nonexistent_or_file_project_paths() {
        let dir = TempDir::new().expect("temp dir");
        let file_path = dir.path().join("not-a-dir.txt");
        fs::write(&file_path, "hi").expect("write file");

        let mut state = WorkspaceState::default();
        let missing = open_project(&mut state, &dir.path().join("missing")).expect_err("missing");
        assert_eq!(missing.code, DcErrorCode::NotFound);

        let not_dir = open_project(&mut state, &file_path).expect_err("not dir");
        assert_eq!(not_dir.code, DcErrorCode::InvalidPath);
    }

    #[test]
    fn removes_clears_and_prunes_recent_projects_without_touching_open_projects_or_disk() {
        let config_dir = TempDir::new().expect("config dir");
        let root = TempDir::new().expect("temp root");
        let proj_a_dir = root.path().join("alpha");
        let proj_b_dir = root.path().join("beta");
        let proj_c_dir = root.path().join("gamma");
        let regular_file = root.path().join("not-a-folder.txt");
        fs::create_dir(&proj_a_dir).expect("create alpha");
        fs::create_dir(&proj_b_dir).expect("create beta");
        fs::create_dir(&proj_c_dir).expect("create gamma");
        fs::write(&regular_file, "hello").expect("write file");

        let mut state = WorkspaceState::default();
        let proj_a = open_project(&mut state, &proj_a_dir).expect("open alpha");
        let proj_b = attach_project(&mut state, &proj_b_dir).expect("attach beta");
        let proj_c = attach_project(&mut state, &proj_c_dir).expect("attach gamma");
        assert_eq!(state.recent_projects.len(), 3);
        assert_eq!(state.open_projects.len(), 3);

        // Removing an unknown or blank ID is a safe no-op.
        assert!(!remove_recent_project(&mut state, ""));
        assert!(!remove_recent_project(&mut state, "   "));
        assert!(!remove_recent_project(&mut state, "proj-unknown"));
        assert_eq!(state.recent_projects.len(), 3);

        // Removing a single recent project preserves order, open_projects, active_project_id, and disk.
        assert!(remove_recent_project(&mut state, &proj_b.id));
        assert!(!remove_recent_project(&mut state, &proj_b.id));
        let remaining_ids: Vec<&str> = state
            .recent_projects
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(remaining_ids, vec![proj_c.id.as_str(), proj_a.id.as_str()]);
        assert_eq!(state.open_projects.len(), 3);
        assert_eq!(state.active_project_id.as_deref(), Some(proj_c.id.as_str()));
        assert!(proj_b_dir.is_dir());

        // Persist and reload: removed entry stays gone.
        save_workspace_state(config_dir.path(), &state).expect("save");
        let mut reloaded = load_workspace_state(config_dir.path()).expect("reload");
        assert_eq!(reloaded.recent_projects.len(), 2);
        assert!(reloaded.recent_projects.iter().all(|p| p.id != proj_b.id));

        // Simulate deleted directory + regular file entry in recent_projects and prune missing.
        fs::remove_dir(&proj_c_dir).expect("remove gamma dir");
        reloaded.recent_projects.push(ProjectMetadata {
            id: "proj-file-entry".to_string(),
            name: "not-a-folder".to_string(),
            root_path: regular_file.to_string_lossy().into_owned(),
            monogram: "NF".to_string(),
            accent_color: "#2563eb".to_string(),
            marks: BTreeMap::new(),
        });
        assert_eq!(reloaded.recent_projects.len(), 3);

        let pruned = prune_missing_recent_projects(&mut reloaded);
        assert_eq!(pruned, 2);
        assert_eq!(reloaded.recent_projects.len(), 1);
        assert_eq!(reloaded.recent_projects[0].id, proj_a.id);
        assert_eq!(reloaded.open_projects.len(), 3);

        // Second prune is a no-op.
        assert_eq!(prune_missing_recent_projects(&mut reloaded), 0);

        // Clear all recent projects preserves open_projects and active_project_id.
        let cleared = clear_recent_projects(&mut reloaded);
        assert_eq!(cleared, 1);
        assert!(reloaded.recent_projects.is_empty());
        assert_eq!(reloaded.open_projects.len(), 3);
        assert_eq!(
            reloaded.active_project_id.as_deref(),
            Some(proj_c.id.as_str())
        );
        assert_eq!(clear_recent_projects(&mut reloaded), 0);
        assert!(proj_a_dir.is_dir());

        // Persist cleared state and verify reload stays empty.
        save_workspace_state(config_dir.path(), &reloaded).expect("save cleared");
        let final_state = load_workspace_state(config_dir.path()).expect("reload cleared");
        assert!(final_state.recent_projects.is_empty());
        assert_eq!(final_state.open_projects.len(), 3);
    }
}
