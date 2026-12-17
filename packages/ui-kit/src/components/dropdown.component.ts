import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  model,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { isPointerEventInside, onGlobalPointerDown } from '../runtime/global-pointer-down';

export interface DropdownOption {
  readonly value: string;
  readonly label: string;
  readonly detail?: string;
}

let dropdownSeq = 0;
const activeDropdowns = new Set<DropdownComponent>();

@Component({
  selector: 'dc-dropdown',
  imports: [DcIconComponent],
  template: `
    <div class="dc-dropdown" (pointerdown)="$event.stopPropagation()">
      <button
        #triggerBtn
        type="button"
        class="dc-dropdown-trigger"
        role="combobox"
        aria-haspopup="listbox"
        [attr.aria-expanded]="open()"
        [attr.aria-controls]="listboxId"
        [attr.aria-activedescendant]="open() ? activeOptionId() : null"
        [attr.aria-label]="ariaLabel()"
        (click)="toggle()"
        (keydown)="onTriggerKeydown($event)"
      >
        <span class="dc-dropdown-value">{{ selectedLabel() }}</span>
        <span class="dc-dropdown-caret" aria-hidden="true">
          <dc-icon [name]="open() ? 'chevron-up' : 'chevron-down'" [size]="12" tone="muted" />
        </span>
      </button>

      @if (open()) {
        <div
          class="dc-dropdown-panel"
          [class.flip-up]="flipUp()"
          [class.align-right]="alignRight()"
        >
          @if (searchable()) {
            <input
              #searchInput
              type="search"
              class="dc-dropdown-search"
              [value]="query()"
              placeholder="Filter..."
              aria-label="Filter options"
              [attr.aria-controls]="listboxId"
              [attr.aria-activedescendant]="activeOptionId()"
              (input)="onQueryInput($event)"
              (keydown)="onTriggerKeydown($event)"
            />
          }
          <ul #listEl [id]="listboxId" class="dc-dropdown-list" role="listbox">
            @for (opt of filteredOptions(); track opt.value; let idx = $index) {
              <li
                [id]="optionId(idx)"
                role="option"
                class="dc-dropdown-option"
                [class.selected]="opt.value === value()"
                [class.highlighted]="highlightedIndex() === idx"
                [attr.aria-selected]="opt.value === value()"
                (mouseenter)="highlightedIndex.set(idx)"
                (click)="choose(opt.value)"
              >
                <span>{{ opt.label }}</span>
                @if (opt.detail) {
                  <span class="dc-dropdown-detail">{{ opt.detail }}</span>
                }
              </li>
            } @empty {
              <li class="dc-dropdown-empty">No matching options</li>
            }
          </ul>
        </div>
      }
    </div>
  `,
  styles: `
    .dc-dropdown {
      position: relative;
      display: inline-block;
      min-width: 140px;
    }

    .dc-dropdown-trigger {
      width: 100%;
      height: 28px;
      padding: 0 10px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
      cursor: pointer;
    }

    .dc-dropdown-trigger:hover {
      background: var(--dc-bg-hover);
    }

    .dc-dropdown-trigger:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-dropdown-value {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-dropdown-caret {
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-dropdown-panel {
      position: absolute;
      top: calc(100% + 4px);
      left: 0;
      min-width: 100%;
      max-height: 260px;
      z-index: 1000;
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
    }

    .dc-dropdown-panel.flip-up {
      top: auto;
      bottom: calc(100% + 4px);
    }

    .dc-dropdown-panel.align-right {
      left: auto;
      right: 0;
    }

    .dc-dropdown-search {
      border: none;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      padding: 6px 8px;
      font-size: var(--dc-font-size-ui);
    }

    .dc-dropdown-list {
      list-style: none;
      margin: 0;
      padding: 4px;
      overflow-y: auto;
    }

    .dc-dropdown-option {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      color: var(--dc-text);
    }

    .dc-dropdown-option.highlighted {
      background: var(--dc-bg-hover);
    }

    .dc-dropdown-option.selected {
      background: var(--dc-bg-selected);
      font-weight: 600;
    }

    .dc-dropdown-detail {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-dropdown-empty {
      padding: 8px;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class DropdownComponent {
  readonly options = input.required<readonly DropdownOption[]>();
  readonly value = model<string>('');
  readonly placeholder = input<string>('Select...');
  readonly ariaLabel = input<string>('Select option');
  readonly searchable = input<boolean>(false);

  readonly open = signal<boolean>(false);
  readonly query = signal<string>('');
  readonly highlightedIndex = signal<number>(0);
  readonly flipUp = signal<boolean>(false);
  readonly alignRight = signal<boolean>(false);
  readonly listboxId = `dc-listbox-${++dropdownSeq}`;

  private readonly hostRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly triggerRef = viewChild<ElementRef<HTMLButtonElement>>('triggerBtn');
  private readonly searchRef = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly listRef = viewChild<ElementRef<HTMLElement>>('listEl');

  readonly filteredOptions = computed(() => {
    const q = this.query().trim().toLowerCase();
    const list = this.options();
    if (!q) {
      return list;
    }
    return list.filter(
      (opt) =>
        opt.label.toLowerCase().includes(q) || (opt.detail?.toLowerCase().includes(q) ?? false),
    );
  });

  readonly selectedLabel = computed(() => {
    const current = this.options().find((o) => o.value === this.value());
    return current ? current.label : this.placeholder();
  });

  readonly activeOptionId = computed<string | null>(() => {
    const list = this.filteredOptions();
    const idx = this.highlightedIndex();
    if (idx < 0 || idx >= list.length) {
      return null;
    }
    return this.optionId(idx);
  });

  constructor() {
    onGlobalPointerDown((event) => this.onGlobalPointerDown(event));
    const destroyRef = inject(DestroyRef);
    destroyRef.onDestroy(() => {
      activeDropdowns.delete(this);
    });

    effect(() => {
      if (this.open()) {
        for (const other of activeDropdowns) {
          if (other !== this) {
            other.open.set(false);
          }
        }
        activeDropdowns.add(this);
        this.computeFlip();
        if (this.searchable()) {
          queueMicrotask(() => this.searchRef()?.nativeElement.focus());
        }
      } else {
        activeDropdowns.delete(this);
      }
    });
  }

  optionId(index: number): string {
    return `${this.listboxId}-opt-${index}`;
  }

  toggle(): void {
    this.open.update((wasOpen) => !wasOpen);
    if (this.open()) {
      this.query.set('');
      const selectedIdx = this.filteredOptions().findIndex((o) => o.value === this.value());
      this.highlightedIndex.set(selectedIdx >= 0 ? selectedIdx : 0);
    }
  }

  choose(val: string): void {
    this.value.set(val);
    this.open.set(false);
    this.query.set('');
    queueMicrotask(() => this.triggerRef()?.nativeElement.focus());
  }

  onQueryInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement).value);
    this.highlightedIndex.set(0);
  }

  onGlobalPointerDown(event: Event): void {
    if (this.open() && !isPointerEventInside(event, this.hostRef.nativeElement)) {
      this.open.set(false);
    }
  }

  onTriggerKeydown(event: KeyboardEvent): void {
    const list = this.filteredOptions();
    if (event.key === 'Escape' && this.open()) {
      event.preventDefault();
      event.stopPropagation();
      this.open.set(false);
      queueMicrotask(() => this.triggerRef()?.nativeElement.focus());
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (!this.open()) {
        this.open.set(true);
      } else if (list.length > 0) {
        const next = (this.highlightedIndex() + 1) % list.length;
        this.highlightedIndex.set(next);
        this.scrollHighlightedIntoView(next);
      }
      return;
    }
    if (event.key === 'ArrowUp' && this.open() && list.length > 0) {
      event.preventDefault();
      const prev = (this.highlightedIndex() - 1 + list.length) % list.length;
      this.highlightedIndex.set(prev);
      this.scrollHighlightedIntoView(prev);
      return;
    }
    if (event.key === 'Enter' && this.open()) {
      event.preventDefault();
      const target = list[this.highlightedIndex()];
      if (target) {
        this.choose(target.value);
      }
    }
  }

  private computeFlip(): void {
    const trigger = this.triggerRef()?.nativeElement;
    if (!trigger || typeof window === 'undefined') {
      this.flipUp.set(false);
      this.alignRight.set(false);
      return;
    }
    const rect = trigger.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom;
    const spaceAbove = rect.top;
    this.flipUp.set(spaceBelow < 240 && spaceAbove > spaceBelow);
    const panelWidth = Math.max(rect.width, 180);
    this.alignRight.set(rect.left + panelWidth > window.innerWidth - 8 && rect.right >= panelWidth);
  }

  private scrollHighlightedIntoView(index: number): void {
    queueMicrotask(() => {
      const el = this.listRef()?.nativeElement.querySelector<HTMLElement>(
        `#${this.optionId(index)}`,
      );
      if (el && typeof el.scrollIntoView === 'function') {
        el.scrollIntoView({ block: 'nearest' });
      }
    });
  }
}
