pub mod app_info;
pub mod bookmarks;
pub mod error;
pub mod fs;
pub mod fs_ops;
pub mod keymap;
pub mod layout;
pub mod local_history;
pub mod packages;
pub mod search;
pub mod settings;
pub mod theme;
pub mod workspace;

pub use app_info::{AppInfo, current_app_info};
pub use bookmarks::{BOOKMARKS_FILE_NAME, BookmarkEntry, BookmarkStore};
pub use error::{DcError, DcErrorCode, DcResult};
pub use fs::{
    DirEntry, FilePreview, atomic_write_bytes, atomic_write_json, default_config_dir,
    read_directory, read_json_optional, read_text_preview,
};
pub use fs_ops::{
    DeleteResult, FileKind, FsChangeEvent, FsChangeKind, ProjectTreeNode, WorkspaceWatcher,
    classify_file_kind, copy_entry, copy_path_reference, create_directory, create_file,
    delete_entry, move_entry, read_directory_tree_node, rename_entry,
};
pub use keymap::{
    ConflictKind, KeyBindingEntry, KeymapConfig, KeymapConflict, KeymapProfileId,
    detect_keymap_conflicts, load_keymap_config, normalize_chord, save_keymap_config,
};
pub use layout::{
    BottomDockState, SideDockState, SplitDirection, SplitPaneNode, WorkspaceLayout, close_pane,
    load_workspace_layout, save_workspace_layout, split_pane,
};
pub use local_history::{HistoryAction, HistorySnapshot, LocalHistoryStore};
pub use packages::{
    FrameworkGeneratorKind, FrameworkKind, GeneratedFile, PackageManagerKind, PackageScript,
    RUN_CONFIGS_FILE_NAME, RunConfigKind, RunConfiguration, WorkspacePackageInfo,
    WorkspacePackagesReport, detect_package_manager, extract_script_line_numbers,
    find_linked_files, generate_framework_files, load_run_configurations, save_run_configurations,
    scan_workspace_packages, write_generated_files,
};
pub use search::{
    ReplacePreviewItem, ReplaceSummary, SearchScope, WorkspaceFileEntry, WorkspaceSearchHit,
    WorkspaceSearchOptions, WorkspaceSearchStats, list_workspace_files, preview_replace_in_files,
    replace_in_files, search_workspace,
};
pub use settings::{AppearanceSettings, load_appearance_settings, save_appearance_settings};
pub use theme::{
    ThemeDescriptor, ThemeMode, builtin_themes, contrast_ratio, find_theme, parse_hex_color,
    relative_luminance,
};
pub use workspace::{
    DirectoryMark, MAX_RECENT_PROJECTS, ProjectMetadata, WORKSPACE_FILE_NAME, WorkspaceState,
    attach_project, close_all_projects, close_other_projects, close_project, derive_accent_color,
    derive_monogram, derive_project_id, load_workspace_state, mark_directory, open_project,
    rename_project, save_workspace_state,
};
