use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Runtime};

pub const MENU_ACTION_EVENT: &str = "dc://menu-action";

struct MenuItemSpec {
    action_id: &'static str,
    label: &'static str,
    accelerator: Option<&'static str>,
}

struct MenuSpec {
    title: &'static str,
    include_native_edit_clipboard: bool,
    items: &'static [MenuItemSpec],
}

const fn item(
    action_id: &'static str,
    label: &'static str,
    accelerator: Option<&'static str>,
) -> MenuItemSpec {
    MenuItemSpec {
        action_id,
        label,
        accelerator,
    }
}

const APP_MENUS: &[MenuSpec] = &[
    MenuSpec {
        title: "File",
        include_native_edit_clipboard: false,
        items: &[
            item("file.new", "New...", Some("CmdOrCtrl+N")),
            item("file.open", "Open...", Some("CmdOrCtrl+O")),
            item("file.attachProject", "Attach Project...", None),
            item("file.saveAll", "Save All", Some("CmdOrCtrl+S")),
            item("file.saveAs", "Save As...", Some("CmdOrCtrl+Shift+S")),
            item(
                "file.reloadAllFromDisk",
                "Reload All from Disk",
                Some("CmdOrCtrl+Alt+Y"),
            ),
            item("file.closeProject", "Close Project", None),
            item("file.closeOtherProjects", "Close Other Projects", None),
            item("file.closeAllProjects", "Close All Projects", None),
            item("file.renameProject", "Rename Project...", None),
            item("file.localHistory", "Local History", None),
            item("file.settings", "Settings...", Some("CmdOrCtrl+,")),
        ],
    },
    MenuSpec {
        title: "Edit",
        include_native_edit_clipboard: true,
        items: &[
            item("edit.undo", "Undo", Some("CmdOrCtrl+Z")),
            item("edit.redo", "Redo", Some("CmdOrCtrl+Shift+Z")),
            item("edit.find", "Find...", Some("CmdOrCtrl+F")),
            item("edit.replace", "Replace...", Some("CmdOrCtrl+R")),
            item(
                "edit.findInFiles",
                "Find in Files...",
                Some("CmdOrCtrl+Shift+F"),
            ),
            item(
                "edit.replaceInFiles",
                "Replace in Files...",
                Some("CmdOrCtrl+Shift+R"),
            ),
            item(
                "edit.duplicateLine",
                "Duplicate Line or Selection",
                Some("CmdOrCtrl+D"),
            ),
            item("edit.joinLines", "Join Lines", Some("Ctrl+Shift+J")),
            item("edit.toggleCase", "Toggle Case", Some("CmdOrCtrl+Shift+U")),
            item("edit.sortLines", "Sort Lines", None),
        ],
    },
    MenuSpec {
        title: "View",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "view.commandPalette",
                "Search Everywhere / Command Palette...",
                Some("CmdOrCtrl+Shift+P"),
            ),
            item(
                "view.toggleProject",
                "Toggle Project Tool Window",
                Some("CmdOrCtrl+1"),
            ),
            item(
                "view.toggleBottomPanel",
                "Toggle Bottom Tool Window",
                Some("Shift+Escape"),
            ),
            item("view.toggleTerminal", "Toggle Terminal", Some("Alt+F12")),
            item("view.toggleGit", "Toggle Git", Some("CmdOrCtrl+9")),
            item("view.splitRight", "Split Right", Some("CmdOrCtrl+\\")),
            item("view.splitDown", "Split Down", None),
        ],
    },
    MenuSpec {
        title: "Navigate",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "navigate.goToFile",
                "Go to File...",
                Some("CmdOrCtrl+Shift+O"),
            ),
            item(
                "navigate.goToSymbol",
                "Go to Symbol...",
                Some("CmdOrCtrl+Alt+O"),
            ),
            item(
                "navigate.goToLine",
                "Go to Line:Column...",
                Some("CmdOrCtrl+L"),
            ),
            item(
                "navigate.recentFiles",
                "Recent Files...",
                Some("CmdOrCtrl+E"),
            ),
        ],
    },
    MenuSpec {
        title: "Code",
        include_native_edit_clipboard: false,
        items: &[
            item("code.generate", "Generate...", Some("Ctrl+Enter")),
            item("code.generateWithAi", "Generate Code with AI...", None),
            item("code.completion", "Code Completion", Some("Ctrl+Space")),
            item(
                "code.smartCompletion",
                "Code Completion: Type-Matching",
                Some("Ctrl+Shift+Space"),
            ),
            item(
                "code.completeStatement",
                "Complete Current Statement",
                Some("CmdOrCtrl+Shift+Enter"),
            ),
            item("code.hippieCompletion", "Cyclic Expand Word", Some("Alt+/")),
            item(
                "code.hippieCompletionBackward",
                "Cyclic Expand Word (Backward)",
                Some("Alt+Shift+/"),
            ),
            item(
                "code.lineComment",
                "Comment with Line Comment",
                Some("CmdOrCtrl+/"),
            ),
            item(
                "code.blockComment",
                "Comment with Block Comment",
                Some("CmdOrCtrl+Alt+/"),
            ),
            item("code.reformat", "Reformat Code", Some("CmdOrCtrl+Alt+L")),
            item(
                "code.optimizeImports",
                "Optimize Imports",
                Some("Ctrl+Alt+O"),
            ),
            item(
                "code.folding.collapse",
                "Collapse Fold",
                Some("CmdOrCtrl+Alt+["),
            ),
            item(
                "code.folding.expand",
                "Expand Fold",
                Some("CmdOrCtrl+Alt+]"),
            ),
        ],
    },
    MenuSpec {
        title: "Refactor",
        include_native_edit_clipboard: false,
        items: &[
            item("refactor.rename", "Rename...", Some("Shift+F6")),
            item(
                "refactor.extractMethod",
                "Extract Method...",
                Some("CmdOrCtrl+Alt+M"),
            ),
        ],
    },
    MenuSpec {
        title: "Build",
        include_native_edit_clipboard: false,
        items: &[
            item("build.workspace", "Build Workspace", Some("CmdOrCtrl+F9")),
            item("build.check", "Run Full Check", None),
        ],
    },
    MenuSpec {
        title: "Run",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "run.runSelected",
                "Run Selected Configuration",
                Some("Ctrl+R"),
            ),
            item(
                "run.debugSelected",
                "Debug Selected Configuration",
                Some("Ctrl+D"),
            ),
        ],
    },
    MenuSpec {
        title: "Tools",
        include_native_edit_clipboard: false,
        items: &[
            item("tools.openTerminal", "Open Terminal", None),
            item("tools.dockerExplorer", "Docker & Registry Explorer", None),
            item("tools.databaseStudio", "Database / SQL Studio", None),
        ],
    },
    MenuSpec {
        title: "Git",
        include_native_edit_clipboard: false,
        items: &[
            item("git.commit", "Commit...", Some("CmdOrCtrl+K")),
            item("git.push", "Push...", Some("CmdOrCtrl+Shift+K")),
            item("git.updateProject", "Update Project", Some("CmdOrCtrl+T")),
            item("git.pull", "Pull...", None),
            item("git.fetch", "Fetch", None),
            item("git.branches", "Branches...", None),
            item("git.newBranch", "New Branch...", Some("CmdOrCtrl+Alt+N")),
            item("git.newWorktree", "New Worktree...", None),
            item("git.showLog", "Show Git Log", None),
            item(
                "git.vcsOperationsPopup",
                "VCS Operations...",
                Some("Ctrl+V"),
            ),
        ],
    },
    MenuSpec {
        title: "Window",
        include_native_edit_clipboard: false,
        items: &[item("window.resetLayout", "Restore Default Layout", None)],
    },
    MenuSpec {
        title: "Help",
        include_native_edit_clipboard: false,
        items: &[item("help.about", "About Dev Commander", None)],
    },
];

