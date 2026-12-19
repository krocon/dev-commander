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
  /** Restpunkt 034: confirmation guard before closing an open Onboarding Wizard. */
  readonly confirmCloseOnboardingOpen = signal<boolean>(false);

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('git.clone', () => this.open());
  }

  /**
   * Opens Clone Repository directly when the Onboarding Wizard is closed. If the wizard is open,
   * asks for explicit confirmation instead of silently closing it and discarding user inputs.
   */
  open(): void {
    if (this.request() !== null) {
      return;
    }
    if (this.wb.onboardingOpen()) {
      this.confirmCloseOnboardingOpen.set(true);
      return;
    }
    this.request.set({ hasProject: this.wb.explorerService.openProjects().length > 0 });
  }

  cancelCloseOnboarding(): void {
    this.confirmCloseOnboardingOpen.set(false);
  }

  confirmCloseOnboardingAndOpen(): void {
    this.confirmCloseOnboardingOpen.set(false);
    if (this.wb.onboardingOpen()) {
      this.wb.onboardingOpen.set(false);
    }
    this.request.set({ hasProject: this.wb.explorerService.openProjects().length > 0 });
  }

  close(): void {
    this.confirmCloseOnboardingOpen.set(false);
    this.request.set(null);
  }
}
