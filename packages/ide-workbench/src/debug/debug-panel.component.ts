import { Component, OnInit, computed, inject, input, output, signal } from '@angular/core';
import {
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
} from '@dev-commander/ui-kit';
import {
  BreakpointKind,
  BreakpointSpec,
  DebugConsoleEntry,
  DebugLocationEvent,
  DebugPanelTabId,
  DebugStackFrame,
  DebugVariable,
  LaunchConfigSource,
  resolveBreakpointKind,
} from './debug.models';
import { DebugService, formatDebugFileName, formatVariableDisplayValue } from './debug.service';

interface DebugTabDescriptor {
  readonly id: DebugPanelTabId;
  readonly label: string;
}

const DEBUG_TABS: readonly DebugTabDescriptor[] = [
  { id: 'variables', label: 'Variables & Watch' },
  { id: 'callStack', label: 'Call Stack' },
  { id: 'breakpoints', label: 'Breakpoints' },
  { id: 'console', label: 'Debug Console' },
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
  imports: [DcIconComponent, DcFileIconComponent],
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
            [disabled]="debug.launchConfigs().length === 0"
            (change)="onLaunchConfigChange($event)"
          >
            @for (entry of debug.launchConfigs(); track entry.config.name) {
              <option [value]="entry.config.name">
                {{ entry.config.name }}{{ formatConfigSourceTag(entry.source) }}
              </option>
            }
          </select>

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

            <div class="dc-vars-scroll">
              @if (!debug.isPaused()) {
                <div class="dc-empty-state">
                  Start a debug session and pause at a breakpoint to inspect Locals, Closures, and
                  inline values.
                </div>
              } @else {
                @for (group of debug.filteredScopeViews(); track group.scope.variablesReference) {
                  <section class="dc-scope-section" [attr.aria-label]="group.scope.name + ' scope'">
                    <div class="dc-scope-header">
                      <span class="dc-scope-name">{{ group.scope.name }}</span>
                      <span class="dc-scope-count">{{ group.variables.length }}</span>
                    </div>

                    @if (group.variables.length === 0) {
                      <div class="dc-scope-empty">No matching variables.</div>
                    } @else {
                      <ul class="dc-var-list">
                        @for (variable of group.variables; track variable.name) {
                          <li
                            class="dc-var-row"
                            [attr.data-changed]="variable.changed ? 'true' : null"
                          >
                            <div class="dc-var-main">
                              @if (variable.variablesReference > 0) {
                                <button
                                  type="button"
                                  class="dc-expand-btn"
                                  [attr.aria-expanded]="isVarExpanded(variable.variablesReference)"
                                  [attr.aria-label]="'Toggle ' + variable.name + ' properties'"
                                  (click)="
                                    debug.toggleVariableExpanded(variable.variablesReference)
                                  "
                                >
                                  <dc-icon
                                    [name]="
                                      isVarExpanded(variable.variablesReference)
                                        ? 'chevron-down'
                                        : 'chevron-right'
                                    "
                                    [size]="12"
                                  />
                                </button>
                              } @else {
                                <span class="dc-expand-spacer" aria-hidden="true"></span>
                              }

                              <span class="dc-var-name">{{ variable.name }}</span>
                              <span class="dc-var-sep">:</span>

                              @if (
                                isEditingVariable(group.scope.variablesReference, variable.name)
                              ) {
                                <form
                                  class="dc-inline-edit-form"
                                  (submit)="commitVariableEdit($event)"
                                >
                                  <input
                                    type="text"
                                    class="dc-inline-input"
                                    [attr.aria-label]="'Edit value for ' + variable.name"
                                    [value]="editingVar()?.value ?? ''"
                                    (input)="onEditVariableInput($event)"
                                    (keydown.escape)="cancelVariableEdit()"
                                  />
                                  <button type="submit" class="dc-mini-btn dc-mini-accent">
                                    Save
                                  </button>
                                  <button
                                    type="button"
                                    class="dc-mini-btn"
                                    (click)="cancelVariableEdit()"
                                  >
                                    Cancel
                                  </button>
                                </form>
                              } @else {
                                <span
                                  class="dc-var-value"
                                  [class.dc-var-changed]="variable.changed"
                                  [title]="variable.value"
                                >
                                  {{ formatVarValue(variable) }}
                                </span>
                                @if (variable.varType; as vt) {
                                  <span class="dc-var-type">{{ vt }}</span>
                                }
                              }
                            </div>

                            <div class="dc-var-actions">
                              <button
                                type="button"
                                class="dc-micro-btn"
                                [attr.aria-pressed]="variable.pinned"
                                [title]="variable.pinned ? 'Unpin variable' : 'Pin variable'"
                                [attr.aria-label]="'Pin ' + variable.name"
                                (click)="
                                  debug.togglePinVariable(
                                    group.scope.variablesReference,
                                    variable.name
                                  )
                                "
                              >
                                <dc-icon
                                  name="pin"
                                  [size]="11"
                                  [tone]="variable.pinned ? 'accent' : 'muted'"
                                />
                              </button>
                              <button
                                type="button"
                                class="dc-micro-btn"
                                title="Edit variable value"
                                [attr.aria-label]="'Edit ' + variable.name"
                                (click)="
                                  startVariableEdit(group.scope.variablesReference, variable)
                                "
                              >
                                <dc-icon name="edit" [size]="11" tone="muted" />
                              </button>
                              <button
                                type="button"
                                class="dc-micro-btn"
                                title="Add to Watch"
                                [attr.aria-label]="'Add ' + variable.name + ' to Watch'"
                                (click)="addVariableToWatch(variable)"
                              >
                                <dc-icon name="eye" [size]="11" tone="muted" />
                              </button>
                            </div>
                          </li>

                          @if (
                            variable.variablesReference > 0 &&
                            isVarExpanded(variable.variablesReference)
                          ) {
                            @for (
                              child of childVariables(variable.variablesReference);
                              track child.name
                            ) {
                              <li
                                class="dc-var-row dc-var-child"
                                [attr.data-changed]="child.changed ? 'true' : null"
                              >
                                <div class="dc-var-main">
                                  <span class="dc-expand-spacer" aria-hidden="true"></span>
                                  <span class="dc-var-name">{{ child.name }}</span>
                                  <span class="dc-var-sep">:</span>

                                  @if (isEditingVariable(variable.variablesReference, child.name)) {
                                    <form
                                      class="dc-inline-edit-form"
                                      (submit)="commitVariableEdit($event)"
                                    >
                                      <input
                                        type="text"
                                        class="dc-inline-input"
                                        [attr.aria-label]="'Edit value for ' + child.name"
                                        [value]="editingVar()?.value ?? ''"
                                        (input)="onEditVariableInput($event)"
                                        (keydown.escape)="cancelVariableEdit()"
                                      />
                                      <button type="submit" class="dc-mini-btn dc-mini-accent">
                                        Save
                                      </button>
                                      <button
                                        type="button"
                                        class="dc-mini-btn"
                                        (click)="cancelVariableEdit()"
                                      >
                                        Cancel
                                      </button>
                                    </form>
                                  } @else {
                                    <span
                                      class="dc-var-value"
                                      [class.dc-var-changed]="child.changed"
                                    >
                                      {{ formatVarValue(child) }}
                                    </span>
                                    @if (child.varType; as cvt) {
                                      <span class="dc-var-type">{{ cvt }}</span>
                                    }
                                  }
                                </div>

                                <div class="dc-var-actions">
                                  <button
                                    type="button"
                                    class="dc-micro-btn"
                                    title="Edit property value"
                                    [attr.aria-label]="'Edit ' + child.name"
                                    (click)="startVariableEdit(variable.variablesReference, child)"
                                  >
                                    <dc-icon name="edit" [size]="11" tone="muted" />
                                  </button>
                                  <button
                                    type="button"
                                    class="dc-micro-btn"
                                    title="Add property to Watch"
                                    [attr.aria-label]="
                                      'Watch ' + (child.evaluateName ?? child.name)
                                    "
                                    (click)="addVariableToWatch(child)"
                                  >
                                    <dc-icon name="eye" [size]="11" tone="muted" />
                                  </button>
                                </div>
                              </li>
                            }
                          }
                        }
                      </ul>
                    }
                  </section>
                }
              }

              <section class="dc-watch-section" aria-label="Watch expressions">
                <div class="dc-scope-header">
                  <span class="dc-scope-name">Watch</span>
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

                @if (debug.watches().length === 0) {
                  <div class="dc-scope-empty">No watch expressions added.</div>
                } @else {
                  <ul class="dc-var-list">
                    @for (watch of debug.watches(); track watch.id) {
                      <li class="dc-var-row">
                        <div class="dc-var-main">
                          <span class="dc-var-name">{{ watch.expression }}</span>
                          <span class="dc-var-sep">=</span>
                          @if (watch.evaluation; as ev) {
                            @if (ev.isError) {
                              <span class="dc-watch-error" [title]="ev.errorMessage ?? 'Error'">
                                {{ ev.errorMessage ?? 'Error' }}
                              </span>
                            } @else {
                              <span class="dc-var-value">{{ ev.result }}</span>
                              @if (ev.varType; as wvt) {
                                <span class="dc-var-type">{{ wvt }}</span>
                              }
                            }
                          } @else {
                            <span class="dc-var-muted">not available</span>
                          }
                        </div>
                        <button
                          type="button"
                          class="dc-micro-btn"
                          title="Remove watch"
                          [attr.aria-label]="'Remove watch ' + watch.expression"
                          (click)="debug.removeWatch(watch.id)"
                        >
                          <dc-icon name="trash" [size]="11" tone="muted" />
                        </button>
                      </li>
                    }
                  </ul>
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

            <div class="dc-list-scroll">
              @if (debug.visibleStackFrames().length === 0) {
                <div class="dc-empty-state">
                  No active call stack. Pause execution to inspect frames.
                </div>
              } @else {
                <ul class="dc-frame-list">
                  @for (frame of debug.visibleStackFrames(); track frame.id) {
                    @if (frame.isAsyncBoundary) {
                      <li class="dc-async-divider" aria-label="Async stack boundary">
                        <span class="dc-async-badge">{{ frame.name }}</span>
                      </li>
                    } @else {
                      <li>
                        <button
                          type="button"
                          class="dc-frame-btn"
                          [class.active]="debug.activeFrameId() === frame.id"
                          [class.library]="frame.isLibrary"
                          (click)="onSelectFrame(frame)"
                        >
                          <span class="dc-frame-left">
                            @if (frame.filePath; as fp) {
                              <dc-file-icon [path]="fp" [size]="13" />
                            } @else {
                              <dc-icon name="layers" [size]="13" tone="muted" />
                            }
                            <span class="dc-frame-name">{{ frame.name }}</span>
                            @if (frame.isLibrary) {
                              <span class="dc-tag-muted">library</span>
                            }
                          </span>
                          <span class="dc-frame-loc">
                            {{ frame.sourceName ?? formatFile(frame.filePath ?? '') }}:{{
                              frame.line
                            }}:{{ frame.column }}
                          </span>
                        </button>
                      </li>
                    }
                  }
                </ul>
              }
            </div>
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

            <div class="dc-list-scroll">
              @for (group of debug.breakpointsByGroup(); track group.name) {
                <section
                  class="dc-bp-group"
                  [class.muted]="debug.breakpointsMuted() || !group.enabled"
                >
                  <div class="dc-bp-group-header">
                    @if (!group.isUngrouped) {
                      <label class="dc-bp-group-toggle">
                        <input
                          type="checkbox"
                          [checked]="group.enabled"
                          [attr.aria-label]="'Toggle breakpoint group ' + group.name"
                          (change)="debug.toggleGroup(group.name)"
                        />
                        <span class="dc-bp-group-name">{{ group.name }}</span>
                        <span class="dc-tab-count">
                          {{ group.activeCount }}/{{ group.breakpoints.length }}
                        </span>
                      </label>
                    } @else {
                      <span class="dc-bp-group-toggle">
                        <span class="dc-bp-group-name">{{ group.name }}</span>
                        <span class="dc-tab-count">
                          {{ group.activeCount }}/{{ group.breakpoints.length }}
                        </span>
                      </span>
                    }
                    @if (!group.isUngrouped) {
                      <button
                        type="button"
                        class="dc-micro-btn"
                        title="Delete breakpoint group"
                        [attr.aria-label]="'Delete group ' + group.name"
                        (click)="debug.deleteBreakpointGroup(group.name)"
                      >
                        <dc-icon name="trash" [size]="11" tone="muted" />
                      </button>
                    }
                  </div>

                  @if (group.breakpoints.length === 0) {
                    <div class="dc-scope-empty">No breakpoints in this group.</div>
                  } @else {
                    <ul class="dc-bp-list">
                      @for (bp of group.breakpoints; track bp.id) {
                        <li class="dc-bp-item">
                          <div class="dc-bp-row">
                            <input
                              type="checkbox"
                              [checked]="bp.enabled"
                              [attr.aria-label]="
                                'Toggle breakpoint at ' + formatFile(bp.filePath) + ':' + bp.line
                              "
                              (change)="debug.toggleBreakpointEnabled(bp.id)"
                            />
                            <dc-icon [name]="bpIconName(bp)" [size]="13" [tone]="bpIconTone(bp)" />
                            <button
                              type="button"
                              class="dc-bp-link"
                              (click)="emitLocation(bp.filePath, bp.line, bp.column ?? 1)"
                            >
                              <span class="dc-bp-file">{{ formatFile(bp.filePath) }}</span>
                              <span class="dc-bp-line">:{{ bp.line }}</span>
                            </button>

                            @if (bpDetailBadge(bp); as detail) {
                              <span class="dc-bp-detail" [title]="detail">{{ detail }}</span>
                            }

                            <div class="dc-var-actions">
                              <button
                                type="button"
                                class="dc-micro-btn"
                                title="Configure Condition, Hit Count, or Logpoint"
                                [attr.aria-label]="
                                  'Configure breakpoint at ' +
                                  formatFile(bp.filePath) +
                                  ':' +
                                  bp.line
                                "
                                (click)="toggleEditBreakpoint(bp)"
                              >
                                <dc-icon name="edit" [size]="11" tone="muted" />
                              </button>
                              <button
                                type="button"
                                class="dc-micro-btn"
                                title="Remove breakpoint"
                                [attr.aria-label]="
                                  'Remove breakpoint at ' + formatFile(bp.filePath) + ':' + bp.line
                                "
                                (click)="debug.removeBreakpoint(bp.id)"
                              >
                                <dc-icon name="close" [size]="11" tone="muted" />
                              </button>
                            </div>
                          </div>

                          @if (editingBp()?.id === bp.id) {
                            <form class="dc-bp-editor" (submit)="commitBreakpointEdit($event)">
                              <div class="dc-form-grid">
                                <select
                                  class="dc-inline-select"
                                  aria-label="Edit breakpoint kind"
                                  [value]="editingBp()?.kind ?? 'line'"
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
                                  [value]="editingBp()?.group ?? ''"
                                  (change)="updateEditBpGroup($event)"
                                >
                                  <option value="">Ungrouped</option>
                                  @for (grp of debug.breakpointGroups(); track grp.name) {
                                    <option [value]="grp.name">{{ grp.name }}</option>
                                  }
                                </select>
                              </div>
                              @if ((editingBp()?.kind ?? 'line') !== 'line') {
                                <input
                                  type="text"
                                  class="dc-inline-input"
                                  [attr.aria-label]="
                                    expressionPlaceholder(editingBp()?.kind ?? 'conditional')
                                  "
                                  [placeholder]="
                                    expressionPlaceholder(editingBp()?.kind ?? 'conditional')
                                  "
                                  [value]="editingBp()?.expression ?? ''"
                                  (input)="updateEditBpExpression($event)"
                                />
                              }
                              <div class="dc-form-actions">
                                <button type="submit" class="dc-mini-btn dc-mini-accent">
                                  Apply
                                </button>
                                <button
                                  type="button"
                                  class="dc-mini-btn"
                                  (click)="editingBp.set(null)"
                                >
                                  Cancel
                                </button>
                              </div>
                            </form>
                          }
                        </li>
                      }
                    </ul>
                  }
                </section>
              }

              <section class="dc-bp-group" aria-label="Exception breakpoints">
                <div class="dc-bp-group-header">
                  <span class="dc-bp-group-name">Exception Breakpoints</span>
                </div>
                <ul class="dc-bp-list">
                  @for (flt of debug.exceptionFilters(); track flt.filter) {
                    <li class="dc-bp-item">
                      <label class="dc-exception-row">
                        <input
                          type="checkbox"
                          [checked]="flt.enabled"
                          (change)="debug.toggleExceptionFilter(flt.filter)"
                        />
                        <span>{{ flt.label }}</span>
                      </label>
                    </li>
                  }
                </ul>
              </section>
            </div>
          }

          @case ('console') {
            <div class="dc-subbar">
              <span class="dc-console-meta"> {{ debug.consoleEntries().length }} message(s) </span>
              <button
                type="button"
                class="dc-chip-btn"
                [disabled]="debug.consoleEntries().length === 0"
                (click)="debug.clearConsole()"
              >
                Clear Console
              </button>
            </div>

            <div
              class="dc-console-log"
              role="log"
              aria-live="polite"
              aria-label="Debug console output"
            >
              @if (debug.consoleEntries().length === 0) {
                <div class="dc-empty-state">Debug console output and logpoints appear here.</div>
              } @else {
                @for (entry of debug.consoleEntries(); track entry.id) {
                  <div class="dc-console-line" [attr.data-kind]="entry.kind">
                    <span class="dc-console-time">{{ entry.timestamp }}</span>
                    <span class="dc-console-prefix">{{ consolePrefix(entry) }}</span>
                    <span class="dc-console-text">{{ entry.text }}</span>
                    @if (entry.varType; as vt) {
                      <span class="dc-var-type">{{ vt }}</span>
                    }
                    @if (entry.source && entry.line) {
                      <button
                        type="button"
                        class="dc-link-btn dc-console-src"
                        (click)="emitLocation(entry.source, entry.line, 1)"
                      >
                        {{ formatFile(entry.source) }}:{{ entry.line }}
                      </button>
                    }
                  </div>
                }
              }
            </div>

            <form class="dc-repl-form" (submit)="submitRepl($event)">
              <span class="dc-repl-prompt" aria-hidden="true">&gt;</span>
              <label class="dc-sr-only" for="dc-repl-input"
                >Evaluate expression in active frame</label
              >
              <input
                id="dc-repl-input"
                type="text"
                class="dc-repl-input"
                placeholder="Evaluate expression (e.g. user.name, subtotal * 0.1)..."
                [value]="replInput()"
                (input)="onReplInput($event)"
                (keydown)="onReplKeydown($event)"
              />
              <button type="submit" class="dc-mini-btn dc-mini-accent">
                <dc-icon name="send" [size]="11" />
                <span>Eval</span>
              </button>
            </form>
          }
        }
      </div>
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
    .dc-tab-body {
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
    }

    .dc-tab-body {
      flex: 1;
    }

    .dc-debug-header,
    .dc-subbar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      flex-shrink: 0;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-debug-header {
      justify-content: space-between;
      padding: 6px 10px;
      background: var(--dc-bg-header);
    }

    .dc-subbar {
      padding: 5px 8px;
      background: var(--dc-bg-surface);
    }

    .dc-launch-group,
    .dc-debug-toolbar,
    .dc-form-grid,
    .dc-form-actions {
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

    .dc-launch-select,
    .dc-thread-select,
    .dc-inline-select,
    .dc-inline-input,
    .dc-repl-input {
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

    .dc-inline-input,
    .dc-repl-input {
      flex: 1;
      font-family: var(--dc-font-mono);
    }

    .dc-repl-input {
      background: var(--dc-bg-surface-alt);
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
      background: var(--dc-bg-surface);
    }

    .dc-tool-btn:hover:not(:disabled),
    .dc-chip-btn:hover:not(:disabled),
    .dc-mini-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-tool-btn:disabled,
    .dc-chip-btn:disabled,
    .dc-mini-btn:disabled {
      opacity: 0.42;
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

    .dc-exec-inline-count,
    .dc-console-src {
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

    .dc-vars-scroll,
    .dc-list-scroll {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
    }

    .dc-empty-state {
      padding: 18px 14px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-scope-section,
    .dc-watch-section,
    .dc-bp-group,
    .dc-bp-item {
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-bp-group.muted {
      opacity: 0.6;
    }

    .dc-scope-header,
    .dc-bp-group-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      font-weight: 600;
    }

    .dc-scope-empty {
      padding: 6px 12px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-var-list,
    .dc-frame-list,
    .dc-bp-list {
      list-style: none;
      margin: 0;
      padding: 0;
    }

    .dc-var-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 3px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-var-row[data-changed='true'] {
      background: color-mix(in oklab, var(--dc-accent) 10%, transparent);
    }

    .dc-var-child {
      padding-inline-start: 26px;
    }

    .dc-var-main,
    .dc-inline-edit-form,
    .dc-watch-form {
      display: flex;
      align-items: center;
      gap: 4px;
      min-width: 0;
      flex: 1;
    }

    .dc-var-main {
      overflow: hidden;
    }

    .dc-watch-form {
      padding: 6px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-expand-btn,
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

    .dc-expand-btn:hover,
    .dc-micro-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-border-subtle);
    }

    .dc-expand-spacer {
      width: 24px;
      flex: none;
    }

    .dc-var-name {
      color: var(--syn-property);
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-var-sep,
    .dc-bp-line,
    .dc-console-time,
    .dc-frame-loc,
    .dc-console-meta {
      color: var(--dc-text-muted);
    }

    .dc-var-value,
    .dc-watch-error,
    .dc-frame-name,
    .dc-bp-detail {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-var-value {
      color: var(--syn-string);
    }

    .dc-var-changed {
      color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-var-type {
      color: var(--syn-type);
      font-size: 10px;
      white-space: nowrap;
    }

    .dc-var-muted {
      color: var(--dc-text-muted);
      font-style: italic;
    }

    .dc-watch-error {
      color: var(--dc-danger);
    }

    .dc-var-actions {
      display: inline-flex;
      align-items: center;
      gap: 2px;
      flex-shrink: 0;
    }

    .dc-frame-btn {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      min-height: 28px;
      padding: 4px 10px;
      border: none;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
      font-size: 12px;
    }

    .dc-frame-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-frame-btn.active {
      background: var(--dc-bg-selected);
      font-weight: 600;
    }

    .dc-frame-btn.library {
      opacity: 0.65;
    }

    .dc-frame-left {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      overflow: hidden;
    }

    .dc-frame-name,
    .dc-frame-loc,
    .dc-async-badge,
    .dc-bp-detail {
      font-family: var(--dc-font-mono);
    }

    .dc-frame-loc {
      font-size: 11px;
      white-space: nowrap;
    }

    .dc-tag-muted {
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-async-divider {
      padding: 3px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      text-align: center;
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-inline-card-form,
    .dc-bp-editor {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
    }

    .dc-bp-group-toggle {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      cursor: pointer;
    }

    .dc-bp-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 10px;
      min-height: 28px;
    }

    .dc-bp-link,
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

    .dc-bp-link:hover,
    .dc-link-btn:hover {
      text-decoration: underline;
      background: var(--dc-bg-hover);
    }

    .dc-bp-file {
      font-weight: 600;
    }

    .dc-bp-detail {
      flex: 1;
      min-width: 0;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      font-size: 10px;
    }

    .dc-exception-row {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 5px 10px;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-console-meta {
      font-size: 11px;
      margin-inline-end: auto;
    }

    .dc-console-log {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 6px 8px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.5;
    }

    .dc-console-line {
      display: flex;
      align-items: baseline;
      gap: 6px;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
    }

    .dc-console-line[data-kind='error'],
    .dc-console-line[data-kind='stderr'] {
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
    }

    .dc-console-line[data-kind='logpoint'] {
      color: var(--dc-accent);
      background: color-mix(in oklab, var(--dc-accent) 10%, transparent);
    }

    .dc-console-line[data-kind='input'] {
      color: var(--dc-text-muted);
    }

    .dc-console-line[data-kind='result'] {
      color: var(--dc-success);
    }

    .dc-console-time {
      font-size: 10px;
      flex-shrink: 0;
    }

    .dc-console-prefix {
      font-weight: 600;
      flex-shrink: 0;
    }

    .dc-console-text {
      flex: 1;
      min-width: 0;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-repl-form {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-surface);
      border-top: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-repl-prompt {
      font-family: var(--dc-font-mono);
      font-weight: 700;
      color: var(--dc-accent);
    }

    button:focus-visible,
    select:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }
  `,
})
export class DebugPanelComponent implements OnInit {
  readonly debug = inject(DebugService);

  readonly autoInitialize = input<boolean>(true);
  readonly workspaceRoot = input<string | undefined>(undefined);
  readonly activeFilePath = input<string | null>(null);

  readonly openLocation = output<DebugLocationEvent>();

  readonly tabs = DEBUG_TABS;
  readonly activeTab = signal<DebugPanelTabId>('variables');

  readonly watchInput = signal<string>('');
  readonly replInput = signal<string>('');
  readonly replHistory = signal<readonly string[]>([]);
  readonly replHistoryIndex = signal<number>(-1);

  readonly editingVar = signal<VariableEditDraft | null>(null);
  readonly editingBp = signal<BreakpointEditorDraft | null>(null);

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

  async ngOnInit(): Promise<void> {
    if (this.autoInitialize()) {
      await this.debug.initialize(this.workspaceRoot());
    }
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
      await this.debug.start();
    }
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
  }

  isVarExpanded(ref: number): boolean {
    return this.debug.expandedVarRefs().has(ref);
  }

  childVariables(ref: number): readonly DebugVariable[] {
    return this.debug.variablesByRef().get(ref) ?? [];
  }

  formatVarValue(variable: DebugVariable): string {
    return formatVariableDisplayValue(variable, this.debug.numberFormat());
  }

  isEditingVariable(variablesReference: number, name: string): boolean {
    const draft = this.editingVar();
    return draft !== null && draft.variablesReference === variablesReference && draft.name === name;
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

  bpIconName(bp: BreakpointSpec): DcIconName {
    return resolveBreakpointKind(bp) === 'logpoint' ? 'logpoint' : 'breakpoint';
  }

  bpIconTone(bp: BreakpointSpec): DcIconTone {
    if (!bp.enabled || this.debug.breakpointsMuted()) {
      return 'muted';
    }
    const kind = resolveBreakpointKind(bp);
    if (kind === 'logpoint') {
      return 'accent';
    }
    if (kind === 'conditional' || kind === 'hitCount') {
      return 'warning';
    }
    return 'danger';
  }

  bpDetailBadge(bp: BreakpointSpec): string | null {
    const kind = resolveBreakpointKind(bp);
    if (kind === 'logpoint' && bp.logMessage) {
      return `log: ${bp.logMessage}`;
    }
    if (kind === 'conditional' && bp.condition) {
      return `when: ${bp.condition}`;
    }
    if (kind === 'hitCount' && bp.hitCondition) {
      return `hit: ${bp.hitCondition}`;
    }
    return null;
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

  consolePrefix(entry: DebugConsoleEntry): string {
    switch (entry.kind) {
      case 'input':
        return '>';
      case 'result':
        return '<';
      case 'error':
      case 'stderr':
        return '!';
      case 'logpoint':
        return 'L';
      default:
        return '*';
    }
  }

  onReplInput(event: Event): void {
    this.replInput.set((event.target as HTMLInputElement).value);
  }

  onReplKeydown(event: KeyboardEvent): void {
    const history = this.replHistory();
    if (history.length === 0) {
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      const idx = this.replHistoryIndex();
      const next = idx < 0 ? history.length - 1 : Math.max(0, idx - 1);
      this.replHistoryIndex.set(next);
      this.replInput.set(history[next] ?? '');
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      const idx = this.replHistoryIndex();
      if (idx < 0) {
        return;
      }
      if (idx >= history.length - 1) {
        this.replHistoryIndex.set(-1);
        this.replInput.set('');
      } else {
        const next = idx + 1;
        this.replHistoryIndex.set(next);
        this.replInput.set(history[next] ?? '');
      }
    }
  }

  async submitRepl(event: Event): Promise<void> {
    event.preventDefault();
    const expr = this.replInput().trim();
    if (!expr) {
      return;
    }
    this.replHistory.update((prev) => [...prev.slice(-49), expr]);
    this.replHistoryIndex.set(-1);
    this.replInput.set('');
    await this.debug.evaluateRepl(expr);
  }

  formatFile(filePath: string): string {
    return formatDebugFileName(filePath);
  }

  emitLocation(filePath: string, line: number, column = 1, label?: string): void {
    this.openLocation.emit({ filePath, line, column, label });
  }
}
