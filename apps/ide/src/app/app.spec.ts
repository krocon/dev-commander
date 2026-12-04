import { TestBed } from '@angular/core/testing';
import { ThemeService } from '@dev-commander/ui-kit';
import { App } from './app';

describe('App', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [App],
    }).compileComponents();
  });

  it('creates the Dev Commander workbench component', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    expect(app).toBeTruthy();
  });

  it('provides at least 20 selectable themes and supports independent editor schemes', () => {
    const themeService = TestBed.inject(ThemeService);
    expect(themeService.themes().length).toBeGreaterThanOrEqual(20);

    themeService.setIdeTheme('islands-dark');
    expect(themeService.ideThemeId()).toBe('islands-dark');
    expect(themeService.editorSchemeId()).toBe('islands-dark');

    themeService.setEditorScheme('dracula');
    expect(themeService.ideThemeId()).toBe('islands-dark');
    expect(themeService.editorSchemeId()).toBe('dracula');
  });

  it('switches active editor tab and queues script runs', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;

    app.selectFile('Cargo.toml');
    expect(app.activeFile().name).toBe('Cargo.toml');

    app.runScript('check');
    expect(app.layoutService.bottomDock().activeToolId).toBe('terminal');
    expect(app.lastRunMessage()).toContain('pnpm check');
  });

  it('resizes left, right, and bottom docks via sash keyboard controls', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;

    const initialLeft = app.layoutService.leftDock().sizePx;
    app.onDockSashKeydown(new KeyboardEvent('keydown', { key: 'ArrowRight' }), 'left');
    expect(app.layoutService.leftDock().sizePx).toBe(initialLeft + 16);

    const initialBottom = app.layoutService.bottomDock().heightPx;
    app.onDockSashKeydown(
      new KeyboardEvent('keydown', { key: 'ArrowUp', shiftKey: true }),
      'bottom',
    );
    expect(app.layoutService.bottomDock().heightPx).toBe(initialBottom + 40);
  });
});
