import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  BreakpointGroup,
  BreakpointGroupSummary,
  BreakpointSpec,
  BreakpointUpdate,
  CompoundLaunchConfiguration,
  DapCapabilities,
  DEBUG_BACKEND_API,
  DebugAdapterInstallProgress,
  DebugAdapterInstallResult,
  DebugAdapterRegistryStatus,
  DebugBackendApi,
  DebugConsoleEntry,
  DebugControlAction,
  DebugScope,
  DebugSessionSnapshot,
  DebugSessionState,
  DebugSessionTreeNode,
  DebugStackFrame,
  DebugThread,
  DebugVariable,
  DebugWatchItem,
  DetectedDebugAdapter,
  EMPTY_DAP_CAPABILITIES,
  ExceptionBreakpointFilter,
  InlineDebugValue,
  LaunchConfiguration,
  LoadedLaunchConfig,
  WatchEvaluationResult,
} from './debug.models';
import { BrowserDebugBackendFake } from './debug-browser-fake';
import {
  BreakpointGroupView,
  buildSessionTreeNodes,
  computeBreakpointGroupSummaries,
  computeBreakpointsByGroup,
  DEFAULT_BREAKPOINT_GROUPS,
  DEFAULT_BREAKPOINTS,
  DEFAULT_BROWSER_WATCHES,
  DEFAULT_CONSOLE_ENTRIES,
  DEFAULT_DEBUG_PROGRAM,
  DEFAULT_EXCEPTION_FILTERS,
  DebugScopeView,
  formatDebugAdapterLabel,
  formatDebugFileName,
  formatVariableDisplayValue,
  interpolateLogpointMessage,
  matchesHitConditionExpression,
  matchesVariableQuery,
  nowTimeString,
  varPinKey,
} from './debug-formatters';
import {
  applySnapshotOp,
  debugCargoOp,
  debugCurrentFileOp,
  debugNpmScriptOp,
  debugTestOp,
  DebugSessionPort,
  initializeDebugOp,
  installAdapterOp,
  loadAdapterRegistryOp,
  loadScopeVariablesOp,
  pullBackendConsoleEntriesOp,
  selectSessionOp,
  startCompoundOp,
  startSingleSessionOp,
  stopSessionOp,
  syncFileBreakpointsOp,
  uninstallAdapterOp,
  upsertSessionOp,
} from './debug-session.controller';

export type { BreakpointGroupView, DebugScopeView };
export {
  BrowserDebugBackendFake,
  DEFAULT_DEBUG_PROGRAM,
  formatDebugAdapterLabel,
  formatDebugFileName,
  formatVariableDisplayValue,
  interpolateLogpointMessage,
  matchesHitConditionExpression,
};

