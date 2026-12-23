import { I18nCatalog } from '../i18n.models';

export const PL_WORKBENCH_CATALOG: I18nCatalog = {
  // Welcome Screen & Editor Banners
  'welcome.ariaLabel': 'Witamy w Dev Commander',
  'welcome.subtitle':
    'Otwórz lokalny projekt, sklonuj repozytorium lub utwórz plik roboczy, aby rozpocząć.',
  'welcome.openFolder': 'Otwórz folder...',
  'welcome.cloneRepo': 'Klonuj repozytorium...',
  'welcome.newScratch': 'Nowy plik roboczy',
  'welcome.setupWizard': 'Kreator konfiguracji i import z edytora...',
  'welcome.recentProjects': 'Ostatnie projekty',
  'welcome.recentActionsAria': 'Zarządzaj ostatnimi projektami',
  'welcome.recentRemoveAria': 'Usuń {name} z ostatnich projektów',
  'welcome.recentRemoveTip': 'Usuń z ostatnich projektów',
  'welcome.recentRemoveMissing': 'Usuń brakujące',
  'welcome.recentRemoveMissingTip':
    'Usuń ostatnie projekty, których folder nie istnieje już na dysku',
  'welcome.recentClear': 'Wyczyść',
  'welcome.recentClearTip':
    'Wyczyść wszystkie ostatnie projekty (pliki na dysku nie zostaną usunięte)',
  'welcome.recentShowAll': 'Pokaż wszystkie ({count})',
  'welcome.recentShowFewer': 'Pokaż mniej',
  'project.recent.menuLabel': 'Akcje ostatnich projektów',
  'project.recent.openProject': 'Otwórz projekt',
  'project.recent.attachWorkspace': 'Dołącz do obszaru roboczego',
  'project.recent.removeEntry': 'Usuń z ostatnich projektów',
  'project.recent.removeNamed': 'Usuń „{name}”',
  'project.recent.removeMissing': 'Usuń brakujące projekty',
  'project.recent.clearAll': 'Wyczyść ostatnie projekty',
  'project.recent.manage': 'Zarządzaj ostatnimi projektami',
  'project.recent.toastRemoved': 'Usunięto {name} z ostatnich projektów',
  'project.recent.toastCleared':
    '{count, plural, =0 {Lista ostatnich projektów jest już pusta} one {Wyczyszczono 1 ostatni projekt} few {Wyczyszczono # ostatnie projekty} many {Wyczyszczono # ostatnich projektów} other {Wyczyszczono # ostatniego projektu}}',
  'project.recent.toastPruned':
    '{count, plural, =0 {Nie znaleziono brakujących ostatnich projektów} one {Usunięto 1 brakujący ostatni projekt} few {Usunięto # brakujące ostatnie projekty} many {Usunięto # brakujących ostatnich projektów} other {Usunięto # brakującego ostatniego projektu}}',
  'welcome.shortcut.openFolder': 'Otwórz folder',
  'welcome.shortcut.searchEverywhere': 'Szukaj wszędzie',
  'welcome.shortcut.settings': 'Ustawienia',
  'banner.lspNotInstalled': 'Serwer językowy {name} (v{version}) nie jest zainstalowany.',
  'banner.installServer': 'Zainstaluj {id}...',
  'banner.enableLanguagePack': 'Włącz {name}',
  'banner.installLanguagePack': 'Zainstaluj pakiet językowy...',
  'dock.resizeLeft': 'Zmień rozmiar lewego okna narzędziowego',
  'dock.resizeRight': 'Zmień rozmiar prawego okna narzędziowego',
  'dock.resizeBottom': 'Zmień rozmiar dolnego okna narzędziowego',

  // Workbench Toolbar
  'toolbar.mainAria': 'Główny pasek narzędzi IDE',
  'toolbar.searchEverywhere': 'Otwórz Szukaj wszędzie / Paletę poleceń',
  'toolbar.searchShort': 'Szukaj',
  'toolbar.switchProject': 'Przełącz lub otwórz folder projektu',
  'toolbar.noScripts': 'Brak skryptów',
  'toolbar.gitBranch': 'Gałąź Git',
  'toolbar.runConfigAria': 'Konfiguracja uruchomieniowa',
  'toolbar.runSelected': 'Uruchom wybraną konfigurację',
  'toolbar.debugSelected': 'Debuguj wybraną konfigurację',
  'toolbar.settings': 'Otwórz ustawienia wyglądu',
  'toolbar.noProject': 'Brak projektu',
  'toolbar.ideThemeAria': 'Motyw IDE',
  'toolbar.togglePanelsAria': 'Przełącz panele środowiska',
  'toolbar.toggleLeftSidebar': 'Przełącz lewy pasek boczny',
  'toolbar.toggleLeftSidebarTip': 'Przełącz lewy pasek boczny (Cmd+1)',
  'toolbar.toggleBottomPanel': 'Przełącz dolny panel',
  'toolbar.toggleBottomPanelTip': 'Przełącz dolny panel (Shift+Esc)',
  'toolbar.toggleRightSidebar': 'Przełącz prawy pasek boczny',
  'toolbar.toggleRightSidebarTip': 'Przełącz prawy pasek boczny',

  // Status Bar
  'statusbar.ariaLabel': 'Pasek stanu IDE',
  'statusbar.lineCol': 'Ln {line}, Kol {col}',
  'statusbar.language': 'Język: {locale}',
  'statusbar.trustTrusted': 'Zaufany',
  'statusbar.trustRestricted': 'Tryb ograniczony',
  'statusbar.toggleBottomAria': 'Przełącz dolny panel okien narzędziowych',
  'statusbar.toggleBottomTip': 'Pokaż lub ukryj dolny panel (Shift+Esc)',
  'statusbar.panelLabel': 'Panel: {name}',
  'statusbar.remoteAria': 'Transport zdalnego obszaru roboczego',
  'statusbar.remoteTip':
    'Aktywny zdalny obszar roboczy (SSH / Dev Container / WSL / Lokalny) – kliknij, aby otworzyć folder na hoście',
  'statusbar.trustAria': 'Stan zaufania obszaru roboczego',
  'statusbar.trustTip': 'Zaufanie obszaru roboczego i Centrum bezpieczeństwa',
  'statusbar.resourceMonitorAria': 'Monitor zasobów IDE',
  'statusbar.resourceMonitorTip': 'Otwórz Monitor procesów i diagnostykę',
  'statusbar.cpuRam': 'CPU {cpu}% | RAM {ram}',
  'statusbar.indexerAria': 'Stan indeksera obszaru roboczego',
  'statusbar.indexerTip': 'Otwórz indekser w tle i analizę kodu',
  'statusbar.indexedFiles':
    '{count, plural, =0 {Zindeksowano 0 plików} one {Zindeksowano # plik} few {Zindeksowano # pliki} many {Zindeksowano # plików} other {Zindeksowano # pliku}}',
  'statusbar.collabAria': 'Aktywna sesja Live Share',
  'statusbar.collabTip': 'Otwórz współpracę Live Share',
  'statusbar.collabCount': 'Na żywo: {count}',
  'statusbar.lspAria': 'Stan serwera językowego',
  'statusbar.mcpAria': 'Stan serwera MCP w IDE',
  'statusbar.inlineCompletionAria': 'Stan uzupełniania w linii',
  'statusbar.vimAria': 'Stan trybu Vim',
  'statusbar.vimTip': 'Tryb Vim aktywny (kliknij, aby otworzyć ustawienia Vim)',
  'statusbar.tabFocusAria':
    'Przenoszenie fokusu klawiszem Tab jest aktywne (kliknij lub naciśnij Ctrl+Shift+M, aby przywrócić wcięcia Tab)',
  'statusbar.tabFocusTip':
    'Klawisz Tab przenosi fokus klawiatury zamiast wstawiać wcięcie (Ctrl+Shift+M)',
  'statusbar.tabFocusLabel': 'Tab przenosi fokus',
  'statusbar.srModeAria': 'Przełącz tryb czytnika ekranu',
  'statusbar.srModeTip':
    'Tryb zoptymalizowany dla czytnika ekranu (Alt+F1 — pomoc dotycząca dostępności)',
  'statusbar.srModeOn': 'Tryb CE: Wł.',
  'statusbar.srModeOff': 'Tryb CE',
  'statusbar.lineEndingAria': 'Przełącz znak końca linii',
  'statusbar.lineEndingTip': 'Kliknij, aby przełączyć między LF / CRLF / CR',
  'statusbar.encodingAria': 'Zmień kodowanie pliku',
  'statusbar.encodingTip': 'Otwórz ponownie lub zapisz z kodowaniem',
  'statusbar.indentAria': 'Przełącz styl wcięć',
  'statusbar.indentTip': 'Kliknij, aby przełączyć między spacjami a tabulatorami',
  'statusbar.fileTypeAria': 'Nadpisz typ pliku',
  'statusbar.fileTypeTip': 'Kliknij, aby nadpisać typ pliku',

  // Inline Completion Popover
  'inlineCompletion.popoverAria': 'Stan i sterowanie uzupełnianiem w linii',
  'inlineCompletion.title': 'Uzupełnianie w linii',
  'inlineCompletion.closeAria': 'Zamknij okienko uzupełniania w linii',
  'inlineCompletion.modeGroupAria': 'Tryb uzupełniania w linii',
  'inlineCompletion.modeLocal': 'Lokalny (Ollama)',
  'inlineCompletion.modeCloud': 'Chmura',
  'inlineCompletion.modeOff': 'Wyłączone',
  'inlineCompletion.targetLatency': 'Cel: < {ms} ms',
  'inlineCompletion.telemetryStats':
    'Ostatnie: {last} ms | p50: {p50} ms | p95: {p95} ms (n={count})',
  'inlineCompletion.cloudOptInAria': 'Zgoda na uzupełnianie w linii w chmurze',
  'inlineCompletion.cloudOptInTitle': 'Włączyć uzupełnianie w linii w chmurze (za zgodą)?',
  'inlineCompletion.cloudOptInBody':
    'Żaden lokalny model Ollama FIM nie działa, ale skonfigurowano dostawcę w chmurze. Jeśli wyrazisz zgodę, kod wokół kursora, importy oraz otwarte sygnatury symboli zostaną wysłane do dostawcy w chmurze (.dcaiignore i maskowanie poufnych danych pozostają aktywne). Uzupełnianie w chmurze nigdy nie jest włączane automatycznie.',
  'inlineCompletion.cloudOptInAccept': 'Włącz uzupełnianie w chmurze',
  'inlineCompletion.cloudOptInDecline': 'Pozostaw lokalne / wyłączone',

  // Workspace Trust Prompt
  'trust.title': 'Czy ufasz autorom tego folderu?',
  'trust.warning':
    'Czy ufasz autorom plików w tym folderze? Niezaufane obszary robocze otwierają się w trybie ograniczonym (bez skryptów, terminali, serwerów LSP ani wykonywania poleceń Git).',
  'trust.trustButton': 'Zaufaj folderowi',
  'trust.restrictedButton': 'Pozostań w trybie ograniczonym',
  'trust.restrictedHeading': 'Tryb ograniczony',
  'trust.restrictedItem1': 'Przeglądanie i czytanie plików działa.',
  'trust.restrictedItem2': 'Terminal oraz przyciski uruchamiania skryptów są zablokowane.',
  'trust.restrictedItem3':
    'Zapisywanie i tworzenie plików, Git push, serwery językowe i rozszerzenia są zablokowane.',
  'trust.trustedHeading': 'Zaufany',
  'trust.trustedItem1': 'Wszystkie funkcje są włączone.',
  'trust.trustedItem2':
    'Skrypty i narzędzia z tego folderu mogą uruchamiać kod na Twoim komputerze.',
  'trust.trustedItem3': 'Wybierz tę opcję tylko wtedy, gdy wiesz, skąd pochodzi kod.',
  'trust.hint': 'Możesz to zmienić w dowolnym momencie za pomocą ikony tarczy na pasku stanu.',

  // Open Panel Headers & Controls (Project Explorer, Git, File Compare, Terminal)
  'panel.explorer.title': 'Projekt',
  'panel.explorer.filterPlaceholder': 'Filtruj pliki...',
  'panel.explorer.noProject': 'Nie otwarto żadnego folderu projektu.',
  'panel.explorer.openFolder': 'Otwórz folder...',
  'panel.git.changesTab': 'Zmiany',
  'panel.git.changes':
    '{count, plural, =0 {Brak zmian} one {# zmiana} few {# zmiany} many {# zmian} other {# zmiany}}',
  'panel.diff.sideBySide': 'Obok siebie',
  'panel.diff.unified': 'Ujednolicony',
  'panel.diff.leftFile': 'Lewy plik',
  'panel.diff.rightFile': 'Prawy plik',
  'panel.diff.syncConflictBanner':
    'Konflikt synchronizacji ustawień — porównaj profil lokalny i zdalny',
  'panel.diff.useLocal': 'Zachowaj profil lokalny',
  'panel.diff.useRemote': 'Zastosuj profil zdalny',
  'panel.diff.useMerged': 'Zapisz scalony profil',
  'panel.terminal.title': 'Terminal',
  'panel.terminal.newTab': 'Nowa karta terminala',

  // Left / Right / Bottom Dock Controls
  'dock.hidePanel': 'Ukryj dolne okno narzędziowe',
  'dock.leftStripeAria': 'Lewe okna narzędziowe',
  'dock.rightStripeAria': 'Prawe okna narzędziowe',
  'dock.bottomTabsAria': 'Dolne okna narzędziowe',
  'dock.moreToolsAria': 'Więcej dolnych okien narzędziowych',
  'dock.moreToolsTip': 'Więcej okien narzędziowych (Web Studio, Profiler, Zdalne / K8s)',
  'dock.openInEditorTabAria': 'Otwórz panel w karcie edytora',
  'dock.openInEditorTabTip': 'Otwórz w karcie edytora na pełnej wysokości obszaru roboczego',
  'dock.loadingPanel': 'Ładowanie panelu {name}...',

  // Transient Overlays
  'overlay.dropTitle': 'Upuść pliki lub foldery, aby otworzyć w Dev Commander',
  'overlay.dropSubtitle':
    'Pliki otwierają się w Super-Editor; foldery otwierają się w Eksploratorze',

  // Git context menu (Project Explorer, editor tabs, editor)
  'git.menu.commit': 'Zatwierdź...',
  'git.menu.commitFile': 'Zatwierdź plik...',
  'git.menu.commitDirectory': 'Zatwierdź katalog...',
  'git.menu.add': 'Dodaj do poczekalni',
  'git.menu.addToGitignore': 'Dodaj do .gitignore',
  'git.menu.removeFromGitignore': 'Usuń z .gitignore',
  'git.menu.blame': 'Adnotacje Git Blame',
  'git.menu.showDiff': 'Pokaż różnice',
  'git.menu.compareWithRevision': 'Porównaj z rewizją...',
  'git.menu.compareWithBranchOrTag': 'Porównaj z gałęzią lub tagiem...',
  'git.menu.showHistory': 'Pokaż historię',
  'git.menu.showHistorySelection': 'Pokaż historię zaznaczenia',
  'git.menu.showCurrentRevision': 'Pokaż bieżącą rewizję',
  'git.menu.rollback': 'Wycofaj zmiany...',

  // Git commit view path scope
  'git.scope.label': 'Zakres: {path}',
  'git.scope.clear': 'Wyczyść filtr zakresu',
  'git.scope.empty': 'Brak zmian w tym zakresie.',
  'git.scope.outsideStaged':
    '{count, plural, one {# plik w poczekalni poza tym zakresem również zostanie zatwierdzony} few {# pliki w poczekalni poza tym zakresem również zostaną zatwierdzone} many {# plików w poczekalni poza tym zakresem również zostanie zatwierdzonych} other {# pliku w poczekalni poza tym zakresem również zostanie zatwierdzone}}',

  // Git rollback dialog
  'git.rollback.title': 'Wycofaj zmiany',
  'git.rollback.scope.file': 'Plik: {name}',
  'git.rollback.scope.directory': 'Folder: {name}',
  'git.rollback.scope.repository': 'Całe repozytorium',
  'git.rollback.intro':
    'Wybrane lokalne zmiany zostaną odrzucone, a pliki przywrócone do ostatniego commitu.',
  'git.rollback.empty': 'Brak zmian lokalnych w tym zakresie.',
  'git.rollback.selectedCount':
    '{count, plural, =0 {Nie wybrano żadnych plików} one {Wybrano # plik} few {Wybrano # pliki} many {Wybrano # plików} other {Wybrano # pliku}}',
  'git.rollback.selectAll': 'Zaznacz wszystko',
  'git.rollback.selectNone': 'Odznacz wszystko',
  'git.rollback.fileListAria': 'Pliki do wycofania',
  'git.rollback.untrackedKept': 'nieśledzony, pozostaje na dysku',
  'git.rollback.deleteUntracked': 'Usuń lokalne kopie nieśledzonych plików',
  'git.rollback.deleteWarning':
    'Wybrane nieśledzone i nowo dodane pliki zostaną usunięte z dysku. Tej operacji nie można cofnąć.',
  'git.rollback.confirm': 'Wycofaj',
  'git.rollback.running': 'Wycofywanie...',
  'git.rollback.unsupported': 'Ten backend Git nie obsługuje wycofywania ścieżek.',

  // Git revision picker (Compare with Revision...)
  'git.revisionPicker.title': 'Porównaj z rewizją',
  'git.revisionPicker.searchAria': 'Filtruj rewizje według skrótu, autora lub komunikatu',
  'git.revisionPicker.searchPlaceholder': 'Filtruj według skrótu, autora lub komunikatu...',
  'git.revisionPicker.loading': 'Ładowanie rewizji...',
  'git.revisionPicker.empty': 'Nie znaleziono commitów dla {path}.',
  'git.revisionPicker.noMatch': 'Żadna rewizja nie pasuje do filtra.',
  'git.revisionPicker.gridAria': 'Rewizje dla {path}',
  'git.revisionPicker.count':
    '{count, plural, one {# rewizja} few {# rewizje} many {# rewizji} other {# rewizji}}',
  'git.revisionPicker.confirm': 'Porównaj',
  'git.revisionPicker.col.hash': 'Skrót',
  'git.revisionPicker.col.subject': 'Temat',
  'git.revisionPicker.col.author': 'Autor',
  'git.revisionPicker.col.date': 'Data',

  // Git branch and tag picker (Compare with Branch or Tag...)
  'git.refPicker.title': 'Porównaj z gałęzią lub tagiem',
  'git.refPicker.searchAria': 'Filtruj gałęzie i tagi według nazwy',
  'git.refPicker.searchPlaceholder': 'Filtruj gałęzie i tagi...',
  'git.refPicker.tabsAria': 'Typ referencji',
  'git.refPicker.tab.all': 'Wszystkie',
  'git.refPicker.tab.local': 'Lokalne',
  'git.refPicker.tab.remote': 'Zdalne',
  'git.refPicker.tab.tags': 'Tagi',
  'git.refPicker.kind.local': 'Gałąź lokalna',
  'git.refPicker.kind.remote': 'Gałąź zdalna',
  'git.refPicker.kind.tag': 'Tag',
  'git.refPicker.currentBranch': 'Bieżąca gałąź: {name}',
  'git.refPicker.loading': 'Ładowanie gałęzi i tagów...',
  'git.refPicker.empty': 'To repozytorium nie ma jeszcze gałęzi ani tagów.',
  'git.refPicker.noMatch': 'Żadna gałąź ani tag nie pasuje do filtra.',
  'git.refPicker.gridAria': 'Gałęzie i tagi',
  'git.refPicker.confirm': 'Porównaj',
  'git.refPicker.col.name': 'Nazwa',
  'git.refPicker.col.current': 'Bieżąca',
  'git.refPicker.col.type': 'Typ',
  'git.refPicker.col.hash': 'Skrót',

  // Git directory diff (folder against a revision, branch or tag)
  'git.directoryDiff.title': 'Porównaj katalog',
  'git.directoryDiff.summary': '{dir} porównany z {ref}',
  'git.directoryDiff.loading': 'Porównywanie plików...',
  'git.directoryDiff.empty': 'Brak różnic między {dir} a {ref}',
  'git.directoryDiff.gridAria': 'Różniące się pliki w {dir}',
  'git.directoryDiff.count':
    '{count, plural, one {# plik się różni} few {# pliki się różnią} many {# plików się różni} other {# pliku się różni}}',
  'git.directoryDiff.diffLoading': 'Ładowanie różnic pliku...',
  'git.directoryDiff.selectHint': 'Kliknij plik lub naciśnij Enter, aby zobaczyć jego różnice.',
  'git.directoryDiff.unsavedHint':
    '{name} ma niezapisane zmiany w edytorze. Podgląd pokazuje zapisany plik.',
  'git.directoryDiff.openInCompare': 'Otwórz w panelu porównywania',
  'git.directoryDiff.unsupported': 'Ten backend Git nie obsługuje porównywania z rewizją.',
  'git.directoryDiff.col.status': 'Status',
  'git.directoryDiff.col.path': 'Ścieżka',
  'git.directoryDiff.col.changes': 'Zmiany',
  'git.compare.localLabel': 'Lokalny: {name}',
  'git.compare.binary': '{name} jest plikiem binarnym i nie można go porównywać jako tekstu',

  // Git context actions (toasts)
  'git.toast.notARepo': 'Ten folder nie jest repozytorium Git',
  'git.toast.otherProject': 'Przełącz się na projekt {name}, aby użyć tego widoku Git',
  'git.toast.noTarget': 'Wybierz plik lub folder do dodania do Git',
  'git.toast.added': 'Dodano {path} do poczekalni Git',
  'git.toast.addedDetail':
    '{count, plural, one {Dodano # plik do poczekalni} few {Dodano # pliki do poczekalni} many {Dodano # plików do poczekalni} other {Dodano # pliku do poczekalni}}',
  'git.toast.nothingToAdd': 'Brak zmian do dodania w {path}',
  'git.toast.addFailed': 'Nie udało się wykonać Git Add dla {path}',
  'git.toast.nothingToRollback': 'Brak zmian lokalnych w {path}',
  'git.toast.rollbackFailed': 'Nie można przygotować wycofania zmian',
  'git.toast.rolledBack':
    '{count, plural, one {Wycofano zmiany w # pliku} few {Wycofano zmiany w # plikach} many {Wycofano zmiany w # plikach} other {Wycofano zmiany w # pliku}}',
  'git.toast.rolledBackDeleted':
    '{count, plural, one {Usunięto # plik lokalny} few {Usunięto # pliki lokalne} many {Usunięto # plików lokalnych} other {Usunięto # pliku lokalnego}}',
  'git.toast.noFileTarget': 'Otwórz lub wybierz plik, aby wyświetlić jego bieżącą rewizję',
  'git.toast.binaryRevision': 'Pliku binarnego nie można wyświetlić jako tekstowej rewizji',
  'git.toast.notInHead': '{name} nie istnieje w HEAD',
  'git.toast.revisionFailed': 'Nie udało się odczytać bieżącej rewizji pliku {name}',
  'git.toast.revisionUnsupported': 'Ten backend Git nie obsługuje odczytu innych rewizji.',
  'git.toast.identicalToRef': '{name} jest identyczny w {ref}',
  'git.toast.missingInRef': '{name} nie istnieje w {ref}',
  'git.toast.compareFailed': 'Nie udało się porównać {name} z {ref}',
  'git.toast.compareUnsaved':
    '{name} ma niezapisane zmiany. Porównanie pokazuje zapisany plik, a nie zawartość edytora.',
  'git.revision.readOnlyHint':
    'Widok tylko do odczytu pliku {name} w rewizji {rev}. Plik lokalny pozostaje bez zmian.',
};
