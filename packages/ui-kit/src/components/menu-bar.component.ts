import { Component, inject, signal } from '@angular/core';
import {
  ACTION_CATEGORIES,
  ActionCatalogService,
  ActionCategory,
  ActionDefinition,
} from '../actions/action-catalog.service';
import { KeyboardDispatcherService } from '../actions/keyboard-dispatcher.service';

@Component({
  selector: 'dc-menu-bar',
  host: {
    '(document:pointerdown)': 'closeMenu()',
    '(window:keydown.escape)': 'closeMenu()',
  },
  template: `
    <nav class="dc-menubar" aria-label="Application Menu" (pointerdown)="$event.stopPropagation()">
      @for (category of categories; track category) {
        <div class="dc-menubar-slot">
          <button
            type="button"
            class="dc-menubar-trigger"
            aria-haspopup="menu"
            [class.open]="openCategory() === category"
            [attr.aria-expanded]="openCategory() === category"
            (click)="toggleCategory(category)"
            (mouseenter)="hoverCategory(category)"
          >
            {{ category }}
          </button>

          @if (openCategory() === category) {
            <div class="dc-menubar-dropdown" role="menu" [attr.aria-label]="category + ' menu'">
              @for (action of catalog.getByCategory(category); track action.id) {
                @if (action.separatorBefore) {
                  <div class="dc-menubar-sep" role="separator"></div>
                }
                <button
                  type="button"
                  role="menuitem"
                  class="dc-menubar-item"
                  [disabled]="!catalog.isEnabled(action.id)"
                  (click)="triggerAction(action)"
                >
                  <span>{{ action.title }}</span>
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
    .dc-menubar {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 0 8px;
      height: 26px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
    }

    .dc-menubar-slot {
      position: relative;
    }

    .dc-menubar-trigger {
      padding: 3px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-menubar-trigger:hover,
    .dc-menubar-trigger.open {
      background: var(--dc-bg-hover);
    }

    .dc-menubar-dropdown {
      position: absolute;
      top: calc(100% + 2px);
      left: 0;
      z-index: 1100;
      min-width: 240px;
      max-height: 70vh;
      overflow-y: auto;
      padding: 4px;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      display: flex;
      flex-direction: column;
      gap: 1px;
    }

    .dc-menubar-sep {
      height: 1px;
      margin: 4px 6px;
      background: var(--dc-border-subtle);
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

    .dc-menubar-item:hover:not(:disabled) {
      background: var(--dc-bg-selected);
    }

    .dc-menubar-item:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-menubar-shortcut {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }
  `,
})
export class MenuBarComponent {
  readonly catalog = inject(ActionCatalogService);
  readonly dispatcher = inject(KeyboardDispatcherService);
  readonly categories = ACTION_CATEGORIES;
  readonly openCategory = signal<ActionCategory | null>(null);

  toggleCategory(category: ActionCategory): void {
    this.openCategory.update((prev) => (prev === category ? null : category));
  }

  hoverCategory(category: ActionCategory): void {
    if (this.openCategory() !== null) {
      this.openCategory.set(category);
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
}
