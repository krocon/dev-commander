import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { CloneRepositoryDialogComponent } from '@dev-commander/git-browser';
import { GIT_BACKEND_API, GitBackendApi } from '@dev-commander/git-browser/backend';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import { OnboardingWizardComponent } from '@dev-commander/ide-workbench/onboarding';
import { EDITOR_BACKEND_API, InMemoryEditorBackend } from '@dev-commander/super-editor';
import { ContextMenuItem } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { WorkbenchCloneDialogComponent } from './workbench/workbench-clone-dialog.component';

/** Boots the real IDE shell; the Git double answers the calls the shell and the dialog make. */
async function bootIde() {
  const git = {
    getStatus: vi.fn(async () => ({
      branch: 'main',
      headHash: 'abc',
      detached: false,
      ahead: 0,
      behind: 0,
      hasConflicts: false,
      files: [],
    })),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
    listRemotes: vi.fn(async () => []),
    stashList: vi.fn(async () => []),
    repoContextSummary: vi.fn(async () => ({
      isGitRepo: true,
      branch: 'main',
      headShortHash: 'abc',
      stashCount: 0,
      remoteCount: 0,
      hostingProvider: null,
      hasLocalChanges: false,
      operationInProgress: null,
    })),
    defaultCloneDirectory: vi.fn(async () => '/home/me/DevCommanderProjects'),
    cloneUrlHistory: vi.fn(async () => []),
    validateCloneTarget: vi.fn(async () => ({
      urlValid: false,
      urlError: 'errors.clone.url.empty',
      urlWarnings: [],
      destination: null,
      destinationState: 'unchecked' as const,
      destinationError: null,
      parentAuthorized: false,
      parentToAuthorize: null,
      suggestedDirectoryName: null,
    })),
  } satisfies Partial<GitBackendApi>;
  TestBed.configureTestingModule({
    imports: [App],
    providers: [
      IdeBackendApi,
      { provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() },
      { provide: GIT_BACKEND_API, useValue: git },
    ],
  });
  const fixture = TestBed.createComponent(App);
  const app = fixture.componentInstance;
  const backend = TestBed.inject(IdeBackendApi);
  vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
  fixture.detectChanges();
  await app.wb.editorRef()?.ready;
  const explorer = TestBed.inject(ProjectExplorerService);
  await explorer.initialize();
  const settle = async () => {
    for (let i = 0; i < 5; i++) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
    }
  };
  await settle();
  const toasts = vi.spyOn(app.wb.toastService, 'show');
  const load = vi.spyOn(app.wb.project, 'loadProjectAtPath').mockResolvedValue();
  const dialog = () => fixture.debugElement.query(By.directive(CloneRepositoryDialogComponent));
  const host = () =>
    fixture.debugElement.query(By.directive(WorkbenchCloneDialogComponent))?.componentInstance as
      WorkbenchCloneDialogComponent | undefined;
  return { fixture, app, explorer, git, settle, toasts, load, dialog, host };
}

