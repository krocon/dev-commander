import { TestBed } from '@angular/core/testing';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/backend';
import { CloneDestinationGrantsComponent } from '@dev-commander/ide-workbench/security';
import {
  SettingsCloneDirectoryComponent,
  SettingsHostingAccountsPageComponent,
} from '@dev-commander/ide-workbench/settings';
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

  it('defaultCloneProtocol defaults to https, survives JSON export/import and edits via Settings > Version Control', async () => {
    const store = TestBed.inject(SettingsStoreService);
    expect(store.draft().versionControl.defaultCloneProtocol).toBe('https');
    store.beginEdit();
    expect(
      store.importSettingsJson(JSON.stringify({ versionControl: { defaultCloneProtocol: 'ssh' } })),
    ).toEqual({ ok: true });
    expect(store.draft().versionControl.defaultCloneProtocol).toBe('ssh');
    expect(JSON.parse(store.exportSettingsJson()).versionControl.defaultCloneProtocol).toBe('ssh');
    store.importSettingsJson(JSON.stringify({ versionControl: { defaultCloneProtocol: 'ftp' } }));
    expect(store.draft().versionControl.defaultCloneProtocol).toBe('https');

    const git = {
      defaultCloneDirectory: vi.fn(async () => '/home/me/DevCommanderProjects'),
      pickCloneDirectory: vi.fn(async () => null),
    };
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [SettingsCloneDirectoryComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: git }],
    });
    const uiStore = TestBed.inject(SettingsStoreService);
    const fixture = TestBed.createComponent(SettingsCloneDirectoryComponent);
    await settle(fixture);
    const select = (fixture.nativeElement as HTMLElement).querySelector<HTMLSelectElement>(
      '[data-testid="settings-clone-protocol"]',
    )!;
    expect(select.value).toBe('https');
    select.value = 'ssh';
    select.dispatchEvent(new Event('change'));
    expect(uiStore.draft().versionControl.defaultCloneProtocol).toBe('ssh');
  });

  it('Settings > Version Control > Hosting Accounts reuses HostingAccountsManagerComponent for list, verify and remove', async () => {
    const accounts = [
      {
        id: 'github:github.com:alice',
        provider: 'github' as const,
        host: 'github.com',
        apiBaseUrl: 'https://api.github.com',
        username: 'alice',
        displayName: 'Alice Dev',
        authSource: 'token' as const,
        state: 'tokenInvalid' as const,
      },
    ];
    const git = {
      listHostingAccounts: vi.fn(async () => accounts),
      discoverCliHostingAccounts: vi.fn(async () => []),
      revalidateHostingAccount: vi.fn(async () => ({ ...accounts[0], state: 'ok' as const })),
      removeHostingAccount: vi.fn(async () => undefined),
      addTokenHostingAccount: vi.fn(),
      addCliHostingAccount: vi.fn(),
      listHostingRepositories: vi.fn(),
    };
    TestBed.configureTestingModule({
      imports: [SettingsHostingAccountsPageComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: git }],
    });
    const fixture = TestBed.createComponent(SettingsHostingAccountsPageComponent);
    await settle(fixture);
    const root = fixture.nativeElement as HTMLElement;
    expect(root.querySelector('[data-testid="hosting-accounts-manager"]')).not.toBeNull();
    expect(root.textContent).toContain('alice');
    // Visible provider name AND host are shown for cloud accounts too (not icon-only)
    expect(
      root.querySelector('[data-testid="hosting-account-provider"]')?.textContent?.trim(),
    ).toBe('GitHub');
    expect(root.querySelector('[data-testid="hosting-account-host"]')?.textContent?.trim()).toBe(
      'github.com',
    );
    expect(root.querySelectorAll('img')).toHaveLength(0);

    // Revalidate updates status from tokenInvalid to ok
    root
      .querySelector<HTMLButtonElement>('[data-testid="hosting-settings-revalidate-btn"]')!
      .click();
    await settle(fixture);
    expect(git.revalidateHostingAccount).toHaveBeenCalledWith('github:github.com:alice');
    expect(root.textContent).toContain('Connected');

    // Remove requires confirmation before calling backend
    root.querySelector<HTMLButtonElement>('[data-testid="hosting-settings-remove-btn"]')!.click();
    await settle(fixture);
    expect(git.removeHostingAccount).not.toHaveBeenCalled();
    root
      .querySelector<HTMLButtonElement>('[data-testid="hosting-settings-remove-confirm-btn"]')!
      .click();
    await settle(fixture);
    expect(git.removeHostingAccount).toHaveBeenCalledWith('github:github.com:alice');
    expect(root.querySelector('[data-testid="hosting-settings-empty"]')).not.toBeNull();
  });
});
