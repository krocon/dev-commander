import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DcSymbolIconComponent,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px180,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  EditorMacro,
  HierarchyMode,
  HierarchyNode,
  PowerToolsTab,
  ProductivityNavigationTarget,
  ScratchFileEntry,
  ScratchLanguage,
  SsrMatchEntry,
  TimelineDiffRequest,
  TimelineEntry,
  TimelineSource,
  TodoScopeFilter,
  TodoTag,
} from './productivity.models';
import { ProductivityService } from './productivity.service';

interface TabDescriptor {
  readonly id: PowerToolsTab;
  readonly label: string;
  readonly icon: DcIconName;
}

interface FlattenedHierarchyRow {
  readonly node: HierarchyNode;
  readonly depth: number;
  readonly hasChildren: boolean;
  readonly expanded: boolean;
}

const POWER_TOOLS_TABS: readonly TabDescriptor[] = [
  { id: 'scratches', label: 'Scratches', icon: 'file-code' },
  { id: 'ssr', label: 'Structural Search', icon: 'search' },
  { id: 'todos', label: 'TODOs', icon: 'check-square' },
  { id: 'hierarchy', label: 'Hierarchy', icon: 'list-tree' },
  { id: 'timeline', label: 'Timeline', icon: 'history' },
  { id: 'macros', label: 'Macros', icon: 'record' },
];

const SCRATCH_LANGUAGES: readonly { readonly id: ScratchLanguage; readonly label: string }[] = [
  { id: 'typescript', label: 'TypeScript' },
  { id: 'json', label: 'JSON' },
  { id: 'sql', label: 'SQL' },
  { id: 'http', label: 'HTTP' },
  { id: 'rust', label: 'Rust' },
  { id: 'markdown', label: 'Markdown' },
];

const TODO_TAGS: readonly ('ALL' | TodoTag)[] = ['ALL', 'TODO', 'FIXME', 'HACK', 'NOTE', 'BUG'];

