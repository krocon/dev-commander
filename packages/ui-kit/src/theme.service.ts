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
  resolveThemeId,
  userThemeDefinitions,
} from './themes';
import { ThemeLook, themeCss, tokensOfLayer } from './theme/user-theme';
import { UserThemesService } from './theme/user-themes.service';
import { DcIconThemeId, DcToolWindowStripeStyle } from './icons/icon-registry';
import { LocalePreference } from './i18n/i18n.models';

const STORAGE_KEY = 'dev-commander.appearance.v2';
const USER_THEME_STYLE_ID = 'dc-user-theme';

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
  locale?: LocalePreference;
  onboardingCompleted?: boolean;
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
  locale: 'auto',
  onboardingCompleted: false,
};

@Injectable({ providedIn: 'root' })
export class ThemeService {
  private readonly document = inject(DOCUMENT);
  private readonly persistence = inject(APPEARANCE_PERSISTENCE, { optional: true });

  private readonly userThemes = inject(UserThemesService);

  /** Built-in themes, then the ones the user saved. */
  readonly themes = computed<readonly IdeThemeDefinition[]>(() => [
    ...BUILTIN_THEMES,
    ...userThemeDefinitions(),
  ]);

  private readonly previewLook = signal<ThemeLook | null>(null);
  /** The colors that lie over the built-in themes, and the built-in themes under them. */
  private readonly look = computed(() => {
    const preview = this.previewLook();
    const ide = this.activeIdeTheme();
    const scheme = this.activeEditorScheme();
    const base = {
      ide: findThemeById(preview?.baseThemeId ?? ide.user?.baseThemeId ?? ide.id),
      scheme: findThemeById(preview?.baseSchemeId ?? scheme.user?.baseSchemeId ?? scheme.id),
    };
    const tokens = preview?.tokens ?? {
      ...tokensOfLayer(ide.user?.tokens ?? {}, 'ide'),
      ...tokensOfLayer(scheme.user?.tokens ?? {}, 'scheme'),
    };
    return { base, css: themeCss(tokens, preview !== null) };
  });
  private lookCount = 0;

  private readonly prefs = signal<AppearancePreferences>(this.loadLocalPreferences());
  private readonly osPrefersDark = signal<boolean>(this.detectOsDark());
  private readonly userMutationSeqSignal = signal<number>(0);
  private readonly userMutationListeners = new Set<(prefs: AppearancePreferences) => void>();

  private userMutated = false;
  readonly userMutationSeq = this.userMutationSeqSignal.asReadonly();
  readonly hydrationComplete: Promise<void>;

  readonly preferences = computed(() => this.prefs());

  readonly ideThemeId = computed(() => {
    const current = this.prefs();
    if (current.syncWithOs) {
      return this.osPrefersDark() ? DEFAULT_DARK_THEME_ID : DEFAULT_LIGHT_THEME_ID;
    }
    return findThemeById(current.ideThemeId).id;
  });

