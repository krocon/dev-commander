import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  BUILTIN_THEMES,
  ContextMenuService,
  LAZY_STYLESHEETS,
  LayoutService,
  LazyStylesheetLoader,
  ModalDialogComponent,
  ThemeService,
  ToastService,
  wcagContrastRatio,
} from '@dev-commander/ui-kit';

describe('UI-Kit Theme Engine & Workbench Primitives', () => {
  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
  });

  it('provides 25 unique themes that all meet WCAG AA contrast minimums', () => {
    expect(BUILTIN_THEMES.length).toBe(25);
    const ids = new Set(BUILTIN_THEMES.map((t) => t.id));
    expect(ids.size).toBe(25);
    expect(ids.has('2026-dark-mid')).toBe(true);

    for (const theme of BUILTIN_THEMES) {
      expect(
        wcagContrastRatio(theme.text, theme.surface),
        `${theme.id} text/surface`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        wcagContrastRatio(theme.text, theme.background),
        `${theme.id} text/background`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        wcagContrastRatio(theme.textMuted, theme.surface),
        `${theme.id} muted/surface`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        wcagContrastRatio(theme.editorText, theme.editorBg),
        `${theme.id} editor text/bg`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        wcagContrastRatio(theme.accent, theme.surface),
        `${theme.id} accent/surface`,
      ).toBeGreaterThanOrEqual(3.0);
      expect(
        wcagContrastRatio(theme.accentFg, theme.accent),
        `${theme.id} accentFg/accent`,
      ).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('differentiates IntelliJ Light cleanly from Islands Light', () => {
    const islandsLight = BUILTIN_THEMES.find((t) => t.id === 'islands-light');
    const intellijLight = BUILTIN_THEMES.find((t) => t.id === 'intellij-light');
    expect(islandsLight).toBeDefined();
    expect(intellijLight).toBeDefined();
    expect(intellijLight?.background).not.toBe(islandsLight?.background);
    expect(intellijLight?.accent).not.toBe(islandsLight?.accent);
    expect(intellijLight?.background).toBe('#e6e7eb');
    expect(intellijLight?.accent).toBe('#1a5ca0');
  });

  it('supports independent editor schemes, OS sync, zoom, fonts, and accessibility flags', () => {
    const themeService = TestBed.inject(ThemeService);
    themeService.resetDefaults();

    themeService.setIdeTheme('moonlight');
    expect(themeService.ideThemeId()).toBe('moonlight');
    expect(themeService.editorSchemeId()).toBe('moonlight');

    themeService.setEditorScheme('chalkdraw-paper');
    expect(themeService.ideThemeId()).toBe('moonlight');
    expect(themeService.editorSchemeId()).toBe('chalkdraw-paper');
    expect(themeService.linkEditorToIdeTheme()).toBe(false);

    themeService.setSyncWithOs(true);
    themeService.simulateOsColorSchemeChange(true);
    expect(themeService.ideThemeId()).toBe('islands-dark');
    themeService.simulateOsColorSchemeChange(false);
    expect(themeService.ideThemeId()).toBe('islands-light');

    themeService.setUiZoom(180);
    expect(themeService.uiZoom()).toBe(150);
    themeService.setUiZoom(50);
    expect(themeService.uiZoom()).toBe(80);

    themeService.setDifferentToolWindowBackground(true);
    themeService.setUseContrastScrollbars(true);
    themeService.setColorVisionDeficiency(true);
    expect(themeService.differentToolWindowBackground()).toBe(true);
    expect(themeService.useContrastScrollbars()).toBe(true);
    expect(themeService.colorVisionDeficiency()).toBe(true);
  });

  it('manages dock panels and recursive editor split panes in LayoutService', () => {
    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();

    expect(layout.leftDock().open).toBe(true);
    layout.toggleSideDock('left', 'project');
    expect(layout.leftDock().open).toBe(false);
    layout.toggleSideDock('left', 'npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('npm');

    layout.setSideSecondaryTool('left', 'structure');
    expect(layout.leftDock().secondaryToolId).toBe('structure');

    const newPaneId = layout.splitPane('pane-main', 'horizontal');
    expect(layout.editorTree().kind).toBe('split');
    expect(layout.activePaneId()).toBe(newPaneId);

    layout.closePane(newPaneId);
    expect(layout.editorTree().kind).toBe('leaf');
    expect(layout.activePaneId()).toBe('pane-main');
  });

  it('Prompt 085: prevents duplicate split tools and promotes/keeps remaining tool in full height on toggle', () => {
    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();

    // Open Outline (primary) + pnpm (secondary)
    layout.toggleSideDock('left', 'structure');
    layout.setSideSecondaryTool('left', 'npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('structure');
    expect(layout.leftDock().secondaryToolId).toBe('npm');

    // Case 1: Clicking Outline closes Outline and leaves pnpm in full height
    layout.toggleSideDock('left', 'structure');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('npm');
    expect(layout.leftDock().secondaryToolId).toBeNull();

    // Attempting to set secondary to the same tool as primary must never duplicate it
    layout.setSideSecondaryTool('left', 'npm');
    expect(layout.leftDock().primaryToolId).toBe('npm');
    expect(layout.leftDock().secondaryToolId).toBeNull();

    // Case 2: Re-open Outline + pnpm, then click pnpm -> only pnpm closes, Outline stays in full height
    layout.toggleSideDock('left', 'structure');
    layout.setSideSecondaryTool('left', 'npm');
    expect(layout.leftDock().primaryToolId).toBe('structure');
    expect(layout.leftDock().secondaryToolId).toBe('npm');

    layout.toggleSideDock('left', 'npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('structure');
    expect(layout.leftDock().secondaryToolId).toBeNull();

    // Case 3: Clicking the sole open tool closes the dock
    layout.toggleSideDock('left', 'structure');
    expect(layout.leftDock().open).toBe(false);

    // Case 4: activateSideTool never toggles off an already-visible secondary tool
    layout.toggleSideDock('left', 'project');
    layout.setSideSecondaryTool('left', 'npm');
    layout.activateSideTool('left', 'npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('project');
    expect(layout.leftDock().secondaryToolId).toBe('npm');

    // Case 5: Re-opening a closed dock with a tool that was previously secondary never duplicates
    layout.toggleSideDock('left');
    expect(layout.leftDock().open).toBe(false);
    layout.toggleSideDock('left', 'npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('npm');
    expect(layout.leftDock().secondaryToolId).toBeNull();
  });

  it('docks left tools into fixed top/bottom slots (WebStorm-style) on stripe click', () => {
    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();

    // Project (top) is open; clicking pnpm (bottom) docks it below instead of replacing Project
    expect(layout.leftDock().primaryToolId).toBe('project');
    layout.toggleLeftTool('npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('project');
    expect(layout.leftDock().secondaryToolId).toBe('npm');

    // Another bottom tool replaces only the bottom slot
    layout.toggleLeftTool('structure');
    expect(layout.leftDock().primaryToolId).toBe('project');
    expect(layout.leftDock().secondaryToolId).toBe('structure');

    // Another top tool replaces only the top slot
    layout.toggleLeftTool('docker');
    expect(layout.leftDock().primaryToolId).toBe('docker');
    expect(layout.leftDock().secondaryToolId).toBe('structure');

    // Clicking a visible tool closes just that tool; the other takes the full height
    layout.toggleLeftTool('docker');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('structure');
    expect(layout.leftDock().secondaryToolId).toBeNull();

    // A top tool opened next to a lone bottom tool goes above it
    layout.toggleLeftTool('project');
    expect(layout.leftDock().primaryToolId).toBe('project');
    expect(layout.leftDock().secondaryToolId).toBe('structure');

    // activateLeftTool reveals in the slot and never toggles off
    layout.activateLeftTool('npm');
    layout.activateLeftTool('npm');
    expect(layout.leftDock().primaryToolId).toBe('project');
    expect(layout.leftDock().secondaryToolId).toBe('npm');

    // Closing both closes the dock; reopening shows only the clicked tool
    layout.toggleLeftTool('npm');
    layout.toggleLeftTool('project');
    expect(layout.leftDock().open).toBe(false);
    layout.toggleLeftTool('npm');
    expect(layout.leftDock().open).toBe(true);
    expect(layout.leftDock().primaryToolId).toBe('npm');
    expect(layout.leftDock().secondaryToolId).toBeNull();

    // Placement is configurable and swaps a visible split
    layout.toggleLeftTool('project');
    expect(layout.leftToolPlacement('npm')).toBe('bottom');
    layout.setLeftToolPlacement('npm', 'top');
    expect(layout.leftToolPlacement('npm')).toBe('top');
    expect(layout.leftDock().primaryToolId).toBe('npm');
    expect(layout.leftDock().secondaryToolId).toBe('project');
    layout.resetLayout();
    expect(layout.leftToolPlacement('npm')).toBe('bottom');
  });

  it('opens and closes context menus and manages toasts', () => {
    const menu = TestBed.inject(ContextMenuService);
    menu.openAt(120, 140, [{ id: 'a', label: 'Action A' }]);
    expect(menu.menu().open).toBe(true);
    expect(menu.menu().items.length).toBe(1);
    menu.close();
    expect(menu.menu().open).toBe(false);

    const toasts = TestBed.inject(ToastService);
    const id = toasts.show('Saved', { severity: 'success', durationMs: 0 });
    expect(toasts.toasts().some((t) => t.id === id)).toBe(true);
    toasts.dismiss(id);
    expect(toasts.toasts().length).toBe(0);
  });

  it('resolves lazy stylesheet promises on load, deduplicates calls, and retries after error', async () => {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        {
          provide: LAZY_STYLESHEETS,
          useValue: {
            'guiexpert-table': 'guiexpert-table.css',
            xterm: 'xterm.css',
          },
        },
      ],
    });
    const loader = TestBed.inject(LazyStylesheetLoader);
    const uaSpy = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 Chrome/130');
    try {
      // Unknown keys resolve immediately without injecting a link.
      await expect(loader.ensure('unknown-key')).resolves.toBeUndefined();
      expect(document.head.querySelectorAll('link[data-dc-lazy-style]').length).toBe(0);

      // Concurrent ensure() calls share the same in-flight promise and inject one link.
      let tableResolved = false;
      const p1 = loader.ensure('guiexpert-table').then(() => {
        tableResolved = true;
      });
      const p2 = loader.ensure('guiexpert-table');
      const tableLinks = document.head.querySelectorAll<HTMLLinkElement>(
        'link[data-dc-lazy-style="guiexpert-table"]',
      );
      expect(tableLinks.length).toBe(1);
      expect(tableLinks[0]?.getAttribute('rel')).toBe('stylesheet');
      expect(tableLinks[0]?.getAttribute('href')).toBe('guiexpert-table.css');
      await Promise.resolve();
      expect(tableResolved).toBe(false);

      tableLinks[0]!.dispatchEvent(new Event('load'));
      await Promise.all([p1, p2]);
      expect(tableResolved).toBe(true);

      // Failed stylesheet load removes the broken link and clears cache so retry succeeds.
      const failPromise = loader.ensure('xterm');
      const failedLink = document.head.querySelector<HTMLLinkElement>(
        'link[data-dc-lazy-style="xterm"]',
      );
      expect(failedLink).not.toBeNull();
      failedLink!.dispatchEvent(new Event('error'));
      await failPromise;
      expect(document.head.querySelector('link[data-dc-lazy-style="xterm"]')).toBeNull();

      let retryResolved = false;
      const retryPromise = loader.ensure('xterm').then(() => {
        retryResolved = true;
      });
      const retryLink = document.head.querySelector<HTMLLinkElement>(
        'link[data-dc-lazy-style="xterm"]',
      );
      expect(retryLink).not.toBeNull();
      expect(retryLink).not.toBe(failedLink);
      retryLink!.dispatchEvent(new Event('load'));
      await retryPromise;
      expect(retryResolved).toBe(true);
    } finally {
      uaSpy.mockRestore();
      document.head.querySelectorAll('link[data-dc-lazy-style]').forEach((el) => el.remove());
    }
  });

  it('ModalDialogComponent restores focus on @if-destroy while open and applies optional ARIA attributes', async () => {
    @Component({
      imports: [ModalDialogComponent],
      template: `
        <button type="button" id="modal-trigger-btn">Open</button>
        @if (mounted()) {
          <dc-modal-dialog
            [open]="true"
            title="Confirm Action"
            [ariaDescribedBy]="describedBy()"
            [alertDialog]="isAlert()"
          >
            <p id="modal-desc-text">Proceed?</p>
            <div dcModalFooter>
              <button type="button" id="modal-cancel-btn" data-autofocus="true">Cancel</button>
            </div>
          </dc-modal-dialog>
        }
      `,
    })
    class ModalDestroyHostComponent {
      readonly mounted = signal(false);
      readonly describedBy = signal<string | null>('modal-desc-text');
      readonly isAlert = signal(false);
    }

    TestBed.resetTestingModule();
    TestBed.configureTestingModule({ imports: [ModalDestroyHostComponent] });
    const fixture = TestBed.createComponent(ModalDestroyHostComponent);
    fixture.detectChanges();

    const hostEl = fixture.nativeElement as HTMLElement;
    const triggerBtn = hostEl.querySelector<HTMLButtonElement>('#modal-trigger-btn')!;
    triggerBtn.focus();
    expect(document.activeElement).toBe(triggerBtn);

    // Mount modal while open -> autofocuses Cancel, applies aria-describedby, keeps native <dialog> role.
    fixture.componentInstance.mounted.set(true);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const dialogEl = hostEl.querySelector<HTMLDialogElement>('dialog');
    const cancelBtn = hostEl.querySelector<HTMLButtonElement>('#modal-cancel-btn');
    expect(dialogEl?.getAttribute('aria-describedby')).toBe('modal-desc-text');
    expect(dialogEl?.hasAttribute('role')).toBe(false);
    expect(document.activeElement).toBe(cancelBtn);

    // Enabling alertDialog sets role="alertdialog".
    fixture.componentInstance.isAlert.set(true);
    fixture.detectChanges();
    expect(dialogEl?.getAttribute('role')).toBe('alertdialog');

    // Destroying via @if while open restores focus to triggerBtn (instead of dropping to document.body).
    fixture.componentInstance.mounted.set(false);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    expect(hostEl.querySelector('dialog')).toBeNull();
    expect(document.activeElement).toBe(triggerBtn);
  });
});
