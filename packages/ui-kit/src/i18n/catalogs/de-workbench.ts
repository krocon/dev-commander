import { I18nCatalog } from '../i18n.models';

export const DE_WORKBENCH_CATALOG: I18nCatalog = {
  // Welcome Screen & Editor Banners
  'welcome.ariaLabel': 'Willkommen bei Dev Commander',
  'welcome.subtitle':
    'Öffnen Sie ein lokales Projekt, klonen Sie ein Repository oder erstellen Sie eine Scratch-Datei.',
  'welcome.openFolder': 'Ordner öffnen...',
  'welcome.cloneRepo': 'Repository klonen...',
  'welcome.newScratch': 'Neue Scratch-Datei',
  'welcome.setupWizard': 'Einrichtungsassistent & Editor-Import...',
  'welcome.recentProjects': 'Zuletzt geöffnete Projekte',
  'welcome.shortcut.openFolder': 'Ordner öffnen',
  'welcome.shortcut.searchEverywhere': 'Überall suchen',
  'welcome.shortcut.settings': 'Einstellungen',
  'banner.lspNotInstalled': 'Language-Server {name} (v{version}) ist nicht installiert.',
  'banner.installServer': '{id} installieren...',
  'banner.enableLanguagePack': '{name} aktivieren',
  'banner.installLanguagePack': 'Sprachpaket installieren...',
  'dock.resizeLeft': 'Linkes Werkzeugfenster in der Größe ändern',
  'dock.resizeRight': 'Rechtes Werkzeugfenster in der Größe ändern',
  'dock.resizeBottom': 'Unteres Werkzeugfenster in der Größe ändern',

  // Workbench Toolbar
  'toolbar.mainAria': 'Haupt-Symbolleiste der IDE',
  'toolbar.searchEverywhere': 'Überall suchen / Befehlspalette öffnen',
  'toolbar.searchShort': 'Suchen',
  'toolbar.switchProject': 'Projektordner wechseln oder öffnen',
  'toolbar.noScripts': 'Keine Skripte',
  'toolbar.openProject': 'Projektordner öffnen',
  'toolbar.gitBranch': 'Git-Branch',
  'toolbar.runConfigAria': 'Ausführungskonfiguration',
  'toolbar.runSelected': 'Ausgewählte Konfiguration ausführen',
  'toolbar.debugSelected': 'Ausgewählte Konfiguration debuggen',
  'toolbar.settings': 'Erscheinungsbild-Einstellungen öffnen',
  'toolbar.noProject': 'Kein Projekt',

  // Status Bar
  'statusbar.ariaLabel': 'IDE-Statusleiste',
  'statusbar.lineCol': 'Z. {line}, Sp. {col}',
  'statusbar.language': 'Sprache: {locale}',
  'statusbar.trustTrusted': 'Vertrauenswürdig',
  'statusbar.trustRestricted': 'Eingeschränkter Modus',

  // Workspace Trust Prompt
  'trust.title': 'Vertrauen Sie den Autoren dieses Ordners?',
  'trust.warning':
    'Vertrauen Sie den Autoren der Dateien in diesem Ordner? Nicht vertrauenswürdige Arbeitsbereiche öffnen im eingeschränkten Modus (keine Skripte, Terminals, LSP-Server oder Git-Ausführung).',
  'trust.trustButton': 'Ordner vertrauen',
  'trust.restrictedButton': 'Im eingeschränkten Modus bleiben',

  // Open Panel Headers & Controls (Project Explorer, Git, File Compare, Terminal)
  'panel.explorer.title': 'Projekt',
  'panel.explorer.filterPlaceholder': 'Dateien filtern...',
  'panel.explorer.noProject': 'Kein Projektordner geöffnet.',
  'panel.explorer.openFolder': 'Ordner öffnen...',
  'panel.git.changesTab': 'Änderungen',
  'panel.git.changes':
    '{count, plural, =0 {Keine Änderungen} one {# Änderung} other {# Änderungen}}',
  'panel.diff.sideBySide': 'Nebeneinander',
  'panel.diff.unified': 'Vereinheitlicht',
  'panel.diff.syncConflictBanner':
    'Konflikt bei Einstellungs-Sync — Lokales und entferntes Profil vergleichen',
  'panel.diff.useLocal': 'Lokales Profil behalten',
  'panel.diff.useRemote': 'Entferntes Profil übernehmen',
  'panel.diff.useMerged': 'Zusammengeführtes Profil speichern',
  'panel.terminal.title': 'Terminal',
  'panel.terminal.newTab': 'Neuer Terminal-Tab',

  // Left / Right / Bottom Dock Controls
  'dock.hidePanel': 'Unteres Werkzeugfenster ausblenden',
  'dock.leftStripeAria': 'Linke Werkzeugfenster',
  'dock.rightStripeAria': 'Rechte Werkzeugfenster',
  'dock.bottomTabsAria': 'Untere Werkzeugfenster',

  // Transient Overlays
  'overlay.dropTitle': 'Dateien oder Ordner ablegen, um sie in Dev Commander zu öffnen',
  'overlay.dropSubtitle': 'Dateien öffnen sich im Super-Editor; Ordner im Explorer',
};
