import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DcFileIconComponent,
  DcIconComponent,
  TooltipDirective,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ProductivityNavigationTarget,
  TodoItem,
  TodoScopeFilter,
  TodoTag,
} from './productivity.models';
import { ProductivityService } from './productivity.service';

export type TodoPanelTab = 'project' | 'currentFile' | 'scopeBased';
export type TodoScopeBasedKind = 'changedFiles' | 'openFiles' | 'currentDirectory' | 'project';

export interface TodoTreeRow {
  readonly id: string;
  readonly kind: 'summary' | 'dir' | 'file' | 'item';
  readonly depth: number;
  readonly label: string;
  readonly count?: number;
  readonly expanded?: boolean;
  readonly filePath?: string;
  readonly item?: TodoItem;
}

interface PreviewSnippetLine {
  readonly lineNumber: number;
  readonly text: string;
  readonly highlighted: boolean;
}

const TODO_TAGS: readonly ('ALL' | TodoTag)[] = ['ALL', 'TODO', 'FIXME', 'HACK', 'BUG', 'NOTE'];

@Component({
  selector: 'dc-todo-panel',
  imports: [DcFileIconComponent, DcIconComponent, TooltipDirective],
  host: { class: 'dc-todo-host' },
  template: `
    <div class="dc-todo-root">
      <div class="dc-todo-header">
        <span class="dc-todo-title">TODO</span>
        <div
          class="dc-todo-tabs"
          role="tablist"
          aria-label="TODO scope tabs"
          (keydown)="onTabsKeydown($event)"
        >
          <button
            type="button"
            role="tab"
            class="dc-todo-tab"
            [class.active]="activeTab() === 'project'"
            [attr.aria-selected]="activeTab() === 'project'"
            [attr.tabindex]="activeTab() === 'project' ? 0 : -1"
            (click)="selectTab('project')"
          >
            Project
          </button>
          <button
            type="button"
            role="tab"
            class="dc-todo-tab"
            [class.active]="activeTab() === 'currentFile'"
            [attr.aria-selected]="activeTab() === 'currentFile'"
            [attr.tabindex]="activeTab() === 'currentFile' ? 0 : -1"
            (click)="selectTab('currentFile')"
          >
            Current File
          </button>
          <button
            type="button"
            role="tab"
            class="dc-todo-tab"
            [class.active]="activeTab() === 'scopeBased'"
            [attr.aria-selected]="activeTab() === 'scopeBased'"
            [attr.tabindex]="activeTab() === 'scopeBased' ? 0 : -1"
            (click)="selectTab('scopeBased')"
          >
            Scope Based
          </button>
        </div>

        @if (activeTab() === 'scopeBased') {
          <label class="dc-todo-scope-select-wrap">
            <span class="dc-todo-scope-label">Scope:</span>
            <select
              class="dc-todo-scope-select"
              aria-label="TODO scope filter"
              [value]="scopeBasedKind()"
              (change)="onScopeBasedChange($event)"
            >
              <option value="changedFiles">Changed Files (Git)</option>
              <option value="openFiles">Open Files</option>
              <option value="currentDirectory">Current Directory</option>
              <option value="project">All Project Files</option>
            </select>
          </label>
        }

        <div class="dc-todo-header-spacer"></div>

        @if (filterBarOpen()) {
          <div class="dc-todo-filter-inline">
            <div class="dc-todo-tag-pills" role="group" aria-label="Filter by TODO pattern">
              @for (tag of todoTags; track tag) {
                <button
                  type="button"
                  class="dc-todo-pill"
                  [class.active]="productivity.todoTagFilter() === tag"
                  [attr.aria-pressed]="productivity.todoTagFilter() === tag"
                  (click)="productivity.setTodoTagFilter(tag)"
                >
                  {{ tag }} ({{ productivity.todoCountsByTag()[tag] }})
                </button>
              }
            </div>
            <input
              type="search"
              class="dc-todo-search"
              placeholder="Filter TODO text or path..."
              aria-label="Filter TODO items"
              [value]="productivity.todoSearchQuery()"
              (input)="onSearchInput($event)"
            />
          </div>
        }
      </div>

      <div class="dc-todo-body">
        <div class="dc-todo-toolbar" role="toolbar" aria-label="TODO panel actions">
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Previous Occurrence"
            dcTooltip="Previous Occurrence"
            [disabled]="todoItems().length === 0"
            (click)="navigateRelative(-1)"
          >
            <dc-icon name="arrow-up" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Next Occurrence"
            dcTooltip="Next Occurrence"
            [disabled]="todoItems().length === 0"
            (click)="navigateRelative(1)"
          >
            <dc-icon name="arrow-down" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Filter TODO patterns"
            dcTooltip="Filter TODO Patterns & Text"
            [class.active]="filterBarOpen() || hasActiveFilter()"
            [attr.aria-pressed]="filterBarOpen()"
            (click)="toggleFilterBar()"
          >
            <dc-icon name="filter" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Group by Directory"
            dcTooltip="Group by Directory"
            [class.active]="groupByDirectory()"
            [attr.aria-pressed]="groupByDirectory()"
            (click)="toggleGroupByDirectory()"
          >
            <dc-icon name="folder" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Expand All"
            dcTooltip="Expand All"
            (click)="expandAll()"
          >
            <dc-icon name="expand-all" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Collapse All"
            dcTooltip="Collapse All"
            (click)="collapseAll()"
          >
            <dc-icon name="collapse-all" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Navigate with Single Click"
            dcTooltip="Autoscroll to Source (Navigate on Single Click)"
            [class.active]="autoscrollToSource()"
            [attr.aria-pressed]="autoscrollToSource()"
            (click)="toggleAutoscroll()"
          >
            <dc-icon name="eye" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Preview Source"
            dcTooltip="Show Source Preview"
            [class.active]="showPreview()"
            [attr.aria-pressed]="showPreview()"
            (click)="togglePreview()"
          >
            <dc-icon name="panel-right" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-todo-tool-btn"
            aria-label="Rescan TODOs"
            dcTooltip="Rescan Workspace TODOs"
            (click)="refreshTodos()"
          >
            <dc-icon name="refresh" [size]="14" />
          </button>
        </div>

        <div class="dc-todo-split">
          <div
            class="dc-todo-tree"
            role="tree"
            aria-label="TODO items tree"
            tabindex="0"
            (keydown)="onTreeKeydown($event)"
          >
            @if (todoItems().length === 0) {
              <div class="dc-todo-empty">
                <p class="dc-todo-empty-title">No TODO items found</p>
                <p class="dc-todo-empty-hint">
                  Add comments containing <code>TODO</code>, <code>FIXME</code>, <code>HACK</code>,
                  <code>BUG</code>, or <code>NOTE</code> in your project files.
                </p>
              </div>
            } @else {
              @for (row of treeRows(); track row.id) {
                <div
                  class="dc-todo-row"
                  [class.dc-todo-row-summary]="row.kind === 'summary'"
                  [class.dc-todo-row-item]="row.kind === 'item'"
                  [class.selected]="selectedRowId() === row.id"
                  [style.padding-left.px]="8 + row.depth * 16"
                  role="treeitem"
                  [attr.aria-level]="row.depth + 1"
                  [attr.aria-expanded]="row.kind === 'item' ? null : row.expanded"
                  [attr.aria-selected]="selectedRowId() === row.id"
                  (click)="onRowClick(row)"
                  (dblclick)="onRowDoubleClick(row)"
                >
                  @if (row.kind !== 'item') {
                    <button
                      type="button"
                      class="dc-todo-chevron"
                      [attr.aria-label]="
                        row.expanded ? 'Collapse ' + row.label : 'Expand ' + row.label
                      "
                      (click)="toggleCollapse(row.id, $event)"
                    >
                      <dc-icon
                        [name]="row.expanded ? 'chevron-down' : 'chevron-right'"
                        [size]="12"
                      />
                    </button>
                  } @else {
                    <span class="dc-todo-chevron-spacer" aria-hidden="true"></span>
                  }

                  @if (row.kind === 'summary') {
                    <span class="dc-todo-summary-label">{{ row.label }}</span>
                  } @else if (row.kind === 'dir') {
                    <dc-icon
                      [name]="row.expanded ? 'folder-open' : 'folder'"
                      [size]="14"
                      tone="muted"
                    />
                    <span class="dc-todo-dir-label" [class.dc-todo-project-root]="row.depth === 1">
                      {{ row.label }}
                    </span>
                    @if (row.count !== undefined) {
                      <span class="dc-todo-count">
                        {{ row.count }} {{ row.count === 1 ? 'item' : 'items' }}
                      </span>
                    }
                  } @else if (row.kind === 'file') {
                    <dc-file-icon [path]="row.filePath ?? row.label" [size]="14" />
                    <span class="dc-todo-file-label">{{ row.label }}</span>
                    @if (row.count !== undefined) {
                      <span class="dc-todo-count">
                        {{ row.count }} {{ row.count === 1 ? 'item' : 'items' }}
                      </span>
                    }
                  } @else if (row.item; as todo) {
                    <div class="dc-todo-item-content">
                      <div class="dc-todo-item-first-line">
                        <span class="dc-todo-line-num">{{ todo.line }}</span>
                        <span class="dc-todo-item-text">
                          <span class="dc-todo-tag" [attr.data-tag]="todo.tag">{{ todo.tag }}</span>
                          @if (todo.text) {
                            <span class="dc-todo-message">{{ todo.text }}</span>
                          }
                        </span>
                        <button
                          type="button"
                          class="dc-todo-tool-btn"
                          data-testid="todo-send-to-agent"
                          [attr.aria-label]="'Start agent task for TODO at line ' + todo.line"
                          dcTooltip="Start new AI Agent task for this TODO"
                          (click)="$event.stopPropagation(); delegateToAgentRequested.emit(todo)"
                        >
                          <dc-icon name="bot" [size]="12" />
                        </button>
                      </div>
                      @if (todo.continuationLines && todo.continuationLines.length > 0) {
                        @for (extra of todo.continuationLines; track $index) {
                          <div class="dc-todo-item-continuation">
                            <span class="dc-todo-line-num-spacer" aria-hidden="true"></span>
                            <span class="dc-todo-continuation-text">{{ extra }}</span>
                          </div>
                        }
                      }
                    </div>
                  }
                </div>
              }
            }
          </div>

          @if (showPreview()) {
            <div class="dc-todo-preview" aria-label="TODO source preview">
              @if (selectedTodoItem(); as activeItem) {
                <div class="dc-todo-preview-header">
                  <dc-file-icon [path]="activeItem.filePath" [size]="13" />
                  <span class="dc-todo-preview-path"
                    >{{ activeItem.relPath }}:{{ activeItem.line }}</span
                  >
                </div>
                <div class="dc-todo-preview-code">
                  @for (line of previewLines(); track line.lineNumber) {
                    <div class="dc-todo-preview-line" [class.highlighted]="line.highlighted">
                      <span class="dc-todo-preview-ln">{{ line.lineNumber }}</span>
                      <span class="dc-todo-preview-text">{{ line.text }}</span>
                    </div>
                  }
                </div>
              } @else {
                <p class="dc-todo-preview-empty">Select a TODO item to preview source context.</p>
              }
            </div>
          }
        </div>
      </div>
    </div>
  `,
  styles: `
    :host(.dc-todo-host) {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-height: 0;
      width: 100%;
    }

    .dc-todo-root {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-height: 0;
      background: var(--dc-bg-panel);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui, 12px);
    }

    .dc-todo-header {
      display: flex;
      align-items: center;
      gap: 10px;
      min-height: 30px;
      padding: 0 10px;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-elevated);
      flex-shrink: 0;
      overflow-x: auto;
    }

    .dc-todo-title {
      font-weight: 600;
      font-size: 12px;
      color: var(--dc-text);
      letter-spacing: 0.02em;
      flex-shrink: 0;
    }

    .dc-todo-tabs {
      display: inline-flex;
      align-items: stretch;
      gap: 2px;
      flex-shrink: 0;
    }

    .dc-todo-tab {
      position: relative;
      height: 30px;
      padding: 0 10px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
      border-bottom: 2px solid transparent;
      transition:
        color 120ms ease,
        border-color 120ms ease;
    }

    .dc-todo-tab:hover {
      color: var(--dc-text);
    }

    .dc-todo-tab.active {
      color: var(--dc-text);
      font-weight: 500;
      border-bottom-color: var(--dc-accent);
    }

    .dc-todo-scope-select-wrap {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-todo-scope-select {
      height: 22px;
      padding: 0 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm, 4px);
      background: var(--dc-bg-input, var(--dc-bg-panel));
      color: var(--dc-text);
      font: inherit;
      font-size: 11px;
    }

    .dc-todo-header-spacer {
      flex: 1 1 auto;
      min-width: 4px;
    }

    .dc-todo-filter-inline {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-shrink: 0;
    }

    .dc-todo-tag-pills {
      display: inline-flex;
      align-items: center;
      gap: 3px;
    }

    .dc-todo-pill {
      height: 20px;
      padding: 0 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm, 4px);
      background: transparent;
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 10.5px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-todo-pill:hover {
      color: var(--dc-text);
      background: var(--dc-bg-hover);
    }

    .dc-todo-pill.active {
      color: var(--dc-accent-contrast, var(--dc-text));
      background: var(--dc-accent-subtle, var(--dc-bg-active));
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-todo-search {
      width: 170px;
      height: 22px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm, 4px);
      background: var(--dc-bg-input, var(--dc-bg-panel));
      color: var(--dc-text);
      font: inherit;
      font-size: 11px;
    }

    .dc-todo-body {
      display: flex;
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-todo-toolbar {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 2px;
      width: 30px;
      padding: 4px 2px;
      border-right: 1px solid var(--dc-border);
      background: var(--dc-bg-elevated);
      flex-shrink: 0;
      overflow-y: auto;
      scrollbar-width: none;
    }

    .dc-todo-toolbar::-webkit-scrollbar {
      display: none;
      width: 0;
      height: 0;
    }

    .dc-todo-tool-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 24px;
      height: 24px;
      padding: 0;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm, 4px);
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .dc-todo-tool-btn:hover:not(:disabled) {
      color: var(--dc-text);
      background: var(--dc-bg-hover);
    }

    .dc-todo-tool-btn.active {
      color: var(--dc-accent);
      background: var(--dc-accent-subtle, var(--dc-bg-active));
      border-color: var(--dc-border);
    }

    .dc-todo-tool-btn:disabled {
      opacity: 0.4;
      cursor: default;
    }

    .dc-todo-split {
      display: flex;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .dc-todo-tree {
      flex: 1 1 60%;
      min-width: 0;
      overflow-y: auto;
      padding: 4px 0;
      outline: none;
    }

    .dc-todo-empty {
      padding: 20px 16px;
      color: var(--dc-text-muted);
    }

    .dc-todo-empty-title {
      margin: 0 0 4px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-todo-empty-hint {
      margin: 0;
      font-size: 11.5px;
    }

    .dc-todo-row {
      display: flex;
      align-items: flex-start;
      gap: 6px;
      min-height: 24px;
      padding-top: 3px;
      padding-bottom: 3px;
      padding-right: 12px;
      cursor: pointer;
      user-select: none;
      line-height: 1.45;
    }

    .dc-todo-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-todo-row.selected {
      background: var(--dc-bg-selected, var(--dc-accent-subtle));
    }

    .dc-todo-chevron {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 16px;
      height: 18px;
      padding: 0;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-todo-chevron-spacer {
      display: inline-block;
      width: 16px;
      flex-shrink: 0;
    }

    .dc-todo-summary-label {
      color: var(--dc-text);
      font-weight: 500;
    }

    .dc-todo-project-root {
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-todo-dir-label,
    .dc-todo-file-label {
      color: var(--dc-text);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-todo-count {
      color: var(--dc-text-muted);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-todo-item-content {
      display: flex;
      flex-direction: column;
      min-width: 0;
      flex: 1 1 auto;
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .dc-todo-item-first-line,
    .dc-todo-item-continuation {
      display: flex;
      align-items: baseline;
      gap: 8px;
      min-width: 0;
    }

    .dc-todo-line-num,
    .dc-todo-line-num-spacer {
      min-width: 28px;
      text-align: right;
      color: var(--dc-text-muted);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-todo-item-text,
    .dc-todo-continuation-text {
      color: var(--ed-token-todo, var(--dc-accent));
      font-style: italic;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-todo-tag {
      font-weight: 600;
      margin-right: 6px;
    }

    .dc-todo-tag[data-tag='FIXME'],
    .dc-todo-tag[data-tag='BUG'] {
      color: var(--dc-warning, var(--ed-token-todo, var(--dc-accent)));
    }

    .dc-todo-continuation-text {
      padding-left: 12px;
    }

    .dc-todo-preview {
      flex: 0 0 40%;
      min-width: 220px;
      max-width: 52%;
      display: flex;
      flex-direction: column;
      border-left: 1px solid var(--dc-border);
      background: var(--dc-bg-editor, var(--dc-bg-panel));
      min-height: 0;
      overflow: hidden;
    }

    .dc-todo-preview-header {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-elevated);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-todo-preview-path {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-todo-preview-code {
      flex: 1 1 auto;
      overflow: auto;
      padding: 6px 0;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      line-height: 1.5;
    }

    .dc-todo-preview-line {
      display: flex;
      gap: 10px;
      padding: 0 10px;
      white-space: pre;
    }

    .dc-todo-preview-line.highlighted {
      background: var(--dc-accent-subtle, var(--dc-bg-selected));
      color: var(--ed-token-todo, var(--dc-accent));
      font-style: italic;
    }

    .dc-todo-preview-ln {
      min-width: 32px;
      text-align: right;
      color: var(--dc-text-muted);
      user-select: none;
      flex-shrink: 0;
    }

    .dc-todo-preview-empty {
      margin: 16px;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class TodoPanelComponent {
  readonly productivity = inject(ProductivityService);

  readonly workspaceRoot = input<string>('');
  readonly projectName = input<string>('');
  readonly activeFilePath = input<string>('');
  readonly activeBufferText = input<string>('');
  readonly readFilePreview = input<((filePath: string) => Promise<string | null>) | null>(null);

  readonly openLocation = output<ProductivityNavigationTarget>();
  readonly delegateToAgentRequested = output<TodoItem>();

  readonly todoTags = TODO_TAGS;
  readonly activeTab = signal<TodoPanelTab>('project');
  readonly scopeBasedKind = signal<TodoScopeBasedKind>('changedFiles');
  readonly groupByDirectory = signal<boolean>(true);
  readonly filterBarOpen = signal<boolean>(false);
  readonly autoscrollToSource = signal<boolean>(true);
  readonly showPreview = signal<boolean>(false);
  readonly collapsedIds = signal<ReadonlySet<string>>(new Set());
  readonly selectedRowId = signal<string | null>(null);
  private readonly loadedPreviewContent = signal<{
    readonly filePath: string;
    readonly text: string;
  } | null>(null);

  readonly todoItems = computed(() => this.productivity.filteredTodos());

  readonly hasActiveFilter = computed(
    () =>
      this.productivity.todoTagFilter() !== 'ALL' ||
      this.productivity.todoSearchQuery().trim().length > 0,
  );

  readonly treeRows = computed<readonly TodoTreeRow[]>(() => {
    const items = this.todoItems();
    if (items.length === 0) {
      return [];
    }
    const collapsed = this.collapsedIds();
    const byFile = new Map<string, TodoItem[]>();
    for (const item of items) {
      const key = item.relPath || item.filePath;
      const bucket = byFile.get(key);
      if (bucket) {
        bucket.push(item);
      } else {
        byFile.set(key, [item]);
      }
    }

    const fileCount = byFile.size;
    const summaryId = 'todo-root-summary';
    const summaryExpanded = !collapsed.has(summaryId);
    const rows: TodoTreeRow[] = [
      {
        id: summaryId,
        kind: 'summary',
        depth: 0,
        label: `Found ${items.length} TODO ${items.length === 1 ? 'item' : 'items'} in ${fileCount} ${fileCount === 1 ? 'file' : 'files'}`,
        count: items.length,
        expanded: summaryExpanded,
      },
    ];
    if (!summaryExpanded) {
      return rows;
    }

    const rootLabel =
      this.projectName().trim() || this.basenameOf(this.workspaceRoot()) || 'Workspace';

    if (!this.groupByDirectory()) {
      for (const [relPath, fileTodos] of byFile.entries()) {
        const fileId = `todo-file:${relPath}`;
        const expanded = !collapsed.has(fileId);
        rows.push({
          id: fileId,
          kind: 'file',
          depth: 1,
          label: relPath,
          count: fileTodos.length,
          expanded,
          filePath: fileTodos[0]?.filePath,
        });
        if (expanded) {
          for (const todo of fileTodos) {
            rows.push({
              id: `todo-item:${todo.id}`,
              kind: 'item',
              depth: 2,
              label: todo.text,
              filePath: todo.filePath,
              item: todo,
            });
          }
        }
      }
      return rows;
    }

    interface DirNode {
      readonly id: string;
      readonly name: string;
      readonly dirs: Map<string, DirNode>;
      readonly files: Map<string, TodoItem[]>;
      count: number;
    }

    const rootNode: DirNode = {
      id: 'todo-dir:__root__',
      name: rootLabel,
      dirs: new Map(),
      files: new Map(),
      count: 0,
    };

    for (const [relPath, fileTodos] of byFile.entries()) {
      const cleanRel = relPath.replace(/\\/g, '/').replace(/^\/+/, '');
      const segments = cleanRel.split('/').filter(Boolean);
      const fileName = segments.pop() ?? cleanRel;
      let cursor = rootNode;
      cursor.count += fileTodos.length;
      let accPath = '';
      for (const seg of segments) {
        accPath = accPath ? `${accPath}/${seg}` : seg;
        let child = cursor.dirs.get(seg);
        if (!child) {
          child = {
            id: `todo-dir:${accPath}`,
            name: seg,
            dirs: new Map(),
            files: new Map(),
            count: 0,
          };
          cursor.dirs.set(seg, child);
        }
        child.count += fileTodos.length;
        cursor = child;
      }
      cursor.files.set(fileName, fileTodos);
    }

    const emitDir = (node: DirNode, depth: number): void => {
      const expanded = !collapsed.has(node.id);
      rows.push({
        id: node.id,
        kind: 'dir',
        depth,
        label: node.name,
        count: node.count,
        expanded,
      });
      if (!expanded) {
        return;
      }
      const sortedDirs = [...node.dirs.values()].sort((a, b) => a.name.localeCompare(b.name));
      for (const sub of sortedDirs) {
        emitDir(sub, depth + 1);
      }
      const sortedFiles = [...node.files.entries()].sort((a, b) => a[0].localeCompare(b[0]));
      for (const [fileName, fileTodos] of sortedFiles) {
        const fileId = `todo-file:${node.id}/${fileName}`;
        const fileExpanded = !collapsed.has(fileId);
        rows.push({
          id: fileId,
          kind: 'file',
          depth: depth + 1,
          label: fileName,
          count: fileTodos.length,
          expanded: fileExpanded,
          filePath: fileTodos[0]?.filePath,
        });
        if (fileExpanded) {
          for (const todo of fileTodos) {
            rows.push({
              id: `todo-item:${todo.id}`,
              kind: 'item',
              depth: depth + 2,
              label: todo.text,
              filePath: todo.filePath,
              item: todo,
            });
          }
        }
      }
    };

    emitDir(rootNode, 1);
    return rows;
  });

  readonly selectedTodoItem = computed<TodoItem | null>(() => {
    const selectedId = this.selectedRowId();
    const rows = this.treeRows();
    const row = rows.find((r) => r.id === selectedId);
    if (row?.item) {
      return row.item;
    }
    return this.todoItems()[0] ?? null;
  });

  readonly previewLines = computed<readonly PreviewSnippetLine[]>(() => {
    const item = this.selectedTodoItem();
    if (!item) {
      return [];
    }
    const normItem = item.filePath.replace(/\\/g, '/');
    const normActive = this.activeFilePath().replace(/\\/g, '/');
    let sourceText = '';
    if (normItem && normItem === normActive && this.activeBufferText()) {
      sourceText = this.activeBufferText();
    } else if (this.loadedPreviewContent()?.filePath === normItem) {
      sourceText = this.loadedPreviewContent()?.text ?? '';
    }
    const endLine = item.endLine && item.endLine >= item.line ? item.endLine : item.line;
    if (!sourceText) {
      const fallbackLines: PreviewSnippetLine[] = [
        {
          lineNumber: item.line,
          text: `// ${item.tag}${item.text ? `: ${item.text}` : ''}`,
          highlighted: true,
        },
      ];
      for (let i = 0; i < (item.continuationLines?.length ?? 0); i += 1) {
        fallbackLines.push({
          lineNumber: item.line + i + 1,
          text: `//   ${item.continuationLines?.[i] ?? ''}`,
          highlighted: true,
        });
      }
      return fallbackLines;
    }

    const lines = sourceText.split(/\r?\n/);
    const startIdx = Math.max(0, item.line - 5);
    const endIdx = Math.min(lines.length - 1, endLine + 4);
    const out: PreviewSnippetLine[] = [];
    for (let idx = startIdx; idx <= endIdx; idx += 1) {
      const ln = idx + 1;
      out.push({
        lineNumber: ln,
        text: lines[idx] ?? '',
        highlighted: ln >= item.line && ln <= endLine,
      });
    }
    return out;
  });

  constructor() {
    effect(() => {
      const tab = this.activeTab();
      const subscope = this.scopeBasedKind();
      const targetScope: TodoScopeFilter =
        tab === 'project' ? 'project' : tab === 'currentFile' ? 'currentFile' : subscope;
      this.productivity.setTodoScopeFilter(targetScope);
    });

    effect(() => {
      if (!this.showPreview()) {
        return;
      }
      const item = this.selectedTodoItem();
      const reader = this.readFilePreview();
      if (!item || !reader) {
        return;
      }
      const normItem = item.filePath.replace(/\\/g, '/');
      const normActive = this.activeFilePath().replace(/\\/g, '/');
      if (normItem === normActive && this.activeBufferText()) {
        return;
      }
      if (this.loadedPreviewContent()?.filePath === normItem) {
        return;
      }
      void reader(item.filePath).then((content) => {
        if (content !== null) {
          this.loadedPreviewContent.set({ filePath: normItem, text: content });
        }
      });
    });
  }

  selectTab(tab: TodoPanelTab): void {
    this.activeTab.set(tab);
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown<TodoPanelTab>(
      event,
      ['project', 'currentFile', 'scopeBased'],
      this.activeTab(),
      (next) => this.selectTab(next),
    );
  }

  onScopeBasedChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as TodoScopeBasedKind;
    this.scopeBasedKind.set(value);
  }

  onSearchInput(event: Event): void {
    this.productivity.setTodoSearchQuery((event.target as HTMLInputElement).value);
  }

  toggleFilterBar(): void {
    this.filterBarOpen.update((v) => !v);
  }

  toggleGroupByDirectory(): void {
    this.groupByDirectory.update((v) => !v);
  }

  toggleAutoscroll(): void {
    this.autoscrollToSource.update((v) => !v);
  }

  togglePreview(): void {
    this.showPreview.update((v) => !v);
  }

  refreshTodos(): void {
    void this.productivity.refreshTodosFromBackend();
  }

  expandAll(): void {
    this.collapsedIds.set(new Set());
  }

  collapseAll(): void {
    const next = new Set<string>();
    for (const row of this.treeRows()) {
      if (row.kind === 'dir' || row.kind === 'file') {
        next.add(row.id);
      }
    }
    this.collapsedIds.set(next);
  }

  toggleCollapse(rowId: string, event?: MouseEvent): void {
    event?.stopPropagation();
    this.collapsedIds.update((prev) => {
      const next = new Set(prev);
      if (next.has(rowId)) {
        next.delete(rowId);
      } else {
        next.add(rowId);
      }
      return next;
    });
  }

  onRowClick(row: TodoTreeRow): void {
    this.selectedRowId.set(row.id);
    if (row.kind === 'item' && row.item && this.autoscrollToSource()) {
      this.emitNavigation(row.item);
    }
  }

  onRowDoubleClick(row: TodoTreeRow): void {
    if (row.kind === 'item' && row.item) {
      this.emitNavigation(row.item);
    } else {
      this.toggleCollapse(row.id);
    }
  }

  navigateRelative(delta: -1 | 1): void {
    const itemRows = this.treeRows().filter((r) => r.kind === 'item' && r.item);
    if (itemRows.length === 0) {
      return;
    }
    const currentIdx = itemRows.findIndex((r) => r.id === this.selectedRowId());
    const nextIdx =
      currentIdx < 0
        ? delta > 0
          ? 0
          : itemRows.length - 1
        : (currentIdx + delta + itemRows.length) % itemRows.length;
    const target = itemRows[nextIdx];
    if (target?.item) {
      this.selectedRowId.set(target.id);
      this.emitNavigation(target.item);
    }
  }

  onTreeKeydown(event: KeyboardEvent): void {
    const rows = this.treeRows();
    if (rows.length === 0) {
      return;
    }
    const currentIdx = Math.max(
      0,
      rows.findIndex((r) => r.id === this.selectedRowId()),
    );
    const current = rows[currentIdx];
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = rows[Math.min(rows.length - 1, currentIdx + 1)];
      if (next) {
        this.selectedRowId.set(next.id);
        if (next.kind === 'item' && next.item && this.autoscrollToSource()) {
          this.emitNavigation(next.item);
        }
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = rows[Math.max(0, currentIdx - 1)];
      if (prev) {
        this.selectedRowId.set(prev.id);
        if (prev.kind === 'item' && prev.item && this.autoscrollToSource()) {
          this.emitNavigation(prev.item);
        }
      }
    } else if (event.key === 'Enter' && current) {
      event.preventDefault();
      if (current.kind === 'item' && current.item) {
        this.emitNavigation(current.item);
      } else {
        this.toggleCollapse(current.id);
      }
    } else if (
      event.key === 'ArrowRight' &&
      current &&
      current.kind !== 'item' &&
      !current.expanded
    ) {
      event.preventDefault();
      this.toggleCollapse(current.id);
    } else if (
      event.key === 'ArrowLeft' &&
      current &&
      current.kind !== 'item' &&
      current.expanded
    ) {
      event.preventDefault();
      this.toggleCollapse(current.id);
    }
  }

  basenameOf(filePath: string): string {
    const clean = filePath.replace(/\\/g, '/').replace(/\/+$/, '');
    const idx = clean.lastIndexOf('/');
    return idx >= 0 ? clean.slice(idx + 1) : clean;
  }

  private emitNavigation(item: TodoItem): void {
    this.openLocation.emit({
      filePath: item.filePath,
      relPath: item.relPath,
      line: item.line,
      column: item.column,
      reason: 'todo',
    });
  }
}
