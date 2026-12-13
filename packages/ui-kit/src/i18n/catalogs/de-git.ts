import { I18nCatalog } from '../i18n.models';

/** Prompt 033: `Git >` groups 3 to 7 and the Push, Pull, Rebase, Stash and Unstash dialogs. */
export const DE_GIT_CATALOG: I18nCatalog = {
  // Git context menu, groups 3 to 7
  'git.menu.push': 'Push...',
  'git.menu.pull': 'Pull...',
  'git.menu.fetch': 'Fetch',
  'git.menu.merge': 'Merge...',
  'git.menu.rebase': 'Rebase...',
  'git.menu.branches': 'Branches...',
  'git.menu.newBranch': 'Neuer Branch...',
  'git.menu.newTag': 'Neuer Tag...',
  'git.menu.resetHead': 'HEAD zurücksetzen...',
  'git.menu.stash': 'Änderungen zurückstellen (Stash)...',
  'git.menu.unstash': 'Zurückgestellte Änderungen holen (Unstash)...',
  'git.menu.hosting.github': 'GitHub',
  'git.menu.hosting.gitlab': 'GitLab',
  'git.menu.hosting.none': 'Git-Hosting',
  'git.menu.hosting.noRemote': 'Kein GitHub- oder GitLab-Remote',
  'git.menu.open.github': 'Auf GitHub öffnen',
  'git.menu.open.gitlab': 'Auf GitLab öffnen',
  'git.menu.copyLink.github': 'GitHub-Link kopieren',
  'git.menu.copyLink.gitlab': 'GitLab-Link kopieren',
  'git.menu.createPullRequest.github': 'Pull Request erstellen...',
  'git.menu.createPullRequest.gitlab': 'Merge Request erstellen...',
  'git.menu.viewPullRequests.github': 'Pull Requests anzeigen',
  'git.menu.viewPullRequests.gitlab': 'Merge Requests anzeigen',
  'git.menu.createGist': 'Gist erstellen...',
  'git.menu.manageRemotes': 'Remotes verwalten...',
  'git.menu.clone': 'Klonen...',

  // Shared by the sync dialogs
  'git.sync.loading': 'Wird geladen...',
  'git.sync.remote': 'Remote:',
  'git.sync.noRemote': 'Dieses Repository hat noch kein Remote.',
  'git.sync.manageRemotes': 'Remotes verwalten...',
  'git.sync.unsavedNote':
    '{count, plural, one {# Datei mit ungespeicherten Änderungen wird vorher gespeichert:} other {# Dateien mit ungespeicherten Änderungen werden vorher gespeichert:}}',
  'git.sync.saveFailed':
    '{name} konnte nicht gespeichert werden: {reason}. Git wurde nicht gestartet.',
  'git.sync.resolveConflicts': 'Konflikte lösen...',
  'git.sync.unsupported': 'Dieses Git-Backend unterstützt diese Aktion nicht.',

  // Push
  'git.push.title': 'Commits pushen',
  'git.push.targetBranch': 'Ziel-Branch:',
  'git.push.outgoing':
    '{count, plural, =0 {Keine ausgehenden Commits.} one {# ausgehender Commit:} other {# ausgehende Commits:}}',
  'git.push.truncated': '(nur die neuesten sind aufgeführt)',
  'git.push.upToDate': 'Alles ist aktuell',
  'git.push.newBranch':
    'Den Branch {branch} gibt es auf dem Remote noch nicht; der Push legt ihn an.',
  'git.push.commitsAria': 'Ausgehende Commits',
  'git.push.setUpstream': 'Upstream setzen (-u)',
  'git.push.force': 'Force-Push (--force-with-lease)',
  'git.push.forceWarning': 'Überschreibt die Remote-Historie',
  'git.push.detached':
    'HEAD ist losgelöst (detached). Vor dem Push einen Branch anlegen oder auschecken.',
  'git.push.rejectedHint':
    'Das Remote hat Commits, die lokal noch fehlen. Zuerst pullen, dann erneut pushen.',
  'git.push.confirm': 'Push',
  'git.push.running': 'Push läuft...',

  // Pull
  'git.pull.title': 'Änderungen holen (Pull)',
  'git.pull.into': 'In {branch}',
  'git.pull.branch': 'Branch:',
  'git.pull.noBranches': 'Von {remote} sind noch keine Branches bekannt. Zuerst Fetch ausführen.',
  'git.pull.strategy': 'Strategie',
  'git.pull.merge': 'Merge',
  'git.pull.rebase': 'Rebase (--rebase)',
  'git.pull.conflicts': 'Der Pull wurde mit Konflikten angehalten.',
  'git.pull.confirm': 'Pull',
  'git.pull.running': 'Pull läuft...',

  // Rebase
  'git.rebase.title': 'Aktuellen Branch rebasen',
  'git.rebase.current': '{branch} rebasen auf:',
  'git.rebase.filterAria': 'Branches und Tags filtern',
  'git.rebase.filterPlaceholder': 'Branch oder Tag',
  'git.rebase.ontoAria': 'Branches und Tags als Basis für den Rebase',
  'git.rebase.noMatch': 'Kein Branch und kein Tag passt zum Filter.',
  'git.rebase.more':
    '{count, plural, one {# weiterer Treffer, Filter verfeinern} other {# weitere Treffer, Filter verfeinern}}',
  'git.rebase.kindLocal': 'lokal',
  'git.rebase.kindRemote': 'remote',
  'git.rebase.kindTag': 'Tag',
  'git.rebase.openInteractive': 'Interaktiven Rebase öffnen...',
  'git.rebase.conflicts': 'Der Rebase wurde mit Konflikten angehalten.',
  'git.rebase.abort': 'Rebase abbrechen',
  'git.rebase.confirm': 'Rebase',
  'git.rebase.running': 'Rebase läuft...',

  // Stash and Unstash
  'git.stash.title': 'Änderungen zurückstellen',
  'git.stash.message': 'Nachricht:',
  'git.stash.messagePlaceholder': 'Optionale Beschreibung',
  'git.stash.includeUntracked': 'Unversionierte Dateien einschließen (-u)',
  'git.stash.keepIndex': 'Index behalten (--keep-index)',
  'git.stash.confirm': 'Zurückstellen',
  'git.stash.running': 'Wird zurückgestellt...',
  'git.unstash.title': 'Zurückgestellte Änderungen holen',
  'git.unstash.listAria': 'Stash-Einträge',
  'git.unstash.empty': 'Der Stash ist leer.',
  'git.unstash.loadingPatch': 'Änderungen werden geladen...',
  'git.unstash.patchAria': 'Änderungen des gewählten Stash-Eintrags',
  'git.unstash.apply': 'Anwenden',
  'git.unstash.pop': 'Anwenden und entfernen (Pop)',
  'git.unstash.drop': 'Verwerfen',
  'git.unstash.dropConfirm':
    '{ref} verwerfen? Die Änderungen werden gelöscht und lassen sich hier nicht wiederherstellen.',
  'git.unstash.conflicts':
    'Das Zurückholen wurde mit Konflikten angehalten. Der Stash-Eintrag bleibt erhalten.',

  // Toasts
  'git.toast.pushed': '{target} gepusht',
  'git.toast.pulled': '{target} geholt (Pull)',
  'git.toast.rebased': 'Auf {target} rebased',
  'git.toast.stashed': 'Änderungen zurückgestellt: {target}',
  'git.toast.stashApplied': '{target} angewendet',
  'git.toast.stashPopped': '{target} angewendet und entfernt',
  'git.toast.stashDropped': '{target} verworfen',
  'git.toast.fetched': 'Alle Remotes abgerufen (Fetch)',
  'git.toast.fetchFailed': 'Git Fetch fehlgeschlagen',
  'git.toast.updated': 'Projekt aktualisiert (pull --rebase)',
  'git.toast.updateFailed': 'Projekt aktualisieren fehlgeschlagen',
  'git.toast.updateConflicts': 'Projekt aktualisieren wurde mit Konflikten angehalten',
  'git.toast.linkFailed': 'Der Web-Link konnte nicht erstellt werden',
  'git.toast.linkCopied': 'Link in die Zwischenablage kopiert',
  'git.toast.copyFailed': 'Der Link konnte nicht kopiert werden ({reason})',
  'git.toast.clipboardUnavailable': 'Die Zwischenablage ist nicht verfügbar',
  'git.toast.pushBranchFirst':
    'Zuerst den Branch pushen: Er hat auf dem Hosting-Remote noch keinen Upstream.',
  'git.toast.gistReadFailed': '{name} konnte für den Gist nicht gelesen werden',
  'git.push.noCommits': 'Das Repository hat noch keinen Commit. Erst committen, dann pushen.',
  'git.stash.nothingToStash': 'Keine lokalen Änderungen zum Zurückstellen',
  'git.stash.noInitialCommit':
    'Das Repository hat noch keinen Commit; es gibt nichts, wogegen zurückgestellt werden könnte.',
  'git.toast.noRemote': 'Dieses Repository hat noch kein Remote',
  'git.toast.stashEmpty': 'Der Stash ist leer',
  'git.toast.revisionTabTarget':
    'Der aktive Tab ist eine schreibgeschützte Revision, keine Datei des Projekts. Die Datei in der Projektansicht wählen oder öffnen.',
  'git.operation.title': 'Git-Vorgang läuft',
  'git.operation.merge':
    'Ein Merge läuft und wartet auf dich (Konflikte oder ein Commit, der nicht erstellt werden konnte).',
  'git.operation.rebase':
    'Ein Rebase läuft und wartet auf dich (Konflikte oder ein Schritt, der nicht abgeschlossen werden konnte).',
  'git.operation.cherryPick': 'Ein Cherry-Pick läuft und wartet auf dich.',
  'git.operation.revert': 'Ein Revert läuft und wartet auf dich.',
  'git.operation.bisect': 'Eine Bisect-Sitzung läuft.',
  'git.operation.abort': 'Abbrechen',
  'git.operation.aborted': 'Der Vorgang wurde abgebrochen; das Repository steht wieder wie vorher.',
  'git.pull.autostashConflict':
    'Aktualisiert, aber deine lokalen Änderungen ergaben beim Zurückholen Konflikte. Sie bleiben im Stash; Konflikte lösen oder den Stash später anwenden.',
  'git.operation.abortConfirm':
    'Wirklich abbrechen? Alles seit dem Anhalten wird verworfen, auch Änderungen, die du in den Dateien dieses Vorgangs gemacht und gespeichert hast. Ungespeicherte Änderungen im Editor werden nicht gespeichert und bleiben im Editor.',
  'git.rebase.autostashConflict':
    'Rebase abgeschlossen, aber deine lokalen Änderungen ergaben beim Zurückholen Konflikte. Sie bleiben im Stash; Konflikte lösen oder den Stash später anwenden.',
};
