import { DOCUMENT, Injectable, computed, effect, inject, signal } from '@angular/core';
import {
  BUILTIN_THEMES,
  DEFAULT_DARK_THEME_ID,
  DEFAULT_LIGHT_THEME_ID,
  IdeThemeDefinition,
  findThemeById,
} from './themes';

const STORAGE_KEY = 'dev-commander.appearance.v1';

export interface AppearancePreferences {
  ideThemeId: string;
  editorSchemeId: string;
  linkEditorToIdeTheme: boolean;
  syncWithOs: boolean;
  compactMode: boolean;
  colorVisionDeficiency: boolean;
}

const DEFAULT_PREFS: AppearancePreferences = {
  ideThemeId: DEFAULT_LIGHT_THEME_ID,
  editorSchemeId: DEFAULT_LIGHT_THEME_ID,
  linkEditorToIdeTheme: true,
  syncWithOs: false,
  compactMode: false,
  colorVisionDeficiency: false,
};

@Injectable({ providedIn: 'root' })
export class ThemeService {
  private readonly document = inject(DOCUMENT);

  readonly themes = signal<readonly IdeThemeDefinition[]>(BUILTIN_THEMES);

  private readonly prefs = signal<AppearancePreferences>(this.loadPreferences());
  private readonly osPrefersDark = signal<boolean>(this.detectOsDark());

  readonly ideThemeId = computed(() => {
    const current = this.prefs();
    if (current.syncWithOs) {
      return this.osPrefersDark() ? DEFAULT_DARK_THEME_ID : DEFAULT_LIGHT_THEME_ID;
    }
    return current.ideThemeId;
  });

  readonly editorSchemeId = computed(() => {
    const current = this.prefs();
    return current.linkEditorToIdeTheme ? this.ideThemeId() : current.editorSchemeId;
  });

  readonly activeIdeTheme = computed(() => findThemeById(this.ideThemeId()));
  readonly activeEditorScheme = computed(() => findThemeById(this.editorSchemeId()));
  readonly linkEditorToIdeTheme = computed(() => this.prefs().linkEditorToIdeTheme);
  readonly syncWithOs = computed(() => this.prefs().syncWithOs);
  readonly compactMode = computed(() => this.prefs().compactMode);
  readonly colorVisionDeficiency = computed(() => this.prefs().colorVisionDeficiency);

  constructor() {
    this.listenToOsColorScheme();

    effect(() => {
      const root = this.document.documentElement;
      const ideTheme = this.activeIdeTheme();
      const editorScheme = this.activeEditorScheme();

      root.setAttribute('data-dc-theme', ideTheme.id);
      root.setAttribute('data-ed-scheme', editorScheme.id);
      root.setAttribute('data-dc-compact', String(this.compactMode()));
      root.setAttribute('data-dc-cvd', String(this.colorVisionDeficiency()));
      root.style.colorScheme = ideTheme.mode;

      this.savePreferences(this.prefs());
    });
  }

  setIdeTheme(themeId: string): void {
    const resolved = findThemeById(themeId).id;
    this.prefs.update((prev) => ({
      ...prev,
      syncWithOs: false,
      ideThemeId: resolved,
      editorSchemeId: prev.linkEditorToIdeTheme ? resolved : prev.editorSchemeId,
    }));
  }

  setEditorScheme(schemeId: string): void {
    const resolved = findThemeById(schemeId).id;
    this.prefs.update((prev) => ({
      ...prev,
      linkEditorToIdeTheme: false,
      editorSchemeId: resolved,
    }));
  }

  setLinkEditorToIdeTheme(linked: boolean): void {
    this.prefs.update((prev) => ({
      ...prev,
      linkEditorToIdeTheme: linked,
      editorSchemeId: linked ? prev.ideThemeId : prev.editorSchemeId,
    }));
  }

  setSyncWithOs(syncWithOs: boolean): void {
    this.prefs.update((prev) => ({ ...prev, syncWithOs }));
  }

  setCompactMode(compactMode: boolean): void {
    this.prefs.update((prev) => ({ ...prev, compactMode }));
  }

  setColorVisionDeficiency(enabled: boolean): void {
    this.prefs.update((prev) => ({ ...prev, colorVisionDeficiency: enabled }));
  }

  private detectOsDark(): boolean {
    const win = this.document.defaultView;
    return typeof win?.matchMedia === 'function'
      ? win.matchMedia('(prefers-color-scheme: dark)').matches
      : false;
  }

  private listenToOsColorScheme(): void {
    const win = this.document.defaultView;
    if (typeof win?.matchMedia !== 'function') {
      return;
    }
    const query = win.matchMedia('(prefers-color-scheme: dark)');
    query.addEventListener('change', (event) => {
      this.osPrefersDark.set(event.matches);
    });
  }

  private loadPreferences(): AppearancePreferences {
    try {
      const storage = this.document.defaultView?.localStorage;
      const raw = storage?.getItem(STORAGE_KEY);
      if (!raw) {
        return DEFAULT_PREFS;
      }
      const parsed = JSON.parse(raw) as Partial<AppearancePreferences>;
      return {
        ...DEFAULT_PREFS,
        ...parsed,
      };
    } catch {
      return DEFAULT_PREFS;
    }
  }

  private savePreferences(prefs: AppearancePreferences): void {
    try {
      this.document.defaultView?.localStorage?.setItem(STORAGE_KEY, JSON.stringify(prefs));
    } catch {
      // Storage may be unavailable in private/headless environments.
    }
  }
}
