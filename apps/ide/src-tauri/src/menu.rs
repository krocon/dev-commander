use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Runtime};

pub const MENU_ACTION_EVENT: &str = "dc://menu-action";

struct MenuSpec<'a> {
    title: &'a str,
    items: &'a [(&'a str, &'a str)],
}

const APP_MENUS: &[MenuSpec<'static>] = &[
    MenuSpec {
        title: "File",
        items: &[
            ("file.new", "New..."),
            ("file.open", "Open..."),
            ("file.attachProject", "Attach Project..."),
            ("file.saveAll", "Save All"),
            ("file.reloadAllFromDisk", "Reload All from Disk"),
            ("file.localHistory", "Local History"),
            ("file.settings", "Settings..."),
        ],
    },
    MenuSpec {
        title: "Edit",
        items: &[
            ("edit.undo", "Undo"),
            ("edit.redo", "Redo"),
            ("edit.find", "Find..."),
            ("edit.replace", "Replace..."),
            ("edit.findInFiles", "Find in Files..."),
            ("edit.replaceInFiles", "Replace in Files..."),
            ("edit.duplicateLine", "Duplicate Line or Selection"),
            ("edit.joinLines", "Join Lines"),
            ("edit.toggleCase", "Toggle Case"),
            ("edit.sortLines", "Sort Lines"),
        ],
    },
    MenuSpec {
        title: "View",
        items: &[
            (
                "view.commandPalette",
                "Search Everywhere / Command Palette...",
            ),
            ("view.toggleProject", "Toggle Project Tool Window"),
            ("view.toggleBottomPanel", "Toggle Bottom Tool Window"),
            ("view.toggleTerminal", "Toggle Terminal"),
            ("view.toggleGit", "Toggle Git"),
            ("view.splitRight", "Split Right"),
            ("view.splitDown", "Split Down"),
        ],
    },
    MenuSpec {
        title: "Navigate",
        items: &[
            ("navigate.goToFile", "Go to File..."),
            ("navigate.goToSymbol", "Go to Symbol..."),
            ("navigate.goToLine", "Go to Line:Column..."),
            ("navigate.recentFiles", "Recent Files..."),
        ],
    },
    MenuSpec {
        title: "Code",
        items: &[
            ("code.generate", "Generate..."),
            ("code.generateWithAi", "Generate Code with AI..."),
            ("code.completion", "Code Completion"),
            ("code.lineComment", "Comment with Line Comment"),
            ("code.blockComment", "Comment with Block Comment"),
            ("code.reformat", "Reformat Code"),
            ("code.optimizeImports", "Optimize Imports"),
            ("code.folding.collapse", "Collapse Fold"),
            ("code.folding.expand", "Expand Fold"),
        ],
    },
    MenuSpec {
        title: "Refactor",
        items: &[
            ("refactor.rename", "Rename..."),
            ("refactor.extractMethod", "Extract Method..."),
        ],
    },
    MenuSpec {
        title: "Build",
        items: &[
            ("build.workspace", "Build Workspace"),
            ("build.check", "Run Full Check"),
        ],
    },
    MenuSpec {
        title: "Run",
        items: &[
            ("run.runSelected", "Run Selected Configuration"),
            ("run.debugSelected", "Debug Selected Configuration"),
        ],
    },
    MenuSpec {
        title: "Tools",
        items: &[
            ("tools.openTerminal", "Open Terminal"),
            ("tools.dockerExplorer", "Docker & Registry Explorer"),
            ("tools.databaseStudio", "Database / SQL Studio"),
        ],
    },
    MenuSpec {
        title: "Git",
        items: &[
            ("git.commit", "Commit..."),
            ("git.push", "Push..."),
            ("git.updateProject", "Update Project"),
            ("git.pull", "Pull..."),
            ("git.fetch", "Fetch"),
            ("git.branches", "Branches..."),
            ("git.newBranch", "New Branch..."),
            ("git.newWorktree", "New Worktree..."),
            ("git.showLog", "Show Git Log"),
            ("git.vcsOperationsPopup", "VCS Operations..."),
        ],
    },
    MenuSpec {
        title: "Window",
        items: &[("window.resetLayout", "Restore Default Layout")],
    },
    MenuSpec {
        title: "Help",
        items: &[("help.about", "About Dev Commander")],
    },
];

pub fn build_native_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let mut root = MenuBuilder::new(app);
    for spec in APP_MENUS {
        let mut submenu = SubmenuBuilder::new(app, spec.title);
        for (action_id, label) in spec.items {
            let item = MenuItemBuilder::with_id(*action_id, *label).build(app)?;
            submenu = submenu.item(&item);
        }
        let built = submenu.build()?;
        root = root.item(&built);
    }
    root.build()
}

pub fn emit_menu_action<R: Runtime>(app: &AppHandle<R>, action_id: &str) {
    let _ = app.emit(MENU_ACTION_EVENT, action_id);
}
