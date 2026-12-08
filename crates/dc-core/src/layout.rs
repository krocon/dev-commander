use crate::error::DcResult;
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const WORKSPACE_LAYOUT_FILE_NAME: &str = "workspace_layout.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SplitPaneNode {
    Leaf {
        id: String,
        tabs: Vec<String>,
        active_tab_id: Option<String>,
    },
    Split {
        id: String,
        direction: SplitDirection,
        ratio: f32,
        first: Box<SplitPaneNode>,
        second: Box<SplitPaneNode>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct SideDockState {
    pub open: bool,
    pub size_px: u16,
    pub primary_tool_id: String,
    pub secondary_tool_id: Option<String>,
    pub split_ratio: f32,
}

impl Default for SideDockState {
    fn default() -> Self {
        Self {
            open: true,
            size_px: 260,
            primary_tool_id: "project".to_string(),
            secondary_tool_id: None,
            split_ratio: 0.58,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct BottomDockState {
    pub open: bool,
    pub height_px: u16,
    pub active_tool_id: String,
}

impl Default for BottomDockState {
    fn default() -> Self {
        Self {
            open: true,
            height_px: 240,
            active_tool_id: "git".to_string(),
        }
    }
}

/// Slot of a left tool window inside the left dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SideToolPlacement {
    Top,
    Bottom,
}

/// Per-project editor tabs and expanded directory state restored when
/// reopening or switching back to that project.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectSession {
    pub open_files: Vec<String>,
    pub active_file: Option<String>,
    pub expanded_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum MarkdownViewMode {
    Source,
    #[default]
    Split,
    Preview,
}

/// Workbench state of the last session that is restored on the next start:
/// open editor files, the active file, editor chrome toggles, expanded
/// directories of the project tree, and per-project tab/tree sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkbenchSession {
    pub open_files: Vec<String>,
    pub active_file: Option<String>,
    pub minimap_enabled: bool,
    pub markdown_view_mode: MarkdownViewMode,
    pub expanded_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_sessions: BTreeMap<String, ProjectSession>,
}

impl Default for WorkbenchSession {
    fn default() -> Self {
        Self {
            open_files: Vec::new(),
            active_file: None,
            minimap_enabled: true,
            markdown_view_mode: MarkdownViewMode::Split,
            expanded_paths: Vec::new(),
            project_sessions: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceLayout {
    pub left_dock: SideDockState,
    pub right_dock: SideDockState,
    pub bottom_dock: BottomDockState,
    pub editor_tree: SplitPaneNode,
    pub active_pane_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pinned_left_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub left_tool_placement: Option<BTreeMap<String, SideToolPlacement>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub session: Option<WorkbenchSession>,
}

impl Default for WorkspaceLayout {
    fn default() -> Self {
        Self {
            left_dock: SideDockState {
                open: true,
                size_px: 260,
                primary_tool_id: "project".to_string(),
                secondary_tool_id: None,
                split_ratio: 0.58,
            },
            right_dock: SideDockState {
                open: false,
                size_px: 300,
                primary_tool_id: "ai".to_string(),
                secondary_tool_id: None,
                split_ratio: 0.55,
            },
            bottom_dock: BottomDockState::default(),
            editor_tree: SplitPaneNode::Leaf {
                id: "pane-main".to_string(),
                tabs: vec![
                    "package.json".to_string(),
                    "Cargo.toml".to_string(),
                    "app.ts".to_string(),
                    "query.sql".to_string(),
                ],
                active_tab_id: Some("package.json".to_string()),
            },
            active_pane_id: "pane-main".to_string(),
            pinned_left_tools: None,
            left_tool_placement: None,
            session: None,
        }
    }
}

impl WorkspaceLayout {
    /// Clamps sizes to the same limits the workbench UI enforces, so a
    /// restart never shrinks a dock the user resized.
    pub fn sanitized(mut self) -> Self {
        self.left_dock.size_px = self.left_dock.size_px.clamp(160, 800);
        self.left_dock.split_ratio = self.left_dock.split_ratio.clamp(0.15, 0.85);
        self.right_dock.size_px = self.right_dock.size_px.clamp(160, 800);
        self.right_dock.split_ratio = self.right_dock.split_ratio.clamp(0.15, 0.85);
        self.bottom_dock.height_px = self.bottom_dock.height_px.clamp(120, 900);
        sanitize_tree(&mut self.editor_tree);
        self
    }
}

fn sanitize_tree(node: &mut SplitPaneNode) {
    if let SplitPaneNode::Split {
        ratio,
        first,
        second,
        ..
    } = node
    {
        *ratio = ratio.clamp(0.15, 0.85);
        sanitize_tree(first);
        sanitize_tree(second);
    }
}

/// Splits a leaf pane matching `target_pane_id` into two panes along `direction`.
pub fn split_pane(
    node: SplitPaneNode,
    target_pane_id: &str,
    new_split_id: &str,
    new_leaf_id: &str,
    direction: SplitDirection,
) -> SplitPaneNode {
    match node {
        SplitPaneNode::Leaf {
            id,
            tabs,
            active_tab_id,
        } if id == target_pane_id => {
            let duplicated_tabs = active_tab_id.iter().cloned().collect::<Vec<_>>();
            let second_active = active_tab_id.clone();
            SplitPaneNode::Split {
                id: new_split_id.to_string(),
                direction,
                ratio: 0.5,
                first: Box::new(SplitPaneNode::Leaf {
                    id,
                    tabs,
                    active_tab_id,
                }),
                second: Box::new(SplitPaneNode::Leaf {
                    id: new_leaf_id.to_string(),
                    tabs: duplicated_tabs,
                    active_tab_id: second_active,
                }),
            }
        }
        SplitPaneNode::Leaf { .. } => node,
        SplitPaneNode::Split {
            id,
            direction: dir,
            ratio,
            first,
            second,
        } => SplitPaneNode::Split {
            id,
            direction: dir,
            ratio,
            first: Box::new(split_pane(
                *first,
                target_pane_id,
                new_split_id,
                new_leaf_id,
                direction,
            )),
            second: Box::new(split_pane(
                *second,
                target_pane_id,
                new_split_id,
                new_leaf_id,
                direction,
            )),
        },
    }
}

/// Closes a leaf pane and collapses its parent split, returning `None` if root itself was closed.
pub fn close_pane(node: SplitPaneNode, target_pane_id: &str) -> Option<SplitPaneNode> {
    match node {
        SplitPaneNode::Leaf { id, .. } if id == target_pane_id => None,
        leaf @ SplitPaneNode::Leaf { .. } => Some(leaf),
        SplitPaneNode::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } => {
            let next_first = close_pane(*first, target_pane_id);
            let next_second = close_pane(*second, target_pane_id);
            match (next_first, next_second) {
                (Some(a), Some(b)) => Some(SplitPaneNode::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            }
        }
    }
}

pub fn load_workspace_layout(config_dir: &Path) -> DcResult<WorkspaceLayout> {
    let path = config_dir.join(WORKSPACE_LAYOUT_FILE_NAME);
    match read_json_optional::<WorkspaceLayout>(&path)? {
        Some(layout) => Ok(layout.sanitized()),
        None => Ok(WorkspaceLayout::default()),
    }
}

pub fn save_workspace_layout(
    config_dir: &Path,
    layout: WorkspaceLayout,
) -> DcResult<WorkspaceLayout> {
    let clean = layout.sanitized();
    let path = config_dir.join(WORKSPACE_LAYOUT_FILE_NAME);
    atomic_write_json(&path, &clean)?;
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn persists_and_restores_workspace_layout_atomically() {
        let dir = TempDir::new().expect("temp dir");
        let mut layout = WorkspaceLayout::default();
        layout.left_dock.size_px = 310;
        layout.left_dock.secondary_tool_id = Some("structure".to_string());
        layout.bottom_dock.height_px = 280;
        layout.editor_tree = split_pane(
            layout.editor_tree,
            "pane-main",
            "split-1",
            "pane-2",
            SplitDirection::Horizontal,
        );

        let saved = save_workspace_layout(dir.path(), layout).expect("save layout");
        let reloaded = load_workspace_layout(dir.path()).expect("load layout");
        assert_eq!(reloaded, saved);
        assert_eq!(reloaded.left_dock.size_px, 310);
        assert_eq!(
            reloaded.left_dock.secondary_tool_id.as_deref(),
            Some("structure")
        );
    }

    #[test]
    fn round_trips_session_and_left_tool_slots_sent_by_the_workbench() {
        let dir = TempDir::new().expect("temp dir");
        let json = r#"{
            "leftDock": {
                "open": true,
                "sizePx": 720,
                "primaryToolId": "project",
                "secondaryToolId": "npm",
                "splitRatio": 0.84
            },
            "bottomDock": { "open": false, "heightPx": 850, "activeToolId": "terminal" },
            "pinnedLeftTools": ["project", "npm"],
            "leftToolPlacement": { "npm": "bottom", "docker": "top" },
            "session": {
                "openFiles": ["/work/app/package.json", "/work/app/src/main.ts"],
                "activeFile": "/work/app/src/main.ts",
                "minimapEnabled": false,
                "markdownViewMode": "preview",
                "expandedPaths": ["/work/app", "/work/app/src"]
            }
        }"#;
        let layout: WorkspaceLayout = serde_json::from_str(json).expect("parse layout");

        save_workspace_layout(dir.path(), layout).expect("save layout");
        let reloaded = load_workspace_layout(dir.path()).expect("load layout");

        assert_eq!(reloaded.left_dock.size_px, 720);
        assert_eq!(reloaded.left_dock.secondary_tool_id.as_deref(), Some("npm"));
        assert!((reloaded.left_dock.split_ratio - 0.84).abs() < 1e-6);
        assert_eq!(reloaded.bottom_dock.height_px, 850);
        assert_eq!(
            reloaded.pinned_left_tools,
            Some(vec!["project".to_string(), "npm".to_string()])
        );
        let placement = reloaded.left_tool_placement.expect("placements kept");
        assert_eq!(placement.get("npm"), Some(&SideToolPlacement::Bottom));
        assert_eq!(placement.get("docker"), Some(&SideToolPlacement::Top));
        let session = reloaded.session.expect("session kept");
        assert_eq!(
            session.open_files,
            vec!["/work/app/package.json", "/work/app/src/main.ts"]
        );
        assert_eq!(
            session.active_file.as_deref(),
            Some("/work/app/src/main.ts")
        );
        assert!(!session.minimap_enabled);
        assert_eq!(session.markdown_view_mode, MarkdownViewMode::Preview);
        assert_eq!(session.expanded_paths, vec!["/work/app", "/work/app/src"]);
    }

    #[test]
    fn layout_files_from_older_versions_load_without_a_session() {
        let json = r#"{ "leftDock": { "open": false }, "activePaneId": "pane-main" }"#;
        let layout: WorkspaceLayout = serde_json::from_str(json).expect("parse layout");
        assert!(!layout.left_dock.open);
        assert_eq!(layout.session, None);
        assert_eq!(layout.pinned_left_tools, None);
        let out = serde_json::to_string(&layout).expect("serialize");
        assert!(!out.contains("session"));
    }

    #[test]
    fn round_trips_per_project_sessions_and_omits_empty_map() {
        let dir = TempDir::new().expect("temp dir");
        let mut layout = WorkspaceLayout::default();
        let mut project_sessions = BTreeMap::new();
        project_sessions.insert(
            "/work/mein-haus".to_string(),
            ProjectSession {
                open_files: vec!["/work/mein-haus/package.json".to_string()],
                active_file: Some("/work/mein-haus/package.json".to_string()),
                expanded_paths: vec!["/work/mein-haus".to_string()],
            },
        );
        project_sessions.insert(
            "/work/color-commander".to_string(),
            ProjectSession {
                open_files: vec!["/work/color-commander/README.md".to_string()],
                active_file: Some("/work/color-commander/README.md".to_string()),
                expanded_paths: vec!["/work/color-commander".to_string()],
            },
        );
        layout.session = Some(WorkbenchSession {
            open_files: vec!["/work/mein-haus/package.json".to_string()],
            active_file: Some("/work/mein-haus/package.json".to_string()),
            minimap_enabled: true,
            markdown_view_mode: MarkdownViewMode::Source,
            expanded_paths: vec!["/work/mein-haus".to_string()],
            project_sessions,
        });

        save_workspace_layout(dir.path(), layout).expect("save layout");
        let reloaded = load_workspace_layout(dir.path()).expect("load layout");
        let session = reloaded.session.expect("session persisted");
        assert_eq!(session.project_sessions.len(), 2);
        assert_eq!(
            session
                .project_sessions
                .get("/work/mein-haus")
                .map(|s| s.open_files.as_slice()),
            Some(&["/work/mein-haus/package.json".to_string()][..])
        );
        assert_eq!(
            session
                .project_sessions
                .get("/work/color-commander")
                .and_then(|s| s.active_file.as_deref()),
            Some("/work/color-commander/README.md")
        );

        let empty_session_json =
            serde_json::to_string(&WorkbenchSession::default()).expect("serialize default session");
        assert!(!empty_session_json.contains("projectSessions"));
    }

    #[test]
    fn splits_and_closes_panes_cleanly() {
        let root = WorkspaceLayout::default().editor_tree;
        let split = split_pane(
            root,
            "pane-main",
            "split-1",
            "pane-right",
            SplitDirection::Horizontal,
        );
        assert!(matches!(split, SplitPaneNode::Split { .. }));

        let collapsed = close_pane(split, "pane-right").expect("pane-main remains");
        assert!(matches!(
            collapsed,
            SplitPaneNode::Leaf { ref id, .. } if id == "pane-main"
        ));
    }
}
