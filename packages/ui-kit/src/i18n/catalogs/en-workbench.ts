import { I18nCatalog } from '../i18n.models';

export const EN_WORKBENCH_CATALOG: I18nCatalog = {
  // Welcome Screen & Editor Banners
  'welcome.ariaLabel': 'Welcome to Dev Commander',
  'welcome.subtitle':
    'Open a local project, clone a repository, or create a scratch file to get started.',
  'welcome.openFolder': 'Open Folder...',
  'welcome.cloneRepo': 'Clone Repository...',
  'welcome.newScratch': 'New Scratch File',
  'welcome.setupWizard': 'Setup Wizard & Editor Import...',
  'welcome.recentProjects': 'Recent Projects',
  'welcome.shortcut.openFolder': 'Open Folder',
  'welcome.shortcut.searchEverywhere': 'Search Everywhere',
  'welcome.shortcut.settings': 'Settings',
  'banner.lspNotInstalled': 'Language server {name} (v{version}) is not installed.',
  'banner.installServer': 'Install {id}...',
  'banner.enableLanguagePack': 'Enable {name}',
  'banner.installLanguagePack': 'Install Language Pack...',
  'dock.resizeLeft': 'Resize left tool window',
  'dock.resizeRight': 'Resize right tool window',
  'dock.resizeBottom': 'Resize bottom tool window',

  // Workbench Toolbar
  'toolbar.mainAria': 'Main IDE toolbar',
  'toolbar.searchEverywhere': 'Open Search Everywhere / Command Palette',
  'toolbar.searchShort': 'Search',
  'toolbar.switchProject': 'Switch or open project folder',
  'toolbar.noScripts': 'No scripts',
  'toolbar.openProject': 'Open Project Folder',
  'toolbar.gitBranch': 'Git Branch',
  'toolbar.runConfigAria': 'Run configuration',
  'toolbar.runSelected': 'Run selected configuration',
  'toolbar.debugSelected': 'Debug selected configuration',
  'toolbar.settings': 'Open Appearance Settings',
  'toolbar.noProject': 'No Project',

  // Status Bar
  'statusbar.ariaLabel': 'IDE Status Bar',
  'statusbar.lineCol': 'Ln {line}, Col {col}',
  'statusbar.language': 'Language: {locale}',
  'statusbar.trustTrusted': 'Trusted',
  'statusbar.trustRestricted': 'Restricted Mode',

  // Workspace Trust Prompt
  'trust.title': 'Do you trust the authors of this folder?',
  'trust.warning':
    'Do you trust the authors of the files in this folder? Untrusted workspaces open in Restricted Mode (no scripts, terminals, LSP servers, or Git execution).',
  'trust.trustButton': 'Trust Folder',
  'trust.restrictedButton': 'Stay in Restricted Mode',

  // Open Panel Headers & Controls (Project Explorer, Git, File Compare, Terminal)
  'panel.explorer.title': 'Project',
  'panel.explorer.filterPlaceholder': 'Filter files...',
  'panel.explorer.noProject': 'No project folder open.',
  'panel.explorer.openFolder': 'Open Folder...',
  'panel.git.changesTab': 'Changes',
  'panel.git.changes': '{count, plural, =0 {No changes} one {# change} other {# changes}}',
  'panel.diff.sideBySide': 'Side-by-Side',
  'panel.diff.unified': 'Unified',
  'panel.diff.syncConflictBanner': 'Settings Sync Conflict — compare Local vs. Remote profile',
  'panel.diff.useLocal': 'Keep Local Profile',
  'panel.diff.useRemote': 'Apply Remote Profile',
  'panel.diff.useMerged': 'Save Merged Profile',
  'panel.terminal.title': 'Terminal',
  'panel.terminal.newTab': 'New Terminal Tab',

  // Left / Right / Bottom Dock Controls
  'dock.hidePanel': 'Hide bottom tool window',
  'dock.leftStripeAria': 'Left Tool Windows',
  'dock.rightStripeAria': 'Right Tool Windows',
  'dock.bottomTabsAria': 'Bottom Tool Windows',

  // Transient Overlays
  'overlay.dropTitle': 'Drop files or folders to open in Dev Commander',
  'overlay.dropSubtitle': 'Files open in Super-Editor; folders open in Explorer',
};
