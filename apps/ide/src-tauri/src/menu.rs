use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime};

pub const MENU_ACTION_EVENT: &str = "dc://menu-action";

/// Supported native OS menu bar locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuLocale {
    En,
    De,
    Fr,
    Es,
    Pl,
    Ru,
}

impl MenuLocale {
    pub fn from_tag(tag: &str) -> Self {
        match dc_core::normalize_locale_tag(tag) {
            "de" => Self::De,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "pl" => Self::Pl,
            "ru" => Self::Ru,
            _ => Self::En,
        }
    }
}

struct MenuItemSpec {
    action_id: &'static str,
    label_en: &'static str,
    label_de: &'static str,
    accelerator: Option<&'static str>,
}

impl MenuItemSpec {
    fn label(&self, locale: MenuLocale) -> &'static str {
        match locale {
            MenuLocale::En => self.label_en,
            MenuLocale::De => self.label_de,
            other => crate::menu_i18n::item_label(self.action_id, self.label_en, other),
        }
    }
}

struct MenuSpec {
    title_en: &'static str,
    title_de: &'static str,
    include_native_edit_clipboard: bool,
    items: &'static [MenuItemSpec],
}

impl MenuSpec {
    fn title(&self, locale: MenuLocale) -> &'static str {
        match locale {
            MenuLocale::En => self.title_en,
            MenuLocale::De => self.title_de,
            other => crate::menu_i18n::menu_title(self.title_en, other),
        }
    }
}

const fn item(
    action_id: &'static str,
    label_en: &'static str,
    label_de: &'static str,
    accelerator: Option<&'static str>,
) -> MenuItemSpec {
    MenuItemSpec {
        action_id,
        label_en,
        label_de,
        accelerator,
    }
}

