import { Component, ElementRef, inject, signal, viewChild } from '@angular/core';
import {
  ACTION_CATEGORIES,
  ActionCatalogService,
  ActionCategory,
  ActionDefinition,
} from '../actions/action-catalog.service';
import { KeyboardDispatcherService } from '../actions/keyboard-dispatcher.service';
import { DcIconComponent } from '../icons/icon.component';
import { DcIconName, isValidIconName } from '../icons/icon-registry';
import { I18nService } from '../i18n/i18n.service';
import { isPointerEventInside, onGlobalPointerDown } from '../runtime/global-pointer-down';

function resolveActionIcon(action: ActionDefinition): DcIconName | null {
  if (action.icon && isValidIconName(action.icon)) {
    return action.icon;
  }
  const id = action.id;
  if (id.includes('save')) return 'save';
  if (id.includes('open') || id.includes('folder')) return 'folder-open';
  if (id.includes('new')) return 'file-plus';
  if (id.includes('reload') || id.includes('refresh')) return 'refresh';
  if (id.includes('undo')) return 'undo';
  if (id.includes('redo')) return 'redo';
  if (id.includes('cut')) return 'cut';
  if (id.includes('copy')) return 'copy';
  if (id.includes('paste')) return 'paste';
  if (id.includes('find') || id.includes('search')) return 'search';
  if (id.includes('replace')) return 'replace';
  if (id.includes('bookmark')) return 'bookmark';
  if (id.includes('comment') || id.includes('reformat') || id.includes('code')) return 'code';
  if (id.includes('ai') || id.includes('generate')) return 'sparkles';
  if (id.includes('git.commit')) return 'git-commit';
  if (id.includes('git.branch') || id.includes('worktree')) return 'git-branch';
  if (id.includes('git.merge') || id.includes('rebase')) return 'git-merge';
  if (id.includes('git.stash')) return 'stash';
  if (id.includes('git')) return 'git-branch';
  if (id.includes('run')) return 'play';
  if (id.includes('debug')) return 'debug';
  if (id.includes('terminal')) return 'terminal';
  if (id.includes('settings')) return 'settings';
  if (id.includes('split')) return 'split-horizontal';
  if (id.includes('history')) return 'history';
  return null;
}

@Component({
  selector: 'dc-menu-bar',
  imports: [DcIconComponent],
  host: {
    '(window:keydown.escape)': 'onEscape()',
  },
  template: `
    <nav
      #menubarEl
      class="dc-menubar"
      role="menubar"
      [attr.aria-label]="i18n.t('menubar.ariaLabel')"
      (pointerdown)="$event.stopPropagation()"
    >
      @for (category of categories; track category; let catIdx = $index) {
        <div class="dc-menubar-slot" role="none">
          <button
            type="button"
            role="menuitem"
            class="dc-menubar-trigger"
            aria-haspopup="menu"
            [attr.data-menubar-index]="catIdx"
            [attr.tabindex]="activeCategoryIndex() === catIdx ? 0 : -1"
            [class.open]="openCategory() === category"
            [attr.aria-expanded]="openCategory() === category"
            (click)="toggleCategory(category, catIdx, $event)"
            (mouseenter)="hoverCategory(category, catIdx, $event)"
            (keydown)="onTriggerKeydown($event, category, catIdx)"
          >
            {{ i18n.categoryLabel(category) }}
          </button>

          @if (openCategory() === category) {
            <div
              class="dc-menubar-dropdown"
              [class.align-right]="alignRight()"
              role="menu"
              [attr.aria-label]="
                i18n.t('menubar.submenuAriaLabel', { category: i18n.categoryLabel(category) })
              "
              (keydown)="onMenuKeydown($event, catIdx)"
            >
              @for (
                action of catalog.getByCategory(category);
                track action.id;
                let itemIdx = $index
              ) {
                @if (action.separatorBefore) {
                  <div class="dc-menubar-sep" role="separator"></div>
                }
                <button
                  type="button"
                  role="menuitem"
                  class="dc-menubar-item"
                  [attr.data-menu-item-index]="itemIdx"
                  [disabled]="!catalog.isEnabled(action.id)"
                  (click)="triggerAction(action)"
                >
                  <span class="dc-menubar-item-label">
                    @if (iconFor(action); as iconName) {
                      <span class="dc-menu-icon" aria-hidden="true">
                        <dc-icon [name]="iconName" [size]="13" tone="muted" />
                      </span>
                    }
                    <span>{{ i18n.actionTitle(action.id, action.title) }}</span>
                  </span>
                  @if (dispatcher.getShortcutForAction(action.id); as shortcut) {
                    <kbd class="dc-menubar-shortcut">{{ shortcut }}</kbd>
                  }
                </button>
              }
            </div>
          }
        </div>
      }
    </nav>
  `,
  styles: `
    :host {
      display: block;
      flex: 0 0 auto;
    }

    .dc-menubar {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 2px 8px 0;
      height: 26px;
      background: var(--dc-bg-canvas);
      font-size: 12px;
      max-width: 100%;
      min-inline-size: 0;
    }

    .dc-menubar-slot {
      position: relative;
      flex: 0 0 auto;
    }

    .dc-menubar-trigger {
      padding: 3px 7px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      white-space: nowrap;
      cursor: pointer;
    }

    .dc-menubar-trigger:hover,
    .dc-menubar-trigger.open {
      background: var(--dc-bg-control);
    }

    .dc-menubar-trigger:focus-visible,
    .dc-menubar-item:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: -2px;
    }

    .dc-menubar-dropdown {
      position: absolute;
      top: calc(100% + 4px);
      left: 0;
      z-index: 1100;
      min-width: 260px;
      max-width: min(380px, calc(100vw / var(--dc-ui-zoom, 1) - 16px));
      max-height: min(calc(72vh / var(--dc-ui-zoom, 1)), calc(100vh / var(--dc-ui-zoom, 1) - 48px));
      overflow-y: auto;
      padding: 4px;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow-popover);
      display: flex;
      flex-direction: column;
      gap: 1px;
    }

    .dc-menubar-dropdown.align-right {
      left: auto;
      right: 0;
    }

    .dc-menubar-sep {
      height: 1px;
      margin: 4px 6px;
      background: var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-menubar-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 16px;
      width: 100%;
      padding: 6px 10px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      text-align: left;
      cursor: pointer;
    }

    .dc-menubar-item:hover:not(:disabled),
    .dc-menubar-item:focus-visible:not(:disabled) {
      background: var(--dc-bg-selected);
    }

    .dc-menubar-item:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-menubar-item-label {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      min-inline-size: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-menu-icon {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 14px;
      flex-shrink: 0;
    }

    .dc-menubar-shortcut {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }
  `,
})
export class MenuBarComponent {
  readonly catalog = inject(ActionCatalogService);
  readonly dispatcher = inject(KeyboardDispatcherService);
  readonly i18n = inject(I18nService);
  readonly categories = ACTION_CATEGORIES;
  readonly openCategory = signal<ActionCategory | null>(null);
  readonly activeCategoryIndex = signal<number>(0);
  readonly alignRight = signal<boolean>(false);

