import { Component, Injectable, computed, inject, signal } from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { DcIconName, isValidIconName } from '../icons/icon-registry';

export interface ContextMenuItem {
  readonly id: string;
  readonly label: string;
  readonly shortcut?: string;
  readonly icon?: DcIconName | string;
  readonly disabled?: boolean;
  readonly danger?: boolean;
  readonly separatorBefore?: boolean;
  readonly action?: () => void;
}

export interface ContextMenuState {
  readonly open: boolean;
  readonly x: number;
  readonly y: number;
  readonly label: string;
  readonly items: readonly ContextMenuItem[];
}

@Injectable({ providedIn: 'root' })
export class ContextMenuService {
  private readonly state = signal<ContextMenuState>({
    open: false,
    x: 0,
    y: 0,
    label: 'Context Menu',
    items: [],
  });

  readonly menu = computed(() => this.state());

  openAt(x: number, y: number, items: readonly ContextMenuItem[], label = 'Context Menu'): void {
    const maxX = typeof window !== 'undefined' ? Math.max(8, window.innerWidth - 240) : x;
    const maxY = typeof window !== 'undefined' ? Math.max(8, window.innerHeight - 320) : y;
    this.state.set({
      open: true,
      x: Math.min(Math.max(8, x), maxX),
      y: Math.min(Math.max(8, y), maxY),
      label,
      items,
    });
  }

  close(): void {
    this.state.update((prev) => (prev.open ? { ...prev, open: false } : prev));
  }
}

@Component({
  selector: 'dc-context-menu',
  imports: [DcIconComponent],
  host: {
    '(window:keydown)': 'onWindowKeydown($event)',
    '(window:pointerdown)': 'onWindowPointerDown()',
  },
  template: `
    @if (menu().open) {
      <div
        class="dc-context-menu"
        role="menu"
        [attr.aria-label]="menu().label"
        [style.left.px]="menu().x"
        [style.top.px]="menu().y"
        (pointerdown)="$event.stopPropagation()"
      >
        @for (item of menu().items; track item.id; let idx = $index) {
          @if (item.separatorBefore) {
            <div class="dc-menu-sep" role="separator"></div>
          }
          <button
            type="button"
            role="menuitem"
            class="dc-menu-item"
            [class.active]="activeIndex() === idx"
            [class.danger]="item.danger"
            [disabled]="item.disabled"
            (mouseenter)="activeIndex.set(idx)"
            (click)="selectItem(item)"
          >
            <span class="dc-menu-label">
              @if (resolveIcon(item.icon); as iconName) {
                <span class="dc-menu-icon" aria-hidden="true">
                  <dc-icon
                    [name]="iconName"
                    [size]="14"
                    [tone]="item.danger ? 'danger' : 'muted'"
                  />
                </span>
              }
              <span>{{ item.label }}</span>
            </span>
            @if (item.shortcut) {
              <kbd class="dc-menu-shortcut">{{ item.shortcut }}</kbd>
            }
          </button>
        }
      </div>
    }
  `,
  styles: `
    .dc-context-menu {
      position: fixed;
      z-index: 1200;
      min-width: 210px;
      max-width: 320px;
      padding: 4px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-menu-sep {
      height: 1px;
      margin: 4px 6px;
      background: var(--dc-border-subtle);
    }

    .dc-menu-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 14px;
      width: 100%;
      padding: 6px 10px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
      text-align: left;
      cursor: pointer;
    }

    .dc-menu-item:hover:not(:disabled),
    .dc-menu-item.active:not(:disabled) {
      background: var(--dc-bg-selected);
    }

    .dc-menu-item:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-menu-item.danger {
      color: var(--dc-danger);
    }

    .dc-menu-label {
      display: inline-flex;
      align-items: center;
      gap: 8px;
    }

    .dc-menu-icon {
      width: 14px;
      text-align: center;
    }

    .dc-menu-shortcut {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }
  `,
})
export class ContextMenuComponent {
  private readonly service = inject(ContextMenuService);
  readonly menu = this.service.menu;
  readonly activeIndex = signal<number>(0);

  resolveIcon(icon: string | undefined): DcIconName | null {
    if (!icon) {
      return null;
    }
    return isValidIconName(icon) ? icon : null;
  }

  selectItem(item: ContextMenuItem): void {
    if (item.disabled) {
      return;
    }
    this.service.close();
    item.action?.();
  }

  onWindowPointerDown(): void {
    if (this.menu().open) {
      this.service.close();
    }
  }

  onWindowKeydown(event: KeyboardEvent): void {
    const current = this.menu();
    if (!current.open || current.items.length === 0) {
      return;
    }
    const items = current.items;
    switch (event.key) {
      case 'Escape':
        event.preventDefault();
        this.service.close();
        break;
      case 'ArrowDown':
        event.preventDefault();
        this.moveFocus(1);
        break;
      case 'ArrowUp':
        event.preventDefault();
        this.moveFocus(-1);
        break;
      case 'Home':
        event.preventDefault();
        this.activeIndex.set(this.firstEnabledIndex(items));
        break;
      case 'End':
        event.preventDefault();
        this.activeIndex.set(this.lastEnabledIndex(items));
        break;
      case 'Enter': {
        event.preventDefault();
        const item = items[this.activeIndex()];
        if (item && !item.disabled) {
          this.selectItem(item);
        }
        break;
      }
      default:
        break;
    }
  }

  private moveFocus(delta: 1 | -1): void {
    const items = this.menu().items;
    const len = items.length;
    let next = this.activeIndex();
    for (let step = 0; step < len; step++) {
      next = (next + delta + len) % len;
      if (!items[next]?.disabled) {
        this.activeIndex.set(next);
        return;
      }
    }
  }

  private firstEnabledIndex(items: readonly ContextMenuItem[]): number {
    const idx = items.findIndex((item) => !item.disabled);
    return idx >= 0 ? idx : 0;
  }

  private lastEnabledIndex(items: readonly ContextMenuItem[]): number {
    for (let i = items.length - 1; i >= 0; i--) {
      if (!items[i]?.disabled) {
        return i;
      }
    }
    return 0;
  }
}
