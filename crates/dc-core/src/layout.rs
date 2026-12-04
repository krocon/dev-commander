use crate::error::DcResult;
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const WORKSPACE_LAYOUT_FILE_NAME: &str = "workspace_layout.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceLayout {
    pub left_dock: SideDockState,
    pub right_dock: SideDockState,
    pub bottom_dock: BottomDockState,
    pub editor_tree: SplitPaneNode,
    pub active_pane_id: String,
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
        }
    }
}

impl WorkspaceLayout {
    pub fn sanitized(mut self) -> Self {
        self.left_dock.size_px = self.left_dock.size_px.clamp(160, 640);
        self.left_dock.split_ratio = self.left_dock.split_ratio.clamp(0.2, 0.8);
        self.right_dock.size_px = self.right_dock.size_px.clamp(160, 640);
        self.right_dock.split_ratio = self.right_dock.split_ratio.clamp(0.2, 0.8);
        self.bottom_dock.height_px = self.bottom_dock.height_px.clamp(120, 600);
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
