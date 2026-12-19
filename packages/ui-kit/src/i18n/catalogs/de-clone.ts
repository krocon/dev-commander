import { I18nCatalog } from '../i18n.models';

/** Prompt 034: Dialog „Repository klonen“, Clone-Fehler, Freigaben für Clone-Ordner. */
export const DE_CLONE_CATALOG: I18nCatalog = {
  'clone.title': 'Repository klonen',
  'clone.sources': 'Quellen',
  'clone.source.repositoryUrl': 'Repository-URL',
  'clone.versionControl': 'Versionskontrolle:',
  'clone.versionControlAria': 'Versionskontrollsystem',
  'clone.url': 'URL:',
  'clone.url.showHistory': 'Zuletzt verwendete URLs anzeigen',
  'clone.url.history': 'Zuletzt verwendete Repository-URLs',
  'clone.url.historyEmpty': 'Keine zuletzt verwendeten URLs',
  'clone.url.clearHistory': 'Verlauf leeren',
  'clone.url.required': 'Geben Sie die URL des Repositorys ein, das geklont werden soll.',
  'clone.url.credentialsWarning':
    'Die URL enthält Zugangsdaten. Git speichert sie in .git/config des Klons; besser einen Credential-Helper oder SSH verwenden.',
  'clone.url.unencrypted':
    'Unverschlüsselte Verbindung: Die Daten werden ohne Verschlüsselung übertragen.',
  'clone.into': 'Klonen nach:',
  'clone.pickDirectory': 'Zielordner für den Klon auswählen',
  'clone.destination.required': 'Geben Sie den Zielordner ein.',
  'clone.destination.notEmpty': 'Der Zielordner existiert bereits und ist nicht leer.',
  'clone.destination.parentMissing':
    'Der übergeordnete Ordner fehlt. Es kann nur eine fehlende Ordnerebene angelegt werden.',
  'clone.destination.parentNotWritable': 'Der übergeordnete Ordner ist schreibgeschützt.',
  'clone.destination.invalid': 'Das ist kein gültiger Zielordner.',
  'clone.destination.needsAuthorization':
    'Beim Klonen werden Sie gefragt, ob in {path} geklont werden darf.',
  'clone.shallow.prefix': 'Flacher Klon mit einer auf',
  'clone.shallow.suffix': 'Commits gekürzten Historie',
  'clone.shallow.invalid': 'Geben Sie eine ganze Zahl von 1 bis 1000000 Commits ein.',
  'clone.progressAria': 'Fortschritt des Klonens',
  'clone.phase.authorizing': 'Warte auf Ihre Freigabe...',
  'clone.phase.connecting': 'Verbinde...',
  'clone.phase.counting': 'Zähle Objekte...',
  'clone.phase.compressing': 'Komprimiere Objekte...',
  'clone.phase.receiving': 'Empfange Objekte...',
  'clone.phase.resolving': 'Löse Deltas auf...',
  'clone.phase.checkingOut': 'Checke Dateien aus...',
  'clone.phase.done': 'Fertig',
  'clone.clone': 'Klonen',
  'clone.cancelClone': 'Klonen abbrechen',
  'clone.cancelling': 'Breche ab...',
  'clone.leftover.changed':
    'Das Klonen wurde beendet. {path} hat sich währenddessen geändert (z. B. durch einen Link ersetzt) und wurde nicht angefasst.',
  'clone.leftover.foreign':
    'Das Klonen wurde beendet. {path} wurde behalten, weil der Ordner Dateien enthält, die nicht aus diesem Klon stammen.',
  'clone.leftover.changedAfterGitCleanup':
    'Das Klonen ist fehlgeschlagen. {path} hat sich währenddessen geändert (z. B. durch einen Link ersetzt). Git hat dort vor dem Beenden seine eigenen Dateien über den Namen entfernt; Dev Commander hat den Ordner nicht weiter angefasst. Prüfen Sie den Ordner und wohin er zeigt.',
  'clone.leftover.failed': 'Das Klonen wurde beendet, aber {path} konnte nicht aufgeräumt werden.',
  'clone.cancelled': 'Das Klonen wurde abgebrochen. Es ist nichts zurückgeblieben.',
  'clone.authorize.declined':
    'Klonen nach {path} wurde nicht erlaubt. Wählen Sie einen anderen Ordner oder erlauben Sie es bei der Rückfrage.',
  'clone.confirmClose.message':
    'Es läuft noch ein Klonvorgang. Abbrechen und den Dialog schließen oder weiterlaufen lassen?',
  'clone.confirmClose.cancelAndClose': 'Klonen abbrechen und schließen',
  'clone.confirmClose.continue': 'Weiter klonen',
  'clone.done.title': 'Das Repository wurde geklont.',
  'clone.done.question': 'Statt des aktuellen Projekts öffnen oder an den Workspace anhängen?',
  'clone.done.open': 'Öffnen',
  'clone.done.attach': 'An Workspace anhängen',
  'clone.toast.cloned': 'Geklont nach {path}',
  'clone.failure.authenticationFailed': 'Anmeldung fehlgeschlagen',
  'clone.failure.authenticationFailed.hint':
    'Git konnte sich nicht anmelden. Richten Sie einen Credential-Helper (HTTPS) ein oder fügen Sie Ihren Schlüssel dem SSH-Agent hinzu und versuchen Sie es erneut. Hosting-Dienste fragen auch dann nach einer Anmeldung, wenn das Repository nicht existiert.',
  'clone.failure.hostKeyVerificationFailed': 'Host-Schlüssel nicht bestätigt',
  'clone.failure.hostKeyVerificationFailed.hint':
    'Der Server steht nicht in known_hosts oder sein Schlüssel hat sich geändert. Verbinden Sie sich einmal per ssh im Terminal und prüfen Sie den Fingerabdruck.',
  'clone.failure.repositoryNotFound': 'Repository nicht gefunden',
  'clone.failure.repositoryNotFound.hint':
    'Prüfen Sie die URL. Private Repositorys melden das auch, wenn Sie keinen Lesezugriff haben.',
  'clone.failure.networkUnreachable': 'Server nicht erreichbar',
  'clone.failure.networkUnreachable.hint':
    'Prüfen Sie den Hostnamen, Ihre Netzwerkverbindung und gegebenenfalls die Proxy-Einstellungen.',
  'clone.failure.destinationNotEmpty': 'Zielordner nicht leer',
  'clone.failure.destinationNotEmpty.hint': 'Wählen Sie einen neuen oder leeren Ordner.',
  'clone.failure.invalidUrl': 'Nicht unterstützte URL',
  'clone.failure.invalidUrl.hint':
    'Verwenden Sie eine https://-, ssh://-, git://- oder user@host:pfad-URL.',
  'clone.failure.gitNotInstalled': 'Git ist nicht installiert',
  'clone.failure.gitNotInstalled.hint':
    'Installieren Sie Git und stellen Sie sicher, dass es im PATH liegt.',
  'clone.failure.cancelled': 'Klonen abgebrochen',
  'clone.failure.cancelled.hint': 'Es ist nichts zurückgeblieben.',
  'clone.failure.other': 'Klonen fehlgeschlagen',
  'clone.failure.other.hint': 'Git hat die folgende Meldung ausgegeben.',
  'clone.grants.title': 'Für das Klonen freigegebene Ordner',
  'clone.grants.hint':
    'In diese Ordner dürfen Repositorys geklont werden (nur in neue oder leere Unterordner). Das ist kein Workspace-Vertrauen.',
  'clone.grants.empty': 'Bisher ist kein Ordner für das Klonen freigegeben.',
  'clone.grants.revoke': 'Widerrufen',
  'clone.grants.revokeAria': 'Klonen nach {path} widerrufen',
  'project.cloneRepository': 'Repository klonen...',
  'settings.vcs.cloneDirectory': 'Standard-Clone-Verzeichnis:',
  'settings.vcs.cloneDirectoryPlaceholder':
    'Automatisch: übergeordneter Ordner des offenen Projekts, sonst ~/DevCommanderProjects',
  'settings.vcs.cloneDirectoryPick': 'Standard-Clone-Verzeichnis auswählen',
  'errors.clone.authenticationFailed': 'Anmeldung fehlgeschlagen: {detail}',
  'errors.clone.hostKeyVerificationFailed': 'Host-Schlüssel nicht bestätigt: {detail}',
  'errors.clone.repositoryNotFound': 'Repository nicht gefunden: {detail}',
  'errors.clone.networkUnreachable': 'Server nicht erreichbar: {detail}',
  'errors.clone.destinationNotEmpty': 'Der Zielordner ist nicht leer.',
  'errors.clone.invalidUrl': 'Nicht unterstützte Repository-URL: {detail}',
  'errors.clone.gitNotInstalled': 'Git ist nicht installiert oder nicht im PATH.',
  'errors.clone.cancelled': 'Das Klonen wurde abgebrochen.',
  'errors.clone.other': 'Klonen fehlgeschlagen: {detail}',
  'errors.clone.destinationNotAuthorized':
    'Klonen nach {path} ist noch nicht erlaubt. Wählen Sie den Ordner über die Ordner-Schaltfläche oder erlauben Sie es bei der Rückfrage.',
  'errors.clone.depth': 'Die Tiefe des flachen Klons muss eine ganze Zahl von 1 bis 1000000 sein.',
  'errors.clone.url.empty': 'Geben Sie eine Repository-URL ein.',
  'errors.clone.url.tooLong': 'Die Repository-URL ist zu lang.',
  'errors.clone.url.control': 'Die Repository-URL enthält Steuerzeichen.',
  'errors.clone.url.option': "Die Repository-URL darf nicht mit '-' beginnen.",
  'errors.clone.url.scheme':
    'Nur https://-, http://-, ssh://-, git://- und file://-URLs können geklont werden.',
  'errors.clone.url.invalid':
    'Keine Repository-URL. Verwenden Sie https://, ssh://, user@host:pfad oder einen absoluten Pfad.',
  'errors.clone.url.transport': "Git-Transport-Helfer ('<transport>::') sind nicht erlaubt.",
  'errors.clone.destination.empty': 'Geben Sie einen Ordnernamen ein.',
  'errors.clone.destination.characters':
    'Der Ordnername enthält Zeichen, die nicht auf jedem System erlaubt sind.',
  'errors.clone.destination.trailing':
    'Der Ordnername darf nicht mit Punkt oder Leerzeichen enden.',
  'errors.clone.destination.option': "Der Ordner darf nicht mit '-' beginnen.",
  'errors.clone.destination.reserved': 'Dieser Ordnername ist unter Windows reserviert.',
  'errors.clone.destination.noHome':
    'Ihr Home-Ordner ist nicht bekannt; verwenden Sie einen vollständigen Pfad.',
  'errors.clone.destination.relative': 'Geben Sie einen vollständigen (absoluten) Pfad ein.',
  'errors.clone.destination.traversal': "Der Pfad darf keine Segmente '.' oder '..' enthalten.",
  'errors.clone.destination.root':
    'In das Stammverzeichnis eines Laufwerks kann nicht geklont werden.',
  'errors.clone.destination.parentIsFile': 'Der übergeordnete Pfad ist eine Datei, kein Ordner.',
  'errors.clone.destination.parentMissing':
    'Der übergeordnete Ordner fehlt. Es kann nur eine fehlende Ordnerebene angelegt werden.',
  'errors.clone.destination.parentNotWritable': 'Der übergeordnete Ordner ist schreibgeschützt.',
  'errors.clone.destination.hidden':
    'Versteckte Ordner (Namen mit führendem Punkt) sind als Klonziel nicht erlaubt.',
  'errors.clone.grant.unavailable':
    'Dieser Ordner kann nicht für das Klonen freigegeben werden: Er muss existieren, oder es darf nur seine letzte Ebene fehlen.',
  'errors.clone.grant.tooBroad':
    'Ein Dateisystem- oder Laufwerksstamm kann nicht für das Klonen freigegeben werden; wählen Sie einen Unterordner.',
  'errors.clone.destination.symlink': 'Das Ziel ist ein symbolischer Link.',

  // Restpunkt 034: Offenen Einrichtungsassistenten beim Öffnen von „Repository klonen“ schützen.
  'clone.confirmCloseOnboarding.title': 'Einrichtungsassistent schließen?',
  'clone.confirmCloseOnboarding.message':
    'Der Einrichtungsassistent ist noch geöffnet. Wenn Sie ihn zum Öffnen von „Repository klonen“ schließen, gehen ungespeicherte Eingaben im Assistenten verloren (z. B. Keymap-Auswahl oder API-Key-Entwurf). Sie können den Assistenten später erneut öffnen.',
  'clone.confirmCloseOnboarding.cancel': 'Abbrechen',
  'clone.confirmCloseOnboarding.confirm': 'Assistent schließen & klonen',
};
