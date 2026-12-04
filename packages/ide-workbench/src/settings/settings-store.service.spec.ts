import { DOCUMENT } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { KeyboardDispatcherService, ThemeService } from '@dev-commander/ui-kit';
import {
  IdeSettingsDocument,
  SETTINGS_TREE,
  filterSettingsTree,
  findSettingsTreeNode,
} from './settings.models';
import {
  SETTINGS_PERSISTENCE,
  SettingsPersistenceAdapter,
  SettingsStoreService,
} from './settings-store.service';
import { SettingsDialogComponent } from './settings-dialog.component';

class InMemorySettingsPersistence implements SettingsPersistenceAdapter {
  saved: IdeSettingsDocument | null = null;

  async load(): Promise<Partial<IdeSettingsDocument> | null> {
    return this.saved;
  }

  async save(settings: IdeSettingsDocument): Promise<void> {
    this.saved = settings;
  }
}

describe('Settings Dialog & Transactional Store (Prompt 017)', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('filters SETTINGS_TREE recursively by label and keywords', () => {
    const tagTreeMatches = filterSettingsTree('tag tree highlighting', SETTINGS_TREE);
    expect(tagTreeMatches.length).toBe(1);
    expect(tagTreeMatches[0].id).toBe('editor-general');
    expect(tagTreeMatches[0].children?.map((c) => c.id)).toContain('editor-appearance');

    const keymapNode = findSettingsTreeNode('keymap');
    expect(keymapNode?.breadcrumb).toEqual(['Keymap']);
  });

  it('previews theme, CSS token, and keymap edits live and reverts without trace on cancel()', () => {
    const persistence = new InMemorySettingsPersistence();
    TestBed.configureTestingModule({
      providers: [{ provide: SETTINGS_PERSISTENCE, useValue: persistence }],
    });

    const store = TestBed.inject(SettingsStoreService);
    const themeService = TestBed.inject(ThemeService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    const doc = TestBed.inject(DOCUMENT);

    const baselineTheme = themeService.ideThemeId();
    const baselineProfile = dispatcher.activeProfile();

    store.beginEdit();
    expect(store.isDirty()).toBe(false);

    store.patchAppearance({
      ideThemeId: 'tokyo-night',
      compactMode: true,
      uiZoom: 120,
      treeIndentGuides: true,
    });
    store.setKeymapOverride('file.saveAll', 'Alt+Cmd+S');
    store.setColorTokenOverride('lang.keyword', {
      foreground: '#ff00aa',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    });

    expect(store.isDirty()).toBe(true);
    expect(themeService.ideThemeId()).toBe('tokyo-night');
    expect(themeService.compactMode()).toBe(true);
    expect(dispatcher.getShortcutForAction('file.saveAll')).toBe('Alt+Cmd+S');
    expect(doc.documentElement.style.getPropertyValue('--syn-keyword')).toBe('#ff00aa');
    expect(doc.documentElement.getAttribute('data-dc-tree-guides')).toBe('true');

    // Cancel must revert draft, ThemeService, Keymap, and DOM CSS vars completely
    store.cancel();

    expect(store.isDirty()).toBe(false);
    expect(themeService.ideThemeId()).toBe(baselineTheme);
    expect(themeService.compactMode()).toBe(false);
    expect(dispatcher.activeProfile()).toBe(baselineProfile);
    expect(dispatcher.config().overrides['file.saveAll']).toBeUndefined();
    expect(doc.documentElement.style.getPropertyValue('--syn-keyword')).toBe('');
    expect(doc.documentElement.getAttribute('data-dc-tree-guides')).toBe('false');
    expect(persistence.saved).toBeNull();
  });

  it('commits draft on apply() and supports JSON export/import and custom color schemes', () => {
    const persistence = new InMemorySettingsPersistence();
    TestBed.configureTestingModule({
      providers: [{ provide: SETTINGS_PERSISTENCE, useValue: persistence }],
    });

    const store = TestBed.inject(SettingsStoreService);
    store.beginEdit();
    store.patchEditorAppearance({
      lineNumberMode: 'hybrid',
      tagTreeLevels: 4,
      tagTreeOpacity: 0.25,
      showWhitespaces: 'trailing',
    });
    store.duplicateColorScheme('My Tokyo Mix');
    store.renameColorScheme('My Dev Commander Scheme');
    store.patchLanguagesAndTools({
      packageManager: 'pnpm',
      tsServerMode: 'bundled',
      aiDefaultProvider: 'gemini-cli',
    });

    const exported = store.exportSettingsJson();
    const committed = store.commitAndClose();

    expect(store.isDirty()).toBe(false);
    expect(committed.editorAppearance.lineNumberMode).toBe('hybrid');
    expect(committed.editorAppearance.tagTreeLevels).toBe(4);
    expect(committed.colorSchemeOverrides.activeSchemeName).toBe('My Dev Commander Scheme');
    expect(persistence.saved?.languagesAndTools.aiDefaultProvider).toBe('gemini-cli');

    // Reset and re-import exported JSON
    store.beginEdit();
    store.resetAllDefaults();
    expect(store.draft().editorAppearance.lineNumberMode).toBe('absolute');

    const bad = store.importSettingsJson('{not-valid');
    expect(bad.ok).toBe(false);

    const ok = store.importSettingsJson(exported);
    expect(ok.ok).toBe(true);
    expect(store.draft().editorAppearance.lineNumberMode).toBe('hybrid');
    expect(store.draft().colorSchemeOverrides.activeSchemeName).toBe('My Dev Commander Scheme');
  });

  it('renders SettingsDialogComponent with history navigation and live preview token selection', () => {
    const persistence = new InMemorySettingsPersistence();
    TestBed.configureTestingModule({
      imports: [SettingsDialogComponent],
      providers: [{ provide: SETTINGS_PERSISTENCE, useValue: persistence }],
    });

    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    const cmp = fixture.componentInstance;
    expect(cmp.activePage()).toBe('appearance');
    expect(cmp.canGoBack()).toBe(false);

    cmp.navigateTo('editor-color-scheme');
    expect(cmp.activePage()).toBe('editor-color-scheme');
    expect(cmp.canGoBack()).toBe(true);

    cmp.pickPreviewToken('lang.keyword');
    expect(cmp.activeColorCategory()).toBe('language-defaults');
    expect(cmp.selectedTokenId()).toBe('lang.keyword');

    cmp.goBack();
    expect(cmp.activePage()).toBe('appearance');
    expect(cmp.canGoForward()).toBe(true);

    cmp.goForward();
    expect(cmp.activePage()).toBe('editor-color-scheme');
  });
});
