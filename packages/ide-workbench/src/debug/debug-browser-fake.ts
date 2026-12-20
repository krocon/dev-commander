import {
  BreakpointSpec,
  DebugAdapterKind,
  DebugAdapterRegistryStatus,
  DebugBackendApi,
  DebugConsoleEntry,
  DebugControlAction,
  DebugScope,
  DebugSessionSnapshot,
  DebugSessionState,
  DebugStackFrame,
  DebugThread,
  DebugVariable,
  DetectedDebugAdapter,
  EMPTY_DAP_CAPABILITIES,
  ExceptionBreakpointFilter,
  InlineDebugValue,
  LaunchConfiguration,
  WatchEvaluationResult,
  WorkspaceLaunchConfigs,
  resolveBreakpointKind,
} from './debug.models';
import {
  buildFakeLaunchConfigs,
  createBrowserFakeTraceData,
  FAKE_ADAPTER_REGISTRY,
  FAKE_DETECTED_ADAPTERS,
  TraceStep,
  TraceVarEntry,
} from './debug-browser-fake.fixtures';
import {
  DEFAULT_DEBUG_PROGRAM,
  DEFAULT_EXCEPTION_FILTERS,
  formatDebugFileName,
  interpolateLogpointMessage,
  matchesHitConditionExpression,
  nowTimeString,
  parseComparableLiteral,
} from './debug-formatters';

/**
 * Deterministic in-browser DAP simulator mirroring `crates/dc-debug/src/mock.rs`.
 * Powers `pnpm start` browser mode and fast Vitest unit tests without a Tauri runtime.
 */
export class BrowserDebugBackendFake implements DebugBackendApi {
  readonly isBrowserFake = true;
  private sessionCounter = 0;
  private consoleCounter = 0;
  private activeSessionId: string | null = null;
  private activeConfig: LaunchConfiguration | null = null;
  private state: DebugSessionState = 'idle';
  private programPath = DEFAULT_DEBUG_PROGRAM;
  private currentStepIndex = 0;
  private stopReason: string | null = null;
  private readonly steps: TraceStep[];
  private readonly childVars: Map<number, TraceVarEntry[]>;
  private readonly closureVars: TraceVarEntry[];
  private readonly globalVars: TraceVarEntry[];
  private readonly previousValues = new Map<string, string>();
  private readonly overrides = new Map<string, string>();
  private readonly breakpointsByFile = new Map<string, BreakpointSpec[]>();
  private readonly pendingConsole: DebugConsoleEntry[] = [];
  private readonly exceptionFilters: ExceptionBreakpointFilter[] = DEFAULT_EXCEPTION_FILTERS.map(
    (f) => ({ ...f }),
  );

  constructor() {
    const data = createBrowserFakeTraceData();
    this.steps = data.steps;
    this.childVars = data.childVars;
    this.closureVars = data.closureVars;
    this.globalVars = data.globalVars;
  }

  async detectAdapters(): Promise<readonly DetectedDebugAdapter[]> {
    return FAKE_DETECTED_ADAPTERS;
  }

  async loadLaunchConfigs(workspaceRoot = '/workspace'): Promise<WorkspaceLaunchConfigs> {
    return buildFakeLaunchConfigs(workspaceRoot);
  }

