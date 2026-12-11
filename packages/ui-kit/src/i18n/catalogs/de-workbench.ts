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
  'toolbar.ideThemeAria': 'IDE-Theme',
  'toolbar.togglePanelsAria': 'Arbeitsbereichs-Panels umschalten',
  'toolbar.toggleLeftSidebar': 'Linke Seitenleiste umschalten',
  'toolbar.toggleLeftSidebarTip': 'Linke Seitenleiste umschalten (Cmd+1)',
  'toolbar.toggleBottomPanel': 'Unteres Panel umschalten',
  'toolbar.toggleBottomPanelTip': 'Unteres Panel umschalten (Shift+Esc)',
  'toolbar.toggleRightSidebar': 'Rechte Seitenleiste umschalten',
  'toolbar.toggleRightSidebarTip': 'Rechte Seitenleiste umschalten',

  // Status Bar
  'statusbar.ariaLabel': 'IDE-Statusleiste',
  'statusbar.lineCol': 'Z. {line}, Sp. {col}',
  'statusbar.language': 'Sprache: {locale}',
  'statusbar.trustTrusted': 'Vertrauenswürdig',
  'statusbar.trustRestricted': 'Eingeschränkter Modus',
  'statusbar.toggleBottomAria': 'Unteres Werkzeugfenster umschalten',
  'statusbar.toggleBottomTip': 'Unteres Panel ein- oder ausblenden (Shift+Esc)',
  'statusbar.panelLabel': 'Panel: {name}',
  'statusbar.remoteAria': 'Remote-Arbeitsbereich-Verbindung',
  'statusbar.remoteTip':
    'Aktiver Remote-Arbeitsbereich (SSH / Dev Container / WSL / Lokal) - klicken, um Ordner auf Host zu öffnen',
  'statusbar.trustAria': 'Arbeitsbereich-Vertrauensstatus',
  'statusbar.trustTip': 'Arbeitsbereich-Vertrauen & Sicherheitszentrum',
  'statusbar.resourceMonitorAria': 'IDE-Ressourcenmonitor',
  'statusbar.resourceMonitorTip': 'Prozessmonitor & Diagnose öffnen',
  'statusbar.cpuRam': 'CPU {cpu}% | RAM {ram}',
  'statusbar.indexerAria': 'Arbeitsbereich-Indexer-Status',
  'statusbar.indexerTip': 'Hintergrund-Indexer & Code-Analyse öffnen',
  'statusbar.indexedFiles':
    '{count, plural, =0 {0 Dateien indiziert} one {# Datei indiziert} other {# Dateien indiziert}}',
  'statusbar.collabAria': 'Aktive Live-Share-Sitzung',
  'statusbar.collabTip': 'Live-Share-Zusammenarbeit öffnen',
  'statusbar.collabCount': 'Live: {count}',
  'statusbar.lspAria': 'Language-Server-Status',
  'statusbar.mcpAria': 'IDE-MCP-Server-Status',
  'statusbar.inlineCompletionAria': 'Status der Inline-Vervollständigung',
  'statusbar.vimAria': 'Vim-Modus-Status',
  'statusbar.vimTip': 'Vim-Modus aktiv (klicken für Vim-Einstellungen)',
  'statusbar.tabFocusAria':
    'Tab verschiebt Fokus aktiv (klicken oder Strg+Umschalt+M für Tab-Einrückung)',
  'statusbar.tabFocusTip': 'Tab verschiebt Tastaturfokus statt einzurücken (Strg+Umschalt+M)',
  'statusbar.tabFocusLabel': 'Tab: Fokus',
  'statusbar.srModeAria': 'Screenreader-Modus umschalten',
  'statusbar.srModeTip': 'Screenreader-optimierter Modus (Alt+F1 für Barrierefreiheitshilfe)',
  'statusbar.srModeOn': 'SR-Modus: Ein',
  'statusbar.srModeOff': 'SR-Modus',
  'statusbar.lineEndingAria': 'Zeilenende umschalten',
  'statusbar.lineEndingTip': 'Klicken zum Wechseln von LF / CRLF / CR',
  'statusbar.encodingAria': 'Dateikodierung ändern',
  'statusbar.encodingTip': 'Mit Kodierung erneut öffnen oder speichern',
  'statusbar.indentAria': 'Einrückungsstil umschalten',
  'statusbar.indentTip': 'Klicken zum Wechseln zwischen Leerzeichen und Tabs',
  'statusbar.fileTypeAria': 'Dateityp überschreiben',
  'statusbar.fileTypeTip': 'Klicken zum Überschreiben des Dateityps',

  // Inline Completion Popover
  'inlineCompletion.popoverAria': 'Status und Steuerung der Inline-Vervollständigung',
  'inlineCompletion.title': 'Inline-Vervollständigung',
  'inlineCompletion.closeAria': 'Inline-Vervollständigung-Popover schließen',
  'inlineCompletion.modeGroupAria': 'Modus der Inline-Vervollständigung',
  'inlineCompletion.modeLocal': 'Lokal (Ollama)',
  'inlineCompletion.modeCloud': 'Cloud',
  'inlineCompletion.modeOff': 'Aus',
  'inlineCompletion.targetLatency': 'Ziel: < {ms} ms',
  'inlineCompletion.telemetryStats':
    'Letzte: {last} ms | p50: {p50} ms | p95: {p95} ms (n={count})',
  'inlineCompletion.cloudOptInAria': 'Opt-in für Cloud-Inline-Vervollständigung',
  'inlineCompletion.cloudOptInTitle': 'Cloud-Inline-Vervollständigung aktivieren (Opt-in)?',
  'inlineCompletion.cloudOptInBody':
    'Es läuft kein lokales Ollama-FIM-Modell, aber ein Cloud-Anbieter ist konfiguriert. Wenn Sie zustimmen, werden Code rund um den Cursor, Importe und offene Symbolsignaturen an Ihren Cloud-Anbieter gesendet (.dcaiignore und Geheimnis-Filter bleiben aktiv). Cloud-Vervollständigung wird niemals automatisch aktiviert.',
  'inlineCompletion.cloudOptInAccept': 'Cloud-Vervollständigung aktivieren',
  'inlineCompletion.cloudOptInDecline': 'Lokal / Aus belassen',

  // Workspace Trust Prompt
  'trust.title': 'Vertrauen Sie den Autoren dieses Ordners?',
  'trust.warning':
    'Vertrauen Sie den Autoren der Dateien in diesem Ordner? Nicht vertrauenswürdige Arbeitsbereiche öffnen im eingeschränkten Modus (keine Skripte, Terminals, LSP-Server oder Git-Ausführung).',
  'trust.trustButton': 'Ordner vertrauen',
  'trust.restrictedButton': 'Im eingeschränkten Modus bleiben',
  'trust.restrictedHeading': 'Eingeschränkter Modus',
  'trust.restrictedItem1': 'Dateien durchsuchen und lesen funktioniert.',
  'trust.restrictedItem2': 'Das Terminal und Ausführungs-Schaltflächen für Skripte sind gesperrt.',
  'trust.restrictedItem3':
    'Speichern und Erstellen von Dateien, Git-Push, Language-Server und Erweiterungen sind gesperrt.',
  'trust.trustedHeading': 'Vertrauenswürdig',
  'trust.trustedItem1': 'Alle Funktionen sind aktiviert.',
  'trust.trustedItem2':
    'Skripte und Werkzeuge aus diesem Ordner können Code auf Ihrem Computer ausführen.',
  'trust.trustedItem3': 'Wählen Sie dies nur, wenn Sie die Herkunft des Codes kennen.',
  'trust.hint': 'Sie können dies jederzeit über das Schild-Symbol in der Statusleiste ändern.',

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
  'panel.diff.leftFile': 'Linke Datei',
  'panel.diff.rightFile': 'Rechte Datei',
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
  'dock.moreToolsAria': 'Weitere untere Werkzeugfenster',
  'dock.moreToolsTip': 'Weitere Werkzeugfenster (Web Studio, Profiler, Remote / K8s)',
  'dock.openInEditorTabAria': 'Panel im Editor-Tab öffnen',
  'dock.openInEditorTabTip': 'Im Editor-Tab für volle Arbeitsbereichshöhe öffnen',
  'dock.loadingPanel': 'Lade {name}...',

  // Transient Overlays
  'overlay.dropTitle': 'Dateien oder Ordner ablegen, um sie in Dev Commander zu öffnen',
  'overlay.dropSubtitle': 'Dateien öffnen sich im Super-Editor; Ordner im Explorer',

  // Git context menu (Project Explorer, editor tabs, editor)
  'git.menu.commit': 'Committen...',
  'git.menu.commitFile': 'Datei committen...',
  'git.menu.commitDirectory': 'Verzeichnis committen...',
  'git.menu.add': 'Hinzufügen',
  'git.menu.addToGitignore': 'Zu .gitignore hinzufügen',
  'git.menu.removeFromGitignore': 'Aus .gitignore entfernen',
  'git.menu.blame': 'Mit Git Blame annotieren',
  'git.menu.showDiff': 'Diff anzeigen',
  'git.menu.showHistory': 'Verlauf anzeigen',
  'git.menu.showHistorySelection': 'Verlauf für Auswahl anzeigen',
  'git.menu.rollback': 'Änderungen verwerfen...',

  // Git commit view path scope
  'git.scope.label': 'Bereich: {path}',
  'git.scope.clear': 'Bereichsfilter aufheben',
  'git.scope.empty': 'Keine Änderungen in diesem Bereich.',
  'git.scope.outsideStaged':
    '{count, plural, one {# vorgemerkte Datei außerhalb dieses Bereichs wird mit committet} other {# vorgemerkte Dateien außerhalb dieses Bereichs werden mit committet}}',

  // Git rollback dialog
  'git.rollback.title': 'Änderungen verwerfen',
  'git.rollback.scope.file': 'Datei: {name}',
  'git.rollback.scope.directory': 'Ordner: {name}',
  'git.rollback.scope.repository': 'Gesamtes Repository',
  'git.rollback.intro':
    'Die ausgewählten lokalen Änderungen werden verworfen und die Dateien auf den letzten Commit zurückgesetzt.',
  'git.rollback.empty': 'In diesem Bereich gibt es keine lokalen Änderungen.',
  'git.rollback.selectedCount':
    '{count, plural, =0 {Keine Dateien ausgewählt} one {# Datei ausgewählt} other {# Dateien ausgewählt}}',
  'git.rollback.selectAll': 'Alle auswählen',
  'git.rollback.selectNone': 'Keine auswählen',
  'git.rollback.fileListAria': 'Zurückzusetzende Dateien',
  'git.rollback.untrackedKept': 'nicht versioniert, bleibt erhalten',
  'git.rollback.deleteUntracked': 'Lokale Kopien nicht versionierter Dateien löschen',
  'git.rollback.deleteWarning':
    'Ausgewählte nicht versionierte und neu hinzugefügte Dateien werden von der Festplatte gelöscht. Das lässt sich nicht rückgängig machen.',
  'git.rollback.confirm': 'Verwerfen',
  'git.rollback.running': 'Wird verworfen...',
  'git.rollback.unsupported': 'Dieses Git-Backend kann keine Pfade zurücksetzen.',

  // Git context actions (toasts)
  'git.toast.notARepo': 'Dieser Ordner ist kein Git-Repository',
  'git.toast.otherProject': 'Zu Projekt {name} wechseln, um diese Git-Ansicht zu nutzen',
  'git.toast.noTarget': 'Datei oder Ordner auswählen, um sie zu Git hinzuzufügen',
  'git.toast.added': '{path} zum Git-Staging hinzugefügt',
  'git.toast.addedDetail': '{count, plural, one {# Datei vorgemerkt} other {# Dateien vorgemerkt}}',
  'git.toast.nothingToAdd': 'In {path} gibt es nichts hinzuzufügen',
  'git.toast.addFailed': 'Git Add für {path} fehlgeschlagen',
  'git.toast.nothingToRollback': 'Keine lokalen Änderungen in {path}',
  'git.toast.rollbackFailed': 'Verwerfen konnte nicht vorbereitet werden',
  'git.toast.rolledBack':
    '{count, plural, one {# Datei zurückgesetzt} other {# Dateien zurückgesetzt}}',
  'git.toast.rolledBackDeleted':
    '{count, plural, one {# lokale Datei gelöscht} other {# lokale Dateien gelöscht}}',
};
