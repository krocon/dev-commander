import { DOCUMENT } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  APPEARANCE_PERSISTENCE,
  AppearancePersistenceAdapter,
  AppearancePreferences,
  DEFAULT_APPEARANCE_PREFERENCES,
  KeyboardDispatcherService,
  ThemeService,
} from '@dev-commander/ui-kit';
import { SETTINGS_TREE, filterSettingsTree, findSettingsTreeNode } from './settings-catalog.models';
import { IdeSettingsDocument, createDefaultIdeSettings } from './settings.models';
import {
  SETTINGS_PERSISTENCE,
  SettingsPersistenceAdapter,
  SettingsStoreService,
} from './settings-store.service';
import { SettingsDialogComponent } from './settings-dialog.component';

class InMemorySettingsPersistence implements SettingsPersistenceAdapter {
  saved: IdeSettingsDocument | null = null;
  saveCount = 0;

  async load(): Promise<Partial<IdeSettingsDocument> | null> {
    return this.saved;
  }

  async save(settings: IdeSettingsDocument): Promise<void> {
    this.saveCount += 1;
    this.saved = settings;
  }
}

class InMemoryAppearancePersistence implements AppearancePersistenceAdapter {
  saved: AppearancePreferences | null = null;
  saveCalls: AppearancePreferences[] = [];
  private loadDelayMs = 0;

  constructor(initial?: Partial<AppearancePreferences>, loadDelayMs = 0) {
    if (initial) {
      this.saved = { ...DEFAULT_APPEARANCE_PREFERENCES, ...initial };
    }
    this.loadDelayMs = loadDelayMs;
  }

  async load(): Promise<Partial<AppearancePreferences> | null> {
    if (this.loadDelayMs > 0) {
      await new Promise((resolve) => setTimeout(resolve, this.loadDelayMs));
    }
    return this.saved ? { ...this.saved } : null;
  }