  async startSession(
    config: LaunchConfiguration,
    breakpoints: readonly BreakpointSpec[],
  ): Promise<DebugSessionSnapshot> {
    this.sessionCounter += 1;
    this.activeSessionId = `dap-session-${this.sessionCounter}`;
    this.activeConfig = config;
    this.programPath = config.program?.trim() || DEFAULT_DEBUG_PROGRAM;
    this.previousValues.clear();
    this.overrides.clear();
    this.pendingConsole.length = 0;

    this.breakpointsByFile.clear();
    for (const bp of breakpoints) {
      const list = this.breakpointsByFile.get(bp.filePath) ?? [];
      list.push({ ...bp, verified: true, hitCount: 0 });
      this.breakpointsByFile.set(bp.filePath, list);
    }

    this.pushConsole('system', `Started debug session "${config.name}" (${config.type}).`);

    if (config.stopOnEntry) {
      this.currentStepIndex = 0;
      this.state = 'paused';
      this.stopReason = 'entry';
      this.pushConsole('console', `Paused on entry at ${formatDebugFileName(this.programPath)}:7`);
      return this.buildSnapshot();
    }

    const hitIndex = this.scanForBreakpoint(0);
    if (hitIndex !== null) {
      this.currentStepIndex = hitIndex;
      this.state = 'paused';
      this.stopReason = 'breakpoint';
      const step = this.steps[hitIndex];
      this.pushConsole(
        'console',
        `Hit breakpoint at ${formatDebugFileName(this.programPath)}:${step?.line ?? 7}`,
        this.programPath,
        step?.line ?? 7,
      );
    } else {
      this.currentStepIndex = 0;
      this.state = 'paused';
      this.stopReason = 'entry';
      this.pushConsole(
        'console',
        `No active breakpoint hit immediately; paused at ${formatDebugFileName(this.programPath)}:7`,
      );
    }
    return this.buildSnapshot();
  }

  async controlSession(
    sessionId: string,
    action: DebugControlAction,
  ): Promise<DebugSessionSnapshot> {
    if (!this.activeSessionId || this.activeSessionId !== sessionId) {
      return this.buildSnapshot();
    }

    if (action === 'terminate' || action === 'disconnect') {
      this.state = 'terminated';
      this.stopReason = 'terminated';
      this.pushConsole(
        'system',
        `Debug session ${action === 'disconnect' ? 'disconnected' : 'terminated'}.`,
      );
      return this.buildSnapshot();
    }

    if (action === 'pause') {
      this.state = 'paused';
      this.stopReason = 'pause';
      this.pushConsole('console', 'Execution paused by user request.');
      return this.buildSnapshot();
    }

    this.snapshotPreviousValues();

    const current = this.steps[this.currentStepIndex];
    if (!current) {
      this.state = 'terminated';
      this.stopReason = 'exited';
      return this.buildSnapshot();
    }

    let nextIndex: number | null = null;
    if (action === 'stepIn') {
      nextIndex = this.currentStepIndex + 1 < this.steps.length ? this.currentStepIndex + 1 : null;
      this.stopReason = 'step';
    } else if (action === 'next') {
      for (let i = this.currentStepIndex + 1; i < this.steps.length; i += 1) {
        const candidate = this.steps[i];
        if (candidate && candidate.depth <= current.depth) {
          nextIndex = i;
          break;
        }
      }
      this.stopReason = 'step';
    } else if (action === 'stepOut') {
      if (current.depth > 0) {
        for (let i = this.currentStepIndex + 1; i < this.steps.length; i += 1) {
          const candidate = this.steps[i];
          if (candidate && candidate.depth < current.depth) {
            nextIndex = i;
            break;
          }
        }
      } else {
        nextIndex =
          this.currentStepIndex + 1 < this.steps.length ? this.currentStepIndex + 1 : null;
      }
      this.stopReason = 'step';
    } else if (action === 'continue') {
      nextIndex = this.scanForBreakpoint(this.currentStepIndex + 1);
      this.stopReason = nextIndex !== null ? 'breakpoint' : 'exited';
    }

    if (nextIndex === null) {
      this.state = 'terminated';
      this.stopReason = 'exited';
      this.pushConsole('stdout', 'calculateTotal() returned 64.8');
      this.pushConsole('system', 'Program exited with code 0.');
      return this.buildSnapshot();
    }

    this.currentStepIndex = nextIndex;
    this.state = 'paused';
    const nextStep = this.steps[this.currentStepIndex];
    if (nextStep) {
      this.fireLogpointsAtStep(nextStep);
    }
    return this.buildSnapshot();
  }

