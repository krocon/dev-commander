import {
  afterNextRender,
  Component,
  computed,
  ElementRef,
  inject,
  Injector,
  linkedSignal,
  output,
  signal,
  untracked,
} from '@angular/core';
import { I18nService, TooltipDirective } from '@dev-commander/ui-kit';
import { StudioLabels } from '../../shared/studio-labels';
import { DcSwatchComponent } from '../../shared/swatch.component';
import { usedColors } from '../../shared/studio-logic';
import { StudioStore } from '../studio.store';

/** Two rows of the window's first width, together with the button for the rest. */
const FIRST = 25;
const NAMED = 3;

/** The colors the theme has already, the most used first; one tab stop, arrow keys. */
@Component({
  selector: 'dc-used-colors',
  imports: [DcSwatchComponent, TooltipDirective],
  template: `
    <h3 id="studio-used">{{ i18n.t('themeStudio.usedColors') }}</h3>
    <div role="group" aria-labelledby="studio-used" (keydown)="move($any($event))">
      @for (c of colors(); track c.value; let i = $index) {
        <button
          type="button"
          [attr.aria-label]="c.value + ', ' + c.usedBy"
          [attr.data-color]="c.value"
          [dcTooltip]="c.value + ' - ' + c.usedBy"
          [tabIndex]="i === stop() ? 0 : -1"
          (focus)="focused.set(i)"
          (click)="chosen.emit(c.value)"
        >
          <dc-swatch [color]="c.value" />
        </button>
      }
      @if (rest() > 0) {
        <button
          type="button"
          class="more"
          [attr.aria-label]="i18n.t('themeStudio.showAllColors')"
          [dcTooltip]="i18n.t('themeStudio.showAllColors')"
          [tabIndex]="stop() === colors().length ? 0 : -1"
          (focus)="focused.set(colors().length)"
          (click)="showAll()"
        >
          +{{ rest() }}
        </button>
      }
    </div>
  `,
  styles: `
    h3 {
      margin: 0 0 4px;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 400;
    }
    div {
      display: grid;
      grid-template-columns: repeat(auto-fill, 24px);
      gap: 3px;
    }
    button {
      display: block;
      width: 24px;
      height: 24px;
      padding: 0;
      background: none;
      border: 0;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }
    .more {
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 11px;
      font-variant-numeric: tabular-nums;
    }
    dc-swatch {
      width: 100%;
      height: 100%;
    }
    button:hover {
      outline: 1px solid var(--dc-text);
      outline-offset: 1px;
    }
    button:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }
  `,
})
export class UsedColorsComponent {
  readonly chosen = output<string>();
  private readonly store = inject(StudioStore);
  private readonly injector = inject(Injector);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  protected readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);
  protected readonly focused = signal(0);

  /** Counted when a color is chosen: the order must not change under the mouse. */
  private readonly used = linkedSignal({
    source: () => ({ token: this.store.editing(), base: this.store.base() }),
    computation: () => untracked(() => usedColors(this.store.draft().tokens)),
  });
  private readonly all = signal(false);
  protected readonly rest = computed(() =>
    this.all() ? 0 : Math.max(0, this.used().length - FIRST),
  );

  protected readonly colors = computed(() =>
    this.used()
      .slice(0, this.all() ? undefined : FIRST)
      .map((c) => ({
        value: c.value,
        usedBy: this.i18n.t('themeStudio.usedBy', { names: this.namesOf(c.tokens) }),
      })),
  );
  private namesOf(tokens: readonly string[]): string {
    const names = tokens.slice(0, NAMED).map((token) => this.labels.full(token));
    const more = tokens.length - names.length;
    return names.join(', ') + (more > 0 ? ` + ${more}` : '');
  }

  private readonly last = computed(() => this.colors().length - (this.rest() > 0 ? 0 : 1));
  protected readonly stop = computed(() => Math.min(this.focused(), this.last()));

  /** The focus goes to the first color that was hidden. */
  protected showAll(): void {
    this.all.set(true);
    afterNextRender(() => this.buttons()[FIRST]?.focus(), { injector: this.injector });
  }

  private buttons(): NodeListOf<HTMLButtonElement> {
    return this.host.nativeElement.querySelectorAll('button');
  }

  protected move(e: KeyboardEvent): void {
    const last = this.last();
    const i = this.stop();
    const to = {
      ArrowRight: Math.min(i + 1, last),
      ArrowDown: Math.min(i + 1, last),
      ArrowLeft: Math.max(i - 1, 0),
      ArrowUp: Math.max(i - 1, 0),
      Home: 0,
      End: last,
    }[e.key];
    if (to !== undefined && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      this.buttons()[to]?.focus();
    }
  }
}
