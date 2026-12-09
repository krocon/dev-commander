import { COLOR_SCHEME_CATEGORIES, COLOR_SCHEME_TOKENS } from '../settings-catalog.models';
import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { ThemeService } from '@dev-commander/ui-kit';
import {
  ColorSchemeCategoryId,
  ColorTokenDescriptor,
  ColorTokenStyleOverride,
} from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import {
  resolveHexColorForInput,
  resolveThemeAwareTokenStyle,
  resolveTokenStyleToHex,
} from './settings-color-preview.helper';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

interface PreviewStripe {
  readonly tokenId: string;
  readonly label: string;
  readonly topPercent: number;
  readonly color: string;
}

const PREVIEW_STRIPE_POSITIONS: Readonly<Record<string, number>> = {
  'general.todo': 8,
  'general.searchResult': 36,
  'general.identifierUnderCaret': 42,
  'general.error': 66,
  'general.warning': 73,
  'general.weakWarning': 79,
  'general.unknownSymbol': 92,
};

@Component({
  selector: 'dc-settings-color-scheme-page',
  template: `
    <div class="dc-page">
      <div class="dc-scheme-bar">
        <label class="dc-label-inline" for="dc-color-scheme-select">Scheme:</label>
        <select
          id="dc-color-scheme-select"
          class="dc-select"
          [value]="activeSchemeSelectValue()"
          (change)="onSelectColorScheme($event)"
        >
          @if (customSchemeNames().length > 0) {
            <optgroup label="Custom Schemes">
              @for (name of customSchemeNames(); track name) {
                <option [value]="name" [selected]="name === activeSchemeSelectValue()">
                  {{ name }}
                </option>
              }
            </optgroup>
          }
          <optgroup label="Built-in Schemes">
            @for (theme of allThemes(); track theme.id) {
              <option [value]="theme.id" [selected]="theme.id === activeSchemeSelectValue()">
                {{ theme.name }}
              </option>
            }
          </optgroup>
        </select>

        <button
          type="button"
          class="dc-btn-subtle dc-btn-compact"
          (click)="openSchemeAction('duplicate')"
        >
          Duplicate
        </button>
        <button
          type="button"
          class="dc-btn-subtle dc-btn-compact"
          (click)="openSchemeAction('rename')"
        >
          Rename
        </button>
        <button
          type="button"
          class="dc-btn-subtle dc-btn-compact"
          (click)="store.resetActiveColorScheme()"
        >
          Reset
        </button>
        <button
          type="button"
          class="dc-btn-subtle dc-btn-compact"
          (click)="exportSchemeRequested.emit()"
        >
          Export Scheme
        </button>
        <label class="dc-checkbox-label">
          <input
            type="checkbox"
            [checked]="draft().appearance.linkEditorToIdeTheme"
            (change)="onToggleLinkIdeTheme($event)"
          />
          <span>Sync IDE UI theme</span>
        </label>
        <button type="button" class="dc-link-btn" (click)="navigateAppearance.emit()">
          Change IDE Theme...
        </button>
      </div>

      @if (schemeActionMode(); as actionMode) {
        <div class="dc-scheme-action-row">
          <label class="dc-label-inline" for="dc-scheme-name-input">
            {{ actionMode === 'duplicate' ? 'Duplicate as:' : 'Rename to:' }}
          </label>
          <input
            #schemeNameField
            id="dc-scheme-name-input"
            type="text"
            class="dc-input"
            [value]="schemeNameInput()"
            (input)="schemeNameInput.set(inputVal($event))"
            (keydown.enter)="confirmSchemeAction()"
            (keydown.escape)="cancelSchemeAction($event)"
          />
          <button
            type="button"
            class="dc-btn-primary dc-btn-compact"
            (click)="confirmSchemeAction()"
          >
            Save
          </button>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            (click)="schemeActionMode.set(null)"
          >
            Cancel
          </button>
        </div>
      }

      <div class="dc-category-strip" role="tablist" aria-label="Color scheme categories">
        @for (cat of colorSchemeCategories; track cat.id) {
          <button
            type="button"
            role="tab"
            class="dc-cat-pill"
            [class.active]="activeCategory() === cat.id"
            [attr.aria-selected]="activeCategory() === cat.id"
            (click)="selectCategory(cat.id)"
          >
            {{ cat.label }}
          </button>
        }
      </div>

      <div class="dc-token-editor-grid">
        <div class="dc-token-list" role="listbox" aria-label="Tokens in selected category">
          @for (token of tokensInActiveCategory(); track token.id) {
            <button
              type="button"
              role="option"
              class="dc-token-item"
              [class.selected]="selectedTokenId() === token.id"
              [attr.aria-selected]="selectedTokenId() === token.id"
              (click)="selectedTokenId.set(token.id)"
            >
              <span>{{ token.label }}</span>
              <span
                class="dc-token-swatch"
                [style.backgroundColor]="
                  getTokenStyle(token.id).foreground ??
                  getTokenStyle(token.id).background ??
                  'transparent'
                "
              ></span>
            </button>
          }
        </div>

        @if (selectedToken(); as token) {
          <div class="dc-token-inspector" aria-label="Token style properties">
            <div class="dc-inspector-head">
              <div>
                <strong>{{ token.label }}</strong>
                <span class="dc-inspector-meta">{{ token.group }} - {{ token.id }}</span>
              </div>
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                (click)="store.resetColorTokenOverride(token.id)"
              >
                Reset Token
              </button>
            </div>

            <div class="dc-inspector-row">
              <label class="dc-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="selectedTokenStyle().foreground !== null"
                  (change)="toggleTokenColor('foreground', $event)"
                />
                <span>Foreground</span>
              </label>
              <input
                type="color"
                aria-label="Token foreground color"
                class="dc-color-input"
                [disabled]="selectedTokenStyle().foreground === null"
                [value]="selectedForegroundHex()"
                (input)="onTokenColorChange('foreground', $event)"
              />
              <span
                class="dc-swatch-chip"
                [class.dc-swatch-empty]="selectedTokenStyle().foreground === null"
                [style.backgroundColor]="selectedTokenStyle().foreground ?? 'transparent'"
              ></span>
              <span class="dc-mono-val">{{
                selectedTokenHexStyle().foreground ?? 'Inherited'
              }}</span>
            </div>

            <div class="dc-inspector-row">
              <label class="dc-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="selectedTokenStyle().background !== null"
                  (change)="toggleTokenColor('background', $event)"
                />
                <span>Background</span>
              </label>
              <input
                type="color"
                aria-label="Token background color"
                class="dc-color-input"
                [disabled]="selectedTokenStyle().background === null"
                [value]="selectedBackgroundHex()"
                (input)="onTokenColorChange('background', $event)"
              />
              <span
                class="dc-swatch-chip"
                [class.dc-swatch-empty]="selectedTokenStyle().background === null"
                [style.backgroundColor]="selectedTokenStyle().background ?? 'transparent'"
              ></span>
              <span class="dc-mono-val">{{ selectedTokenHexStyle().background ?? 'None' }}</span>
            </div>

            <div class="dc-inspector-row">
              <label class="dc-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="selectedTokenStyle().errorStripe !== null"
                  (change)="toggleTokenColor('errorStripe', $event)"
                />
                <span>Error Stripe</span>
              </label>
              <input
                type="color"
                aria-label="Token scrollbar error stripe color"
                class="dc-color-input"
                [disabled]="selectedTokenStyle().errorStripe === null"
                [value]="selectedErrorStripeHex()"
                (input)="onTokenColorChange('errorStripe', $event)"
              />
              <span
                class="dc-swatch-chip"
                [class.dc-swatch-empty]="selectedTokenStyle().errorStripe === null"
                [style.backgroundColor]="selectedTokenStyle().errorStripe ?? 'transparent'"
              ></span>
              <span class="dc-mono-val">{{ selectedTokenHexStyle().errorStripe ?? 'None' }}</span>
            </div>

            <div class="dc-style-flags">
              <label class="dc-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="selectedTokenStyle().bold"
                  (change)="onTokenFlagChange('bold', $event)"
                />
                <span>Bold</span>
              </label>
              <label class="dc-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="selectedTokenStyle().italic"
                  (change)="onTokenFlagChange('italic', $event)"
                />
                <span>Italic</span>
              </label>
              <label class="dc-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="selectedTokenStyle().underwaved"
                  (change)="onTokenFlagChange('underwaved', $event)"
                />
                <span>Underwaved</span>
              </label>
            </div>
          </div>
        }
      </div>

      <div class="dc-live-preview-shell" aria-label="Interactive color scheme preview">
        <div class="dc-preview-caption">
          <span>Interactive Live Code Preview (click any token to inspect/edit)</span>
          <span class="dc-mono-val">{{ activePreviewSchemeLabel() }}</span>
        </div>

        <div class="dc-preview-code-frame">
          <div class="dc-preview-lines">
            <div class="dc-code-line">
              <span class="dc-line-num">1</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'general.todo'"
                [style.color]="getTokenStyle('general.todo').foreground"
                [style.backgroundColor]="getTokenStyle('general.todo').background"
                [style.fontWeight]="getTokenStyle('general.todo').bold ? '700' : 'normal'"
                [style.fontStyle]="getTokenStyle('general.todo').italic ? 'italic' : 'normal'"
                (click)="pickToken('general.todo')"
              >
                //TODO: Visit Dev Commander resources
              </button>
            </div>
            <div class="dc-code-line">
              <span class="dc-line-num">2</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'lang.keyword'"
                [style.color]="getTokenStyle('lang.keyword').foreground"
                [style.backgroundColor]="getTokenStyle('lang.keyword').background"
                [style.fontWeight]="getTokenStyle('lang.keyword').bold ? '700' : 'normal'"
                (click)="pickToken('lang.keyword')"
              >
                export const
              </button>
              <span>&nbsp;</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'lang.function'"
                [style.color]="getTokenStyle('lang.function').foreground"
                (click)="pickToken('lang.function')"
              >
                computeFrame
              </button>
              <span>&nbsp;=&nbsp;(</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'lang.number'"
                [style.color]="getTokenStyle('lang.number').foreground"
                (click)="pickToken('lang.number')"
              >
                42
              </button>
              <span>,&nbsp;</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'lang.string'"
                [style.color]="getTokenStyle('lang.string').foreground"
                (click)="pickToken('lang.string')"
              >
                "Dev Commander"
              </button>
              <span>);&nbsp;</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'lang.comment'"
                [style.color]="getTokenStyle('lang.comment').foreground"
                [style.fontStyle]="getTokenStyle('lang.comment').italic ? 'italic' : 'normal'"
                (click)="pickToken('lang.comment')"
              >
                // Frame slice
              </button>
            </div>
            <div class="dc-code-line">
              <span class="dc-line-num">3</span>
              <span>Search:&nbsp;</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'general.searchResult'"
                [style.color]="getTokenStyle('general.searchResult').foreground"
                [style.backgroundColor]="getTokenStyle('general.searchResult').background"
                (click)="pickToken('general.searchResult')"
              >
                text
              </button>
              <span>&nbsp;|&nbsp;</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'general.error'"
                [class.dc-token-wave]="getTokenStyle('general.error').underwaved"
                [style.color]="getTokenStyle('general.error').foreground"
                (click)="pickToken('general.error')"
              >
                Error
              </button>
              <span>&nbsp;|&nbsp;</span>
              <button
                type="button"
                class="dc-code-token"
                [class.token-selected]="selectedTokenId() === 'general.warning'"
                [class.dc-token-wave]="getTokenStyle('general.warning').underwaved"
                [style.color]="getTokenStyle('general.warning').foreground"
                [style.backgroundColor]="getTokenStyle('general.warning').background"
                (click)="pickToken('general.warning')"
              >
                Warning
              </button>
            </div>
          </div>

          <div class="dc-stripe-rail" aria-label="Scrollbar indicator stripes">
            @for (stripe of previewStripes(); track stripe.tokenId) {
              <button
                type="button"
                class="dc-stripe-mark"
                [attr.aria-label]="'Inspect ' + stripe.label + ' stripe'"
                [title]="stripe.label"
                [style.top.%]="stripe.topPercent"
                [style.backgroundColor]="stripe.color"
                (click)="pickToken(stripe.tokenId)"
              ></button>
            }
          </div>
        </div>
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-scheme-bar,
      .dc-scheme-action-row {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
      }

      .dc-link-btn {
        border: none;
        background: transparent;
        color: var(--dc-accent);
        font: inherit;
        cursor: pointer;
        text-decoration: underline;
        padding: 2px 4px;
      }

      .dc-category-strip {
        display: flex;
        flex-wrap: wrap;
        gap: 4px;
      }

      .dc-cat-pill {
        padding: 4px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-size: 11px;
        cursor: pointer;
      }

      .dc-cat-pill.active {
        border-color: var(--dc-accent);
        background: var(--dc-bg-selected);
        font-weight: 600;
      }

      .dc-token-editor-grid {
        display: grid;
        grid-template-columns: minmax(170px, 220px) minmax(0, 1fr);
        gap: 10px;
      }

      .dc-token-list {
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding: 4px 4px 12px 4px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
      }

      .dc-token-item {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-shrink: 0;
        gap: 6px;
        padding: 5px 8px;
        border: none;
        border-radius: var(--dc-radius-sm);
        background: transparent;
        color: var(--dc-text);
        font: inherit;
        font-size: 12px;
        text-align: left;
        cursor: pointer;
      }

      .dc-token-item.selected {
        background: var(--dc-bg-selected);
        font-weight: 600;
      }

      .dc-token-swatch,
      .dc-swatch-chip {
        width: 14px;
        height: 14px;
        border-radius: 3px;
        border: 1px solid var(--dc-border);
        flex-shrink: 0;
      }

      .dc-swatch-empty {
        background: var(--dc-bg-surface);
        border-style: dashed;
      }

      .dc-color-input:disabled {
        opacity: 0.35;
        filter: grayscale(1);
        cursor: not-allowed;
      }

      .dc-token-inspector {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface-alt);
      }

      .dc-inspector-head,
      .dc-inspector-row {
        display: flex;
        align-items: center;
        gap: 8px;
      }

      .dc-inspector-head {
        justify-content: space-between;
      }

      .dc-inspector-meta,
      .dc-mono-val {
        font-family: var(--dc-font-mono);
        font-size: 11px;
        color: var(--dc-text-muted);
      }

      .dc-inspector-meta {
        display: block;
      }

      .dc-style-flags {
        display: flex;
        align-items: center;
        gap: 14px;
      }

      .dc-live-preview-shell {
        display: flex;
        flex-direction: column;
        gap: 6px;
      }

      .dc-preview-caption {
        display: flex;
        justify-content: space-between;
        font-size: 11px;
        color: var(--dc-text-muted);
      }

      .dc-preview-code-frame {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 14px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--ed-bg);
        color: var(--ed-text);
        font-family: var(--dc-font-mono);
        font-size: 12px;
        overflow: hidden;
      }

      .dc-preview-lines {
        display: flex;
        flex-direction: column;
        padding: 6px 8px;
        gap: 3px;
        overflow-x: auto;
      }

      .dc-code-line {
        display: flex;
        align-items: center;
        white-space: nowrap;
        line-height: 1.5;
      }

      .dc-line-num {
        width: 24px;
        text-align: right;
        padding-right: 10px;
        color: var(--ed-gutter-fg);
      }

      .dc-code-token {
        border: 1px solid transparent;
        border-radius: 3px;
        padding: 0 3px;
        background: transparent;
        color: inherit;
        font: inherit;
        cursor: pointer;
      }

      .dc-code-token.token-selected {
        border-color: var(--dc-accent);
        box-shadow: var(--dc-focus-ring);
      }

      .dc-token-wave {
        text-decoration-line: underline;
        text-decoration-style: wavy;
      }

      .dc-stripe-rail {
        position: relative;
        background: var(--ed-gutter-bg);
        border-left: 1px solid var(--dc-border-subtle);
      }

      .dc-stripe-mark {
        position: absolute;
        left: 2px;
        right: 2px;
        height: 5px;
        padding: 0;
        border: none;
        border-radius: 1px;
        cursor: pointer;
      }
    `,
  ],
})
export class SettingsColorSchemePageComponent {
  readonly activeCategory = model<ColorSchemeCategoryId>('general');
  readonly selectedTokenId = model<string>('general.todo');
  readonly exportSchemeRequested = output<void>();
  readonly navigateAppearance = output<void>();