  async syncBreakpoints(
    _sessionId: string | null,
    filePath: string,
    breakpoints: readonly BreakpointSpec[],
  ): Promise<readonly BreakpointSpec[]> {
    const verified = breakpoints.map((bp, idx) => ({
      ...bp,
      verified: true,
      adapterId: bp.adapterId ?? idx + 1,
    }));
    this.breakpointsByFile.set(filePath, verified);
    return verified;
  }

  async getScopes(_sessionId: string, frameId: number): Promise<readonly DebugScope[]> {
    if (this.state !== 'paused') {
      return [];
    }
    const baseRef = frameId === 1002 ? 110 : 100;
    return [
      {
        name: 'Locals',
        variablesReference: baseRef + 1,
        expensive: false,
        presentationHint: 'locals',
      },
      {
        name: 'Closure',
        variablesReference: 102,
        expensive: false,
      },
      {
        name: 'Globals',
        variablesReference: 103,
        expensive: true,
      },
    ];
  }

  async getVariables(
    _sessionId: string,
    variablesReference: number,
  ): Promise<readonly DebugVariable[]> {
    if (this.state !== 'paused') {
      return [];
    }
    if (variablesReference === 101) {
      const step = this.steps[this.currentStepIndex];
      return (step?.locals ?? []).map((entry) => this.toDebugVariable(entry));
    }
    if (variablesReference === 111) {
      const callerStep = this.steps[2];
      return (callerStep?.locals ?? []).map((entry) => this.toDebugVariable(entry));
    }
    if (variablesReference === 102) {
      return this.closureVars.map((entry) => this.toDebugVariable(entry));
    }
    if (variablesReference === 103) {
      return this.globalVars.map((entry) => this.toDebugVariable(entry));
    }
    const children = this.childVars.get(variablesReference);
    if (children) {
      return children.map((entry) => this.toDebugVariable(entry));
    }
    return [];
  }

  async setVariable(
    _sessionId: string,
    variablesReference: number,
    name: string,
    value: string,
  ): Promise<DebugVariable> {
    const trimmed = value.trim();
    const vars = await this.getVariables(this.activeSessionId ?? '', variablesReference);
    const target = vars.find((v) => v.name === name);
    const key = target?.evaluateName ?? name;
    this.previousValues.set(key, target?.value ?? '');
    this.overrides.set(key, trimmed);
    this.overrides.set(name, trimmed);

    const children = this.childVars.get(variablesReference);
    if (children) {
      for (const child of children) {
        if (child.name === name) {
          child.value = trimmed;
        }
      }
      if (variablesReference === 201) {
        const userSummary = children.map((c) => `${c.name}: ${c.value}`).join(', ');
        this.overrides.set('user', `{ ${userSummary} }`);
      }
    }

    this.pushConsole('console', `Set ${key} = ${trimmed}`);
    return {
      name,
      value: trimmed,
      varType: target?.varType ?? this.inferType(trimmed),
      variablesReference: target?.variablesReference ?? 0,
      evaluateName: key,
      changed: true,
      pinned: target?.pinned ?? false,
    };
  }

