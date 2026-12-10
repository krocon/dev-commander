import { I18nCatalog } from '../i18n.models';

export const DE_SETTINGS_CATALOG: I18nCatalog = {
  // Settings Dialog Shell
  'settings.title': 'Einstellungen',
  'settings.categoriesAria': 'Einstellungskategorien',
  'settings.searchLabel': 'Einstellungen durchsuchen',
  'settings.searchPlaceholder': 'Einstellungen suchen...',
  'settings.clearSearchAria': 'Einstellungssuche leeren',
  'settings.matchingPages':
    '{count, plural, =0 {Keine passenden Seiten} one {Passende Seite: #} other {Passende Seiten: #}}',
  'settings.hierarchyAria': 'Einstellungshierarchie',
  'settings.noMatches': 'Keine Einstellungen passen zu „{query}“.',
  'settings.pageAria': 'Einstellungsseite',
  'settings.historyAria': 'Seitenverlauf',
  'settings.backAria': 'Zurück zur vorherigen Einstellungsseite',
  'settings.forwardAria': 'Vorwärts zur nächsten Einstellungsseite',
  'settings.breadcrumbAria': 'Einstellungspfad',
  'settings.unsavedChanges': 'Ungespeicherte Änderungen',

  // Settings Tree Labels & Bilingual Search Keywords
  'settings.tree.appearance': 'Darstellung & Verhalten',
  'settings.tree.settings-sync': 'Einstellungen synchronisieren',
  'settings.tree.keymap': 'Tastenkürzel (Keymap)',
  'settings.tree.editor-general': 'Editor',
  'settings.tree.editor-code-completion': 'Code-Vervollständigung',
  'settings.tree.editor-postfix-completion': 'Postfix-Vervollständigung',
  'settings.tree.editor-live-templates': 'Live-Vorlagen',
  'settings.tree.editor-tabs': 'Editor-Tabs',
  'settings.tree.editor-appearance': 'Darstellung',
  'settings.tree.editor-color-scheme': 'Farbschema',
  'settings.tree.version-control': 'Versionskontrolle',
  'settings.tree.directories': 'Verzeichnisse',
  'settings.tree.build-deployment': 'Erstellen, Ausführen, Bereitstellen',
  'settings.tree.languages-frameworks': 'Sprachen & Frameworks',
  'settings.tree.languages-python': 'Python',
  'settings.tree.languages-java': 'Java',
  'settings.tree.tools': 'Werkzeuge',
  'settings.tree.updates-privacy': 'Updates & Datenschutz',

  'settings.kw.appearance':
    'sprache deutsch englisch design farbschema dunkel hell schriftart zoom barrierefreiheit einrichtungsassistent',
  'settings.kw.settings-sync':
    'synchronisieren profil export import git ordner sicherung konflikt geheimnisse',
  'settings.kw.keymap': 'tastenkürzel tastaturbelegung shortcut kurzbefehl webstorm vscode',
  'settings.kw.editor-general': 'editor allgemein zeilenumbruch rechtschreibung vim scrollen',
  'settings.kw.editor-code-completion': 'vervollständigung autovervollständigung inline fim ollama',
  'settings.kw.editor-postfix-completion': 'postfix vorlagen erweiterung',
  'settings.kw.editor-live-templates': 'live-vorlagen code-schnipsel snippets',
  'settings.kw.editor-tabs': 'tabs reiter anheften limit',
  'settings.kw.editor-appearance': 'zeilennummern leerzeichen cursor sticky scroll',
  'settings.kw.editor-color-scheme': 'farbschema syntax hervorhebung farben',
  'settings.kw.version-control': 'git versionskontrolle vergleich blame zusammenführen',
  'settings.kw.directories': 'verzeichnisse ordner ausschließen quellordner',
  'settings.kw.build-deployment': 'erstellen ausführen bereitstellen docker',
  'settings.kw.languages-frameworks': 'sprachen frameworks typescript rust node lsp',
  'settings.kw.languages-python': 'python umgebung interpreter ruff',
  'settings.kw.languages-java': 'java jdk maven gradle',
  'settings.kw.tools': 'werkzeuge terminal shell docker ki',
  'settings.kw.updates-privacy': 'aktualisierungen datenschutz absturzbericht telemetrie',

  // Appearance Page (Language + Theme + Setup Wizard)
  'settings.appearance.language': 'Sprache:',
  'settings.appearance.languageAuto': 'Automatisch (System: {osLocale})',
  'settings.appearance.languageEn': 'English (Englisch)',
  'settings.appearance.languageDe': 'Deutsch',
  'settings.appearance.languageHelp':
    'Wird sofort in Menüs, Dialogen und Panels ohne Neustart übernommen.',
  'settings.appearance.theme': 'Design (Theme):',
  'settings.appearance.lightThemes': 'Helle Themes',
  'settings.appearance.darkThemes': 'Dunkle Themes',
  'settings.appearance.syncWithOs': 'Mit System synchronisieren',
  'settings.appearance.editorScheme': 'Editor-Farbschema:',
  'settings.appearance.matchIdeTheme': 'An IDE-Theme anpassen',
  'settings.appearance.iconTheme': 'Symbol-Theme:',
  'settings.appearance.toolStripe': 'Werkzeugleiste:',
  'settings.appearance.iconsAndLabels': 'Symbole + Beschriftung',
  'settings.appearance.iconsOnly': 'Nur Symbole',
  'settings.appearance.diffToolBg': 'Abgesetzter Hintergrund für Werkzeugfenster',
  'settings.appearance.diffToolBgHelp':
    'Verwendet einen eigenen Oberflächenton für seitliche Werkzeugfenster im Vergleich zum Editor.',
  'settings.appearance.accessibility': 'Barrierefreiheit',
  'settings.appearance.zoom': 'Zoom:',
  'settings.appearance.runOnboarding': 'Einrichtungsassistent & Editor-Import starten...',

  // Settings Sync Page
  'settingsSync.heading': 'Einstellungen synchronisieren (Ohne Cloud, ohne Geheimnisse)',
  'settingsSync.intro':
    'Exportieren Sie portable Profile oder synchronisieren Sie Einstellungen über Ihr eigenes Git-Repository oder einen Cloud-Ordner. API-Schlüssel, Tokens, Passwörter und SSH-Passphrases werden NIEMALS exportiert oder synchronisiert.',
  'settingsSync.secretBadge':
    'Keine-Geheimnisse-Garantie: API-Schlüssel & Tokens werden immer entfernt',
  'settingsSync.modeLegend': 'Synchronisierungs-Backend',
  'settingsSync.mode.disabled': 'Deaktiviert (nur manueller Export/Import)',
  'settingsSync.mode.folder':
    'Lokaler oder Cloud-Laufwerk-Ordner (iCloud, Dropbox, Nextcloud, OneDrive)',
  'settingsSync.mode.git': 'Eigenes Git-Repository (HTTPS, SSH oder lokales Bare-Repo)',
  'settingsSync.folderPathLabel': 'Synchronisierungsordner:',
  'settingsSync.folderPathPlaceholder': '/pfad/zum/cloud-laufwerk/dev-commander-sync',
  'settingsSync.gitUrlLabel': 'Git-Repository-URL:',
  'settingsSync.gitUrlPlaceholder': 'https://github.com/ihr-konto/dev-commander-settings.git',
  'settingsSync.gitBranchLabel': 'Branch:',
  'settingsSync.deviceLabel': 'Gerätebezeichnung:',
  'settingsSync.deviceLabelPlaceholder': 'Arbeits-Laptop',
  'settingsSync.saveConfig': 'Sync-Konfiguration speichern',
  'settingsSync.syncNow': 'Jetzt synchronisieren',
  'settingsSync.syncing': 'Synchronisiere...',
  'settingsSync.lastSync': 'Zuletzt synchronisiert: {time}',
  'settingsSync.neverSynced': 'Noch nicht synchronisiert',
  'settingsSync.portableHeading': 'Portabler Profil-Export & -Import',
  'settingsSync.exportJsonBtn': 'Geheimnisfreies Profil-JSON erzeugen',
  'settingsSync.exportFileBtn': 'Profil als Datei exportieren...',
  'settingsSync.importJsonBtn': 'Profil aus JSON importieren',
  'settingsSync.importFileBtn': 'Profil aus Datei importieren...',
  'settingsSync.importJsonPlaceholder':
    'Fügen Sie hier ein Dev-Commander-Profil-JSON ein, um es zu prüfen oder zu importieren...',
  'settingsSync.secretAudit':
    '{count, plural, =0 {0 Geheimnisse enthalten (geprüft sauber)} one {1 geheimes Feld vor Export entfernt} other {# geheime Felder vor Export entfernt}}',
  'settingsSync.conflictTitle': 'Synchronisierungskonflikt erkannt',
  'settingsSync.conflictSummary':
    'Sowohl lokale Einstellungen als auch das entfernte Profil wurden seit der letzten Synchronisierung geändert. Prüfen Sie die Unterschiede im Diff-Viewer und wählen Sie die Auflösung.',
  'settingsSync.openDiffBtn': 'Konflikt im Diff-Viewer öffnen',
  'settingsSync.resolveLocalBtn': 'Lokal behalten',
  'settingsSync.resolveRemoteBtn': 'Entfernt übernehmen',
  'settingsSync.status.upToDate': 'Die Einstellungen sind bereits auf dem neuesten Stand.',
  'settingsSync.status.pushed': 'Lokale Einstellungen wurden zum Sync-Ziel übertragen.',
  'settingsSync.status.pulled': 'Entfernte Einstellungen wurden abgerufen und lokal übernommen.',
  'settingsSync.status.conflict': 'Konflikt zwischen lokalen und entfernten Einstellungen erkannt.',
  'settingsSync.status.disabled': 'Die Einstellungs-Synchronisierung ist deaktiviert.',
  'settingsSync.status.resolvedLocal': 'Konflikt durch Behalten der lokalen Einstellungen gelöst.',
  'settingsSync.status.resolvedRemote':
    'Konflikt durch Übernahme der entfernten Einstellungen gelöst.',
  'settingsSync.status.resolvedMerged': 'Konflikt mit zusammengeführten Einstellungen gelöst.',

  // Onboarding Wizard (5 Steps)
  'onboarding.title': 'Willkommen bei Dev Commander — Einrichtungsassistent',
  'onboarding.stepIndicator': 'Schritt {current} von {total}',
  'onboarding.stepsAria': 'Einrichtungsschritte',
  'onboarding.step.language': 'Sprache',
  'onboarding.step.import': 'Editor-Import',
  'onboarding.step.keymap': 'Tastenkürzel',
  'onboarding.step.ai': 'KI-Einrichtung',
  'onboarding.step.summary': 'Fertig',

  'onboarding.lang.heading': 'Oberflächensprache wählen',
  'onboarding.lang.subtitle':
    'Aus Ihrem Betriebssystem erkannt ({osLocale}). Die Sprache lässt sich jederzeit live wechseln.',
  'onboarding.lang.legend': 'Oberflächensprache',

  'onboarding.import.heading': 'Von einem anderen Editor umsteigen',
  'onboarding.import.subtitle':
    'Übernehmen Sie Einstellungen, Theme, Tastenkürzel, Snippets, MCP-Server und KI-Regeln. Vor jedem Import sehen Sie eine ehrliche Vorschau.',
  'onboarding.import.detected': 'Installiert',
  'onboarding.import.notDetected': 'Nicht erkannt',
  'onboarding.import.customPathLabel': 'Optionaler eigener Konfigurationsordner:',
  'onboarding.import.customPathPlaceholder': 'Leer lassen für automatisch erkannten Pfad',
  'onboarding.import.previewBtn': 'Prüfen & Vorschau anzeigen',
  'onboarding.import.applyBtn': 'Ausgewählte Einträge übernehmen',
  'onboarding.import.willImportHeading': 'Wird übernommen',
  'onboarding.import.willNotImportHeading': 'Wird NICHT übernommen (ehrliche Grenzen)',
  'onboarding.import.nothingFound':
    'Für {editor} wurden keine Konfigurationsdateien gefunden. Sie können oben einen eigenen Pfad angeben oder diesen Schritt überspringen.',
  'onboarding.import.appliedToast':
    '{count, plural, =0 {0 Kategorien} one {# Kategorie} other {# Kategorien}} aus {editor} übernommen.',
  'onboarding.import.cat.theme': 'Farbschema / Theme',
  'onboarding.import.cat.settings': 'Editor-Einstellungen',
  'onboarding.import.cat.keymap': 'Eigene Tastenkürzel',
  'onboarding.import.cat.snippets': 'Code-Snippets / Live-Vorlagen',
  'onboarding.import.cat.mcp': 'MCP-Server (ohne Geheimnisse)',
  'onboarding.import.cat.rules': 'KI-Regeln (.cursorrules / AGENTS.md)',
  'onboarding.skip.jsExtensions':
    'JavaScript-/Node-Erweiterungen anderer Editoren laufen nicht direkt; nutzen Sie stattdessen Dev-Commander-WASM-Erweiterungen oder integrierte Sprachpakete.',
  'onboarding.skip.jetbrainsPlugins':
    'JVM-/IntelliJ-Plugins können nicht importiert werden; Dev Commander bietet native integrierte Werkzeuge und WASM-Erweiterungen.',
  'onboarding.skip.secretsStripped':
    'API-Schlüssel, Auth-Tokens und Passwörter werden aus Sicherheitsgründen niemals automatisch importiert.',
  'onboarding.skip.unmappedSettings':
    'Editorspezifische interne Einstellungen ohne Entsprechung in Dev Commander werden übersprungen.',
  'onboarding.skip.unsafeMcpServer':
    'MCP-Server mit Shell-Interpretern oder unsicheren Nicht-HTTPS-URLs wurden aus Sicherheitsgründen übersprungen.',
  'onboarding.skip.workspaceMcpNeedsApproval':
    'Arbeitsbereichs-lokale MCP-Server werden niemals global übernommen und erfordern eine separate Projekt-Freigabe.',

  'onboarding.keymap.heading': 'Tastenkürzel-Vorlage wählen',
  'onboarding.keymap.subtitle':
    'Jedes einzelne Tastenkürzel lässt sich später unter Einstellungen > Tastenkürzel anpassen.',
  'onboarding.keymap.legend': 'Tastenkürzel-Vorlage',
  'onboarding.keymap.webstormMac': 'WebStorm / IntelliJ (macOS)',
  'onboarding.keymap.webstormWin': 'WebStorm / IntelliJ (Windows / Linux)',
  'onboarding.keymap.vscode': 'VS-Code-kompatibel',
  'onboarding.keymap.dcDefault': 'Dev Commander Standard',

  'onboarding.ai.heading': 'Lokale Modelle, ACP-Agenten & KI-Schlüssel',
  'onboarding.ai.subtitle':
    'Dev Commander funktioniert vollständig offline ohne KI oder verbindet sich mit lokalen Modellen, CLI-Agenten und Ihren eigenen Provider-Schlüsseln.',
  'onboarding.ai.localModelsHeading': 'Erkannte lokale Modelle (Ollama / LM Studio)',
  'onboarding.ai.noLocalModels':
    'Keine lokale Ollama- (127.0.0.1:11434) oder LM-Studio-Instanz (127.0.0.1:1234) erkannt.',
  'onboarding.ai.acpHeading': 'Erkannte ACP-Coding-Agenten',
  'onboarding.ai.acpInstalled': 'Installiert',
  'onboarding.ai.acpNotInstalled': 'Nicht installiert',
  'onboarding.ai.keysHeading': 'Optionaler Provider-API-Schlüssel (nur OS-Schlüsselbund)',
  'onboarding.ai.keysNotice':
    'Schlüssel werden ausschließlich im Betriebssystem-Schlüsselbund gespeichert und NIEMALS exportiert oder synchronisiert.',
  'onboarding.ai.providerLabel': 'Anbieter:',
  'onboarding.ai.apiKeyLabel': 'API-Schlüssel:',
  'onboarding.ai.apiKeyPlaceholder': 'API-Schlüssel einfügen (nur lokaler Schlüsselbund)',
  'onboarding.ai.saveKeyBtn': 'Schlüssel im Schlüsselbund speichern',
  'onboarding.ai.keySaved': 'API-Schlüssel sicher im OS-Schlüsselbund gespeichert.',

  'onboarding.summary.heading': 'Alles ist eingerichtet',
  'onboarding.summary.subtitle':
    'Sie können diesen Assistenten jederzeit erneut über Hilfe > Einrichtungsassistent & Editor-Import oder Einstellungen > Darstellung öffnen.',
  'onboarding.summary.languageRow': 'Oberflächensprache',
  'onboarding.summary.keymapRow': 'Tastenkürzel-Vorlage',
  'onboarding.summary.importRow': 'Editor-Import',
  'onboarding.summary.notImported': 'Übersprungen (jederzeit nachholbar)',
};
