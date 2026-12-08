import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DataGridComponent, DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { TableModelIf, TableOptions } from '@guiexpert/table';
import { DebugConsoleComponent } from './debug-console.component';
import {
  DebugBreakpointGridRow,
  DebugFrameGridRow,
  DebugVariableGridRow,
  DebugWatchGridRow,
  buildBreakpointGridRows,
  buildCallStackGridRows,
  buildVariableGridRows,
  buildWatchGridRows,
  createBreakpointsTableModel,
  createCallStackTableModel,
  createSingleRowSelectionOptions,
  createVariablesTableModel,
  createWatchTableModel,
} from './debug-grids.helper';
import {
  BreakpointKind,
  BreakpointSpec,
  DebugAdapterRegistryStatus,
  DebugLocationEvent,
  DebugPanelTabId,
  DebugStackFrame,
  DebugVariable,
  LaunchConfigSource,
  resolveBreakpointKind,
} from './debug.models';
import { DebugService, formatDebugFileName } from './debug.service';

interface DebugTabDescriptor {
  readonly id: DebugPanelTabId;
  readonly label: string;
}

const DEBUG_TABS: readonly DebugTabDescriptor[] = [
  { id: 'variables', label: 'Variables & Watch' },
  { id: 'callStack', label: 'Call Stack' },
  { id: 'breakpoints', label: 'Breakpoints' },
  { id: 'console', label: 'Debug Console' },
  { id: 'adapters', label: 'Adapters' },
];

interface VariableEditDraft {
  readonly variablesReference: number;
  readonly name: string;
  readonly value: string;
}

interface BreakpointEditorDraft {
  readonly id: string;
  readonly kind: BreakpointKind;
  readonly expression: string;
  readonly group: string;
}

interface NewBreakpointDraft {
  readonly filePath: string;
  readonly line: string;
  readonly kind: BreakpointKind;
  readonly expression: string;
  readonly group: string;
}