  async evaluate(_sessionId: string, expression: string): Promise<WatchEvaluationResult> {
    const expr = expression.trim();
    if (!expr) {
      return {
        expression: expr,
        result: '',
        varType: null,
        variablesReference: 0,
        isError: true,
        errorMessage: 'Expression cannot be empty.',
      };
    }

    const direct = this.lookupVariableValue(expr);
    if (direct) {
      return {
        expression: expr,
        result: direct.value,
        varType: direct.varType,
        variablesReference: direct.variablesReference,
        isError: false,
        errorMessage: null,
      };
    }

    const cmpMatch = /^(.+?)\s*(===|!==|==|!=|>=|<=|>|<)\s*(.+)$/.exec(expr);
    if (cmpMatch) {
      const leftVal = this.resolveScalarValue(cmpMatch[1]?.trim() ?? '');
      const op = cmpMatch[2] ?? '===';
      const rightVal = this.resolveScalarValue(cmpMatch[3]?.trim() ?? '');
      if (leftVal !== null && rightVal !== null) {
        return {
          expression: expr,
          result: String(this.compareScalars(leftVal, op, rightVal)),
          varType: 'boolean',
          variablesReference: 0,
          isError: false,
          errorMessage: null,
        };
      }
    }

    const mathMatch =
      /^([A-Za-z_][\w.[\]]*|-?\d+(?:\.\d+)?)\s*([+\-*/%])\s*([A-Za-z_][\w.[\]]*|-?\d+(?:\.\d+)?)$/.exec(
        expr,
      );
    if (mathMatch) {
      const left = this.resolveScalarValue(mathMatch[1] ?? '');
      const op = mathMatch[2] ?? '+';
      const right = this.resolveScalarValue(mathMatch[3] ?? '');
      if (typeof left === 'number' && typeof right === 'number') {
        let value = 0;
        switch (op) {
          case '+':
            value = left + right;
            break;
          case '-':
            value = left - right;
            break;
          case '*':
            value = left * right;
            break;
          case '/':
            value = right === 0 ? Number.NaN : left / right;
            break;
          case '%':
            value = right === 0 ? Number.NaN : left % right;
            break;
        }
        const rounded = Math.round(value * 10_000) / 10_000;
        return {
          expression: expr,
          result: String(rounded),
          varType: 'number',
          variablesReference: 0,
          isError: false,
          errorMessage: null,
        };
      }
    }

    return {
      expression: expr,
      result: '',
      varType: null,
      variablesReference: 0,
      isError: true,
      errorMessage: `ReferenceError: "${expr}" is not available in the active frame`,
    };
  }

  async getInlineValues(
    _sessionId: string,
    filePath: string,
    activeLine: number,
  ): Promise<readonly InlineDebugValue[]> {
    if (this.state !== 'paused') {
      return [];
    }
    const step = this.steps[this.currentStepIndex];
    if (!step) {
      return [];
    }
    return step.locals
      .filter((entry) => entry.line <= activeLine)
      .map((entry) => {
        const value =
          this.overrides.get(entry.evaluateName) ?? this.overrides.get(entry.name) ?? entry.value;
        const prev = this.previousValues.get(entry.evaluateName);
        return {
          filePath,
          line: entry.line,
          name: entry.name,
          value,
          varType: entry.varType,
          changed: prev !== undefined && prev !== value,
        };
      });
  }

  async drainConsoleEntries(): Promise<readonly DebugConsoleEntry[]> {
    if (this.pendingConsole.length === 0) {
      return [];
    }
    return this.pendingConsole.splice(0, this.pendingConsole.length);
  }

  async listAdapterRegistry(): Promise<readonly DebugAdapterRegistryStatus[]> {
    return FAKE_ADAPTER_REGISTRY;
  }

  async listSessions(): Promise<readonly DebugSessionSnapshot[]> {
    return this.activeSessionId ? [this.buildSnapshot()] : [];
  }

  async getSessionSnapshot(): Promise<DebugSessionSnapshot> {
    return this.buildSnapshot();
  }

  async setExceptionBreakpoints(_sessionId: string, filters: readonly string[]): Promise<void> {
    const enabledSet = new Set(filters);
    for (let i = 0; i < this.exceptionFilters.length; i += 1) {
      const item = this.exceptionFilters[i];
      if (item) {
        this.exceptionFilters[i] = { ...item, enabled: enabledSet.has(item.filter) };
      }
    }
  }

