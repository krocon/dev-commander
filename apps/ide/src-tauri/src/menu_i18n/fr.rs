//! French (`fr`) native OS menu titles and item labels (Design 041).

pub(super) fn menu_title(title_en: &str) -> Option<&'static str> {
    match title_en {
        "File" => Some("Fichier"),
        "Edit" => Some("Édition"),
        "View" => Some("Affichage"),
        "Navigate" => Some("Navigation"),
        "Code" => Some("Code"),
        "Refactor" => Some("Refactoriser"),
        "Build" => Some("Compiler"),
        "Run" => Some("Exécuter"),
        "Tools" => Some("Outils"),
        "Git" => Some("Git"),
        "Window" => Some("Fenêtre"),
        "Help" => Some("Aide"),
        _ => None,
    }
}

pub(super) fn item_label(action_id: &str) -> Option<&'static str> {
    match action_id {
        // File (13)
        "file.new" => Some("Nouveau..."),
        "file.open" => Some("Ouvrir..."),
        "file.attachProject" => Some("Attacher un projet..."),
        "file.saveAll" => Some("Tout enregistrer"),
        "file.saveAs" => Some("Enregistrer sous..."),
        "file.reloadAllFromDisk" => Some("Tout recharger depuis le disque"),
        "file.closeProject" => Some("Fermer le projet"),
        "file.closeOtherProjects" => Some("Fermer les autres projets"),
        "file.closeAllProjects" => Some("Fermer tous les projets"),
        "file.renameProject" => Some("Renommer le projet..."),
        "file.localHistory" => Some("Historique local"),
        "file.settingsSync" => Some("Synchronisation des paramètres et profils..."),
        "file.settings" => Some("Paramètres..."),

        // Edit (12)
        "edit.undo" => Some("Annuler"),
        "edit.redo" => Some("Rétablir"),
        "edit.find" => Some("Rechercher..."),
        "edit.replace" => Some("Remplacer..."),
        "edit.findInFiles" => Some("Rechercher dans les fichiers..."),
        "edit.replaceInFiles" => Some("Remplacer dans les fichiers..."),
        "edit.duplicateLine" => Some("Dupliquer la ligne ou la sélection"),
        "edit.joinLines" => Some("Joindre les lignes"),
        "edit.toggleCase" => Some("Inverser la casse"),
        "edit.sortLines" => Some("Trier les lignes"),
        "edit.bookmarks" => Some("Activer/désactiver le signet"),
        "edit.toggleBookmarkWithMnemonic" => {
            Some("Activer/désactiver le signet avec mnémonique...")
        }

        // View (8)
        "view.commandPalette" => Some("Rechercher partout / Palette de commandes..."),
        "view.toggleProject" => Some("Afficher/masquer la fenêtre d'outils Projet"),
        "view.toggleBottomPanel" => Some("Afficher/masquer la fenêtre d'outils inférieure"),
        "view.toggleTerminal" => Some("Afficher/masquer le terminal"),
        "view.toggleGit" => Some("Afficher/masquer Git"),
        "view.splitRight" => Some("Scinder à droite"),
        "view.splitDown" => Some("Scinder en bas"),
        "editor.compareWithClipboard" => Some("Comparer avec le presse-papiers"),
        "view.themeStudio" => Some("Éditeur de couleurs en direct..."),

        // Navigate (5)
        "navigate.goToFile" => Some("Aller au fichier..."),
        "navigate.goToSymbol" => Some("Aller au symbole..."),
        "navigate.goToLine" => Some("Aller à la ligne:colonne..."),
        "navigate.recentFiles" => Some("Fichiers récents..."),
        "navigate.showBookmarks" => Some("Afficher les signets..."),

        // Code (13)
        "code.generate" => Some("Générer..."),
        "code.generateWithAi" => Some("Générer du code avec l'IA..."),
        "code.completion" => Some("Complétion de code"),
        "code.smartCompletion" => Some("Complétion de code : Correspondance de type"),
        "code.completeStatement" => Some("Compléter l'instruction courante"),
        "code.hippieCompletion" => Some("Compléter le mot cycliquement"),
        "code.hippieCompletionBackward" => Some("Compléter le mot cycliquement (arrière)"),
        "code.lineComment" => Some("Commenter par ligne"),
        "code.blockComment" => Some("Commenter par bloc"),
        "code.reformat" => Some("Reformater le code"),
        "code.optimizeImports" => Some("Optimiser les imports"),
        "code.folding.collapse" => Some("Replier le bloc"),
        "code.folding.expand" => Some("Déplier le bloc"),

        // Refactor (2)
        "refactor.rename" => Some("Renommer..."),
        "refactor.extractMethod" => Some("Extraire une méthode..."),

        // Build (2)
        "build.workspace" => Some("Compiler l'espace de travail"),
        "build.check" => Some("Exécuter la vérification complète"),

        // Run (2)
        "run.runSelected" => Some("Exécuter la configuration sélectionnée"),
        "run.debugSelected" => Some("Déboguer la configuration sélectionnée"),

        // Tools (3)
        "tools.openTerminal" => Some("Ouvrir le terminal"),
        "tools.dockerExplorer" => Some("Explorateur Docker et registres"),
        "tools.databaseStudio" => Some("Studio Base de données / SQL"),

        // Git (20)
        "git.commit" => Some("Valider (Commit)..."),
        "git.add" => Some("Ajouter"),
        "git.push" => Some("Pousser (Push)..."),
        "git.updateProject" => Some("Mettre à jour le projet..."),
        "git.pull" => Some("Tirer (Pull)..."),
        "git.fetch" => Some("Récupérer (Fetch)"),
        "git.showDiff" => Some("Afficher le diff"),
        "git.compareWithRevision" => Some("Comparer avec une révision..."),
        "git.compareWithBranchOrTag" => Some("Comparer avec une branche ou un tag..."),
        "git.showCurrentRevision" => Some("Afficher la révision actuelle"),
        "git.rollback" => Some("Annuler les modifications..."),
        "git.branches" => Some("Branches..."),
        "git.newBranch" => Some("Nouvelle branche..."),
        "git.newWorktree" => Some("Nouveau Worktree..."),
        "git.stash" => Some("Remiser les modifications (Stash)..."),
        "git.unstash" => Some("Restaurer les modifications remisées (Unstash)..."),
        "git.manageRemotes" => Some("Gérer les dépôts distants..."),
        "git.clone" => Some("Cloner..."),
        "git.showLog" => Some("Afficher le journal Git"),
        "git.vcsOperationsPopup" => Some("Opérations VCS..."),

        // Window (1)
        "window.resetLayout" => Some("Restaurer la disposition par défaut"),

        // Help (3)
        "help.findAction" => Some("Rechercher une action..."),
        "help.onboarding" => Some("Assistant de configuration et import d'éditeur..."),
        "help.about" => Some("À propos de Dev Commander"),

        _ => None,
    }
}