const APP_MENUS: &[MenuSpec] = &[
    MenuSpec {
        title_en: "File",
        title_de: "Datei",
        include_native_edit_clipboard: false,
        items: &[
            item("file.new", "New...", "Neu...", Some("CmdOrCtrl+N")),
            item("file.open", "Open...", "Öffnen...", Some("CmdOrCtrl+O")),
            item(
                "file.attachProject",
                "Attach Project...",
                "Projekt anhängen...",
                None,
            ),
            item(
                "file.saveAll",
                "Save All",
                "Alle speichern",
                Some("CmdOrCtrl+S"),
            ),
            item(
                "file.saveAs",
                "Save As...",
                "Speichern unter...",
                Some("CmdOrCtrl+Shift+S"),
            ),
            item(
                "file.reloadAllFromDisk",
                "Reload All from Disk",
                "Alle von Festplatte neu laden",
                Some("CmdOrCtrl+Alt+Y"),
            ),
            item(
                "file.closeProject",
                "Close Project",
                "Projekt schließen",
                None,
            ),
            item(
                "file.closeOtherProjects",
                "Close Other Projects",
                "Andere Projekte schließen",
                None,
            ),
            item(
                "file.closeAllProjects",
                "Close All Projects",
                "Alle Projekte schließen",
                None,
            ),
            item(
                "file.renameProject",
                "Rename Project...",
                "Projekt umbenennen...",
                None,
            ),
            item(
                "file.localHistory",
                "Local History",
                "Lokaler Verlauf",
                None,
            ),
            item(
                "file.settingsSync",
                "Settings Sync & Profiles...",
                "Einstellungs-Sync & Profile...",
                None,
            ),
            item(
                "file.settings",
                "Settings...",
                "Einstellungen...",
                Some("CmdOrCtrl+,"),
            ),
        ],
    },
    MenuSpec {
        title_en: "Edit",
        title_de: "Bearbeiten",
        include_native_edit_clipboard: true,
        items: &[
            item("edit.undo", "Undo", "Rückgängig", Some("CmdOrCtrl+Z")),
            item(
                "edit.redo",
                "Redo",
                "Wiederholen",
                Some("CmdOrCtrl+Shift+Z"),
            ),
            item("edit.find", "Find...", "Suchen...", Some("CmdOrCtrl+F")),
            item(
                "edit.replace",
                "Replace...",
                "Ersetzen...",
                Some("CmdOrCtrl+R"),
            ),
            item(
                "edit.findInFiles",
                "Find in Files...",
                "In Dateien suchen...",
                Some("CmdOrCtrl+Shift+F"),
            ),
            item(
                "edit.replaceInFiles",
                "Replace in Files...",
                "In Dateien ersetzen...",
                Some("CmdOrCtrl+Shift+R"),
            ),
            item(
                "edit.duplicateLine",
                "Duplicate Line or Selection",
                "Zeile oder Auswahl duplizieren",
                Some("CmdOrCtrl+D"),
            ),
            item(
                "edit.joinLines",
                "Join Lines",
                "Zeilen zusammenführen",
                Some("Ctrl+Shift+J"),
            ),
            item(
                "edit.toggleCase",
                "Toggle Case",
                "Groß-/Kleinschreibung wechseln",
                Some("CmdOrCtrl+Shift+U"),
            ),
            item("edit.sortLines", "Sort Lines", "Zeilen sortieren", None),
            item(
                "edit.bookmarks",
                "Toggle Bookmark",
                "Lesezeichen umschalten",
                None,
            ),
            item(
                "edit.toggleBookmarkWithMnemonic",
                "Toggle Bookmark with Mnemonic...",
                "Lesezeichen mit Merkzeichen umschalten...",
                None,
            ),
        ],
    },
    MenuSpec {
        title_en: "View",
        title_de: "Ansicht",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "view.commandPalette",
                "Search Everywhere / Command Palette...",
                "Überall suchen / Befehlspalette...",
                Some("CmdOrCtrl+Shift+P"),
            ),
            item(
                "view.toggleProject",
                "Toggle Project Tool Window",
                "Projekt-Werkzeugfenster umschalten",
                Some("CmdOrCtrl+1"),
            ),
            item(
                "view.toggleBottomPanel",
                "Toggle Bottom Tool Window",
                "Unteres Werkzeugfenster umschalten",
                Some("Shift+Escape"),
            ),
            item(
                "view.toggleTerminal",
                "Toggle Terminal",
                "Terminal umschalten",
                Some("Alt+F12"),
            ),
            item(
                "view.toggleGit",
                "Toggle Git",
                "Git umschalten",
                Some("CmdOrCtrl+9"),
            ),
            item(
                "view.splitRight",
                "Split Right",
                "Nach rechts teilen",
                Some("CmdOrCtrl+\\"),
            ),
            item("view.splitDown", "Split Down", "Nach unten teilen", None),
            item(
                "editor.compareWithClipboard",
                "Compare with Clipboard",
                "Mit Zwischenablage vergleichen",
                None,
            ),
            item(
                "view.themeStudio",
                "Live Color Editor...",
                "Live-Farbeditor...",
                None,
            ),
        ],
    },
    MenuSpec {
        title_en: "Navigate",
        title_de: "Navigieren",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "navigate.goToFile",
                "Go to File...",
                "Gehe zu Datei...",
                Some("CmdOrCtrl+Shift+O"),
            ),
            item(
                "navigate.goToSymbol",
                "Go to Symbol...",
                "Gehe zu Symbol...",
                Some("CmdOrCtrl+Alt+O"),
            ),
            item(
                "navigate.goToLine",
                "Go to Line:Column...",
                "Gehe zu Zeile:Spalte...",
                Some("CmdOrCtrl+L"),
            ),
            item(
                "navigate.recentFiles",
                "Recent Files...",
                "Zuletzt geöffnete Dateien...",
                Some("CmdOrCtrl+E"),
            ),
            item(
                "navigate.showBookmarks",
                "Show Bookmarks...",
                "Lesezeichen anzeigen...",
                None,
            ),
        ],
    },
    MenuSpec {
        title_en: "Code",
        title_de: "Quelltext",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "code.generate",
                "Generate...",
                "Generieren...",
                Some("Ctrl+Enter"),
            ),
            item(
                "code.generateWithAi",
                "Generate Code with AI...",
                "Code mit KI generieren...",
                None,
            ),
            item(
                "code.completion",
                "Code Completion",
                "Code-Vervollständigung",
                Some("Ctrl+Space"),
            ),
            item(
                "code.smartCompletion",
                "Code Completion: Type-Matching",
                "Code-Vervollständigung: Typ-Passend",
                Some("Ctrl+Shift+Space"),
            ),
            item(
                "code.completeStatement",
                "Complete Current Statement",
                "Aktuelle Anweisung vervollständigen",
                Some("CmdOrCtrl+Shift+Enter"),
            ),
            item(
                "code.hippieCompletion",
                "Cyclic Expand Word",
                "Wort zyklisch vervollständigen",
                Some("Alt+/"),
            ),
            item(
                "code.hippieCompletionBackward",
                "Cyclic Expand Word (Backward)",
                "Wort zyklisch vervollständigen (Rückwärts)",
                Some("Alt+Shift+/"),
            ),
            item(
                "code.lineComment",
                "Comment with Line Comment",
                "Mit Zeilenkommentar auskommentieren",
                Some("CmdOrCtrl+/"),
            ),
            item(
                "code.blockComment",
                "Comment with Block Comment",
                "Mit Blockkommentar auskommentieren",
                Some("CmdOrCtrl+Alt+/"),
            ),
            item(
                "code.reformat",
                "Reformat Code",
                "Code neu formatieren",
                Some("CmdOrCtrl+Alt+L"),
            ),
            item(
                "code.optimizeImports",
                "Optimize Imports",
                "Importe optimieren",
                Some("Ctrl+Alt+O"),
            ),
            item(
                "code.folding.collapse",
                "Collapse Fold",
                "Codeblock einklappen",
                Some("CmdOrCtrl+Alt+["),
            ),
            item(
                "code.folding.expand",
                "Expand Fold",
                "Codeblock ausklappen",
                Some("CmdOrCtrl+Alt+]"),
            ),
        ],
    },
    MenuSpec {
        title_en: "Refactor",
        title_de: "Refaktorisieren",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "refactor.rename",
                "Rename...",
                "Umbenennen...",
                Some("Shift+F6"),
            ),
            item(
                "refactor.extractMethod",
                "Extract Method...",
                "Methode extrahieren...",
                Some("CmdOrCtrl+Alt+M"),
            ),
        ],
    },
    MenuSpec {
        title_en: "Build",
        title_de: "Erstellen",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "build.workspace",
                "Build Workspace",
                "Workspace erstellen",
                Some("CmdOrCtrl+F9"),
            ),
            item(
                "build.check",
                "Run Full Check",
                "Vollständige Prüfung ausführen",
                None,
            ),
        ],
    },
    MenuSpec {
        title_en: "Run",
        title_de: "Ausführen",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "run.runSelected",
                "Run Selected Configuration",
                "Ausgewählte Konfiguration ausführen",
                Some("Ctrl+R"),
            ),
            item(
                "run.debugSelected",
                "Debug Selected Configuration",
                "Ausgewählte Konfiguration debuggen",
                Some("Ctrl+D"),
            ),
        ],
    },
    MenuSpec {
        title_en: "Tools",
        title_de: "Werkzeuge",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "tools.openTerminal",
                "Open Terminal",
                "Terminal öffnen",
                None,
            ),
            item(
                "tools.dockerExplorer",
                "Docker & Registry Explorer",
                "Docker- & Registry-Explorer",
                None,
            ),
            item(
                "tools.databaseStudio",
                "Database / SQL Studio",
                "Datenbank- / SQL-Studio",
                None,
            ),
        ],
    },
    MenuSpec {
        title_en: "Git",
        title_de: "Git",
        include_native_edit_clipboard: false,
        items: &[
            item("git.commit", "Commit...", "Commit...", Some("CmdOrCtrl+K")),
            item("git.add", "Add", "Hinzufügen", None),
            item("git.push", "Push...", "Push...", Some("CmdOrCtrl+Shift+K")),
            item(
                "git.updateProject",
                "Update Project...",
                "Projekt aktualisieren...",
                Some("CmdOrCtrl+T"),
            ),
            item("git.pull", "Pull...", "Pull...", None),
            item("git.fetch", "Fetch", "Abrufen (Fetch)", None),
            // Prompt 033: the file and revision commands of the `Git >` context menu.
            item("git.showDiff", "Show Diff", "Diff anzeigen", None),
            item(
                "git.compareWithRevision",
                "Compare with Revision...",
                "Mit Revision vergleichen...",
                None,
            ),
            item(
                "git.compareWithBranchOrTag",
                "Compare with Branch or Tag...",
                "Mit Branch oder Tag vergleichen...",
                None,
            ),
            item(
                "git.showCurrentRevision",
                "Show Current Revision",
                "Aktuelle Revision anzeigen",
                None,
            ),
            item(
                "git.rollback",
                "Rollback...",
                "Änderungen verwerfen...",
                None,
            ),
            item("git.branches", "Branches...", "Branches...", None),
            item(
                "git.newBranch",
                "New Branch...",
                "Neuer Branch...",
                Some("CmdOrCtrl+Alt+N"),
            ),
            item(
                "git.newWorktree",
                "New Worktree...",
                "Neuer Worktree...",
                None,
            ),
            item(
                "git.stash",
                "Stash Changes...",
                "Änderungen zurückstellen (Stash)...",
                None,
            ),
            item(
                "git.unstash",
                "Unstash Changes...",
                "Zurückgestellte Änderungen holen (Unstash)...",
                None,
            ),
            item(
                "git.manageRemotes",
                "Manage Remotes...",
                "Remotes verwalten...",
                None,
            ),
            item("git.clone", "Clone...", "Klonen...", None),
            item(
                "git.showLog",
                "Show Git Log",
                "Git-Protokoll anzeigen",
                None,
            ),
            item(
                "git.vcsOperationsPopup",
                "VCS Operations...",
                "VCS-Aktionen...",
                Some("Ctrl+V"),
            ),
        ],
    },
    MenuSpec {
        title_en: "Window",
        title_de: "Fenster",
        include_native_edit_clipboard: false,
        items: &[item(
            "window.resetLayout",
            "Restore Default Layout",
            "Standardlayout wiederherstellen",
            None,
        )],
    },
    MenuSpec {
        title_en: "Help",
        title_de: "Hilfe",
        include_native_edit_clipboard: false,
        items: &[
            item(
                "help.findAction",
                "Find Action...",
                "Aktion suchen...",
                Some("CmdOrCtrl+Shift+A"),
            ),
            item(
                "help.onboarding",
                "Setup Wizard & Editor Import...",
                "Einrichtungsassistent & Editor-Import...",
                None,
            ),
            item(
                "help.about",
                "About Dev Commander",
                "Über Dev Commander",
                None,
            ),
        ],
    },
];

