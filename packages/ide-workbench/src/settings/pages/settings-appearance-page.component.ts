import { Component, computed, inject, input, output } from '@angular/core';
import {
  BUILTIN_ICON_THEMES,
  DcIconThemeId,
  DcToolWindowStripeStyle,
  I18nService,
  LocalePreference,
  ThemeService,
} from '@dev-commander/ui-kit';
import { ScreenReaderModePreference } from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';
import { UserThemesManagerComponent } from './user-themes-manager.component';

const UI_ZOOM_OPTIONS: readonly number[] = [80, 90, 100, 110, 120, 125, 135, 150];
const UI_FONT_OPTIONS: readonly string[] = [
  'Inter',
  'SF Pro Text',
  'Segoe UI',
  'Roboto',
  'Helvetica Neue',
];

@Component({
  selector: 'dc-settings-appearance-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="
            matches('language locale sprache deutsch english français español polski русский')
          "
        >
          <label class="dc-label" for="dc-set-ui-language">
            {{ i18n.t('settings.appearance.language') }}
          </label>
          <select
            id="dc-set-ui-language"
            class="dc-select"
            data-testid="dc-settings-language-select"
            [value]="draft().appearance.locale ?? i18n.localePreference()"
            (change)="onLanguageChange($event)"
          >
            <option
              value="auto"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'auto'"
            >
              {{
                i18n.t('settings.appearance.languageAuto', {
                  osLocale: i18n.osLocale().toUpperCase(),
                })
              }}
            </option>
            <option
              value="en"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'en'"
            >
              {{ i18n.t('settings.appearance.languageEn') }}
            </option>
            <option
              value="de"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'de'"
            >
              {{ i18n.t('settings.appearance.languageDe') }}
            </option>
            <option
              value="fr"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'fr'"
            >
              {{ i18n.t('settings.appearance.languageFr') }}
            </option>
            <option
              value="es"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'es'"
            >
              {{ i18n.t('settings.appearance.languageEs') }}
            </option>
            <option
              value="pl"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'pl'"
            >
              {{ i18n.t('settings.appearance.languagePl') }}
            </option>
            <option
              value="ru"
              [selected]="(draft().appearance.locale ?? i18n.localePreference()) === 'ru'"
            >
              {{ i18n.t('settings.appearance.languageRu') }}
            </option>
          </select>
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="dc-settings-open-onboarding-btn"
            (click)="openOnboardingRequested.emit()"
          >
            {{ i18n.t('settings.appearance.runOnboarding') }}
          </button>
        </div>
        <span class="dc-help">{{ i18n.t('settings.appearance.languageHelp') }}</span>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('theme islands dark light sync with os design')"
        >
          <label class="dc-label" for="dc-set-ide-theme">
            {{ i18n.t('settings.appearance.theme') }}
          </label>
          <select
            id="dc-set-ide-theme"
            class="dc-select"
            [value]="draft().appearance.ideThemeId"
            [disabled]="draft().appearance.syncWithOs"
            (change)="onIdeThemeChange($event)"
          >
            @if (userThemes().length > 0) {
              <optgroup [label]="i18n.t('settings.userThemes.title')">
                @for (theme of userThemes(); track theme.id) {
                  <option
                    [value]="theme.id"
                    [selected]="theme.id === draft().appearance.ideThemeId"
                  >
                    {{ theme.name }}
                  </option>
                }
              </optgroup>
            }
            <optgroup [label]="i18n.t('settings.appearance.lightThemes')">
              @for (theme of lightThemes(); track theme.id) {
                <option [value]="theme.id" [selected]="theme.id === draft().appearance.ideThemeId">
                  {{ theme.name }}
                </option>
              }
            </optgroup>
            <optgroup [label]="i18n.t('settings.appearance.darkThemes')">
              @for (theme of darkThemes(); track theme.id) {
                <option [value]="theme.id" [selected]="theme.id === draft().appearance.ideThemeId">
                  {{ theme.name }}
                </option>
              }
            </optgroup>
          </select>

          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().appearance.syncWithOs"
              (change)="onBool('syncWithOs', $event)"
            />
            <span>{{ i18n.t('settings.appearance.syncWithOs') }}</span>
          </label>
        </div>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('editor color scheme link farbschema')"
        >
          <label class="dc-label" for="dc-set-editor-scheme">
            {{ i18n.t('settings.appearance.editorScheme') }}
          </label>
          <select
            id="dc-set-editor-scheme"
            class="dc-select"
            [value]="draft().appearance.editorSchemeId"
            [disabled]="draft().appearance.linkEditorToIdeTheme"
            (change)="onEditorSchemeChange($event)"
          >
            @for (theme of allThemes(); track theme.id) {
              <option
                [value]="theme.id"
                [selected]="theme.id === draft().appearance.editorSchemeId"
              >
                {{ theme.name }}
              </option>
            }
          </select>
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().appearance.linkEditorToIdeTheme"
              (change)="onBool('linkEditorToIdeTheme', $event)"
            />
            <span>{{ i18n.t('settings.appearance.matchIdeTheme') }}</span>
          </label>
        </div>

        <dc-user-themes-manager
          [class.dc-search-hit]="
            matches('my themes live color editor rename delete farben eigene themes palette')
          "
          (openThemeStudio)="openThemeStudioRequested.emit()"
        />

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('icon theme icons stripe svg symbol')"
        >
          <label class="dc-label" for="dc-set-icon-theme">
            {{ i18n.t('settings.appearance.iconTheme') }}
          </label>
          <select
            id="dc-set-icon-theme"
            class="dc-select"
            [value]="draft().appearance.iconThemeId"
            (change)="onIconThemeChange($event)"
          >
            @for (iconTheme of iconThemes; track iconTheme.id) {
              <option
                [value]="iconTheme.id"
                [selected]="iconTheme.id === draft().appearance.iconThemeId"
              >
                {{ iconTheme.name }}
              </option>
            }
          </select>

          <label class="dc-label-inline" for="dc-set-stripe-style">
            {{ i18n.t('settings.appearance.toolStripe') }}
          </label>
          <select
            id="dc-set-stripe-style"
            class="dc-select dc-select-sm"
            [value]="draft().appearance.toolWindowStripeStyle"
            (change)="onStripeStyleChange($event)"
          >
            <option
              value="iconsAndLabels"
              [selected]="draft().appearance.toolWindowStripeStyle === 'iconsAndLabels'"
            >
              {{ i18n.t('settings.appearance.iconsAndLabels') }}
            </option>
            <option
              value="iconsOnly"
              [selected]="draft().appearance.toolWindowStripeStyle === 'iconsOnly'"
            >
              {{ i18n.t('settings.appearance.iconsOnly') }}
            </option>
          </select>
        </div>

        <div
          class="dc-field-stack"
          [class.dc-search-hit]="matches('different tool window background werkzeugfenster')"
        >
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().appearance.differentToolWindowBackground"
              (change)="onBool('differentToolWindowBackground', $event)"
            />
            <span>{{ i18n.t('settings.appearance.diffToolBg') }}</span>
          </label>
          <span class="dc-help">
            {{ i18n.t('settings.appearance.diffToolBgHelp') }}
          </span>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">{{ i18n.t('settings.appearance.accessibility') }}</h2>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('zoom accessibility scale barrierefreiheit')"
        >
          <label class="dc-label" for="dc-set-zoom">{{ i18n.t('settings.appearance.zoom') }}</label>
          <select
            id="dc-set-zoom"
            class="dc-select dc-select-sm"
            [value]="draft().appearance.uiZoom"
            (change)="onUiZoomChange($event)"
          >
            @for (z of zoomOptions; track z) {
              <option [value]="z" [selected]="z === draft().appearance.uiZoom">{{ z }}%</option>
            }
          </select>
        </div>

        <div class="dc-row-inline" [class.dc-search-hit]="matches('custom font size typography')">
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().appearance.customUiFont !== null"
              (change)="onToggleCustomUiFont($event)"
            />
            <span>{{ i18n.t('settings.appearance.useCustomFont') }}</span>
          </label>
          <select
            [attr.aria-label]="i18n.t('settings.appearance.customFontAria')"
            class="dc-select"
            [disabled]="draft().appearance.customUiFont === null"
            [value]="draft().appearance.customUiFont ?? 'Inter'"
            (change)="onCustomUiFontChange($event)"
          >
            @for (font of uiFontOptions; track font) {
              <option
                [value]="font"
                [selected]="font === (draft().appearance.customUiFont ?? 'Inter')"
              >
                {{ font }}
              </option>
            }
          </select>
          <label class="dc-label-inline" for="dc-set-font-size">
            {{ i18n.t('settings.appearance.fontSize') }}
          </label>
          <input
            id="dc-set-font-size"
            type="number"
            class="dc-input dc-input-num"
            min="10"
            max="24"
            [value]="draft().appearance.customUiFontSize"
            (input)="onFontSizeInput($event)"
          />
        </div>

        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('contrast scrollbars')">
          <input
            type="checkbox"
            [checked]="draft().appearance.useContrastScrollbars"
            (change)="onBool('useContrastScrollbars', $event)"
          />
          <span>{{ i18n.t('settings.appearance.contrastScrollbars') }}</span>
        </label>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('red-green vision deficiency cvd')"
        >
          <input
            type="checkbox"
            [checked]="draft().appearance.colorVisionDeficiency"
            (change)="onBool('colorVisionDeficiency', $event)"
          />
          <span>{{ i18n.t('settings.appearance.cvd') }}</span>
        </label>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="
            matches('screen reader optimized mode voiceover nvda accessibility')
          "
        >
          <label class="dc-label" for="dc-set-sr-mode">
            {{ i18n.t('settings.appearance.srMode') }}
          </label>
          <select
            id="dc-set-sr-mode"
            class="dc-select dc-select-sm"
            [value]="draft().appearance.screenReaderMode"
            (change)="onScreenReaderModeChange($event)"
          >
            <option value="off" [selected]="draft().appearance.screenReaderMode === 'off'">
              {{ i18n.t('settings.appearance.srOff') }}
            </option>
            <option value="auto" [selected]="draft().appearance.screenReaderMode === 'auto'">
              {{ i18n.t('settings.appearance.srAuto') }}
            </option>
            <option value="on" [selected]="draft().appearance.screenReaderMode === 'on'">
              {{ i18n.t('settings.appearance.srOn') }}
            </option>
          </select>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">{{ i18n.t('settings.appearance.uiOptions') }}</h2>
        <div class="dc-two-col">
          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('compact mode')">
            <input
              type="checkbox"
              [checked]="draft().appearance.compactMode"
              (change)="onBool('compactMode', $event)"
            />
            <span>{{ i18n.t('settings.appearance.compactMode') }}</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('drag and drop alt')">
            <input
              type="checkbox"
              [checked]="draft().appearance.dragDropWithAltOnly"
              (change)="onBool('dragDropWithAltOnly', $event)"
            />
            <span>{{ i18n.t('settings.appearance.dragDropAlt') }}</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('full path header')">
            <input
              type="checkbox"
              [checked]="draft().appearance.fullPathInWindowHeader"
              (change)="onBool('fullPathInWindowHeader', $event)"
            />
            <span>{{ i18n.t('settings.appearance.fullPathHeader') }}</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('smooth scrolling')">
            <input
              type="checkbox"
              [checked]="draft().appearance.smoothScrolling"
              (change)="onBool('smoothScrolling', $event)"
            />
            <span>{{ i18n.t('settings.appearance.smoothScrolling') }}</span>
          </label>

          <label
            class="dc-checkbox-label"
            [class.dc-search-hit]="matches('project colors toolbar')"
          >
            <input
              type="checkbox"
              [checked]="draft().appearance.useProjectColorsInMainToolbar"
              (change)="onBool('useProjectColorsInMainToolbar', $event)"
            />
            <span>{{ i18n.t('settings.appearance.projectColorsToolbar') }}</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('display icons menu')">
            <input
              type="checkbox"
              [checked]="draft().appearance.displayIconsInMenus"
              (change)="onBool('displayIconsInMenus', $event)"
            />
            <span>{{ i18n.t('settings.appearance.iconsInMenus') }}</span>
          </label>

          @if (draft().appearance.useProjectColorsInMainToolbar) {
            <div class="dc-row-inline">
              <label class="dc-label-inline" for="dc-project-accent">
                {{ i18n.t('settings.appearance.projectAccent') }}
              </label>
              <input
                id="dc-project-accent"
                type="color"
                class="dc-color-input"
                [value]="draft().appearance.projectAccentColor ?? '#2563eb'"
                (input)="onProjectAccentChange($event)"
              />
              @if (draft().appearance.projectAccentColor) {
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  (click)="store.patchAppearance({ projectAccentColor: null })"
                >
                  {{ i18n.t('settings.appearance.defaultBtn') }}
                </button>
              }
            </div>
          }
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">{{ i18n.t('settings.appearance.treeViewsHeading') }}</h2>
        <div class="dc-two-col">
          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('tree indent guides')">
            <input
              type="checkbox"
              [checked]="draft().appearance.treeIndentGuides"
              (change)="onBool('treeIndentGuides', $event)"
            />
            <span>{{ i18n.t('settings.appearance.showIndentGuides') }}</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('smaller indents tree')">
            <input
              type="checkbox"
              [checked]="draft().appearance.treeSmallerIndents"
              (change)="onBool('treeSmallerIndents', $event)"
            />
            <span>{{ i18n.t('settings.appearance.smallerIndents') }}</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('show tool window bars')">
            <input
              type="checkbox"
              [checked]="draft().appearance.showToolWindowBars"
              (change)="onBool('showToolWindowBars', $event)"
            />
            <span>{{ i18n.t('settings.appearance.showToolWindowBars') }}</span>
          </label>

          <label
            class="dc-checkbox-label"
            [class.dc-search-hit]="matches('show tool window names')"
          >
            <input
              type="checkbox"
              [checked]="draft().appearance.showToolWindowNames"
              (change)="onBool('showToolWindowNames', $event)"
            />
            <span>{{ i18n.t('settings.appearance.showToolWindowNames') }}</span>
          </label>
        </div>
      </div>
    </div>
  `,
  imports: [UserThemesManagerComponent],
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsAppearancePageComponent {
  readonly searchQuery = input<string>('');
  readonly openOnboardingRequested = output<void>();
  readonly openThemeStudioRequested = output<void>();
  readonly store = inject(SettingsStoreService);
  readonly i18n = inject(I18nService);
  private readonly themeService = inject(ThemeService);

  readonly draft = this.store.draft;
  readonly zoomOptions = UI_ZOOM_OPTIONS;
  readonly uiFontOptions = UI_FONT_OPTIONS;
  readonly iconThemes = BUILTIN_ICON_THEMES;

  readonly allThemes = computed(() => this.themeService.themes());
  readonly userThemes = computed(() => this.allThemes().filter((t) => t.user));
  readonly lightThemes = computed(() =>
    this.allThemes().filter((t) => !t.user && t.mode === 'light'),
  );
  readonly darkThemes = computed(() =>
    this.allThemes().filter((t) => !t.user && t.mode === 'dark'),
  );

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onLanguageChange(event: Event): void {
    const pref = (event.target as HTMLSelectElement).value as LocalePreference;
    this.store.patchAppearance({ locale: pref });
    void this.i18n.previewLocale(pref);
  }

  onIdeThemeChange(event: Event): void {
    this.store.patchAppearance({
      ideThemeId: (event.target as HTMLSelectElement).value,
      syncWithOs: false,
    });
  }

  onEditorSchemeChange(event: Event): void {
    this.store.patchAppearance({
      editorSchemeId: (event.target as HTMLSelectElement).value,
      linkEditorToIdeTheme: false,
    });
  }

  onIconThemeChange(event: Event): void {
    this.store.patchAppearance({
      iconThemeId: (event.target as HTMLSelectElement).value as DcIconThemeId,
    });
  }

  onStripeStyleChange(event: Event): void {
    this.store.patchAppearance({
      toolWindowStripeStyle: (event.target as HTMLSelectElement).value as DcToolWindowStripeStyle,
    });
  }

  onUiZoomChange(event: Event): void {
    this.store.patchAppearance({ uiZoom: Number((event.target as HTMLSelectElement).value) });
  }

  onToggleCustomUiFont(event: Event): void {
    const enabled = (event.target as HTMLInputElement).checked;
    this.store.patchAppearance({ customUiFont: enabled ? 'Inter' : null });
  }

  onCustomUiFontChange(event: Event): void {
    this.store.patchAppearance({ customUiFont: (event.target as HTMLSelectElement).value });
  }

  onFontSizeInput(event: Event): void {
    const value = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(value)) {
      this.store.patchAppearance({ customUiFontSize: value });
    }
  }

  onProjectAccentChange(event: Event): void {
    this.store.patchAppearance({ projectAccentColor: (event.target as HTMLInputElement).value });
  }

  onScreenReaderModeChange(event: Event): void {
    const mode = (event.target as HTMLSelectElement).value as ScreenReaderModePreference;
    this.store.patchAppearance({
      screenReaderMode: mode,
      supportScreenReaders: mode === 'on',
    });
  }

  onBool(
    key:
      | 'syncWithOs'
      | 'linkEditorToIdeTheme'
      | 'differentToolWindowBackground'
      | 'useContrastScrollbars'
      | 'colorVisionDeficiency'
      | 'compactMode'
      | 'dragDropWithAltOnly'
      | 'fullPathInWindowHeader'
      | 'smoothScrolling'
      | 'useProjectColorsInMainToolbar'
      | 'displayIconsInMenus'
      | 'treeIndentGuides'
      | 'treeSmallerIndents'
      | 'showToolWindowBars'
      | 'showToolWindowNames',
    event: Event,
  ): void {
    this.store.patchAppearance({ [key]: (event.target as HTMLInputElement).checked });
  }
}
