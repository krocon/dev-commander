import { TestBed } from '@angular/core/testing';
import {
  BUILTIN_THEMES,
  ContextMenuService,
  LayoutService,
  ThemeService,
  ToastService,
  wcagContrastRatio,
} from '@dev-commander/ui-kit';

describe('UI-Kit Theme Engine & Workbench Primitives', () => {
  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
  });

  it('provides 24 unique themes that all meet WCAG AA contrast minimums', () => {
    expect(BUILTIN_THEMES.length).toBe(24);
    const ids = new Set(BUILTIN_THEMES.map((t) => t.id));
    expect(ids.size).toBe(24);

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
});