  readonly store = inject(SettingsStoreService);
  private readonly themeService = inject(ThemeService);

  readonly draft = this.store.draft;
  readonly colorSchemeCategories = COLOR_SCHEME_CATEGORIES;
  readonly schemeActionMode = signal<'duplicate' | 'rename' | null>(null);
  readonly schemeNameInput = signal<string>('');
  private readonly schemeNameFieldRef = viewChild<ElementRef<HTMLInputElement>>('schemeNameField');

  constructor() {
    effect(() => {
      if (this.schemeActionMode()) {
        queueMicrotask(() => {
          const el = this.schemeNameFieldRef()?.nativeElement;
          if (el) {
            el.focus();
            el.select();
          }
        });
      }
    });
  }

  readonly allThemes = computed(() => this.themeService.themes());
  readonly customSchemeNames = computed(() =>
    Object.keys(this.draft().colorSchemeOverrides.customSchemes).sort(),
  );
  readonly activeSchemeSelectValue = computed(() => {
    const cs = this.draft().colorSchemeOverrides;
    return cs.customSchemes[cs.activeSchemeName] ? cs.activeSchemeName : cs.baseSchemeId;
  });
  readonly activePreviewSchemeLabel = computed(() => {
    const cs = this.draft().colorSchemeOverrides;
    if (cs.customSchemes[cs.activeSchemeName]) {
      return cs.activeSchemeName;
    }
    const id = this.draft().appearance.editorSchemeId;
    return this.allThemes().find((t) => t.id === id)?.name ?? cs.activeSchemeName;
  });
  readonly tokensInActiveCategory = computed<readonly ColorTokenDescriptor[]>(() =>
    COLOR_SCHEME_TOKENS.filter((t) => t.category === this.activeCategory()),
  );
  readonly selectedToken = computed<ColorTokenDescriptor | undefined>(() => {
    const id = this.selectedTokenId();
    return (
      COLOR_SCHEME_TOKENS.find((t) => t.id === id) ??
      this.tokensInActiveCategory()[0] ??
      COLOR_SCHEME_TOKENS[0]
    );
  });
  readonly selectedTokenStyle = computed<ColorTokenStyleOverride>(() => {
    void this.draft().appearance.ideThemeId;
    void this.draft().appearance.editorSchemeId;
    const token = this.selectedToken();
    return token ? this.getTokenStyle(token.id) : this.getTokenStyle('');
  });
  readonly selectedTokenHexStyle = computed<ColorTokenStyleOverride>(() => {
    void this.draft().appearance.ideThemeId;
    void this.draft().appearance.editorSchemeId;
    const token = this.selectedToken();
    return token
      ? resolveTokenStyleToHex(token.id, this.draft().colorSchemeOverrides.tokenOverrides)
      : this.selectedTokenStyle();
  });
  readonly selectedForegroundHex = computed<string>(() => {
    const style = this.selectedTokenHexStyle();
    return resolveHexColorForInput(style.foreground, 'var(--dc-bg-surface)');
  });
  readonly selectedBackgroundHex = computed<string>(() => {
    const style = this.selectedTokenHexStyle();
    return resolveHexColorForInput(style.background, 'var(--dc-bg-surface)');
  });
  readonly selectedErrorStripeHex = computed<string>(() => {
    const style = this.selectedTokenHexStyle();
    return resolveHexColorForInput(style.errorStripe, 'var(--dc-bg-surface)');
  });
  readonly previewStripes = computed<readonly PreviewStripe[]>(() => {
    const stripes: PreviewStripe[] = [];
    for (const [tokenId, topPercent] of Object.entries(PREVIEW_STRIPE_POSITIONS)) {
      const style = this.getTokenStyle(tokenId);
      if (style.errorStripe) {
        const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
        stripes.push({
          tokenId,
          label: token?.label ?? tokenId,
          topPercent,
          color: style.errorStripe,
        });
      }
    }
    return stripes;
  });

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  getTokenStyle(tokenId: string): ColorTokenStyleOverride {
    void this.draft().appearance.ideThemeId;
    void this.draft().appearance.editorSchemeId;
    return resolveThemeAwareTokenStyle(tokenId, this.draft().colorSchemeOverrides.tokenOverrides);
  }

