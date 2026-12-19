import type {
  CloneOptions,
  CloneProgressEvent,
  CloneProgressPhase,
  CloneTargetRequest,
  CloneTargetValidation,
  GitCloneApi,
} from './clone/git-clone.api';
import { stripUrlCredentials } from './clone/clone-repository.models';
import { InMemoryGitHostingBackend } from './git-backend.in-memory-hosting';

const PHASES: readonly CloneProgressPhase[] = [
  'connecting',
  'counting',
  'compressing',
  'receiving',
  'resolving',
  'checkingOut',
];

function deriveName(url: string): string | null {
  const path = url.trim().split(/[?#]/)[0] ?? '';
  const last = path
    .split(/[/\\:]/)
    .filter((s) => s.length > 0)
    .pop();
  const name = (last ?? '').replace(/\.git$/i, '');
  return name ? name : null;
}

function isValidUrl(url: string): boolean {
  const u = url.trim();
  return (
    u.length > 0 &&
    !u.startsWith('-') &&
    !u.includes('::') &&
    (/^(https?|ssh|git|file):\/\/./i.test(u) || /^[^/\s]+@[^/\s]+:.+/.test(u) || u.startsWith('/'))
  );
}

function errorWith(messageKey: string, message: string): Error {
  return Object.assign(new Error(message), { messageKey, code: 'invalidInput' });
}

/**
 * Deterministic clone simulation for the browser preview (`pnpm start`) and Vitest. Never used
 * in the desktop app, where `TauriGitCloneBackend` runs the real clone engine. Folders below
 * `/workspace` count as released; `existingFolders` holds folders that already have content.
 */
export class InMemoryGitCloneBackend extends InMemoryGitHostingBackend implements GitCloneApi {
  /** Simulated delay between two progress phases (ms). */
  cloneStepMs = 30;
  readonly existingFolders = new Set<string>(['/workspace/dev-commander']);
  private readonly grants = new Set<string>(['/workspace']);
  private readonly running = new Map<string, () => void>();
  private history: string[] = [];

  private released(parent: string): boolean {
    return [...this.grants].some((g) => parent === g || parent.startsWith(`${g}/`));
  }

  startClone(
    options: CloneOptions,
    cloneId: string,
    onProgress: (event: CloneProgressEvent) => void,
  ): Promise<string> {
    const dest = options.destination.trim().replace(/\/+$/, '');
    const parent = dest.slice(0, dest.lastIndexOf('/')) || '/';
    if (!isValidUrl(options.url)) {
      return Promise.reject(errorWith('errors.clone.invalidUrl', 'Invalid repository URL'));
    }
    if (!this.released(parent)) {
      return Promise.reject(
        Object.assign(new Error('Cloning into this folder is not allowed yet.'), {
          code: 'permissionDenied',
          messageKey: 'errors.clone.destinationNotAuthorized',
        }),
      );
    }
    if (this.existingFolders.has(dest)) {
      return Promise.reject(
        errorWith('errors.clone.destinationNotEmpty', 'The destination folder is not empty'),
      );
    }
    return new Promise<string>((resolve, reject) => {
      let step = 0;
      let timer: ReturnType<typeof setTimeout> | null = null;
      const finish = () => {
        this.running.delete(cloneId);
        if (timer !== null) clearTimeout(timer);
      };
      this.running.set(cloneId, () => {
        finish();
        reject(
          Object.assign(new Error('The clone was cancelled'), {
            code: 'cancelled',
            messageKey: 'errors.clone.cancelled',
          }),
        );
      });
      const tick = () => {
        if (step < PHASES.length) {
          const phase = PHASES[step];
          onProgress({ phase, percent: phase === 'connecting' ? null : 100, message: phase });
          step += 1;
          timer = setTimeout(tick, this.cloneStepMs);
          return;
        }
        finish();
        this.existingFolders.add(dest);
        const display = stripUrlCredentials(options.url.trim());
        this.history = [display, ...this.history.filter((u) => u !== display)].slice(0, 20);
        onProgress({ phase: 'done', percent: 100, message: display });
        resolve(dest);
      };
      timer = setTimeout(tick, 0);
    });
  }

  cancelClone(cloneId: string): Promise<boolean> {
    const cancel = this.running.get(cloneId);
    cancel?.();
    return Promise.resolve(cancel !== undefined);
  }

  validateCloneTarget(request: CloneTargetRequest): Promise<CloneTargetValidation> {
    const urlValid = isValidUrl(request.url);
    const name = deriveName(request.url);
    const typed = request.destination?.trim();
    const base = request.baseDirectory?.trim().replace(/\/+$/, '');
    const destination = typed || (base && name ? `${base}/${name}` : null);
    const parent = destination ? destination.slice(0, destination.lastIndexOf('/')) || '/' : null;
    const authorized = parent !== null && this.released(parent);
    const credentials = /^https?:\/\/[^/@]+@/i.test(request.url.trim());
    return Promise.resolve({
      urlValid,
      urlError: urlValid ? null : 'errors.clone.url.invalid',
      urlWarnings: [
        ...(/^(http|git):\/\//i.test(request.url.trim()) ? (['unencrypted'] as const) : []),
        ...(credentials ? (['credentialsInUrl'] as const) : []),
      ],
      destination,
      destinationState:
        destination === null || !authorized
          ? 'unchecked'
          : this.existingFolders.has(destination)
            ? 'existsNotEmpty'
            : 'free',
      destinationError: null,
      parentAuthorized: authorized,
      parentToAuthorize: parent,
      suggestedDirectoryName: name,
    });
  }

  defaultCloneDirectory(): Promise<string> {
    return Promise.resolve('/workspace');
  }

  pickCloneDirectory(): Promise<string | null> {
    this.grants.add('/workspace/picked');
    return Promise.resolve('/workspace/picked');
  }

  authorizeCloneParent(parent: string): Promise<boolean> {
    this.grants.add(parent.replace(/\/+$/, ''));
    return Promise.resolve(true);
  }

  listCloneParents(): Promise<readonly string[]> {
    return Promise.resolve([...this.grants].filter((g) => g !== '/workspace'));
  }

  revokeCloneParent(parent: string): Promise<readonly string[]> {
    this.grants.delete(parent);
    return this.listCloneParents();
  }

  cloneUrlHistory(): Promise<readonly string[]> {
    return Promise.resolve([...this.history]);
  }

  clearCloneUrlHistory(): Promise<void> {
    this.history = [];
    return Promise.resolve();
  }
}