  private buildSnapshot(): DebugSessionSnapshot {
    const step = this.steps[this.currentStepIndex];
    const isPaused = this.state === 'paused' && step !== undefined;
    const frames = isPaused ? this.buildStackFrames(step) : [];
    const activeFrameId = frames[0]?.id ?? null;
    const scopes: DebugScope[] = isPaused
      ? [
          { name: 'Locals', variablesReference: 101, expensive: false, presentationHint: 'locals' },
          { name: 'Closure', variablesReference: 102, expensive: false },
          { name: 'Globals', variablesReference: 103, expensive: true },
        ]
      : [];
    const inlineValues: InlineDebugValue[] = isPaused
      ? step.locals
          .filter((entry) => entry.line <= step.line)
          .map((entry) => {
            const value =
              this.overrides.get(entry.evaluateName) ??
              this.overrides.get(entry.name) ??
              entry.value;
            const prev = this.previousValues.get(entry.evaluateName);
            return {
              filePath: this.programPath,
              line: entry.line,
              name: entry.name,
              value,
              varType: entry.varType,
              changed: prev !== undefined && prev !== value,
            };
          })
      : [];

    const allBreakpoints: BreakpointSpec[] = [];
    for (const list of this.breakpointsByFile.values()) {
      allBreakpoints.push(...list);
    }

    const threads: DebugThread[] =
      this.state === 'idle' || this.state === 'terminated'
        ? []
        : [
            { id: 1, name: 'Main Thread', state: isPaused ? 'stopped' : 'running' },
            { id: 2, name: 'Async Worker #2', state: 'running' },
          ];

    return {
      sessionId: this.activeSessionId ?? 'dap-session-0',
      parentSessionId: null,
      childSessionIds: [],
      name: this.activeConfig?.name ?? 'Mock DAP Session',
      adapterKind: this.resolveAdapterKind(this.activeConfig?.type ?? 'mock'),
      state: this.state,
      activeThreadId: threads[0]?.id ?? null,
      activeFrameId,
      stopReason: this.stopReason,
      activeFile: isPaused ? this.programPath : null,
      activeLine: isPaused ? step.line : null,
      threads,
      stackFrames: frames,
      scopes,
      breakpoints: allBreakpoints,
      breakpointsMuted: false,
      exceptionFilters: this.exceptionFilters,
      inlineValues,
      capabilities: {
        ...EMPTY_DAP_CAPABILITIES,
        supportsConfigurationDoneRequest: true,
        supportsConditionalBreakpoints: true,
        supportsHitConditionalBreakpoints: true,
        supportsEvaluateForHovers: true,
        supportsSetVariable: true,
        supportsLogPoints: true,
        supportsTerminateRequest: true,
        supportsRestartRequest: true,
        supportsExceptionOptions: true,
        supportsDisassembleRequest: true,
        supportsReadMemoryRequest: true,
        supportsWriteMemoryRequest: true,
        exceptionBreakpointFilters: this.exceptionFilters,
      },
    };
  }

  private buildStackFrames(step: TraceStep): DebugStackFrame[] {
    const frames: DebugStackFrame[] = [
      {
        id: 1001,
        name: step.functionName,
        filePath: this.programPath,
        sourceName: formatDebugFileName(this.programPath),
        line: step.line,
        column: 3,
        isLibrary: false,
        isAsyncBoundary: false,
        presentationHint: 'normal',
      },
    ];
    if (step.depth > 0 && step.callerLine !== null) {
      frames.push({
        id: 1002,
        name: 'calculateTotal',
        filePath: this.programPath,
        sourceName: formatDebugFileName(this.programPath),
        line: step.callerLine,
        column: 22,
        isLibrary: false,
        isAsyncBoundary: false,
        presentationHint: 'normal',
      });
    }
    frames.push(
      {
        id: 1003,
        name: 'await processCheckout',
        filePath: null,
        sourceName: 'async',
        line: 0,
        column: 0,
        isLibrary: false,
        isAsyncBoundary: true,
        presentationHint: 'label',
      },
      {
        id: 1004,
        name: 'processTicksAndRejections',
        filePath: 'node:internal/process/task_queues',
        sourceName: 'task_queues',
        line: 95,
        column: 5,
        isLibrary: true,
        isAsyncBoundary: false,
        presentationHint: 'subtle',
      },
    );
    return frames;
  }