@Component({
  selector: 'dc-debug-panel',
  imports: [DataGridComponent, DcIconComponent, DebugConsoleComponent, ModalDialogComponent],
  host: {
    class: 'dc-debug-panel-host',
  },
  template: `
    <section class="dc-debug-panel" aria-label="Integrated Debugger">
      <header class="dc-debug-header">
        <div class="dc-launch-group">
          <dc-icon name="debug" [size]="15" tone="accent" />
          <label class="dc-sr-only" for="dc-debug-launch-select">Launch configuration</label>
          <select
            id="dc-debug-launch-select"
            class="dc-launch-select"
            aria-label="Launch configuration"
            [value]="debug.selectedConfigName()"
            [disabled]="debug.launchConfigs().length === 0 && debug.launchCompounds().length === 0"
            (change)="onLaunchConfigChange($event)"
          >
            @for (entry of debug.launchConfigs(); track entry.config.name) {
              <option [value]="entry.config.name">
                {{ entry.config.name }}{{ formatConfigSourceTag(entry.source) }}
              </option>
            }
            @for (compound of debug.launchCompounds(); track compound.name) {
              <option [value]="'compound:' + compound.name">{{ compound.name }} [compound]</option>
            }
          </select>

          @if (activeFilePath(); as currentFile) {
            <button
              type="button"
              class="dc-chip-btn"
              [title]="'Debug current file: ' + formatFile(currentFile)"
              [disabled]="debug.loading()"
              (click)="onDebugCurrentFile(currentFile)"
            >
              <dc-icon name="debug" [size]="11" tone="accent" />
              <span>Debug File</span>
            </button>
          }

          <span
            class="dc-state-pill"
            [attr.data-state]="debug.sessionState()"
            role="status"
            aria-live="polite"
          >
            {{ sessionStateLabel() }}
          </span>
        </div>

        <div class="dc-debug-toolbar" role="toolbar" aria-label="Debug session controls">
          <button
            type="button"
            class="dc-tool-btn dc-tool-play"
            [title]="debug.isPaused() ? 'Continue (F5)' : 'Start Debugging (F5)'"
            [attr.aria-label]="debug.isPaused() ? 'Continue debugging' : 'Start debugging'"
            [disabled]="debug.loading() || debug.isRunning()"
            (click)="onPlayOrContinue()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="play" [size]="13" tone="success" />
          </button>

          <button
            type="button"
            class="dc-tool-btn"
            title="Step Over (F10)"
            aria-label="Step Over"
            [disabled]="!debug.isPaused() || debug.loading()"
            (click)="debug.stepOver()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="step-over" [size]="13" />
          </button>

          <button
            type="button"
            class="dc-tool-btn"
            title="Step Into (F11)"
            aria-label="Step Into"
            [disabled]="!debug.isPaused() || debug.loading()"
            (click)="debug.stepInto()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="step-into" [size]="13" />
          </button>

          <button
            type="button"
            class="dc-tool-btn"
            title="Step Out (Shift+F11)"
            aria-label="Step Out"
            [disabled]="!debug.isPaused() || debug.loading()"
            (click)="debug.stepOut()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="step-out" [size]="13" />
          </button>

          <span class="dc-toolbar-sep" role="separator" aria-orientation="vertical"></span>

          <button
            type="button"
            class="dc-tool-btn"
            title="Pause"
            aria-label="Pause execution"
            [disabled]="!debug.isRunning() || debug.loading()"
            (click)="debug.pause()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="pause" [size]="13" tone="warning" />
          </button>

          <button
            type="button"
            class="dc-tool-btn"
            title="Restart Session"
            aria-label="Restart debug session"
            [disabled]="!debug.isActive() || debug.loading()"
            (click)="debug.restart()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="refresh" [size]="13" tone="accent" />
          </button>

          <button
            type="button"
            class="dc-tool-btn"
            title="Stop Debugging (Shift+F5)"
            aria-label="Stop debugging"
            [disabled]="!debug.isActive() || debug.loading()"
            (click)="debug.stop()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="stop" [size]="13" tone="danger" />
          </button>
        </div>
      </header>

      @if (debug.sessionTreeNodes().length > 0) {
        <div class="dc-session-tree" role="tree" aria-label="Active debug sessions">
          <span class="dc-scope-name">Sessions:</span>
          @for (node of debug.sessionTreeNodes(); track node.snapshot.sessionId) {
            <div
              class="dc-session-item"
              role="treeitem"
              [attr.aria-selected]="debug.sessionId() === node.snapshot.sessionId"
              [attr.aria-level]="node.depth + 1"
              [style.margin-inline-start.px]="node.depth * 14"
            >
              <button
                type="button"
                class="dc-session-btn"
                [class.dc-session-active]="debug.sessionId() === node.snapshot.sessionId"
                (click)="debug.selectSession(node.snapshot.sessionId)"
              >
                @if (node.depth > 0) {
                  <span class="dc-session-branch" aria-hidden="true">|-</span>
                }
                <span class="dc-session-name">{{ node.snapshot.name }}</span>
                <span class="dc-state-pill" [attr.data-state]="node.snapshot.state">
                  {{ node.snapshot.state }}
                </span>
              </button>
              <button
                type="button"
                class="dc-micro-btn"
                [attr.aria-label]="'Stop session ' + node.snapshot.name"
                [title]="'Stop ' + node.snapshot.name"
                (click)="debug.stopSession(node.snapshot.sessionId)"
              >
                <dc-icon name="stop" [size]="10" tone="danger" />
              </button>
            </div>
          }
        </div>
      }

      @if (debug.activeExecutionLocation(); as execLoc) {
        <div class="dc-exec-banner">
          <dc-icon name="arrow-right" [size]="12" tone="warning" />
          <span class="dc-exec-reason">Paused ({{ debug.stopReason() ?? 'step' }}):</span>
          <button
            type="button"
            class="dc-link-btn"
            (click)="emitLocation(execLoc.filePath, execLoc.line, 1, execLoc.frameName)"
          >
            {{ execLoc.frameName }} - {{ formatFile(execLoc.filePath) }}:{{ execLoc.line }}
          </button>
          <span class="dc-exec-inline-count">
            {{ debug.inlineValues().length }} inline value(s)
          </span>
        </div>
      }

      @if (debug.errorMessage(); as err) {
        <div class="dc-error-banner" role="alert">{{ err }}</div>
      }

      <div class="dc-tab-strip" role="tablist" aria-label="Debugger views">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-tab-btn"
            [id]="'dc-debug-tab-' + tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTablistKeydown($event)"
          >
            <span>{{ tab.label }}</span>
            <span class="dc-tab-count">{{ tabBadgeCount(tab.id) }}</span>
          </button>
        }
      </div>

      <div
        class="dc-tab-body"
        role="tabpanel"
        [attr.aria-labelledby]="'dc-debug-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('variables') {
            <div class="dc-subbar">
              <div class="dc-search-box">
                <dc-icon name="search" [size]="12" tone="muted" />
                <input
                  type="search"
                  class="dc-search-input"
                  placeholder="Search locals, closures, or globals..."
                  aria-label="Search debug variables"
                  [value]="debug.variableSearchQuery()"
                  (input)="onVariableSearchInput($event)"
                  (keydown.escape)="debug.setVariableSearchQuery('')"
                />
              </div>
              <button
                type="button"
                class="dc-chip-btn"
                [attr.aria-pressed]="debug.numberFormat() === 'hex'"
                title="Toggle Hex / Decimal integer display"
                (click)="debug.toggleNumberFormat()"
              >
                {{ debug.numberFormat() === 'hex' ? 'Hex' : 'Dec' }}
              </button>
            </div>

            <div class="dc-split-grids">
              <section class="dc-grid-pane dc-grid-pane-main" aria-label="Variables table">
                <div class="dc-scope-header">
                  <span class="dc-scope-name">Variables</span>
                  <span class="dc-scope-count">{{ variableGridRows().length }}</span>
                  @if (selectedVariableRow(); as row) {
                    <div class="dc-var-actions">
                      @if (row.expandable) {
                        <button
                          type="button"
                          class="dc-chip-btn"
                          (click)="debug.toggleVariableExpanded(row.variable.variablesReference)"
                        >
                          {{ row.expanded ? 'Collapse' : 'Expand' }}
                        </button>
                      }
                      <button
                        type="button"
                        class="dc-chip-btn"
                        [attr.aria-pressed]="row.variable.pinned"
                        (click)="debug.togglePinVariable(row.parentRef, row.variable.name)"
                      >
                        {{ row.variable.pinned ? 'Unpin' : 'Pin' }}
                      </button>
                      @if (
                        debug.activeCapabilities().supportsSetVariable || debug.usingBrowserFake()
                      ) {
                        <button
                          type="button"
                          class="dc-chip-btn"
                          (click)="startVariableEdit(row.parentRef, row.variable)"
                        >
                          Edit
                        </button>
                      }
                      <button
                        type="button"
                        class="dc-chip-btn"
                        (click)="addVariableToWatch(row.variable)"
                      >
                        Watch
                      </button>
                    </div>
                  }
                </div>

                @if (editingVar(); as draft) {
                  <form class="dc-inline-edit-bar" (submit)="commitVariableEdit($event)">
                    <span class="dc-var-name">{{ draft.name }} =</span>
                    <input
                      type="text"
                      class="dc-inline-input"
                      [attr.aria-label]="'Edit value for ' + draft.name"
                      [value]="draft.value"
                      (input)="onEditVariableInput($event)"
                      (keydown.escape)="cancelVariableEdit()"
                    />
                    <button type="submit" class="dc-mini-btn dc-mini-accent">Save</button>
                    <button type="button" class="dc-mini-btn" (click)="cancelVariableEdit()">
                      Cancel
                    </button>
                  </form>
                }

                @if (!debug.isPaused()) {
                  <div class="dc-empty-state">
                    Start a debug session and pause at a breakpoint to inspect Locals, Closures, and
                    inline values.
                  </div>
                } @else if (variableGridRows().length === 0) {
                  <div class="dc-empty-state">No matching variables in active frame.</div>
                } @else {
                  <div class="dc-grid-wrapper">
                    <dc-data-grid
                      [tableModel]="variablesTableModel()"
                      [tableOptions]="variablesTableOptions"
                      ariaLabel="Debug variables"
                    />
                  </div>
                }
              </section>

              <section class="dc-grid-pane dc-grid-pane-watch" aria-label="Watch expressions">
                <div class="dc-scope-header">
                  <span class="dc-scope-name">Watch</span>
                  <span class="dc-scope-count">{{ watchGridRows().length }}</span>
                  <div class="dc-var-actions">
                    @if (selectedWatchRow(); as wRow) {
                      <button
                        type="button"
                        class="dc-chip-btn dc-chip-danger"
                        (click)="debug.removeWatch(wRow.watch.id)"
                      >
                        Remove
                      </button>
                    }
                    <button
                      type="button"
                      class="dc-micro-btn"
                      title="Re-evaluate all watches"
                      aria-label="Refresh watch expressions"
                      [disabled]="!debug.isPaused()"
                      (click)="debug.refreshWatches()"
                    >
                      <dc-icon name="refresh" [size]="11" tone="muted" />
                    </button>
                  </div>
                </div>

                <form class="dc-watch-form" (submit)="submitWatch($event)">
                  <label class="dc-sr-only" for="dc-watch-expr-input">Watch expression</label>
                  <input
                    id="dc-watch-expr-input"
                    type="text"
                    class="dc-inline-input"
                    placeholder="Add watch expression (e.g. discounted + tax)..."
                    [value]="watchInput()"
                    (input)="onWatchInput($event)"
                  />
                  <button type="submit" class="dc-mini-btn dc-mini-accent">
                    <dc-icon name="plus" [size]="11" />
                    <span>Add</span>
                  </button>
                </form>

                @if (watchGridRows().length === 0) {
                  <div class="dc-scope-empty">No watch expressions added.</div>
                } @else {
                  <div class="dc-grid-wrapper">
                    <dc-data-grid
                      [tableModel]="watchTableModel()"
                      [tableOptions]="watchTableOptions"
                      ariaLabel="Debug watch expressions"
                    />
                  </div>
                }
              </section>
            </div>
          }

          @case ('callStack') {
            <div class="dc-subbar">
              <label class="dc-sr-only" for="dc-thread-select">Active thread</label>
              <select
                id="dc-thread-select"
                class="dc-thread-select"
                aria-label="Active debug thread"
                [value]="debug.activeThreadId() ?? ''"
                [disabled]="debug.threads().length === 0"
                (change)="onThreadChange($event)"
              >
                @for (thread of debug.threads(); track thread.id) {
                  <option [value]="thread.id">{{ thread.name }} ({{ thread.state }})</option>
                }
              </select>

              <button
                type="button"
                class="dc-chip-btn"
                [attr.aria-pressed]="debug.hideLibraryFrames()"
                title="Hide external and runtime library frames"
                (click)="debug.toggleHideLibraryFrames()"
              >
                Just My Code
              </button>
            </div>

            @if (frameGridRows().length === 0) {
              <div class="dc-empty-state">
                No active call stack. Pause execution to inspect frames.
              </div>
            } @else {
              <div class="dc-grid-wrapper dc-grid-fill">
                <dc-data-grid
                  [tableModel]="callStackTableModel()"
                  [tableOptions]="callStackTableOptions"
                  ariaLabel="Debug call stack"
                />
              </div>
            }
          }

          @case ('breakpoints') {
            <div class="dc-subbar">
              <button
                type="button"
                class="dc-chip-btn"
                [attr.aria-pressed]="debug.breakpointsMuted()"
                title="Temporarily mute all breakpoints"
                (click)="debug.muteAll()"
              >
                <dc-icon
                  [name]="debug.breakpointsMuted() ? 'bell-off' : 'bell'"
                  [size]="12"
                  [tone]="debug.breakpointsMuted() ? 'warning' : 'default'"
                />
                <span>{{ debug.breakpointsMuted() ? 'Muted' : 'Mute All' }}</span>
              </button>

              <button
                type="button"
                class="dc-chip-btn"
                [attr.aria-pressed]="addBpFormOpen()"
                (click)="toggleAddBreakpointForm()"
              >
                <dc-icon name="plus" [size]="12" />
                <span>Breakpoint</span>
              </button>

              <button
                type="button"
                class="dc-chip-btn"
                [attr.aria-pressed]="addGroupFormOpen()"
                (click)="toggleAddGroupForm()"
              >
                <dc-icon name="plus" [size]="12" />
                <span>Group</span>
              </button>

              <button
                type="button"
                class="dc-chip-btn dc-chip-danger"
                [disabled]="debug.breakpoints().length === 0"
                (click)="debug.clearAllBreakpoints()"
              >
                Clear
              </button>
            </div>

            @if (addBpFormOpen()) {
              <form class="dc-inline-card-form" (submit)="submitNewBreakpoint($event)">
                <div class="dc-form-grid">
                  <input
                    type="text"
                    class="dc-inline-input"
                    aria-label="Breakpoint file path"
                    placeholder="/workspace/src/checkout.ts"
                    [value]="newBpDraft().filePath"
                    (input)="updateNewBpField('filePath', $event)"
                  />
                  <input
                    type="number"
                    min="1"
                    class="dc-inline-input dc-line-input"
                    aria-label="Breakpoint line number"
                    placeholder="Line"
                    [value]="newBpDraft().line"
                    (input)="updateNewBpField('line', $event)"
                  />
                </div>
                <div class="dc-form-grid">
                  <select
                    class="dc-inline-select"
                    aria-label="Breakpoint kind"
                    [value]="newBpDraft().kind"
                    (change)="updateNewBpKind($event)"
                  >
                    <option value="line">Line Breakpoint</option>
                    <option value="conditional">Conditional Breakpoint</option>
                    <option value="hitCount">Hit Count Breakpoint</option>
                    <option value="logpoint">Logpoint (Non-stopping)</option>
                  </select>
                  <select
                    class="dc-inline-select"
                    aria-label="Breakpoint group"
                    [value]="newBpDraft().group"
                    (change)="updateNewBpField('group', $event)"
                  >
                    <option value="">Ungrouped</option>
                    @for (grp of debug.breakpointGroups(); track grp.name) {
                      <option [value]="grp.name">{{ grp.name }}</option>
                    }
                  </select>
                </div>
                @if (newBpDraft().kind !== 'line') {
                  <input
                    type="text"
                    class="dc-inline-input"
                    [attr.aria-label]="expressionPlaceholder(newBpDraft().kind)"
                    [placeholder]="expressionPlaceholder(newBpDraft().kind)"
                    [value]="newBpDraft().expression"
                    (input)="updateNewBpField('expression', $event)"
                  />
                }
                <div class="dc-form-actions">
                  <button type="submit" class="dc-mini-btn dc-mini-accent">Add Breakpoint</button>
                  <button type="button" class="dc-mini-btn" (click)="addBpFormOpen.set(false)">
                    Cancel
                  </button>
                </div>
              </form>
            }

            @if (addGroupFormOpen()) {
              <form class="dc-inline-card-form" (submit)="submitNewGroup($event)">
                <input
                  type="text"
                  class="dc-inline-input"
                  aria-label="New breakpoint group name"
                  placeholder="Group name (e.g. Auth Middleware)"
                  [value]="newGroupName()"
                  (input)="onNewGroupNameInput($event)"
                />
                <div class="dc-form-actions">
                  <button type="submit" class="dc-mini-btn dc-mini-accent">Create Group</button>
                  <button type="button" class="dc-mini-btn" (click)="addGroupFormOpen.set(false)">
                    Cancel
                  </button>
                </div>
              </form>
            }

            @if (debug.breakpointGroups().length > 0) {
              <div class="dc-group-strip" aria-label="Breakpoint groups">
                @for (grp of debug.breakpointGroups(); track grp.name) {
                  <label class="dc-bp-group-chip">
                    <input
                      type="checkbox"
                      [checked]="grp.enabled"
                      [attr.aria-label]="'Toggle breakpoint group ' + grp.name"
                      (change)="debug.toggleGroup(grp.name)"
                    />
                    <span>{{ grp.name }}</span>
                  </label>
                }
              </div>
            }

            @if (selectedBreakpointRow(); as bpRow) {
              <div class="dc-subbar dc-bp-action-bar">
                <span class="dc-bp-selected-label">{{ bpRow.location }}</span>
                <button
                  type="button"
                  class="dc-chip-btn"
                  (click)="debug.toggleBreakpointEnabled(bpRow.breakpoint.id)"
                >
                  {{ bpRow.breakpoint.enabled ? 'Disable' : 'Enable' }}
                </button>
                <button
                  type="button"
                  class="dc-chip-btn"
                  (click)="
                    emitLocation(
                      bpRow.breakpoint.filePath,
                      bpRow.breakpoint.line,
                      bpRow.breakpoint.column ?? 1
                    )
                  "
                >
                  Open
                </button>
                <button
                  type="button"
                  class="dc-chip-btn"
                  (click)="toggleEditBreakpoint(bpRow.breakpoint)"
                >
                  Edit
                </button>
                <button
                  type="button"
                  class="dc-chip-btn dc-chip-danger"
                  (click)="debug.removeBreakpoint(bpRow.breakpoint.id)"
                >
                  Remove
                </button>
              </div>
            }

            @if (editingBp(); as bpDraft) {
              <form class="dc-inline-card-form" (submit)="commitBreakpointEdit($event)">
                <div class="dc-form-grid">
                  <select
                    class="dc-inline-select"
                    aria-label="Edit breakpoint kind"
                    [value]="bpDraft.kind"
                    (change)="updateEditBpKind($event)"
                  >
                    <option value="line">Line</option>
                    <option value="conditional">Conditional</option>
                    <option value="hitCount">Hit Count</option>
                    <option value="logpoint">Logpoint</option>
                  </select>
                  <select
                    class="dc-inline-select"
                    aria-label="Assign breakpoint group"
                    [value]="bpDraft.group"
                    (change)="updateEditBpGroup($event)"
                  >
                    <option value="">Ungrouped</option>
                    @for (grp of debug.breakpointGroups(); track grp.name) {
                      <option [value]="grp.name">{{ grp.name }}</option>
                    }
                  </select>
                </div>
                @if (bpDraft.kind !== 'line') {
                  <input
                    type="text"
                    class="dc-inline-input"
                    [attr.aria-label]="expressionPlaceholder(bpDraft.kind)"
                    [placeholder]="expressionPlaceholder(bpDraft.kind)"
                    [value]="bpDraft.expression"
                    (input)="updateEditBpExpression($event)"
                  />
                }
                <div class="dc-form-actions">
                  <button type="submit" class="dc-mini-btn dc-mini-accent">Apply</button>
                  <button type="button" class="dc-mini-btn" (click)="editingBp.set(null)">
                    Cancel
                  </button>
                </div>
              </form>
            }

            @if (breakpointGridRows().length === 0) {
              <div class="dc-empty-state">No breakpoints configured.</div>
            } @else {
              <div class="dc-grid-wrapper dc-grid-fill">
                <dc-data-grid
                  [tableModel]="breakpointsTableModel()"
                  [tableOptions]="breakpointsTableOptions"
                  ariaLabel="Debug breakpoints"
                />
              </div>
            }

            <div class="dc-exception-bar" aria-label="Exception breakpoints">
              <span class="dc-scope-name">Exceptions:</span>
              @for (flt of debug.exceptionFilters(); track flt.filter) {
                <label class="dc-bp-group-chip">
                  <input
                    type="checkbox"
                    [checked]="flt.enabled"
                    (change)="debug.toggleExceptionFilter(flt.filter)"
                  />
                  <span>{{ flt.label }}</span>
                </label>
              }
            </div>
          }

          @case ('console') {
            <dc-debug-console (openLocation)="openLocation.emit($event)" />
          }

          @case ('adapters') {
            <div class="dc-subbar">
              <span class="dc-scope-name">Debug Adapter Registry</span>
              <span class="dc-scope-count">
                {{ installedAdapterCount() }} / {{ debug.adapterRegistry().length }} installed
              </span>
              <div class="dc-var-actions">
                <button
                  type="button"
                  class="dc-chip-btn"
                  [disabled]="debug.loading() || debug.installingAdapterId() !== null"
                  (click)="debug.loadAdapterRegistry(workspaceRoot())"
                >
                  <dc-icon name="refresh" [size]="11" />
                  <span>Refresh</span>
                </button>
              </div>
            </div>

            @if (debug.installProgress(); as progress) {
              @if (debug.installingAdapterId() !== null) {
                <div class="dc-install-progress" role="status" aria-live="polite">
                  <span>{{ progress.message }}</span>
                  <progress
                    class="dc-progress-bar"
                    [value]="progress.totalBytes ? progress.bytesDownloaded : null"
                    [max]="progress.totalBytes ?? 100"
                  ></progress>
                </div>
              }
            }

            <div class="dc-adapter-list" role="list" aria-label="Debug adapters">
              @if (debug.adapterRegistry().length === 0) {
                <div class="dc-empty-state">
                  No adapter registry entries loaded. Open a workspace or press Refresh.
                </div>
              }
              @for (adapter of debug.adapterRegistry(); track adapter.id) {
                <article class="dc-adapter-card" role="listitem">
                  <div class="dc-adapter-head">
                    <strong class="dc-adapter-name">{{ adapter.displayName }}</strong>
                    <span class="dc-scope-count"
                      >v{{ adapter.installedVersion ?? adapter.version }}</span
                    >
                    <span class="dc-scope-count">{{ adapter.license }}</span>
                    <span class="dc-scope-count">{{ adapter.transport }}</span>
                    <span
                      class="dc-state-pill"
                      [attr.data-state]="adapter.installed ? 'running' : 'idle'"
                    >
                      {{ adapter.installed ? 'Installed' : 'Not installed' }}
                    </span>
                  </div>
                  <p class="dc-adapter-desc">{{ adapter.description }}</p>
                  <div class="dc-adapter-meta">
                    @if (adapter.installed && adapter.resolvedCommand) {
                      <span class="dc-adapter-cmd">{{ adapter.resolvedCommand }}</span>
                    } @else {
                      <span class="dc-adapter-hint">{{ adapter.installHint }}</span>
                    }
                    @if (adapter.requiresRuntime && !adapter.runtimeAvailable) {
                      <span class="dc-adapter-warn">
                        Runtime '{{ adapter.requiresRuntime }}' not found on PATH
                      </span>
                    }
                  </div>
                  <div class="dc-adapter-actions">
                    @if (!adapter.installed && adapter.supportsAutoInstall) {
                      <button
                        type="button"
                        class="dc-mini-btn dc-mini-accent"
                        [disabled]="debug.installingAdapterId() !== null"
                        (click)="requestAdapterInstall(adapter)"
                      >
                        <dc-icon name="download" [size]="11" />
                        <span>
                          {{
                            debug.installingAdapterId() === adapter.id
                              ? 'Installing...'
                              : 'Install v' + adapter.version
                          }}
                        </span>
                      </button>
                    }
                    @if (adapter.managedByIde) {
                      <button
                        type="button"
                        class="dc-chip-btn dc-chip-danger"
                        [disabled]="debug.installingAdapterId() !== null"
                        (click)="debug.uninstallAdapter(adapter.id)"
                      >
                        Uninstall
                      </button>
                    }
                  </div>
                </article>
              }
            </div>
          }
        }
      </div>

      <dc-modal-dialog
        [open]="pendingInstallAdapter() !== null"
        title="Confirm Debug Adapter Download"
        width="520px"
        (closed)="cancelAdapterInstall()"
      >
        @if (pendingInstallAdapter(); as target) {
          <div class="dc-confirm-install">
            <p>
              Download and install <strong>{{ target.displayName }}</strong> (<code
                >v{{ target.version }}</code
              >) into Dev Commander's local adapter directory?
            </p>
            <dl class="dc-confirm-meta">
              <dt>License</dt>
              <dd>{{ target.license }}</dd>
              @if (target.downloadUrl) {
                <dt>Source URL</dt>
                <dd class="dc-confirm-mono">{{ target.downloadUrl }}</dd>
              }
              @if (target.downloadSha256) {
                <dt>SHA-256</dt>
                <dd class="dc-confirm-mono">{{ target.downloadSha256 }}</dd>
              }
            </dl>
            <p class="dc-confirm-note">
              The archive checksum is verified before extraction. Downloads are blocked in
              Restricted Mode.
            </p>
          </div>
        }
        <div dcModalFooter class="dc-confirm-footer">
          <button type="button" class="dc-mini-btn" (click)="cancelAdapterInstall()">Cancel</button>
          <button
            type="button"
            class="dc-mini-btn dc-mini-accent"
            data-autofocus
            (click)="confirmAdapterInstall()"
          >
            Download &amp; Verify
          </button>
        </div>
      </dc-modal-dialog>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
      border: 0;
    }

    .dc-debug-panel,
    .dc-tab-body,
    .dc-split-grids,
    .dc-grid-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
    }

    .dc-debug-panel {
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      container-type: inline-size;
    }

    .dc-tab-body,
    .dc-split-grids {
      flex: 1;
    }

    @container (min-width: 680px) {
      .dc-split-grids {
        flex-direction: row;
      }

      .dc-grid-pane-main {
        border-bottom: none;
        border-right: 1px solid var(--dc-border);
      }
    }

    .dc-grid-pane-main {
      flex: 3 1 0;
      border-bottom: 1px solid var(--dc-border);
    }

    .dc-grid-pane-watch {
      flex: 2 1 0;
    }

    .dc-grid-wrapper {
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-grid-fill {
      min-height: 0;
    }

    .dc-debug-header,
    .dc-subbar,
    .dc-group-strip,
    .dc-exception-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 4px 6px;
      flex-shrink: 0;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-debug-header {
      justify-content: space-between;
      padding: 3px 8px;
      background: var(--dc-bg-header);
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .dc-debug-header::-webkit-scrollbar {
      display: none;
    }

    .dc-subbar,
    .dc-group-strip,
    .dc-exception-bar {
      padding: 3px 8px;
      background: var(--dc-bg-surface);
    }

    .dc-exception-bar {
      border-top: 1px solid var(--dc-border-subtle);
      border-bottom: none;
    }

    .dc-launch-group,
    .dc-debug-toolbar,
    .dc-form-grid,
    .dc-form-actions,
    .dc-var-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-launch-group {
      min-width: 0;
      flex: 1;
    }

    .dc-debug-toolbar {
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-var-actions {
      margin-inline-start: auto;
      gap: 4px;
    }

    .dc-launch-select,
    .dc-thread-select,
    .dc-inline-select,
    .dc-inline-input {
      min-height: 24px;
      padding: 2px 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      min-width: 0;
    }

    .dc-launch-select {
      max-width: 260px;
      flex: 1;
    }

    .dc-inline-input {
      flex: 1;
      font-family: var(--dc-font-mono);
    }

    .dc-line-input {
      max-width: 84px;
      flex: 0 0 84px;
    }

    .dc-state-pill {
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      white-space: nowrap;
    }

    .dc-state-pill[data-state='paused'] {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-state-pill[data-state='running'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-state-pill[data-state='error'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-toolbar-sep {
      width: 1px;
      height: 16px;
      border-inline-start: 1px solid var(--dc-border);
      margin: 0 2px;
    }

    .dc-tool-btn,
    .dc-chip-btn,
    .dc-mini-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      min-width: 24px;
      min-height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-tool-btn {
      padding: 0 5px;
      background: var(--dc-bg-control);
      color: var(--dc-text);
      border-color: var(--dc-border);
    }

    .dc-tool-btn:hover:not(:disabled),
    .dc-chip-btn:hover:not(:disabled),
    .dc-mini-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-tool-btn:disabled,
    .dc-chip-btn:disabled,
    .dc-mini-btn:disabled {
      opacity: 0.72;
      color: var(--dc-text-muted);
      cursor: not-allowed;
    }

    .dc-chip-btn[aria-pressed='true'] {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-chip-danger {
      color: var(--dc-danger);
    }

    .dc-mini-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-micro-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 24px;
      min-height: 24px;
      padding: 0;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      flex: none;
    }

    .dc-micro-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-border-subtle);
    }

    .dc-exec-banner {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      background: color-mix(in oklab, var(--dc-warning) 12%, var(--dc-bg-surface));
      border-bottom: 1px solid color-mix(in oklab, var(--dc-warning) 35%, var(--dc-border));
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-exec-reason {
      font-weight: 600;
      color: var(--dc-warning);
      white-space: nowrap;
    }

    .dc-exec-inline-count {
      margin-inline-start: auto;
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-error-banner {
      padding: 5px 10px;
      font-size: 11px;
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
      border-bottom: 1px solid var(--dc-danger);
      flex-shrink: 0;
    }

    .dc-tab-strip {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-tab-btn {
      position: relative;
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 26px;
      padding: 4px 9px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm) var(--dc-radius-sm) 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
      flex: none;
    }

    .dc-tab-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-tab-btn[aria-selected='true'] {
      color: var(--dc-text);
      background: var(--dc-bg-surface);
    }

    .dc-tab-btn[aria-selected='true']::after {
      content: '';
      position: absolute;
      inset: auto 0 0;
      border-block-end: 2px solid var(--dc-accent);
    }

    .dc-tab-count,
    .dc-scope-count {
      padding: 0 5px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-header);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-search-box {
      display: flex;
      align-items: center;
      gap: 5px;
      flex: 1;
      min-width: 120px;
      padding: 0 6px;
      min-height: 24px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-search-input {
      flex: 1;
      min-width: 0;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      outline: none;
    }

    .dc-scope-header {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
      flex-shrink: 0;
    }

    .dc-inline-edit-bar,
    .dc-watch-form {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-inline-card-form {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-var-name,
    .dc-bp-selected-label {
      color: var(--syn-property);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      max-width: 180px;
    }

    .dc-bp-group-chip {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-link-btn {
      display: inline-flex;
      align-items: center;
      border: none;
      background: transparent;
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 2px 3px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      min-height: 24px;
    }

    .dc-link-btn:hover {
      text-decoration: underline;
      background: var(--dc-bg-hover);
    }

    .dc-empty-state,
    .dc-scope-empty {
      padding: 16px 12px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-session-tree {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 4px 6px;
      padding: 3px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-session-item {
      display: inline-flex;
      align-items: center;
      gap: 2px;
    }

    .dc-session-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 24px;
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-session-btn.dc-session-active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .dc-session-branch {
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
    }

    .dc-session-name {
      max-width: 180px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-install-progress {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-progress-bar {
      width: 140px;
      height: 8px;
      accent-color: var(--dc-accent);
    }

    .dc-adapter-list {
      flex: 1;
      overflow-y: auto;
      padding: 8px;
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-adapter-card {
      padding: 8px 10px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-adapter-head {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
    }

    .dc-adapter-name {
      font-size: 12px;
      color: var(--dc-text);
    }

    .dc-adapter-desc {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-adapter-meta {
      display: flex;
      flex-direction: column;
      gap: 3px;
      font-size: 11px;
    }

    .dc-adapter-cmd {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      word-break: break-all;
    }

    .dc-adapter-hint {
      color: var(--dc-text-muted);
    }

    .dc-adapter-warn {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .dc-adapter-actions {
      display: flex;
      align-items: center;
      gap: 6px;
      margin-top: 2px;
    }

    .dc-confirm-install {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-size: 12px;
    }

    .dc-confirm-meta {
      margin: 0;
      display: grid;
      grid-template-columns: 90px 1fr;
      gap: 4px 8px;
      font-size: 11px;
    }

    .dc-confirm-meta dt {
      color: var(--dc-text-muted);
      font-weight: 600;
    }

    .dc-confirm-meta dd {
      margin: 0;
    }

    .dc-confirm-mono {
      font-family: var(--dc-font-mono);
      word-break: break-all;
      font-size: 10px;
    }

    .dc-confirm-note {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-confirm-footer {
      display: flex;
      justify-content: flex-end;
      gap: 8px;
      width: 100%;
    }

    button:focus-visible,
    select:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }
  `,
})
export class DebugPanelComponent {
  readonly debug = inject(DebugService);

