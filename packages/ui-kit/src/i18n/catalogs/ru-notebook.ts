import { I18nCatalog } from '../i18n.models';

export const RU_NOTEBOOK_CATALOG: I18nCatalog = {
  'notebook.toolbar.label': 'Панель инструментов блокнота',
  'notebook.toolbar.kernel': 'Ядро',
  'notebook.toolbar.noKernels': 'Ядра Jupyter не найдены',
  'notebook.toolbar.refreshKernels': 'Обновить список ядер',
  'notebook.toolbar.runAll': 'Выполнить все',
  'notebook.toolbar.interrupt': 'Прервать',
  'notebook.toolbar.restart': 'Перезапустить ядро',
  'notebook.toolbar.addCode': '+ Код',
  'notebook.toolbar.addMarkdown': '+ Markdown',
  'notebook.toolbar.clearOutputs': 'Очистить выводы',
  'notebook.toolbar.save': 'Сохранить',
  'notebook.toolbar.rawJson': 'Исходный JSON',
  'notebook.status.starting': 'Запуск',
  'notebook.status.idle': 'Ожидание',
  'notebook.status.busy': 'Выполняется',
  'notebook.status.disconnected': 'Отключено',
  'notebook.status.error': 'Ошибка',
  'notebook.cell.code': 'Код',
  'notebook.cell.markdown': 'Markdown',
  'notebook.cell.raw': 'Необработанный',
  'notebook.cell.run': 'Выполнить ячейку (Shift+Enter)',
  'notebook.cell.moveUp': 'Переместить ячейку вверх',
  'notebook.cell.moveDown': 'Переместить ячейку вниз',
  'notebook.cell.split': 'Разделить ячейку в позиции курсора',
  'notebook.cell.delete': 'Удалить ячейку',
  'notebook.cell.toggleType': 'Изменить тип ячейки',
  'notebook.cell.editMarkdown': 'Редактировать Markdown',
  'notebook.cell.previewMarkdown': 'Отобразить Markdown',
  'notebook.cell.collapseOutput': 'Свернуть вывод',
  'notebook.cell.expandOutput': 'Развернуть вывод',
  'notebook.cell.clearOutput': 'Очистить вывод ячейки',
  'notebook.cell.emptyMarkdown':
    'Дважды нажмите или выберите «Редактировать» для ввода Markdown...',
  'notebook.empty': 'Пустой блокнот. Добавьте ячейку кода или Markdown, чтобы начать.',
  'notebook.restrictedBanner':
    'Ограниченный режим: блокнот открыт только для чтения, а выполнение кода в ядре отключено, пока вы не добавите эту рабочую область в доверенные.',
  'notebook.browserRuntimeHint':
    'Выполнение в ядре требует настольного приложения Dev Commander. Редактирование ячеек и форматирование .ipynb остаются доступными.',
  'notebook.output.scriptBlocked':
    'Недоверенный вывод JavaScript заблокирован в целях безопасности.',
  'notebook.output.imageTooLarge':
    'Изображение в выводе превышает безопасный лимит отображения 8 МиБ.',
  'notebook.output.invalidImage': 'Некорректные данные изображения в формате base64.',
  'notebook.loadError': 'Не удалось разобрать блокнот .ipynb:',
};