@Component({
  selector: 'dc-power-tools-panel',
  imports: [DataGridComponent, DcIconComponent, DcFileIconComponent, DcSymbolIconComponent],
  host: {
    class: 'dc-power-tools-host',
  },
  template: `
    <section class="dc-pt-panel" aria-label="Power Tools Workbench Panel">
      <header class="dc-pt-header">
        <div class="dc-pt-title">
          <dc-icon name="layers" [size]="15" tone="accent" />
          <span>Power Tools</span>
          @if (productivity.viewModes().lightEditMode) {
            <span class="dc-pt-pill dc-pt-pill-warn">LightEdit</span>
          }
          @if (productivity.activeViewModeLabel() !== 'Standard') {
            <span class="dc-pt-pill dc-pt-pill-accent">
              {{ productivity.activeViewModeLabel() }}
            </span>
          }
        </div>

        <div class="dc-pt-modes" role="group" aria-label="View mode quick toggles">
          <button
            type="button"
            class="dc-pt-chip"
            [class.active]="productivity.viewModes().zenMode"
            [attr.aria-pressed]="productivity.viewModes().zenMode"
            title="Toggle Zen Mode"
            (click)="productivity.toggleViewMode('zenMode')"
          >
            <dc-icon name="maximize" [size]="12" />
            <span>Zen</span>
          </button>
          <button
            type="button"
            class="dc-pt-chip"
            [class.active]="productivity.viewModes().presentationMode"
            [attr.aria-pressed]="productivity.viewModes().presentationMode"
            title="Toggle Presentation Mode"
            (click)="productivity.toggleViewMode('presentationMode')"
          >
            <dc-icon name="eye" [size]="12" />
            <span>Present</span>
          </button>
          <button
            type="button"
            class="dc-pt-chip"
            [class.active]="productivity.viewModes().screencastMode"
            [attr.aria-pressed]="productivity.viewModes().screencastMode"
            title="Toggle Screencast Keystroke HUD"
            (click)="productivity.toggleViewMode('screencastMode')"
          >
            <dc-icon name="keyboard" [size]="12" />
            <span>HUD</span>
          </button>
          <button
            type="button"
            class="dc-pt-chip"
            [class.active]="productivity.viewModes().shortcutTrainerEnabled"
            [attr.aria-pressed]="productivity.viewModes().shortcutTrainerEnabled"
            title="Toggle Shortcut Trainer"
            (click)="productivity.toggleViewMode('shortcutTrainerEnabled')"
          >
            <dc-icon name="sparkles" [size]="12" />
            <span>Trainer ({{ productivity.totalMissedShortcuts() }})</span>
          </button>
        </div>
      </header>

      <div class="dc-pt-tabs" role="tablist" aria-label="Power Tools sections">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-pt-tab"
            [id]="'dc-pt-tab-' + tab.id"
            [class.active]="activeTab() === tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
            [attr.aria-controls]="'dc-pt-panel-' + tab.id"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTabsKeydown($event)"
          >
            <dc-icon [name]="tab.icon" [size]="13" />
            <span>{{ tab.label }}</span>
            <span class="dc-pt-tab-badge">{{ tabCount(tab.id) }}</span>
          </button>
        }
      </div>

      <div
        class="dc-pt-body"
        role="tabpanel"
        [id]="'dc-pt-panel-' + activeTab()"
        [attr.aria-labelledby]="'dc-pt-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('scratches') {
            <div class="dc-pt-toolbar">
              <select
                class="dc-pt-select"
                aria-label="New scratch language"
                [value]="newScratchLang()"
                (change)="onScratchLangChange($event)"
              >
                @for (lang of scratchLanguages; track lang.id) {
                  <option [value]="lang.id">{{ lang.label }}</option>
                }
              </select>
              <input
                type="text"
                class="dc-pt-input"
                placeholder="Optional scratch filename..."
                aria-label="Scratch filename"
                [value]="newScratchName()"
                (input)="onScratchNameInput($event)"
                (keydown.enter)="createScratch()"
              />
              <button type="button" class="dc-pt-btn dc-pt-btn-accent" (click)="createScratch()">
                <dc-icon name="plus" [size]="12" />
                <span>New Scratch</span>
              </button>
            </div>

            <div class="dc-pt-split">
              <div class="dc-pt-list-pane" role="listbox" aria-label="Scratch files">
                @for (scratch of productivity.scratches(); track scratch.id) {
                  <div
                    class="dc-pt-list-row"
                    [class.selected]="productivity.activeScratch()?.id === scratch.id"
                  >
                    <button
                      type="button"
                      role="option"
                      class="dc-pt-list-btn"
                      [attr.aria-selected]="productivity.activeScratch()?.id === scratch.id"
                      (click)="productivity.selectScratch(scratch.id)"
                    >
                      <dc-file-icon [path]="scratch.name" [size]="14" />
                      <span class="dc-pt-list-copy">
                        <span class="dc-pt-list-name">{{ scratch.name }}</span>
                        <span class="dc-pt-list-meta">
                          {{ scratch.language }} - {{ scratch.byteLen }} B
                        </span>
                      </span>
                    </button>
                    <button
                      type="button"
                      class="dc-pt-icon-btn"
                      [attr.aria-label]="'Delete scratch ' + scratch.name"
                      title="Delete scratch"
                      (click)="productivity.deleteScratch(scratch.id)"
                    >
                      <dc-icon name="trash" [size]="12" />
                    </button>
                  </div>
                } @empty {
                  <div class="dc-pt-empty">No scratch files yet. Create one above.</div>
                }
              </div>

              <div class="dc-pt-editor-pane">
                @if (productivity.activeScratch(); as scratch) {
                  <div class="dc-pt-subbar">
                    <span class="dc-pt-mono">{{ scratch.path }}</span>
                    <div class="dc-pt-btn-group">
                      <button
                        type="button"
                        class="dc-pt-btn dc-pt-btn-accent"
                        (click)="productivity.runScratch(scratch.id)"
                      >
                        <dc-icon name="play" [size]="12" />
                        <span>Run</span>
                      </button>
                      <button
                        type="button"
                        class="dc-pt-btn"
                        (click)="openScratchInEditor.emit(scratch)"
                      >
                        <dc-icon name="external-link" [size]="12" />
                        <span>Open Tab</span>
                      </button>
                    </div>
                  </div>

                  <textarea
                    class="dc-pt-textarea"
                    [attr.aria-label]="'Edit scratch ' + scratch.name"
                    [value]="scratch.content"
                    (input)="onScratchContentInput(scratch.id, $event)"
                  ></textarea>

                  @if (scratch.lastRunOutput) {
                    <div
                      class="dc-pt-output"
                      role="status"
                      aria-live="polite"
                      [attr.data-status]="scratch.lastRunStatus ?? 'idle'"
                    >
                      {{ scratch.lastRunOutput }}
                    </div>
                  }
                } @else {
                  <div class="dc-pt-empty">Select or create a scratch file to begin editing.</div>
                }
              </div>
            </div>
          }

          @case ('ssr') {
            <div class="dc-pt-toolbar dc-pt-toolbar-wrap">
              <div class="dc-pt-presets" role="group" aria-label="Curated SSR presets">
                @for (tpl of productivity.ssrTemplates(); track tpl.id) {
                  <button
                    type="button"
                    class="dc-pt-chip"
                    [class.active]="productivity.ssrSearchPattern() === tpl.searchPattern"
                    [title]="tpl.description"
                    (click)="applySsrTemplate(tpl.id)"
                  >
                    {{ tpl.name }}
                  </button>
                }
              </div>

              <div class="dc-pt-ssr-inputs">
                <input
                  type="text"
                  class="dc-pt-input dc-pt-mono"
                  placeholder="Search pattern (e.g. console.log($ARG$))"
                  aria-label="Structural search pattern"
                  [value]="productivity.ssrSearchPattern()"
                  (input)="onSsrPatternInput($event)"
                  (keydown.enter)="runSsrSearch()"
                />
                <input
                  type="text"
                  class="dc-pt-input dc-pt-mono"
                  placeholder="Replace template (e.g. logger.debug($ARG$))"
                  aria-label="Structural replacement template"
                  [value]="productivity.ssrReplaceTemplate()"
                  (input)="onSsrReplaceInput($event)"
                  (keydown.enter)="runSsrSearch()"
                />
                <button type="button" class="dc-pt-btn dc-pt-btn-accent" (click)="runSsrSearch()">
                  <dc-icon name="search" [size]="12" />
                  <span>Search</span>
                </button>
                <button
                  type="button"
                  class="dc-pt-btn"
                  [disabled]="pendingSsrCount() === 0"
                  (click)="applyAllSsr()"
                >
                  <dc-icon name="replace-all" [size]="12" />
                  <span>Replace All ({{ pendingSsrCount() }})</span>
                </button>
              </div>
            </div>

            <div class="dc-pt-grid-wrap">
              @if (productivity.ssrMatches().length === 0) {
                <div class="dc-pt-empty">No structural matches found for current pattern.</div>
              } @else {
                <dc-data-grid
                  [tableModel]="ssrTableModel()"
                  [tableOptions]="ssrTableOptions"
                  ariaLabel="Structural search matches"
                />
              }
            </div>

            @if (selectedSsrMatch(); as match) {
              <div class="dc-pt-action-bar">
                <span class="dc-pt-mono">
                  {{ match.relPath }}:{{ match.line }} -> {{ match.replacementPreview }}
                </span>
                <div class="dc-pt-btn-group">
                  <button
                    type="button"
                    class="dc-pt-btn dc-pt-btn-accent"
                    [disabled]="!!match.applied"
                    (click)="productivity.applySsrMatch(match.id)"
                  >
                    <dc-icon name="replace" [size]="12" />
                    <span>{{ match.applied ? 'Applied' : 'Replace Match' }}</span>
                  </button>
                  <button type="button" class="dc-pt-btn" (click)="navigateToSsr(match)">
                    <dc-icon name="external-link" [size]="12" />
                    <span>Open</span>
                  </button>
                </div>
              </div>
            }
          }

          @case ('todos') {
            <div class="dc-pt-toolbar dc-pt-toolbar-wrap">
              <div class="dc-pt-btn-group" role="group" aria-label="TODO scope filter">
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="productivity.todoScopeFilter() === 'project'"
                  [attr.aria-pressed]="productivity.todoScopeFilter() === 'project'"
                  (click)="setTodoScope('project')"
                >
                  Project
                </button>
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="productivity.todoScopeFilter() === 'currentFile'"
                  [attr.aria-pressed]="productivity.todoScopeFilter() === 'currentFile'"
                  (click)="setTodoScope('currentFile')"
                >
                  Current File
                </button>
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="productivity.todoScopeFilter() === 'changedFiles'"
                  [attr.aria-pressed]="productivity.todoScopeFilter() === 'changedFiles'"
                  (click)="setTodoScope('changedFiles')"
                >
                  Changed Files
                </button>
              </div>

              <div class="dc-pt-btn-group" role="group" aria-label="TODO tag filter">
                @for (tag of todoTags; track tag) {
                  <button
                    type="button"
                    class="dc-pt-chip"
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
                class="dc-pt-input"
                placeholder="Filter TODO text or path..."
                aria-label="Filter TODO items"
                [value]="productivity.todoSearchQuery()"
                (input)="onTodoSearchInput($event)"
              />
            </div>

            <div class="dc-pt-grid-wrap">
              @if (productivity.filteredTodos().length === 0) {
                <div class="dc-pt-empty">
                  No TODO items match the selected scope and tag filter.
                </div>
              } @else {
                <dc-data-grid
                  [tableModel]="todoTableModel()"
                  [tableOptions]="todoTableOptions"
                  ariaLabel="TODO explorer results"
                />
              }
            </div>
          }

          @case ('hierarchy') {
            <div class="dc-pt-toolbar dc-pt-toolbar-wrap">
              <div class="dc-pt-btn-group" role="group" aria-label="Hierarchy type">
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="hierarchyMode() === 'call'"
                  [attr.aria-pressed]="hierarchyMode() === 'call'"
                  (click)="hierarchyMode.set('call')"
                >
                  Call Hierarchy
                </button>
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="hierarchyMode() === 'type'"
                  [attr.aria-pressed]="hierarchyMode() === 'type'"
                  (click)="hierarchyMode.set('type')"
                >
                  Type Hierarchy
                </button>
              </div>

              @if (hierarchyMode() === 'call') {
                <div class="dc-pt-btn-group" role="group" aria-label="Call hierarchy direction">
                  <button
                    type="button"
                    class="dc-pt-chip"
                    [class.active]="productivity.callHierarchyDirection() === 'incoming'"
                    [attr.aria-pressed]="productivity.callHierarchyDirection() === 'incoming'"
                    (click)="productivity.setCallHierarchyDirection('incoming')"
                  >
                    Incoming Calls
                  </button>
                  <button
                    type="button"
                    class="dc-pt-chip"
                    [class.active]="productivity.callHierarchyDirection() === 'outgoing'"
                    [attr.aria-pressed]="productivity.callHierarchyDirection() === 'outgoing'"
                    (click)="productivity.setCallHierarchyDirection('outgoing')"
                  >
                    Outgoing Calls
                  </button>
                </div>
              } @else {
                <div class="dc-pt-btn-group" role="group" aria-label="Type hierarchy direction">
                  <button
                    type="button"
                    class="dc-pt-chip"
                    [class.active]="productivity.typeHierarchyDirection() === 'supertypes'"
                    [attr.aria-pressed]="productivity.typeHierarchyDirection() === 'supertypes'"
                    (click)="productivity.setTypeHierarchyDirection('supertypes')"
                  >
                    Supertypes
                  </button>
                  <button
                    type="button"
                    class="dc-pt-chip"
                    [class.active]="productivity.typeHierarchyDirection() === 'subtypes'"
                    [attr.aria-pressed]="productivity.typeHierarchyDirection() === 'subtypes'"
                    (click)="productivity.setTypeHierarchyDirection('subtypes')"
                  >
                    Subtypes
                  </button>
                </div>
              }

              <input
                type="text"
                class="dc-pt-input dc-pt-mono"
                placeholder="Symbol or type name..."
                aria-label="Inspect hierarchy target symbol"
                [value]="hierarchyQuery()"
                (input)="onHierarchyQueryInput($event)"
                (keydown.enter)="inspectHierarchy()"
              />
              <button type="button" class="dc-pt-btn dc-pt-btn-accent" (click)="inspectHierarchy()">
                <dc-icon name="search" [size]="12" />
                <span>Inspect</span>
              </button>
            </div>

            <div class="dc-pt-tree" role="tree" aria-label="Symbol hierarchy tree">
              @for (row of flattenedHierarchy(); track row.node.id) {
                <div
                  class="dc-pt-tree-row"
                  role="treeitem"
                  [class.selected]="selectedHierarchyNodeId() === row.node.id"
                  [attr.aria-selected]="selectedHierarchyNodeId() === row.node.id"
                  [attr.aria-expanded]="row.hasChildren ? row.expanded : null"
                  [style.padding-left.px]="8 + row.depth * 18"
                >
                  @if (row.hasChildren) {
                    <button
                      type="button"
                      class="dc-pt-icon-btn"
                      [attr.aria-label]="(row.expanded ? 'Collapse ' : 'Expand ') + row.node.name"
                      (click)="toggleHierarchyNode(row.node.id)"
                    >
                      <dc-icon
                        [name]="row.expanded ? 'chevron-down' : 'chevron-right'"
                        [size]="12"
                      />
                    </button>
                  } @else {
                    <span class="dc-pt-tree-spacer" aria-hidden="true"></span>
                  }

                  <button
                    type="button"
                    class="dc-pt-tree-btn"
                    (click)="navigateToHierarchyNode(row.node)"
                  >
                    <dc-symbol-icon [kind]="row.node.symbolKind" [size]="14" />
                    <span class="dc-pt-tree-name">{{ row.node.name }}</span>
                    @if (row.node.detail) {
                      <span class="dc-pt-tree-detail">{{ row.node.detail }}</span>
                    }
                    <span class="dc-pt-tree-loc">{{ row.node.relPath }}:{{ row.node.line }}</span>
                  </button>
                </div>
              } @empty {
                <div class="dc-pt-empty">No hierarchy nodes found.</div>
              }
            </div>
          }

          @case ('timeline') {
            <div class="dc-pt-toolbar dc-pt-toolbar-wrap">
              <div class="dc-pt-btn-group" role="group" aria-label="Timeline source filter">
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="productivity.timelineSourceFilter() === 'all'"
                  [attr.aria-pressed]="productivity.timelineSourceFilter() === 'all'"
                  (click)="setTimelineFilter('all')"
                >
                  All
                </button>
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="productivity.timelineSourceFilter() === 'git'"
                  [attr.aria-pressed]="productivity.timelineSourceFilter() === 'git'"
                  (click)="setTimelineFilter('git')"
                >
                  <dc-icon name="git-commit" [size]="12" />
                  <span>Git</span>
                </button>
                <button
                  type="button"
                  class="dc-pt-chip"
                  [class.active]="productivity.timelineSourceFilter() === 'localHistory'"
                  [attr.aria-pressed]="productivity.timelineSourceFilter() === 'localHistory'"
                  (click)="setTimelineFilter('localHistory')"
                >
                  <dc-icon name="clock" [size]="12" />
                  <span>Local History</span>
                </button>
              </div>

              <div class="dc-pt-file-badge">
                <dc-file-icon [path]="productivity.activeFilePath()" [size]="14" />
                <span class="dc-pt-mono">{{ shortFilePath(productivity.activeFilePath()) }}</span>
              </div>

              <button type="button" class="dc-pt-btn" (click)="captureSnapshot()">
                <dc-icon name="save" [size]="12" />
                <span>Save Snapshot</span>
              </button>
            </div>

            <div class="dc-pt-grid-wrap">
              @if (productivity.filteredTimelineEntries().length === 0) {
                <div class="dc-pt-empty">No timeline entries for active file.</div>
              } @else {
                <dc-data-grid
                  [tableModel]="timelineTableModel()"
                  [tableOptions]="timelineTableOptions"
                  ariaLabel="File timeline combining Git commits and Local History"
                />
              }
            </div>

            @if (selectedTimelineEntry(); as entry) {
              <div class="dc-pt-action-bar">
                <span class="dc-pt-mono">
                  [{{ entry.source === 'git' ? 'Git' : 'Local History' }} {{ entry.refId }}]
                  {{ entry.title }}
                </span>
                <button
                  type="button"
                  class="dc-pt-btn dc-pt-btn-accent"
                  (click)="emitTimelineDiff(entry)"
                >
                  <dc-icon name="git-diff" [size]="12" />
                  <span>Compare with Current</span>
                </button>
              </div>
            }
          }

          @case ('macros') {
            <div class="dc-pt-toolbar dc-pt-toolbar-wrap">
              @if (!productivity.recordingMacro()) {
                <button
                  type="button"
                  class="dc-pt-btn dc-pt-btn-danger"
                  (click)="productivity.startMacroRecording()"
                >
                  <dc-icon name="record" [size]="12" />
                  <span>Start Recording</span>
                </button>
              } @else {
                <button
                  type="button"
                  class="dc-pt-btn dc-pt-btn-accent"
                  [disabled]="productivity.recordedSteps().length === 0"
                  (click)="stopAndSaveMacro()"
                >
                  <dc-icon name="stop" [size]="12" />
                  <span>Stop &amp; Save ({{ productivity.recordedSteps().length }})</span>
                </button>
                <button type="button" class="dc-pt-btn" (click)="cancelMacroRecording()">
                  <dc-icon name="close" [size]="12" />
                  <span>Cancel</span>
                </button>
                <span class="dc-pt-status-note">
                  Run editor or workbench actions to record steps automatically.
                </span>
              }

              <input
                type="text"
                class="dc-pt-input"
                placeholder="Macro name..."
                aria-label="Macro name"
                [value]="newMacroName()"
                (input)="onMacroNameInput($event)"
                (keydown.enter)="stopAndSaveMacro()"
              />

              @if (productivity.lastPlayedMacro(); as played) {
                <span class="dc-pt-status-note">
                  Last played: {{ played.name }} ({{ played.runCount }}x)
                </span>
              }
            </div>

            <div class="dc-pt-grid-wrap">
              @if (productivity.macros().length === 0) {
                <div class="dc-pt-empty">
                  No saved macros. Press Start Recording to capture editor commands.
                </div>
              } @else {
                <dc-data-grid
                  [tableModel]="macroTableModel()"
                  [tableOptions]="macroTableOptions"
                  ariaLabel="Saved editor macros"
                />
              }
            </div>

            @if (selectedMacro(); as macro) {
              <div class="dc-pt-action-bar">
                <div class="dc-pt-macro-steps">
                  <span class="dc-pt-macro-title">{{ macro.name }}:</span>
                  @for (step of macro.steps; track step.id) {
                    <span class="dc-pt-step-pill">{{ step.label }}</span>
                  }
                </div>
                <div class="dc-pt-btn-group">
                  <button
                    type="button"
                    class="dc-pt-btn dc-pt-btn-accent"
                    (click)="playMacro(macro)"
                  >
                    <dc-icon name="play" [size]="12" />
                    <span>Play</span>
                  </button>
                  <button
                    type="button"
                    class="dc-pt-btn"
                    [attr.aria-label]="'Delete macro ' + macro.name"
                    (click)="deleteMacro(macro.id)"
                  >
                    <dc-icon name="trash" [size]="12" />
                    <span>Delete</span>
                  </button>
                </div>
              </div>
            }
          }
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-pt-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-pt-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
      flex-shrink: 0;
    }

    .dc-pt-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
    }

    .dc-pt-pill {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 10px;
      font-weight: 600;
    }

    .dc-pt-pill-accent {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .dc-pt-pill-warn {
      background: color-mix(in oklab, var(--dc-warning) 18%, var(--dc-bg-surface));
      color: var(--dc-warning);
    }

    .dc-pt-modes,
    .dc-pt-btn-group,
    .dc-pt-presets {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-wrap: wrap;
    }

    .dc-pt-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-pt-tab {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 5px 9px;
      border: 1px solid transparent;
      border-bottom: 2px solid transparent;
      border-radius: var(--dc-radius-sm) var(--dc-radius-sm) 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-pt-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-pt-tab.active {
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      border-color: var(--dc-border-subtle);
      border-bottom-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-pt-tab-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-pt-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-pt-toolbar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-pt-toolbar-wrap {
      flex-wrap: wrap;
    }

    .dc-pt-ssr-inputs {
      display: flex;
      align-items: center;
      gap: 6px;
      flex: 1 1 100%;
      flex-wrap: wrap;
    }

    .dc-pt-input,
    .dc-pt-select {
      height: 24px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-pt-input {
      flex: 1;
      min-width: 140px;
    }

    .dc-pt-btn,
    .dc-pt-chip,
    .dc-pt-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-pt-icon-btn {
      width: 22px;
      height: 22px;
      padding: 0;
      border-color: transparent;
      background: transparent;
      color: var(--dc-text-muted);
    }

    .dc-pt-chip {
      height: 22px;
      padding: 0 7px;
      color: var(--dc-text-muted);
    }

    .dc-pt-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-pt-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-pt-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-pt-btn:hover:not(:disabled),
    .dc-pt-chip:hover,
    .dc-pt-icon-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-pt-btn-accent:hover:not(:disabled) {
      filter: brightness(1.06);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-pt-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-pt-tab:focus-visible,
    .dc-pt-btn:focus-visible,
    .dc-pt-chip:focus-visible,
    .dc-pt-icon-btn:focus-visible,
    .dc-pt-input:focus-visible,
    .dc-pt-select:focus-visible,
    .dc-pt-list-btn:focus-visible,
    .dc-pt-tree-btn:focus-visible,
    .dc-pt-textarea:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-pt-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-columns: 220px minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      overflow: hidden;
    }

    @container (max-width: 520px) {
      .dc-pt-split {
        grid-template-columns: minmax(0, 1fr);
        grid-template-rows: minmax(110px, 35%) minmax(0, 1fr);
      }

      .dc-pt-list-pane {
        border-right: none;
        border-bottom: 1px solid var(--dc-border-subtle);
      }
    }

    .dc-pt-list-pane {
      border-right: 1px solid var(--dc-border-subtle);
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-pt-list-row {
      display: flex;
      align-items: center;
      gap: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid transparent;
    }

    .dc-pt-list-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-pt-list-row.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-pt-list-btn {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 7px;
      padding: 5px 6px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-pt-list-copy {
      display: flex;
      flex-direction: column;
      min-width: 0;
    }

    .dc-pt-list-name {
      font-size: 12px;
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-pt-list-meta {
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-pt-editor-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
    }

    .dc-pt-subbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-pt-textarea {
      flex: 1;
      min-height: 110px;
      padding: 10px;
      border: none;
      resize: none;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      line-height: 1.5;
    }

    .dc-pt-output {
      padding: 6px 10px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-success);
    }

    .dc-pt-output[data-status='error'] {
      color: var(--dc-danger);
    }

    .dc-pt-grid-wrap {
      flex: 1;
      min-height: 140px;
      overflow: hidden;
    }

    .dc-pt-tree {
      flex: 1;
      overflow-y: auto;
      padding: 4px 0;
    }

    .dc-pt-tree-row {
      display: flex;
      align-items: center;
      gap: 4px;
      padding-right: 8px;
      min-height: 26px;
    }

    .dc-pt-tree-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-pt-tree-row.selected {
      background: var(--dc-bg-selected);
    }

    .dc-pt-tree-spacer {
      width: 22px;
      flex-shrink: 0;
    }

    .dc-pt-tree-btn {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 7px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      font-size: 12px;
      padding: 3px 4px;
      cursor: pointer;
    }

    .dc-pt-tree-name {
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-pt-tree-detail {
      color: var(--dc-text-muted);
      font-size: 11px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-pt-tree-loc {
      margin-left: auto;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-pt-file-badge {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      font-size: 11px;
    }

    .dc-pt-action-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
      flex-shrink: 0;
    }

    .dc-pt-macro-steps {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-wrap: wrap;
    }

    .dc-pt-macro-title {
      font-weight: 600;
      font-size: 11px;
    }

    .dc-pt-step-pill {
      padding: 1px 6px;
      border-radius: 3px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-pt-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-pt-status-note {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-pt-empty {
      padding: 24px 16px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class PowerToolsPanelComponent {
  readonly productivity = inject(ProductivityService);

  readonly activeFilePath = input<string>('/workspace/dev-commander/apps/ide/src/app/app.ts');
  readonly activeFileContent = input<string>('');
  readonly workspaceRoot = input<string>('');
  readonly activeSymbol = input<string>('openWorkbenchTab');
  readonly initialTab = input<PowerToolsTab>('scratches');

  readonly navigate = output<ProductivityNavigationTarget>();
  readonly openTimelineDiff = output<TimelineDiffRequest>();
  readonly openScratchInEditor = output<ScratchFileEntry>();
  readonly macroPlaybackRequested = output<EditorMacro>();

  readonly tabs = POWER_TOOLS_TABS;
  readonly scratchLanguages = SCRATCH_LANGUAGES;
  readonly todoTags = TODO_TAGS;

  readonly activeTab = signal<PowerToolsTab>('scratches');
  readonly newScratchLang = signal<ScratchLanguage>('typescript');
  readonly newScratchName = signal<string>('');
  readonly hierarchyMode = signal<HierarchyMode>('call');
  readonly hierarchyQuery = signal<string>('openWorkbenchTab');
  readonly collapsedNodeIds = signal<ReadonlySet<string>>(new Set());
  readonly selectedHierarchyNodeId = signal<string | null>(null);
  readonly newMacroName = signal<string>('');

  readonly selectedSsrIndex = signal<number>(0);
  readonly selectedTimelineIndex = signal<number>(0);
  readonly selectedMacroIndex = signal<number>(0);

  readonly pendingSsrCount = computed<number>(
    () => this.productivity.ssrMatches().filter((item) => !item.applied).length,
  );

  readonly selectedSsrMatch = computed<SsrMatchEntry | null>(() => {
    const list = this.productivity.ssrMatches();
    return list[this.selectedSsrIndex()] ?? list[0] ?? null;
  });

  readonly selectedTimelineEntry = computed<TimelineEntry | null>(() => {
    const list = this.productivity.filteredTimelineEntries();
    return list[this.selectedTimelineIndex()] ?? list[0] ?? null;
  });

  readonly selectedMacro = computed<EditorMacro | null>(() => {
    const list = this.productivity.macros();
    return list[this.selectedMacroIndex()] ?? list[0] ?? null;
  });

  readonly flattenedHierarchy = computed<readonly FlattenedHierarchyRow[]>(() => {
    const roots =
      this.hierarchyMode() === 'call'
        ? this.productivity.callHierarchy()
        : this.productivity.typeHierarchy();
    const collapsed = this.collapsedNodeIds();
    const out: FlattenedHierarchyRow[] = [];

    const visit = (nodes: readonly HierarchyNode[], depth: number): void => {
      for (const node of nodes) {
        const hasChildren = node.children.length > 0;
        const expanded = !collapsed.has(node.id);
        out.push({ node, depth, hasChildren, expanded });
        if (hasChildren && expanded) {
          visit(node.children, depth + 1);
        }
      }
    };

    visit(roots, 0);
    return out;
  });

  readonly ssrTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    this.selectedSsrIndex.set(rowIndex);
  });

  readonly ssrTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.ssrMatches().map((match) => ({
      file: match.relPath,
      line: `${match.line}:${match.column}`,
      matched: match.matchedText,
      replacement: match.replacementPreview,
      status: match.applied ? 'APPLIED' : 'MATCH',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px180 }),
        ColumnDef.create({ property: 'line', headerLabel: 'Ln:Col', width: px70 }),
        ColumnDef.create({ property: 'matched', headerLabel: 'Match', width: px220 }),
        ColumnDef.create({ property: 'replacement', headerLabel: 'Replacement', width: px220 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px80 }),
      ],
    });
  });

  readonly todoTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    const item = this.productivity.filteredTodos()[rowIndex];
    if (item) {
      this.navigate.emit({
        filePath: item.filePath,
        relPath: item.relPath,
        line: item.line,
        column: item.column,
        reason: 'todo',
      });
    }
  });

  readonly todoTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.filteredTodos().map((item) => ({
      tag: item.tag,
      file: item.relPath,
      line: `${item.line}:${item.column}`,
      text: item.text,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'tag', headerLabel: 'Tag', width: px80 }),
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px180 }),
        ColumnDef.create({ property: 'line', headerLabel: 'Ln:Col', width: px70 }),
        ColumnDef.create({ property: 'text', headerLabel: 'Comment', width: px220 }),
      ],
    });
  });

  readonly timelineTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedTimelineIndex.set(rowIndex);
    },
  );

  readonly timelineTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.filteredTimelineEntries().map((entry) => ({
      source: entry.source === 'git' ? 'Git' : 'Local History',
      title: entry.title,
      ref: entry.refId,
      author: entry.author,
      when: entry.relativeTime,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'source', headerLabel: 'Source', width: px100 }),
        ColumnDef.create({ property: 'title', headerLabel: 'Revision / Event', width: px220 }),
        ColumnDef.create({ property: 'ref', headerLabel: 'Ref', width: px100 }),
        ColumnDef.create({ property: 'author', headerLabel: 'Author', width: px120 }),
        ColumnDef.create({ property: 'when', headerLabel: 'When', width: px90 }),
      ],
    });
  });

  readonly macroTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    this.selectedMacroIndex.set(rowIndex);
  });

  readonly macroTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.macros().map((macro) => ({
      name: macro.name,
      steps: `${macro.steps.length} steps`,
      runs: `${macro.runCount}x`,
      description: macro.description ?? '-',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Macro Name', width: px180 }),
        ColumnDef.create({ property: 'steps', headerLabel: 'Steps', width: px80 }),
        ColumnDef.create({ property: 'runs', headerLabel: 'Runs', width: px70 }),
        ColumnDef.create({ property: 'description', headerLabel: 'Description', width: px220 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });

    effect(() => {
      this.productivity.setActiveFilePath(this.activeFilePath());
    });

    effect(() => {
      const symbol = this.activeSymbol();
      if (symbol) {
        this.hierarchyQuery.set(symbol);
      }
    });

    effect(() => {
      const seq = this.productivity.requestedHierarchySeq();
      const mode = this.productivity.requestedHierarchyMode();
      if (seq > 0 && mode) {
        this.activeTab.set('hierarchy');
        this.hierarchyMode.set(mode);
        const target =
          mode === 'call'
            ? this.productivity.callHierarchyTarget()
            : this.productivity.typeHierarchyTarget();
        if (target) {
          this.hierarchyQuery.set(target);
        }
        this.collapsedNodeIds.set(new Set());
      }
    });
  }

  tabCount(tab: PowerToolsTab): number {
    switch (tab) {
      case 'scratches':
        return this.productivity.scratches().length;
      case 'ssr':
        return this.productivity.ssrMatches().length;
      case 'todos':
        return this.productivity.filteredTodos().length;
      case 'hierarchy':
        return this.flattenedHierarchy().length;
      case 'timeline':
        return this.productivity.filteredTimelineEntries().length;
      case 'macros':
        return this.productivity.macros().length;
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
  }

  onScratchLangChange(event: Event): void {
    const selectEl = event.target as HTMLSelectElement;
    this.newScratchLang.set(selectEl.value as ScratchLanguage);
  }

  onScratchNameInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.newScratchName.set(inputEl.value);
  }

  createScratch(): void {
    this.productivity.createScratch(this.newScratchLang(), this.newScratchName() || undefined);
    this.newScratchName.set('');
  }

  onScratchContentInput(id: string, event: Event): void {
    const textarea = event.target as HTMLTextAreaElement;
    this.productivity.updateScratchContent(id, textarea.value);
  }

  applySsrTemplate(templateId: string): void {
    this.productivity.applySsrTemplate(templateId);
    this.selectedSsrIndex.set(0);
  }

  onSsrPatternInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.ssrSearchPattern.set(inputEl.value);
  }

  onSsrReplaceInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.ssrReplaceTemplate.set(inputEl.value);
  }

  runSsrSearch(): void {
    this.productivity.structuralSearch(
      this.productivity.ssrSearchPattern(),
      this.productivity.ssrReplaceTemplate(),
    );
    this.selectedSsrIndex.set(0);
  }

  applyAllSsr(): void {
    this.productivity.applyAllSsrMatches();
  }

  navigateToSsr(match: SsrMatchEntry): void {
    this.navigate.emit({
      filePath: match.filePath,
      relPath: match.relPath,
      line: match.line,
      column: match.column,
      reason: 'ssr',
    });
  }

  setTodoScope(scope: TodoScopeFilter): void {
    this.productivity.setTodoScopeFilter(scope);
  }

  onTodoSearchInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.setTodoSearchQuery(inputEl.value);
  }

  onHierarchyQueryInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.hierarchyQuery.set(inputEl.value);
  }

  inspectHierarchy(): void {
    const target = this.hierarchyQuery().trim();
    if (this.hierarchyMode() === 'call') {
      this.productivity.loadCallHierarchy(target);
    } else {
      this.productivity.loadTypeHierarchy(target);
    }
    this.collapsedNodeIds.set(new Set());
  }

  toggleHierarchyNode(id: string): void {
    this.collapsedNodeIds.update((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  navigateToHierarchyNode(node: HierarchyNode): void {
    this.selectedHierarchyNodeId.set(node.id);
    this.navigate.emit({
      filePath: node.filePath,
      relPath: node.relPath,
      line: node.line,
      column: node.column,
      reason: 'hierarchy',
    });
  }

  setTimelineFilter(source: 'all' | TimelineSource): void {
    this.productivity.setTimelineSourceFilter(source);
    this.selectedTimelineIndex.set(0);
  }

  captureSnapshot(): void {
    const active = this.productivity.activeFilePath();
    const bufferText = this.activeFileContent();
    this.productivity.addLocalHistorySnapshot(active, 'Manual snapshot', bufferText, bufferText);
    this.selectedTimelineIndex.set(0);
  }

  emitTimelineDiff(entry: TimelineEntry): void {
    const currentText = this.activeFileContent();
    this.openTimelineDiff.emit(
      this.productivity.buildTimelineDiffRequest(entry, currentText || undefined),
    );
  }

  onMacroNameInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.newMacroName.set(inputEl.value);
  }

  cancelMacroRecording(): void {
    this.productivity.stopMacroRecording();
    this.newMacroName.set('');
  }

  stopAndSaveMacro(): void {
    if (this.productivity.recordedSteps().length === 0) {
      return;
    }
    const name = this.newMacroName().trim() || `Macro ${this.productivity.macros().length + 1}`;
    this.productivity.stopMacroRecording(name);
    this.newMacroName.set('');
    this.selectedMacroIndex.set(0);
  }

  playMacro(macro: EditorMacro): void {
    const played = this.productivity.playbackMacro(macro.id);
    if (played) {
      this.macroPlaybackRequested.emit(played);
    }
  }

  deleteMacro(id: string): void {
    this.productivity.deleteMacro(id);
    this.selectedMacroIndex.set(0);
  }

  shortFilePath(filePath: string): string {
    const normalizedFile = filePath.replace(/\\/g, '/');
    const wsRoot = (this.workspaceRoot() || this.productivity.workspaceRoot())
      .trim()
      .replace(/\\/g, '/')
      .replace(/\/+$/, '');
    if (wsRoot && normalizedFile.toLowerCase().startsWith(`${wsRoot.toLowerCase()}/`)) {
      return normalizedFile.slice(wsRoot.length + 1);
    }
    return normalizedFile;
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