  readonly autoInitialize = input<boolean>(true);
  readonly workspaceRoot = input<string | undefined>(undefined);
  readonly activeFilePath = input<string | null>(null);

  readonly openLocation = output<DebugLocationEvent>();

  readonly tabs = DEBUG_TABS;
  readonly activeTab = signal<DebugPanelTabId>('variables');

  readonly watchInput = signal<string>('');
  readonly selectedVariableIndex = signal<number>(0);
  readonly selectedWatchIndex = signal<number>(0);
  readonly selectedBreakpointIndex = signal<number>(0);

  readonly editingVar = signal<VariableEditDraft | null>(null);
  readonly editingBp = signal<BreakpointEditorDraft | null>(null);
  readonly pendingInstallAdapter = signal<DebugAdapterRegistryStatus | null>(null);

  readonly installedAdapterCount = computed<number>(
    () => this.debug.adapterRegistry().filter((item) => item.installed).length,
  );

  readonly addBpFormOpen = signal<boolean>(false);
  readonly addGroupFormOpen = signal<boolean>(false);
  readonly newGroupName = signal<string>('');
  readonly newBpDraft = signal<NewBreakpointDraft>({
    filePath: '/workspace/src/checkout.ts',
    line: '11',
    kind: 'line',
    expression: '',
    group: 'Checkout Flow',
  });

