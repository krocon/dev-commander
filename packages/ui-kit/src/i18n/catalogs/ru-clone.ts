import { I18nCatalog } from '../i18n.models';

/** Prompt 034: Clone Repository dialog, clone errors, clone folder grants. */
export const RU_CLONE_CATALOG: I18nCatalog = {
  'clone.title': 'Клонировать репозиторий',
  'clone.sources': 'Источники',
  'clone.source.repositoryUrl': 'URL репозитория',
  'clone.versionControl': 'Система контроля версий:',
  'clone.versionControlAria': 'Система контроля версий',
  'clone.url': 'URL:',
  'clone.url.showHistory': 'Показать недавние URL',
  'clone.url.history': 'Недавние URL репозиториев',
  'clone.url.historyEmpty': 'Нет недавних URL',
  'clone.url.clearHistory': 'Очистить историю',
  'clone.url.required': 'Введите URL репозитория для клонирования.',
  'clone.url.credentialsWarning':
    'URL содержит учётные данные. Git сохраняет их в .git/config клона; используйте помощник учётных данных или SSH.',
  'clone.url.unencrypted': 'Незашифрованное соединение: данные передаются без шифрования.',
  'clone.into': 'Клонировать в:',
  'clone.pickDirectory': 'Выбрать папку для клонирования',
  'clone.destination.required': 'Укажите папку для клонирования.',
  'clone.destination.notEmpty': 'Целевая папка уже существует и не пуста.',
  'clone.destination.parentMissing':
    'Родительская папка не существует. Можно создать не более одного недостающего уровня папок.',
  'clone.destination.parentNotWritable': 'Родительская папка недоступна для записи.',
  'clone.destination.invalid': 'Некорректная целевая папка.',
  'clone.destination.needsAuthorization':
    'При клонировании потребуется разрешение на запись в {path}.',
  'clone.shallow.prefix': 'Неглубокое клонирование с историей, ограниченной',
  'clone.shallow.suffix': 'коммитами',
  'clone.shallow.invalid': 'Введите целое число коммитов от 1 до 1000000.',
  'clone.progressAria': 'Ход клонирования',
  'clone.phase.authorizing': 'Ожидание вашего разрешения...',
  'clone.phase.connecting': 'Подключение...',
  'clone.phase.counting': 'Подсчёт объектов...',
  'clone.phase.compressing': 'Сжатие объектов...',
  'clone.phase.receiving': 'Получение объектов...',
  'clone.phase.resolving': 'Обработка дельт...',
  'clone.phase.checkingOut': 'Распаковка файлов...',
  'clone.phase.done': 'Готово',
  'clone.clone': 'Клонировать',
  'clone.cancelClone': 'Отменить клонирование',
  'clone.cancelling': 'Отмена...',
  'clone.leftover.changed':
    'Клонирование остановлено. Путь {path} изменился во время клонирования (например, был заменён ссылкой) и остался нетронутым.',
  'clone.leftover.foreign':
    'Клонирование остановлено. Папка {path} сохранена, так как содержит файлы, не относящиеся к этому клонированию.',
  'clone.leftover.changedAfterGitCleanup':
    'Клонирование не удалось. Путь {path} изменился во время клонирования (например, был заменён ссылкой). Перед остановкой Git удалил свои файлы по имени; Dev Commander больше не изменял эту папку. Проверьте папку и куда она ведёт.',
  'clone.leftover.failed': 'Клонирование остановлено, но не удалось очистить {path}.',
  'clone.cancelled': 'Клонирование отменено. Временные файлы удалены.',
  'clone.authorize.declined':
    'Клонирование в {path} не было разрешено. Выберите другую папку или разрешите доступ при запросе.',
  'clone.confirmClose.message':
    'Клонирование ещё выполняется. Отменить его и закрыть диалог или продолжить?',
  'clone.confirmClose.cancelAndClose': 'Отменить клонирование и закрыть',
  'clone.confirmClose.continue': 'Продолжить клонирование',
  'clone.done.title': 'Репозиторий клонирован.',
  'clone.done.question': 'Открыть его вместо текущего проекта или подключить к рабочей области?',
  'clone.done.open': 'Открыть',
  'clone.done.attach': 'Подключить к рабочей области',
  'clone.toast.cloned': 'Клонировано в {path}',
  'clone.failure.authenticationFailed': 'Ошибка аутентификации',
  'clone.failure.authenticationFailed.hint':
    'Git не смог выполнить вход. Настройте помощник учётных данных (HTTPS) или добавьте ключ в SSH-агент и повторите попытку. Сервисы хостинга также запрашивают вход, если репозиторий не существует.',
  'clone.failure.hostKeyVerificationFailed': 'Ошибка проверки ключа хоста',
  'clone.failure.hostKeyVerificationFailed.hint':
    'Сервер отсутствует в known_hosts или его ключ изменился. Подключитесь один раз через ssh в терминале и проверьте отпечаток ключа.',
  'clone.failure.repositoryNotFound': 'Репозиторий не найден',
  'clone.failure.repositoryNotFound.hint':
    'Проверьте URL. Приватные репозитории также возвращают эту ошибку, если у вас нет прав на чтение.',
  'clone.failure.networkUnreachable': 'Сервер недоступен',
  'clone.failure.networkUnreachable.hint':
    'Проверьте имя хоста, сетевое подключение и настройки прокси.',
  'clone.failure.destinationNotEmpty': 'Целевая папка не пуста',
  'clone.failure.destinationNotEmpty.hint': 'Выберите новую или пустую папку.',
  'clone.failure.invalidUrl': 'Неподдерживаемый URL',
  'clone.failure.invalidUrl.hint':
    'Используйте URL формата https://, ssh://, git:// или user@host:path.',
  'clone.failure.gitNotInstalled': 'Git не установлен',
  'clone.failure.gitNotInstalled.hint': 'Установите Git и убедитесь, что он добавлен в PATH.',
  'clone.failure.cancelled': 'Клонирование отменено',
  'clone.failure.cancelled.hint': 'Временные файлы удалены.',
  'clone.failure.other': 'Ошибка клонирования',
  'clone.failure.other.hint': 'Git вернул приведённое ниже сообщение.',
  'clone.grants.title': 'Папки, разрешённые для клонирования',
  'clone.grants.hint':
    'Репозитории можно клонировать в эти папки (только в новые или пустые подпапки). Это не является доверием рабочей области.',
  'clone.grants.empty': 'Папки для клонирования ещё не разрешены.',
  'clone.grants.revoke': 'Отозвать',
  'clone.grants.revokeAria': 'Отозвать разрешение на клонирование в {path}',
  'project.cloneRepository': 'Клонировать репозиторий...',
  'settings.vcs.cloneDirectory': 'Папка клонирования по умолчанию:',
  'settings.vcs.cloneDirectoryPlaceholder':
    'Автоматически: родительская папка открытого проекта, иначе ~/DevCommanderProjects',
  'settings.vcs.cloneDirectoryPick': 'Выбрать папку клонирования по умолчанию',
  'errors.clone.authenticationFailed': 'Ошибка аутентификации: {detail}',
  'errors.clone.hostKeyVerificationFailed': 'Ошибка проверки ключа хоста: {detail}',
  'errors.clone.repositoryNotFound': 'Репозиторий не найден: {detail}',
  'errors.clone.networkUnreachable': 'Сервер недоступен: {detail}',
  'errors.clone.destinationNotEmpty': 'Целевая папка не пуста.',
  'errors.clone.invalidUrl': 'Неподдерживаемый URL репозитория: {detail}',
  'errors.clone.gitNotInstalled': 'Git не установлен или отсутствует в PATH.',
  'errors.clone.cancelled': 'Клонирование отменено.',
  'errors.clone.other': 'Ошибка клонирования: {detail}',
  'errors.clone.destinationNotAuthorized':
    'Клонирование в {path} ещё не разрешено. Выберите папку кнопкой выбора папки или разрешите доступ при запросе.',
  'errors.clone.depth':
    'Глубина неглубокого клонирования должна быть целым числом от 1 до 1000000.',
  'errors.clone.url.empty': 'Введите URL репозитория.',
  'errors.clone.url.tooLong': 'URL репозитория слишком длинный.',
  'errors.clone.url.control': 'URL репозитория содержит управляющие символы.',
  'errors.clone.url.option': "URL репозитория не должен начинаться с '-'.",
  'errors.clone.url.scheme':
    'Для клонирования поддерживаются только URL со схемами https://, http://, ssh://, git:// и file://.',
  'errors.clone.url.invalid':
    'Не является URL репозитория. Используйте https://, ssh://, user@host:path или абсолютный путь.',
  'errors.clone.url.transport': "Транспортные помощники Git ('<transport>::') не допускаются.",
  'errors.clone.destination.empty': 'Введите имя папки.',
  'errors.clone.destination.characters':
    'Имя папки содержит символы, недопустимые в некоторых операционных системах.',
  'errors.clone.destination.trailing': 'Имя папки не должно заканчиваться точкой или пробелом.',
  'errors.clone.destination.option': "Имя папки не должно начинаться с '-'.",
  'errors.clone.destination.reserved': 'Это имя папки зарезервировано в Windows.',
  'errors.clone.destination.noHome': 'Домашняя папка не определена; укажите полный путь.',
  'errors.clone.destination.relative': 'Укажите полный (абсолютный) путь.',
  'errors.clone.destination.traversal': "Путь не должен содержать сегменты '.' или '..'.",
  'errors.clone.destination.root': 'Невозможно клонировать в корневой каталог диска.',
  'errors.clone.destination.parentIsFile': 'Родительский путь является файлом, а не папкой.',
  'errors.clone.destination.parentMissing':
    'Родительская папка не существует. Можно создать не более одного недостающего уровня папок.',
  'errors.clone.destination.parentNotWritable': 'Родительская папка недоступна для записи.',
  'errors.clone.destination.hidden':
    'Скрытые папки (начинающиеся с точки) не допускаются в качестве цели клонирования.',
  'errors.clone.grant.unavailable':
    'Эту папку нельзя разрешить для клонирования: она должна существовать или может отсутствовать только последний уровень.',
  'errors.clone.grant.tooBroad':
    'Корневой каталог файловой системы или диска нельзя разрешить для клонирования; выберите подпапку.',
  'errors.clone.destination.symlink': 'Целевой путь является символической ссылкой.',

  // Restpunkt 034: Protect open Onboarding Wizard when opening Clone Repository.
  'clone.confirmCloseOnboarding.title': 'Закрыть мастер настройки?',
  'clone.confirmCloseOnboarding.message':
    'Мастер настройки ещё открыт. Его закрытие для открытия диалога клонирования отменит несохранённые данные в мастере (например, выбор раскладки клавиш или черновик API-ключа). Вы сможете снова открыть мастер позже.',
  'clone.confirmCloseOnboarding.cancel': 'Отмена',
  'clone.confirmCloseOnboarding.confirm': 'Закрыть мастер и клонировать',
};