describe('Prompt 034 - Clone Repository entry points and completion', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('git.clone (palette, keymap, native menu, Git > Clone...) opens the dialog, never the terminal hint', async () => {
    const ide = await bootIde();
    expect(ide.dialog()).toBeNull();
    await ide.app.wb.actionCatalog.execute('git.clone');
    await ide.settle();
    expect(ide.app.wb.cloneService.request()).toEqual({ hasProject: true });
    expect(ide.dialog()).not.toBeNull();
    expect(ide.dialog().componentInstance.hasOpenProject()).toBe(true);
    // The pre-034 stub opened the terminal with "Run `git clone <url>` in the Terminal".
    expect(ide.toasts.mock.calls.flat().join(' ')).not.toContain('git clone');
    expect(ide.app.wb.layoutService.bottomDock().activeToolId).not.toBe('terminal');
    ide.dialog().componentInstance.closed.emit();
    await ide.settle();
    expect(ide.app.wb.cloneService.request()).toBeNull();
    expect(ide.dialog()).toBeNull();
  });

  it('the project switcher lists Clone Repository... right below Open Folder...', async () => {
    const ide = await bootIde();
    const openAt = vi.spyOn(ide.app.wb.contextMenu, 'openAt');
    const anchor = document.createElement('button');
    document.body.appendChild(anchor);
    ide.app.wb.project.openProjectMenu(
      Object.assign(new MouseEvent('click'), { preventDefault: () => undefined }) as MouseEvent,
    );
    const items = openAt.mock.calls[0][2] as ContextMenuItem[];
    expect(items.slice(0, 2).map((i) => i.id)).toEqual([
      'project.openFolder',
      'project.cloneRepository',
    ]);
    expect(items[1].label).toBe('Clone Repository...');
    items[1].action?.();
    await ide.settle();
    expect(ide.app.wb.cloneService.request()).toEqual({ hasProject: true });
    anchor.remove();
  });

  it('the Welcome screen button opens the dialog without a project; the clone then opens directly', async () => {
    const ide = await bootIde();
    await ide.explorer.closeAllProjects();
    await ide.app.wb.editorRef()?.closeAllBuffers();
    await ide.settle();
    expect(ide.app.wb.showWelcomeScreen()).toBe(true);
    const button = (ide.fixture.nativeElement as HTMLElement).querySelector<HTMLButtonElement>(
      '[data-testid="dc-welcome-clone-btn"]',
    );
    expect(button?.textContent).toContain('Clone Repository...');
    button!.click();
    await ide.settle();
    expect(ide.app.wb.cloneService.request()).toEqual({ hasProject: false });
    expect(ide.dialog().componentInstance.hasOpenProject()).toBe(false);
    // The dialog reports the clone with `open` when no project is open.
    ide.dialog().componentInstance.cloned.emit({ path: '/clones/repo', action: 'open' });
    await ide.settle();
    expect(ide.load).toHaveBeenCalledWith('/clones/repo', false);
    expect(ide.app.wb.cloneService.request()).toBeNull();
  });

  it('with a project: Open replaces it, Attach adds it, Close only reports the path', async () => {
    const ide = await bootIde();
    for (const [action, attach] of [
      ['open', false],
      ['attach', true],
    ] as const) {
      ide.app.wb.cloneService.open();
      await ide.settle();
      await ide.host()!.onCloned({ path: `/clones/${action}`, action });
      expect(ide.load).toHaveBeenLastCalledWith(`/clones/${action}`, attach);
      expect(ide.app.wb.cloneService.request()).toBeNull();
    }
    ide.app.wb.cloneService.open();
    await ide.settle();
    ide.load.mockClear();
    await ide.host()!.onCloned({ path: '/clones/keep', action: 'close' });
    expect(ide.load).not.toHaveBeenCalled();
    expect(ide.toasts).toHaveBeenLastCalledWith('Cloned into /clones/keep', {
      severity: 'success',
    });
  });

  it('Open after a clone keeps the unsaved-changes guard: dirty buffers ask before the project switches', async () => {
    const ide = await bootIde();
    ide.load.mockRestore();
    const editor = ide.app.wb.editorRef()!;
    const root = ide.app.wb.activeProjectRoot();
    const file = ide.explorer.visibleRows().find((r) => !r.node.isDir)?.node.path;
    expect(file).toBeTruthy();
    const buf = await editor.openFileAt(file!);
    await TestBed.inject(EDITOR_BACKEND_API).insertText(buf.id, '// unsaved\n');
    await editor.selectBuffer(buf.id);
    await ide.settle();
    expect(ide.app.wb.computed.hasDirtyBuffers()).toBe(true);
    ide.app.wb.cloneService.open();
    await ide.settle();
    await ide.host()!.onCloned({ path: '/clones/new', action: 'open' });
    await ide.settle();
    expect(ide.app.wb.unsavedCloseModalOpen()).toBe(true);
    expect(ide.app.wb.pendingUnsavedActionKind()).toBe('switchProject');
    expect(ide.app.wb.activeProjectRoot()).toBe(root);
    // Unsaved Changes Cancel carries data-autofocus="true" so it receives focus even on first @defer mount.
    expect(document.activeElement?.textContent?.trim()).toBe('Cancel');
  });

  it('Restpunkt 034: opening Clone when Onboarding is closed opens Clone directly without confirmation', async () => {
    const ide = await bootIde();
    expect(ide.app.wb.onboardingOpen()).toBe(false);
    await ide.app.wb.actionCatalog.execute('git.clone');
    await ide.settle();
    expect(ide.app.wb.cloneService.confirmCloseOnboardingOpen()).toBe(false);
    expect(ide.app.wb.cloneService.request()).toEqual({ hasProject: true });
    expect(ide.dialog()).not.toBeNull();
  });

  it('Restpunkt 034: opening Clone while Onboarding is open asks first; Cancel and Escape keep wizard & inputs intact; Confirm closes wizard and opens Clone', async () => {
    const ide = await bootIde();
    ide.app.wb.onboardingOpen.set(true);
    await ide.settle();

    const wizardDe = ide.fixture.debugElement.query(By.directive(OnboardingWizardComponent));
    expect(wizardDe).not.toBeNull();
    const wizard = wizardDe.componentInstance as OnboardingWizardComponent;
    // Simulate in-progress user inputs inside the Onboarding Wizard and keep focus inside it.
    wizard.goToStep(3);
    wizard.customEditorDir.set('/Users/dev/.config/Code');
    wizard.selectedKeymapPreset.set('vscode');
    wizard.apiKeyDraft.set('sk-draft-not-saved-yet');
    await ide.settle();

    const hostEl = ide.fixture.nativeElement as HTMLElement;
    const onboardingDialog = hostEl.querySelector<HTMLDialogElement>(
      '[data-testid="dc-onboarding-dialog"]',
    );
    expect(onboardingDialog).not.toBeNull();
    const focusedInsideOnboarding = onboardingDialog!.querySelector<HTMLElement>(
      'input, button, h2[tabindex="-1"]',
    );
    expect(focusedInsideOnboarding).not.toBeNull();
    focusedInsideOnboarding!.focus();
    expect(document.activeElement).toBe(focusedInsideOnboarding);

    // Triggering git.clone must NOT silently close Onboarding or open Clone.
    await ide.app.wb.actionCatalog.execute('git.clone');
    await ide.settle();

    expect(ide.app.wb.onboardingOpen()).toBe(true);
    expect(ide.app.wb.cloneService.confirmCloseOnboardingOpen()).toBe(true);
    expect(ide.app.wb.cloneService.request()).toBeNull();
    expect(ide.dialog()).toBeNull();

    const cancelBtn = hostEl.querySelector<HTMLButtonElement>(
      '[data-testid="clone-confirm-close-onboarding-cancel"]',
    );
    const confirmBtn = hostEl.querySelector<HTMLButtonElement>(
      '[data-testid="clone-confirm-close-onboarding-confirm"]',
    );
    const messageEl = hostEl.querySelector<HTMLElement>(
      '[data-testid="clone-confirm-close-onboarding-message"]',
    );
    const confirmModalDialog = hostEl
      .querySelector('[data-testid="clone-confirm-close-onboarding-dialog"]')
      ?.closest('dialog');
    expect(cancelBtn).not.toBeNull();
    expect(confirmBtn).not.toBeNull();
    expect(messageEl?.textContent).toContain('setup wizard');
    expect(confirmModalDialog?.getAttribute('aria-describedby')).toBe(
      'dc-clone-confirm-onboarding-desc',
    );
    expect(confirmModalDialog?.hasAttribute('role')).toBe(false);
    // Default focus lands on Cancel (safe action) and carries aria-describedby for screen readers.
    expect(document.activeElement).toBe(cancelBtn);
    expect(cancelBtn?.getAttribute('aria-describedby')).toBe('dc-clone-confirm-onboarding-desc');

    // 1. Clicking Cancel keeps Onboarding open with all user inputs intact, does not open Clone,
    //    and restores focus back into the still-open Onboarding dialog (not document.body).
    cancelBtn!.click();
    await ide.settle();
    expect(ide.app.wb.cloneService.confirmCloseOnboardingOpen()).toBe(false);
    expect(ide.app.wb.onboardingOpen()).toBe(true);
    expect(ide.app.wb.cloneService.request()).toBeNull();
    expect(ide.dialog()).toBeNull();
    expect(onboardingDialog!.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(focusedInsideOnboarding);
    const wizardAfterCancel = ide.fixture.debugElement.query(
      By.directive(OnboardingWizardComponent),
    )?.componentInstance as OnboardingWizardComponent | undefined;
    expect(wizardAfterCancel).toBe(wizard);
    expect(wizardAfterCancel?.step()).toBe(3);
    expect(wizardAfterCancel?.customEditorDir()).toBe('/Users/dev/.config/Code');
    expect(wizardAfterCancel?.selectedKeymapPreset()).toBe('vscode');
    expect(wizardAfterCancel?.apiKeyDraft()).toBe('sk-draft-not-saved-yet');

    // 2. Pressing Escape (native <dialog> cancel event) also cancels without closing Onboarding
    //    and restores focus into the Onboarding dialog.
    await ide.app.wb.actionCatalog.execute('git.clone');
    await ide.settle();
    expect(ide.app.wb.cloneService.confirmCloseOnboardingOpen()).toBe(true);
    const confirmDialogEl = hostEl
      .querySelector('[data-testid="clone-confirm-close-onboarding-dialog"]')
      ?.closest('dialog');
    expect(confirmDialogEl).not.toBeNull();
    confirmDialogEl!.dispatchEvent(new Event('cancel', { cancelable: true }));
    await ide.settle();
    expect(ide.app.wb.cloneService.confirmCloseOnboardingOpen()).toBe(false);
    expect(ide.app.wb.onboardingOpen()).toBe(true);
    expect(ide.app.wb.cloneService.request()).toBeNull();
    expect(onboardingDialog!.contains(document.activeElement)).toBe(true);
    expect(wizard.apiKeyDraft()).toBe('sk-draft-not-saved-yet');

    // 3. German localization uses genuine German umlauts in the confirmation dialog.
    await ide.app.wb.i18n.setLocale('de');
    await ide.app.wb.actionCatalog.execute('git.clone');
    await ide.settle();
    const deConfirmBtn = hostEl.querySelector<HTMLButtonElement>(
      '[data-testid="clone-confirm-close-onboarding-confirm"]',
    );
    const deMessage = hostEl.querySelector<HTMLElement>(
      '[data-testid="clone-confirm-close-onboarding-message"]',
    );
    expect(deConfirmBtn?.textContent).toContain('schließen');
    expect(deMessage?.textContent).toContain('geöffnet');
    expect(deMessage?.textContent).toContain('Öffnen');

    // 4. Confirming closes Onboarding (without marking completed) and opens Clone Repository.
    deConfirmBtn!.click();
    await ide.settle();
    expect(ide.app.wb.cloneService.confirmCloseOnboardingOpen()).toBe(false);
    expect(ide.app.wb.onboardingOpen()).toBe(false);
    expect(ide.app.wb.themeService.preferences().onboardingCompleted).toBe(false);
    expect(ide.app.wb.cloneService.request()).not.toBeNull();
    expect(ide.dialog()).not.toBeNull();
  });
});
