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
  'toolbar.searchEverywhere': 'Überall suchen (Doppel-Umschalt)',
  'toolbar.searchShort': 'Suchen',
  'toolbar.openProject': 'Projektordner öffnen',
  'toolbar.gitBranch': 'Git-Branch',
  'toolbar.runConfigAria': 'Ausführungskonfiguration',
  'toolbar.runSelected': 'Ausgewählte Konfiguration ausführen',
  'toolbar.debugSelected': 'Ausgewählte Konfiguration debuggen',
  'toolbar.toggleTheme': 'Helles / Dunkles Theme umschalten',
  'toolbar.settings': 'Einstellungen',
  'toolbar.onboarding': 'Einrichtungsassistent',
  'toolbar.settingsSync': 'Einstellungen synchronisieren',
  'toolbar.noProject': 'Kein Projekt',
  'toolbar.powerSaveActive': 'Energiesparmodus',
  'toolbar.restrictedMode': 'Eingeschränkter Modus',

  // Status Bar
  'statusbar.ariaLabel': 'IDE-Statusleiste',
  'statusbar.lineCol': 'Z. {line}, Sp. {col}',
  'statusbar.problems': '{count, plural, =0 {0 Probleme} one {# Problem} other {# Probleme}}',
  'statusbar.encoding': 'UTF-8',
  'statusbar.spaces': 'Leerzeichen: {count}',
  'statusbar.tabs': 'Tabs: {count}',
  'statusbar.readonly': 'Schreibgeschützt',
  'statusbar.writable': 'Beschreibbar',
  'statusbar.memory': 'RAM {used}',
  'statusbar.language': 'Sprache: {locale}',
  'statusbar.trustTrusted': 'Vertrauenswürdig',
  'statusbar.trustRestricted': 'Eingeschränkter Modus',

  // Workspace Trust Prompt
  'trust.title': 'Projekt vertrauen und öffnen?',
  'trust.warning':
    'Vertrauen Sie den Autoren der Dateien in diesem Ordner? Nicht vertrauenswürdige Arbeitsbereiche öffnen im eingeschränkten Modus (keine Skripte, Terminals, LSP-Server oder Git-Ausführung).',
  'trust.trustButton': 'Projekt vertrauen',
  'trust.restrictedButton': 'Im eingeschränkten Modus öffnen',

  // Open Panel Headers & Controls (Project Explorer, Git, File Compare, Terminal, Super-Editor)
  'panel.explorer.title': 'Projekt',
  'panel.explorer.filterPlaceholder': 'Dateien filtern...',
  'panel.explorer.noProject': 'Kein Projektordner geöffnet.',
  'panel.explorer.openFolder': 'Ordner öffnen...',
  'panel.explorer.itemCount': '{count, plural, =0 {Keine Einträge} one {# Eintrag} other {# Einträge}}',
  'panel.git.title': 'Git',
  'panel.git.changes': '{count, plural, =0 {Keine Änderungen} one {# Änderung} other {# Änderungen}}',
  'panel.git.commitPlaceholder': 'Commit-Nachricht...',
  'panel.git.commitBtn': 'Commit',
  'panel.git.refresh': 'Git-Status aktualisieren',
  'panel.diff.title': 'Dateivergleich',
  'panel.diff.sideBySide': 'Nebeneinander',
  'panel.diff.unified': 'Vereinheitlicht',
  'panel.diff.syncConflictBanner':
    'Konflikt bei Einstellungs-Sync — Lokales und entferntes Profil vergleichen',
  'panel.diff.useLocal': 'Lokales Profil behalten',
  'panel.diff.useRemote': 'Entferntes Profil übernehmen',
  'panel.diff.useMerged': 'Zusammengeführtes Profil speichern',
  'panel.terminal.title': 'Terminal',
  'panel.terminal.newTab': 'Neuer Terminal-Tab',
  'panel.editor.findPlaceholder': 'In Datei suchen...',
  'panel.editor.replacePlaceholder': 'Ersetzen durch...',
  'panel.editor.emptyHint':
    'Öffnen Sie eine Datei im Projekt-Explorer oder drücken Sie Doppel-Umschalt zum Suchen.',

  // Left / Right / Bottom Dock Controls
  'dock.hidePanel': 'Werkzeugfenster ausblenden',
  'dock.leftStripeAria': 'Linke Werkzeugfenster',
  'dock.rightStripeAria': 'Rechte Werkzeugfenster',
  'dock.bottomTabsAria': 'Untere Werkzeugfenster',
};
