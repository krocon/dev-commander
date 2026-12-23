import { I18nCatalog } from '../i18n.models';

/** Prompt 036: Compare with Clipboard (context menu, dialog, toasts, Rust limit errors). */
export const RU_COMPARE_CATALOG: I18nCatalog = {
  'compareClipboard.menu': 'Сравнить с буфером обмена',
  'compareClipboard.title': 'Буфер обмена и {file}',
  'compareClipboard.fromClipboard': 'Из буфера обмена',
  'compareClipboard.selectionFrom': 'Выделение из {file} ({folder})',
  'compareClipboard.selectionFromNoFolder': 'Выделение из {file}',
  'compareClipboard.fileInFolder': '{file} ({folder})',
  'compareClipboard.info':
    '{lines, plural, one {# строка} few {# строки} many {# строк} other {# строки}} · {size} · {eol}',
  'compareClipboard.eol.lf': 'LF',
  'compareClipboard.eol.crlf': 'CRLF',
  'compareClipboard.eol.cr': 'CR',
  'compareClipboard.eol.mixed': 'смешанные концы строк',
  'compareClipboard.eol.none': 'без переноса строки',
  'compareClipboard.eol.mixedOnLoad': '{eol} (при открытии в файле были смешанные концы строк)',
  'compareClipboard.size.bytes': '{value} Б',
  'compareClipboard.size.kib': '{value} КБ',
  'compareClipboard.size.mib': '{value} МБ',
  'compareClipboard.loading': 'Вычисление различий...',
  'compareClipboard.differences':
    '{count, plural, one {# отличие} few {# отличия} many {# отличий} other {# отличия}}',
  'compareClipboard.position': 'Отличие {index} из {count}',
  'compareClipboard.identical': 'Содержимое идентично',
  'compareClipboard.identicalEol':
    'Содержимое идентично (отличаются только концы строк: {left} и {right})',
  'compareClipboard.identicalIgnoring':
    'Содержимое идентично (различия в пробелах или регистре игнорируются)',
  'compareClipboard.diffFailed': 'Не удалось вычислить различия: {detail}',
  'compareClipboard.diffRegion': 'Сравнение с буфером обмена',
  'compareClipboard.toast.empty': 'В буфере обмена нет текста',
  'compareClipboard.toast.emptyDetail':
    'Сначала скопируйте текст. Изображения и файлы сравнивать нельзя.',
  'compareClipboard.toast.unavailable': 'Не удалось прочитать буфер обмена',
  'compareClipboard.toast.denied': 'Доступ к буферу обмена запрещён',
  'compareClipboard.toast.deniedDetail':
    'Система запретила Dev Commander чтение буфера обмена. В macOS разрешите доступ в разделе «Системные настройки» > «Конфиденциальность и безопасность» > «Вставка из других приложений», затем повторите попытку.',
  'compareClipboard.busy': 'Чтение буфера обмена...',
  'compareClipboard.toast.noTextBuffer': 'В редакторе не открыт текстовый файл',
  'compareClipboard.toast.noTextBufferDetail':
    'Откройте текстовый файл, чтобы сравнить его с буфером обмена.',
  'compareClipboard.toast.editorTooLarge': 'Текст в редакторе слишком велик для сравнения',
  'compareClipboard.toast.clipboardTooLarge': 'Текст в буфере обмена слишком велик для сравнения',
  'compareClipboard.toast.tooLargeBytes':
    '{size} (лимит — {limit}). Выделите меньший фрагмент и повторите попытку.',
  'compareClipboard.toast.tooManyLines':
    'Строк: {lines} (лимит — {limit}). Выделите меньший фрагмент и повторите попытку.',
  'compareClipboard.toast.clipboardTooLargeBytes': '{size} (лимит — {limit}).',
  'compareClipboard.toast.clipboardTooManyLines': 'Строк: {lines} (лимит — {limit}).',
  'compareClipboard.toast.failed': 'Ошибка сравнения с буфером обмена',
  'errors.compare.tooLarge':
    'Текст слишком велик для сравнения ({size} байт, лимит — {limit} байт).',
  'errors.compare.tooManyLines':
    'В тексте слишком много строк для сравнения (строк: {lines}, лимит — {limit}).',
  'errors.compare.documentChanged': 'Содержимое редактора изменилось после открытия сравнения.',
  'errors.compare.readOnly': 'Файл открыт только для чтения и не может быть изменён.',
  'compareClipboard.applyToEditor': 'Применить к редактору',
  'compareClipboard.applying': 'Применение...',
  'compareClipboard.applied': 'Изменения применены к редактору',
  'compareClipboard.noChangesApplied': 'Изменения не применены',
  'compareClipboard.modified': 'Изменён',
  'compareClipboard.applyHunkToRight': 'Применить блок {index} из буфера обмена в редактор',
  'compareClipboard.jumpToSource': 'Перейти к источнику (F4)',
  'compareClipboard.syncScroll': 'Синхронизировать прокрутку',
  'compareClipboard.refresh': 'Обновить',
  'compareClipboard.stale.title': 'Содержимое редактора изменилось',
  'compareClipboard.stale.wholeDoc':
    'Применение изменений отключено. Обновите сравнение, чтобы сопоставить с актуальным текстом редактора.',
  'compareClipboard.stale.selection':
    'Сравниваемое выделение устарело и больше не может быть применено. Закройте диалог и начните новое сравнение.',
  'compareClipboard.stale.jumpNote': 'Сравнение устарело; выполнен переход к строке {line}.',
  'compareClipboard.locked.readOnly':
    'Применение изменений отключено: файл доступен только для чтения.',
  'compareClipboard.locked.readOnly.manualToggle':
    'Применение изменений отключено: буфер заблокирован в режиме только для чтения.',
  'compareClipboard.locked.readOnly.osPermission':
    'Применение изменений отключено: файл на диске доступен только для чтения.',
  'compareClipboard.locked.readOnly.libraryPath':
    'Применение изменений отключено: файлы библиотек доступны только для чтения.',
  'compareClipboard.locked.readOnly.binaryAsset':
    'Применение изменений отключено: двоичные ресурсы доступны только для чтения.',
  'compareClipboard.locked.closed': 'Применение изменений отключено: файл был закрыт в редакторе.',
  'compareClipboard.locked.noPermission':
    'Применение изменений отключено: редактирование в этом окне запрещено.',
  'compareClipboard.locked.multiRange':
    'Применение изменений отключено: записать обратно можно только одно выделение или весь файл целиком.',
  'compareClipboard.discard.title': 'Отменить изменения?',
  'compareClipboard.discard.message':
    'В окне сравнения есть неприменённые изменения. Отменить их и продолжить?',
  'compareClipboard.discard.confirm': 'Отменить изменения',
  'compareClipboard.applyFailed': 'Не удалось применить изменения: {detail}',
};