  onSelectColorScheme(event: Event): void {
    this.store.selectColorScheme((event.target as HTMLSelectElement).value);
  }

  onToggleLinkIdeTheme(event: Event): void {
    const linked = (event.target as HTMLInputElement).checked;
    this.store.patchAppearance({
      linkEditorToIdeTheme: linked,
      ...(linked
        ? {
            syncWithOs: false,
            ideThemeId: this.draft().appearance.editorSchemeId,
          }
        : {}),
    });
  }

  openSchemeAction(mode: 'duplicate' | 'rename'): void {
    this.schemeActionMode.set(mode);
    const current = this.draft().colorSchemeOverrides.activeSchemeName;
    this.schemeNameInput.set(mode === 'duplicate' ? `${current} Copy` : current);
  }

  cancelSchemeAction(event: Event): void {
    event.preventDefault();
    event.stopPropagation();
    this.schemeActionMode.set(null);
  }

  confirmSchemeAction(): void {
    const mode = this.schemeActionMode();
    const name = this.schemeNameInput().trim();
    if (!mode || !name) {
      return;
    }
    if (mode === 'duplicate') {
      this.store.duplicateColorScheme(name);
    } else {
      this.store.renameColorScheme(name);
    }
    this.schemeActionMode.set(null);
  }

  selectCategory(category: ColorSchemeCategoryId): void {
    this.activeCategory.set(category);
    const first = COLOR_SCHEME_TOKENS.find((t) => t.category === category);
    if (first) {
      this.selectedTokenId.set(first.id);
    }
  }

