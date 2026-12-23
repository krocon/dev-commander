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
  templateUrl: './debug-panel.component.html',
  styleUrl: './debug-panel.component.css',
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
