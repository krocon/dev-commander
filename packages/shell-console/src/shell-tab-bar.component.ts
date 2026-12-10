import {
  Component,
  ElementRef,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { TerminalSharedMode } from './shell-ai-agent';
import { ShellKind, ShellProfile } from './shell-backend.api';

export interface ShellTabHeaderItem {
  readonly id: string;
  readonly title: string;
  readonly kind: ShellKind;
  readonly cwd: string;
  readonly splitMode: 'none' | 'right' | 'down';
}

@Component({
  selector: 'dc-shell-tab-bar',
  imports: [DcIconComponent],
  template: `
    <header class="shell-header">
      <div class="shell-header-left">
        <span class="shell-title">
          <dc-icon name="terminal" [size]="14" tone="accent" />
          <span>{{ i18n.t('panel.terminal.title') }}</span>
        </span>

        @if (sharedMode() !== 'none') {
          <span
            class="shell-shared-badge"
            [class.read-write]="sharedMode() === 'readWrite'"
            [title]="
              sharedMode() === 'readWrite'
                ? 'Shared terminal (Read-Write)'
                : 'Shared terminal (Read-Only)'
            "
          >
            <dc-icon name="share" [size]="11" tone="accent" />
            <span>Shared</span>
            <span class="shell-shared-perm">{{ sharedMode() === 'readWrite' ? 'RW' : 'RO' }}</span>
          </span>
        }

        <div class="shell-tabs" role="group" aria-label="Terminal sessions">
          @for (tab of tabs(); track tab.id) {
            <div class="shell-tab" [class.active]="tab.id === activeTabId()">
              @if (renamingTabId() === tab.id) {
                <input
                  #renameField
                  type="text"
                  class="shell-tab-rename-input"
                  aria-label="Rename terminal tab"
                  [value]="renameDraft()"
                  (input)="renameInput.emit(inputValue($event))"
                  (keydown.enter)="renameCommit.emit(tab.id)"
                  (keydown.escape)="renameCancel.emit()"
                  (blur)="renameCommit.emit(tab.id)"
                />
              } @else {
                <button
                  type="button"
                  class="shell-tab-btn"
                  [attr.aria-current]="tab.id === activeTabId() ? 'page' : null"
                  [title]="tab.cwd"
                  (click)="tabSelected.emit(tab.id)"
                  (dblclick)="renameStarted.emit(tab.id)"
                >
                  <dc-icon
                    [name]="tab.kind === 'aiAgent' ? 'sparkles' : 'terminal'"
                    [size]="13"
                    [tone]="tab.kind === 'aiAgent' ? 'accent' : 'muted'"
                  />
                  <span class="shell-tab-label">{{ tab.title }}</span>
                </button>
              }

              <button
                type="button"
                class="shell-tab-close"
                [attr.aria-label]="'Close terminal tab ' + tab.title"
                title="Close Tab"
                (click)="tabClosed.emit(tab.id)"
              >
                <dc-icon name="close" [size]="12" />
              </button>
            </div>
          }
        </div>

        <button
          type="button"
          class="shell-icon-btn"
          [attr.aria-label]="i18n.t('panel.terminal.newTab')"
          [title]="i18n.t('panel.terminal.newTab')"
          (click)="newTabRequested.emit()"
        >
          <dc-icon name="plus" [size]="14" />
        </button>

        <div class="shell-menu-anchor" (pointerdown)="$event.stopPropagation()">
          <button
            #profileTrigger
            type="button"
            class="shell-icon-btn"
            aria-label="Select shell profile"
            aria-haspopup="menu"
            [attr.aria-expanded]="profileMenuOpen()"
            title="New Terminal with Profile"
            (click)="profileMenuToggled.emit()"
          >
            <dc-icon name="chevron-down" [size]="13" />
          </button>

          @if (profileMenuOpen()) {
            <div
              class="shell-dropdown"
              role="menu"
              aria-label="Shell profiles"
              [style.top.px]="profileMenuPos().top"
              [style.bottom.px]="profileMenuPos().bottom"
              [style.left.px]="profileMenuPos().left"
            >
              <div class="shell-dropdown-heading">Shell Profiles</div>
              @for (profile of shellProfiles(); track profile.id) {
                <button
                  type="button"
                  role="menuitem"
                  class="shell-dropdown-item"
                  [disabled]="!profile.available"
                  (click)="profileSelected.emit(profile)"
                >
                  <span class="shell-dropdown-main">
                    <dc-icon name="terminal" [size]="13" tone="muted" />
                    <span class="shell-dropdown-label">{{ profile.label }}</span>
                  </span>
                  <span class="shell-dropdown-meta">{{ profile.command }}</span>
                </button>
              }
              <div class="shell-dropdown-divider" role="separator"></div>
              <button
                type="button"
                role="menuitem"
                class="shell-dropdown-item"
                (click)="customProfileRequested.emit('shell')"
              >
                <span class="shell-dropdown-main">
                  <dc-icon name="plus" [size]="13" tone="accent" />
                  <span class="shell-dropdown-label">Add Custom CLI Profile...</span>
                </span>
              </button>
            </div>
          }
        </div>
      </div>

      <div class="shell-header-right" role="toolbar" aria-label="Terminal actions">
        @if (activeTab(); as currentTab) {
          <div class="shell-toolbar-group" role="group" aria-label="Layout and session controls">
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Rename active tab"
              title="Rename Tab"
              (click)="renameStarted.emit(currentTab.id)"
            >
              <dc-icon name="edit" [size]="13" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="currentTab.splitMode === 'right'"
              [attr.aria-pressed]="currentTab.splitMode === 'right'"
              aria-label="Split terminal right"
              title="Split Right"
              (click)="splitRequested.emit('right')"
            >
              <dc-icon name="split-horizontal" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="currentTab.splitMode === 'down'"
              [attr.aria-pressed]="currentTab.splitMode === 'down'"
              aria-label="Split terminal down"
              title="Split Down"
              (click)="splitRequested.emit('down')"
            >
              <dc-icon name="split-vertical" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="aiPromptOpen()"
              [attr.aria-pressed]="aiPromptOpen()"
              aria-label="Toggle Inline Terminal AI Agent"
              title="Terminal AI Agent (Cmd+I)"
              (click)="aiPromptToggled.emit()"
            >
              <dc-icon name="bot" [size]="14" tone="accent" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="searchOpen()"
              [attr.aria-pressed]="searchOpen()"
              aria-label="Search in terminal scrollback"
              title="Search Scrollback (Cmd/Ctrl+F)"
              (click)="searchToggled.emit()"
            >
              <dc-icon name="search" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Clear terminal buffer"
              title="Clear Buffer (Cmd+K / Ctrl+Shift+K)"
              (click)="clearRequested.emit()"
            >
              <dc-icon name="trash" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Send interrupt signal"
              title="Interrupt (Ctrl+C)"
              (click)="interruptRequested.emit()"
            >
              <dc-icon name="stop" [size]="13" tone="danger" />
            </button>
          </div>
        }

        <div class="shell-menu-anchor" (pointerdown)="$event.stopPropagation()">
          <button
            #aiTrigger
            type="button"
            class="shell-ai-trigger"
            aria-haspopup="menu"
            [attr.aria-expanded]="aiMenuOpen()"
            aria-label="Launch AI CLI agent"
            title="Launch AI CLI Agent"
            (click)="aiMenuToggled.emit()"
          >
            <dc-icon name="sparkles" [size]="13" tone="accent" />
            <span>AI Agents</span>
            <dc-icon name="chevron-down" [size]="12" tone="muted" />
          </button>

          @if (aiMenuOpen()) {
            <div
              class="shell-dropdown shell-dropdown-right"
              role="menu"
              aria-label="AI CLI Agents"
              [style.top.px]="aiMenuPos().top"
              [style.bottom.px]="aiMenuPos().bottom"
              [style.right.px]="aiMenuPos().right"
            >
              <div class="shell-dropdown-heading">Launch in Active CWD</div>
              @for (agent of aiAgentProfiles(); track agent.id) {
                <button
                  type="button"
                  role="menuitem"
                  class="shell-dropdown-item"
                  [disabled]="!agent.available"
                  (click)="profileSelected.emit(agent)"
                >
                  <span class="shell-dropdown-main">
                    <dc-icon
                      name="sparkles"
                      [size]="13"
                      [tone]="agent.available ? 'accent' : 'muted'"
                    />
                    <span class="shell-dropdown-label">{{ agent.label }}</span>
                  </span>
                  <span
                    class="shell-status-pill"
                    [class.ready]="agent.available"
                    [class.missing]="!agent.available"
                  >
                    {{ agent.available ? agent.command : 'not found' }}
                  </span>
                </button>
              }
              <div class="shell-dropdown-divider" role="separator"></div>
              <button
                type="button"
                role="menuitem"
                class="shell-dropdown-item"
                (click)="customProfileRequested.emit('aiAgent')"
              >
                <span class="shell-dropdown-main">
                  <dc-icon name="plus" [size]="13" tone="accent" />
                  <span class="shell-dropdown-label">Configure Custom AI CLI...</span>
                </span>
              </button>
            </div>
          }
        </div>
      </div>
    </header>
  `,
  styles: `
    .shell-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      min-height: 34px;
      padding: 0 10px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .shell-header-left,
    .shell-header-right,
    .shell-toolbar-group {
      display: flex;
      align-items: center;
      gap: 4px;
      min-width: 0;
    }

    .shell-header-left {
      flex: 1;
      overflow: visible;
    }

    .shell-title {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-weight: 600;
      font-size: var(--dc-font-size-ui);
      margin-right: 4px;
      white-space: nowrap;
    }

    .shell-shared-badge {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 8px;
      border-radius: 999px;
      border: none;
      background: color-mix(in oklab, var(--dc-accent) 13%, transparent);
      color: var(--dc-accent);
      font-size: 11px;
      font-weight: 600;
      white-space: nowrap;
    }

    .shell-shared-badge.read-write {
      background: color-mix(in oklab, var(--dc-success) 14%, transparent);
      color: var(--dc-success);
    }

    .shell-shared-perm {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .shell-tabs {
      display: flex;
      align-items: center;
      gap: 3px;
      overflow-x: auto;
      scrollbar-width: none;
      min-width: 0;
    }

    .shell-tabs::-webkit-scrollbar {
      display: none;
    }

    .shell-tab {
      display: inline-flex;
      align-items: center;
      border-radius: var(--dc-radius-sm);
      border: 1px solid transparent;
      background: transparent;
      height: 24px;
      padding: 0 4px 0 6px;
      gap: 3px;
    }

    .shell-tab:hover {
      background: var(--dc-bg-hover);
    }

    .shell-tab.active {
      background: var(--dc-bg-selected);
      border-color: transparent;
    }

    .shell-tab-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
      cursor: pointer;
      padding: 0;
      white-space: nowrap;
    }

    .shell-tab-rename-input {
      width: 110px;
      height: 20px;
      padding: 0 4px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
    }

    .shell-tab-close,
    .shell-icon-btn,
    .shell-ai-trigger {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      font-size: 12px;
      min-block-size: 24px;
      padding: 0 6px;
      white-space: nowrap;
    }

    .shell-icon-btn {
      min-inline-size: 24px;
      padding: 0;
    }

    .shell-tab-close {
      min-inline-size: 18px;
      min-block-size: 18px;
      padding: 0;
      color: var(--dc-text-muted);
    }

    @media (hover: hover) {
      .shell-icon-btn:hover:not(:disabled),
      .shell-tab-close:hover:not(:disabled),
      .shell-ai-trigger:hover:not(:disabled) {
        background: var(--dc-bg-hover);
      }
    }

    .shell-icon-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .shell-icon-btn:focus-visible,
    .shell-tab-close:focus-visible,
    .shell-ai-trigger:focus-visible,
    .shell-tab-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .shell-icon-btn.active,
    .shell-icon-btn[aria-pressed='true'] {
      background: var(--dc-bg-selected);
      border-color: var(--dc-border);
      color: var(--dc-accent);
    }

    .shell-ai-trigger {
      font-weight: 600;
      border-color: transparent;
      background: var(--dc-bg-control);
    }

    @media (hover: hover) {
      .shell-ai-trigger:hover:not(:disabled) {
        background: var(--dc-bg-control-hover);
      }
    }

    .shell-menu-anchor {
      position: relative;
      display: inline-flex;
    }

    .shell-dropdown {
      position: fixed;
      min-width: 220px;
      max-width: min(320px, calc(100vw - 16px));
      max-height: min(260px, calc(100vh - 80px));
      overflow-y: auto;
      padding: 4px;
      z-index: 950;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow-popover);
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .shell-dropdown-right {
      left: auto;
    }

    .shell-dropdown-heading {
      padding: 4px 8px;
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .shell-dropdown-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      padding: 6px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      text-align: left;
      font-size: var(--dc-font-size-ui);
    }

    @media (hover: hover) {
      .shell-dropdown-item:hover:not(:disabled) {
        background: var(--dc-bg-hover);
      }
    }

    .shell-dropdown-item:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .shell-dropdown-main {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .shell-dropdown-meta {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .shell-status-pill {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
    }

    .shell-status-pill.ready {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .shell-status-pill.missing {
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .shell-dropdown-divider {
      height: 1px;
      margin: 4px 0;
      background: var(--dc-border-subtle);
    }
  `,
})
export class ShellTabBarComponent {
  readonly tabs = input.required<readonly ShellTabHeaderItem[]>();
  readonly activeTabId = input<string | null>(null);
  readonly activeTab = input<ShellTabHeaderItem | null>(null);
  readonly sharedMode = input<TerminalSharedMode>('none');
  readonly shellProfiles = input.required<readonly ShellProfile[]>();
  readonly aiAgentProfiles = input.required<readonly ShellProfile[]>();
  readonly profileMenuOpen = input<boolean>(false);
  readonly aiMenuOpen = input<boolean>(false);
  readonly aiPromptOpen = input<boolean>(false);
  readonly searchOpen = input<boolean>(false);
  readonly renamingTabId = input<string | null>(null);
  readonly renameDraft = input<string>('');

  readonly tabSelected = output<string>();
  readonly tabClosed = output<string>();
  readonly newTabRequested = output<void>();
  readonly profileMenuToggled = output<void>();
  readonly aiMenuToggled = output<void>();
  readonly profileSelected = output<ShellProfile>();
  readonly customProfileRequested = output<ShellKind>();
  readonly renameStarted = output<string>();
  readonly renameInput = output<string>();
  readonly renameCommit = output<string>();
  readonly renameCancel = output<void>();
  readonly splitRequested = output<'right' | 'down'>();
  readonly aiPromptToggled = output<void>();
  readonly searchToggled = output<void>();
  readonly clearRequested = output<void>();
  readonly interruptRequested = output<void>();

  readonly i18n = inject(I18nService);
  private readonly renameInputRef = viewChild<ElementRef<HTMLInputElement>>('renameField');
  private readonly profileTriggerRef = viewChild<ElementRef<HTMLButtonElement>>('profileTrigger');
  private readonly aiTriggerRef = viewChild<ElementRef<HTMLButtonElement>>('aiTrigger');

  readonly profileMenuPos = signal<{
    readonly top: number | null;
    readonly bottom: number | null;
    readonly left: number;
  }>({ top: 40, bottom: null, left: 8 });

  readonly aiMenuPos = signal<{
    readonly top: number | null;
    readonly bottom: number | null;
    readonly right: number;
  }>({ top: 40, bottom: null, right: 8 });

  constructor() {
    effect(() => {
      const id = this.renamingTabId();
      const inputEl = this.renameInputRef()?.nativeElement;
      if (id && inputEl) {
        queueMicrotask(() => {
          inputEl.focus();
          inputEl.select();
        });
      }
    });

    effect(() => {
      if (this.profileMenuOpen()) {
        this.updateProfileMenuPosition();
      }
    });

    effect(() => {
      if (this.aiMenuOpen()) {
        this.updateAiMenuPosition();
      }
    });
  }

  private updateProfileMenuPosition(): void {
    const trigger = this.profileTriggerRef()?.nativeElement;
    if (!trigger || typeof window === 'undefined') {
      return;
    }
    const rect = trigger.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom;
    const openUpward = spaceBelow < 220 && rect.top > spaceBelow;
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - 240));
    this.profileMenuPos.set({
      top: openUpward ? null : Math.round(rect.bottom + 4),
      bottom: openUpward ? Math.max(8, Math.round(window.innerHeight - rect.top + 4)) : null,
      left: Math.round(left),
    });
  }

  private updateAiMenuPosition(): void {
    const trigger = this.aiTriggerRef()?.nativeElement;
    if (!trigger || typeof window === 'undefined') {
      return;
    }
    const rect = trigger.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom;
    const openUpward = spaceBelow < 240 && rect.top > spaceBelow;
    const right = Math.max(8, Math.round(window.innerWidth - rect.right));
    this.aiMenuPos.set({
      top: openUpward ? null : Math.round(rect.bottom + 4),
      bottom: openUpward ? Math.max(8, Math.round(window.innerHeight - rect.top + 4)) : null,
      right,
    });
  }

  inputValue(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }
}