pub fn build_native_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let mut root = MenuBuilder::new(app);

    #[cfg(target_os = "macos")]
    {
        let settings_item = MenuItemBuilder::with_id("file.settings", "Settings...")
            .accelerator("Cmd+,")
            .build(app)?;
        let app_submenu = SubmenuBuilder::new(app, "Dev Commander")
            .item(&PredefinedMenuItem::about(
                app,
                Some("About Dev Commander"),
                None,
            )?)
            .separator()
            .item(&settings_item)
            .separator()
            .item(&PredefinedMenuItem::services(app, Some("Services"))?)
            .separator()
            .item(&PredefinedMenuItem::hide(app, Some("Hide Dev Commander"))?)
            .item(&PredefinedMenuItem::hide_others(app, Some("Hide Others"))?)
            .item(&PredefinedMenuItem::show_all(app, Some("Show All"))?)
            .separator()
            .item(&PredefinedMenuItem::quit(app, Some("Quit Dev Commander"))?)
            .build()?;
        root = root.item(&app_submenu);
    }

    for spec in APP_MENUS {
        let mut submenu = SubmenuBuilder::new(app, spec.title);
        if spec.include_native_edit_clipboard {
            submenu = submenu
                .item(&PredefinedMenuItem::cut(app, Some("Cut"))?)
                .item(&PredefinedMenuItem::copy(app, Some("Copy"))?)
                .item(&PredefinedMenuItem::paste(app, Some("Paste"))?)
                .item(&PredefinedMenuItem::select_all(app, Some("Select All"))?)
                .separator();
        }
        for entry in spec.items {
            let mut builder = MenuItemBuilder::with_id(entry.action_id, entry.label);
            if let Some(accel) = entry.accelerator {
                builder = builder.accelerator(accel);
            }
            let built_item = builder.build(app)?;
            submenu = submenu.item(&built_item);
        }
        let built = submenu.build()?;
        root = root.item(&built);
    }

    root.build()
}

pub fn emit_menu_action<R: Runtime>(app: &AppHandle<R>, action_id: &str) {
    let _ = app.emit(MENU_ACTION_EVENT, action_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_native_menu_action_ids_and_accelerators_are_unique() {
        let mut ids = HashSet::new();
        let mut accels = HashSet::new();
        let mut total_items = 0usize;

        for spec in APP_MENUS {
            for entry in spec.items {
                total_items += 1;
                assert!(
                    ids.insert(entry.action_id),
                    "Duplicate native menu action_id: {}",
                    entry.action_id
                );
                if let Some(accel) = entry.accelerator {
                    assert!(
                        accels.insert(accel),
                        "Duplicate native menu accelerator: {accel} on {}",
                        entry.action_id
                    );
                }
            }
        }

        assert_eq!(total_items, 67);
        assert!(ids.contains("code.smartCompletion"));
        assert!(ids.contains("code.completeStatement"));
        assert!(ids.contains("code.hippieCompletion"));
        assert!(ids.contains("code.hippieCompletionBackward"));
        assert!(ids.contains("file.closeProject"));
        assert!(ids.contains("file.closeOtherProjects"));
        assert!(ids.contains("file.closeAllProjects"));
        assert!(ids.contains("file.saveAs"));
        assert!(ids.contains("file.renameProject"));
        assert!(accels.contains("CmdOrCtrl+K"));
        assert!(accels.contains("CmdOrCtrl+Alt+O"));
        assert!(accels.contains("CmdOrCtrl+Alt+L"));
        assert!(accels.contains("Alt+F12"));
    }
}
