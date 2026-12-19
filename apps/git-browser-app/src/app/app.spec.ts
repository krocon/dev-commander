import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import {
  CloneRepositoryDialogComponent,
  GIT_BACKEND_API,
  GitBrowserComponent,
  InMemoryGitBackend,
} from '@dev-commander/git-browser';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App as GitBrowserApp } from './app';
import { GitBrowserDesktopApi } from './git-browser-desktop.api';

/** Prompt 034 & 035: standalone Git-Browser clone dialog, workspace sync, and external URL opener. */
describe('Prompt 034 - standalone Git-Browser: Clone Repository...', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('opens the clone dialog from the header and loads the cloned repository afterwards', async () => {
    const backend = new InMemoryGitBackend();
    const setRootSpy = vi.fn(async () => undefined);
    const openUrlSpy = vi.fn(async () => undefined);
    TestBed.configureTestingModule({
      imports: [GitBrowserApp],
      providers: [
        { provide: GIT_BACKEND_API, useValue: backend },
        {
          provide: GitBrowserDesktopApi,
          useValue: {
            isDesktop: false,
            setActiveWorkspaceRoot: setRootSpy,
            openExternalUrl: openUrlSpy,
          },
        },
      ],
    });
    const fixture = TestBed.createComponent(GitBrowserApp);
    const settle = async () => {
      for (let i = 0; i < 4; i++) {
        fixture.detectChanges();
        await fixture.whenStable();
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
    };
    await settle();
    expect(setRootSpy).toHaveBeenCalledWith('/workspace/dev-commander');

    const root = fixture.nativeElement as HTMLElement;
    const button = root.querySelector<HTMLButtonElement>('[data-testid="git-browser-clone-btn"]');
    expect(button?.textContent?.trim()).toBe('Clone Repository...');
    expect(fixture.debugElement.query(By.directive(CloneRepositoryDialogComponent))).toBeNull();
    button!.click();
    await settle();
    const dialog = fixture.debugElement.query(By.directive(CloneRepositoryDialogComponent));
    expect(dialog).not.toBeNull();
    // Without a workspace the dialog opens the clone right away.
    expect((dialog.componentInstance as CloneRepositoryDialogComponent).hasOpenProject()).toBe(
      false,
    );

    // Forwarding external URLs from the clone dialog's hosting login form works in standalone mode.
    (dialog.componentInstance as CloneRepositoryDialogComponent).openExternalUrl.emit(
      'https://github.com/settings/tokens/new',
    );
    expect(openUrlSpy).toHaveBeenCalledWith('https://github.com/settings/tokens/new');

    // A real run against the in-memory clone backend (web preview backend).
    backend.cloneStepMs = 0;
    const url = root.querySelector<HTMLInputElement>('[data-testid="clone-url-input"]')!;
    url.value = 'https://github.com/octo/standalone.git';
    url.dispatchEvent(new Event('input'));
    await new Promise((resolve) => setTimeout(resolve, 320));
    await settle();
    root.querySelector<HTMLButtonElement>('[data-testid="clone-confirm"]')!.click();
    for (let i = 0; i < 6; i++) {
      await new Promise((resolve) => setTimeout(resolve, 20));
      await settle();
    }
    expect(fixture.debugElement.query(By.directive(CloneRepositoryDialogComponent))).toBeNull();
    const browser = fixture.debugElement.query(By.directive(GitBrowserComponent));
    expect((browser.componentInstance as GitBrowserComponent).repoPath()).toBe(
      '/workspace/standalone',
    );
    expect(setRootSpy).toHaveBeenCalledWith('/workspace/standalone');
    const pathInput = root.querySelector<HTMLInputElement>('input[aria-label="Repository path"]')!;
    expect(pathInput.value).toBe('/workspace/standalone');

    // Clearing the repository path clears active_workspace_root to null.
    pathInput.value = '';
    pathInput.dispatchEvent(new Event('input'));
    fixture.componentInstance.applyRepoPath();
    await settle();
    expect(setRootSpy).toHaveBeenCalledWith(null);
  });

  it('GitBrowserDesktopApi validates URL scheme before opening in web mode', async () => {
    const winOpen = vi.spyOn(window, 'open').mockImplementation(() => null);
    const api = new GitBrowserDesktopApi();
    await api.openExternalUrl('https://gitlab.com/-/user_settings/personal_access_tokens');
    expect(winOpen).toHaveBeenCalledWith(
      'https://gitlab.com/-/user_settings/personal_access_tokens',
      '_blank',
      'noopener,noreferrer',
    );
    await expect(api.openExternalUrl('javascript:alert(1)')).rejects.toThrow(
      /http:\/\/ and https:\/\//,
    );
  });
});