  private scanForBreakpoint(startIndex: number): number | null {
    const fileBreakpoints = this.breakpointsByFile.get(this.programPath) ?? [];
    for (let i = startIndex; i < this.steps.length; i += 1) {
      const step = this.steps[i];
      if (!step) {
        continue;
      }
      const matching = fileBreakpoints.filter((bp) => bp.enabled && bp.line === step.line);
      if (matching.length === 0) {
        continue;
      }

      const prevIndex = this.currentStepIndex;
      this.currentStepIndex = i;
      let shouldStop = false;

      for (const bp of matching) {
        const updatedHitCount = bp.hitCount + 1;
        this.bumpBreakpointHitCount(bp.filePath, bp.id, updatedHitCount);

        if (!matchesHitConditionExpression(updatedHitCount, bp.hitCondition)) {
          continue;
        }
        if (bp.condition && bp.condition.trim().length > 0) {
          if (!this.evaluateConditionSync(bp.condition)) {
            continue;
          }
        }
        const kind = resolveBreakpointKind(bp);
        if (kind === 'logpoint' && bp.logMessage) {
          const message = interpolateLogpointMessage(
            bp.logMessage,
            (expr) => this.lookupVariableValue(expr)?.value ?? null,
          );
          this.pushConsole('logpoint', `[Logpoint] ${message}`, bp.filePath, bp.line);
          continue;
        }
        shouldStop = true;
      }

      if (shouldStop) {
        return i;
      }
      this.currentStepIndex = prevIndex;
    }
    return null;
  }

  private fireLogpointsAtStep(step: TraceStep): void {
    const fileBreakpoints = this.breakpointsByFile.get(this.programPath) ?? [];
    for (const bp of fileBreakpoints) {
      if (!bp.enabled || bp.line !== step.line) {
        continue;
      }
      if (resolveBreakpointKind(bp) === 'logpoint' && bp.logMessage) {
        const message = interpolateLogpointMessage(
          bp.logMessage,
          (expr) => this.lookupVariableValue(expr)?.value ?? null,
        );
        this.pushConsole('logpoint', `[Logpoint] ${message}`, bp.filePath, bp.line);
      }
    }
  }

  private bumpBreakpointHitCount(filePath: string, bpId: string, hitCount: number): void {
    const list = this.breakpointsByFile.get(filePath);
    if (!list) {
      return;
    }
    const updated = list.map((item) => (item.id === bpId ? { ...item, hitCount } : item));
    this.breakpointsByFile.set(filePath, updated);
  }

  private evaluateConditionSync(condition: string): boolean {
    const trimmed = condition.trim();
    const cmpMatch = /^(.+?)\s*(===|!==|==|!=|>=|<=|>|<)\s*(.+)$/.exec(trimmed);
    if (!cmpMatch) {
      const val = this.resolveScalarValue(trimmed);
      return Boolean(val);
    }
    const left = this.resolveScalarValue(cmpMatch[1]?.trim() ?? '');
    const op = cmpMatch[2] ?? '===';
    const right = this.resolveScalarValue(cmpMatch[3]?.trim() ?? '');
    if (left === null || right === null) {
      return false;
    }
    return this.compareScalars(left, op, right);
  }

  private compareScalars(
    left: string | number | boolean,
    op: string,
    right: string | number | boolean,
  ): boolean {
    switch (op) {
      case '===':
      case '==':
        return left === right;
      case '!==':
      case '!=':
        return left !== right;
      case '>':
        return Number(left) > Number(right);
      case '>=':
        return Number(left) >= Number(right);
      case '<':
        return Number(left) < Number(right);
      case '<=':
        return Number(left) <= Number(right);
      default:
        return false;
    }
  }