  readonly editorSchemeId = computed(() => {
    const current = this.prefs();
    return current.linkEditorToIdeTheme
      ? this.ideThemeId()
      : findThemeById(current.editorSchemeId).id;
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
    this.hydrationComplete = this.hydrateFromPersistence();

    effect(() => this.showColors(this.look().css));
    effect(() => {
      const root = this.document.documentElement;
      const current = this.prefs();
      const { ide: ideTheme, scheme: editorScheme } = this.look().base;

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
    });
  }

  /** Shows other colors without saving anything (live color editor); `null` ends it. */
  preview(look: ThemeLook | null): void {
    this.previewLook.set(look);
  }

  private showColors(css: string): void {
    const root = this.document.documentElement;
    let style = this.document.getElementById(USER_THEME_STYLE_ID);
    if ((style?.textContent ?? '') === css) {
      return;
    }
    if (!style) {
      style = this.document.createElement('style');
      style.id = USER_THEME_STYLE_ID;
      this.document.head.appendChild(style);
    }
    style.textContent = css;
    root.toggleAttribute('data-dc-user-theme', css !== '');
    // painted areas (terminal, minimap, graphs) watch this attribute
    root.setAttribute('data-dc-look', String(++this.lookCount));
  }

  onUserMutation(listener: (prefs: AppearancePreferences) => void): () => void {
    this.userMutationListeners.add(listener);
    return () => {
      this.userMutationListeners.delete(listener);
    };
  }

  private commitUserUpdate(updater: (prev: AppearancePreferences) => AppearancePreferences): void {
    this.userMutated = true;
    let nextPrefs: AppearancePreferences | null = null;
    this.prefs.update((prev) => {
      nextPrefs = updater(prev);
      return nextPrefs;
    });
    if (nextPrefs) {
      this.persistPreferences(nextPrefs);
      for (const listener of this.userMutationListeners) {
        listener(nextPrefs);
      }
    }
    this.userMutationSeqSignal.update((n) => n + 1);
  }

  private persistPreferences(prefs: AppearancePreferences): void {
    this.saveLocalPreferences(prefs);
    if (this.persistence) {
      void this.persistence.save(prefs);
    }
  }

  setIdeTheme(themeId: string, options?: { readonly linkEditor?: boolean }): void {
    const resolved = resolveThemeId(themeId);
    this.commitUserUpdate((prev) => {
      const nextLinked = options?.linkEditor ?? prev.linkEditorToIdeTheme;
      return {
        ...prev,
        syncWithOs: false,
        linkEditorToIdeTheme: nextLinked,
        ideThemeId: resolved,
        editorSchemeId: nextLinked ? resolved : prev.editorSchemeId,
      };
    });
  }

  setEditorScheme(schemeId: string): void {
    const resolved = resolveThemeId(schemeId);
    this.commitUserUpdate((prev) => ({
      ...prev,
      linkEditorToIdeTheme: false,
      editorSchemeId: resolved,
    }));
  }

  setLinkEditorToIdeTheme(linked: boolean): void {
    this.commitUserUpdate((prev) => ({
      ...prev,
      linkEditorToIdeTheme: linked,
      editorSchemeId: linked ? prev.ideThemeId : prev.editorSchemeId,
    }));
  }

  setSyncWithOs(syncWithOs: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, syncWithOs }));
  }

  setCompactMode(compactMode: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, compactMode }));
  }

  setUiZoom(zoom: number): void {
    const clamped = Math.min(150, Math.max(80, Math.round(zoom)));
    this.commitUserUpdate((prev) => ({ ...prev, uiZoom: clamped }));
  }

  setCustomUiFont(font: string | null): void {
    const clean = font?.trim() || null;
    this.commitUserUpdate((prev) => ({ ...prev, customUiFont: clean }));
  }

  setCustomUiFontSize(size: number): void {
    const clamped = Math.min(24, Math.max(10, Math.round(size)));
    this.commitUserUpdate((prev) => ({ ...prev, customUiFontSize: clamped }));
  }

  setDifferentToolWindowBackground(enabled: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, differentToolWindowBackground: enabled }));
  }

  setUseProjectColorsInMainToolbar(enabled: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, useProjectColorsInMainToolbar: enabled }));
  }

  setProjectAccentColor(color: string | null): void {
    const clean = color && /^#[0-9a-fA-F]{6}$/.test(color.trim()) ? color.trim() : null;
    this.commitUserUpdate((prev) => ({ ...prev, projectAccentColor: clean }));
  }

  setUseContrastScrollbars(enabled: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, useContrastScrollbars: enabled }));
  }

  setColorVisionDeficiency(enabled: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, colorVisionDeficiency: enabled }));
  }

  setIconTheme(iconThemeId: DcIconThemeId): void {
    this.commitUserUpdate((prev) => ({ ...prev, iconThemeId }));
  }

  setShowIconsInMenus(showIconsInMenus: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, showIconsInMenus }));
  }

  setLocale(locale: LocalePreference): void {
    this.commitUserUpdate((prev) => ({ ...prev, locale }));
  }

  setOnboardingCompleted(onboardingCompleted: boolean): void {
    this.commitUserUpdate((prev) => ({ ...prev, onboardingCompleted }));
  }

  setToolWindowStripeStyle(toolWindowStripeStyle: DcToolWindowStripeStyle): void {
    this.commitUserUpdate((prev) => ({ ...prev, toolWindowStripeStyle }));
  }

  applySnapshot(
    snapshot: Partial<AppearancePreferences>,
    options?: { readonly persist?: boolean; readonly markUserMutation?: boolean },
  ): void {
    const shouldPersist = options?.persist ?? true;
    if (options?.markUserMutation) {
      this.userMutated = true;
    }
    let nextPrefs: AppearancePreferences | null = null;
    this.prefs.update((prev) => {
      const mergedIdeTheme = resolveThemeId(snapshot.ideThemeId ?? prev.ideThemeId);
      const mergedLinked = snapshot.linkEditorToIdeTheme ?? prev.linkEditorToIdeTheme;
      const mergedEditorScheme = mergedLinked
        ? mergedIdeTheme
        : resolveThemeId(snapshot.editorSchemeId ?? prev.editorSchemeId);
      nextPrefs = {
        ...prev,
        ...snapshot,
        ideThemeId: mergedIdeTheme,
        editorSchemeId: mergedEditorScheme,
        linkEditorToIdeTheme: mergedLinked,
        uiZoom: Math.min(150, Math.max(80, Math.round(snapshot.uiZoom ?? prev.uiZoom))),
        customUiFontSize: Math.min(
          24,
          Math.max(10, Math.round(snapshot.customUiFontSize ?? prev.customUiFontSize)),
        ),
      };
      return nextPrefs;
    });
    if (nextPrefs && shouldPersist) {
      this.persistPreferences(nextPrefs);
    }
    if (options?.markUserMutation) {
      if (nextPrefs) {
        for (const listener of this.userMutationListeners) {
          listener(nextPrefs);
        }
      }
      this.userMutationSeqSignal.update((n) => n + 1);
    }
  }

  resetDefaults(): void {
    this.commitUserUpdate(() => ({ ...DEFAULT_APPEARANCE_PREFERENCES }));
  }

  /** Exposed for deterministic unit testing of OS theme changes. */
  simulateOsColorSchemeChange(prefersDark: boolean): void {
    this.osPrefersDark.set(prefersDark);
  }

  /** Reloads appearance preferences from backend persistence after external sync/import. */
  async reloadFromPersistence(): Promise<void> {
    if (!this.persistence) {
      return;
    }
    try {
      const remote = await this.persistence.load();
      if (remote) {
        this.applySnapshot(remote, { persist: false });
        this.saveLocalPreferences(this.prefs());
      }
    } catch {
      // Keep current preferences on reload failure.
    }
  }

  private async hydrateFromPersistence(): Promise<void> {
    await this.userThemes.ready;
    if (!this.persistence) {
      return;
    }
    try {
      const remote = await this.persistence.load();
      if (remote && !this.userMutated) {
        this.applySnapshot(remote, { persist: false });
        this.saveLocalPreferences(this.prefs());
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
