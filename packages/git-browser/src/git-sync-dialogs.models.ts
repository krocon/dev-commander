import type { GitBackendApi, GitOperationKind } from './git-backend.api';

/**
 * What a host editor offers the dialogs that change the working tree (Pull, Rebase, Stash,
 * Unstash). The Git browser package knows no editor; the IDE implements this so that unsaved
 * edits are saved before Git touches the files and open editors are reloaded afterwards.
 */
export interface GitWorkingCopyHost {
  /** Open files with unsaved edits inside `repoPath`, as shown to the user. */
  unsavedFiles(repoPath: string): Promise<readonly string[]>;
  /** Saves exactly those files. Rejects when a save fails; the Git operation then does not run. */
  saveUnsaved(repoPath: string): Promise<void>;
  /** Git changed files on disk: reload open editors, refresh status and repository facts. */
  afterWorkingTreeChange(repoPath: string): Promise<void>;
  /**
   * Runs `operation` while the host starts no Git queries of its own for `repoPath` (status,
   * repository facts, gutter diffs) and after the running ones finished, so no background
   * `index.lock` collides with the writing operation (Checklist E19/E23).
   */
  exclusive<T>(repoPath: string, operation: () => Promise<T>): Promise<T>;
}

/** Outcome a sync dialog reports to its host after Git finished successfully. */
export interface GitSyncCompletedEvent {
  readonly kind:
    'push' | 'pull' | 'update' | 'reset' | 'rebase' | 'stash' | 'apply' | 'pop' | 'drop';
  /** Git's own output (may be empty). */
  readonly output: string;
  /** Short description for the toast, e.g. `main -> origin/main` or `stash@{0}`. */
  readonly target: string;
}

/**
 * Text of a failed Git call for a dialog or toast: a translated message when the backend sent a
 * catalog key, otherwise Git's own message without the generic "Internal error:" prefix the
 * IPC error formatter adds for the error code.
 */
export function errorText(err: unknown): string {
  const rec = err as { messageKey?: unknown; cause?: unknown } | null;
  if (err instanceof Error && typeof rec?.messageKey === 'string') {
    return err.message;
  }
  const cause = rec?.cause as { message?: unknown } | undefined;
  if (cause && typeof cause.message === 'string' && cause.message) {
    return cause.message;
  }
  return err instanceof Error ? err.message : String(err);
}

/** The merge, rebase, cherry-pick, revert or bisect Git stopped in; `null` if none or unknown. */
export async function operationInProgress(
  backend: GitBackendApi,
  repoPath: string,
): Promise<GitOperationKind | null> {
  try {
    return (await backend.repoContextSummary(repoPath)).operationInProgress ?? null;
  } catch {
    return null;
  }
}

/** True when the repository is left with conflicts (after a failed pull, rebase or unstash). */
export async function hasConflicts(backend: GitBackendApi, repoPath: string): Promise<boolean> {
  try {
    return (await backend.getStatus(repoPath)).hasConflicts;
  } catch {
    return false;
  }
}

/**
 * Runs a Git operation that rewrites files: unsaved edits are saved first (the operation does
 * not start when that fails), and the host reloads open editors afterwards, also after a failure
 * or a conflict, because Git may have written files before it stopped.
 */
export async function runOnWorkingCopy<T>(
  host: GitWorkingCopyHost | null,
  repoPath: string,
  operation: () => Promise<T>,
): Promise<T> {
  if (!host) {
    return operation();
  }
  let started = false;
  try {
    return await host.exclusive(repoPath, async () => {
      await host.saveUnsaved(repoPath);
      started = true;
      return operation();
    });
  } finally {
    if (started) {
      await host.afterWorkingTreeChange(repoPath).catch(() => undefined);
    }
  }
}

/**
 * Like [`runOnWorkingCopy`] but without saving unsaved editor buffers first: for operations
 * that reset the working tree (`--abort`), where saving would hand the change to the reset.
 * Still exclusive and still followed by the editor reload.
 */
export async function runWithoutSaving<T>(
  host: GitWorkingCopyHost | null,
  repoPath: string,
  operation: () => Promise<T>,
): Promise<T> {
  if (!host) {
    return operation();
  }
  try {
    return await host.exclusive(repoPath, operation);
  } finally {
    await host.afterWorkingTreeChange(repoPath).catch(() => undefined);
  }
}
