import { I18nCatalog } from '../i18n.models';

/** Prompt 036: Compare with Clipboard (context menu, dialog, toasts, Rust limit errors). */
export const FR_COMPARE_CATALOG: I18nCatalog = {
  'compareClipboard.menu': 'Comparer avec le presse-papiers',
  'compareClipboard.title': 'Presse-papiers vs {file}',
  'compareClipboard.fromClipboard': 'Depuis le presse-papiers',
  'compareClipboard.selectionFrom': 'Sélection de {file} ({folder})',
  'compareClipboard.selectionFromNoFolder': 'Sélection de {file}',
  'compareClipboard.fileInFolder': '{file} ({folder})',
  'compareClipboard.info': '{lines, plural, one {# ligne} other {# lignes}} · {size} · {eol}',
  'compareClipboard.eol.lf': 'LF',
  'compareClipboard.eol.crlf': 'CRLF',
  'compareClipboard.eol.cr': 'CR',
  'compareClipboard.eol.mixed': 'fins de ligne mixtes',
  'compareClipboard.eol.none': 'aucun saut de ligne',
  'compareClipboard.eol.mixedOnLoad':
    "{eol} (le fichier avait des fins de ligne mixtes à l'ouverture)",
  'compareClipboard.size.bytes': '{value} o',
  'compareClipboard.size.kib': '{value} Ko',
  'compareClipboard.size.mib': '{value} Mo',
  'compareClipboard.loading': 'Calcul des différences...',
  'compareClipboard.differences': '{count, plural, one {# différence} other {# différences}}',
  'compareClipboard.position': 'Différence {index} sur {count}',
  'compareClipboard.identical': 'Les contenus sont identiques',
  'compareClipboard.identicalEol':
    'Les contenus sont identiques (seules les fins de ligne diffèrent : {left} vs {right})',
  'compareClipboard.identicalIgnoring':
    "Les contenus sont identiques (différences d'espaces ou de casse ignorées)",
  'compareClipboard.diffFailed': 'Impossible de calculer les différences : {detail}',
  'compareClipboard.diffRegion': 'Comparaison avec le presse-papiers',
  'compareClipboard.toast.empty': 'Le presse-papiers ne contient aucun texte',
  'compareClipboard.toast.emptyDetail':
    "Copiez d'abord du texte. Les images et les fichiers ne peuvent pas être comparés.",
  'compareClipboard.toast.unavailable': 'Impossible de lire le presse-papiers',
  'compareClipboard.toast.denied': "L'accès au presse-papiers a été refusé",
  'compareClipboard.toast.deniedDetail':
    "Le système n'a pas autorisé Dev Commander à lire le presse-papiers. Sous macOS, autorisez-le dans Réglages Système > Confidentialité et sécurité > Coller depuis d'autres apps, puis réessayez.",
  'compareClipboard.busy': 'Lecture du presse-papiers...',
  'compareClipboard.toast.noTextBuffer': "Aucun fichier texte n'est ouvert dans l'éditeur",
  'compareClipboard.toast.noTextBufferDetail':
    'Ouvrez un fichier texte pour le comparer avec le presse-papiers.',
  'compareClipboard.toast.editorTooLarge':
    "Le texte de l'éditeur est trop volumineux pour être comparé",
  'compareClipboard.toast.clipboardTooLarge':
    'Le texte du presse-papiers est trop volumineux pour être comparé',
  'compareClipboard.toast.tooLargeBytes':
    '{size} (limite {limit}). Sélectionnez une portion plus petite et réessayez.',
  'compareClipboard.toast.tooManyLines':
    '{lines} lignes (limite {limit}). Sélectionnez une portion plus petite et réessayez.',
  'compareClipboard.toast.clipboardTooLargeBytes': '{size} (limite {limit}).',
  'compareClipboard.toast.clipboardTooManyLines': '{lines} lignes (limite {limit}).',
  'compareClipboard.toast.failed': 'Échec de la comparaison avec le presse-papiers',
  'errors.compare.tooLarge':
    'Le texte est trop volumineux pour être comparé ({size} octets, limite {limit} octets).',
  'errors.compare.tooManyLines':
    'Le texte comporte trop de lignes pour être comparé ({lines} lignes, limite {limit}).',
  'errors.compare.documentChanged':
    "Le contenu de l'éditeur a changé depuis l'ouverture de la comparaison.",
  'errors.compare.readOnly': 'Le fichier est en lecture seule et ne peut pas être modifié.',
  'compareClipboard.applyToEditor': "Appliquer à l'éditeur",
  'compareClipboard.applying': 'Application...',
  'compareClipboard.applied': "Modifications appliquées à l'éditeur",
  'compareClipboard.noChangesApplied': 'Aucune modification appliquée',
  'compareClipboard.modified': 'Modifié',
  'compareClipboard.applyHunkToRight': "Appliquer le bloc {index} du presse-papiers vers l'éditeur",
  'compareClipboard.jumpToSource': 'Aller à la source (F4)',
  'compareClipboard.syncScroll': 'Synchroniser le défilement',
  'compareClipboard.refresh': 'Actualiser',
  'compareClipboard.stale.title': "Le contenu de l'éditeur a changé",
  'compareClipboard.stale.wholeDoc':
    "L'application des modifications est désactivée. Actualisez pour comparer avec le texte le plus récent de l'éditeur.",
  'compareClipboard.stale.selection':
    'La sélection comparée est obsolète et ne peut plus être appliquée. Fermez la boîte de dialogue et lancez une nouvelle comparaison.',
  'compareClipboard.stale.jumpNote': 'La comparaison était obsolète ; saut à la ligne {line}.',
  'compareClipboard.locked.readOnly':
    "L'application des modifications est désactivée : le fichier est en lecture seule.",
  'compareClipboard.locked.readOnly.manualToggle':
    "L'application des modifications est désactivée : le tampon est verrouillé en lecture seule.",
  'compareClipboard.locked.readOnly.osPermission':
    "L'application des modifications est désactivée : le fichier est en lecture seule sur le disque.",
  'compareClipboard.locked.readOnly.libraryPath':
    "L'application des modifications est désactivée : les fichiers de bibliothèque sont en lecture seule.",
  'compareClipboard.locked.readOnly.binaryAsset':
    "L'application des modifications est désactivée : les ressources binaires sont en lecture seule.",
  'compareClipboard.locked.closed':
    "L'application des modifications est désactivée : le fichier a été fermé dans l'éditeur.",
  'compareClipboard.locked.noPermission':
    "L'application des modifications est désactivée : la modification n'est pas autorisée dans cette fenêtre.",
  'compareClipboard.locked.multiRange':
    "L'application des modifications est désactivée : seule une sélection unique ou le fichier entier peut être réécrit.",
  'compareClipboard.discard.title': 'Abandonner les modifications ?',
  'compareClipboard.discard.message':
    'Vous avez des modifications non appliquées dans la vue de comparaison. Les abandonner et continuer ?',
  'compareClipboard.discard.confirm': 'Abandonner',
  'compareClipboard.applyFailed': "Impossible d'appliquer les modifications : {detail}",
};
