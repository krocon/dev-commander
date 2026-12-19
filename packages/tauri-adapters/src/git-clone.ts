import type {
  CloneOptions,
  CloneProgressEvent,
  CloneTargetRequest,
  CloneTargetValidation,
  GitCloneApi,
} from '@dev-commander/git-browser/backend';
import { TauriGitHostingBackend } from './git-hosting';
import { createIpcChannel, invokeCommand } from './ipc';

/** `git_clone_*` commands (Prompt 034); base class of `TauriGitBackend`. */
export class TauriGitCloneBackend extends TauriGitHostingBackend implements GitCloneApi {
  startClone(
    options: CloneOptions,
    cloneId: string,
    onProgress: (event: CloneProgressEvent) => void,
  ): Promise<string> {
    const channel = createIpcChannel<CloneProgressEvent>(onProgress);
    return invokeCommand<string>('git_clone_start', {
      options: {
        url: options.url,
        destination: options.destination,
        depth: options.depth ?? null,
        accountId: options.accountId ?? null,
      },
      cloneId,
      onProgress: channel,
    });
  }

  cancelClone(cloneId: string): Promise<boolean> {
    return invokeCommand<boolean>('git_clone_cancel', { cloneId });
  }

  validateCloneTarget(request: CloneTargetRequest): Promise<CloneTargetValidation> {
    return invokeCommand<CloneTargetValidation>('git_clone_validate_target', {
      url: request.url,
      destination: request.destination ?? null,
      baseDirectory: request.baseDirectory ?? null,
    });
  }

  defaultCloneDirectory(): Promise<string> {
    return invokeCommand<string>('git_clone_default_directory');
  }

  pickCloneDirectory(defaultPath?: string | null): Promise<string | null> {
    return invokeCommand<string | null>('git_clone_pick_directory', {
      defaultPath: defaultPath ?? null,
    });
  }

  authorizeCloneParent(parent: string): Promise<boolean> {
    return invokeCommand<boolean>('git_clone_authorize_parent', { parent });
  }

  listCloneParents(): Promise<readonly string[]> {
    return invokeCommand<string[]>('git_clone_list_parents');
  }

  revokeCloneParent(parent: string): Promise<readonly string[]> {
    return invokeCommand<string[]>('git_clone_revoke_parent', { parent });
  }

  cloneUrlHistory(): Promise<readonly string[]> {
    return invokeCommand<string[]>('git_clone_url_history');
  }

  clearCloneUrlHistory(): Promise<void> {
    return invokeCommand<void>('git_clone_clear_url_history');
  }
}
