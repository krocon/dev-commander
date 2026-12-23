import { I18nCatalog } from '../i18n.models';

/** Prompt 036: Compare with Clipboard (context menu, dialog, toasts, Rust limit errors). */
export const ES_COMPARE_CATALOG: I18nCatalog = {
  'compareClipboard.menu': 'Comparar con el portapapeles',
  'compareClipboard.title': 'Portapapeles vs {file}',
  'compareClipboard.fromClipboard': 'Desde el portapapeles',
  'compareClipboard.selectionFrom': 'Selección de {file} ({folder})',
  'compareClipboard.selectionFromNoFolder': 'Selección de {file}',
  'compareClipboard.fileInFolder': '{file} ({folder})',
  'compareClipboard.info': '{lines, plural, one {# línea} other {# líneas}} · {size} · {eol}',
  'compareClipboard.eol.lf': 'LF',
  'compareClipboard.eol.crlf': 'CRLF',
  'compareClipboard.eol.cr': 'CR',
  'compareClipboard.eol.mixed': 'fines de línea mixtos',
  'compareClipboard.eol.none': 'sin salto de línea',
  'compareClipboard.eol.mixedOnLoad': '{eol} (el archivo tenía fines de línea mixtos al abrirse)',
  'compareClipboard.size.bytes': '{value} B',
  'compareClipboard.size.kib': '{value} KB',
  'compareClipboard.size.mib': '{value} MB',
  'compareClipboard.loading': 'Calculando diferencias...',
  'compareClipboard.differences': '{count, plural, one {# diferencia} other {# diferencias}}',
  'compareClipboard.position': 'Diferencia {index} de {count}',
  'compareClipboard.identical': 'Los contenidos son idénticos',
  'compareClipboard.identicalEol':
    'Los contenidos son idénticos (solo difieren los fines de línea: {left} frente a {right})',
  'compareClipboard.identicalIgnoring':
    'Los contenidos son idénticos (se ignoraron espacios o mayúsculas/minúsculas)',
  'compareClipboard.diffFailed': 'No se pudieron calcular las diferencias: {detail}',
  'compareClipboard.diffRegion': 'Comparación con el portapapeles',
  'compareClipboard.toast.empty': 'El portapapeles no contiene texto',
  'compareClipboard.toast.emptyDetail':
    'Copia algo de texto primero. No se pueden comparar imágenes ni archivos.',
  'compareClipboard.toast.unavailable': 'No se pudo leer el portapapeles',
  'compareClipboard.toast.denied': 'Se denegó el acceso al portapapeles',
  'compareClipboard.toast.deniedDetail':
    'El sistema no permitió a Dev Commander leer el portapapeles. En macOS, permítelo en Ajustes del Sistema > Privacidad y seguridad > Pegar de otras apps y vuelve a intentarlo.',
  'compareClipboard.busy': 'Leyendo el portapapeles...',
  'compareClipboard.toast.noTextBuffer': 'No hay ningún archivo de texto abierto en el editor',
  'compareClipboard.toast.noTextBufferDetail':
    'Abre un archivo de texto para compararlo con el portapapeles.',
  'compareClipboard.toast.editorTooLarge':
    'El texto del editor es demasiado grande para compararlo',
  'compareClipboard.toast.clipboardTooLarge':
    'El texto del portapapeles es demasiado grande para compararlo',
  'compareClipboard.toast.tooLargeBytes':
    '{size} (límite {limit}). Selecciona una sección más pequeña y vuelve a intentarlo.',
  'compareClipboard.toast.tooManyLines':
    '{lines} líneas (límite {limit}). Selecciona una sección más pequeña y vuelve a intentarlo.',
  'compareClipboard.toast.clipboardTooLargeBytes': '{size} (límite {limit}).',
  'compareClipboard.toast.clipboardTooManyLines': '{lines} líneas (límite {limit}).',
  'compareClipboard.toast.failed': 'Error al comparar con el portapapeles',
  'errors.compare.tooLarge':
    'El texto es demasiado grande para compararlo ({size} bytes, límite {limit} bytes).',
  'errors.compare.tooManyLines':
    'El texto tiene demasiadas líneas para compararlo ({lines} líneas, límite {limit}).',
  'errors.compare.documentChanged':
    'El contenido del editor cambió desde que se abrió la comparación.',
  'errors.compare.readOnly': 'El archivo es de solo lectura y no se puede modificar.',
  'compareClipboard.applyToEditor': 'Aplicar al editor',
  'compareClipboard.applying': 'Aplicando...',
  'compareClipboard.applied': 'Cambios aplicados al editor',
  'compareClipboard.noChangesApplied': 'No se aplicó ningún cambio',
  'compareClipboard.modified': 'Modificado',
  'compareClipboard.applyHunkToRight': 'Aplicar el bloque {index} del portapapeles al editor',
  'compareClipboard.jumpToSource': 'Ir al código fuente (F4)',
  'compareClipboard.syncScroll': 'Sincronizar desplazamiento',
  'compareClipboard.refresh': 'Actualizar',
  'compareClipboard.stale.title': 'El contenido del editor ha cambiado',
  'compareClipboard.stale.wholeDoc':
    'No se pueden aplicar cambios. Actualiza para comparar con el texto más reciente del editor.',
  'compareClipboard.stale.selection':
    'La selección comparada está desactualizada y ya no se puede aplicar. Cierra el diálogo e inicia una nueva comparación.',
  'compareClipboard.stale.jumpNote':
    'La comparación estaba desactualizada; se saltó a la línea {line}.',
  'compareClipboard.locked.readOnly':
    'No se pueden aplicar cambios: el archivo es de solo lectura.',
  'compareClipboard.locked.readOnly.manualToggle':
    'No se pueden aplicar cambios: el búfer está bloqueado en modo de solo lectura.',
  'compareClipboard.locked.readOnly.osPermission':
    'No se pueden aplicar cambios: el archivo es de solo lectura en el disco.',
  'compareClipboard.locked.readOnly.libraryPath':
    'No se pueden aplicar cambios: los archivos de biblioteca son de solo lectura.',
  'compareClipboard.locked.readOnly.binaryAsset':
    'No se pueden aplicar cambios: los recursos binarios son de solo lectura.',
  'compareClipboard.locked.closed':
    'No se pueden aplicar cambios: el archivo se cerró en el editor.',
  'compareClipboard.locked.noPermission':
    'No se pueden aplicar cambios: la edición no está permitida en esta ventana.',
  'compareClipboard.locked.multiRange':
    'No se pueden aplicar cambios: solo se puede escribir una única selección o el archivo completo.',
  'compareClipboard.discard.title': '¿Descartar cambios?',
  'compareClipboard.discard.message':
    'Tienes cambios sin aplicar en la vista de comparación. ¿Descartarlos y continuar?',
  'compareClipboard.discard.confirm': 'Descartar',
  'compareClipboard.applyFailed': 'No se pudieron aplicar los cambios: {detail}',
};