@Injectable({ providedIn: 'root' })
export class DebugService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('debug', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }
  private readonly injectedApi = inject(DEBUG_BACKEND_API, { optional: true });
  private readonly runtime = inject(DesktopRuntimeService);
  private readonly fallbackApi = new BrowserDebugBackendFake();
  private readonly api: DebugBackendApi = this.injectedApi ?? this.fallbackApi;

  private bpCounter = 10;
  private watchCounter = 10;
  private consoleCounter = 10;
  private initialized = false;
  private lastWorkspaceRoot: string | undefined = undefined;

  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.api.isBrowserFake !== true,
  );
  readonly usingBrowserFake = computed<boolean>(() => !this.isDesktopRuntime());
  readonly loading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);

  readonly adapters = signal<readonly DetectedDebugAdapter[]>([]);
  readonly adapterRegistry = signal<readonly DebugAdapterRegistryStatus[]>([]);
  readonly installingAdapterId = signal<string | null>(null);
  readonly installProgress = signal<DebugAdapterInstallProgress | null>(null);
  readonly launchConfigs = signal<readonly LoadedLaunchConfig[]>([]);
  readonly launchCompounds = signal<readonly CompoundLaunchConfiguration[]>([]);
  readonly selectedConfigName = signal<string>('');

  readonly sessions = signal<ReadonlyMap<string, DebugSessionSnapshot>>(new Map());
  readonly sessionId = signal<string | null>(null);
  readonly sessionState = signal<DebugSessionState>('idle');
  readonly stopReason = signal<string | null>(null);
  readonly activeFile = signal<string | null>(null);
  readonly activeLine = signal<number | null>(null);

  readonly threads = signal<readonly DebugThread[]>([]);
  readonly activeThreadId = signal<number | null>(null);
  readonly stackFrames = signal<readonly DebugStackFrame[]>([]);
  readonly activeFrameId = signal<number | null>(null);
  readonly hideLibraryFrames = signal<boolean>(false);

  readonly scopes = signal<readonly DebugScope[]>([]);
  readonly variablesByRef = signal<ReadonlyMap<number, readonly DebugVariable[]>>(new Map());
  readonly expandedVarRefs = signal<ReadonlySet<number>>(new Set());
  readonly pinnedVarKeys = signal<ReadonlySet<string>>(new Set());
  readonly variableSearchQuery = signal<string>('');
  readonly numberFormat = signal<'dec' | 'hex'>('dec');

  readonly inlineValues = signal<readonly InlineDebugValue[]>([]);

  readonly breakpoints = signal<readonly BreakpointSpec[]>(
    this.api.isBrowserFake === true ? DEFAULT_BREAKPOINTS : [],
  );
  readonly breakpointGroups = signal<readonly BreakpointGroup[]>(
    this.api.isBrowserFake === true ? DEFAULT_BREAKPOINT_GROUPS : [],
  );
  readonly breakpointsMuted = signal<boolean>(false);
  readonly exceptionFilters = signal<readonly ExceptionBreakpointFilter[]>(
    DEFAULT_EXCEPTION_FILTERS.map((f) => ({ ...f })),
  );

  readonly watches = signal<readonly DebugWatchItem[]>(
    this.api.isBrowserFake === true ? DEFAULT_BROWSER_WATCHES : [],
  );

  readonly consoleEntries = signal<readonly DebugConsoleEntry[]>(DEFAULT_CONSOLE_ENTRIES);

  readonly restartOnSave = signal<boolean>(false);
  private readonly compoundStopAllGroups: Set<string>[] = [];

  readonly selectedLaunchEntry = computed<LoadedLaunchConfig | null>(() => {
    const name = this.selectedConfigName();
    const list = this.launchConfigs();
    return list.find((entry) => entry.config.name === name) ?? list[0] ?? null;
  });

  readonly selectedLaunchConfig = computed<LaunchConfiguration | null>(
    () => this.selectedLaunchEntry()?.config ?? null,
  );

  readonly isActive = computed<boolean>(() => {
    const state = this.sessionState();
    return state === 'initializing' || state === 'running' || state === 'paused';
  });

  readonly isPaused = computed<boolean>(() => this.sessionState() === 'paused');

  readonly isRunning = computed<boolean>(() => this.sessionState() === 'running');

  readonly activeCapabilities = computed<DapCapabilities>(() => {
    const sid = this.sessionId();
    if (sid) {
      const snap = this.sessions().get(sid);
      if (snap?.capabilities) {
        return snap.capabilities;
      }
    }
    return EMPTY_DAP_CAPABILITIES;
  });

  readonly sessionTreeNodes = computed<readonly DebugSessionTreeNode[]>(() =>
    buildSessionTreeNodes(this.sessions()),
  );

  readonly activeExecutionLocation = computed<{
    readonly filePath: string;
    readonly line: number;
    readonly frameName: string;
  } | null>(() => {
    const filePath = this.activeFile();
    const line = this.activeLine();
    if (!this.isPaused() || !filePath || line === null || line <= 0) {
      return null;
    }
    const activeFrame =
      this.stackFrames().find((f) => f.id === this.activeFrameId()) ?? this.stackFrames()[0];
    return {
      filePath,
      line,
      frameName: activeFrame?.name ?? 'frame',
    };
  });

  readonly visibleStackFrames = computed<readonly DebugStackFrame[]>(() => {
    const frames = this.stackFrames();
    return this.hideLibraryFrames() ? frames.filter((frame) => !frame.isLibrary) : frames;
  });

  readonly filteredScopeViews = computed<readonly DebugScopeView[]>(() => {
    const query = this.variableSearchQuery().trim().toLowerCase();
    const varsMap = this.variablesByRef();
    const pinned = this.pinnedVarKeys();

    return this.scopes().map((scope) => {
      const rawVars = varsMap.get(scope.variablesReference) ?? [];
      const decorated = rawVars.map((v) => ({
        ...v,
        pinned: pinned.has(varPinKey(scope.variablesReference, v.name)),
      }));
      const filtered = query
        ? decorated.filter((v) => matchesVariableQuery(v, query, varsMap))
        : decorated;
      const sorted = [...filtered].sort((a, b) => Number(b.pinned) - Number(a.pinned));
      return { scope, variables: sorted };
    });
  });

  readonly breakpointGroupSummaries = computed<readonly BreakpointGroupSummary[]>(() =>
    computeBreakpointGroupSummaries(
      this.breakpoints(),
      this.breakpointGroups(),
      this.breakpointsMuted(),
    ),
  );

  readonly breakpointsByGroup = computed<readonly BreakpointGroupView[]>(() =>
    computeBreakpointsByGroup(this.breakpoints(), this.breakpointGroups(), this.breakpointsMuted()),
  );

  readonly activeBreakpointCount = computed<number>(() => {
    if (this.breakpointsMuted()) {
      return 0;
    }
    const disabledGroups = new Set(
      this.breakpointGroups()
        .filter((g) => !g.enabled)
        .map((g) => g.name),
    );
    return this.breakpoints().filter(
      (bp) => bp.enabled && (!bp.group || !disabledGroups.has(bp.group)),
    ).length;
  });

  private readonly sessionPort: DebugSessionPort = {
    api: this.api,
    isDesktopRuntime: this.isDesktopRuntime,
    usingBrowserFake: this.usingBrowserFake,
    isPaused: this.isPaused,
    loading: this.loading,
    errorMessage: this.errorMessage,
    adapters: this.adapters,
    adapterRegistry: this.adapterRegistry,
    installingAdapterId: this.installingAdapterId,
    installProgress: this.installProgress,
    launchConfigs: this.launchConfigs,
    launchCompounds: this.launchCompounds,
    selectedConfigName: this.selectedConfigName,
    sessions: this.sessions,
    sessionId: this.sessionId,
    sessionState: this.sessionState,
    stopReason: this.stopReason,
    activeFile: this.activeFile,
    activeLine: this.activeLine,
    threads: this.threads,
    activeThreadId: this.activeThreadId,
    stackFrames: this.stackFrames,
    activeFrameId: this.activeFrameId,
    scopes: this.scopes,
    variablesByRef: this.variablesByRef,
    expandedVarRefs: this.expandedVarRefs,
    inlineValues: this.inlineValues,
    breakpoints: this.breakpoints,
    breakpointGroups: this.breakpointGroups,
    breakpointsMuted: this.breakpointsMuted,
    exceptionFilters: this.exceptionFilters,
    consoleEntries: this.consoleEntries,
    compoundStopAllGroups: this.compoundStopAllGroups,
    getInitialized: () => this.initialized,
    setInitialized: (v) => {
      this.initialized = v;
    },
    getLastWorkspaceRoot: () => this.lastWorkspaceRoot,
    setLastWorkspaceRoot: (root) => {
      this.lastWorkspaceRoot = root;
    },
    nextConsoleId: (prefix) => {
      this.consoleCounter += 1;
      return `${prefix}-${this.consoleCounter}`;
    },
    appendConsoleEntry: (kind, text, source, line, varType, variablesReference) =>
      this.appendConsoleEntry(kind, text, source, line, varType, variablesReference),
    refreshWatches: () => this.refreshWatches(),
    start: (configOverride, activeFile) => this.start(configOverride, activeFile),
  };

  resetWorkspace(): void {
    this.initialized = false;
    this.lastWorkspaceRoot = undefined;
    this.errorMessage.set(null);
    this.launchConfigs.set([]);
    this.launchCompounds.set([]);
    this.selectedConfigName.set('');
    this.sessions.set(new Map());
    this.sessionId.set(null);
    this.sessionState.set('idle');
    this.stopReason.set(null);
    this.activeFile.set(null);
    this.activeLine.set(null);
    this.threads.set([]);
    this.activeThreadId.set(null);
    this.stackFrames.set([]);
    this.activeFrameId.set(null);
    this.scopes.set([]);
    this.variablesByRef.set(new Map());
    this.inlineValues.set([]);
  }

  initialize(workspaceRoot?: string): Promise<void> {
    return initializeDebugOp(this.sessionPort, workspaceRoot);
  }

  loadAdapterRegistry(workspaceRoot?: string): Promise<void> {
    return loadAdapterRegistryOp(this.sessionPort, workspaceRoot);
  }

  installAdapter(adapterId: string, confirmed: boolean): Promise<DebugAdapterInstallResult | null> {
    return installAdapterOp(this.sessionPort, adapterId, confirmed);
  }

  uninstallAdapter(adapterId: string): Promise<boolean> {
    return uninstallAdapterOp(this.sessionPort, adapterId);
  }

  selectLaunchConfig(name: string): void {
    this.selectedConfigName.set(name);
  }

  async start(configOverride?: LaunchConfiguration, activeFile?: string | null): Promise<void> {
    if (!this.initialized) {
      await this.initialize(this.lastWorkspaceRoot);
    }
    const selectedName = this.selectedConfigName();
    if (!configOverride && selectedName.startsWith('compound:')) {
      await this.startCompound(selectedName.slice('compound:'.length), activeFile);
      return;
    }
    const config = configOverride ?? this.selectedLaunchConfig();
    if (!config) {
      this.errorMessage.set('No launch configuration available.');
      return;
    }
    await startSingleSessionOp(this.sessionPort, config, activeFile);
  }

  startCompound(compoundName: string, activeFile?: string | null): Promise<void> {
    return startCompoundOp(this.sessionPort, compoundName, activeFile);
  }

  selectSession(sessionId: string): Promise<void> {
    return selectSessionOp(this.sessionPort, sessionId);
  }

  stopSession(targetSessionId?: string): Promise<void> {
    return stopSessionOp(this.sessionPort, targetSessionId);
  }

  debugCurrentFile(filePath: string, workspaceRoot?: string): Promise<void> {
    return debugCurrentFileOp(this.sessionPort, filePath, workspaceRoot);
  }

  debugNpmScript(scriptName: string, cwd: string, packageManager?: string): Promise<void> {
    return debugNpmScriptOp(this.sessionPort, scriptName, cwd, packageManager);
  }

  debugTest(
    filePath: string,
    testName?: string,
    runnerHint?: string,
    workspaceRoot?: string,
  ): Promise<void> {
    return debugTestOp(this.sessionPort, filePath, testName, runnerHint, workspaceRoot);
  }

  debugCargo(
    mode: 'run' | 'test',
    packageName?: string,
    testName?: string,
    workspaceRoot?: string,
  ): Promise<void> {
    return debugCargoOp(this.sessionPort, mode, packageName, testName, workspaceRoot);
  }

  async disassembleActiveFrame(instructionCount = 32): Promise<readonly Record<string, unknown>[]> {
    const sid = this.sessionId();
    if (!sid || !this.isPaused() || !this.activeCapabilities().supportsDisassembleRequest) {
      return [];
    }
    if (!this.api.disassemble) {
      return [];
    }
    const frame =
      this.stackFrames().find((f) => f.id === this.activeFrameId()) ?? this.stackFrames()[0];
    const memRef = frame?.instructionPointerReference;
    if (!memRef) {
      return [];
    }
    return this.api.disassemble(sid, memRef, instructionCount);
  }

  async readMemoryReference(
    memoryReference: string,
    count = 256,
  ): Promise<Record<string, unknown> | null> {
    const sid = this.sessionId();
    if (!sid || !this.isPaused() || !this.activeCapabilities().supportsReadMemoryRequest) {
      return null;
    }
    if (!this.api.readMemory || !memoryReference.trim()) {
      return null;
    }
    return this.api.readMemory(sid, memoryReference, count);
  }

  async continue(): Promise<void> {
    await this.runControl('continue');
  }

  async stepOver(): Promise<void> {
    await this.runControl('next');
  }

  async stepInto(): Promise<void> {
    await this.runControl('stepIn');
  }

  async stepOut(): Promise<void> {
    await this.runControl('stepOut');
  }

  async pause(): Promise<void> {
    await this.runControl('pause');
  }

  async stop(): Promise<void> {
    await this.stopSession(this.sessionId() ?? undefined);
  }

  async restart(): Promise<void> {
    const config = this.selectedLaunchConfig();
    if (this.sessionId()) {
      await this.runControl('terminate');
    }
    if (config) {
      await this.start(config);
    }
  }

  async selectFrame(frameId: number): Promise<void> {
    const frame = this.stackFrames().find((f) => f.id === frameId);
    if (!frame || frame.isAsyncBoundary) {
      return;
    }
    this.activeFrameId.set(frame.id);
    if (frame.filePath && frame.line > 0) {
      this.activeFile.set(frame.filePath);
      this.activeLine.set(frame.line);
    }

    const sid = this.sessionId();
    if (!sid || !this.isPaused()) {
      return;
    }
    const scopes = await this.api.getScopes(sid, frame.id);
    this.scopes.set(scopes);
    await loadScopeVariablesOp(this.sessionPort, sid, scopes);
    if (frame.filePath && frame.line > 0) {
      const inline = await this.api.getInlineValues(sid, frame.filePath, frame.line);
      this.inlineValues.set(inline);
    }
    await this.refreshWatches();
  }

  async selectThread(threadId: number): Promise<void> {
    this.activeThreadId.set(threadId);
    const sid = this.sessionId();
    if (!sid || !this.isPaused() || !this.api.getSessionSnapshot) {
      return;
    }
    try {
      const fresh = await this.api.getSessionSnapshot(sid, threadId);
      upsertSessionOp(this.sessionPort, fresh);
      await applySnapshotOp(this.sessionPort, fresh);
    } catch {
      // Keep optimistic thread selection if the session resumed in the meantime.
    }
  }

  toggleHideLibraryFrames(): void {
    this.hideLibraryFrames.update((v) => !v);
  }

  setVariableSearchQuery(query: string): void {
    this.variableSearchQuery.set(query);
  }

  toggleNumberFormat(): void {
    this.numberFormat.update((fmt) => (fmt === 'dec' ? 'hex' : 'dec'));
  }

  async toggleVariableExpanded(variablesReference: number): Promise<void> {
    if (variablesReference <= 0) {
      return;
    }
    const current = new Set(this.expandedVarRefs());
    if (current.has(variablesReference)) {
      current.delete(variablesReference);
      this.expandedVarRefs.set(current);
      return;
    }

    current.add(variablesReference);
    this.expandedVarRefs.set(current);

    const sid = this.sessionId();
    if (!sid) {
      return;
    }
    const children = await this.api.getVariables(sid, variablesReference);
    this.variablesByRef.update((prev) => {
      const next = new Map(prev);
      next.set(variablesReference, children);
      return next;
    });
  }

  togglePinVariable(variablesReference: number, varName: string): void {
    const key = varPinKey(variablesReference, varName);
    this.pinnedVarKeys.update((prev) => {
      const next = new Set(prev);
      if (next.has(key)) {
        next.delete(key);
      } else {
        next.add(key);
      }
      return next;
    });
  }

  async editVariableValue(
    variablesReference: number,
    name: string,
    newValue: string,
  ): Promise<void> {
    const sid = this.sessionId();
    if (!sid || !this.isPaused()) {
      return;
    }
    try {
      const updated = await this.api.setVariable(sid, variablesReference, name, newValue);
      this.variablesByRef.update((prev) => {
        const next = new Map(prev);
        const list = next.get(variablesReference) ?? [];
        next.set(
          variablesReference,
          list.map((item) => (item.name === name ? { ...item, ...updated } : item)),
        );
        return next;
      });
      await loadScopeVariablesOp(this.sessionPort, sid, this.scopes());
      const file = this.activeFile();
      const line = this.activeLine();
      if (file && line !== null) {
        const inline = await this.api.getInlineValues(sid, file, line);
        this.inlineValues.set(inline);
      }
      await this.refreshWatches();
      await pullBackendConsoleEntriesOp(this.sessionPort, sid);
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to update variable.');
    }
  }

  async toggleBreakpoint(
    filePath: string,
    line: number,
    group: string | null = null,
  ): Promise<BreakpointSpec | null> {
    const existing = this.breakpoints().find((bp) => bp.filePath === filePath && bp.line === line);
    if (existing) {
      await this.removeBreakpoint(existing.id);
      return null;
    }
    return this.addBreakpoint({
      filePath,
      line,
      column: null,
      condition: null,
      hitCondition: null,
      logMessage: null,
      enabled: true,
      group,
      message: null,
      adapterId: null,
    });
  }

  async addBreakpoint(
    spec: Omit<BreakpointSpec, 'id' | 'verified' | 'hitCount'>,
  ): Promise<BreakpointSpec> {
    this.bpCounter += 1;
    const created: BreakpointSpec = {
      ...spec,
      id: `bp-${this.bpCounter}`,
      verified: this.isActive(),
      hitCount: 0,
    };
    this.breakpoints.update((prev) => [...prev, created]);
    if (spec.group && !this.breakpointGroups().some((g) => g.name === spec.group)) {
      this.createBreakpointGroup(spec.group);
    }
    await syncFileBreakpointsOp(this.sessionPort, created.filePath);
    return created;
  }

  async updateBreakpoint(id: string, patch: BreakpointUpdate): Promise<void> {
    let affectedFile: string | null = null;
    this.breakpoints.update((prev) =>
      prev.map((bp) => {
        if (bp.id !== id) {
          return bp;
        }
        affectedFile = bp.filePath;
        return {
          ...bp,
          line: patch.line ?? bp.line,
          column: patch.column !== undefined ? patch.column : bp.column,
          condition: patch.condition !== undefined ? patch.condition : bp.condition,
          hitCondition: patch.hitCondition !== undefined ? patch.hitCondition : bp.hitCondition,
          logMessage: patch.logMessage !== undefined ? patch.logMessage : bp.logMessage,
          enabled: patch.enabled !== undefined ? patch.enabled : bp.enabled,
          group: patch.group !== undefined ? patch.group : bp.group,
        };
      }),
    );
    if (patch.group && !this.breakpointGroups().some((g) => g.name === patch.group)) {
      this.createBreakpointGroup(patch.group);
    }
    if (affectedFile) {
      await syncFileBreakpointsOp(this.sessionPort, affectedFile);
    }
  }

  async toggleBreakpointEnabled(id: string): Promise<void> {
    const bp = this.breakpoints().find((item) => item.id === id);
    if (!bp) {
      return;
    }
    await this.updateBreakpoint(id, { enabled: !bp.enabled });
  }

  async removeBreakpoint(id: string): Promise<void> {
    const target = this.breakpoints().find((bp) => bp.id === id);
    if (!target) {
      return;
    }
    this.breakpoints.update((prev) => prev.filter((bp) => bp.id !== id));
    await syncFileBreakpointsOp(this.sessionPort, target.filePath);
  }

  async clearAllBreakpoints(): Promise<void> {
    const files = new Set(this.breakpoints().map((bp) => bp.filePath));
    this.breakpoints.set([]);
    for (const filePath of files) {
      await syncFileBreakpointsOp(this.sessionPort, filePath);
    }
  }

  createBreakpointGroup(name: string, description?: string): void {
    const trimmed = name.trim();
    if (!trimmed || this.breakpointGroups().some((g) => g.name === trimmed)) {
      return;
    }
    this.breakpointGroups.update((prev) => [
      ...prev,
      { name: trimmed, enabled: true, description: description?.trim() || null },
    ]);
  }

  async toggleGroup(groupName: string, enabled?: boolean): Promise<void> {
    this.breakpointGroups.update((prev) =>
      prev.map((group) =>
        group.name === groupName
          ? { ...group, enabled: enabled !== undefined ? enabled : !group.enabled }
          : group,
      ),
    );
    const files = new Set(
      this.breakpoints()
        .filter((bp) => bp.group === groupName)
        .map((bp) => bp.filePath),
    );
    for (const filePath of files) {
      await syncFileBreakpointsOp(this.sessionPort, filePath);
    }
  }

  deleteBreakpointGroup(groupName: string): void {
    this.breakpointGroups.update((prev) => prev.filter((g) => g.name !== groupName));
    this.breakpoints.update((prev) =>
      prev.map((bp) => (bp.group === groupName ? { ...bp, group: null } : bp)),
    );
  }

  async muteAll(muted?: boolean): Promise<void> {
    const nextMuted = muted !== undefined ? muted : !this.breakpointsMuted();
    this.breakpointsMuted.set(nextMuted);
    const files = new Set(this.breakpoints().map((bp) => bp.filePath));
    for (const filePath of files) {
      await syncFileBreakpointsOp(this.sessionPort, filePath);
    }
  }

  toggleExceptionFilter(filterId: string): void {
    this.exceptionFilters.update((prev) =>
      prev.map((item) => (item.filter === filterId ? { ...item, enabled: !item.enabled } : item)),
    );
    const sid = this.sessionId();
    if (sid && this.isActive() && this.api.setExceptionBreakpoints) {
      const enabledFilters = this.exceptionFilters()
        .filter((f) => f.enabled)
        .map((f) => f.filter);
      void this.api.setExceptionBreakpoints(sid, enabledFilters).catch(() => undefined);
    }
  }

  breakpointsForFile(filePath: string): readonly BreakpointSpec[] {
    return this.breakpoints().filter((bp) => bp.filePath === filePath);
  }

  inlineValuesForFile(filePath: string): readonly InlineDebugValue[] {
    if (!this.isPaused()) {
      return [];
    }
    return this.inlineValues().filter((item) => item.filePath === filePath);
  }

  async addWatch(expression: string): Promise<void> {
    const trimmed = expression.trim();
    if (!trimmed) {
      return;
    }
    this.watchCounter += 1;
    const watchId = `watch-${this.watchCounter}`;
    let evaluation: WatchEvaluationResult | null = null;
    const sid = this.sessionId();
    if (sid && this.isPaused()) {
      evaluation = await this.api.evaluate(
        sid,
        trimmed,
        this.activeFrameId() ?? undefined,
        'watch',
      );
    }
    this.watches.update((prev) => [...prev, { id: watchId, expression: trimmed, evaluation }]);
  }

  removeWatch(watchId: string): void {
    this.watches.update((prev) => prev.filter((w) => w.id !== watchId));
  }

  async refreshWatches(): Promise<void> {
    const sid = this.sessionId();
    const list = this.watches();
    if (!sid || !this.isPaused()) {
      this.watches.set(list.map((w) => ({ ...w, evaluation: null })));
      return;
    }
    const frameId = this.activeFrameId() ?? undefined;
    const updated = await Promise.all(
      list.map(async (item) => ({
        ...item,
        evaluation: await this.api.evaluate(sid, item.expression, frameId, 'watch'),
      })),
    );
    this.watches.set(updated);
  }

  async evaluateRepl(expression: string): Promise<WatchEvaluationResult | null> {
    const trimmed = expression.trim();
    if (!trimmed) {
      return null;
    }
    this.appendConsoleEntry('input', trimmed);
    const sid = this.sessionId();
    if (!sid || !this.isPaused()) {
      const errorMsg =
        'No paused debug session. Start debugging and pause to evaluate expressions.';
      this.appendConsoleEntry('error', errorMsg);
      return {
        expression: trimmed,
        result: '',
        varType: null,
        variablesReference: 0,
        isError: true,
        errorMessage: errorMsg,
      };
    }

    const result = await this.api.evaluate(sid, trimmed, this.activeFrameId() ?? undefined, 'repl');
    if (result.isError) {
      this.appendConsoleEntry('error', result.errorMessage ?? 'Evaluation failed.');
    } else {
      this.appendConsoleEntry(
        'result',
        result.result,
        null,
        null,
        result.varType,
        result.variablesReference,
      );
    }
    return result;
  }

  async evaluateHover(expression: string): Promise<WatchEvaluationResult | null> {
    const trimmed = expression.trim();
    const sid = this.sessionId();
    if (!trimmed || !sid || !this.isPaused()) {
      return null;
    }
    return this.api.evaluate(sid, trimmed, this.activeFrameId() ?? undefined, 'hover');
  }

  clearConsole(): void {
    this.consoleEntries.set([]);
  }

  toggleRestartOnSave(): void {
    this.restartOnSave.update((v) => !v);
  }

  private async runControl(action: DebugControlAction): Promise<void> {
    const sid = this.sessionId();
    if (!sid) {
      return;
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const snapshot = await this.api.controlSession(
        sid,
        action,
        this.activeThreadId() ?? undefined,
      );
      await applySnapshotOp(this.sessionPort, snapshot);
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Debug action failed.');
    } finally {
      this.loading.set(false);
    }
  }

  private appendConsoleEntry(
    kind: DebugConsoleEntry['kind'],
    text: string,
    source?: string | null,
    line?: number | null,
    varType?: string | null,
    variablesReference?: number,
  ): void {
    this.consoleCounter += 1;
    const entry: DebugConsoleEntry = {
      id: `console-${this.consoleCounter}`,
      timestamp: nowTimeString(),
      kind,
      text,
      source: source ?? null,
      line: line ?? null,
      varType: varType ?? null,
      variablesReference,
    };
    this.consoleEntries.update((prev) => [...prev, entry]);
  }
}
