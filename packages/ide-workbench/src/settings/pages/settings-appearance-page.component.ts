import { Component, computed, inject, input } from '@angular/core';
import {
  BUILTIN_ICON_THEMES,
  DcIconThemeId,
  DcToolWindowStripeStyle,
  ThemeService,
} from '@dev-commander/ui-kit';
import { ScreenReaderModePreference } from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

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
          [class.dc-search-hit]="matches('theme islands dark light sync with os')"
        >
          <label class="dc-label" for="dc-set-ide-theme">Theme:</label>
          <select
            id="dc-set-ide-theme"
            class="dc-select"
            [value]="draft().appearance.ideThemeId"
            [disabled]="draft().appearance.syncWithOs"
            (change)="onIdeThemeChange($event)"
          >
            <optgroup label="Light Themes">
              @for (theme of lightThemes(); track theme.id) {
                <option [value]="theme.id" [selected]="theme.id === draft().appearance.ideThemeId">
                  {{ theme.name }}
                </option>
              }
            </optgroup>
            <optgroup label="Dark Themes">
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
            <span>Sync with OS</span>
          </label>
        </div>

        <div class="dc-row-inline" [class.dc-search-hit]="matches('editor color scheme link')">
          <label class="dc-label" for="dc-set-editor-scheme">Editor color scheme:</label>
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
            <span>Match IDE theme</span>
          </label>
        </div>

        <div class="dc-row-inline" [class.dc-search-hit]="matches('icon theme icons stripe svg')">
          <label class="dc-label" for="dc-set-icon-theme">Icon theme:</label>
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

          <label class="dc-label-inline" for="dc-set-stripe-style">Tool stripe:</label>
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
              Icons + Labels
            </option>
            <option
              value="iconsOnly"
              [selected]="draft().appearance.toolWindowStripeStyle === 'iconsOnly'"
            >
              Icons only
            </option>
          </select>
        </div>

        <div
          class="dc-field-stack"
          [class.dc-search-hit]="matches('different tool window background')"
        >
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().appearance.differentToolWindowBackground"
              (change)="onBool('differentToolWindowBackground', $event)"
            />
            <span>Different tool window background</span>
          </label>
          <span class="dc-help">
            Use a distinct surface tone for side tool windows compared to the editor.
          </span>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Accessibility</h2>

        <div class="dc-row-inline" [class.dc-search-hit]="matches('zoom accessibility scale')">
          <label class="dc-label" for="dc-set-zoom">Zoom:</label>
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
            <span>Use custom font:</span>
          </label>
          <select
            aria-label="Custom UI font family"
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
          <label class="dc-label-inline" for="dc-set-font-size">Size:</label>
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
          <span>Use contrast scrollbars</span>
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
          <span>Adjust colors for red-green vision deficiency</span>
        </label>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="
            matches('screen reader optimized mode voiceover nvda accessibility')
          "
        >
          <label class="dc-label" for="dc-set-sr-mode">Screen Reader Mode:</label>
          <select
            id="dc-set-sr-mode"
            class="dc-select dc-select-sm"
            [value]="draft().appearance.screenReaderMode"
            (change)="onScreenReaderModeChange($event)"
          >
            <option value="off" [selected]="draft().appearance.screenReaderMode === 'off'">
              Off
            </option>
            <option value="auto" [selected]="draft().appearance.screenReaderMode === 'auto'">
              Auto (OS Accessibility)
            </option>
            <option value="on" [selected]="draft().appearance.screenReaderMode === 'on'">
              Always On
            </option>
          </select>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">UI Options</h2>
        <div class="dc-two-col">
          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('compact mode')">
            <input
              type="checkbox"
              [checked]="draft().appearance.compactMode"
              (change)="onBool('compactMode', $event)"
            />
            <span>Compact mode</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('drag and drop alt')">
            <input
              type="checkbox"
              [checked]="draft().appearance.dragDropWithAltOnly"
              (change)="onBool('dragDropWithAltOnly', $event)"
            />
            <span>Drag-and-drop with Alt pressed only</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('full path header')">
            <input
              type="checkbox"
              [checked]="draft().appearance.fullPathInWindowHeader"
              (change)="onBool('fullPathInWindowHeader', $event)"
            />
            <span>Always show full path in window header</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('smooth scrolling')">
            <input
              type="checkbox"
              [checked]="draft().appearance.smoothScrolling"
              (change)="onBool('smoothScrolling', $event)"
            />
            <span>Smooth scrolling</span>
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
            <span>Use project colors in main toolbar</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('display icons menu')">
            <input
              type="checkbox"
              [checked]="draft().appearance.displayIconsInMenus"
              (change)="onBool('displayIconsInMenus', $event)"
            />
            <span>Display icons in menu items</span>
          </label>

          @if (draft().appearance.useProjectColorsInMainToolbar) {
            <div class="dc-row-inline">
              <label class="dc-label-inline" for="dc-project-accent">Project accent:</label>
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
                  Default
                </button>
              }
            </div>
          }
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Tree Views &amp; Tool Windows</h2>
        <div class="dc-two-col">
          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('tree indent guides')">
            <input
              type="checkbox"
              [checked]="draft().appearance.treeIndentGuides"
              (change)="onBool('treeIndentGuides', $event)"
            />
            <span>Show indent guides</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('smaller indents tree')">
            <input
              type="checkbox"
              [checked]="draft().appearance.treeSmallerIndents"
              (change)="onBool('treeSmallerIndents', $event)"
            />
            <span>Use smaller indents</span>
          </label>

          <label class="dc-checkbox-label" [class.dc-search-hit]="matches('show tool window bars')">
            <input
              type="checkbox"
              [checked]="draft().appearance.showToolWindowBars"
              (change)="onBool('showToolWindowBars', $event)"
            />
            <span>Show tool window bars</span>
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
            <span>Show tool window names</span>
          </label>
        </div>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsAppearancePageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  private readonly themeService = inject(ThemeService);

  readonly draft = this.store.draft;
  readonly zoomOptions = UI_ZOOM_OPTIONS;
  readonly uiFontOptions = UI_FONT_OPTIONS;
  readonly iconThemes = BUILTIN_ICON_THEMES;

  readonly allThemes = computed(() => this.themeService.themes());
  readonly lightThemes = computed(() =>
    this.themeService.themes().filter((t) => t.mode === 'light'),
  );
  readonly darkThemes = computed(() => this.themeService.themes().filter((t) => t.mode === 'dark'));

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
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
