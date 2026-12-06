import {
  DOCUMENT,
  Injectable,
  InjectionToken,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import {
  BUILTIN_THEMES,
  DEFAULT_DARK_THEME_ID,
  DEFAULT_LIGHT_THEME_ID,
  IdeThemeDefinition,
  findThemeById,
} from './themes';
import { DcIconThemeId, DcToolWindowStripeStyle } from './icons/icon-registry';

const STORAGE_KEY = 'dev-commander.appearance.v2';

export interface AppearancePreferences {
  ideThemeId: string;
  editorSchemeId: string;
  linkEditorToIdeTheme: boolean;
  syncWithOs: boolean;
  compactMode: boolean;
  uiZoom: number;
  customUiFont: string | null;
  customUiFontSize: number;
  differentToolWindowBackground: boolean;
  useProjectColorsInMainToolbar: boolean;
  projectAccentColor: string | null;
  useContrastScrollbars: boolean;
  colorVisionDeficiency: boolean;
  iconThemeId: DcIconThemeId;
  showIconsInMenus: boolean;
  toolWindowStripeStyle: DcToolWindowStripeStyle;
}

export interface AppearancePersistenceAdapter {
  load(): Promise<Partial<AppearancePreferences> | null>;
  save(prefs: AppearancePreferences): Promise<void>;
}

export const APPEARANCE_PERSISTENCE = new InjectionToken<AppearancePersistenceAdapter>(
  'DC_APPEARANCE_PERSISTENCE',
);

export const DEFAULT_APPEARANCE_PREFERENCES: AppearancePreferences = {
  ideThemeId: DEFAULT_LIGHT_THEME_ID,
  editorSchemeId: DEFAULT_LIGHT_THEME_ID,
  linkEditorToIdeTheme: true,
  syncWithOs: false,
  compactMode: false,
  uiZoom: 100,
  customUiFont: null,
  customUiFontSize: 13,
  differentToolWindowBackground: false,
  useProjectColorsInMainToolbar: true,
  projectAccentColor: null,
  useContrastScrollbars: false,
  colorVisionDeficiency: false,
  iconThemeId: 'islands',
  showIconsInMenus: true,
  toolWindowStripeStyle: 'iconsOnly',
};

@Injectable({ providedIn: 'root' })
export class ThemeService {
  private readonly document = inject(DOCUMENT);
  private readonly persistence = inject(APPEARANCE_PERSISTENCE, { optional: true });

  readonly themes = signal<readonly IdeThemeDefinition[]>(BUILTIN_THEMES);

  private readonly prefs = signal<AppearancePreferences>(this.loadLocalPreferences());
  private readonly osPrefersDark = signal<boolean>(this.detectOsDark());

  readonly preferences = computed(() => this.prefs());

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
  readonly uiZoom = computed(() => this.prefs().uiZoom);
  readonly customUiFont = computed(() => this.prefs().customUiFont);
  readonly customUiFontSize = computed(() => this.prefs().customUiFontSize);
  readonly differentToolWindowBackground = computed(
    () => this.prefs().differentToolWindowBackground,
  );
  readonly useProjectColorsInMainToolbar = computed(
    () => this.prefs().useProjectColorsInMainToolbar,
  );
  readonly projectAccentColor = computed(() => this.prefs().projectAccentColor);
  readonly useContrastScrollbars = computed(() => this.prefs().useContrastScrollbars);
  readonly colorVisionDeficiency = computed(() => this.prefs().colorVisionDeficiency);
  readonly iconThemeId = computed<DcIconThemeId>(() => this.prefs().iconThemeId);
  readonly showIconsInMenus = computed<boolean>(() => this.prefs().showIconsInMenus);
  readonly toolWindowStripeStyle = computed<DcToolWindowStripeStyle>(
    () => this.prefs().toolWindowStripeStyle,
  );

  constructor() {
    this.listenToOsColorScheme();
    void this.hydrateFromPersistence();

    effect(() => {
      const root = this.document.documentElement;
      const current = this.prefs();
      const ideTheme = this.activeIdeTheme();
      const editorScheme = this.activeEditorScheme();

      root.setAttribute('data-dc-theme', ideTheme.id);
      root.setAttribute('data-dc-theme-mode', ideTheme.mode);
      root.setAttribute('data-theme', ideTheme.mode);
      root.setAttribute('data-ed-scheme', editorScheme.id);
      root.setAttribute('data-ed-scheme-mode', editorScheme.mode);
      root.setAttribute('data-dc-compact', String(current.compactMode));
      root.setAttribute('data-dc-cvd', String(current.colorVisionDeficiency));
      root.setAttribute('data-dc-alt-toolwindow', String(current.differentToolWindowBackground));
      root.setAttribute('data-dc-contrast-scrollbars', String(current.useContrastScrollbars));
      root.setAttribute('data-dc-project-toolbar', String(current.useProjectColorsInMainToolbar));
      root.setAttribute('data-dc-icon-theme', current.iconThemeId);
      root.setAttribute('data-dc-menu-icons', String(current.showIconsInMenus));
      root.setAttribute('data-dc-stripe-style', current.toolWindowStripeStyle);
      root.setAttribute(
        'data-dc-toolwindow-names',
        String(current.toolWindowStripeStyle === 'iconsAndLabels'),
      );
      root.style.colorScheme = ideTheme.mode;
      root.style.setProperty('--dc-ui-zoom', String(current.uiZoom / 100));
      root.style.setProperty('--dc-font-size-ui', `${current.customUiFontSize}px`);
      if (current.customUiFont) {
        root.style.setProperty('--dc-font-ui', current.customUiFont);
      } else {
        root.style.removeProperty('--dc-font-ui');
      }
      if (current.useProjectColorsInMainToolbar && current.projectAccentColor) {
        root.style.setProperty('--dc-project-accent', current.projectAccentColor);
      } else {
        root.style.removeProperty('--dc-project-accent');
      }

      this.saveLocalPreferences(current);
      if (this.persistence) {
        void this.persistence.save(current);
      }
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

  setUiZoom(zoom: number): void {
    const clamped = Math.min(150, Math.max(80, Math.round(zoom)));
    this.prefs.update((prev) => ({ ...prev, uiZoom: clamped }));
  }

  setCustomUiFont(font: string | null): void {
    const clean = font?.trim() || null;
    this.prefs.update((prev) => ({ ...prev, customUiFont: clean }));
  }

  setCustomUiFontSize(size: number): void {
    const clamped = Math.min(24, Math.max(10, Math.round(size)));
    this.prefs.update((prev) => ({ ...prev, customUiFontSize: clamped }));
  }

  setDifferentToolWindowBackground(enabled: boolean): void {
    this.prefs.update((prev) => ({ ...prev, differentToolWindowBackground: enabled }));
  }

  setUseProjectColorsInMainToolbar(enabled: boolean): void {
    this.prefs.update((prev) => ({ ...prev, useProjectColorsInMainToolbar: enabled }));
  }

  setProjectAccentColor(color: string | null): void {
    const clean = color && /^#[0-9a-fA-F]{6}$/.test(color.trim()) ? color.trim() : null;
    this.prefs.update((prev) => ({ ...prev, projectAccentColor: clean }));
  }

  setUseContrastScrollbars(enabled: boolean): void {
    this.prefs.update((prev) => ({ ...prev, useContrastScrollbars: enabled }));
  }

  setColorVisionDeficiency(enabled: boolean): void {
    this.prefs.update((prev) => ({ ...prev, colorVisionDeficiency: enabled }));
  }

  setIconTheme(iconThemeId: DcIconThemeId): void {
    this.prefs.update((prev) => ({ ...prev, iconThemeId }));
  }

  setShowIconsInMenus(showIconsInMenus: boolean): void {
    this.prefs.update((prev) => ({ ...prev, showIconsInMenus }));
  }

  setToolWindowStripeStyle(toolWindowStripeStyle: DcToolWindowStripeStyle): void {
    this.prefs.update((prev) => ({ ...prev, toolWindowStripeStyle }));
  }

  applySnapshot(snapshot: Partial<AppearancePreferences>): void {
    this.prefs.update((prev) => ({
      ...prev,
      ...snapshot,
      uiZoom: Math.min(150, Math.max(80, Math.round(snapshot.uiZoom ?? prev.uiZoom))),
      customUiFontSize: Math.min(
        24,
        Math.max(10, Math.round(snapshot.customUiFontSize ?? prev.customUiFontSize)),
      ),
    }));
  }

  resetDefaults(): void {
    this.prefs.set({ ...DEFAULT_APPEARANCE_PREFERENCES });
  }

  /** Exposed for deterministic unit testing of OS theme changes. */
  simulateOsColorSchemeChange(prefersDark: boolean): void {
    this.osPrefersDark.set(prefersDark);
  }

  private async hydrateFromPersistence(): Promise<void> {
    if (!this.persistence) {
      return;
    }
    try {
      const remote = await this.persistence.load();
      if (remote) {
        this.applySnapshot(remote);
      }
    } catch {
      // Fallback to local storage values if backend persistence is unavailable.
    }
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

  private loadLocalPreferences(): AppearancePreferences {
    try {
      const storage = this.document.defaultView?.localStorage;
      const raw = storage?.getItem(STORAGE_KEY);
      if (!raw) {
        return { ...DEFAULT_APPEARANCE_PREFERENCES };
      }
      const parsed = JSON.parse(raw) as Partial<AppearancePreferences>;
      return {
        ...DEFAULT_APPEARANCE_PREFERENCES,
        ...parsed,
      };
    } catch {
      return { ...DEFAULT_APPEARANCE_PREFERENCES };
    }
  }

  private saveLocalPreferences(prefs: AppearancePreferences): void {
    try {
      this.document.defaultView?.localStorage?.setItem(STORAGE_KEY, JSON.stringify(prefs));
    } catch {
      // Storage may be unavailable in private/headless environments.
    }
  }
}
