import { Injectable, computed, signal } from '@angular/core';
import type { DcIconName } from '../icons/icon-registry';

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

export const DEFAULT_CONTEXT_MENU_WIDTH = 280;
export const CONTEXT_MENU_VIEWPORT_MARGIN = 8;

export function estimateContextMenuHeight(items: readonly ContextMenuItem[]): number {
  let height = 10;
  for (const item of items) {
    if (item.separatorBefore) {
      height += 9;
    }
    height += 28;
  }
  return Math.max(40, height);
}

export function getContextMenuViewportBounds(): MenuViewportBounds {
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

  if (x + menuWidth > viewport.width - CONTEXT_MENU_VIEWPORT_MARGIN) {
    x = Math.min(anchorX - menuWidth, viewport.width - menuWidth - CONTEXT_MENU_VIEWPORT_MARGIN);
    flippedX = true;
  }
  if (y + menuHeight > viewport.height - CONTEXT_MENU_VIEWPORT_MARGIN) {
    y = Math.min(anchorY - menuHeight, viewport.height - menuHeight - CONTEXT_MENU_VIEWPORT_MARGIN);
    flippedY = true;
  }

  return {
    x: Math.max(CONTEXT_MENU_VIEWPORT_MARGIN, x),
    y: Math.max(CONTEXT_MENU_VIEWPORT_MARGIN, y),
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

  if (x + submenuWidth > viewport.width - CONTEXT_MENU_VIEWPORT_MARGIN) {
    x = parentRect.left - submenuWidth + 2;
    flippedX = true;
  }
  if (y + submenuHeight > viewport.height - CONTEXT_MENU_VIEWPORT_MARGIN) {
    y = Math.min(
      parentRect.bottom - submenuHeight + 4,
      viewport.height - submenuHeight - CONTEXT_MENU_VIEWPORT_MARGIN,
    );
    flippedY = true;
  }

  return {
    x: Math.max(CONTEXT_MENU_VIEWPORT_MARGIN, x),
    y: Math.max(CONTEXT_MENU_VIEWPORT_MARGIN, y),
    flippedX,
    flippedY,
  };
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
    const viewport = getContextMenuViewportBounds();
    const estHeight = Math.min(
      estimateContextMenuHeight(items),
      viewport.height - CONTEXT_MENU_VIEWPORT_MARGIN * 2,
    );
    const pos = computeContextMenuPosition(x, y, DEFAULT_CONTEXT_MENU_WIDTH, estHeight, viewport);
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