  readonly variableGridRows = computed<readonly DebugVariableGridRow[]>(() =>
    buildVariableGridRows(
      this.debug.filteredScopeViews(),
      this.debug.variablesByRef(),
      this.debug.expandedVarRefs(),
      this.debug.numberFormat(),
    ),
  );

  readonly selectedVariableRow = computed<DebugVariableGridRow | null>(() => {
    const rows = this.variableGridRows();
    return rows[this.selectedVariableIndex()] ?? rows[0] ?? null;
  });

  readonly variablesTableModel = computed<TableModelIf>(() =>
    createVariablesTableModel(this.variableGridRows()),
  );

  readonly variablesTableOptions: Partial<TableOptions> = createSingleRowSelectionOptions(
    (rowIndex) => {
      this.selectedVariableIndex.set(rowIndex);
    },
  );

  readonly watchGridRows = computed<readonly DebugWatchGridRow[]>(() =>
    buildWatchGridRows(this.debug.watches()),
  );

  readonly selectedWatchRow = computed<DebugWatchGridRow | null>(() => {
    const rows = this.watchGridRows();
    return rows[this.selectedWatchIndex()] ?? rows[0] ?? null;
  });

  readonly watchTableModel = computed<TableModelIf>(() =>
    createWatchTableModel(this.watchGridRows()),
  );