  private resolveScalarValue(expr: string): string | number | boolean | null {
    const variable = this.lookupVariableValue(expr);
    if (variable) {
      return parseComparableLiteral(variable.value);
    }
    if (
      expr === 'true' ||
      expr === 'false' ||
      /^-?\d+(?:\.\d+)?$/.test(expr) ||
      (expr.startsWith('"') && expr.endsWith('"')) ||
      (expr.startsWith("'") && expr.endsWith("'"))
    ) {
      return parseComparableLiteral(expr);
    }
    return null;
  }

  private lookupVariableValue(expr: string): TraceVarEntry | null {
    const step = this.steps[this.currentStepIndex];
    const allPools: TraceVarEntry[] = [
      ...(step?.locals ?? []),
      ...this.closureVars,
      ...this.globalVars,
    ];
    for (const children of this.childVars.values()) {
      allPools.push(...children);
    }

    const found = allPools.find((entry) => entry.evaluateName === expr || entry.name === expr);
    if (!found) {
      return null;
    }
    const overridden = this.overrides.get(found.evaluateName) ?? this.overrides.get(found.name);
    return overridden !== undefined ? { ...found, value: overridden } : found;
  }

  private snapshotPreviousValues(): void {
    const step = this.steps[this.currentStepIndex];
    if (!step) {
      return;
    }
    for (const entry of step.locals) {
      const value =
        this.overrides.get(entry.evaluateName) ?? this.overrides.get(entry.name) ?? entry.value;
      this.previousValues.set(entry.evaluateName, value);
    }
  }

  private toDebugVariable(entry: TraceVarEntry): DebugVariable {
    const value =
      this.overrides.get(entry.evaluateName) ?? this.overrides.get(entry.name) ?? entry.value;
    const prev = this.previousValues.get(entry.evaluateName);
    return {
      name: entry.name,
      value,
      varType: entry.varType,
      variablesReference: entry.variablesReference,
      evaluateName: entry.evaluateName,
      changed: prev !== undefined && prev !== value,
      pinned: false,
    };
  }

  private inferType(value: string): string {
    if (value === 'true' || value === 'false') {
      return 'boolean';
    }
    if (/^-?\d+(?:\.\d+)?$/.test(value)) {
      return 'number';
    }
    if (
      (value.startsWith('"') && value.endsWith('"')) ||
      (value.startsWith("'") && value.endsWith("'"))
    ) {
      return 'string';
    }
    if (value.startsWith('[')) {
      return 'Array';
    }
    if (value.startsWith('{')) {
      return 'Object';
    }
    return 'unknown';
  }

  private resolveAdapterKind(launchType: string): DebugAdapterKind {
    switch (launchType.trim().toLowerCase()) {
      case 'node':
      case 'pwa-node':
      case 'vitest':
      case 'deno':
      case 'bun':
        return 'node';
      case 'chrome':
      case 'pwa-chrome':
      case 'msedge':
      case 'pwa-msedge':
      case 'browser':
        return 'browser';
      case 'python':
      case 'debugpy':
        return 'python';
      case 'lldb':
      case 'codelldb':
        return 'codeLldb';
      case 'lldb-dap':
        return 'lldbDap';
      case 'gdb':
        return 'gdb';
      case 'go':
      case 'delve':
      case 'dlv':
        return 'go';
      case 'java':
      case 'java-debug':
        return 'java';
      default:
        return 'mock';
    }
  }

  private pushConsole(
    kind: DebugConsoleEntry['kind'],
    text: string,
    source?: string | null,
    line?: number | null,
  ): void {
    this.consoleCounter += 1;
    this.pendingConsole.push({
      id: `console-fake-${this.consoleCounter}`,
      timestamp: nowTimeString(),
      kind,
      text,
      source: source ?? null,
      line: line ?? null,
    });
  }
}
