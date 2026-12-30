//! Polish (`pl`) native OS menu titles and item labels (Design 041).

pub(super) fn menu_title(title_en: &str) -> Option<&'static str> {
    match title_en {
        "File" => Some("Plik"),
        "Edit" => Some("Edycja"),
        "View" => Some("Widok"),
        "Navigate" => Some("Nawigacja"),
        "Code" => Some("Kod"),
        "Refactor" => Some("Refaktoryzacja"),
        "Build" => Some("Buduj"),
        "Run" => Some("Uruchom"),
        "Tools" => Some("Narzędzia"),
        "Git" => Some("Git"),
        "Window" => Some("Okno"),
        "Help" => Some("Pomoc"),
        _ => None,
    }
}

pub(super) fn item_label(action_id: &str) -> Option<&'static str> {
    match action_id {
        // File
        "file.new" => Some("Nowy..."),
        "file.open" => Some("Otwórz..."),
        "file.attachProject" => Some("Dołącz projekt..."),
        "file.saveAll" => Some("Zapisz wszystko"),
        "file.saveAs" => Some("Zapisz jako..."),
        "file.reloadAllFromDisk" => Some("Przeładuj wszystko z dysku"),
        "file.closeProject" => Some("Zamknij projekt"),
        "file.closeOtherProjects" => Some("Zamknij pozostałe projekty"),
        "file.closeAllProjects" => Some("Zamknij wszystkie projekty"),
        "file.renameProject" => Some("Zmień nazwę projektu..."),
        "file.localHistory" => Some("Historia lokalna"),
        "file.settingsSync" => Some("Synchronizacja ustawień i profile..."),
        "file.settings" => Some("Ustawienia..."),

        // Edit
        "edit.undo" => Some("Cofnij"),
        "edit.redo" => Some("Ponów"),
        "edit.find" => Some("Znajdź..."),
        "edit.replace" => Some("Zamień..."),
        "edit.findInFiles" => Some("Znajdź w plikach..."),
        "edit.replaceInFiles" => Some("Zamień w plikach..."),
        "edit.duplicateLine" => Some("Powiel linię lub zaznaczenie"),
        "edit.joinLines" => Some("Połącz linie"),
        "edit.toggleCase" => Some("Zmień wielkość liter"),
        "edit.sortLines" => Some("Sortuj linie"),
        "edit.bookmarks" => Some("Przełącz zakładkę"),
        "edit.toggleBookmarkWithMnemonic" => Some("Przełącz zakładkę z mnemonikiem..."),

        // View
        "view.commandPalette" => Some("Szukaj wszędzie / Paleta poleceń..."),
        "view.toggleProject" => Some("Przełącz okno narzędziowe Projekt"),
        "view.toggleBottomPanel" => Some("Przełącz dolne okno narzędziowe"),
        "view.toggleTerminal" => Some("Przełącz Terminal"),
        "view.toggleGit" => Some("Przełącz Git"),
        "view.splitRight" => Some("Podziel w prawo"),
        "view.splitDown" => Some("Podziel w dół"),
        "editor.compareWithClipboard" => Some("Porównaj ze schowkiem"),
        "view.themeStudio" => Some("Edytor kolorów na żywo..."),

        // Navigate
        "navigate.goToFile" => Some("Przejdź do pliku..."),
        "navigate.goToSymbol" => Some("Przejdź do symbolu..."),
        "navigate.goToLine" => Some("Przejdź do linii:kolumny..."),
        "navigate.recentFiles" => Some("Ostatnie pliki..."),
        "navigate.showBookmarks" => Some("Pokaż zakładki..."),

        // Code
        "code.generate" => Some("Generuj..."),
        "code.generateWithAi" => Some("Generuj kod za pomocą AI..."),
        "code.completion" => Some("Uzupełnianie kodu"),
        "code.smartCompletion" => Some("Uzupełnianie kodu: Dopasowanie typu"),
        "code.completeStatement" => Some("Uzupełnij bieżącą instrukcję"),
        "code.hippieCompletion" => Some("Cykliczne rozwijanie słowa"),
        "code.hippieCompletionBackward" => Some("Cykliczne rozwijanie słowa (wstecz)"),
        "code.lineComment" => Some("Komentuj za pomocą komentarza liniowego"),
        "code.blockComment" => Some("Komentuj za pomocą komentarza blokowego"),
        "code.reformat" => Some("Sformatuj kod"),
        "code.optimizeImports" => Some("Optymalizuj importy"),
        "code.folding.collapse" => Some("Zwiń blok kodu"),
        "code.folding.expand" => Some("Rozwiń blok kodu"),

        // Refactor
        "refactor.rename" => Some("Zmień nazwę..."),
        "refactor.extractMethod" => Some("Wyodrębnij metodę..."),

        // Build
        "build.workspace" => Some("Zbuduj obszar roboczy"),
        "build.check" => Some("Uruchom pełną weryfikację"),

        // Run
        "run.runSelected" => Some("Uruchom wybraną konfigurację"),
        "run.debugSelected" => Some("Debuguj wybraną konfigurację"),

        // Tools
        "tools.openTerminal" => Some("Otwórz Terminal"),
        "tools.dockerExplorer" => Some("Eksplorator Docker i rejestrów"),
        "tools.databaseStudio" => Some("Studio baz danych / SQL"),

        // Git
        "git.commit" => Some("Zatwierdź..."),
        "git.add" => Some("Dodaj do poczekalni"),
        "git.push" => Some("Wypchnij..."),
        "git.updateProject" => Some("Aktualizuj projekt..."),
        "git.pull" => Some("Pobierz zmiany (Pull)..."),
        "git.fetch" => Some("Pobierz (Fetch)"),
        "git.showDiff" => Some("Pokaż różnice"),
        "git.compareWithRevision" => Some("Porównaj z rewizją..."),
        "git.compareWithBranchOrTag" => Some("Porównaj z gałęzią lub tagiem..."),
        "git.showCurrentRevision" => Some("Pokaż bieżącą rewizję"),
        "git.rollback" => Some("Wycofaj zmiany..."),
        "git.branches" => Some("Gałęzie..."),
        "git.newBranch" => Some("Nowa gałąź..."),
        "git.newWorktree" => Some("Nowe drzewo robocze (Worktree)..."),
        "git.stash" => Some("Odłóż zmiany (Stash)..."),
        "git.unstash" => Some("Przywróć odłożone zmiany (Unstash)..."),
        "git.manageRemotes" => Some("Zarządzaj zdalnymi repozytoriami..."),
        "git.clone" => Some("Klonuj..."),
        "git.showLog" => Some("Pokaż dziennik Git"),
        "git.vcsOperationsPopup" => Some("Operacje VCS..."),

        // Window
        "window.resetLayout" => Some("Przywróć domyślny układ"),

        // Help
        "help.findAction" => Some("Znajdź akcję..."),
        "help.onboarding" => Some("Kreator konfiguracji i import z edytora..."),
        "help.about" => Some("O programie Dev Commander"),

        _ => None,
    }
}