  readonly watchTableOptions: Partial<TableOptions> = createSingleRowSelectionOptions(
    (rowIndex) => {
      this.selectedWatchIndex.set(rowIndex);
    },
  );

  readonly frameGridRows = computed<readonly DebugFrameGridRow[]>(() =>
    buildCallStackGridRows(this.debug.visibleStackFrames(), this.debug.activeFrameId()),
  );

  readonly callStackTableModel = computed<TableModelIf>(() =>
    createCallStackTableModel(this.frameGridRows()),
  );

  readonly callStackTableOptions: Partial<TableOptions> = createSingleRowSelectionOptions(
    (rowIndex) => {
      const row = this.frameGridRows()[rowIndex];
      if (row && !row.frame.isAsyncBoundary) {
        void this.onSelectFrame(row.frame);
      }
    },
  );

  readonly breakpointGridRows = computed<readonly DebugBreakpointGridRow[]>(() =>
    buildBreakpointGridRows(this.debug.breakpoints(), this.debug.breakpointsMuted()),
  );

  readonly selectedBreakpointRow = computed<DebugBreakpointGridRow | null>(() => {
    const rows = this.breakpointGridRows();
    return rows[this.selectedBreakpointIndex()] ?? rows[0] ?? null;
  });

  readonly breakpointsTableModel = computed<TableModelIf>(() =>
    createBreakpointsTableModel(this.breakpointGridRows()),
  );

