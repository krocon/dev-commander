import { I18nCatalog } from '../i18n.models';

/** Prompt 034: Clone Repository dialog, clone errors, clone folder grants. */
export const ES_CLONE_CATALOG: I18nCatalog = {
  'clone.title': 'Clonar repositorio',
  'clone.sources': 'Orígenes',
  'clone.source.repositoryUrl': 'URL del repositorio',
  'clone.versionControl': 'Control de versiones:',
  'clone.versionControlAria': 'Sistema de control de versiones',
  'clone.url': 'URL:',
  'clone.url.showHistory': 'Mostrar URLs recientes',
  'clone.url.history': 'URLs de repositorios recientes',
  'clone.url.historyEmpty': 'No hay URLs recientes',
  'clone.url.clearHistory': 'Limpiar historial',
  'clone.url.required': 'Introduce la URL del repositorio que deseas clonar.',
  'clone.url.credentialsWarning':
    'La URL contiene credenciales. Git las guarda en .git/config del clon; es preferible usar un gestor de credenciales o SSH.',
  'clone.url.unencrypted': 'Conexión sin cifrar: los datos se transfieren sin cifrado.',
  'clone.into': 'Clonar en:',
  'clone.pickDirectory': 'Elegir la carpeta de destino',
  'clone.destination.required': 'Introduce la carpeta en la que deseas clonar.',
  'clone.destination.notEmpty': 'La carpeta de destino ya existe y no está vacía.',
  'clone.destination.parentMissing':
    'La carpeta superior no existe. Solo se puede crear un nivel de carpeta inexistente.',
  'clone.destination.parentNotWritable': 'La carpeta superior no tiene permisos de escritura.',
  'clone.destination.invalid': 'Esta no es una carpeta de destino válida.',
  'clone.destination.needsAuthorization': 'Clonar te pedirá permiso para clonar en {path}.',
  'clone.shallow.prefix': 'Clon superficial con historial truncado a',
  'clone.shallow.suffix': 'commits',
  'clone.shallow.invalid': 'Introduce un número entero de commits entre 1 y 1000000.',
  'clone.progressAria': 'Progreso del clonado',
  'clone.phase.authorizing': 'Esperando tu permiso...',
  'clone.phase.connecting': 'Conectando...',
  'clone.phase.counting': 'Contando objetos...',
  'clone.phase.compressing': 'Comprimiendo objetos...',
  'clone.phase.receiving': 'Recibiendo objetos...',
  'clone.phase.resolving': 'Resolviendo deltas...',
  'clone.phase.checkingOut': 'Extrayendo archivos...',
  'clone.phase.done': 'Completado',
  'clone.clone': 'Clonar',
  'clone.cancelClone': 'Cancelar clonado',
  'clone.cancelling': 'Cancelando...',
  'clone.leftover.changed':
    'Se detuvo el clonado. {path} cambió durante el proceso (por ejemplo, se reemplazó por un enlace) y se dejó intacto.',
  'clone.leftover.foreign':
    'Se detuvo el clonado. Se conservó {path} porque contiene archivos que no proceden de este clonado.',
  'clone.leftover.changedAfterGitCleanup':
    'Error en el clonado. {path} cambió durante el proceso (por ejemplo, se reemplazó por un enlace). Git eliminó sus propios archivos por nombre antes de detenerse; Dev Commander no realizó más cambios. Comprueba la carpeta y su destino.',
  'clone.leftover.failed': 'Se detuvo el clonado, pero no se pudo limpiar {path}.',
  'clone.cancelled': 'Se canceló el clonado. No quedó ningún archivo residual.',
  'clone.authorize.declined':
    'No se autorizó clonar en {path}. Elige otra carpeta o concede permiso cuando se solicite.',
  'clone.confirmClose.message':
    'Todavía hay un clonado en curso. ¿Cancelarlo y cerrar el diálogo, o dejar que continúe?',
  'clone.confirmClose.cancelAndClose': 'Cancelar clonado y cerrar',
  'clone.confirmClose.continue': 'Seguir clonando',
  'clone.done.title': 'El repositorio se ha clonado.',
  'clone.done.question':
    '¿Abrirlo en lugar del proyecto actual o adjuntarlo al espacio de trabajo?',
  'clone.done.open': 'Abrir',
  'clone.done.attach': 'Adjuntar al espacio de trabajo',
  'clone.toast.cloned': 'Clonado en {path}',
  'clone.failure.authenticationFailed': 'Error de autenticación',
  'clone.failure.authenticationFailed.hint':
    'Git no pudo iniciar sesión. Configura un gestor de credenciales (HTTPS) o añade tu clave al agente SSH y vuelve a intentarlo. Los servicios de alojamiento también piden inicio de sesión cuando el repositorio no existe.',
  'clone.failure.hostKeyVerificationFailed': 'Error al verificar la clave del host',
  'clone.failure.hostKeyVerificationFailed.hint':
    'El servidor no está en known_hosts o su clave cambió. Conéctate una vez con ssh en un terminal y verifica la huella digital.',
  'clone.failure.repositoryNotFound': 'Repositorio no encontrado',
  'clone.failure.repositoryNotFound.hint':
    'Comprueba la URL. Los repositorios privados también devuelven este error si no tienes permiso de lectura.',
  'clone.failure.networkUnreachable': 'Servidor inaccesible',
  'clone.failure.networkUnreachable.hint':
    'Comprueba el nombre del host, tu conexión de red y la configuración de proxy.',
  'clone.failure.destinationNotEmpty': 'La carpeta de destino no está vacía',
  'clone.failure.destinationNotEmpty.hint': 'Elige una carpeta nueva o vacía.',
  'clone.failure.invalidUrl': 'URL no compatible',
  'clone.failure.invalidUrl.hint': 'Usa una URL https://, ssh://, git:// o usuario@host:ruta.',
  'clone.failure.gitNotInstalled': 'Git no está instalado',
  'clone.failure.gitNotInstalled.hint': 'Instala Git y asegúrate de que esté en el PATH.',
  'clone.failure.cancelled': 'Clonado cancelado',
  'clone.failure.cancelled.hint': 'No quedó ningún archivo residual.',
  'clone.failure.other': 'Error al clonar',
  'clone.failure.other.hint': 'Git devolvió el mensaje siguiente.',
  'clone.grants.title': 'Carpetas autorizadas para clonar',
  'clone.grants.hint':
    'Se pueden clonar repositorios en estas carpetas (solo subcarpetas nuevas o vacías). Esto no equivale a Confianza del espacio de trabajo.',
  'clone.grants.empty': 'Aún no se ha autorizado ninguna carpeta para clonar.',
  'clone.grants.revoke': 'Revocar',
  'clone.grants.revokeAria': 'Revocar permiso de clonado en {path}',
  'project.cloneRepository': 'Clonar repositorio...',
  'settings.vcs.cloneDirectory': 'Directorio de clonado predeterminado:',
  'settings.vcs.cloneDirectoryPlaceholder':
    'Automático: carpeta superior del proyecto abierto o ~/DevCommanderProjects',
  'settings.vcs.cloneDirectoryPick': 'Elegir el directorio de clonado predeterminado',
  'errors.clone.authenticationFailed': 'Error de autenticación: {detail}',
  'errors.clone.hostKeyVerificationFailed': 'Error al verificar la clave del host: {detail}',
  'errors.clone.repositoryNotFound': 'Repositorio no encontrado: {detail}',
  'errors.clone.networkUnreachable': 'Servidor inaccesible: {detail}',
  'errors.clone.destinationNotEmpty': 'La carpeta de destino no está vacía.',
  'errors.clone.invalidUrl': 'URL de repositorio no compatible: {detail}',
  'errors.clone.gitNotInstalled': 'Git no está instalado o no se encuentra en el PATH.',
  'errors.clone.cancelled': 'Se canceló el clonado.',
  'errors.clone.other': 'Error al clonar: {detail}',
  'errors.clone.destinationNotAuthorized':
    'Todavía no está permitido clonar en {path}. Selecciona la carpeta con el botón de examinar o concede permiso cuando se solicite.',
  'errors.clone.depth':
    'La profundidad del clon superficial debe ser un número entero entre 1 y 1000000.',
  'errors.clone.url.empty': 'Introduce una URL de repositorio.',
  'errors.clone.url.tooLong': 'La URL del repositorio es demasiado larga.',
  'errors.clone.url.control': 'La URL del repositorio contiene caracteres de control.',
  'errors.clone.url.option': "La URL del repositorio no debe empezar por '-'.",
  'errors.clone.url.scheme':
    'Solo se pueden clonar URLs https://, http://, ssh://, git:// y file://.',
  'errors.clone.url.invalid':
    'No es una URL de repositorio válida. Usa https://, ssh://, usuario@host:ruta o una ruta absoluta.',
  'errors.clone.url.transport': "No se permiten asistentes de transporte de Git ('<transport>::').",
  'errors.clone.destination.empty': 'Introduce un nombre de carpeta.',
  'errors.clone.destination.characters':
    'El nombre de carpeta contiene caracteres no permitidos en todos los sistemas.',
  'errors.clone.destination.trailing': 'El nombre de carpeta no debe terminar en punto ni espacio.',
  'errors.clone.destination.option': "La carpeta no debe empezar por '-'.",
  'errors.clone.destination.reserved': 'Este nombre de carpeta está reservado en Windows.',
  'errors.clone.destination.noHome':
    'No se conoce tu carpeta de inicio; utiliza una ruta completa.',
  'errors.clone.destination.relative': 'Introduce una ruta completa (absoluta).',
  'errors.clone.destination.traversal': "La ruta no debe contener segmentos '.' ni '..'.",
  'errors.clone.destination.root': 'No se puede clonar en la raíz de una unidad.',
  'errors.clone.destination.parentIsFile': 'La ruta superior es un archivo, no una carpeta.',
  'errors.clone.destination.parentMissing':
    'La carpeta superior no existe. Solo se puede crear un nivel de carpeta inexistente.',
  'errors.clone.destination.parentNotWritable':
    'La carpeta superior no tiene permisos de escritura.',
  'errors.clone.destination.hidden':
    'Las carpetas ocultas (nombres que empiezan por un punto) no se permiten como destino de clonado.',
  'errors.clone.grant.unavailable':
    'Esta carpeta no se puede autorizar para clonar: debe existir o faltar únicamente su último nivel.',
  'errors.clone.grant.tooBroad':
    'No se puede autorizar la raíz de un sistema de archivos o unidad para clonar; elige una subcarpeta.',
  'errors.clone.destination.symlink': 'El destino es un enlace simbólico.',

  // Restpunkt 034: Protect open Onboarding Wizard when opening Clone Repository.
  'clone.confirmCloseOnboarding.title': '¿Cerrar el asistente de configuración?',
  'clone.confirmCloseOnboarding.message':
    'El asistente de configuración sigue abierto. Cerrarlo para abrir Clonar repositorio descartará los datos no guardados del asistente (como la selección de mapa de teclas o el borrador de la clave API). Podrás volver a abrirlo más tarde.',
  'clone.confirmCloseOnboarding.cancel': 'Cancelar',
  'clone.confirmCloseOnboarding.confirm': 'Cerrar asistente y clonar',
};
