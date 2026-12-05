import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { DcFileIconComponent, DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { SwitcherOpenTabItem, SwitcherToolWindowItem } from './productivity.models';

export type SwitcherColumn = 'tools' | 'tabs';

export const DEFAULT_SWITCHER_TOOL_WINDOWS: readonly SwitcherToolWindowItem[] = [
  { id: 'project', label: 'Project', icon: 'folder', tone: 'accent', shortcut: 'Cmd+1' },
  { id: 'structure', label: 'Structure', icon: 'structure', tone: 'type', shortcut: 'Cmd+7' },
  { id: 'git', label: 'Git', icon: 'git-branch', tone: 'warning', shortcut: 'Cmd+9' },
  { id: 'terminal', label: 'Terminal', icon: 'terminal', tone: 'success', shortcut: 'Opt+F12' },
  { id: 'problems', label: 'Problems', icon: 'warning', tone: 'danger', shortcut: 'Cmd+6' },
  { id: 'search', label: 'Find in Files', icon: 'search', tone: 'accent', shortcut: 'Cmd+Shift+F' },
  { id: 'bookmarks', label: 'Bookmarks', icon: 'bookmark', tone: 'accent', shortcut: 'Cmd+2' },
  { id: 'power-tools', label: 'Power Tools', icon: 'layers', tone: 'property' },
  { id: 'services', label: 'Services', icon: 'server', tone: 'success', shortcut: 'Cmd+8' },
  { id: 'database', label: 'Database', icon: 'database', tone: 'property' },
  { id: 'docker', label: 'Docker', icon: 'docker', tone: 'accent' },
  { id: 'ai', label: 'AI Assistant', icon: 'sparkles', tone: 'keyword' },
];

export const DEFAULT_SWITCHER_OPEN_TABS: readonly SwitcherOpenTabItem[] = [
  {
    id: 'tab-app-ts',
    title: 'app.ts',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    relPath: 'apps/ide/src/app/app.ts',
    dirty: true,
    pinned: true,
  },
  {
    id: 'tab-productivity',
    title: 'productivity.service.ts',
    filePath:
      '/workspace/dev-commander/packages/ide-workbench/src/productivity/productivity.service.ts',
    relPath: 'packages/ide-workbench/src/productivity/productivity.service.ts',
  },
  {
    id: 'tab-tasks-rs',
    title: 'tasks.rs',
    filePath: '/workspace/dev-commander/crates/dc-core/src/tasks.rs',
    relPath: 'crates/dc-core/src/tasks.rs',
  },
  {
    id: 'tab-package-json',
    title: 'package.json',
    filePath: '/workspace/dev-commander/package.json',
    relPath: 'package.json',
    preview: true,
  },
];

@Component({
  selector: 'dc-ide-switcher',
  imports: [ModalDialogComponent, DcIconComponent, DcFileIconComponent],
  template: `
    <dc-modal-dialog [open]="open()" title="Switcher" width="680px" (closed)="close()">
      <div class="dc-switcher">
        <div class="dc-switcher-search">
          <dc-icon name="search" [size]="14" tone="muted" />
          <input
            #filterInput
            type="search"
            class="dc-switcher-input"
            placeholder="Filter tool windows or open tabs..."
            aria-label="Filter tool windows or open tabs"
            [value]="query()"
            (input)="onFilterInput($event)"
            (keydown)="onKeydown($event)"
          />
          <kbd class="dc-switcher-kbd">Ctrl+Tab</kbd>
        </div>

        <div class="dc-switcher-columns">
          <section class="dc-switcher-col" aria-label="Tool Windows">
            <h2 class="dc-switcher-col-title">Tool Windows</h2>
            <div class="dc-switcher-list" role="listbox" aria-label="Tool Windows">
              @for (tw of filteredToolWindows(); track tw.id; let idx = $index) {
                <div
                  class="dc-switcher-row"
                  [class.selected]="activeColumn() === 'tools' && selectedToolIndex() === idx"
                  [class.current]="activeToolWindowId() === tw.id"
                >
                  <button
                    type="button"
                    role="option"
                    class="dc-switcher-item"
                    [attr.aria-selected]="activeColumn() === 'tools' && selectedToolIndex() === idx"
                    (mouseenter)="selectToolIndex(idx)"
                    (keydown)="onKeydown($event)"
                    (click)="activateToolWindow(tw)"
                  >
                    <span class="dc-switcher-index">{{ idx < 9 ? idx + 1 : '' }}</span>
                    <dc-icon [name]="tw.icon" [tone]="tw.tone ?? 'default'" [size]="15" />
                    <span class="dc-switcher-label">{{ tw.label }}</span>
                    @if (tw.shortcut) {
                      <kbd class="dc-switcher-shortcut">{{ tw.shortcut }}</kbd>
                    }
                  </button>
                </div>
              } @empty {
                <div class="dc-switcher-empty">No matching tool windows.</div>
              }
            </div>
          </section>

          <section class="dc-switcher-col" aria-label="Recent Open Tabs">
            <h2 class="dc-switcher-col-title">
              <span>Recent Open Tabs</span>
              <span class="dc-switcher-count">{{ filteredTabs().length }}</span>
            </h2>
            <div class="dc-switcher-list" role="listbox" aria-label="Recent Open Tabs">
              @for (tab of filteredTabs(); track tab.id; let idx = $index) {
                <div
                  class="dc-switcher-row"
                  [class.selected]="activeColumn() === 'tabs' && selectedTabIndex() === idx"
                  [class.current]="activeTabId() === tab.id"
                >
                  <button
                    type="button"
                    role="option"
                    class="dc-switcher-item"
                    [attr.aria-selected]="activeColumn() === 'tabs' && selectedTabIndex() === idx"
                    (mouseenter)="selectTabIndex(idx)"
                    (keydown)="onKeydown($event)"
                    (click)="activateTab(tab)"
                  >
                    <dc-file-icon [path]="tab.filePath" [size]="15" />
                    <span class="dc-switcher-tab-copy">
                      <span class="dc-switcher-tab-name" [class.preview]="!!tab.preview">
                        {{ tab.title }}
                      </span>
                      <span class="dc-switcher-tab-path">{{ tab.relPath }}</span>
                    </span>
                    @if (tab.pinned) {
                      <dc-icon name="pin" [size]="11" tone="muted" />
                    }
                    @if (tab.dirty) {
                      <span class="dc-switcher-dirty" aria-label="Modified"></span>
                    }
                  </button>
                  <button
                    type="button"
                    class="dc-switcher-close"
                    [attr.aria-label]="'Close tab ' + tab.title"
                    title="Close tab (Delete)"
                    (click)="closeTab(tab)"
                  >
                    <dc-icon name="close" [size]="12" />
                  </button>
                </div>
              } @empty {
                <div class="dc-switcher-empty">No open editor tabs.</div>
              }
            </div>
          </section>
        </div>

        <footer class="dc-switcher-hints">
          <span><kbd>Up/Down</kbd> Navigate</span>
          <span><kbd>Left/Right</kbd> Switch column</span>
          <span><kbd>Enter</kbd> Open</span>
          <span><kbd>Delete</kbd> Close tab</span>
          <span><kbd>Esc</kbd> Dismiss</span>
        </footer>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-switcher {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-family: var(--dc-font-ui);
      color: var(--dc-text);
    }

    .dc-switcher-search {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
    }

    .dc-switcher-input {
      flex: 1;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 13px;
      min-width: 0;
    }

    .dc-switcher-input:focus-visible {
      outline: none;
    }

    .dc-switcher-search:focus-within {
      box-shadow: var(--dc-focus-ring);
      border-color: var(--dc-accent);
    }

    .dc-switcher-kbd,
    .dc-switcher-shortcut,
    .dc-switcher-hints kbd {
      padding: 1px 5px;
      border-radius: 3px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-switcher-columns {
      display: grid;
      grid-template-columns: 230px minmax(0, 1fr);
      gap: 12px;
      min-height: 290px;
    }

    .dc-switcher-col {
      display: flex;
      flex-direction: column;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      overflow: hidden;
      min-height: 0;
    }

    .dc-switcher-col-title {
      display: flex;
      align-items: center;
      justify-content: space-between;
      margin: 0;
      padding: 6px 10px;
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-switcher-count {
      font-family: var(--dc-font-mono);
      color: var(--dc-accent);
    }

    .dc-switcher-list {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 4px;
      max-height: 310px;
      overflow-y: auto;
    }

    .dc-switcher-row {
      display: flex;
      align-items: center;
      gap: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid transparent;
    }

    .dc-switcher-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-switcher-row.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-switcher-row.current .dc-switcher-label,
    .dc-switcher-row.current .dc-switcher-tab-name {
      color: var(--dc-accent);
    }

    .dc-switcher-item {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 6px 8px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      text-align: left;
      cursor: pointer;
    }

    .dc-switcher-item:focus-visible,
    .dc-switcher-close:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
      border-radius: var(--dc-radius-sm);
    }

    .dc-switcher-index {
      width: 14px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-switcher-label {
      flex: 1;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font-weight: 500;
    }

    .dc-switcher-tab-copy {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 1px;
    }

    .dc-switcher-tab-name {
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-switcher-tab-name.preview {
      font-style: italic;
    }

    .dc-switcher-tab-path {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-switcher-dirty {
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: var(--dc-accent);
      flex-shrink: 0;
    }

    .dc-switcher-close {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 22px;
      height: 22px;
      margin-right: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-switcher-close:hover {
      background: var(--dc-bg-surface);
      border-color: var(--dc-border);
      color: var(--dc-danger);
    }

    .dc-switcher-empty {
      padding: 18px 10px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-switcher-hints {
      display: flex;
      flex-wrap: wrap;
      gap: 12px;
      font-size: 11px;
      color: var(--dc-text-muted);
      padding-top: 2px;
    }
  `,
})
export class SwitcherModalComponent {
  readonly open = input<boolean>(false);
  readonly toolWindows = input<readonly SwitcherToolWindowItem[]>(DEFAULT_SWITCHER_TOOL_WINDOWS);
  readonly openTabs = input<readonly SwitcherOpenTabItem[]>(DEFAULT_SWITCHER_OPEN_TABS);
  readonly activeToolWindowId = input<string | null>(null);
  readonly activeTabId = input<string | null>(null);

  readonly toolWindowSelected = output<SwitcherToolWindowItem>();
  readonly tabSelected = output<SwitcherOpenTabItem>();
  readonly tabClosed = output<SwitcherOpenTabItem>();
  readonly closed = output<void>();

  readonly query = signal<string>('');
  readonly activeColumn = signal<SwitcherColumn>('tabs');
  readonly selectedToolIndex = signal<number>(0);
  readonly selectedTabIndex = signal<number>(0);

  private readonly filterInputRef = viewChild<ElementRef<HTMLInputElement>>('filterInput');
  private wasOpen = false;

  readonly filteredToolWindows = computed<readonly SwitcherToolWindowItem[]>(() => {
    const q = this.query().trim().toLowerCase();
    const list = this.toolWindows();
    if (!q) {
      return list;
    }
    return list.filter(
      (item) =>
        item.label.toLowerCase().includes(q) ||
        item.id.toLowerCase().includes(q) ||
        (item.shortcut?.toLowerCase().includes(q) ?? false),
    );
  });

  readonly filteredTabs = computed<readonly SwitcherOpenTabItem[]>(() => {
    const q = this.query().trim().toLowerCase();
    const list = this.openTabs();
    if (!q) {
      return list;
    }
    return list.filter(
      (tab) =>
        tab.title.toLowerCase().includes(q) ||
        tab.relPath.toLowerCase().includes(q) ||
        tab.filePath.toLowerCase().includes(q),
    );
  });

  constructor() {
    effect(() => {
      const isOpen = this.open();
      if (isOpen && !this.wasOpen) {
        this.wasOpen = true;
        this.query.set('');
        const tabs = untracked(() => this.openTabs());
        const activeId = untracked(() => this.activeTabId());
        this.activeColumn.set(tabs.length > 0 ? 'tabs' : 'tools');
        this.selectedToolIndex.set(0);
        if (tabs.length > 1) {
          const activeIdx = activeId ? tabs.findIndex((t) => t.id === activeId) : 0;
          this.selectedTabIndex.set(activeIdx === 0 ? 1 : 0);
        } else {
          this.selectedTabIndex.set(0);
        }
        queueMicrotask(() => {
          this.filterInputRef()?.nativeElement.focus();
        });
      } else if (!isOpen) {
        this.wasOpen = false;
      }
    });
  }

  onFilterInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.query.set(target.value);
    this.selectedToolIndex.set(0);
    this.selectedTabIndex.set(0);
    const tabs = this.filteredTabs();
    const tools = this.filteredToolWindows();
    if (this.activeColumn() === 'tabs' && tabs.length === 0 && tools.length > 0) {
      this.activeColumn.set('tools');
    } else if (this.activeColumn() === 'tools' && tools.length === 0 && tabs.length > 0) {
      this.activeColumn.set('tabs');
    }
  }

  selectToolIndex(index: number): void {
    this.activeColumn.set('tools');
    this.selectedToolIndex.set(index);
  }

  selectTabIndex(index: number): void {
    this.activeColumn.set('tabs');
    this.selectedTabIndex.set(index);
  }

  onKeydown(event: KeyboardEvent): void {
    const tools = this.filteredToolWindows();
    const tabs = this.filteredTabs();
    const col = this.activeColumn();
    const inputEl = this.filterInputRef()?.nativeElement;
    const inFilterInput =
      inputEl !== undefined && (event.target === inputEl || document.activeElement === inputEl);

    if (event.key === 'ArrowLeft') {
      if (inFilterInput) {
        return;
      }
      if (tools.length > 0) {
        event.preventDefault();
        this.activeColumn.set('tools');
        this.selectedToolIndex.update((i) => Math.min(i, tools.length - 1));
      }
      return;
    }

    if (event.key === 'ArrowRight') {
      if (inFilterInput) {
        return;
      }
      if (tabs.length > 0) {
        event.preventDefault();
        this.activeColumn.set('tabs');
        this.selectedTabIndex.update((i) => Math.min(i, tabs.length - 1));
      }
      return;
    }

    if (event.key === 'ArrowDown' || (event.key === 'Tab' && !event.shiftKey)) {
      event.preventDefault();
      if (col === 'tools' && tools.length > 0) {
        this.selectedToolIndex.update((idx) => (idx + 1) % tools.length);
      } else if (col === 'tabs' && tabs.length > 0) {
        this.selectedTabIndex.update((idx) => (idx + 1) % tabs.length);
      }
      return;
    }

    if (event.key === 'ArrowUp' || (event.key === 'Tab' && event.shiftKey)) {
      event.preventDefault();
      if (col === 'tools' && tools.length > 0) {
        this.selectedToolIndex.update((idx) => (idx - 1 + tools.length) % tools.length);
      } else if (col === 'tabs' && tabs.length > 0) {
        this.selectedTabIndex.update((idx) => (idx - 1 + tabs.length) % tabs.length);
      }
      return;
    }

    if (event.key === 'Delete' && col === 'tabs' && tabs.length > 0) {
      if (inFilterInput) {
        return;
      }
      event.preventDefault();
      const targetTab = tabs[this.selectedTabIndex()] ?? tabs[0];
      if (targetTab) {
        this.closeTab(targetTab);
      }
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      if (col === 'tools') {
        const selectedTool = tools[this.selectedToolIndex()] ?? tools[0];
        if (selectedTool) {
          this.activateToolWindow(selectedTool);
        }
      } else {
        const selectedTab = tabs[this.selectedTabIndex()] ?? tabs[0];
        if (selectedTab) {
          this.activateTab(selectedTab);
        }
      }
    }
  }

  activateToolWindow(item: SwitcherToolWindowItem): void {
    this.toolWindowSelected.emit(item);
    this.close();
  }

  activateTab(tab: SwitcherOpenTabItem): void {
    this.tabSelected.emit(tab);
    this.close();
  }

  closeTab(tab: SwitcherOpenTabItem): void {
    this.tabClosed.emit(tab);
    const remaining = Math.max(0, this.filteredTabs().length - 1);
    this.selectedTabIndex.update((idx) => Math.min(idx, Math.max(0, remaining - 1)));
  }

  close(): void {
    this.query.set('');
    this.closed.emit();
  }
}
