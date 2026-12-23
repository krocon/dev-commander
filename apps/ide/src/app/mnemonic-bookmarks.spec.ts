import { TestBed } from '@angular/core/testing';
import {
  BookmarksOverviewDialogComponent,
  MnemonicPickerDialogComponent,
  SearchReplaceService,
} from '@dev-commander/ide-workbench';
import { EditorBookmarkMarker, SuperEditorComponent } from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  BUILTIN_ACTIONS,
  ContextMenuService,
  KeyboardDispatcherService,
  KeymapProfileId,
  ToastService,
} from '@dev-commander/ui-kit';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { appConfig } from './app.config';

describe('Design 039: IntelliJ-Style Mnemonic Bookmarks', () => {
  beforeEach(() => {
    localStorage.clear();
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  afterEach(() => {
    localStorage.clear();
  });

  it('has zero keymap conflicts across all 3 presets (macOS + Win/Linux) and registers 100% of BUILTIN_ACTIONS', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();

    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    dispatcher.resetAllOverrides();

    // 100% of BUILTIN_ACTIONS must have registered handlers at boot.
    const unregistered = BUILTIN_ACTIONS.filter((a) => !catalog.isRegistered(a.id)).map(
      (a) => a.id,
    );
    expect(unregistered).toEqual([]);

    // Zero conflicts across all 3 presets on default platform.
    for (const profile of ['webstorm-macos', 'webstorm-win-linux', 'vscode'] as KeymapProfileId[]) {
      dispatcher.setProfile(profile);
      expect(dispatcher.conflicts(), `Expected 0 conflicts in ${profile}`).toEqual([]);
    }

    // Verify expected default shortcuts for bookmark actions.
    dispatcher.setProfile('webstorm-macos');
    expect(dispatcher.getShortcutForAction('edit.toggleBookmarkWithMnemonic')).toBe('Alt+F3');
    expect(dispatcher.getShortcutForAction('navigate.showBookmarks')).toBe('Cmd+F3');
    expect(dispatcher.getShortcutForAction('navigate.goToBookmark.1')).toBe('Ctrl+1');
    expect(dispatcher.getShortcutForAction('navigate.goToBookmark.9')).toBe('Ctrl+9');
    expect(dispatcher.getShortcutForAction('navigate.goToBookmark.0')).toBe('');

    dispatcher.setProfile('webstorm-win-linux');
    expect(dispatcher.getShortcutForAction('edit.toggleBookmarkWithMnemonic')).toBe('Ctrl+F11');
    expect(dispatcher.getShortcutForAction('navigate.showBookmarks')).toBe('Alt+Shift+F11');
    expect(dispatcher.getShortcutForAction('navigate.goToBookmark.1')).toBe('Ctrl+1');
    expect(dispatcher.getShortcutForAction('navigate.goToBookmark.0')).toBe('');

    dispatcher.setProfile('vscode');
    expect(dispatcher.getShortcutForAction('edit.toggleBookmarkWithMnemonic')).toBe('Ctrl+Alt+K');
    expect(dispatcher.getShortcutForAction('navigate.showBookmarks')).toBe('Alt+Shift+F11');
    expect(dispatcher.getShortcutForAction('navigate.goToBookmark.1')).toBe('Ctrl+1');

    // Simulate Windows/Linux platform so vscode Cmd+ -> Ctrl+ remapping is also conflict-free.
    const platformSpy = vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Win32');
    try {
      dispatcher.setProfile('webstorm-macos');
      dispatcher.setProfile('vscode');
      expect(dispatcher.conflicts(), 'Expected 0 conflicts in vscode on Win32').toEqual([]);
    } finally {
      platformSpy.mockRestore();
    }
  });

  it('assigns mnemonic on single keypress 3, reassigns cleanly, removes on Backspace, and cancels on Escape with focus restore', async () => {
    await TestBed.configureTestingModule({
      imports: [MnemonicPickerDialogComponent],
    }).compileComponents();

    const searchService = TestBed.inject(SearchReplaceService);
    const invoker = document.createElement('button');
    invoker.type = 'button';
    document.body.appendChild(invoker);
    invoker.focus();

    const fixture = TestBed.createComponent(MnemonicPickerDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('filePath', '/workspace/dev-commander/src/alpha.ts');
    fixture.componentRef.setInput('line', 12);
    fixture.componentRef.setInput('description', 'Alpha entry');

    const assignedSpy = vi.fn();
    const removedSpy = vi.fn();
    const closedSpy = vi.fn();
    fixture.componentInstance.assigned.subscribe(assignedSpy);
    fixture.componentInstance.removed.subscribe(removedSpy);
    fixture.componentInstance.closed.subscribe(closedSpy);

    fixture.detectChanges();
    await fixture.whenStable();

    const picker = fixture.nativeElement.querySelector('[data-testid="dc-mnemonic-picker"]');
    expect(picker).toBeTruthy();

    // Pressing '3' creates bookmark and assigns mnemonic '3'.
    picker.dispatchEvent(
      new KeyboardEvent('keydown', { key: '3', bubbles: true, cancelable: true }),
    );
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    expect(assignedSpy).toHaveBeenCalledTimes(1);
    const bmAlpha = searchService.findBookmarkByMnemonic('3');
    expect(bmAlpha).toBeTruthy();
    expect(bmAlpha?.filePath).toBe('/workspace/dev-commander/src/alpha.ts');
    expect(bmAlpha?.line).toBe(12);

    // Move picker to another file/line and press '3' again -> cleanly reassigns '3'.
    fixture.componentRef.setInput('filePath', '/workspace/dev-commander/src/beta.ts');
    fixture.componentRef.setInput('line', 24);
    fixture.detectChanges();

    picker.dispatchEvent(
      new KeyboardEvent('keydown', { key: '3', bubbles: true, cancelable: true }),
    );
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    expect(searchService.findBookmarkByMnemonic('3')?.filePath).toBe(
      '/workspace/dev-commander/src/beta.ts',
    );
    expect(
      searchService.findBookmarkAt('/workspace/dev-commander/src/alpha.ts', 12)?.mnemonic,
    ).toBeUndefined();

    // Backspace removes the bookmark on beta.ts:24.
    picker.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true, cancelable: true }),
    );
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    expect(removedSpy).toHaveBeenCalledTimes(1);
    expect(searchService.findBookmarkAt('/workspace/dev-commander/src/beta.ts', 24)).toBeNull();

    // Closing restores focus to the invoker element.
    const dialogEl = fixture.nativeElement.querySelector('dialog') as HTMLDialogElement;
    dialogEl.dispatchEvent(new Event('cancel', { cancelable: true }));
    fixture.detectChanges();
    await Promise.resolve();
    expect(closedSpy).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(invoker);

    invoker.remove();
  });

  it('jumps to assigned file & line via Ctrl+1 and shows honest status toast when unassigned', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    fixture.detectChanges();
    await fixture.whenStable();

    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    const toastService = TestBed.inject(ToastService);
    dispatcher.setProfile('webstorm-macos');
    dispatcher.resetAllOverrides();

    const fileA = '/workspace/dev-commander/apps/ide/src/app/app.ts';
    await app.searchService.setLineBookmarkMnemonic(fileA, 4, '1', 'App line 4');

    const openSpy = vi.spyOn(app.wb, 'openFileInEditor').mockResolvedValue();

    // Ctrl+1 jumps immediately to fileA:4.
    const handled1 = dispatcher.handleKeydown(
      new KeyboardEvent('keydown', { key: '1', code: 'Digit1', ctrlKey: true, cancelable: true }),
    );
    expect(handled1).toBe(true);
    await new Promise((r) => setTimeout(r, 30));
    expect(openSpy).toHaveBeenCalledWith(fileA, 4, 1);

    // Ctrl+7 is unassigned -> shows honest toast message.
    const handled7 = dispatcher.handleKeydown(
      new KeyboardEvent('keydown', { key: '7', code: 'Digit7', ctrlKey: true, cancelable: true }),
    );
    expect(handled7).toBe(true);
    await new Promise((r) => setTimeout(r, 30));
    expect(toastService.toasts().some((t) => t.title.includes("No bookmark assigned to '7'"))).toBe(
      true,
    );
  });

  it('filters, navigates with Arrow/Enter, renames with F2, and deletes bookmarks in BookmarksOverviewDialogComponent', async () => {
    await TestBed.configureTestingModule({
      imports: [BookmarksOverviewDialogComponent],
    }).compileComponents();

    const searchService = TestBed.inject(SearchReplaceService);
    const existing = await searchService.loadBookmarks();
    for (const bm of existing) {
      await searchService.removeBookmark(bm.id);
    }
    await searchService.setLineBookmarkMnemonic(
      '/workspace/dev-commander/src/one.ts',
      10,
      '1',
      'First',
    );
    await searchService.toggleBookmark('/workspace/dev-commander/src/two.ts', 20, 'Second');

    const fixture = TestBed.createComponent(BookmarksOverviewDialogComponent);
    fixture.componentRef.setInput('open', true);
    const selectedSpy = vi.fn();
    fixture.componentInstance.bookmarkSelected.subscribe(selectedSpy);

    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    const overview = fixture.nativeElement.querySelector('[data-testid="dc-bookmarks-overview"]');
    expect(overview).toBeTruthy();

    // ArrowDown selects the second item, Enter jumps to it.
    overview.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }),
    );
    fixture.detectChanges();
    overview.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
    );
    fixture.detectChanges();
    expect(selectedSpy).toHaveBeenCalledTimes(1);
    expect(selectedSpy.mock.calls[0][0].line).toBe(20);

    // F2 edits description and Enter saves it.
    overview.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F2', bubbles: true, cancelable: true }),
    );
    fixture.detectChanges();
    const descInput = fixture.nativeElement.querySelector(
      '[data-testid="dc-bookmarks-overview-desc-input"]',
    ) as HTMLInputElement;
    expect(descInput).toBeTruthy();
    descInput.value = 'Renamed second';
    descInput.dispatchEvent(new Event('input'));
    descInput.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
    );
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    expect(
      searchService.findBookmarkAt('/workspace/dev-commander/src/two.ts', 20)?.description,
    ).toBe('Renamed second');

    // Delete removes the selected entry.
    overview.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Delete', bubbles: true, cancelable: true }),
    );
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();
    expect(searchService.findBookmarkAt('/workspace/dev-commander/src/two.ts', 20)).toBeNull();
  });

  it('renders mnemonic and anonymous bookmark badges in Super-Editor gutter and opens gutter context menu', async () => {
    await TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
    }).compileComponents();

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const bookmarks: readonly EditorBookmarkMarker[] = [
      { id: 'bm-1', lineNumber: 2, mnemonic: '1', description: 'Main loop' },
      { id: 'bm-2', lineNumber: 4, description: 'Anonymous note' },
    ];
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'demo.ts',
        path: '/workspace/demo.ts',
        text: 'line 1\nline 2\nline 3\nline 4\nline 5\n',
      },
    ]);
    fixture.componentRef.setInput('bookmarks', bookmarks);

    const mnemonicReqSpy = vi.fn();
    const toggleSpy = vi.fn();
    fixture.componentInstance.bookmarkMnemonicRequested.subscribe(mnemonicReqSpy);
    fixture.componentInstance.bookmarkToggled.subscribe(toggleSpy);

    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const badges = Array.from(
      fixture.nativeElement.querySelectorAll('[data-testid="editor-gutter-bookmark"]'),
    ) as HTMLButtonElement[];
    expect(badges.length).toBe(2);

    const mnemonicBadge = badges.find((el) => el.getAttribute('data-mnemonic') === '1');
    const anonBadge = badges.find((el) => el.getAttribute('data-anonymous') === 'true');
    expect(mnemonicBadge).toBeTruthy();
    expect(mnemonicBadge?.textContent?.trim()).toBe('1');
    expect(mnemonicBadge?.getAttribute('title')).toContain('Main loop');
    expect(anonBadge).toBeTruthy();

    // Clicking badge emits bookmarkMnemonicRequested; Shift+Click emits bookmarkToggled.
    mnemonicBadge?.click();
    expect(mnemonicReqSpy).toHaveBeenCalledWith(2);

    anonBadge?.dispatchEvent(
      new MouseEvent('click', { bubbles: true, cancelable: true, shiftKey: true }),
    );
    expect(toggleSpy).toHaveBeenCalledWith(4);

    // Right-clicking the gutter opens the gutter context menu with bookmark commands.
    const contextMenu = TestBed.inject(ContextMenuService);
    const gutterEl = fixture.nativeElement.querySelector('.se-row[data-line="3"] .se-gutter');
    expect(gutterEl).toBeTruthy();
    gutterEl.dispatchEvent(
      new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 20, clientY: 40 }),
    );
    const ids = contextMenu.menu().items.map((item) => item.id);
    expect(ids).toContain('gutter.toggleBookmark');
    expect(ids).toContain('gutter.toggleBookmarkWithMnemonic');
    expect(ids).toContain('gutter.showBookmarks');

    // Editor canvas context menu also exposes a Bookmarks submenu with actions & live shortcuts.
    const overviewSpy = vi.fn();
    fixture.componentInstance.bookmarksOverviewRequested.subscribe(overviewSpy);
    const editorItems = fixture.componentInstance.menusTabsSvc.buildEditorContextMenuItems(4);
    const bookmarksMenu = editorItems.find((item) => item.id === 'ed.bookmarks');
    expect(bookmarksMenu).toBeTruthy();
    const childIds = (bookmarksMenu?.children ?? []).map((item) => item.id);
    expect(childIds).toEqual([
      'ed.bookmarks.toggle',
      'ed.bookmarks.toggleMnemonic',
      'ed.bookmarks.showAll',
    ]);
    bookmarksMenu?.children?.[0]?.action?.();
    bookmarksMenu?.children?.[1]?.action?.();
    bookmarksMenu?.children?.[2]?.action?.();
    expect(toggleSpy).toHaveBeenLastCalledWith(4);
    expect(mnemonicReqSpy).toHaveBeenLastCalledWith(4);
    expect(overviewSpy).toHaveBeenCalledTimes(1);
  });

  it('tracks live bookmark line shifts from ViewportFrame.trackedBookmarks without extra IPCs', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();

    const searchService = TestBed.inject(SearchReplaceService);
    const filePath = '/workspace/dev-commander/src/tracked.ts';
    const created = await searchService.setLineBookmarkMnemonic(filePath, 10, '4', 'Anchor');
    expect(created.line).toBe(10);

    // No-op when tracked lines already match.
    expect(searchService.applyTrackedBookmarkLines(filePath, [{ id: created.id, line: 10 }])).toBe(
      false,
    );

    // Shifts in-memory line from 10 -> 13 cleanly.
    expect(searchService.applyTrackedBookmarkLines(filePath, [{ id: created.id, line: 13 }])).toBe(
      true,
    );
    expect(searchService.findBookmarkByMnemonic('4')?.line).toBe(13);

    // Undo shift back to 10 restores original line cleanly.
    expect(searchService.applyTrackedBookmarkLines(filePath, [{ id: created.id, line: 10 }])).toBe(
      true,
    );
    expect(searchService.findBookmarkByMnemonic('4')?.line).toBe(10);

    // Different file path never overwrites another file's bookmark.
    expect(
      searchService.applyTrackedBookmarkLines('/workspace/dev-commander/src/other.ts', [
        { id: created.id, line: 99 },
      ]),
    ).toBe(false);
    expect(searchService.findBookmarkByMnemonic('4')?.line).toBe(10);
  });
});