  private readonly menubarRef = viewChild<ElementRef<HTMLElement>>('menubarEl');

  constructor() {
    onGlobalPointerDown((event) => {
      if (!isPointerEventInside(event, this.menubarRef()?.nativeElement)) {
        this.closeMenu();
      }
    });
  }

  iconFor(action: ActionDefinition): DcIconName | null {
    return resolveActionIcon(action);
  }

  toggleCategory(category: ActionCategory, index: number, event?: Event): void {
    this.activeCategoryIndex.set(index);
    const triggerEl = event?.currentTarget as HTMLElement | null;
    if (this.openCategory() === category) {
      this.openCategory.set(null);
      return;
    }
    this.openCategoryAt(category, index, triggerEl, false);
  }

  hoverCategory(category: ActionCategory, index: number, event?: Event): void {
    if (this.openCategory() !== null && this.openCategory() !== category) {
      this.activeCategoryIndex.set(index);
      this.openCategoryAt(category, index, event?.currentTarget as HTMLElement | null, false);
    }
  }

  onTriggerKeydown(event: KeyboardEvent, category: ActionCategory, index: number): void {
    const count = this.categories.length;
    switch (event.key) {
      case 'ArrowRight': {
        event.preventDefault();
        const nextIdx = (index + 1) % count;
        this.moveToTrigger(nextIdx, this.openCategory() !== null);
        break;
      }
      case 'ArrowLeft': {
        event.preventDefault();
        const prevIdx = (index - 1 + count) % count;
        this.moveToTrigger(prevIdx, this.openCategory() !== null);
        break;
      }
      case 'ArrowDown':
      case 'Enter':
      case ' ': {
        event.preventDefault();
        this.openCategoryAt(category, index, event.currentTarget as HTMLElement | null, true);
        break;
      }
      case 'ArrowUp':
      case 'End': {
        event.preventDefault();
        this.openCategoryAt(
          category,
          index,
          event.currentTarget as HTMLElement | null,
          true,
          'last',
        );
        break;
      }
      case 'Home': {
        event.preventDefault();
        if (this.openCategory() === category) {
          this.focusDropdownItem('first');
        } else {
          this.moveToTrigger(0, false);
        }
        break;
      }
      case 'Tab': {
        this.closeMenu();
        break;
      }
      default:
        break;
    }
  }

