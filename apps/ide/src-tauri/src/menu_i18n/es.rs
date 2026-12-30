//! Spanish (`es`) native OS menu titles and item labels (Design 041).

pub(super) fn menu_title(title_en: &str) -> Option<&'static str> {
    match title_en {
        "File" => Some("Archivo"),
        "Edit" => Some("Editar"),
        "View" => Some("Ver"),
        "Navigate" => Some("Navegar"),
        "Code" => Some("Código"),
        "Refactor" => Some("Refactorizar"),
        "Build" => Some("Compilar"),
        "Run" => Some("Ejecutar"),
        "Tools" => Some("Herramientas"),
        "Git" => Some("Git"),
        "Window" => Some("Ventana"),
        "Help" => Some("Ayuda"),
        _ => None,
    }
}

pub(super) fn item_label(action_id: &str) -> Option<&'static str> {
    match action_id {
        // File
        "file.new" => Some("Nuevo..."),
        "file.open" => Some("Abrir..."),
        "file.attachProject" => Some("Adjuntar proyecto..."),
        "file.saveAll" => Some("Guardar todo"),
        "file.saveAs" => Some("Guardar como..."),
        "file.reloadAllFromDisk" => Some("Recargar todo desde el disco"),
        "file.closeProject" => Some("Cerrar proyecto"),
        "file.closeOtherProjects" => Some("Cerrar otros proyectos"),
        "file.closeAllProjects" => Some("Cerrar todos los proyectos"),
        "file.renameProject" => Some("Renombrar proyecto..."),
        "file.localHistory" => Some("Historial local"),
        "file.settingsSync" => Some("Sincronización de configuración y perfiles..."),
        "file.settings" => Some("Configuración..."),

        // Edit
        "edit.undo" => Some("Deshacer"),
        "edit.redo" => Some("Rehacer"),
        "edit.find" => Some("Buscar..."),
        "edit.replace" => Some("Reemplazar..."),
        "edit.findInFiles" => Some("Buscar en archivos..."),
        "edit.replaceInFiles" => Some("Reemplazar en archivos..."),
        "edit.duplicateLine" => Some("Duplicar línea o selección"),
        "edit.joinLines" => Some("Unir líneas"),
        "edit.toggleCase" => Some("Alternar mayúsculas/minúsculas"),
        "edit.sortLines" => Some("Ordenar líneas"),
        "edit.bookmarks" => Some("Alternar marcador"),
        "edit.toggleBookmarkWithMnemonic" => Some("Alternar marcador con mnemónico..."),

        // View
        "view.commandPalette" => Some("Buscar en todas partes / Paleta de comandos..."),
        "view.toggleProject" => Some("Alternar ventana de proyecto"),
        "view.toggleBottomPanel" => Some("Alternar ventana de herramientas inferior"),
        "view.toggleTerminal" => Some("Alternar terminal"),
        "view.toggleGit" => Some("Alternar Git"),
        "view.splitRight" => Some("Dividir a la derecha"),
        "view.splitDown" => Some("Dividir hacia abajo"),
        "editor.compareWithClipboard" => Some("Comparar con el portapapeles"),
        "view.themeStudio" => Some("Editor de colores en vivo..."),

        // Navigate
        "navigate.goToFile" => Some("Ir a archivo..."),
        "navigate.goToSymbol" => Some("Ir a símbolo..."),
        "navigate.goToLine" => Some("Ir a línea:columna..."),
        "navigate.recentFiles" => Some("Archivos recientes..."),
        "navigate.showBookmarks" => Some("Mostrar marcadores..."),

        // Code
        "code.generate" => Some("Generar..."),
        "code.generateWithAi" => Some("Generar código con IA..."),
        "code.completion" => Some("Completado de código"),
        "code.smartCompletion" => Some("Completado de código: coincidencia de tipos"),
        "code.completeStatement" => Some("Completar instrucción actual"),
        "code.hippieCompletion" => Some("Expandir palabra cíclicamente"),
        "code.hippieCompletionBackward" => Some("Expandir palabra cíclicamente (hacia atrás)"),
        "code.lineComment" => Some("Comentar con comentario de línea"),
        "code.blockComment" => Some("Comentar con comentario de bloque"),
        "code.reformat" => Some("Reformatear código"),
        "code.optimizeImports" => Some("Optimizar importaciones"),
        "code.folding.collapse" => Some("Contraer bloque"),
        "code.folding.expand" => Some("Expandir bloque"),

        // Refactor
        "refactor.rename" => Some("Renombrar..."),
        "refactor.extractMethod" => Some("Extraer método..."),

        // Build
        "build.workspace" => Some("Compilar espacio de trabajo"),
        "build.check" => Some("Ejecutar comprobación completa"),

        // Run
        "run.runSelected" => Some("Ejecutar configuración seleccionada"),
        "run.debugSelected" => Some("Depurar configuración seleccionada"),

        // Tools
        "tools.openTerminal" => Some("Abrir terminal"),
        "tools.dockerExplorer" => Some("Explorador de Docker y registros"),
        "tools.databaseStudio" => Some("Estudio de bases de datos / SQL"),

        // Git
        "git.commit" => Some("Confirmar cambios..."),
        "git.add" => Some("Añadir"),
        "git.push" => Some("Enviar (Push)..."),
        "git.updateProject" => Some("Actualizar proyecto..."),
        "git.pull" => Some("Recibir (Pull)..."),
        "git.fetch" => Some("Obtener (Fetch)"),
        "git.showDiff" => Some("Mostrar diferencias"),
        "git.compareWithRevision" => Some("Comparar con revisión..."),
        "git.compareWithBranchOrTag" => Some("Comparar con rama o etiqueta..."),
        "git.showCurrentRevision" => Some("Mostrar revisión actual"),
        "git.rollback" => Some("Revertir cambios..."),
        "git.branches" => Some("Ramas..."),
        "git.newBranch" => Some("Nueva rama..."),
        "git.newWorktree" => Some("Nuevo worktree..."),
        "git.stash" => Some("Guardar cambios en stash..."),
        "git.unstash" => Some("Recuperar cambios de stash..."),
        "git.manageRemotes" => Some("Gestionar remotos..."),
        "git.clone" => Some("Clonar..."),
        "git.showLog" => Some("Mostrar registro de Git"),
        "git.vcsOperationsPopup" => Some("Operaciones VCS..."),

        // Window
        "window.resetLayout" => Some("Restaurar diseño predeterminado"),

        // Help
        "help.findAction" => Some("Buscar acción..."),
        "help.onboarding" => Some("Asistente de configuración e importación de editores..."),
        "help.about" => Some("Acerca de Dev Commander"),

        _ => None,
    }
}
