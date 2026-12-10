import { I18nCatalog } from '../i18n.models';

export const EN_SETTINGS_CATALOG: I18nCatalog = {
  // Settings Dialog Shell
  'settings.title': 'Settings',
  'settings.categoriesAria': 'Settings categories',
  'settings.searchLabel': 'Search settings',
  'settings.searchPlaceholder': 'Search settings...',
  'settings.clearSearchAria': 'Clear settings search',
  'settings.matchingPages':
    '{count, plural, =0 {No matching pages} one {Matching page: #} other {Matching pages: #}}',
  'settings.hierarchyAria': 'Settings hierarchy',
  'settings.noMatches': 'No settings match "{query}".',
  'settings.pageAria': 'Settings page',
  'settings.historyAria': 'Page navigation history',
  'settings.backAria': 'Back to previous settings page',
  'settings.forwardAria': 'Forward to next settings page',
  'settings.breadcrumbAria': 'Settings breadcrumb',
  'settings.unsavedChanges': 'Unsaved changes',

  // Settings Tree Labels & Bilingual Search Keywords
  'settings.tree.appearance': 'Appearance & Behavior',
  'settings.tree.settings-sync': 'Settings Sync',
  'settings.tree.keymap': 'Keymap',
  'settings.tree.editor-general': 'Editor',
  'settings.tree.editor-code-completion': 'Code Completion',
  'settings.tree.editor-postfix-completion': 'Postfix Completion',
  'settings.tree.editor-live-templates': 'Live Templates',
  'settings.tree.editor-tabs': 'Editor Tabs',
  'settings.tree.editor-appearance': 'Appearance',
  'settings.tree.editor-color-scheme': 'Color Scheme',
  'settings.tree.version-control': 'Version Control',
  'settings.tree.directories': 'Directories',
  'settings.tree.build-deployment': 'Build, Execution, Deployment',
  'settings.tree.languages-frameworks': 'Languages & Frameworks',
  'settings.tree.languages-python': 'Python',
  'settings.tree.languages-java': 'Java',
  'settings.tree.tools': 'Tools',
  'settings.tree.updates-privacy': 'Updates & Privacy',

  'settings.kw.appearance':
    'language locale german english theme dark light zoom font accessibility onboarding wizard',
  'settings.kw.settings-sync':
    'sync profile export import git folder backup cloud secrets conflict merge',
  'settings.kw.keymap': 'keymap shortcut keybinding hotkey webstorm vscode',
  'settings.kw.editor-general': 'editor general wrap caret scroll vim spellcheck',
  'settings.kw.editor-code-completion': 'completion autocomplete inline fim ollama',
  'settings.kw.editor-postfix-completion': 'postfix templates expansion',
  'settings.kw.editor-live-templates': 'live templates snippets',
  'settings.kw.editor-tabs': 'tabs placement limit pin',
  'settings.kw.editor-appearance': 'line numbers sticky scroll caret whitespace',
  'settings.kw.editor-color-scheme': 'color scheme syntax tokens highlight',
  'settings.kw.version-control': 'git vcs diff merge blame',
  'settings.kw.directories': 'directories exclude source roots',
  'settings.kw.build-deployment': 'build execution deployment docker',
  'settings.kw.languages-frameworks': 'languages frameworks typescript rust node lsp',
  'settings.kw.languages-python': 'python virtualenv ruff pyright',
  'settings.kw.languages-java': 'java jdk maven gradle',
  'settings.kw.tools': 'tools terminal shell docker ai',
  'settings.kw.updates-privacy': 'updates privacy crash report telemetry',

  // Appearance Page (Language + Theme + Setup Wizard)
  'settings.appearance.language': 'Language:',
  'settings.appearance.languageAuto': 'Automatic (OS: {osLocale})',
  'settings.appearance.languageEn': 'English',
  'settings.appearance.languageDe': 'Deutsch (German)',
  'settings.appearance.languageHelp':
    'Applies immediately across menus, dialogs, and panels without restarting.',
  'settings.appearance.theme': 'Theme:',
  'settings.appearance.lightThemes': 'Light Themes',
  'settings.appearance.darkThemes': 'Dark Themes',
  'settings.appearance.syncWithOs': 'Sync with OS',
  'settings.appearance.editorScheme': 'Editor color scheme:',
  'settings.appearance.matchIdeTheme': 'Match IDE theme',
  'settings.appearance.iconTheme': 'Icon theme:',
  'settings.appearance.toolStripe': 'Tool stripe:',
  'settings.appearance.iconsAndLabels': 'Icons + Labels',
  'settings.appearance.iconsOnly': 'Icons only',
  'settings.appearance.diffToolBg': 'Different tool window background',
  'settings.appearance.diffToolBgHelp':
    'Use a distinct surface tone for side tool windows compared to the editor.',
  'settings.appearance.accessibility': 'Accessibility',
  'settings.appearance.zoom': 'Zoom:',
  'settings.appearance.runOnboarding': 'Run Setup Wizard & Editor Import...',

  // Settings Sync Page
  'settingsSync.heading': 'Settings Sync (Zero-Cloud, Secret-Free)',
  'settingsSync.intro':
    'Export portable profiles or synchronize settings via your own Git repository or cloud-drive folder. API keys, tokens, passwords, and SSH passphrases are NEVER exported or synced.',
  'settingsSync.secretBadge': 'Zero Secrets Guarantee: API keys & tokens are always stripped',
  'settingsSync.modeLegend': 'Synchronization Backend',
  'settingsSync.mode.disabled': 'Disabled (manual export/import only)',
  'settingsSync.mode.folder': 'Local or Cloud-Drive Folder (iCloud, Dropbox, Nextcloud, OneDrive)',
  'settingsSync.mode.git': 'Personal Git Repository (HTTPS, SSH, or local bare repo)',
  'settingsSync.folderPathLabel': 'Sync folder path:',
  'settingsSync.folderPathPlaceholder': '/path/to/cloud-drive/dev-commander-sync',
  'settingsSync.gitUrlLabel': 'Git repository URL:',
  'settingsSync.gitUrlPlaceholder': 'https://github.com/you/dev-commander-settings.git',
  'settingsSync.gitBranchLabel': 'Branch:',
  'settingsSync.deviceLabel': 'Device label:',
  'settingsSync.deviceLabelPlaceholder': 'Work Laptop',
  'settingsSync.saveConfig': 'Save Sync Config',
  'settingsSync.syncNow': 'Sync Now',
  'settingsSync.syncing': 'Synchronizing...',
  'settingsSync.lastSync': 'Last synchronized: {time}',
  'settingsSync.neverSynced': 'Not synchronized yet',
  'settingsSync.portableHeading': 'Portable Profile Export & Import',
  'settingsSync.exportJsonBtn': 'Generate Secret-Free Profile JSON',
  'settingsSync.exportFileBtn': 'Export Profile to File...',
  'settingsSync.importJsonBtn': 'Import Profile from JSON',
  'settingsSync.importFileBtn': 'Import Profile from File...',
  'settingsSync.importJsonPlaceholder':
    'Paste a Dev Commander profile JSON here to preview or import...',
  'settingsSync.secretAudit':
    '{count, plural, =0 {0 secrets present (verified clean)} one {1 secret field stripped before export} other {# secret fields stripped before export}}',
  'settingsSync.conflictTitle': 'Sync Conflict Detected',
  'settingsSync.conflictSummary':
    'Both local settings and the remote profile changed since your last sync. Review the differences in the Diff Viewer and choose how to resolve.',
  'settingsSync.openDiffBtn': 'Open Conflict in Diff Viewer',
  'settingsSync.resolveLocalBtn': 'Keep Local',
  'settingsSync.resolveRemoteBtn': 'Apply Remote',
  'settingsSync.status.upToDate': 'Settings are already up to date.',
  'settingsSync.status.pushed': 'Local settings pushed to sync target.',
  'settingsSync.status.pulled': 'Remote settings pulled and applied locally.',
  'settingsSync.status.conflict': 'Conflict detected between local and remote settings.',
  'settingsSync.status.disabled': 'Settings Sync is disabled.',
  'settingsSync.status.resolvedLocal': 'Conflict resolved by keeping local settings.',
  'settingsSync.status.resolvedRemote': 'Conflict resolved by applying remote settings.',
  'settingsSync.status.resolvedMerged': 'Conflict resolved with merged settings.',

  // Onboarding Wizard (5 Steps)
  'onboarding.title': 'Welcome to Dev Commander — Setup Wizard',
  'onboarding.stepIndicator': 'Step {current} of {total}',
  'onboarding.stepsAria': 'Setup steps',
  'onboarding.step.language': 'Language',
  'onboarding.step.import': 'Import Editor',
  'onboarding.step.keymap': 'Keymap',
  'onboarding.step.ai': 'AI Setup',
  'onboarding.step.summary': 'Ready',

  'onboarding.lang.heading': 'Choose Your Interface Language',
  'onboarding.lang.subtitle':
    'Detected from your operating system ({osLocale}). Switch languages live at any time.',
  'onboarding.lang.legend': 'Interface language',

  'onboarding.import.heading': 'Switch from Another Editor',
  'onboarding.import.subtitle':
    'Import your settings, theme, keymap, snippets, MCP servers, and AI rules. Every import shows an honest preview before writing anything.',
  'onboarding.import.detected': 'Installed',
  'onboarding.import.notDetected': 'Not detected',
  'onboarding.import.customPathLabel': 'Optional custom configuration folder:',
  'onboarding.import.customPathPlaceholder': 'Leave empty to use auto-detected path',
  'onboarding.import.previewBtn': 'Inspect & Preview Import',
  'onboarding.import.applyBtn': 'Import Selected Items',
  'onboarding.import.willImportHeading': 'Will be imported',
  'onboarding.import.willNotImportHeading': 'Will NOT be imported (honest limits)',
  'onboarding.import.nothingFound':
    'No configuration files were detected for {editor}. You can specify a custom folder above or skip this step.',
  'onboarding.import.appliedToast':
    'Imported {count, plural, =0 {0 categories} one {# category} other {# categories}} from {editor}.',
  'onboarding.import.cat.theme': 'Color Theme',
  'onboarding.import.cat.settings': 'Editor Settings',
  'onboarding.import.cat.keymap': 'Custom Keybindings',
  'onboarding.import.cat.snippets': 'Code Snippets / Live Templates',
  'onboarding.import.cat.mcp': 'MCP Servers (secrets stripped)',
  'onboarding.import.cat.rules': 'AI Rules (.cursorrules / AGENTS.md)',
  'onboarding.skip.jsExtensions':
    'JavaScript/Node editor extensions cannot run directly; use Dev Commander WASM extensions or built-in language packs instead.',
  'onboarding.skip.jetbrainsPlugins':
    'JVM/IntelliJ plugins cannot be imported; Dev Commander provides native built-in tools and WASM extensions.',
  'onboarding.skip.secretsStripped':
    'API keys, auth tokens, and passwords are never imported automatically for your security.',
  'onboarding.skip.unmappedSettings':
    'Editor-specific internal settings without a Dev Commander equivalent are skipped.',
  'onboarding.skip.unsafeMcpServer':
    'MCP servers using shell interpreters or non-HTTPS/non-loopback URLs were skipped for safety.',
  'onboarding.skip.workspaceMcpNeedsApproval':
    'Workspace-local MCP servers are never escalated globally and require explicit project approval.',

  'onboarding.keymap.heading': 'Choose Your Keymap Preset',
  'onboarding.keymap.subtitle':
    'You can customize every single shortcut later in Settings > Keymap.',
  'onboarding.keymap.legend': 'Keymap preset',
  'onboarding.keymap.webstormMac': 'WebStorm / IntelliJ (macOS)',
  'onboarding.keymap.webstormWin': 'WebStorm / IntelliJ (Windows / Linux)',
  'onboarding.keymap.vscode': 'VS Code Compatible',
  'onboarding.keymap.dcDefault': 'Dev Commander Standard',

  'onboarding.ai.heading': 'Local Models, ACP Agents & AI Keys',
  'onboarding.ai.subtitle':
    'Dev Commander works completely offline without AI, or connects to local models, CLI coding agents, and your own provider keys.',
  'onboarding.ai.localModelsHeading': 'Detected Local Models (Ollama / LM Studio)',
  'onboarding.ai.noLocalModels':
    'No local Ollama (127.0.0.1:11434) or LM Studio (127.0.0.1:1234) runtime detected.',
  'onboarding.ai.acpHeading': 'Detected ACP Coding Agents',
  'onboarding.ai.acpInstalled': 'Installed',
  'onboarding.ai.acpNotInstalled': 'Not installed',
  'onboarding.ai.keysHeading': 'Optional Provider API Key (OS Keychain Only)',
  'onboarding.ai.keysNotice':
    'Keys are stored exclusively in your operating system keychain and are NEVER exported or synced.',
  'onboarding.ai.providerLabel': 'Provider:',
  'onboarding.ai.apiKeyLabel': 'API Key:',
  'onboarding.ai.apiKeyPlaceholder': 'Paste API key (stored in OS Keychain only)',
  'onboarding.ai.saveKeyBtn': 'Save Key to Keychain',
  'onboarding.ai.keySaved': 'API key saved securely in OS Keychain.',

  'onboarding.summary.heading': 'Everything Is Ready',
  'onboarding.summary.subtitle':
    'You can re-open this wizard at any time from Help > Setup Wizard & Editor Import or Settings > Appearance.',
  'onboarding.summary.languageRow': 'Interface Language',
  'onboarding.summary.keymapRow': 'Keymap Preset',
  'onboarding.summary.importRow': 'Editor Import',
  'onboarding.summary.notImported': 'Skipped (can run anytime later)',
};