pub fn build_native_menu_for_locale<R: Runtime>(
    app: &AppHandle<R>,
    locale: MenuLocale,
) -> tauri::Result<Menu<R>> {
    let mut root = MenuBuilder::new(app);

    #[cfg(target_os = "macos")]
    {
        let (
            about_lbl,
            settings_lbl,
            services_lbl,
            hide_lbl,
            hide_others_lbl,
            show_all_lbl,
            quit_lbl,
        ) = crate::menu_i18n::macos_app_menu_labels(locale);
        let settings_item = MenuItemBuilder::with_id("file.settings", settings_lbl)
            .accelerator("Cmd+,")
            .build(app)?;
        // not the predefined entry: that one ends the process without asking anybody
        let quit_item = MenuItemBuilder::with_id(crate::quit::QUIT_ACTION, quit_lbl)
            .accelerator("Cmd+Q")
            .build(app)?;
        let app_submenu = SubmenuBuilder::new(app, "Dev Commander")
            .item(&PredefinedMenuItem::about(app, Some(about_lbl), None)?)
            .separator()
            .item(&settings_item)
            .separator()
            .item(&PredefinedMenuItem::services(app, Some(services_lbl))?)
            .separator()
            .item(&PredefinedMenuItem::hide(app, Some(hide_lbl))?)
            .item(&PredefinedMenuItem::hide_others(
                app,
                Some(hide_others_lbl),
            )?)
            .item(&PredefinedMenuItem::show_all(app, Some(show_all_lbl))?)
            .separator()
            .item(&quit_item)
            .build()?;
        root = root.item(&app_submenu);
    }

    let (cut_lbl, copy_lbl, paste_lbl, select_all_lbl) =
        crate::menu_i18n::edit_clipboard_labels(locale);

    for spec in APP_MENUS {
        let mut submenu = SubmenuBuilder::new(app, spec.title(locale));
        if spec.include_native_edit_clipboard {
            submenu = submenu
                .item(&PredefinedMenuItem::cut(app, Some(cut_lbl))?)
                .item(&PredefinedMenuItem::copy(app, Some(copy_lbl))?)
                .item(&PredefinedMenuItem::paste(app, Some(paste_lbl))?)
                .item(&PredefinedMenuItem::select_all(app, Some(select_all_lbl))?)
                .separator();
        }
        for entry in spec.items {
            let mut builder = MenuItemBuilder::with_id(entry.action_id, entry.label(locale));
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

/// Native menu actions that must run in exactly one window: `Compare with Clipboard` reads the
/// system clipboard, so a detached editor window and the main window must not both run it.
const FOCUSED_WINDOW_ONLY_ACTIONS: [&str; 1] = ["editor.compareWithClipboard"];

/// Actions that only the main window can carry out: a detached editor may not open the color editor.
const MAIN_WINDOW_ONLY_ACTIONS: [&str; 2] = ["view.themeStudio", "view.themeStudioPick"];

/// Window that receives a focused-window-only action: the focused webview window, otherwise the
/// main window (a menu click on macOS can arrive while no window reports focus).
fn focused_window_label(focused: Option<String>) -> String {
    focused.unwrap_or_else(|| crate::webview_windows::MAIN_WINDOW_LABEL.to_string())
}

/// While the live color editor has the focus, the menu bar (it belongs to the whole app on
/// macOS) must not run actions in the main window.
fn menu_action_passes(studio_focused: bool) -> bool {
    !studio_focused
}

pub fn emit_menu_action<R: Runtime>(app: &AppHandle<R>, action_id: &str) {
    if action_id == crate::quit::QUIT_ACTION {
        crate::quit::request_quit(app);
        return;
    }
    let studio = app.state::<crate::theme_studio_commands::ThemeStudioState>();
    if !menu_action_passes(studio.hub.studio_focused()) {
        return;
    }
    if FOCUSED_WINDOW_ONLY_ACTIONS.contains(&action_id) {
        let focused = app
            .webview_windows()
            .into_iter()
            .find(|(_, window)| window.is_focused().unwrap_or(false))
            .map(|(label, _)| label);
        let _ = app.emit_to(focused_window_label(focused), MENU_ACTION_EVENT, action_id);
        return;
    }
    if MAIN_WINDOW_ONLY_ACTIONS.contains(&action_id) {
        let _ = app.emit_to(
            crate::webview_windows::MAIN_WINDOW_LABEL,
            MENU_ACTION_EVENT,
            action_id,
        );
        return;
    }
    // The other entries keep their existing behaviour (sent to every window).
    let _ = app.emit(MENU_ACTION_EVENT, action_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_native_menu_action_ids_and_accelerators_are_unique_and_localized_en_de() {
        let mut ids = HashSet::new();
        let mut accels = HashSet::new();
        let mut total_items = 0usize;
        let mut translated_titles = 0usize;
        let mut translated_items = 0usize;

        for spec in APP_MENUS {
            assert!(!spec.title(MenuLocale::En).trim().is_empty());
            assert!(!spec.title(MenuLocale::De).trim().is_empty());
            if spec.title(MenuLocale::En) != spec.title(MenuLocale::De) {
                translated_titles += 1;
            }
            for entry in spec.items {
                total_items += 1;
                assert!(
                    !entry.label(MenuLocale::En).trim().is_empty(),
                    "Empty EN label for {}",
                    entry.action_id
                );
                assert!(
                    !entry.label(MenuLocale::De).trim().is_empty(),
                    "Empty DE label for {}",
                    entry.action_id
                );
                if entry.label(MenuLocale::En) != entry.label(MenuLocale::De) {
                    translated_items += 1;
                }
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

        assert_eq!(total_items, 85);
        assert!(translated_titles >= 11, "expected German top-level menus");
        assert!(
            translated_items >= 60,
            "expected German menu item translations"
        );
        assert!(ids.contains("file.settingsSync"));
        assert!(ids.contains("help.findAction"));
        assert!(ids.contains("help.onboarding"));
        assert!(ids.contains("edit.bookmarks"));
        assert!(ids.contains("edit.toggleBookmarkWithMnemonic"));
        assert!(ids.contains("navigate.showBookmarks"));
        assert!(ids.contains("code.smartCompletion"));
        assert!(ids.contains("code.completeStatement"));
        assert!(ids.contains("file.saveAs"));
        assert!(accels.contains("CmdOrCtrl+Shift+A"));
        assert!(accels.contains("CmdOrCtrl+K"));
        assert!(accels.contains("Alt+F12"));
        assert_eq!(MenuLocale::from_tag("de_DE.UTF-8"), MenuLocale::De);
        assert_eq!(MenuLocale::from_tag("fr_FR.UTF-8"), MenuLocale::Fr);
        assert_eq!(MenuLocale::from_tag("es-ES"), MenuLocale::Es);
        assert_eq!(MenuLocale::from_tag("pl_PL.UTF-8"), MenuLocale::Pl);
        assert_eq!(MenuLocale::from_tag("ru_RU.UTF-8"), MenuLocale::Ru);
        assert_eq!(MenuLocale::from_tag("en-US"), MenuLocale::En);
        assert_eq!(APP_MENUS[0].title(MenuLocale::De), "Datei");
        assert_eq!(APP_MENUS[1].title(MenuLocale::De), "Bearbeiten");
        assert_eq!(APP_MENUS[11].title(MenuLocale::De), "Hilfe");

        for locale in [
            MenuLocale::Fr,
            MenuLocale::Es,
            MenuLocale::Pl,
            MenuLocale::Ru,
        ] {
            let mut loc_titles = 0usize;
            let mut loc_items = 0usize;
            for spec in APP_MENUS {
                let t = spec.title(locale);
                assert!(!t.trim().is_empty(), "Empty menu title for {locale:?}");
                if t != spec.title(MenuLocale::En) {
                    loc_titles += 1;
                }
                for entry in spec.items {
                    assert!(
                        crate::menu_i18n::has_explicit_item_label(entry.action_id, locale),
                        "Missing explicit {locale:?} native menu label for {}",
                        entry.action_id
                    );
                    let l = entry.label(locale);
                    assert!(
                        !l.trim().is_empty(),
                        "Empty {locale:?} label for {}",
                        entry.action_id
                    );
                    if l != entry.label(MenuLocale::En) {
                        loc_items += 1;
                    }
                }
            }
            assert!(
                loc_titles >= 10,
                "expected translated titles for {locale:?}"
            );
            assert!(loc_items >= 60, "expected translated items for {locale:?}");
        }
    }

    /// Prompt 033: the native `Git` menu carries the commands of the `Git >` context menu.
    #[test]
    fn native_git_menu_lists_the_context_menu_commands_in_en_and_de() {
        let git = APP_MENUS
            .iter()
            .find(|spec| spec.title(MenuLocale::En) == "Git")
            .expect("Git menu");
        let label = |id: &str, locale: MenuLocale| {
            git.items
                .iter()
                .find(|entry| entry.action_id == id)
                .map(|entry| entry.label(locale))
                .unwrap_or_else(|| panic!("native Git menu lacks {id}"))
        };
        for (id, en, de) in [
            ("git.add", "Add", "Hinzufügen"),
            ("git.showDiff", "Show Diff", "Diff anzeigen"),
            (
                "git.compareWithRevision",
                "Compare with Revision...",
                "Mit Revision vergleichen...",
            ),
            (
                "git.compareWithBranchOrTag",
                "Compare with Branch or Tag...",
                "Mit Branch oder Tag vergleichen...",
            ),
            (
                "git.showCurrentRevision",
                "Show Current Revision",
                "Aktuelle Revision anzeigen",
            ),
            ("git.rollback", "Rollback...", "Änderungen verwerfen..."),
            (
                "git.unstash",
                "Unstash Changes...",
                "Zurückgestellte Änderungen holen (Unstash)...",
            ),
            (
                "git.manageRemotes",
                "Manage Remotes...",
                "Remotes verwalten...",
            ),
            ("git.clone", "Clone...", "Klonen..."),
        ] {
            assert_eq!(label(id, MenuLocale::En), en);
            assert_eq!(label(id, MenuLocale::De), de);
        }
        // The keymap owns these shortcuts (Cmd+D duplicates lines in the editor), so the native
        // entries carry no accelerator that would catch the keys before the WebView.
        for id in ["git.add", "git.showDiff", "git.rollback", "git.unstash"] {
            let entry = git
                .items
                .iter()
                .find(|entry| entry.action_id == id)
                .expect("entry");
            assert_eq!(entry.accelerator, None, "{id}");
        }
    }

    /// Prompt 036: `Compare with Clipboard` sits in `View` like in WebStorm, without accelerator
    /// (the keymap stays free to bind it).
    #[test]
    fn native_view_menu_offers_compare_with_clipboard_in_en_and_de() {
        let view = APP_MENUS
            .iter()
            .find(|spec| spec.title(MenuLocale::En) == "View")
            .expect("View menu");
        assert_eq!(view.title(MenuLocale::De), "Ansicht");
        let entry = view
            .items
            .iter()
            .find(|entry| entry.action_id == "editor.compareWithClipboard")
            .expect("View menu lacks Compare with Clipboard");
        assert_eq!(entry.label(MenuLocale::En), "Compare with Clipboard");
        assert_eq!(
            entry.label(MenuLocale::De),
            "Mit Zwischenablage vergleichen"
        );
        assert_eq!(entry.accelerator, None);
    }

    /// Prompt 036 (Abnahme Runde 2): the clipboard compare goes to one window only.
    #[test]
    fn clipboard_compare_menu_action_targets_one_window() {
        assert!(FOCUSED_WINDOW_ONLY_ACTIONS.contains(&"editor.compareWithClipboard"));
        assert_eq!(
            focused_window_label(Some("editor-tab-7".into())),
            "editor-tab-7"
        );
        assert_eq!(
            focused_window_label(None),
            crate::webview_windows::MAIN_WINDOW_LABEL
        );
    }
}
