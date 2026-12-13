import { TestBed } from '@angular/core/testing';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/backend';
import { CloneDestinationGrantsComponent } from '@dev-commander/ide-workbench/security';
import { SettingsCloneDirectoryComponent } from '@dev-commander/ide-workbench/settings';
import { SettingsStoreService } from '@dev-commander/ide-workbench/settings-store';
import { afterEach, describe, expect, it, vi } from 'vitest';

const settle = async (fixture: { detectChanges(): void; whenStable(): Promise<unknown> }) => {
  for (let i = 0; i < 3; i++) {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
};

describe('Prompt 034 - clone settings and Security Center grants', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('defaultCloneDirectory defaults to automatic, survives JSON export/import and is normalized', () => {
    const store = TestBed.inject(SettingsStoreService);
    expect(store.draft().versionControl.defaultCloneDirectory).toBe('');
    store.beginEdit();
    expect(
      store.importSettingsJson(
        JSON.stringify({ versionControl: { defaultCloneDirectory: '  /home/me/src  ' } }),
      ),
    ).toEqual({ ok: true });
    expect(store.draft().versionControl.defaultCloneDirectory).toBe('/home/me/src');
    expect(JSON.parse(store.exportSettingsJson()).versionControl.defaultCloneDirectory).toBe(
      '/home/me/src',
    );
    store.importSettingsJson(JSON.stringify({ versionControl: { defaultCloneDirectory: 42 } }));
    expect(store.draft().versionControl.defaultCloneDirectory).toBe('42');
    store.importSettingsJson('{}');
    expect(store.draft().versionControl.defaultCloneDirectory).toBe('');
  });

  it('Settings > Version Control edits the clone directory by typing or with the clone folder dialog', async () => {
    const git = {
      defaultCloneDirectory: vi.fn(async () => '/home/me/DevCommanderProjects'),
      pickCloneDirectory: vi.fn(async () => '/picked/base'),
    };
    TestBed.configureTestingModule({
      imports: [SettingsCloneDirectoryComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: git }],
    });
    const store = TestBed.inject(SettingsStoreService);
    const fixture = TestBed.createComponent(SettingsCloneDirectoryComponent);
    await settle(fixture);
    const root = fixture.nativeElement as HTMLElement;
    const input = root.querySelector<HTMLInputElement>('[data-testid="settings-clone-directory"]')!;
    expect(input.placeholder).toContain('Automatic');
    input.value = '/typed';
    input.dispatchEvent(new Event('input'));
    expect(store.draft().versionControl.defaultCloneDirectory).toBe('/typed');
    const pick = root.querySelector<HTMLButtonElement>(
      '[data-testid="settings-clone-directory-pick"]',
    )!;
    expect(pick.getAttribute('aria-label')).toBe('Choose the default clone directory');
    pick.click();
    await settle(fixture);
    expect(git.pickCloneDirectory).toHaveBeenCalledWith('/typed');
    expect(store.draft().versionControl.defaultCloneDirectory).toBe('/picked/base');
  });

  it('the Security Center lists folders released for cloning and revokes them', async () => {
    const git = {
      listCloneParents: vi.fn(async () => ['/home/me/DevCommanderProjects', '/srv/clones']),
      revokeCloneParent: vi.fn(async () => ['/srv/clones']),
    };
    TestBed.configureTestingModule({
      imports: [CloneDestinationGrantsComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: git }],
    });
    const fixture = TestBed.createComponent(CloneDestinationGrantsComponent);
    await settle(fixture);
    const root = fixture.nativeElement as HTMLElement;
    expect(root.textContent).toContain('/home/me/DevCommanderProjects');
    const buttons = root.querySelectorAll<HTMLButtonElement>('button');
    expect(buttons).toHaveLength(2);
    expect(buttons[0].getAttribute('aria-label')).toBe(
      'Revoke cloning into /home/me/DevCommanderProjects',
    );
    buttons[0].click();
    await settle(fixture);
    expect(git.revokeCloneParent).toHaveBeenCalledWith('/home/me/DevCommanderProjects');
    expect(root.textContent).not.toContain('/home/me/DevCommanderProjects');
    expect(root.textContent).toContain('/srv/clones');
  });
});
