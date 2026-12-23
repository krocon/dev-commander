import { I18nCatalog } from '../i18n.models';

export const FR_NOTEBOOK_CATALOG: I18nCatalog = {
  'notebook.toolbar.label': "Barre d'outils du notebook",
  'notebook.toolbar.kernel': 'Noyau',
  'notebook.toolbar.noKernels': 'Aucun noyau Jupyter trouvé',
  'notebook.toolbar.refreshKernels': 'Actualiser les noyaux',
  'notebook.toolbar.runAll': 'Tout exécuter',
  'notebook.toolbar.interrupt': 'Interrompre',
  'notebook.toolbar.restart': 'Redémarrer le noyau',
  'notebook.toolbar.addCode': '+ Code',
  'notebook.toolbar.addMarkdown': '+ Markdown',
  'notebook.toolbar.clearOutputs': 'Effacer les sorties',
  'notebook.toolbar.save': 'Enregistrer',
  'notebook.toolbar.rawJson': 'JSON brut',
  'notebook.status.starting': 'Démarrage',
  'notebook.status.idle': 'Inactif',
  'notebook.status.busy': 'Occupé',
  'notebook.status.disconnected': 'Déconnecté',
  'notebook.status.error': 'Erreur',
  'notebook.cell.code': 'Code',
  'notebook.cell.markdown': 'Markdown',
  'notebook.cell.raw': 'Brut',
  'notebook.cell.run': 'Exécuter la cellule (Shift+Enter)',
  'notebook.cell.moveUp': 'Déplacer la cellule vers le haut',
  'notebook.cell.moveDown': 'Déplacer la cellule vers le bas',
  'notebook.cell.split': 'Scinder la cellule au curseur',
  'notebook.cell.delete': 'Supprimer la cellule',
  'notebook.cell.toggleType': 'Changer le type de cellule',
  'notebook.cell.editMarkdown': 'Modifier le Markdown',
  'notebook.cell.previewMarkdown': 'Afficher le rendu Markdown',
  'notebook.cell.collapseOutput': 'Replier la sortie',
  'notebook.cell.expandOutput': 'Déplier la sortie',
  'notebook.cell.clearOutput': 'Effacer la sortie de la cellule',
  'notebook.cell.emptyMarkdown':
    'Double-cliquez ou appuyez sur Modifier pour écrire du Markdown...',
  'notebook.empty': 'Notebook vide. Ajoutez une cellule Code ou Markdown pour commencer.',
  'notebook.restrictedBanner':
    "Mode restreint : le notebook est en lecture seule et l'exécution du noyau est désactivée tant que vous n'approuvez pas cet espace de travail.",
  'notebook.browserRuntimeHint':
    "L'exécution du noyau nécessite l'application de bureau Dev Commander. L'édition des cellules et le formatage .ipynb restent disponibles.",
  'notebook.output.scriptBlocked':
    'La sortie JavaScript non approuvée est bloquée pour des raisons de sécurité.',
  'notebook.output.imageTooLarge':
    "L'image en sortie dépasse la limite de sécurité d'affichage de 8 MiB.",
  'notebook.output.invalidImage': "Charge utile d'image base64 invalide.",
  'notebook.loadError': "Échec de l'analyse du notebook .ipynb :",
};
