//! Russian (`ru`) native OS menu bar translations.

pub(super) fn menu_title(title_en: &str) -> Option<&'static str> {
    match title_en {
        "File" => Some("Файл"),
        "Edit" => Some("Правка"),
        "View" => Some("Вид"),
        "Navigate" => Some("Навигация"),
        "Code" => Some("Код"),
        "Refactor" => Some("Рефакторинг"),
        "Build" => Some("Сборка"),
        "Run" => Some("Запуск"),
        "Tools" => Some("Инструменты"),
        "Git" => Some("Git"),
        "Window" => Some("Окно"),
        "Help" => Some("Справка"),
        _ => None,
    }
}

pub(super) fn item_label(action_id: &str) -> Option<&'static str> {
    match action_id {
        // File
        "file.new" => Some("Создать..."),
        "file.open" => Some("Открыть..."),
        "file.attachProject" => Some("Подключить проект..."),
        "file.saveAll" => Some("Сохранить всё"),
        "file.saveAs" => Some("Сохранить как..."),
        "file.reloadAllFromDisk" => Some("Перезагрузить всё с диска"),
        "file.closeProject" => Some("Закрыть проект"),
        "file.closeOtherProjects" => Some("Закрыть другие проекты"),
        "file.closeAllProjects" => Some("Закрыть все проекты"),
        "file.renameProject" => Some("Переименовать проект..."),
        "file.localHistory" => Some("Локальная история"),
        "file.settingsSync" => Some("Синхронизация настроек и профили..."),
        "file.settings" => Some("Настройки..."),

        // Edit
        "edit.undo" => Some("Отменить"),
        "edit.redo" => Some("Повторить"),
        "edit.find" => Some("Найти..."),
        "edit.replace" => Some("Заменить..."),
        "edit.findInFiles" => Some("Найти в файлах..."),
        "edit.replaceInFiles" => Some("Заменить в файлах..."),
        "edit.duplicateLine" => Some("Дублировать строку или выделение"),
        "edit.joinLines" => Some("Объединить строки"),
        "edit.toggleCase" => Some("Переключить регистр"),
        "edit.sortLines" => Some("Сортировать строки"),
        "edit.bookmarks" => Some("Переключить закладку"),
        "edit.toggleBookmarkWithMnemonic" => Some("Переключить закладку с мнемоникой..."),

        // View
        "view.commandPalette" => Some("Поиск везде / Палитра команд..."),
        "view.toggleProject" => Some("Переключить окно «Проект»"),
        "view.toggleBottomPanel" => Some("Переключить нижнее окно инструментов"),
        "view.toggleTerminal" => Some("Переключить терминал"),
        "view.toggleGit" => Some("Переключить Git"),
        "view.splitRight" => Some("Разделить вправо"),
        "view.splitDown" => Some("Разделить вниз"),
        "editor.compareWithClipboard" => Some("Сравнить с буфером обмена"),
        "view.themeStudio" => Some("Живой редактор цветов..."),

        // Navigate
        "navigate.goToFile" => Some("Перейти к файлу..."),
        "navigate.goToSymbol" => Some("Перейти к символу..."),
        "navigate.goToLine" => Some("Перейти к строке:столбцу..."),
        "navigate.recentFiles" => Some("Недавние файлы..."),
        "navigate.showBookmarks" => Some("Показать закладки..."),

        // Code
        "code.generate" => Some("Сгенерировать..."),
        "code.generateWithAi" => Some("Сгенерировать код с ИИ..."),
        "code.completion" => Some("Автодополнение кода"),
        "code.smartCompletion" => Some("Автодополнение кода: по типу"),
        "code.completeStatement" => Some("Завершить текущую инструкцию"),
        "code.hippieCompletion" => Some("Циклическое дополнение слова"),
        "code.hippieCompletionBackward" => Some("Циклическое дополнение слова (назад)"),
        "code.lineComment" => Some("Закомментировать строку"),
        "code.blockComment" => Some("Закомментировать блок"),
        "code.reformat" => Some("Форматировать код"),
        "code.optimizeImports" => Some("Оптимизировать импорты"),
        "code.folding.collapse" => Some("Свернуть блок"),
        "code.folding.expand" => Some("Развернуть блок"),

        // Refactor
        "refactor.rename" => Some("Переименовать..."),
        "refactor.extractMethod" => Some("Извлечь метод..."),

        // Build
        "build.workspace" => Some("Собрать рабочую область"),
        "build.check" => Some("Запустить полную проверку"),

        // Run
        "run.runSelected" => Some("Запустить выбранную конфигурацию"),
        "run.debugSelected" => Some("Отладить выбранную конфигурацию"),

        // Tools
        "tools.openTerminal" => Some("Открыть терминал"),
        "tools.dockerExplorer" => Some("Обозреватель Docker и реестров"),
        "tools.databaseStudio" => Some("Студия баз данных / SQL"),

        // Git
        "git.commit" => Some("Коммит..."),
        "git.add" => Some("Добавить в индекс"),
        "git.push" => Some("Отправить (Push)..."),
        "git.updateProject" => Some("Обновить проект..."),
        "git.pull" => Some("Получить (Pull)..."),
        "git.fetch" => Some("Загрузить (Fetch)"),
        "git.showDiff" => Some("Показать различия"),
        "git.compareWithRevision" => Some("Сравнить с ревизией..."),
        "git.compareWithBranchOrTag" => Some("Сравнить с веткой или тегом..."),
        "git.showCurrentRevision" => Some("Показать текущую ревизию"),
        "git.rollback" => Some("Откатить..."),
        "git.branches" => Some("Ветки..."),
        "git.newBranch" => Some("Новая ветка..."),
        "git.newWorktree" => Some("Новый Worktree..."),
        "git.stash" => Some("Отложить изменения (Stash)..."),
        "git.unstash" => Some("Восстановить изменения (Unstash)..."),
        "git.manageRemotes" => Some("Управление удалёнными репозиториями..."),
        "git.clone" => Some("Клонировать..."),
        "git.showLog" => Some("Показать журнал Git"),
        "git.vcsOperationsPopup" => Some("Операции VCS..."),

        // Window
        "window.resetLayout" => Some("Восстановить макет по умолчанию"),

        // Help
        "help.findAction" => Some("Найти действие..."),
        "help.onboarding" => Some("Мастер настройки и импорт из редактора..."),
        "help.about" => Some("О Dev Commander"),

        _ => None,
    }
}
