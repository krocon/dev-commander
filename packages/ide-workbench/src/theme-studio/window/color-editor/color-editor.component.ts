import { Component, computed, inject, linkedSignal } from '@angular/core';
import {
  DcIconComponent,
  I18nService,
  Rgba,
  THEME_TOKENS,
  formatColor,
  linkOf,
  refsOf,
  resolveColor,
} from '@dev-commander/ui-kit';
import { StudioLabels } from '../../shared/studio-labels';
import { DcSwatchComponent } from '../../shared/swatch.component';
import { EditorColor, editorColor, fromHsv, Hsv, hsvToRgb } from '../../shared/color-math';
import { followers } from '../../shared/studio-logic';
import { StudioStore } from '../studio.store';
import { ColorFieldsComponent } from './color-fields.component';
import { ContrastRowsComponent } from './contrast-rows.component';
import { SameColorComponent } from './same-color.component';
import { Move } from './slider';
import { StripSliderComponent } from './strip-slider.component';
import { Sv, SvAreaComponent } from './sv-area.component';
import { UsedColorsComponent } from './used-colors.component';

const BLACK: Rgba = { r: 0, g: 0, b: 0, a: 1 };
const HUES = `linear-gradient(to right, ${[0, 60, 120, 180, 240, 300, 360]
  .map((h) => `hsl(${h} 100% 50%)`)
  .join()})`;

/**
 * The chosen color: area, sliders and numbers, before and now, what it
 * follows, the colors of the theme, contrast. Every move shows in the main window.
 */
@Component({
  selector: 'dc-color-editor',
  imports: [
    DcIconComponent,
    SameColorComponent,
    SvAreaComponent,
    StripSliderComponent,
    ColorFieldsComponent,
    UsedColorsComponent,
    ContrastRowsComponent,
    DcSwatchComponent,
  ],
  templateUrl: './color-editor.component.html',
  styleUrl: './color-editor.component.css',
  host: { role: 'region', '[attr.aria-label]': 'i18n.t("themeStudio.editor")' },
})
export class ColorEditorComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);
  protected readonly hues = HUES;

  protected readonly token = computed(() => {
    const token = this.store.editing();
    return token !== null && THEME_TOKENS.some(({ name }) => name === token) ? token : null;
  });
  protected readonly names = computed(() => this.nameOf(this.token() ?? ''));
  private readonly tokens = computed(() => this.store.draft().tokens);
  private readonly stored = computed(() => resolveColor(this.token() ?? '', this.tokens()));

  /** The color, finer than it is stored - so that sliders neither jump nor forget the hue. */
  protected readonly color = linkedSignal<{ token: string | null; c: Rgba | null }, EditorColor>({
    source: () => ({ token: this.token(), c: this.stored() }),
    computation: ({ token, c }, previous) =>
      editorColor(c ?? BLACK, previous?.source.token === token ? previous.value : undefined),
  });
  protected readonly now = computed(() => formatColor(hsvToRgb(this.color().hsv, this.color().a)));
  protected readonly opaque = computed(() => {
    const { r, g, b } = hsvToRgb(this.color().hsv);
    return `linear-gradient(to right, rgb(${r} ${g} ${b} / 0), rgb(${r} ${g} ${b})), var(--studio-squares)`;
  });

  /** The color at the start of the session. */
  protected readonly before = computed(() => {
    const c = resolveColor(this.token() ?? '', this.store.start()?.tokens ?? {});
    return c && formatColor(c);
  });
  private readonly members = computed(() => this.store.members(this.token() ?? ''));
  protected readonly isBefore = computed(() =>
    this.members().every((n) => this.store.start()?.tokens[n] === this.tokens()[n]),
  );
  protected readonly changed = computed(() => this.store.changed().includes(this.token() ?? ''));
  protected readonly canReset = computed(() =>
    this.members().some((n) => this.store.changed().includes(n)),
  );

  /**
   * What it follows, or followed at the start: the row must not go away with the link -
   * everything below would move up while the area is being dragged.
   */
  protected readonly link = computed(() => {
    const token = this.token() ?? '';
    const now = sourceOf(this.tokens()[token]);
    const source = now ?? sourceOf(this.store.start()?.tokens[token]);
    if (!source) {
      return null;
    }
    const name = this.labels.full(source.token);
    const key = !now
      ? 'themeStudio.unlinkedFrom'
      : source.mixed
        ? 'themeStudio.mixedFrom'
        : 'themeStudio.follows';
    return {
      source: source.token,
      linked: now !== null,
      text: this.i18n.t(key, { name }),
    };
  });
  protected readonly following = computed(() =>
    this.token() ? followers(this.token()!, this.tokens()) : [],
  );
  protected readonly followingNames = computed(() =>
    this.following()
      .map((token) => this.labels.full(token))
      .join('\n'),
  );

  /** The text in the field is no color; forgotten with the next one. */
  protected readonly invalid = linkedSignal<string | null, boolean>({
    source: () => `${this.token()} ${this.now()}`,
    computation: () => false,
  });

  private nameOf(token: string): { readonly label: string; readonly group: string } {
    return { label: this.labels.label(token), group: this.labels.groupOf(token) };
  }

  protected moveArea({ value, step }: Move<Sv>): void {
    this.setHsv(value, step);
  }

  protected moveHue({ value, step }: Move<number>): void {
    this.setHsv({ h: value }, step);
  }

  private setHsv(part: Partial<Hsv>, step: 'live' | 'commit'): void {
    const { hsv, a } = this.color();
    // moving an invisible color would show nothing
    this.set(fromHsv({ ...hsv, ...part }, a === 0 ? 1 : a, this.color()), step);
  }

  protected moveOpacity({ value, step }: Move<number>): void {
    this.set({ ...this.color(), a: Math.round(value) / 100 }, step);
  }

  protected moveTo({ value, step }: Move<EditorColor>): void {
    this.set(value, step);
  }

  private set(next: EditorColor, step: 'live' | 'commit'): void {
    const token = this.token();
    if (!token) {
      return;
    }
    this.color.set(next);
    this.store.setColor(token, formatColor(hsvToRgb(next.hsv, next.a)), step);
  }

  protected use(value: string): void {
    this.store.setColor(this.token()!, value, 'commit');
  }

  protected switchLink(linked: boolean): void {
    const token = this.token()!;
    const value = linked ? this.now() : this.store.start()?.tokens[token];
    if (value !== undefined) {
      this.store.setColor(token, value, 'commit', true);
    }
  }
}

/** What a value takes its color from, as it is or mixed with another one. */
function sourceOf(value: string | undefined): { token: string; mixed: boolean } | null {
  const token = refsOf(value ?? '')[0];
  return token ? { token, mixed: linkOf(value) === null } : null;
}
