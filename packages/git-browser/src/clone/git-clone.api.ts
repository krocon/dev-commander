/**
 * Clone Repository backend contract (Prompt 034). Mirrors `crates/dc-git/src/clone.rs`
 * (`CloneOptions`, `CloneProgressEvent`, `CloneTargetValidation`) and the `git_clone_*`
 * commands. Every method is required: the Tauri adapter calls Rust, the in-memory backend
 * (web mode and Vitest only) simulates.
 */

export type CloneProgressPhase =
  'connecting' | 'counting' | 'compressing' | 'receiving' | 'resolving' | 'checkingOut' | 'done';

export type CloneFailureKind =
  | 'authenticationFailed'
  | 'hostKeyVerificationFailed'
  | 'repositoryNotFound'
  | 'networkUnreachable'
  | 'destinationNotEmpty'
  | 'invalidUrl'
  | 'gitNotInstalled'
  | 'cancelled'
  | 'other';

export type CloneUrlWarning = 'unencrypted' | 'credentialsInUrl';

export type CloneDestinationState =
  | 'free'
  | 'existsEmpty'
  | 'existsNotEmpty'
  | 'parentMissing'
  | 'parentNotWritable'
  | 'invalid'
  /** The parent folder is not released for cloning yet: nothing about it is disclosed. */
  | 'unchecked';

export interface CloneOptions {
  readonly url: string;
  /** New or empty folder; `~` is resolved by the backend. */
  readonly destination: string;
  /** Shallow clone (`--depth n`), omitted for a full clone. */
  readonly depth?: number | null;
  /** Optional connected VCS hosting account ID used for process-local HTTPS credentials. */
  readonly accountId?: string | null;
}

export interface CloneProgressEvent {
  readonly phase: CloneProgressPhase;
  readonly percent?: number | null;
  /** Git's line, credentials already redacted. */
  readonly message: string;
}

export interface CloneTargetValidation {
  readonly urlValid: boolean;
  /** i18n key why the URL is invalid. */
  readonly urlError?: string | null;
  readonly urlWarnings: readonly CloneUrlWarning[];
  /** Target folder (`~` resolved; derived from the base folder in automatic mode). */
  readonly destination?: string | null;
  readonly destinationState: CloneDestinationState;
  /** i18n key why the target is invalid. */
  readonly destinationError?: string | null;
  readonly parentAuthorized: boolean;
  /** Folder a native confirmation would release for cloning. */
  readonly parentToAuthorize?: string | null;
  readonly suggestedDirectoryName?: string | null;
}

/** Either `destination` (typed by the user) or `baseDirectory` (automatic derivation). */
export interface CloneTargetRequest {
  readonly url: string;
  readonly destination?: string | null;
  readonly baseDirectory?: string | null;
}

export interface GitCloneApi {
  /** Clones; resolves with the canonical repository path. Rejects with `errors.clone.*`. */
  startClone(
    options: CloneOptions,
    cloneId: string,
    onProgress: (event: CloneProgressEvent) => void,
  ): Promise<string>;
  /** Requests cancellation; `false` when no clone with this id runs. */
  cancelClone(cloneId: string): Promise<boolean>;
  validateCloneTarget(request: CloneTargetRequest): Promise<CloneTargetValidation>;
  /** Configured folder, else parent of the active project, else `~/DevCommanderProjects`. */
  defaultCloneDirectory(): Promise<string>;
  /** Native folder dialog; the picked folder is released for cloning for this session. */
  pickCloneDirectory(defaultPath?: string | null): Promise<string | null>;
  /** Native confirmation; `true` when the folder was released and persisted. */
  authorizeCloneParent(parent: string): Promise<boolean>;
  listCloneParents(): Promise<readonly string[]>;
  revokeCloneParent(parent: string): Promise<readonly string[]>;
  /** Repository URL history, newest first, without credentials. */
  cloneUrlHistory(): Promise<readonly string[]>;
  clearCloneUrlHistory(): Promise<void>;
}
