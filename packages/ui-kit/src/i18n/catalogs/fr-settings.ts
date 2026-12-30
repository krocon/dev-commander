import { I18nCatalog } from '../i18n.models';

export const FR_SETTINGS_CATALOG: I18nCatalog = {
  // Settings Dialog Shell
  'settings.title': 'Paramètres',
  'settings.categoriesAria': 'Catégories de paramètres',
  'settings.searchLabel': 'Rechercher dans les paramètres',
  'settings.searchPlaceholder': 'Rechercher dans les paramètres...',
  'settings.clearSearchAria': 'Effacer la recherche de paramètres',
  'settings.matchingPages':
    '{count, plural, =0 {Aucune page correspondante} one {Page correspondante : #} other {Pages correspondantes : #}}',
  'settings.hierarchyAria': 'Hiérarchie des paramètres',
  'settings.noMatches': 'Aucun paramètre ne correspond à « {query} ».',
  'settings.pageAria': 'Page de paramètres',
  'settings.historyAria': 'Historique de navigation des pages',
  'settings.backAria': 'Revenir à la page de paramètres précédente',
  'settings.forwardAria': 'Avancer vers la page de paramètres suivante',
  'settings.breadcrumbAria': "Fil d'Ariane des paramètres",
  'settings.unsavedChanges': 'Modifications non enregistrées',
  'settings.exportBtn': 'Exporter',
  'settings.importBtn': 'Importer',
  'settings.resetBtn': 'Réinitialiser',
  'settings.transferRegionAria': 'Importer ou exporter les paramètres',
  'settings.exportJsonTitle': 'Exporter les paramètres en JSON',
  'settings.importJsonTitle': 'Importer des paramètres JSON (Coller et appliquer au brouillon)',
  'settings.jsonPayloadLabel': 'Contenu JSON des paramètres',
  'settings.loadIntoDraftBtn': 'Charger dans le brouillon',

  // Settings Tree Labels & Bilingual Search Keywords
  'settings.tree.appearance': 'Apparence et comportement',
  'settings.tree.settings-sync': 'Synchronisation des paramètres',
  'settings.tree.keymap': 'Raccourcis clavier (Keymap)',
  'settings.tree.editor-general': 'Éditeur',
  'settings.tree.editor-code-completion': 'Complétion de code',
  'settings.tree.editor-postfix-completion': 'Complétion postfix',
  'settings.tree.editor-live-templates': 'Modèles dynamiques',
  'settings.tree.editor-tabs': "Onglets de l'éditeur",
  'settings.tree.editor-appearance': 'Apparence',
  'settings.tree.editor-color-scheme': 'Jeu de couleurs',
  'settings.tree.version-control': 'Gestion de versions',
  'settings.tree.version-control-hosting': "Comptes d'hébergement",
  'settings.tree.directories': 'Répertoires',
  'settings.tree.build-deployment': 'Compilation, exécution, déploiement',
  'settings.tree.languages-frameworks': 'Langages et frameworks',
  'settings.tree.languages-python': 'Python',
  'settings.tree.languages-java': 'Java',
  'settings.tree.tools': 'Outils',
  'settings.tree.updates-privacy': 'Mises à jour et confidentialité',

  'settings.kw.appearance':
    'langue locale français anglais allemand espagnol polonais russe thème sombre clair zoom police accessibilité assistant configuration',
  'settings.kw.settings-sync':
    'synchronisation profil exporter importer git dossier sauvegarde cloud secrets conflit fusion',
  'settings.kw.keymap': 'raccourcis clavier touches keymap shortcut webstorm vscode',
  'settings.kw.editor-general': 'éditeur général retour ligne curseur défilement vim orthographe',
  'settings.kw.editor-code-completion': 'complétion autocomplétion en ligne inline fim ollama',
  'settings.kw.editor-postfix-completion': 'postfix modèles expansion',
  'settings.kw.editor-live-templates': 'modèles dynamiques extraits snippets',
  'settings.kw.editor-tabs': 'onglets placement limite épingler',
  'settings.kw.editor-appearance':
    'numéros ligne défilement persistant curseur clignotement fluide espaces blancs',
  'settings.kw.editor-color-scheme': 'jeu couleurs coloration syntaxique jetons',
  'settings.kw.version-control':
    'git vcs diff fusion blame cloner protocole https ssh mettre à jour projet rebase',
  'settings.kw.version-control-hosting':
    'github enterprise gitlab hébergement comptes jeton token cli pat',
  'settings.kw.directories': 'répertoires dossiers exclure racines sources',
  'settings.kw.build-deployment': 'compilation exécution déploiement docker',
  'settings.kw.languages-frameworks': 'langages frameworks typescript rust node lsp',
  'settings.kw.languages-python': 'python virtualenv environnement ruff pyright',
  'settings.kw.languages-java': 'java jdk maven gradle',
  'settings.kw.tools': 'outils terminal shell docker ia',
  'settings.kw.updates-privacy': 'mises à jour confidentialité rapport plantage télémétrie',

  // Appearance Page (Language + Theme + Setup Wizard)
  'settings.appearance.language': 'Langue :',
  'settings.appearance.languageAuto': 'Automatique (Système : {osLocale})',
  'settings.appearance.languageEn': 'English (Anglais)',
  'settings.appearance.languageDe': 'Deutsch (Allemand)',
  'settings.appearance.languageFr': 'Français',
  'settings.appearance.languageEs': 'Español (Espagnol)',
  'settings.appearance.languagePl': 'Polski (Polonais)',
  'settings.appearance.languageRu': 'Русский (Russe)',
  'settings.appearance.languageHelp':
    "S'applique immédiatement aux menus, boîtes de dialogue et panneaux sans redémarrage.",
  'settings.appearance.theme': 'Thème :',
  'settings.appearance.lightThemes': 'Thèmes clairs',
  'settings.appearance.darkThemes': 'Thèmes sombres',
  'settings.appearance.syncWithOs': 'Synchroniser avec le système',
  'settings.appearance.editorScheme': "Jeu de couleurs de l'éditeur :",
  'settings.appearance.matchIdeTheme': "Assortir au thème de l'IDE",
  'settings.appearance.iconTheme': "Thème d'icônes :",
  'settings.appearance.toolStripe': "Barre d'outils latérale :",
  'settings.appearance.iconsAndLabels': 'Icônes + Libellés',
  'settings.appearance.iconsOnly': 'Icônes uniquement',
  'settings.appearance.diffToolBg': "Arrière-plan distinct pour les fenêtres d'outils",
  'settings.appearance.diffToolBgHelp':
    "Utiliser une teinte de surface distincte pour les fenêtres d'outils latérales par rapport à l'éditeur.",
  'settings.appearance.accessibility': 'Accessibilité',
  'settings.appearance.zoom': 'Zoom :',
  'settings.appearance.runOnboarding':
    "Lancer l'assistant de configuration et l'import d'éditeur...",
  'settings.appearance.useCustomFont': 'Utiliser une police personnalisée :',
  'settings.appearance.customFontAria': "Famille de police personnalisée de l'interface",
  'settings.appearance.fontSize': 'Taille :',
  'settings.appearance.contrastScrollbars': 'Utiliser des barres de défilement contrastées',
  'settings.appearance.cvd': 'Adapter les couleurs pour le daltonisme rouge-vert',
  'settings.appearance.srMode': "Mode lecteur d'écran :",
  'settings.appearance.srOff': 'Désactivé',
  'settings.appearance.srAuto': 'Automatique (Accessibilité système)',
  'settings.appearance.srOn': 'Toujours activé',
  'settings.appearance.uiOptions': "Options d'interface",
  'settings.appearance.compactMode': 'Mode compact',
  'settings.appearance.dragDropAlt': 'Glisser-déposer uniquement avec la touche Alt enfoncée',
  'settings.appearance.fullPathHeader':
    'Toujours afficher le chemin complet dans la barre de titre',
  'settings.appearance.smoothScrolling': 'Défilement fluide',
  'settings.appearance.projectColorsToolbar':
    "Utiliser les couleurs du projet dans la barre d'outils principale",
  'settings.appearance.iconsInMenus': 'Afficher les icônes dans les éléments de menu',
  'settings.appearance.projectAccent': "Couleur d'accentuation du projet :",
  'settings.appearance.defaultBtn': 'Par défaut',
  'settings.appearance.treeViewsHeading': "Arborescences et fenêtres d'outils",
  'settings.appearance.showIndentGuides': "Afficher les guides d'indentation",
  'settings.appearance.smallerIndents': 'Utiliser des indentations plus petites',
  'settings.appearance.showToolWindowBars': "Afficher les barres de fenêtres d'outils",
  'settings.appearance.showToolWindowNames': "Afficher les noms des fenêtres d'outils",

  // Settings Sync Page
  'settingsSync.heading': 'Synchronisation des paramètres (Zéro cloud, sans secrets)',
  'settingsSync.intro':
    'Exportez des profils portables ou synchronisez vos paramètres via votre propre dépôt Git ou un dossier de stockage cloud. Les clés API, jetons, mots de passe et phrases secrètes SSH ne sont JAMAIS exportés ni synchronisés.',
  'settingsSync.secretBadge': 'Garantie zéro secret : les clés API et jetons sont toujours retirés',
  'settingsSync.modeLegend': 'Moteur de synchronisation',
  'settingsSync.mode.disabled': 'Désactivé (export/import manuel uniquement)',
  'settingsSync.mode.folder':
    'Dossier local ou de disque cloud (iCloud, Dropbox, Nextcloud, OneDrive)',
  'settingsSync.mode.git': 'Dépôt Git personnel (HTTPS, SSH ou dépôt bare local)',
  'settingsSync.folderPathLabel': 'Chemin du dossier de synchronisation :',
  'settingsSync.folderPathPlaceholder': '/chemin/vers/cloud-drive/dev-commander-sync',
  'settingsSync.gitUrlLabel': 'URL du dépôt Git :',
  'settingsSync.gitUrlPlaceholder': 'https://github.com/vous/dev-commander-settings.git',
  'settingsSync.gitBranchLabel': 'Branche :',
  'settingsSync.deviceLabel': "Nom de l'appareil :",
  'settingsSync.deviceLabelPlaceholder': 'Portable professionnel',
  'settingsSync.saveConfig': 'Enregistrer la configuration',
  'settingsSync.syncNow': 'Synchroniser maintenant',
  'settingsSync.syncing': 'Synchronisation...',
  'settingsSync.lastSync': 'Dernière synchronisation : {time}',
  'settingsSync.neverSynced': 'Pas encore synchronisé',
  'settingsSync.portableHeading': 'Exportation et importation de profil portable',
  'settingsSync.exportJsonBtn': 'Générer un profil JSON sans secrets',
  'settingsSync.exportFileBtn': 'Exporter le profil vers un fichier...',
  'settingsSync.importJsonBtn': 'Importer le profil depuis JSON',
  'settingsSync.previewJsonBtn': 'Aperçu du profil JSON',
  'settingsSync.confirmImportBtn': 'Confirmer et appliquer le profil',
  'settingsSync.previewHeading': "Aperçu de l'importation ({device})",
  'settingsSync.previewDetails':
    'Sections : {sections} | Extraits : {snippets} | Fournisseurs IA : {providers} | Raccourcis personnalisés : {keymaps}',
  'settingsSync.importFileBtn': 'Importer un profil depuis un fichier...',
  'settingsSync.importJsonPlaceholder':
    "Collez ici un profil JSON Dev Commander pour le prévisualiser ou l'importer...",
  'settingsSync.secretAudit':
    '{count, plural, =0 {0 secret présent (vérifié sain)} one {1 champ secret retiré avant export} other {# champs secrets retirés avant export}}',
  'settingsSync.conflictTitle': 'Conflit de synchronisation détecté',
  'settingsSync.conflictSummary':
    'Les paramètres locaux et le profil distant ont tous deux changé depuis votre dernière synchronisation. Examinez les différences dans le comparateur et choisissez comment résoudre le conflit.',
  'settingsSync.openDiffBtn': 'Ouvrir le conflit dans le comparateur',
  'settingsSync.resolveLocalBtn': 'Conserver le local',
  'settingsSync.resolveRemoteBtn': 'Appliquer le distant',
  'settingsSync.status.upToDate': 'Les paramètres sont déjà à jour.',
  'settingsSync.status.pushed': 'Paramètres locaux envoyés vers la cible de synchronisation.',
  'settingsSync.status.pulled': 'Paramètres distants récupérés et appliqués localement.',
  'settingsSync.status.conflict': 'Conflit détecté entre les paramètres locaux et distants.',
  'settingsSync.status.disabled': 'La synchronisation des paramètres est désactivée.',
  'settingsSync.status.resolvedLocal': 'Conflit résolu en conservant les paramètres locaux.',
  'settingsSync.status.resolvedRemote': 'Conflit résolu en appliquant les paramètres distants.',
  'settingsSync.status.resolvedMerged': 'Conflit résolu avec les paramètres fusionnés.',

  // Onboarding Wizard (5 Steps)
  'onboarding.title': 'Bienvenue dans Dev Commander — Assistant de configuration',
  'onboarding.stepIndicator': 'Étape {current} sur {total}',
  'onboarding.stepsAria': 'Étapes de configuration',
  'onboarding.step.language': 'Langue',
  'onboarding.step.import': "Import d'éditeur",
  'onboarding.step.keymap': 'Raccourcis',
  'onboarding.step.ai': 'Configuration IA',
  'onboarding.step.summary': 'Prêt',

  'onboarding.lang.heading': "Choisissez la langue de l'interface",
  'onboarding.lang.subtitle':
    "Détectée depuis votre système d'exploitation ({osLocale}). Changez de langue à tout moment sans redémarrer.",
  'onboarding.lang.legend': "Langue de l'interface",

  'onboarding.import.heading': 'Migrer depuis un autre éditeur',
  'onboarding.import.subtitle':
    'Importez vos paramètres, thème, raccourcis, extraits, serveurs MCP et règles IA. Chaque importation affiche un aperçu transparent avant toute écriture.',
  'onboarding.import.detected': 'Installé',
  'onboarding.import.notDetected': 'Non détecté',
  'onboarding.import.customPathLabel': 'Dossier de configuration personnalisé (facultatif) :',
  'onboarding.import.customPathPlaceholder':
    'Laisser vide pour utiliser le chemin détecté automatiquement',
  'onboarding.import.previewBtn': "Inspecter et prévisualiser l'import",
  'onboarding.import.applyBtn': 'Importer les éléments sélectionnés',
  'onboarding.import.willImportHeading': 'Sera importé',
  'onboarding.import.willNotImportHeading': 'Ne sera PAS importé (limites transparentes)',
  'onboarding.import.nothingFound':
    'Aucun fichier de configuration détecté pour {editor}. Vous pouvez indiquer un dossier personnalisé ci-dessus ou ignorer cette étape.',
  'onboarding.import.appliedToast':
    '{count, plural, =0 {0 catégorie importée} one {# catégorie importée} other {# catégories importées}} depuis {editor}.',
  'onboarding.import.cat.theme': 'Thème de couleurs',
  'onboarding.import.cat.settings': "Paramètres de l'éditeur",
  'onboarding.import.cat.keymap': 'Raccourcis clavier personnalisés',
  'onboarding.import.cat.snippets': 'Extraits de code / Modèles dynamiques',
  'onboarding.import.cat.mcp': 'Serveurs MCP (secrets retirés)',
  'onboarding.import.cat.rules': 'Règles IA (.cursorrules / AGENTS.md)',
  'onboarding.skip.jsExtensions':
    "Les extensions JavaScript/Node d'autres éditeurs ne peuvent pas s'exécuter directement ; utilisez à la place les extensions WASM de Dev Commander ou les packs de langage intégrés.",
  'onboarding.skip.jetbrainsPlugins':
    'Les plugins JVM/IntelliJ ne peuvent pas être importés ; Dev Commander fournit des outils natifs intégrés et des extensions WASM.',
  'onboarding.skip.secretsStripped':
    "Les clés API, jetons d'authentification et mots de passe ne sont jamais importés automatiquement pour votre sécurité.",
  'onboarding.skip.unmappedSettings':
    "Les paramètres internes propres à l'éditeur sans équivalent dans Dev Commander sont ignorés.",
  'onboarding.skip.unsafeMcpServer':
    'Les serveurs MCP utilisant des interpréteurs shell ou des URL non-HTTPS / non-loopback ont été ignorés par sécurité.',
  'onboarding.skip.workspaceMcpNeedsApproval':
    "Les serveurs MCP locaux à l'espace de travail ne sont jamais promus globalement et nécessitent une approbation explicite du projet.",

  'onboarding.keymap.heading': 'Choisissez votre schéma de raccourcis clavier',
  'onboarding.keymap.subtitle':
    'Vous pourrez personnaliser chaque raccourci plus tard dans Paramètres > Raccourcis clavier.',
  'onboarding.keymap.legend': 'Schéma de raccourcis clavier',
  'onboarding.keymap.webstormMac': 'WebStorm / IntelliJ (macOS)',
  'onboarding.keymap.webstormWin': 'WebStorm / IntelliJ (Windows / Linux)',
  'onboarding.keymap.vscode': 'Compatible VS Code',
  'onboarding.keymap.dcDefault': 'Dev Commander Standard',

  'onboarding.ai.heading': 'Modèles locaux, agents ACP et clés IA',
  'onboarding.ai.subtitle':
    'Dev Commander fonctionne entièrement hors ligne sans IA, ou se connecte aux modèles locaux, agents CLI de codage et à vos propres clés de fournisseur.',
  'onboarding.ai.localModelsHeading': 'Modèles locaux détectés (Ollama / LM Studio)',
  'onboarding.ai.noLocalModels':
    'Aucun moteur local Ollama (127.0.0.1:11434) ni LM Studio (127.0.0.1:1234) détecté.',
  'onboarding.ai.acpHeading': 'Agents de codage ACP détectés',
  'onboarding.ai.acpInstalled': 'Installé',
  'onboarding.ai.acpNotInstalled': 'Non installé',
  'onboarding.ai.keysHeading': 'Clé API de fournisseur facultative (Trousseau système uniquement)',
  'onboarding.ai.keysNotice':
    "Les clés sont stockées exclusivement dans le trousseau de votre système d'exploitation et ne sont JAMAIS exportées ni synchronisées.",
  'onboarding.ai.providerLabel': 'Fournisseur :',
  'onboarding.ai.apiKeyLabel': 'Clé API :',
  'onboarding.ai.apiKeyPlaceholder': 'Collez la clé API (trousseau système uniquement)',
  'onboarding.ai.saveKeyBtn': 'Enregistrer la clé dans le trousseau',
  'onboarding.ai.keySaved': 'Clé API enregistrée de manière sécurisée dans le trousseau système.',

  'onboarding.summary.heading': 'Tout est prêt',
  'onboarding.summary.subtitle':
    "Vous pouvez rouvrir cet assistant à tout moment depuis Aide > Assistant de configuration et import d'éditeur ou Paramètres > Apparence.",
  'onboarding.summary.languageRow': "Langue de l'interface",
  'onboarding.summary.keymapRow': 'Schéma de raccourcis',
  'onboarding.summary.importRow': "Import d'éditeur",
  'onboarding.summary.notImported': 'Ignoré (exécutable à tout moment plus tard)',
};