  pickToken(tokenId: string): void {
    const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
    if (token) {
      this.activeCategory.set(token.category);
      this.selectedTokenId.set(token.id);
    }
  }

  toggleTokenColor(channel: 'foreground' | 'background' | 'errorStripe', event: Event): void {
    const token = this.selectedToken();
    if (!token) return;
    const enabled = (event.target as HTMLInputElement).checked;
    const current = this.selectedTokenStyle();
    const fallback = resolveHexColorForInput(
      channel === 'foreground'
        ? 'var(--ed-text)'
        : channel === 'background'
          ? 'var(--dc-bg-selected)'
          : 'var(--dc-danger)',
      token.defaults[channel],
    );
    this.store.setColorTokenOverride(token.id, {
      ...current,
      [channel]: enabled ? resolveHexColorForInput(token.defaults[channel], fallback) : null,
    });
  }

  onTokenColorChange(channel: 'foreground' | 'background' | 'errorStripe', event: Event): void {
    const token = this.selectedToken();
    if (!token) return;
    this.store.setColorTokenOverride(token.id, {
      ...this.selectedTokenStyle(),
      [channel]: (event.target as HTMLInputElement).value,
    });
  }

  onTokenFlagChange(flag: 'bold' | 'italic' | 'underwaved', event: Event): void {
    const token = this.selectedToken();
    if (!token) return;
    this.store.setColorTokenOverride(token.id, {
      ...this.selectedTokenStyle(),
      [flag]: (event.target as HTMLInputElement).checked,
    });
  }
}
