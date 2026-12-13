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

/** Prompt 034: entry point of the standalone Git-Browser app (`git-browser-clone-btn`). */
describe('Prompt 034 - standalone Git-Browser: Clone Repository...', () => {
  afterEach(() => vi.restoreAllMocks());

  it('opens the clone dialog from the header and loads the cloned repository afterwards', async () => {
    const backend = new InMemoryGitBackend();
    TestBed.configureTestingModule({
      imports: [GitBrowserApp],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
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
    const pathInput = root.querySelector<HTMLInputElement>('input[aria-label="Repository path"]');
    expect(pathInput?.value).toBe('/workspace/standalone');
  });
});
