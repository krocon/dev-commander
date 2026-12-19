import { I18nCatalog } from '../i18n.models';

/** Prompt 034: Clone Repository dialog, clone errors, clone folder grants. */
export const EN_CLONE_CATALOG: I18nCatalog = {
  'clone.title': 'Clone Repository',
  'clone.sources': 'Sources',
  'clone.source.repositoryUrl': 'Repository URL',
  'clone.versionControl': 'Version control:',
  'clone.versionControlAria': 'Version control system',
  'clone.url': 'URL:',
  'clone.url.showHistory': 'Show recent URLs',
  'clone.url.history': 'Recent repository URLs',
  'clone.url.historyEmpty': 'No recent URLs',
  'clone.url.clearHistory': 'Clear History',
  'clone.url.required': 'Enter the URL of the repository to clone.',
  'clone.url.credentialsWarning':
    'The URL contains credentials. Git stores them in .git/config of the clone; prefer a credential helper or SSH.',
  'clone.url.unencrypted': 'Unencrypted connection: the data is transferred without encryption.',
  'clone.into': 'Clone into:',
  'clone.pickDirectory': 'Choose the folder to clone into',
  'clone.destination.required': 'Enter the folder to clone into.',
  'clone.destination.notEmpty': 'The destination folder already exists and is not empty.',
  'clone.destination.parentMissing':
    'The parent folder does not exist. Only one missing folder level can be created.',
  'clone.destination.parentNotWritable': 'The parent folder is not writable.',
  'clone.destination.invalid': 'This is not a valid destination folder.',
  'clone.destination.needsAuthorization': 'Clone will ask you to allow cloning into {path}.',
  'clone.shallow.prefix': 'Shallow clone with a history truncated to',
  'clone.shallow.suffix': 'commits',
  'clone.shallow.invalid': 'Enter a whole number of commits from 1 to 1000000.',
  'clone.progressAria': 'Clone progress',
  'clone.phase.authorizing': 'Waiting for your permission...',
  'clone.phase.connecting': 'Connecting...',
  'clone.phase.counting': 'Counting objects...',
  'clone.phase.compressing': 'Compressing objects...',
  'clone.phase.receiving': 'Receiving objects...',
  'clone.phase.resolving': 'Resolving deltas...',
  'clone.phase.checkingOut': 'Checking out files...',
  'clone.phase.done': 'Done',
  'clone.clone': 'Clone',
  'clone.cancelClone': 'Cancel Clone',
  'clone.cancelling': 'Cancelling...',
  'clone.leftover.changed':
    'The clone was stopped. {path} changed during the clone (for example replaced by a link) and was left untouched.',
  'clone.leftover.foreign':
    'The clone was stopped. {path} was kept because it contains files that did not come from this clone.',
  'clone.leftover.changedAfterGitCleanup':
    'The clone failed. {path} changed during the clone (for example replaced by a link). Git removed its own files there by name before stopping; Dev Commander did not touch it further. Check the folder and where it points.',
  'clone.leftover.failed': 'The clone was stopped, but {path} could not be cleaned up.',
  'clone.cancelled': 'The clone was cancelled. Nothing was left behind.',
  'clone.authorize.declined':
    'Cloning into {path} was not allowed. Choose another folder or allow it when asked.',
  'clone.confirmClose.message':
    'A clone is still running. Cancel it and close the dialog, or let it continue?',
  'clone.confirmClose.cancelAndClose': 'Cancel Clone and Close',
  'clone.confirmClose.continue': 'Continue Cloning',
  'clone.done.title': 'The repository was cloned.',
  'clone.done.question': 'Open it instead of the current project, or attach it to the workspace?',
  'clone.done.open': 'Open',
  'clone.done.attach': 'Attach to Workspace',
  'clone.toast.cloned': 'Cloned into {path}',
  'clone.failure.authenticationFailed': 'Authentication failed',
  'clone.failure.authenticationFailed.hint':
    'Git could not log in. Set up a credential helper (HTTPS) or add your key to the SSH agent, then try again. Hosting services also ask for a login when the repository does not exist.',
  'clone.failure.hostKeyVerificationFailed': 'Host key verification failed',
  'clone.failure.hostKeyVerificationFailed.hint':
    'The server is not in known_hosts or its key changed. Connect once with ssh in a terminal and verify the fingerprint.',
  'clone.failure.repositoryNotFound': 'Repository not found',
  'clone.failure.repositoryNotFound.hint':
    'Check the URL. Private repositories also report this when you are not allowed to read them.',
  'clone.failure.networkUnreachable': 'Server not reachable',
  'clone.failure.networkUnreachable.hint':
    'Check the host name, your network connection and any proxy settings.',
  'clone.failure.destinationNotEmpty': 'Destination folder not empty',
  'clone.failure.destinationNotEmpty.hint': 'Choose a new or empty folder.',
  'clone.failure.invalidUrl': 'Unsupported URL',
  'clone.failure.invalidUrl.hint': 'Use an https://, ssh://, git:// or user@host:path URL.',
  'clone.failure.gitNotInstalled': 'Git is not installed',
  'clone.failure.gitNotInstalled.hint': 'Install Git and make sure it is on the PATH.',
  'clone.failure.cancelled': 'Clone cancelled',
  'clone.failure.cancelled.hint': 'Nothing was left behind.',
  'clone.failure.other': 'Clone failed',
  'clone.failure.other.hint': 'Git reported the message below.',
  'clone.grants.title': 'Folders allowed for cloning',
  'clone.grants.hint':
    'Repositories may be cloned into these folders (new or empty subfolders only). This is not Workspace Trust.',
  'clone.grants.empty': 'No folder has been allowed for cloning yet.',
  'clone.grants.revoke': 'Revoke',
  'clone.grants.revokeAria': 'Revoke cloning into {path}',
  'project.cloneRepository': 'Clone Repository...',
  'settings.vcs.cloneDirectory': 'Default clone directory:',
  'settings.vcs.cloneDirectoryPlaceholder':
    'Automatic: parent of the open project, else ~/DevCommanderProjects',
  'settings.vcs.cloneDirectoryPick': 'Choose the default clone directory',
  'errors.clone.authenticationFailed': 'Authentication failed: {detail}',
  'errors.clone.hostKeyVerificationFailed': 'Host key verification failed: {detail}',
  'errors.clone.repositoryNotFound': 'Repository not found: {detail}',
  'errors.clone.networkUnreachable': 'Server not reachable: {detail}',
  'errors.clone.destinationNotEmpty': 'The destination folder is not empty.',
  'errors.clone.invalidUrl': 'Unsupported repository URL: {detail}',
  'errors.clone.gitNotInstalled': 'Git is not installed or not on the PATH.',
  'errors.clone.cancelled': 'The clone was cancelled.',
  'errors.clone.other': 'Clone failed: {detail}',
  'errors.clone.destinationNotAuthorized':
    'Cloning into {path} is not allowed yet. Choose the folder with the folder button or allow it when asked.',
  'errors.clone.depth': 'The shallow clone depth must be a whole number from 1 to 1000000.',
  'errors.clone.url.empty': 'Enter a repository URL.',
  'errors.clone.url.tooLong': 'The repository URL is too long.',
  'errors.clone.url.control': 'The repository URL contains control characters.',
  'errors.clone.url.option': "The repository URL must not start with '-'.",
  'errors.clone.url.scheme':
    'Only https://, http://, ssh://, git:// and file:// URLs can be cloned.',
  'errors.clone.url.invalid':
    'Not a repository URL. Use https://, ssh://, user@host:path or an absolute path.',
  'errors.clone.url.transport': "Git transport helpers ('<transport>::') are not allowed.",
  'errors.clone.destination.empty': 'Enter a folder name.',
  'errors.clone.destination.characters':
    'The folder name contains characters that are not allowed on every system.',
  'errors.clone.destination.trailing': 'The folder name must not end with a dot or space.',
  'errors.clone.destination.option': "The folder must not start with '-'.",
  'errors.clone.destination.reserved': 'This folder name is reserved on Windows.',
  'errors.clone.destination.noHome': 'Your home folder is not known; use a full path.',
  'errors.clone.destination.relative': 'Enter a full (absolute) path.',
  'errors.clone.destination.traversal': "The path must not contain '.' or '..' segments.",
  'errors.clone.destination.root': 'Cannot clone into the root of a drive.',
  'errors.clone.destination.parentIsFile': 'The parent path is a file, not a folder.',
  'errors.clone.destination.parentMissing':
    'The parent folder does not exist. Only one missing folder level can be created.',
  'errors.clone.destination.parentNotWritable': 'The parent folder is not writable.',
  'errors.clone.destination.hidden':
    'Hidden folders (names starting with a dot) are not allowed as clone targets.',
  'errors.clone.grant.unavailable':
    'This folder cannot be released for cloning: it must exist, or only its last level may be missing.',
  'errors.clone.grant.tooBroad':
    'A filesystem or drive root cannot be released for cloning; choose a subfolder.',
  'errors.clone.destination.symlink': 'The destination is a symbolic link.',

  // Restpunkt 034: Protect open Onboarding Wizard when opening Clone Repository.
  'clone.confirmCloseOnboarding.title': 'Close Setup Wizard?',
  'clone.confirmCloseOnboarding.message':
    'The setup wizard is still open. Closing it to open Clone Repository will discard unsaved inputs in the wizard (such as your keymap choice or API key draft). You can reopen the wizard later.',
  'clone.confirmCloseOnboarding.cancel': 'Cancel',
  'clone.confirmCloseOnboarding.confirm': 'Close Setup & Clone',
};
