import { I18nCatalog } from '../i18n.models';

/** Prompt 036: Compare with Clipboard (context menu, dialog, toasts, Rust limit errors). */
export const PL_COMPARE_CATALOG: I18nCatalog = {
  'compareClipboard.menu': 'Porównaj ze schowkiem',
  'compareClipboard.title': 'Schowek vs {file}',
  'compareClipboard.fromClipboard': 'Ze schowka',
  'compareClipboard.selectionFrom': 'Zaznaczenie z {file} ({folder})',
  'compareClipboard.selectionFromNoFolder': 'Zaznaczenie z {file}',
  'compareClipboard.fileInFolder': '{file} ({folder})',
  'compareClipboard.info':
    '{lines, plural, one {# linia} few {# linie} many {# linii} other {# linii}} · {size} · {eol}',
  'compareClipboard.eol.lf': 'LF',
  'compareClipboard.eol.crlf': 'CRLF',
  'compareClipboard.eol.cr': 'CR',
  'compareClipboard.eol.mixed': 'mieszane zakończenia linii',
  'compareClipboard.eol.none': 'brak znaku nowej linii',
  'compareClipboard.eol.mixedOnLoad': '{eol} (plik miał mieszane zakończenia linii przy otwarciu)',
  'compareClipboard.size.bytes': '{value} B',
  'compareClipboard.size.kib': '{value} KB',
  'compareClipboard.size.mib': '{value} MB',
  'compareClipboard.loading': 'Obliczanie różnic...',
  'compareClipboard.differences':
    '{count, plural, one {# różnica} few {# różnice} many {# różnic} other {# różnicy}}',
  'compareClipboard.position': 'Różnica {index} z {count}',
  'compareClipboard.identical': 'Zawartość jest identyczna',
  'compareClipboard.identicalEol':
    'Zawartość jest identyczna (różnią się tylko znaki końca linii: {left} vs. {right})',
  'compareClipboard.identicalIgnoring':
    'Zawartość jest identyczna (zignorowano różnice białych znaków lub wielkości liter)',
  'compareClipboard.diffFailed': 'Nie udało się obliczyć różnic: {detail}',
  'compareClipboard.diffRegion': 'Porównanie ze schowkiem',
  'compareClipboard.toast.empty': 'Schowek nie zawiera tekstu',
  'compareClipboard.toast.emptyDetail':
    'Najpierw skopiuj tekst. Obrazów i plików nie można porównywać.',
  'compareClipboard.toast.unavailable': 'Nie udało się odczytać schowka',
  'compareClipboard.toast.denied': 'Odmówiono dostępu do schowka',
  'compareClipboard.toast.deniedDetail':
    'System nie zezwolił aplikacji Dev Commander na odczyt schowka. W systemie macOS zezwól na to w Ustawienia systemowe > Prywatność i ochrona > Wklejanie z innych aplikacji, a następnie spróbuj ponownie.',
  'compareClipboard.busy': 'Odczytywanie schowka...',
  'compareClipboard.toast.noTextBuffer': 'W edytorze nie jest otwarty żaden plik tekstowy',
  'compareClipboard.toast.noTextBufferDetail':
    'Otwórz plik tekstowy, aby porównać go ze schowkiem.',
  'compareClipboard.toast.editorTooLarge': 'Tekst w edytorze jest zbyt duży do porównania',
  'compareClipboard.toast.clipboardTooLarge': 'Tekst w schowku jest zbyt duży do porównania',
  'compareClipboard.toast.tooLargeBytes':
    '{size} (limit {limit}). Zaznacz mniejszy fragment i spróbuj ponownie.',
  'compareClipboard.toast.tooManyLines':
    '{lines} linii (limit {limit}). Zaznacz mniejszy fragment i spróbuj ponownie.',
  'compareClipboard.toast.clipboardTooLargeBytes': '{size} (limit {limit}).',
  'compareClipboard.toast.clipboardTooManyLines': '{lines} linii (limit {limit}).',
  'compareClipboard.toast.failed': 'Porównanie ze schowkiem nie powiodło się',
  'errors.compare.tooLarge': 'Tekst jest zbyt duży do porównania ({size} B, limit {limit} B).',
  'errors.compare.tooManyLines':
    'Tekst ma zbyt wiele linii do porównania ({lines} linii, limit {limit}).',
  'errors.compare.documentChanged': 'Zawartość edytora zmieniła się od otwarcia porównania.',
  'errors.compare.readOnly': 'Plik jest tylko do odczytu i nie można go zmodyfikować.',
  'compareClipboard.applyToEditor': 'Zastosuj w edytorze',
  'compareClipboard.applying': 'Stosowanie...',
  'compareClipboard.applied': 'Zastosowano zmiany w edytorze',
  'compareClipboard.noChangesApplied': 'Nie zastosowano żadnych zmian',
  'compareClipboard.modified': 'Zmodyfikowano',
  'compareClipboard.applyHunkToRight': 'Zastosuj blok {index} ze schowka w edytorze',
  'compareClipboard.jumpToSource': 'Przejdź do źródła (F4)',
  'compareClipboard.syncScroll': 'Synchronizuj przewijanie',
  'compareClipboard.refresh': 'Odśwież',
  'compareClipboard.stale.title': 'Zawartość edytora uległa zmianie',
  'compareClipboard.stale.wholeDoc':
    'Stosowanie zmian jest wyłączone. Odśwież, aby porównać z najnowszą zawartością edytora.',
  'compareClipboard.stale.selection':
    'Porównywane zaznaczenie jest nieaktualne i nie można go już zastosować. Zamknij okno i rozpocznij nowe porównanie.',
  'compareClipboard.stale.jumpNote': 'Porównanie było nieaktualne; przeskoczono do linii {line}.',
  'compareClipboard.locked.readOnly':
    'Stosowanie zmian jest wyłączone: plik jest tylko do odczytu.',
  'compareClipboard.locked.readOnly.manualToggle':
    'Stosowanie zmian jest wyłączone: bufor jest zablokowany jako tylko do odczytu.',
  'compareClipboard.locked.readOnly.osPermission':
    'Stosowanie zmian jest wyłączone: plik jest tylko do odczytu na dysku.',
  'compareClipboard.locked.readOnly.libraryPath':
    'Stosowanie zmian jest wyłączone: pliki bibliotek są tylko do odczytu.',
  'compareClipboard.locked.readOnly.binaryAsset':
    'Stosowanie zmian jest wyłączone: zasoby binarne są tylko do odczytu.',
  'compareClipboard.locked.closed':
    'Stosowanie zmian jest wyłączone: plik został zamknięty w edytorze.',
  'compareClipboard.locked.noPermission':
    'Stosowanie zmian jest wyłączone: edycja w tym oknie nie jest dozwolona.',
  'compareClipboard.locked.multiRange':
    'Stosowanie zmian jest wyłączone: z powrotem można zapisać tylko pojedyncze zaznaczenie lub cały plik.',
  'compareClipboard.discard.title': 'Odrzucić zmiany?',
  'compareClipboard.discard.message':
    'W widoku porównania znajdują się niezastosowane zmiany. Odrzucić je i kontynuować?',
  'compareClipboard.discard.confirm': 'Odrzuć',
  'compareClipboard.applyFailed': 'Nie udało się zastosować zmian: {detail}',
};
