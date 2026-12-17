import {
  Component,
  DestroyRef,
  ElementRef,
  Injectable,
  computed,
  effect,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { DcIconName, isValidIconName } from '../icons/icon-registry';
import { isPointerEventInside, onGlobalPointerDown } from '../runtime/global-pointer-down';

export interface ContextMenuItem {
  readonly id: string;
  readonly label: string;
  readonly shortcut?: string;
  readonly icon?: DcIconName | string;
  readonly disabled?: boolean;
  readonly danger?: boolean;
  readonly separatorBefore?: boolean;
  readonly checked?: boolean;
  readonly badge?: string;
  readonly children?: readonly ContextMenuItem[];
  readonly action?: () => void;
}

export interface ContextMenuState {
  readonly open: boolean;
  readonly x: number;
  readonly y: number;
  readonly label: string;
  readonly items: readonly ContextMenuItem[];
}

export interface MenuViewportBounds {
  readonly width: number;
  readonly height: number;
}

export interface MenuPositionResult {
  readonly x: number;
  readonly y: number;
  readonly flippedX: boolean;
  readonly flippedY: boolean;
}

interface MenuPanelLevel {
  readonly level: number;
  readonly parentItemId: string | null;
  readonly label: string;
  readonly items: readonly ContextMenuItem[];
  readonly x: number;
  readonly y: number;
  readonly activeIndex: number;
  readonly openSubmenuItemId: string | null;
}

const DEFAULT_MENU_WIDTH = 280;
const VIEWPORT_MARGIN = 8;
const HOVER_OPEN_DELAY_MS = 110;
const HOVER_CLOSE_DELAY_MS = 180;

function estimateMenuHeight(items: readonly ContextMenuItem[]): number {
  let height = 10;
  for (const item of items) {
    if (item.separatorBefore) {
      height += 9;
    }
    height += 28;
  }
  return Math.max(40, height);
}

function getViewportBounds(): MenuViewportBounds {
  if (typeof window === 'undefined') {
    return { width: 1280, height: 800 };
  }
  return {
    width: Math.max(320, window.innerWidth || 1280),
    height: Math.max(240, window.innerHeight || 800),
  };
}

export function computeContextMenuPosition(
  anchorX: number,
  anchorY: number,
  menuWidth: number,
  menuHeight: number,
  viewport: MenuViewportBounds,
): MenuPositionResult {
  let x = anchorX;
  let y = anchorY;
  let flippedX = false;
  let flippedY = false;

  if (x + menuWidth > viewport.width - VIEWPORT_MARGIN) {
    x = Math.min(anchorX - menuWidth, viewport.width - menuWidth - VIEWPORT_MARGIN);
    flippedX = true;
  }
  if (y + menuHeight > viewport.height - VIEWPORT_MARGIN) {
    y = Math.min(anchorY - menuHeight, viewport.height - menuHeight - VIEWPORT_MARGIN);
    flippedY = true;
  }

  return {
    x: Math.max(VIEWPORT_MARGIN, x),
    y: Math.max(VIEWPORT_MARGIN, y),
    flippedX,
    flippedY,
  };
}

export function computeSubmenuPosition(
  parentRect: {
    readonly left: number;
    readonly right: number;
    readonly top: number;
    readonly bottom: number;
  },
  submenuWidth: number,
  submenuHeight: number,
  viewport: MenuViewportBounds,
): MenuPositionResult {
  let x = parentRect.right - 2;
  let y = parentRect.top - 4;
  let flippedX = false;
  let flippedY = false;

  if (x + submenuWidth > viewport.width - VIEWPORT_MARGIN) {
    x = parentRect.left - submenuWidth + 2;
    flippedX = true;
  }
  if (y + submenuHeight > viewport.height - VIEWPORT_MARGIN) {
    y = Math.min(
      parentRect.bottom - submenuHeight + 4,
      viewport.height - submenuHeight - VIEWPORT_MARGIN,
    );
    flippedY = true;
  }

  return {
    x: Math.max(VIEWPORT_MARGIN, x),
    y: Math.max(VIEWPORT_MARGIN, y),
    flippedX,
    flippedY,
  };
}

function firstEnabledIndex(items: readonly ContextMenuItem[]): number {
  const idx = items.findIndex((item) => !item.disabled);
  return idx >= 0 ? idx : 0;
}

function lastEnabledIndex(items: readonly ContextMenuItem[]): number {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    if (!items[i]?.disabled) {
      return i;
    }
  }
  return 0;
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
    const viewport = getViewportBounds();
    const estHeight = Math.min(estimateMenuHeight(items), viewport.height - VIEWPORT_MARGIN * 2);
    const pos = computeContextMenuPosition(x, y, DEFAULT_MENU_WIDTH, estHeight, viewport);
    this.state.set({
      open: true,
      x: pos.x,
      y: pos.y,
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
  template: `
    <div #popoverHost popover="manual" class="dc-context-menu-popover">
      @if (menu().open) {
        @for (panel of panels(); track panel.level + ':' + (panel.parentItemId ?? 'root')) {
          <div
            class="dc-context-menu"
            [class.dc-submenu]="panel.level > 0"
            role="menu"
            [attr.aria-label]="panel.label"
            [attr.data-level]="panel.level"
            [style.left.px]="panel.x"
            [style.top.px]="panel.y"
            [style.zIndex]="1200 + panel.level * 10"
            (pointerdown)="$event.stopPropagation()"
            (mouseenter)="onPanelMouseEnter(panel.level)"
          >
            @for (item of panel.items; track item.id; let idx = $index) {
              @if (item.separatorBefore) {
                <hr class="dc-menu-sep" />
              }
              <button
                type="button"
                class="dc-menu-item"
                [attr.data-menu-level]="panel.level"
                [attr.data-menu-index]="idx"
                [attr.role]="item.checked !== undefined ? 'menuitemcheckbox' : 'menuitem'"
                [attr.aria-checked]="item.checked !== undefined ? item.checked : null"
                [attr.aria-haspopup]="hasSubmenu(item) ? 'menu' : null"
                [attr.aria-expanded]="hasSubmenu(item) ? panel.openSubmenuItemId === item.id : null"
                [class.active]="panel.activeIndex === idx"
                [class.submenu-open]="panel.openSubmenuItemId === item.id"
                [class.danger]="item.danger"
                [disabled]="item.disabled"
                (mouseenter)="onItemMouseEnter(panel.level, idx, item, $event)"
                (click)="onItemClick(panel.level, idx, item, $event)"
              >
                <span class="dc-menu-label">
                  <span class="dc-menu-icon" aria-hidden="true">
                    @if (item.checked) {
                      <dc-icon name="check" [size]="13" tone="accent" />
                    } @else if (resolveIcon(item.icon); as iconName) {
                      <dc-icon
                        [name]="iconName"
                        [size]="14"
                        [tone]="item.danger ? 'danger' : 'muted'"
                      />
                    }
                  </span>
                  <span class="dc-menu-text">{{ item.label }}</span>
                </span>
                <span class="dc-menu-trailing">
                  @if (item.badge) {
                    <span class="dc-menu-badge">{{ item.badge }}</span>
                  }
                  @if (item.shortcut) {
                    <kbd class="dc-menu-shortcut">{{ item.shortcut }}</kbd>
                  }
                  @if (hasSubmenu(item)) {
                    <span class="dc-menu-arrow" aria-hidden="true">
                      <dc-icon name="chevron-right" [size]="12" tone="muted" />
                    </span>
                  }
                </span>
              </button>
            }
          </div>
        }
      }
    </div>
  `,
  styles: `
    .dc-context-menu-popover {
      position: fixed;
      inset: 0;
      width: 100%;
      height: 100%;
      margin: 0;
      padding: 0;
      border: 0;
      background: transparent;
      pointer-events: none;
      overflow: visible;
    }

    .dc-context-menu-popover:not(:popover-open) {
      display: contents;
    }

    .dc-context-menu {
      position: fixed;
      z-index: 1200;
      pointer-events: auto;
      min-width: 224px;
      max-width: min(420px, calc(100vw - 16px));
      max-height: calc(100vh - 16px);
      overflow-y: auto;
      padding: 4px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      display: flex;
      flex-direction: column;
      gap: 1px;
      box-sizing: border-box;
    }

    .dc-menu-sep {
      border: 0;
      height: 1px;
      margin: 4px 6px;
      background: var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-menu-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 14px;
      width: 100%;
      min-height: 26px;
      padding: 5px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
      font-family: var(--dc-font-ui);
      text-align: left;
      cursor: pointer;
    }

    .dc-menu-item:hover:not(:disabled),
    .dc-menu-item.active:not(:disabled),
    .dc-menu-item.submenu-open:not(:disabled) {
      background: var(--dc-bg-selected);
    }

    .dc-menu-item:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: -2px;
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
      min-width: 0;
      flex: 1;
    }

    .dc-menu-text {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-menu-icon {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 16px;
      height: 16px;
      flex-shrink: 0;
    }

    .dc-menu-trailing {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-shrink: 0;
    }

    .dc-menu-badge {
      padding: 1px 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      font-size: 10px;
      font-weight: 600;
    }

    .dc-menu-shortcut {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-menu-arrow {
      display: inline-flex;
      align-items: center;
    }
  `,
})
export class ContextMenuComponent {
  private readonly service = inject(ContextMenuService);
  private readonly hostRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly destroyRef = inject(DestroyRef);
  private readonly popoverHostRef = viewChild<ElementRef<HTMLElement>>('popoverHost');

  readonly menu = this.service.menu;
  readonly activeIndex = signal<number>(0);
  readonly activeLevel = signal<number>(0);
  readonly panels = signal<readonly MenuPanelLevel[]>([]);

  private openSubmenuTimer: ReturnType<typeof setTimeout> | null = null;
  private closeSubmenuTimer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    const captureKeydown = (event: KeyboardEvent): void => {
      this.onWindowKeydown(event);
    };
    if (typeof window !== 'undefined') {
      window.addEventListener('keydown', captureKeydown, true);
    }
    onGlobalPointerDown((event) => this.onGlobalPointerDown(event));

    effect(() => {
      const current = this.menu();
      const popoverEl = this.popoverHostRef()?.nativeElement as
        (HTMLElement & { showPopover?: () => void; hidePopover?: () => void }) | undefined;
      this.clearHoverTimers();
      if (!current.open) {
        if (popoverEl && typeof popoverEl.hidePopover === 'function') {
          try {
            if (popoverEl.matches(':popover-open')) {
              popoverEl.hidePopover();
            }
          } catch {
            // Ignore popover state errors when detached.
          }
        }
        this.panels.set([]);
        this.activeLevel.set(0);
        this.activeIndex.set(0);
        return;
      }
      if (popoverEl && typeof popoverEl.showPopover === 'function') {
        try {
          if (popoverEl.matches(':popover-open')) {
            // Re-promote above any newly opened top-layer <dialog>.
            popoverEl.hidePopover();
          }
          popoverEl.showPopover();
        } catch {
          // Fallback to fixed z-index overlay if popover API is unsupported/unavailable.
        }
      }
      const firstIdx = firstEnabledIndex(current.items);
      this.activeIndex.set(firstIdx);
      this.activeLevel.set(0);
      this.panels.set([
        {
          level: 0,
          parentItemId: null,
          label: current.label,
          items: current.items,
          x: current.x,
          y: current.y,
          activeIndex: firstIdx,
          openSubmenuItemId: null,
        },
      ]);
      this.scheduleClampAndFocus(0, firstIdx, false);
    });

    this.destroyRef.onDestroy(() => {
      if (typeof window !== 'undefined') {
        window.removeEventListener('keydown', captureKeydown, true);
      }
      this.clearHoverTimers();
    });
  }

  hasSubmenu(item: ContextMenuItem): boolean {
    return item.children !== undefined && item.children.length > 0;
  }

  resolveIcon(icon: string | undefined): DcIconName | null {
    if (!icon) {
      return null;
    }
    return isValidIconName(icon) ? icon : null;
  }

  onPanelMouseEnter(level: number): void {
    this.clearCloseTimer();
    this.activeLevel.set(level);
  }

  onItemMouseEnter(
    level: number,
    itemIndex: number,
    item: ContextMenuItem,
    event: MouseEvent,
  ): void {
    this.activeLevel.set(level);
    this.setLevelActiveIndex(level, itemIndex);

    const anchorEl = event.currentTarget as HTMLElement | null;
    if (this.hasSubmenu(item) && !item.disabled) {
      this.clearHoverTimers();
      const currentPanel = this.panels()[level];
      if (currentPanel?.openSubmenuItemId === item.id) {
        return;
      }
      this.openSubmenuTimer = setTimeout(() => {
        this.openSubmenuTimer = null;
        this.openSubmenuFor(level, itemIndex, item, anchorEl);
      }, HOVER_OPEN_DELAY_MS);
      return;
    }

    this.clearOpenTimer();
    const panel = this.panels()[level];
    if (panel?.openSubmenuItemId) {
      this.clearCloseTimer();
      this.closeSubmenuTimer = setTimeout(() => {
        this.closeSubmenuTimer = null;
        this.closeSubmenusAbove(level);
      }, HOVER_CLOSE_DELAY_MS);
    }
  }

  onItemClick(level: number, itemIndex: number, item: ContextMenuItem, event: MouseEvent): void {
    if (item.disabled) {
      return;
    }
    if (this.hasSubmenu(item)) {
      event.stopPropagation();
      this.clearHoverTimers();
      const anchorEl = event.currentTarget as HTMLElement | null;
      this.openSubmenuFor(level, itemIndex, item, anchorEl);
      this.activeLevel.set(level + 1);
      return;
    }
    this.selectItem(item);
  }

  selectItem(item: ContextMenuItem): void {
    if (item.disabled || this.hasSubmenu(item)) {
      return;
    }
    this.clearHoverTimers();
    this.service.close();
    item.action?.();
  }

  onGlobalPointerDown(event: Event): void {
    if (!this.menu().open || isPointerEventInside(event, null, '.dc-context-menu')) {
      return;
    }
    this.clearHoverTimers();
    this.service.close();
  }

  onWindowKeydown(event: KeyboardEvent): void {
    const current = this.menu();
    const list = this.panels();
    if (!current.open || list.length === 0) {
      return;
    }
    const level = Math.min(this.activeLevel(), list.length - 1);
    const panel = list[level];
    if (!panel || panel.items.length === 0) {
      return;
    }

    switch (event.key) {
      case 'Escape':
        event.preventDefault();
        event.stopPropagation();
        this.clearHoverTimers();
        if (list.length > 1) {
          this.closeSubmenusAbove(list.length - 2);
          this.activeLevel.set(list.length - 2);
        } else {
          this.service.close();
        }
        break;
      case 'ArrowDown':
        event.preventDefault();
        this.clearHoverTimers();
        this.closeSubmenusAbove(level);
        this.moveFocus(level, 1);
        break;
      case 'ArrowUp':
        event.preventDefault();
        this.clearHoverTimers();
        this.closeSubmenusAbove(level);
        this.moveFocus(level, -1);
        break;
      case 'Home':
        event.preventDefault();
        this.clearHoverTimers();
        this.closeSubmenusAbove(level);
        this.setLevelActiveIndex(level, firstEnabledIndex(panel.items), true);
        break;
      case 'End':
        event.preventDefault();
        this.clearHoverTimers();
        this.closeSubmenusAbove(level);
        this.setLevelActiveIndex(level, lastEnabledIndex(panel.items), true);
        break;
      case 'ArrowRight': {
        const item = panel.items[panel.activeIndex];
        if (item && !item.disabled && this.hasSubmenu(item)) {
          event.preventDefault();
          this.clearHoverTimers();
          this.openSubmenuFor(level, panel.activeIndex, item, null);
          this.activeLevel.set(level + 1);
          this.scheduleClampAndFocus(level + 1, firstEnabledIndex(item.children ?? []), true);
        }
        break;
      }
      case 'ArrowLeft':
        if (level > 0) {
          event.preventDefault();
          this.clearHoverTimers();
          this.closeSubmenusAbove(level - 1);
          this.activeLevel.set(level - 1);
          const parentPanel = this.panels()[level - 1];
          if (parentPanel) {
            this.focusMenuItem(level - 1, parentPanel.activeIndex);
          }
        }
        break;
      case 'Enter':
      case ' ': {
        event.preventDefault();
        const item = panel.items[panel.activeIndex];
        if (!item || item.disabled) {
          break;
        }
        if (this.hasSubmenu(item)) {
          this.clearHoverTimers();
          this.openSubmenuFor(level, panel.activeIndex, item, null);
          this.activeLevel.set(level + 1);
        } else {
          this.selectItem(item);
        }
        break;
      }
      default:
        break;
    }
  }

  openSubmenuFor(
    parentLevel: number,
    itemIndex: number,
    item: ContextMenuItem,
    anchorEl: HTMLElement | null,
  ): void {
    const children = item.children;
    if (!children || children.length === 0 || item.disabled) {
      return;
    }
    const existing = this.panels();
    const parent = existing[parentLevel];
    if (!parent) {
      return;
    }

    const viewport = getViewportBounds();
    const subHeight = Math.min(estimateMenuHeight(children), viewport.height - VIEWPORT_MARGIN * 2);
    const rect = anchorEl?.getBoundingClientRect();
    const hasMeasuredRect = rect !== undefined && (rect.width > 0 || rect.height > 0);
    const parentRect = hasMeasuredRect
      ? { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom }
      : {
          left: parent.x,
          right: parent.x + DEFAULT_MENU_WIDTH,
          top: parent.y + 4 + itemIndex * 30,
          bottom: parent.y + 34 + itemIndex * 30,
        };

    const pos = computeSubmenuPosition(parentRect, DEFAULT_MENU_WIDTH, subHeight, viewport);
    const nextPanels: MenuPanelLevel[] = existing
      .slice(0, parentLevel + 1)
      .map((p, idx) =>
        idx === parentLevel ? { ...p, activeIndex: itemIndex, openSubmenuItemId: item.id } : p,
      );
    nextPanels.push({
      level: parentLevel + 1,
      parentItemId: item.id,
      label: item.label,
      items: children,
      x: pos.x,
      y: pos.y,
      activeIndex: firstEnabledIndex(children),
      openSubmenuItemId: null,
    });
    this.panels.set(nextPanels);
    if (parentLevel === 0) {
      this.activeIndex.set(itemIndex);
    }
    this.scheduleClampAndFocus(parentLevel + 1, firstEnabledIndex(children), false);
  }

  private scheduleClampAndFocus(level: number, itemIndex: number, moveDomFocus: boolean): void {
    const run = () => {
      this.clampRenderedPanelToViewport(level);
      if (moveDomFocus) {
        this.focusMenuItem(level, itemIndex);
      }
    };
    if (typeof requestAnimationFrame === 'function') {
      requestAnimationFrame(run);
    } else {
      queueMicrotask(run);
    }
  }

  private clampRenderedPanelToViewport(level: number): void {
    const panelEl = this.hostRef.nativeElement.querySelector<HTMLElement>(
      `.dc-context-menu[data-level="${level}"]`,
    );
    if (!panelEl) {
      return;
    }
    const rect = panelEl.getBoundingClientRect();
    if (rect.width <= 0 && rect.height <= 0) {
      return;
    }
    const viewport = getViewportBounds();
    const maxBottom = viewport.height - VIEWPORT_MARGIN;
    const maxRight = viewport.width - VIEWPORT_MARGIN;
    let nextX = rect.left;
    let nextY = rect.top;
    if (rect.right > maxRight) {
      nextX = Math.max(VIEWPORT_MARGIN, maxRight - rect.width);
    }
    if (rect.bottom > maxBottom) {
      nextY = Math.max(VIEWPORT_MARGIN, maxBottom - rect.height);
    }
    if (Math.abs(nextX - rect.left) > 1 || Math.abs(nextY - rect.top) > 1) {
      this.panels.update((prev) =>
        prev.map((p) =>
          p.level === level ? { ...p, x: Math.round(nextX), y: Math.round(nextY) } : p,
        ),
      );
    }
  }

  private focusMenuItem(level: number, itemIndex: number): void {
    queueMicrotask(() => {
      const btn = this.hostRef.nativeElement.querySelector<HTMLButtonElement>(
        `.dc-menu-item[data-menu-level="${level}"][data-menu-index="${itemIndex}"]`,
      );
      if (btn) {
        btn.focus({ preventScroll: true });
        if (typeof btn.scrollIntoView === 'function') {
          btn.scrollIntoView({ block: 'nearest' });
        }
      }
    });
  }

  private closeSubmenusAbove(level: number): void {
    this.panels.update((prev) => {
      if (prev.length <= level + 1 && !prev[level]?.openSubmenuItemId) {
        return prev;
      }
      return prev
        .slice(0, level + 1)
        .map((p, idx) => (idx === level ? { ...p, openSubmenuItemId: null } : p));
    });
  }

  private setLevelActiveIndex(level: number, idx: number, focusDom = false): void {
    this.panels.update((prev) =>
      prev.map((p, pIdx) => (pIdx === level ? { ...p, activeIndex: idx } : p)),
    );
    if (level === 0) {
      this.activeIndex.set(idx);
    }
    if (focusDom) {
      this.focusMenuItem(level, idx);
    }
  }

  private moveFocus(level: number, delta: 1 | -1): void {
    const panel = this.panels()[level];
    if (!panel) {
      return;
    }
    const items = panel.items;
    const len = items.length;
    let next = panel.activeIndex;
    for (let step = 0; step < len; step += 1) {
      next = (next + delta + len) % len;
      if (!items[next]?.disabled) {
        this.setLevelActiveIndex(level, next, true);
        return;
      }
    }
  }

  private clearOpenTimer(): void {
    if (this.openSubmenuTimer !== null) {
      clearTimeout(this.openSubmenuTimer);
      this.openSubmenuTimer = null;
    }
  }

  private clearCloseTimer(): void {
    if (this.closeSubmenuTimer !== null) {
      clearTimeout(this.closeSubmenuTimer);
      this.closeSubmenuTimer = null;
    }
  }

  private clearHoverTimers(): void {
    this.clearOpenTimer();
    this.clearCloseTimer();
  }
}
