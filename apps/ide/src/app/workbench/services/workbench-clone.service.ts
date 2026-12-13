import { Injectable, signal } from '@angular/core';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { WorkbenchHost } from './workbench-host.token';

/** The open `Clone Repository` dialog; `hasProject` decides what happens after the clone. */
export interface CloneDialogRequest {
  readonly hasProject: boolean;
}

/**
 * Entry point of `Clone Repository` (Prompt 034): the action `git.clone` behind the Welcome
 * screen, the command palette, the native `Git` menu, the project switcher and `Git > Clone...`.
 * Deliberately tiny; the dialog and its host are loaded on demand by the modals host.
 */
@Injectable({ providedIn: 'root' })
export class WorkbenchCloneService {
  private wb!: WorkbenchHost;
  readonly request = signal<CloneDialogRequest | null>(null);

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('git.clone', () => this.open());
  }

  /**
   * One modal at a time: the first-run setup wizard opens on its own on the Welcome screen, and
   * `git.clone` can still arrive from the native menu or a shortcut. The user's explicit choice
   * wins; the wizard closes (it is not marked completed and comes back on the next start).
   */
  open(): void {
    if (this.wb.onboardingOpen()) {
      this.wb.onboardingOpen.set(false);
    }
    this.request.set({ hasProject: this.wb.explorerService.openProjects().length > 0 });
  }

  close(): void {
    this.request.set(null);
  }
}