  async save(prefs: AppearancePreferences): Promise<void> {
    const copy = { ...prefs };
    this.saved = copy;
    this.saveCalls.push(copy);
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

  it('keeps IDE UI and Editor synchronized by default when selecting a color scheme, with optional decoupling', () => {
    const persistence = new InMemorySettingsPersistence();
    TestBed.configureTestingModule({
      providers: [{ provide: SETTINGS_PERSISTENCE, useValue: persistence }],
    });

    const store = TestBed.inject(SettingsStoreService);
    const themeService = TestBed.inject(ThemeService);

    store.beginEdit();
    expect(store.draft().appearance.linkEditorToIdeTheme).toBe(true);

    // Default linked mode: choosing a color scheme also moves the IDE UI theme with it.
    store.selectColorScheme('2026-dark-mid');
    expect(store.draft().appearance.linkEditorToIdeTheme).toBe(true);
    expect(store.draft().appearance.ideThemeId).toBe('2026-dark-mid');
    expect(store.draft().appearance.editorSchemeId).toBe('2026-dark-mid');
    expect(themeService.ideThemeId()).toBe('2026-dark-mid');
    expect(themeService.editorSchemeId()).toBe('2026-dark-mid');

    // Explicit decoupling: unchecking linkEditorToIdeTheme allows independent editor scheme.
    store.patchAppearance({ linkEditorToIdeTheme: false });
    store.selectColorScheme('dracula');
    expect(store.draft().appearance.ideThemeId).toBe('2026-dark-mid');
    expect(store.draft().appearance.editorSchemeId).toBe('dracula');
    expect(themeService.ideThemeId()).toBe('2026-dark-mid');
    expect(themeService.editorSchemeId()).toBe('dracula');

    // Unified theme selection re-links both UI and Editor together.
    themeService.setIdeTheme('islands-light', { linkEditor: true });
    expect(themeService.linkEditorToIdeTheme()).toBe(true);
    expect(themeService.ideThemeId()).toBe('islands-light');
    expect(themeService.editorSchemeId()).toBe('islands-light');
  });

  it('does not overwrite persisted appearance on startup before async hydration finishes and syncs toolbar theme changes to ide_settings.json', async () => {
    const appearancePersistence = new InMemoryAppearancePersistence(
      {
        ideThemeId: 'intellij-light',
        editorSchemeId: 'dracula',
        linkEditorToIdeTheme: false,
      },
      15,
    );
    const settingsPersistence = new InMemorySettingsPersistence();
    const initialDoc = createDefaultIdeSettings();
    settingsPersistence.saved = {
      ...initialDoc,
      appearance: {
        ...initialDoc.appearance,
        ideThemeId: 'intellij-light',
        editorSchemeId: 'dracula',
        linkEditorToIdeTheme: false,
      },
      colorSchemeOverrides: {
        ...initialDoc.colorSchemeOverrides,
        baseSchemeId: 'dracula',
        activeSchemeName: 'Dracula (Default)',
      },
    };

    TestBed.configureTestingModule({
      providers: [
        { provide: APPEARANCE_PERSISTENCE, useValue: appearancePersistence },
        { provide: SETTINGS_PERSISTENCE, useValue: settingsPersistence },
      ],
    });

    const store = TestBed.inject(SettingsStoreService);
    const themeService = TestBed.inject(ThemeService);
    TestBed.flushEffects();

    // Startup effect must NOT clobber persisted settings.json before hydration finishes.
    expect(appearancePersistence.saveCalls.length).toBe(0);

    await store.hydrationComplete;
    TestBed.flushEffects();

    expect(themeService.ideThemeId()).toBe('intellij-light');
    expect(themeService.editorSchemeId()).toBe('dracula');
    expect(themeService.linkEditorToIdeTheme()).toBe(false);
    expect(appearancePersistence.saveCalls.length).toBe(0);

    // Changing theme from the toolbar / command palette must immediately persist to BOTH stores
    // (settings.json and ide_settings.json) and keep colorSchemeOverrides aligned.
    themeService.setIdeTheme('github-light', { linkEditor: true });
    expect(appearancePersistence.saved?.ideThemeId).toBe('github-light');
    expect(appearancePersistence.saved?.editorSchemeId).toBe('github-light');
    expect(appearancePersistence.saved?.linkEditorToIdeTheme).toBe(true);
    expect(settingsPersistence.saved?.appearance.ideThemeId).toBe('github-light');
    expect(settingsPersistence.saved?.appearance.editorSchemeId).toBe('github-light');
    expect(settingsPersistence.saved?.appearance.linkEditorToIdeTheme).toBe(true);
    expect(settingsPersistence.saved?.colorSchemeOverrides.baseSchemeId).toBe('github-light');

    // Previewing a theme inside Settings Dialog and cancelling must NOT write to either persistence store.
    const appearanceWritesBeforePreview = appearancePersistence.saveCalls.length;
    const settingsWritesBeforePreview = settingsPersistence.saveCount;
    store.beginEdit();
    store.patchAppearance({
      ideThemeId: 'tokyo-night',
      editorSchemeId: '2026-dark-mid',
      linkEditorToIdeTheme: false,
    });
    TestBed.flushEffects();
    expect(themeService.ideThemeId()).toBe('tokyo-night');
    expect(themeService.editorSchemeId()).toBe('2026-dark-mid');
    expect(appearancePersistence.saveCalls.length).toBe(appearanceWritesBeforePreview);
    expect(settingsPersistence.saveCount).toBe(settingsWritesBeforePreview);

    store.cancel();
    TestBed.flushEffects();
    expect(themeService.ideThemeId()).toBe('github-light');
    expect(themeService.editorSchemeId()).toBe('github-light');
    expect(appearancePersistence.saveCalls.length).toBe(appearanceWritesBeforePreview);
    expect(settingsPersistence.saveCount).toBe(settingsWritesBeforePreview);

    // Explicitly saving decoupled UI + Editor themes via Settings Dialog persists both atomically.
    store.beginEdit();
    store.patchAppearance({
      ideThemeId: 'intellij-light',
      editorSchemeId: 'solarized-light',
      linkEditorToIdeTheme: false,
    });
    store.commitAndClose();
    expect(appearancePersistence.saved?.ideThemeId).toBe('intellij-light');
    expect(appearancePersistence.saved?.editorSchemeId).toBe('solarized-light');
    expect(appearancePersistence.saved?.linkEditorToIdeTheme).toBe(false);
    expect(settingsPersistence.saved?.appearance.ideThemeId).toBe('intellij-light');
    expect(settingsPersistence.saved?.appearance.editorSchemeId).toBe('solarized-light');
    expect(settingsPersistence.saved?.appearance.linkEditorToIdeTheme).toBe(false);
    expect(settingsPersistence.saved?.colorSchemeOverrides.baseSchemeId).toBe('solarized-light');
  });
});
