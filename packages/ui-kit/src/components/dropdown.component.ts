import { Component, computed, input, model, signal } from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';

export interface DropdownOption {
  readonly value: string;
  readonly label: string;
  readonly detail?: string;
}

let dropdownSeq = 0;

@Component({
  selector: 'dc-dropdown',
  imports: [DcIconComponent],
  host: {
    '(document:pointerdown)': 'onDocumentClick()',
  },
  template: `
    <div class="dc-dropdown" (pointerdown)="$event.stopPropagation()">
      <button
        type="button"
        class="dc-dropdown-trigger"
        role="combobox"
        aria-haspopup="listbox"
        [attr.aria-expanded]="open()"
        [attr.aria-controls]="listboxId"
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
        <div class="dc-dropdown-panel">
          @if (searchable()) {
            <input
              type="search"
              class="dc-dropdown-search"
              [value]="query()"
              placeholder="Filter..."
              aria-label="Filter options"
              (input)="onQueryInput($event)"
              (keydown)="onTriggerKeydown($event)"
            />
          }
          <ul [id]="listboxId" class="dc-dropdown-list" role="listbox">
            @for (opt of filteredOptions(); track opt.value; let idx = $index) {
              <li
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
  readonly listboxId = `dc-listbox-${++dropdownSeq}`;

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

  toggle(): void {
    this.open.update((wasOpen) => !wasOpen);
    if (this.open()) {
      this.query.set('');
      this.highlightedIndex.set(0);
    }
  }

  choose(val: string): void {
    this.value.set(val);
    this.open.set(false);
    this.query.set('');
  }

  onQueryInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement).value);
    this.highlightedIndex.set(0);
  }

  onDocumentClick(): void {
    if (this.open()) {
      this.open.set(false);
    }
  }

  onTriggerKeydown(event: KeyboardEvent): void {
    const list = this.filteredOptions();
    if (event.key === 'Escape') {
      this.open.set(false);
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (!this.open()) {
        this.open.set(true);
      } else if (list.length > 0) {
        this.highlightedIndex.set((this.highlightedIndex() + 1) % list.length);
      }
      return;
    }
    if (event.key === 'ArrowUp' && this.open() && list.length > 0) {
      event.preventDefault();
      this.highlightedIndex.set((this.highlightedIndex() - 1 + list.length) % list.length);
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
}
