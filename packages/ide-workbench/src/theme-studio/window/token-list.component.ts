import { Component, computed, effect, ElementRef, inject, signal, viewChild } from '@angular/core';
import {
  DcIconComponent,
  I18nService,
  ThemeTokenGroup,
  formatColor,
  parseColor,
  refsOf,
} from '@dev-commander/ui-kit';
import { StudioLabels } from '../shared/studio-labels';
import { DcSwatchComponent } from '../shared/swatch.component';
import { ListFilter, problemTokens, tokenRows } from '../shared/studio-logic';
import { StudioStore } from './studio.store';

/**
 * All colors of the theme by group, with search and filters - the way to everything the
 * pointer cannot reach. One tab stop: the arrow keys walk through rows and headings.
 */
@Component({
  selector: 'dc-token-list',
  imports: [DcIconComponent, DcSwatchComponent],
  template: `
    <div class="bar">
      <input
        #search
        type="search"
        spellcheck="false"
        autocomplete="off"
        [placeholder]="i18n.t('themeStudio.search')"
        [attr.aria-label]="i18n.t('themeStudio.search')"
        [value]="query()"
        (input)="query.set($any($event.target).value)"
        (keydown.arrowdown)="enter($event)"
      />
      <div class="filters" role="group" [attr.aria-label]="i18n.t('themeStudio.filter')">
        @for (f of filters(); track f.id) {
          <button
            type="button"
            [attr.data-filter]="f.id"
            [attr.aria-pressed]="store.filter() === f.id"
            (click)="store.filter.set(f.id)"
          >
            {{ f.label }}
          </button>
        }
      </div>
    </div>
    <div class="rows">
      @for (g of groups(); track g.group) {
        <button
          type="button"
          class="group"
          [attr.aria-expanded]="isOpen(g.group)"
          [tabIndex]="tab('group:' + g.group)"
          [attr.data-key]="'group:' + g.group"
          (focus)="focused.set('group:' + g.group)"
          (click)="toggle(g.group)"
        >
          <dc-icon [name]="isOpen(g.group) ? 'chevron-down' : 'chevron-right'" [size]="14" />
          {{ g.label }}
          <span class="count">{{ g.rows.length }}</span>
        </button>
        @if (isOpen(g.group)) {
          @for (r of g.rows; track r.token) {
            <button
              type="button"
              class="token"
              [class.current]="r.token === store.editing()"
              [attr.aria-current]="r.token === store.editing() ? 'true' : null"
              [tabIndex]="tab(r.token)"
              [attr.data-key]="r.token"
              (focus)="focused.set(r.token)"
              (click)="store.edit(r.token)"
            >
              <dc-swatch [color]="r.css" />
              <span class="label">{{ r.label }}</span>
              @if (r.warn) {
                <dc-icon name="warning" [size]="14" class="warn" />
                <span class="dc-sr-only">{{ i18n.t('themeStudio.lowContrast') }}</span>
              }
              @if (r.changed) {
                <i class="dot" aria-hidden="true"></i>
                <span class="dc-sr-only">{{ i18n.t('themeStudio.changed') }}</span>
              }
              <span class="value" [class.follows]="r.follows">{{ r.shown }}</span>
            </button>
          }
        }
      } @empty {
        <p class="none">{{ i18n.t('themeStudio.noMatches') }}</p>
      }
    </div>
  `,
  styleUrl: './token-list.component.css',
  host: {
    role: 'region',
    '[attr.aria-label]': 'i18n.t("themeStudio.allColors")',
    '(keydown)': 'move($event)',
  },
})
export class TokenListComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly labels = inject(StudioLabels);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly search = viewChild.required<ElementRef<HTMLInputElement>>('search');

  protected readonly query = signal('');
  private readonly shut = signal<ReadonlySet<ThemeTokenGroup>>(new Set());
  /** Key of the row that holds the tab stop. */
  protected readonly focused = signal('');

  protected readonly groups = computed(() => {
    const base = this.store.base();
    if (!base) {
      return [];
    }
    return tokenRows(
      this.store.draft().tokens,
      base.tokens,
      this.labels,
      this.query(),
      this.store.filter(),
    ).map((g) => ({
      ...g,
      rows: g.rows.map((r) => ({
        ...r,
        css: r.hex && formatColor({ ...parseColor(r.hex)!, a: r.alpha }),
        follows: refsOf(r.value).length > 0,
        shown: (r.hex ?? r.value) + (r.alpha < 1 ? ` ${Math.round(r.alpha * 100)}%` : ''),
      })),
    }));
  });

  protected readonly filters = computed<readonly { id: ListFilter; label: string }[]>(() => [
    { id: 'all', label: this.i18n.t('themeStudio.filterAll') },
    {
      id: 'changed',
      label: this.i18n.t('themeStudio.filterChanged', { count: this.store.changed().length }),
    },
    {
      id: 'contrast',
      label: this.i18n.t('themeStudio.filterContrast', {
        count: problemTokens(this.store.draft().tokens).size,
      }),
    },
  ]);

  /** The rows on screen in their order. */
  private readonly keys = computed(() =>
    this.groups().flatMap((g) => [
      `group:${g.group}`,
      ...(this.isOpen(g.group) ? g.rows.map((r) => r.token) : []),
    ]),
  );

  constructor() {
    // "3 contrast problems" in the tools: bring the list into view
    effect(() => {
      if (this.store.problemsRequest() > 0) {
        this.host.nativeElement.scrollIntoView?.({ block: 'end' });
      }
    });
    effect(() => {
      if (this.store.searchRequest() > 0) {
        this.search().nativeElement.focus();
        this.search().nativeElement.select();
      }
    });
  }

  /** While searching or filtering every group is open. */
  protected isOpen(group: ThemeTokenGroup): boolean {
    return this.query() !== '' || this.store.filter() !== 'all' || !this.shut().has(group);
  }

  protected toggle(group: ThemeTokenGroup): void {
    this.shut.update((s) => {
      const next = new Set(s);
      if (!next.delete(group)) {
        next.add(group);
      }
      return next;
    });
  }

  protected tab(key: string): 0 | -1 {
    const keys = this.keys();
    const stop = keys.includes(this.focused()) ? this.focused() : keys[0];
    return key === stop ? 0 : -1;
  }

  /** Down in the search field goes to the first color. */
  protected enter(e: Event): void {
    e.preventDefault();
    this.focusKey(this.keys().find((k) => !k.startsWith('group:')));
  }

  protected move(e: KeyboardEvent): void {
    if (!(e.target as Element).closest('.rows')) {
      return; // Home/End belong to the text of the search field
    }
    const keys = this.keys();
    const i = keys.indexOf(this.focused());
    const to = {
      ArrowDown: Math.min(i + 1, keys.length - 1),
      ArrowUp: Math.max(i - 1, 0),
      Home: 0,
      End: keys.length - 1,
    }[e.key];
    if (to !== undefined && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      this.focusKey(keys[to]);
    }
  }

  private focusKey(key: string | undefined): void {
    if (key) {
      this.host.nativeElement.querySelector<HTMLElement>(`[data-key="${key}"]`)?.focus();
    }
  }
}
