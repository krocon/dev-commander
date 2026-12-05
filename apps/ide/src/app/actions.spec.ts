import { TestBed } from '@angular/core/testing';
import {
  ActionCatalogService,
  KeyboardDispatcherService,
  fuzzyScore,
  normalizeChord,
} from '@dev-commander/ui-kit';

describe('Prompt 003: Action Catalog, Keymap Engine & Command Palette', () => {
  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
  });

  it('registers complete typed action catalog across File, Edit, Code, and Git menus', () => {
    const catalog = TestBed.inject(ActionCatalogService);
    const ids = new Set(catalog.actions().map((a) => a.id));

    for (const required of [
      'file.new',
      'file.open',
      'file.saveAll',
      'file.attachProject',
      'file.localHistory',
      'file.settings',
      'edit.undo',
      'edit.redo',
      'edit.findInFiles',
      'edit.duplicateLine',
      'edit.joinLines',
      'edit.toggleCase',
      'edit.sortLines',
      'code.generate',
      'code.generateWithAi',
      'code.lineComment',
      'code.reformat',
      'code.optimizeImports',
      'git.commit',
      'git.push',
      'git.newBranch',
      'git.newWorktree',
      'git.showLog',
      'git.vcsOperationsPopup',
      'view.commandPalette',
      'view.searchEverywhere',
    ]) {
      expect(ids.has(required), `missing action ${required}`).toBe(true);
    }
  });

  it('dispatches single shortcuts, two-stroke chords, and Double-Shift', () => {
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    dispatcher.setProfile('vscode');
    dispatcher.activeContext.set('editor');

    const executed: string[] = [];
    catalog.registerHandler('file.saveAll', () => executed.push('saveAll'));
    catalog.registerHandler('code.lineComment', () => executed.push('lineComment'));
    catalog.registerHandler('view.searchEverywhere', () => executed.push('searchEverywhere'));

    // Single keystroke: Cmd+S
    dispatcher.handleKeydown(new KeyboardEvent('keydown', { key: 's', metaKey: true }));
    expect(executed).toEqual(['saveAll']);

    // Two-stroke chord (VS Code profile): Cmd+K Cmd+C
    dispatcher.handleKeydown(new KeyboardEvent('keydown', { key: 'k', metaKey: true }));
    expect(dispatcher.pendingChordPrefix()).toBe('Cmd+K');
    dispatcher.handleKeydown(new KeyboardEvent('keydown', { key: 'c', metaKey: true }));
    expect(dispatcher.pendingChordPrefix()).toBeNull();
    expect(executed).toEqual(['saveAll', 'lineComment']);

    // Double-Shift
    dispatcher.handleKeydown(new KeyboardEvent('keydown', { key: 'Shift' }));
    dispatcher.handleKeydown(new KeyboardEvent('keydown', { key: 'Shift' }));
    expect(executed).toEqual(['saveAll', 'lineComment', 'searchEverywhere']);
  });

  it('detects intra-keymap collisions and macOS system shortcut conflicts deterministically', () => {
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    dispatcher.setProfile('webstorm-macos');
    dispatcher.resetAllOverrides();

    dispatcher.setOverride('edit.duplicateLine', 'cmd + s');
    dispatcher.setOverride('code.completion', 'cmd+space');

    const conflicts = dispatcher.conflicts();
    expect(
      conflicts.some(
        (c) =>
          c.kind === 'actionCollision' &&
          c.shortcut === 'Cmd+S' &&
          c.actionIds.includes('file.saveAll') &&
          c.actionIds.includes('edit.duplicateLine'),
      ),
    ).toBe(true);
    expect(
      conflicts.some(
        (c) =>
          c.kind === 'systemShortcut' &&
          c.shortcut === 'Cmd+Space' &&
          c.actionIds.includes('code.completion'),
      ),
    ).toBe(true);
    expect(normalizeChord('opt + cmd + l')).toBe('Alt+Cmd+L');
  });

  it('ignores already defaultPrevented events and registers view.toggleBottomPanel with zero collisions', () => {
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    dispatcher.resetAllOverrides();

    let count = 0;
    catalog.registerHandler('view.toggleBottomPanel', () => {
      count += 1;
    });

    // Already handled (defaultPrevented) events must not double-trigger
    const prevented = new KeyboardEvent('keydown', {
      key: 'Escape',
      shiftKey: true,
      cancelable: true,
    });
    prevented.preventDefault();
    expect(dispatcher.handleKeydown(prevented)).toBe(false);
    expect(count).toBe(0);

    // Non-prevented Shift+Escape triggers toggleBottomPanel in WebStorm profiles
    dispatcher.setProfile('webstorm-macos');
    expect(
      dispatcher.handleKeydown(new KeyboardEvent('keydown', { key: 'Escape', shiftKey: true })),
    ).toBe(true);
    expect(count).toBe(1);

    // VS Code profile uses Cmd+J with zero conflicts
    dispatcher.setProfile('vscode');
    expect(dispatcher.getShortcutForAction('view.toggleBottomPanel')).toBe('Cmd+J');
    expect(dispatcher.conflicts().some((c) => c.actionIds.includes('view.toggleBottomPanel'))).toBe(
      false,
    );
  });

  it('ranks exact and prefix matches higher in fuzzyScore', () => {
    expect(fuzzyScore('git', 'Git')).toBeGreaterThan(fuzzyScore('git', 'Show Git Log'));
    expect(fuzzyScore('gcl', 'Git Commit Log')).toBeGreaterThan(0);
    expect(fuzzyScore('zzz', 'Save All')).toBe(0);
  });
});
