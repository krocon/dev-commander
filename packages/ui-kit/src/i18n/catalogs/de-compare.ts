import { I18nCatalog } from '../i18n.models';

/** Prompt 036: Mit Zwischenablage vergleichen (Kontextmenü, Dialog, Hinweise, Rust-Grenzfehler). */
export const DE_COMPARE_CATALOG: I18nCatalog = {
  'compareClipboard.menu': 'Mit Zwischenablage vergleichen',
  'compareClipboard.title': 'Zwischenablage vs. {file}',
  'compareClipboard.fromClipboard': 'Aus der Zwischenablage',
  'compareClipboard.selectionFrom': 'Auswahl aus {file} ({folder})',
  'compareClipboard.selectionFromNoFolder': 'Auswahl aus {file}',
  'compareClipboard.fileInFolder': '{file} ({folder})',
  'compareClipboard.info': '{lines, plural, one {# Zeile} other {# Zeilen}} · {size} · {eol}',
  'compareClipboard.eol.lf': 'LF',
  'compareClipboard.eol.crlf': 'CRLF',
  'compareClipboard.eol.cr': 'CR',
  'compareClipboard.eol.mixed': 'gemischte Zeilenenden',
  'compareClipboard.eol.none': 'kein Zeilenumbruch',
  'compareClipboard.eol.mixedOnLoad': '{eol} (Datei hatte beim Öffnen gemischte Zeilenenden)',
  'compareClipboard.size.bytes': '{value} B',
  'compareClipboard.size.kib': '{value} KB',
  'compareClipboard.size.mib': '{value} MB',
  'compareClipboard.loading': 'Unterschiede werden berechnet …',
  'compareClipboard.differences': '{count, plural, one {# Unterschied} other {# Unterschiede}}',
  'compareClipboard.position': 'Unterschied {index} von {count}',
  'compareClipboard.identical': 'Inhalte sind identisch',
  'compareClipboard.identicalEol':
    'Inhalte sind identisch (nur die Zeilenenden unterscheiden sich: {left} vs. {right})',
  'compareClipboard.identicalIgnoring':
    'Inhalte sind identisch (Unterschiede in Leerraum oder Groß-/Kleinschreibung ignoriert)',
  'compareClipboard.diffFailed': 'Die Unterschiede konnten nicht berechnet werden: {detail}',
  'compareClipboard.diffRegion': 'Vergleich mit der Zwischenablage',
  'compareClipboard.toast.empty': 'Die Zwischenablage enthält keinen Text',
  'compareClipboard.toast.emptyDetail':
    'Kopieren Sie zuerst einen Text. Bilder und Dateien lassen sich nicht vergleichen.',
  'compareClipboard.toast.unavailable': 'Die Zwischenablage konnte nicht gelesen werden',
  'compareClipboard.toast.denied': 'Der Zugriff auf die Zwischenablage wurde verweigert',
  'compareClipboard.toast.deniedDetail':
    'Das System hat Dev Commander das Lesen der Zwischenablage nicht erlaubt. Unter macOS den Zugriff in den Systemeinstellungen unter Datenschutz & Sicherheit (Einsetzen aus anderen Apps) erlauben und erneut versuchen.',
  'compareClipboard.busy': 'Zwischenablage wird gelesen …',
  'compareClipboard.toast.noTextBuffer': 'Im Editor ist keine Textdatei geöffnet',
  'compareClipboard.toast.noTextBufferDetail':
    'Öffnen Sie eine Textdatei, um sie mit der Zwischenablage zu vergleichen.',
  'compareClipboard.toast.editorTooLarge': 'Der Editor-Text ist zu groß für einen Vergleich',
  'compareClipboard.toast.clipboardTooLarge':
    'Der Text in der Zwischenablage ist zu groß für einen Vergleich',
  'compareClipboard.toast.tooLargeBytes':
    '{size} (Grenze {limit}). Wählen Sie einen kleineren Abschnitt aus und versuchen Sie es erneut.',
  'compareClipboard.toast.tooManyLines':
    '{lines} Zeilen (Grenze {limit}). Wählen Sie einen kleineren Abschnitt aus und versuchen Sie es erneut.',
  'compareClipboard.toast.clipboardTooLargeBytes': '{size} (Grenze {limit}).',
  'compareClipboard.toast.clipboardTooManyLines': '{lines} Zeilen (Grenze {limit}).',
  'compareClipboard.toast.failed': 'Vergleich mit der Zwischenablage fehlgeschlagen',
  'errors.compare.tooLarge':
    'Der Text ist zu groß für einen Vergleich ({size} Bytes, Grenze {limit} Bytes).',
  'errors.compare.tooManyLines':
    'Der Text hat zu viele Zeilen für einen Vergleich ({lines} Zeilen, Grenze {limit}).',
  'errors.compare.documentChanged':
    'Der Editor-Inhalt hat sich seit dem Öffnen des Vergleichs geändert.',
  'errors.compare.readOnly': 'Die Datei ist schreibgeschützt und kann nicht geändert werden.',
  'compareClipboard.applyToEditor': 'In den Editor übernehmen',
  'compareClipboard.applying': 'Wird übernommen …',
  'compareClipboard.applied': 'Änderungen in den Editor übernommen',
  'compareClipboard.noChangesApplied': 'Keine Änderungen übernommen',
  'compareClipboard.modified': 'Geändert',
  'compareClipboard.applyHunkToRight':
    'Block {index} aus der Zwischenablage in den Editor übernehmen',
  'compareClipboard.jumpToSource': 'Zur Quelle springen (F4)',
  'compareClipboard.syncScroll': 'Synchron scrollen',
  'compareClipboard.refresh': 'Aktualisieren',
  'compareClipboard.stale.title': 'Der Editor-Inhalt hat sich geändert',
  'compareClipboard.stale.wholeDoc':
    'Das Übernehmen ist deaktiviert. Aktualisieren Sie den Vergleich, um den aktuellen Editor-Inhalt zu laden.',
  'compareClipboard.stale.selection':
    'Der verglichene Ausschnitt ist veraltet und kann nicht mehr übernommen werden. Schließen Sie den Dialog und starten Sie einen neuen Vergleich.',
  'compareClipboard.stale.jumpNote': 'Der Vergleich war veraltet; zu Zeile {line} gesprungen.',
  'compareClipboard.locked.readOnly': 'Übernehmen ist deaktiviert: Die Datei ist schreibgeschützt.',
  'compareClipboard.locked.readOnly.manualToggle':
    'Übernehmen ist deaktiviert: Der Puffer ist als schreibgeschützt gesperrt.',
  'compareClipboard.locked.readOnly.osPermission':
    'Übernehmen ist deaktiviert: Die Datei ist auf dem Datenträger schreibgeschützt.',
  'compareClipboard.locked.readOnly.libraryPath':
    'Übernehmen ist deaktiviert: Bibliotheksdateien sind schreibgeschützt.',
  'compareClipboard.locked.readOnly.binaryAsset':
    'Übernehmen ist deaktiviert: Binärdateien sind schreibgeschützt.',
  'compareClipboard.locked.closed':
    'Übernehmen ist deaktiviert: Die Datei wurde im Editor geschlossen.',
  'compareClipboard.locked.noPermission':
    'Übernehmen ist deaktiviert: Übernehmen ist in diesem Fenster nicht erlaubt.',
  'compareClipboard.locked.multiRange':
    'Übernehmen ist deaktiviert: Nur eine einzelne Auswahl oder die gesamte Datei kann übernommen werden.',
  'compareClipboard.discard.title': 'Änderungen verwerfen?',
  'compareClipboard.discard.message':
    'Es gibt nicht übernommene Änderungen in der Vergleichsansicht. Verwerfen und fortfahren?',
  'compareClipboard.discard.confirm': 'Verwerfen',
  'compareClipboard.applyFailed': 'Änderungen konnten nicht übernommen werden: {detail}',
};
