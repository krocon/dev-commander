import { Injectable, inject, signal } from '@angular/core';
import { IdeBackendApi } from '../core/backend/ide-backend.api';
import { LazyWorkbenchServices } from './services/lazy-workbench-services';

/**
 * Decides when the "Do you trust this folder?" dialog must be shown.
 *
 * A folder nobody decided on yet is restricted by default, which silently blocks the
 * terminal, scripts, and Git hooks. The dialog makes that explicit once per folder:
 * both answers are persisted by the backend, so the question is not asked again.
 */
@Injectable({ providedIn: 'root' })
export class WorkspaceTrustPromptService {
  private readonly backend = inject(IdeBackendApi);
  private readonly lazyServices = inject(LazyWorkbenchServices);
  private readonly security = this.lazyServices.securityService;

  /** Folder the dialog is currently asking about, or `null` when it is closed. */
  readonly pendingRoot = signal<string | null>(null);
  readonly busy = signal<boolean>(false);

  private readonly askedThisSession = new Set<string>();
  private generation = 0;

  /** Call whenever a workspace folder becomes active. */
  async evaluate(root: string): Promise<void> {
    const folder = root.trim();
    const gen = ++this.generation;
    if (this.pendingRoot() !== null && this.pendingRoot() !== folder) {
      this.pendingRoot.set(null);
    }
    if (!folder || this.askedThisSession.has(folder)) {
      return;
    }
    let state: 'trusted' | 'restricted' | 'undecided' | null;
    try {
      state = await this.backend.workspaceTrustPromptState(folder);
    } catch {
      // Without a readable trust store the backend keeps the folder restricted; do not nag.
      return;
    }
    if (gen !== this.generation || state !== 'undecided') {
      return;
    }
    await this.lazyServices.loadSecurityCenter();
    this.askedThisSession.add(folder);
    this.pendingRoot.set(folder);
  }

  async trust(): Promise<void> {
    const folder = this.pendingRoot();
    if (!folder || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      await this.security.trustFolderConfirmed(folder);
    } finally {
      this.busy.set(false);
      this.pendingRoot.set(null);
    }
  }

  /** Persists the choice as an explicit restriction so the dialog does not return. */
  stayRestricted(): void {
    const folder = this.pendingRoot();
    if (!folder) {
      return;
    }
    this.security.revokeFolderTrust(folder);
    this.pendingRoot.set(null);
  }

  /** Dialog dismissed without a choice: stay restricted now, ask again on the next start. */
  decideLater(): void {
    this.pendingRoot.set(null);
  }
}