  readonly breakpointsTableOptions: Partial<TableOptions> = createSingleRowSelectionOptions(
    (rowIndex) => {
      this.selectedBreakpointIndex.set(rowIndex);
    },
  );

  readonly sessionStateLabel = computed<string>(() => {
    switch (this.debug.sessionState()) {
      case 'idle':
        return 'Idle';
      case 'initializing':
        return 'Starting';
      case 'running':
        return 'Running';
      case 'paused':
        return 'Paused';
      case 'terminated':
        return 'Stopped';
      case 'error':
        return 'Error';
    }
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      if (this.autoInitialize()) {
        void this.debug.initialize(root);
      }
    });
  }

  onLaunchConfigChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.debug.selectLaunchConfig(value);
  }

  formatConfigSourceTag(source: LaunchConfigSource): string {
    switch (source) {
      case 'vsCode':
        return ' [.vscode]';
      case 'devCommander':
        return '';
      case 'preset':
        return ' [preset]';
    }
  }

  async onPlayOrContinue(): Promise<void> {
    if (this.debug.isPaused()) {
      await this.debug.continue();
    } else {
      await this.debug.start(undefined, this.activeFilePath());
    }
  }

  async onDebugCurrentFile(filePath: string): Promise<void> {
    await this.debug.debugCurrentFile(filePath, this.workspaceRoot());
  }

  requestAdapterInstall(adapter: DebugAdapterRegistryStatus): void {
    this.pendingInstallAdapter.set(adapter);
  }

  cancelAdapterInstall(): void {
    this.pendingInstallAdapter.set(null);
  }

  async confirmAdapterInstall(): Promise<void> {
    const target = this.pendingInstallAdapter();
    this.pendingInstallAdapter.set(null);
    if (!target) {
      return;
    }
    await this.debug.installAdapter(target.id, true);
  }

  tabBadgeCount(tabId: DebugPanelTabId): number {
    switch (tabId) {
      case 'variables':
        return this.debug.watches().length;
      case 'callStack':
        return this.debug.visibleStackFrames().filter((f) => !f.isAsyncBoundary).length;
      case 'breakpoints':
        return this.debug.activeBreakpointCount();
      case 'console':
        return this.debug.consoleEntries().length;
      case 'adapters':
        return this.installedAdapterCount();
    }
  }

  onTablistKeydown(event: KeyboardEvent): void {
    const ids = this.tabs.map((t) => t.id);
    const currentIdx = ids.indexOf(this.activeTab());
    if (currentIdx < 0) {
      return;
    }
    let nextIdx: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIdx = (currentIdx + 1) % ids.length;
    } else if (event.key === 'ArrowLeft') {
      nextIdx = (currentIdx - 1 + ids.length) % ids.length;
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = ids.length - 1;
    }
    if (nextIdx !== null) {
      event.preventDefault();
      const targetId = ids[nextIdx];
      if (targetId) {
        this.activeTab.set(targetId);
        const tablist = (event.currentTarget as HTMLElement | null)?.closest('[role="tablist"]');
        const nextBtn = tablist?.querySelector<HTMLButtonElement>(`#dc-debug-tab-${targetId}`);
        nextBtn?.focus();
      }
    }
  }

  onToolbarKeydown(event: KeyboardEvent): void {
    if (
      event.key !== 'ArrowRight' &&
      event.key !== 'ArrowLeft' &&
      event.key !== 'Home' &&
      event.key !== 'End'
    ) {
      return;
    }
    const button = event.currentTarget as HTMLButtonElement | null;
    const toolbar = button?.closest('[role="toolbar"]');
    if (!toolbar || !button) {
      return;
    }
    const buttons = Array.from(
      toolbar.querySelectorAll<HTMLButtonElement>('button:not(:disabled)'),
    );
    if (buttons.length === 0) {
      return;
    }
    const idx = buttons.indexOf(button);
    if (idx < 0) {
      return;
    }
    event.preventDefault();
    let next = idx;
    if (event.key === 'ArrowRight') {
      next = (idx + 1) % buttons.length;
    } else if (event.key === 'ArrowLeft') {
      next = (idx - 1 + buttons.length) % buttons.length;
    } else if (event.key === 'Home') {
      next = 0;
    } else if (event.key === 'End') {
      next = buttons.length - 1;
    }
    buttons[next]?.focus();
  }

  onVariableSearchInput(event: Event): void {
    this.debug.setVariableSearchQuery((event.target as HTMLInputElement).value);
    this.selectedVariableIndex.set(0);
  }

  startVariableEdit(variablesReference: number, variable: DebugVariable): void {
    this.editingVar.set({
      variablesReference,
      name: variable.name,
      value: variable.value,
    });
  }

  onEditVariableInput(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.editingVar.update((prev) => (prev ? { ...prev, value } : null));
  }

  cancelVariableEdit(): void {
    this.editingVar.set(null);
  }

  async commitVariableEdit(event: Event): Promise<void> {
    event.preventDefault();
    const draft = this.editingVar();
    if (!draft) {
      return;
    }
    this.editingVar.set(null);
    await this.debug.editVariableValue(draft.variablesReference, draft.name, draft.value);
  }

  async addVariableToWatch(variable: DebugVariable): Promise<void> {
    await this.debug.addWatch(variable.evaluateName ?? variable.name);
  }

  onWatchInput(event: Event): void {
    this.watchInput.set((event.target as HTMLInputElement).value);
  }

  async submitWatch(event: Event): Promise<void> {
    event.preventDefault();
    const expr = this.watchInput().trim();
    if (!expr) {
      return;
    }
    this.watchInput.set('');
    await this.debug.addWatch(expr);
  }

  onThreadChange(event: Event): void {
    const id = Number.parseInt((event.target as HTMLSelectElement).value, 10);
    if (Number.isFinite(id)) {
      this.debug.selectThread(id);
    }
  }

  async onSelectFrame(frame: DebugStackFrame): Promise<void> {
    await this.debug.selectFrame(frame.id);
    if (frame.filePath && frame.line > 0) {
      this.emitLocation(frame.filePath, frame.line, frame.column, frame.name);
    }
  }

  toggleAddBreakpointForm(): void {
    const next = !this.addBpFormOpen();
    this.addBpFormOpen.set(next);
    if (next) {
      this.addGroupFormOpen.set(false);
      const preferredFile =
        this.activeFilePath() ?? this.debug.activeFile() ?? '/workspace/src/checkout.ts';
      this.newBpDraft.update((prev) => ({ ...prev, filePath: preferredFile }));
    }
  }

  toggleAddGroupForm(): void {
    const next = !this.addGroupFormOpen();
    this.addGroupFormOpen.set(next);
    if (next) {
      this.addBpFormOpen.set(false);
    }
  }

  updateNewBpField(field: 'filePath' | 'line' | 'expression' | 'group', event: Event): void {
    const value = (event.target as HTMLInputElement | HTMLSelectElement).value;
    this.newBpDraft.update((prev) => ({ ...prev, [field]: value }));
  }

  updateNewBpKind(event: Event): void {
    const kind = (event.target as HTMLSelectElement).value as BreakpointKind;
    this.newBpDraft.update((prev) => ({ ...prev, kind }));
  }

  async submitNewBreakpoint(event: Event): Promise<void> {
    event.preventDefault();
    const draft = this.newBpDraft();
    const lineNum = Number.parseInt(draft.line, 10);
    const filePath = draft.filePath.trim();
    if (!filePath || !Number.isFinite(lineNum) || lineNum <= 0) {
      return;
    }
    const expr = draft.expression.trim() || null;
    await this.debug.addBreakpoint({
      filePath,
      line: lineNum,
      column: null,
      condition: draft.kind === 'conditional' ? expr : null,
      hitCondition: draft.kind === 'hitCount' ? expr : null,
      logMessage: draft.kind === 'logpoint' ? expr : null,
      enabled: true,
      group: draft.group.trim() || null,
      message: null,
      adapterId: null,
    });
    this.addBpFormOpen.set(false);
    this.newBpDraft.update((prev) => ({ ...prev, expression: '' }));
  }

  onNewGroupNameInput(event: Event): void {
    this.newGroupName.set((event.target as HTMLInputElement).value);
  }

  submitNewGroup(event: Event): void {
    event.preventDefault();
    const name = this.newGroupName().trim();
    if (!name) {
      return;
    }
    this.debug.createBreakpointGroup(name);
    this.newGroupName.set('');
    this.addGroupFormOpen.set(false);
  }

  toggleEditBreakpoint(bp: BreakpointSpec): void {
    if (this.editingBp()?.id === bp.id) {
      this.editingBp.set(null);
      return;
    }
    const kind = resolveBreakpointKind(bp);
    const expression =
      kind === 'logpoint'
        ? (bp.logMessage ?? '')
        : kind === 'conditional'
          ? (bp.condition ?? '')
          : kind === 'hitCount'
            ? (bp.hitCondition ?? '')
            : '';
    this.editingBp.set({
      id: bp.id,
      kind,
      expression,
      group: bp.group ?? '',
    });
  }

  updateEditBpKind(event: Event): void {
    const kind = (event.target as HTMLSelectElement).value as BreakpointKind;
    this.editingBp.update((prev) => (prev ? { ...prev, kind } : null));
  }

  updateEditBpGroup(event: Event): void {
    const group = (event.target as HTMLSelectElement).value;
    this.editingBp.update((prev) => (prev ? { ...prev, group } : null));
  }

  updateEditBpExpression(event: Event): void {
    const expression = (event.target as HTMLInputElement).value;
    this.editingBp.update((prev) => (prev ? { ...prev, expression } : null));
  }

  async commitBreakpointEdit(event: Event): Promise<void> {
    event.preventDefault();
    const draft = this.editingBp();
    if (!draft) {
      return;
    }
    const expr = draft.expression.trim() || null;
    await this.debug.updateBreakpoint(draft.id, {
      condition: draft.kind === 'conditional' ? expr : null,
      hitCondition: draft.kind === 'hitCount' ? expr : null,
      logMessage: draft.kind === 'logpoint' ? expr : null,
      group: draft.group.trim() || null,
    });
    this.editingBp.set(null);
  }

  expressionPlaceholder(kind: BreakpointKind): string {
    switch (kind) {
      case 'conditional':
        return 'Condition expression (e.g. user.id === 42)';
      case 'hitCount':
        return 'Hit count condition (e.g. >= 3 or % 2)';
      case 'logpoint':
        return 'Log message with {expr} (e.g. Subtotal={subtotal})';
      case 'line':
        return '';
    }
  }

  formatFile(filePath: string): string {
    return formatDebugFileName(filePath);
  }

  emitLocation(filePath: string, line: number, column = 1, label?: string): void {
    this.openLocation.emit({ filePath, line, column, label });
  }
}
