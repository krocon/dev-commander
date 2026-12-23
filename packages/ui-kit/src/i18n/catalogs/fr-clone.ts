import { I18nCatalog } from '../i18n.models';

/** Prompt 034: Clone Repository dialog, clone errors, clone folder grants. */
export const FR_CLONE_CATALOG: I18nCatalog = {
  'clone.title': 'Cloner un dépôt',
  'clone.sources': 'Sources',
  'clone.source.repositoryUrl': 'URL du dépôt',
  'clone.versionControl': 'Gestion de versions :',
  'clone.versionControlAria': 'Système de gestion de versions',
  'clone.url': 'URL :',
  'clone.url.showHistory': 'Afficher les URL récentes',
  'clone.url.history': 'URL de dépôts récentes',
  'clone.url.historyEmpty': 'Aucune URL récente',
  'clone.url.clearHistory': "Effacer l'historique",
  'clone.url.required': "Saisissez l'URL du dépôt à cloner.",
  'clone.url.credentialsWarning':
    "L'URL contient des identifiants. Git les enregistre dans le fichier .git/config du clone ; privilégiez un gestionnaire d'identifiants ou SSH.",
  'clone.url.unencrypted':
    'Connexion non chiffrée : les données sont transférées sans chiffrement.',
  'clone.into': 'Cloner dans :',
  'clone.pickDirectory': 'Choisir le dossier dans lequel cloner',
  'clone.destination.required': 'Saisissez le dossier dans lequel cloner.',
  'clone.destination.notEmpty': "Le dossier de destination existe déjà et n'est pas vide.",
  'clone.destination.parentMissing':
    "Le dossier parent n'existe pas. Un seul niveau de dossier manquant peut être créé.",
  'clone.destination.parentNotWritable': "Le dossier parent n'est pas accessible en écriture.",
  'clone.destination.invalid': "Ce dossier de destination n'est pas valide.",
  'clone.destination.needsAuthorization':
    "Le clonage vous demandera l'autorisation de cloner dans {path}.",
  'clone.shallow.prefix': 'Clonage superficiel avec un historique limité à',
  'clone.shallow.suffix': 'commits',
  'clone.shallow.invalid': 'Saisissez un nombre entier de commits compris entre 1 et 1000000.',
  'clone.progressAria': 'Progression du clonage',
  'clone.phase.authorizing': 'En attente de votre autorisation...',
  'clone.phase.connecting': 'Connexion...',
  'clone.phase.counting': 'Comptage des objets...',
  'clone.phase.compressing': 'Compression des objets...',
  'clone.phase.receiving': 'Réception des objets...',
  'clone.phase.resolving': 'Résolution des deltas...',
  'clone.phase.checkingOut': 'Extraction des fichiers...',
  'clone.phase.done': 'Terminé',
  'clone.clone': 'Cloner',
  'clone.cancelClone': 'Annuler le clonage',
  'clone.cancelling': 'Annulation...',
  'clone.leftover.changed':
    "Le clonage a été arrêté. {path} a changé pendant le clonage (par exemple remplacé par un lien) et n'a pas été modifié.",
  'clone.leftover.foreign':
    'Le clonage a été arrêté. {path} a été conservé car il contient des fichiers ne provenant pas de ce clonage.',
  'clone.leftover.changedAfterGitCleanup':
    "Le clonage a échoué. {path} a changé pendant le clonage (par exemple remplacé par un lien). Git y a supprimé ses propres fichiers par leur nom avant de s'arrêter ; Dev Commander n'y a plus touché. Vérifiez le dossier et sa cible.",
  'clone.leftover.failed': "Le clonage a été arrêté, mais {path} n'a pas pu être nettoyé.",
  'clone.cancelled': "Le clonage a été annulé. Aucun fichier résiduel n'a été laissé.",
  'clone.authorize.declined':
    "Le clonage dans {path} n'a pas été autorisé. Choisissez un autre dossier ou autorisez-le lorsque cela vous est demandé.",
  'clone.confirmClose.message':
    "Un clonage est toujours en cours. L'annuler et fermer la boîte de dialogue, ou le laisser continuer ?",
  'clone.confirmClose.cancelAndClose': 'Annuler le clonage et fermer',
  'clone.confirmClose.continue': 'Poursuivre le clonage',
  'clone.done.title': 'Le dépôt a été cloné.',
  'clone.done.question':
    "L'ouvrir à la place du projet actuel ou l'attacher à l'espace de travail ?",
  'clone.done.open': 'Ouvrir',
  'clone.done.attach': "Attacher à l'espace de travail",
  'clone.toast.cloned': 'Cloné dans {path}',
  'clone.failure.authenticationFailed': "Échec de l'authentification",
  'clone.failure.authenticationFailed.hint':
    "Git n'a pas pu se connecter. Configurez un gestionnaire d'identifiants (HTTPS) ou ajoutez votre clé à l'agent SSH, puis réessayez. Les services d'hébergement demandent aussi une connexion lorsque le dépôt n'existe pas.",
  'clone.failure.hostKeyVerificationFailed': "Échec de la vérification de la clé d'hôte",
  'clone.failure.hostKeyVerificationFailed.hint':
    "Le serveur ne figure pas dans known_hosts ou sa clé a changé. Connectez-vous une fois avec ssh dans un terminal et vérifiez l'empreinte.",
  'clone.failure.repositoryNotFound': 'Dépôt introuvable',
  'clone.failure.repositoryNotFound.hint':
    "Vérifiez l'URL. Les dépôts privés renvoient également cette erreur lorsque vous n'avez pas l'autorisation de les lire.",
  'clone.failure.networkUnreachable': 'Serveur inaccessible',
  'clone.failure.networkUnreachable.hint':
    "Vérifiez le nom d'hôte, votre connexion réseau et les paramètres proxy éventuels.",
  'clone.failure.destinationNotEmpty': 'Dossier de destination non vide',
  'clone.failure.destinationNotEmpty.hint': 'Choisissez un dossier neuf ou vide.',
  'clone.failure.invalidUrl': 'URL non prise en charge',
  'clone.failure.invalidUrl.hint': 'Utilisez une URL https://, ssh://, git:// ou user@host:path.',
  'clone.failure.gitNotInstalled': "Git n'est pas installé",
  'clone.failure.gitNotInstalled.hint': "Installez Git et vérifiez qu'il se trouve dans le PATH.",
  'clone.failure.cancelled': 'Clonage annulé',
  'clone.failure.cancelled.hint': "Aucun fichier résiduel n'a été laissé.",
  'clone.failure.other': 'Échec du clonage',
  'clone.failure.other.hint': 'Git a renvoyé le message ci-dessous.',
  'clone.grants.title': 'Dossiers autorisés pour le clonage',
  'clone.grants.hint':
    "Les dépôts peuvent être clonés dans ces dossiers (sous-dossiers neufs ou vides uniquement). Ceci ne correspond pas à la confiance de l'espace de travail.",
  'clone.grants.empty': "Aucun dossier n'a encore été autorisé pour le clonage.",
  'clone.grants.revoke': 'Révoquer',
  'clone.grants.revokeAria': 'Révoquer le clonage dans {path}',
  'project.cloneRepository': 'Cloner un dépôt...',
  'settings.vcs.cloneDirectory': 'Répertoire de clonage par défaut :',
  'settings.vcs.cloneDirectoryPlaceholder':
    'Automatique : dossier parent du projet ouvert, sinon ~/DevCommanderProjects',
  'settings.vcs.cloneDirectoryPick': 'Choisir le répertoire de clonage par défaut',
  'errors.clone.authenticationFailed': "Échec de l'authentification : {detail}",
  'errors.clone.hostKeyVerificationFailed': "Échec de la vérification de la clé d'hôte : {detail}",
  'errors.clone.repositoryNotFound': 'Dépôt introuvable : {detail}',
  'errors.clone.networkUnreachable': 'Serveur inaccessible : {detail}',
  'errors.clone.destinationNotEmpty': "Le dossier de destination n'est pas vide.",
  'errors.clone.invalidUrl': 'URL de dépôt non prise en charge : {detail}',
  'errors.clone.gitNotInstalled': "Git n'est pas installé ou introuvable dans le PATH.",
  'errors.clone.cancelled': 'Le clonage a été annulé.',
  'errors.clone.other': 'Échec du clonage : {detail}',
  'errors.clone.destinationNotAuthorized':
    "Le clonage dans {path} n'est pas encore autorisé. Choisissez le dossier avec le bouton de sélection ou autorisez-le lorsqu'il vous est demandé.",
  'errors.clone.depth':
    'La profondeur du clonage superficiel doit être un entier compris entre 1 et 1000000.',
  'errors.clone.url.empty': "Saisissez l'URL d'un dépôt.",
  'errors.clone.url.tooLong': "L'URL du dépôt est trop longue.",
  'errors.clone.url.control': "L'URL du dépôt contient des caractères de contrôle.",
  'errors.clone.url.option': "L'URL du dépôt ne doit pas commencer par « - ».",
  'errors.clone.url.scheme':
    'Seules les URL https://, http://, ssh://, git:// et file:// peuvent être clonées.',
  'errors.clone.url.invalid':
    "Ce n'est pas une URL de dépôt. Utilisez https://, ssh://, user@host:path ou un chemin absolu.",
  'errors.clone.url.transport':
    'Les assistants de transport Git (« <transport>:: ») ne sont pas autorisés.',
  'errors.clone.destination.empty': 'Saisissez un nom de dossier.',
  'errors.clone.destination.characters':
    'Le nom du dossier contient des caractères interdits sur certains systèmes.',
  'errors.clone.destination.trailing':
    'Le nom du dossier ne doit pas se terminer par un point ou une espace.',
  'errors.clone.destination.option': 'Le dossier ne doit pas commencer par « - ».',
  'errors.clone.destination.reserved': 'Ce nom de dossier est réservé sous Windows.',
  'errors.clone.destination.noHome':
    'Votre dossier personnel est introuvable ; utilisez un chemin complet.',
  'errors.clone.destination.relative': 'Saisissez un chemin complet (absolu).',
  'errors.clone.destination.traversal':
    'Le chemin ne doit pas contenir de segments « . » ou « .. ».',
  'errors.clone.destination.root': "Impossible de cloner à la racine d'un lecteur.",
  'errors.clone.destination.parentIsFile': 'Le chemin parent est un fichier, pas un dossier.',
  'errors.clone.destination.parentMissing':
    "Le dossier parent n'existe pas. Un seul niveau de dossier manquant peut être créé.",
  'errors.clone.destination.parentNotWritable':
    "Le dossier parent n'est pas accessible en écriture.",
  'errors.clone.destination.hidden':
    'Les dossiers cachés (dont le nom commence par un point) ne sont pas autorisés comme cible de clonage.',
  'errors.clone.grant.unavailable':
    'Ce dossier ne peut pas être autorisé pour le clonage : il doit exister, ou seul son dernier niveau peut manquer.',
  'errors.clone.grant.tooBroad':
    'Une racine de système de fichiers ou de lecteur ne peut pas être autorisée pour le clonage ; choisissez un sous-dossier.',
  'errors.clone.destination.symlink': 'La destination est un lien symbolique.',

  // Restpunkt 034: Protect open Onboarding Wizard when opening Clone Repository.
  'clone.confirmCloseOnboarding.title': "Fermer l'assistant de configuration ?",
  'clone.confirmCloseOnboarding.message':
    "L'assistant de configuration est encore ouvert. Le fermer pour ouvrir Cloner un dépôt abandonnera les saisies non enregistrées dans l'assistant (comme votre choix de raccourcis clavier ou votre brouillon de clé API). Vous pourrez rouvrir l'assistant plus tard.",
  'clone.confirmCloseOnboarding.cancel': 'Annuler',
  'clone.confirmCloseOnboarding.confirm': "Fermer l'assistant et cloner",
};