  onMenuKeydown(event: KeyboardEvent, categoryIndex: number): void {
    const count = this.categories.length;
    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault();
        this.moveDropdownFocus(1);
        break;
      case 'ArrowUp':
        event.preventDefault();
        this.moveDropdownFocus(-1);
        break;
      case 'Home':
        event.preventDefault();
        this.focusDropdownItem('first');
        break;
      case 'End':
        event.preventDefault();
        this.focusDropdownItem('last');
        break;
      case 'ArrowRight':
        event.preventDefault();
        this.moveToTrigger((categoryIndex + 1) % count, true);
        break;
      case 'ArrowLeft':
        event.preventDefault();
        this.moveToTrigger((categoryIndex - 1 + count) % count, true);
        break;
      case 'Escape':
        event.preventDefault();
        event.stopPropagation();
        this.openCategory.set(null);
        this.focusTrigger(categoryIndex);
        break;
      case 'Tab':
        this.closeMenu();
        break;
      default:
        break;
    }
  }

  onEscape(): void {
    if (this.openCategory() !== null) {
      const idx = this.activeCategoryIndex();
      this.openCategory.set(null);
      this.focusTrigger(idx);
    }
  }

  triggerAction(action: ActionDefinition): void {
    this.openCategory.set(null);
    this.catalog.execute(action.id);
  }

  closeMenu(): void {
    if (this.openCategory() !== null) {
      this.openCategory.set(null);
    }
  }

  private openCategoryAt(
    category: ActionCategory,
    index: number,
    triggerEl: HTMLElement | null,
    focusItem: boolean,
    position: 'first' | 'last' = 'first',
  ): void {
    this.activeCategoryIndex.set(index);
    this.updateAlignRight(triggerEl ?? this.triggerAt(index));
    this.openCategory.set(category);
    if (focusItem) {
      queueMicrotask(() => this.focusDropdownItem(position));
    }
  }

  private moveToTrigger(nextIndex: number, keepOpen: boolean): void {
    this.activeCategoryIndex.set(nextIndex);
    const nextCategory = this.categories[nextIndex];
    const trigger = this.triggerAt(nextIndex);
    if (keepOpen && nextCategory) {
      this.updateAlignRight(trigger);
      this.openCategory.set(nextCategory);
      queueMicrotask(() => this.focusDropdownItem('first'));
    } else {
      this.openCategory.set(null);
      trigger?.focus();
    }
  }

  private updateAlignRight(triggerEl: HTMLElement | null): void {
    if (!triggerEl || typeof window === 'undefined') {
      this.alignRight.set(false);
      return;
    }
    const rect = triggerEl.getBoundingClientRect();
    const viewportW = window.innerWidth || 1280;
    const rawZoom =
      typeof document !== 'undefined'
        ? parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--dc-ui-zoom'))
        : 1;
    const zoomFactor = Number.isFinite(rawZoom) && rawZoom > 0 ? rawZoom : 1;
    this.alignRight.set(
      shouldAlignMenuDropdownRight(rect.left, rect.right, viewportW, zoomFactor, 300),
    );
  }

  private triggerAt(index: number): HTMLButtonElement | null {
    return (
      this.menubarRef()?.nativeElement.querySelector<HTMLButtonElement>(
        `[data-menubar-index="${index}"]`,
      ) ?? null
    );
  }

  private focusTrigger(index: number): void {
    this.triggerAt(index)?.focus();
  }

  private enabledDropdownItems(): HTMLButtonElement[] {
    const root = this.menubarRef()?.nativeElement;
    if (!root) {
      return [];
    }
    return Array.from(
      root.querySelectorAll<HTMLButtonElement>(
        '.dc-menubar-dropdown .dc-menubar-item:not(:disabled)',
      ),
    );
  }

  private focusDropdownItem(which: 'first' | 'last'): void {
    const items = this.enabledDropdownItems();
    if (items.length === 0) {
      return;
    }
    const target = which === 'first' ? items[0] : items[items.length - 1];
    target?.focus();
    if (target && typeof target.scrollIntoView === 'function') {
      target.scrollIntoView({ block: 'nearest' });
    }
  }

  private moveDropdownFocus(delta: 1 | -1): void {
    const items = this.enabledDropdownItems();
    if (items.length === 0) {
      return;
    }
    const active = typeof document !== 'undefined' ? document.activeElement : null;
    const currentIdx = items.indexOf(active as HTMLButtonElement);
    const nextIdx =
      currentIdx < 0
        ? delta > 0
          ? 0
          : items.length - 1
        : (currentIdx + delta + items.length) % items.length;
    const target = items[nextIdx];
    target?.focus();
    if (target && typeof target.scrollIntoView === 'function') {
      target.scrollIntoView({ block: 'nearest' });
    }
  }
}

export function shouldAlignMenuDropdownRight(
  triggerRectLeft: number,
  triggerRectRight: number,
  viewportWidth: number,
  zoomFactor = 1,
  estimatedMenuWidth = 300,
): boolean {
  const safeZoom = Number.isFinite(zoomFactor) && zoomFactor > 0 ? zoomFactor : 1;
  const visualMenuWidth = estimatedMenuWidth * safeZoom;
  return (
    triggerRectLeft + visualMenuWidth > viewportWidth - 8 && triggerRectRight >= visualMenuWidth
  );
}
