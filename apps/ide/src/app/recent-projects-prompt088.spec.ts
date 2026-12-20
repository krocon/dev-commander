import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  BrowserWorkspaceBackendFake,
  ProjectExplorerService,
  WORKSPACE_BACKEND_API,
} from '@dev-commander/ide-workbench';
import { vi } from 'vitest';
import { App } from './app';

describe('Prompt 088: Recent Projects remove, prune, and clear', () => {
  describe('BrowserWorkspaceBackendFake & ProjectExplorerService', () => {
    let fake: BrowserWorkspaceBackendFake;
    let explorer: ProjectExplorerService;

    beforeEach(async () => {
      fake = new BrowserWorkspaceBackendFake();
      TestBed.configureTestingModule({
        providers: [{ provide: WORKSPACE_BACKEND_API, useValue: fake }],
      });
      explorer = TestBed.inject(ProjectExplorerService);
      await explorer.initialize();
    });

    it('removes, prunes missing, and clears recent projects without closing open projects', async () => {
      const alpha = await explorer.openProject('/workspace/alpha');
      const beta = await explorer.attachProject('/workspace/beta');
      const gamma = await explorer.attachProject('/workspace/gamma');
      expect(alpha && beta && gamma).toBeTruthy();
      expect(explorer.openProjects().length).toBe(3);
      expect(explorer.recentProjects().map((p) => p.name)).toEqual([
        'gamma',
        'beta',
        'alpha',
        'dev-commander',
      ]);

      // Remove unknown ID is a no-op
      expect(await explorer.removeRecentProject('proj-nonexistent')).toBe(false);
      expect(explorer.recentProjects().length).toBe(4);

      // Remove a single entry leaves open projects untouched
      expect(await explorer.removeRecentProject(beta!.id)).toBe(true);
      expect(explorer.recentProjects().map((p) => p.name)).toEqual([
        'gamma',
        'alpha',
        'dev-commander',
      ]);
      expect(explorer.openProjects().length).toBe(3);

      // Delete directory on disk (fake) -> prune removes only the missing entry
      await fake.deleteEntry('/workspace/gamma', true);
      expect(await explorer.pruneMissingRecentProjects()).toBe(1);
      expect(explorer.recentProjects().map((p) => p.name)).toEqual(['alpha', 'dev-commander']);
      expect(await explorer.pruneMissingRecentProjects()).toBe(0);
      expect(explorer.openProjects().length).toBe(3);

      // Clear all recent projects leaves open projects intact
      expect(await explorer.clearRecentProjects()).toBe(2);
      expect(explorer.recentProjects()).toEqual([]);
      expect(await explorer.clearRecentProjects()).toBe(0);
      expect(explorer.openProjects().length).toBe(3);
    });
  });

  describe('Welcome Screen, Context Menu, Toolbar Project Switcher & Actions', () => {
    let fake: BrowserWorkspaceBackendFake;
    let fixture: ComponentFixture<App>;
    let app: App;

    async function seedRecentProjectsAndShowWelcome(names: readonly string[]): Promise<void> {
      await app.wb.editorRef()?.ready;
      for (const name of names) {
        await app.wb.explorerService.openProject(`/workspace/${name}`);
      }
      await app.wb.closeAllProjects();
      await app.wb.editorRef()?.closeAllBuffers(true, { force: true, clearHistory: true });
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
    }

    beforeEach(async () => {
      fake = new BrowserWorkspaceBackendFake();
      await TestBed.configureTestingModule({
        imports: [App],
        providers: [{ provide: WORKSPACE_BACKEND_API, useValue: fake }],
      }).compileComponents();
      fixture = TestBed.createComponent(App);
      app = fixture.componentInstance;
      app.layoutService.resetLayout();
      fixture.detectChanges();
      await app.ngOnInit();
      await app.wb.editorRef()?.ready;
      fixture.detectChanges();
    });

    afterEach(async () => {
      await app.wb.i18n.setLocale('en');
      vi.restoreAllMocks();
      fixture.destroy();
    });

    it('removes a single recent project via inline button without opening it and reveals the next entry', async () => {
      await seedRecentProjectsAndShowWelcome(['p1', 'p2', 'p3', 'p4', 'p5', 'p6']);
      expect(app.wb.showWelcomeScreen()).toBe(true);

      const loadSpy = vi.spyOn(app.wb.project, 'loadProjectAtPath');
      const getNames = (): string[] =>
        Array.from(
          (fixture.nativeElement as HTMLElement).querySelectorAll('.welcome-recent-name'),
        ).map((el) => el.textContent?.trim() ?? '');

      // Most recent 5 of 7 (p6..p2; p1 and dev-commander sit behind toggle)
      expect(getNames()).toEqual(['p6', 'p5', 'p4', 'p3', 'p2']);

      // Ensure no nested <button> inside <button>
      const rows = (fixture.nativeElement as HTMLElement).querySelectorAll(
        '[data-testid="dc-welcome-recent-row"]',
      );
      expect(rows.length).toBe(5);
      for (const row of Array.from(rows)) {
        const openBtn = row.querySelector('[data-testid="dc-welcome-recent-open"]');
        expect(openBtn?.querySelector('button')).toBeNull();
      }

      // Click remove on the second entry (p5)
      const removeButtons = (
        fixture.nativeElement as HTMLElement
      ).querySelectorAll<HTMLButtonElement>('[data-testid="dc-welcome-recent-remove"]');
      expect(removeButtons[1]?.getAttribute('aria-label')).toContain('p5');
      removeButtons[1]?.click();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(loadSpy).not.toHaveBeenCalled();
      expect(getNames()).toEqual(['p6', 'p4', 'p3', 'p2', 'p1']);
      expect(app.wb.toastService.toasts().some((t) => t.title.includes('p5'))).toBe(true);

      // Show all / Show fewer toggles all 6 remaining items (p6, p4, p3, p2, p1, dev-commander)
      const toggleBtn = (fixture.nativeElement as HTMLElement).querySelector<HTMLButtonElement>(
        '[data-testid="dc-welcome-recent-toggle-btn"]',
      );
      expect(toggleBtn).not.toBeNull();
      expect(toggleBtn?.getAttribute('aria-expanded')).toBe('false');
      toggleBtn?.click();
      fixture.detectChanges();

      expect(getNames().length).toBe(6);
      expect(toggleBtn?.getAttribute('aria-expanded')).toBe('true');

      toggleBtn?.click();
      fixture.detectChanges();
      expect(getNames().length).toBe(5);
    });

    it('supports Delete/Backspace keyboard removal with focus restoration and empty-state cleanup', async () => {
      await seedRecentProjectsAndShowWelcome(['alpha']);
      // Recent list now has ['alpha', 'dev-commander']
      const host = fixture.nativeElement as HTMLElement;
      let openButtons = host.querySelectorAll<HTMLButtonElement>(
        '[data-testid="dc-welcome-recent-open"]',
      );
      expect(openButtons.length).toBe(2);

      openButtons[0]?.focus();
      openButtons[0]?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Delete', bubbles: true }));
      await fixture.whenStable();
      fixture.detectChanges();

      openButtons = host.querySelectorAll<HTMLButtonElement>(
        '[data-testid="dc-welcome-recent-open"]',
      );
      expect(openButtons.length).toBe(1);
      expect(openButtons[0]?.textContent).toContain('dev-commander');
      expect(document.activeElement).toBe(openButtons[0]);

      // Remove the last entry via Backspace -> section disappears and focus falls back to Open Folder
      openButtons[0]?.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true }),
      );
      await fixture.whenStable();
      fixture.detectChanges();

      expect(host.querySelector('.welcome-recent')).toBeNull();
      const openFolderBtn = host.querySelector<HTMLButtonElement>(
        '[data-testid="dc-welcome-open-folder-btn"]',
      );
      expect(document.activeElement).toBe(openFolderBtn);
    });

    it('exposes right-click context menu and header Remove Missing / Clear buttons on Welcome Screen', async () => {
      await seedRecentProjectsAndShowWelcome(['keep-me', 'stale-probe']);
      await fake.deleteEntry('/workspace/stale-probe', true);

      const host = fixture.nativeElement as HTMLElement;
      const firstRow = host.querySelector<HTMLElement>('[data-testid="dc-welcome-recent-row"]');
      firstRow?.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: 80,
          clientY: 90,
        }),
      );
      fixture.detectChanges();

      const menuState = app.wb.contextMenu.menu();
      expect(menuState.open).toBe(true);
      const ids = menuState.items.map((i) => i.id);
      expect(ids).toEqual(
        expect.arrayContaining([
          expect.stringMatching(/^welcome\.recent\.open\./),
          expect.stringMatching(/^welcome\.recent\.attach\./),
          expect.stringMatching(/^welcome\.recent\.remove\./),
          'welcome.recent.pruneMissing',
          'welcome.recent.clearAll',
        ]),
      );
      app.wb.contextMenu.close();

      // Header Remove Missing prunes only stale-probe
      const pruneBtn = host.querySelector<HTMLButtonElement>(
        '[data-testid="dc-welcome-recent-prune-btn"]',
      );
      pruneBtn?.click();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(app.wb.explorerService.recentProjects().map((p) => p.name)).toEqual([
        'keep-me',
        'dev-commander',
      ]);

      // Header Clear removes remaining entries
      const clearBtn = host.querySelector<HTMLButtonElement>(
        '[data-testid="dc-welcome-recent-clear-btn"]',
      );
      expect(clearBtn).not.toBeNull();
      clearBtn?.click();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(app.wb.explorerService.recentProjects()).toEqual([]);
      expect(host.querySelector('.welcome-recent')).toBeNull();
    });

    it('adds Manage Recent Projects submenu to toolbar project menu and wires action catalog entries', async () => {
      await seedRecentProjectsAndShowWelcome(['one', 'two']);

      app.wb.openProjectMenu(new MouseEvent('click', { clientX: 20, clientY: 20 }));
      const menu = app.wb.contextMenu.menu();
      const manageItem = menu.items.find((item) => item.id === 'project.recent.manage');
      expect(manageItem).toBeDefined();
      expect(manageItem?.children?.some((c) => c.id.startsWith('project.recent.remove.'))).toBe(
        true,
      );
      expect(manageItem?.children?.some((c) => c.id === 'project.recent.pruneMissing')).toBe(true);
      expect(manageItem?.children?.some((c) => c.id === 'project.recent.clearAll')).toBe(true);

      // Execute single removal via submenu
      const removeTwo = manageItem?.children?.find((c) => c.label.includes('two'));
      expect(removeTwo).toBeDefined();
      removeTwo?.action?.();
      await fixture.whenStable();
      expect(app.wb.explorerService.recentProjects().some((p) => p.name === 'two')).toBe(false);

      // Execute registered ActionCatalog commands
      await fake.deleteEntry('/workspace/one', true);
      app.wb.actionCatalog.execute('file.pruneMissingRecentProjects');
      await fixture.whenStable();
      expect(app.wb.explorerService.recentProjects().some((p) => p.name === 'one')).toBe(false);

      app.wb.actionCatalog.execute('file.clearRecentProjects');
      await fixture.whenStable();
      expect(app.wb.explorerService.recentProjects()).toEqual([]);
    });

    it('renders localized German labels for recent project management', async () => {
      await seedRecentProjectsAndShowWelcome(['alpha']);
      await app.wb.i18n.setLocale('de');
      fixture.detectChanges();

      const host = fixture.nativeElement as HTMLElement;
      expect(
        host.querySelector('[data-testid="dc-welcome-recent-prune-btn"]')?.textContent?.trim(),
      ).toBe('Fehlende entfernen');
      expect(
        host.querySelector('[data-testid="dc-welcome-recent-clear-btn"]')?.textContent?.trim(),
      ).toBe('Leeren');
      expect(
        host.querySelector('[data-testid="dc-welcome-recent-remove"]')?.getAttribute('aria-label'),
      ).toBe('alpha aus zuletzt geöffneten Projekten entfernen');
    });
  });
});
