import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  BreakpointGroup,
  BreakpointGroupSummary,
  BreakpointSpec,
  BreakpointUpdate,
  DebugAdapterKind,
  DebugConsoleEntry,
  DebugControlAction,
  DebugEvaluateContext,
  DebugEvent,
  DebugScope,
  DebugSessionSnapshot,
  DebugSessionState,
  DebugStackFrame,
  DebugThread,
  DebugVariable,
  DebugWatchItem,
  DetectedDebugAdapter,
  ExceptionBreakpointFilter,
  InlineDebugValue,
  LaunchConfiguration,
  LoadedLaunchConfig,
  WatchEvaluationResult,
  WorkspaceLaunchConfigs,
  resolveBreakpointKind,
} from './debug.models';

export interface DebugBackendApi {
  readonly isBrowserFake?: boolean;
  detectAdapters(workspaceRoot?: string): Promise<readonly DetectedDebugAdapter[]>;
  loadLaunchConfigs(workspaceRoot?: string): Promise<WorkspaceLaunchConfigs>;
  startSession(
    config: LaunchConfiguration,
    breakpoints: readonly BreakpointSpec[],
    workspaceRoot?: string,
    onEvent?: (event: DebugEvent) => void,
  ): Promise<DebugSessionSnapshot>;
  controlSession(
    sessionId: string,
    action: DebugControlAction,
    threadId?: number,
  ): Promise<DebugSessionSnapshot>;
  syncBreakpoints(
    sessionId: string | null,
    filePath: string,
    breakpoints: readonly BreakpointSpec[],
  ): Promise<readonly BreakpointSpec[]>;
  getScopes(sessionId: string, frameId: number): Promise<readonly DebugScope[]>;
  getVariables(sessionId: string, variablesReference: number): Promise<readonly DebugVariable[]>;
  setVariable(
    sessionId: string,
    variablesReference: number,
    name: string,
    value: string,
  ): Promise<DebugVariable>;
  evaluate(
    sessionId: string,
    expression: string,
    frameId?: number,
    context?: DebugEvaluateContext,
  ): Promise<WatchEvaluationResult>;
  getInlineValues(
    sessionId: string,
    filePath: string,
    activeLine: number,
  ): Promise<readonly InlineDebugValue[]>;
  drainConsoleEntries?(sessionId: string): Promise<readonly DebugConsoleEntry[]>;
  disassemble?(
    sessionId: string,
    memoryReference: string,
    instructionCount?: number,
  ): Promise<readonly Record<string, unknown>[]>;
  readMemory?(
    sessionId: string,
    memoryReference: string,
    count?: number,
  ): Promise<Record<string, unknown>>;
  writeMemory?(
    sessionId: string,
    memoryReference: string,
    bytes: readonly number[],
  ): Promise<number>;
  loadedSources?(sessionId: string): Promise<readonly Record<string, unknown>[]>;
}

export const DEBUG_BACKEND_API = new InjectionToken<DebugBackendApi>('DC_DEBUG_BACKEND_API');

export interface DebugScopeView {
  readonly scope: DebugScope;
  readonly variables: readonly DebugVariable[];
}

export interface BreakpointGroupView {
  readonly name: string;
  readonly isUngrouped: boolean;
  readonly enabled: boolean;
  readonly description: string | null;
  readonly activeCount: number;
  readonly breakpoints: readonly BreakpointSpec[];
}

export const DEFAULT_DEBUG_PROGRAM = '/workspace/src/checkout.ts';

export function formatDebugAdapterLabel(kind: DebugAdapterKind): string {
  switch (kind) {
    case 'node':
      return 'Node.js / TS';
    case 'browser':
      return 'Chrome / Browser';
    case 'codeLldb':
      return 'CodeLLDB (Rust)';
    case 'lldbDap':
      return 'LLDB-DAP (Rust)';
    case 'gdb':
      return 'GDB DAP';
    case 'mock':
      return 'Mock DAP';
  }
}

export function formatDebugFileName(filePath: string): string {
  const normalized = filePath.replace(/\\/g, '/');
  const idx = normalized.lastIndexOf('/');
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

export function formatVariableDisplayValue(variable: DebugVariable, format: 'dec' | 'hex'): string {
  if (format === 'hex' && /^-?\d+$/.test(variable.value.trim())) {
    const parsed = Number.parseInt(variable.value.trim(), 10);
    if (Number.isSafeInteger(parsed)) {
      const sign = parsed < 0 ? '-' : '';
      return `${sign}0x${Math.abs(parsed).toString(16)}`;
    }
  }
  return variable.value;
}

export function matchesHitConditionExpression(
  hitCount: number,
  condition?: string | null,
): boolean {
  const trimmed = condition?.trim() ?? '';
  if (!trimmed) {
    return true;
  }
  const match = /^(>=|<=|==|!=|>|<|%)?\s*(\d+)$/.exec(trimmed);
  if (!match) {
    return true;
  }
  const op = match[1] ?? '>=';
  const target = Number.parseInt(match[2] ?? '1', 10);
  if (target <= 0 && op === '%') {
    return false;
  }
  switch (op) {
    case '==':
      return hitCount === target;
    case '!=':
      return hitCount !== target;
    case '>':
      return hitCount > target;
    case '>=':
      return hitCount >= target;
    case '<':
      return hitCount < target;
    case '<=':
      return hitCount <= target;
    case '%':
      return hitCount % target === 0;
    default:
      return hitCount >= target;
  }
}

export function interpolateLogpointMessage(
  template: string,
  lookup: (expr: string) => string | null,
): string {
  return template.replace(/\{([^{}]+)\}/g, (_full, rawExpr: string) => {
    const expr = rawExpr.trim();
    const resolved = lookup(expr);
    return resolved ?? `<unresolved:${expr}>`;
  });
}

interface TraceVarEntry {
  name: string;
  value: string;
  varType: string;
  variablesReference: number;
  evaluateName: string;
  line: number;
}

interface TraceStep {
  readonly line: number;
  readonly depth: number;
  readonly functionName: string;
  readonly callerLine: number | null;
  readonly locals: readonly TraceVarEntry[];
}

function nowTimeString(): string {
  const d = new Date();
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  const ss = String(d.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

function stripQuotes(raw: string): string {
  const t = raw.trim();
  if ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'"))) {
    return t.slice(1, -1);
  }
  return t;
}

function parseComparableLiteral(raw: string): string | number | boolean {
  const trimmed = raw.trim();
  if (trimmed === 'true') {
    return true;
  }
  if (trimmed === 'false') {
    return false;
  }
  if (/^-?\d+(?:\.\d+)?$/.test(trimmed)) {
    return Number(trimmed);
  }
  return stripQuotes(trimmed);
}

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
  private readonly childVars = new Map<number, TraceVarEntry[]>();
  private readonly closureVars: TraceVarEntry[];
  private readonly globalVars: TraceVarEntry[];
  private readonly previousValues = new Map<string, string>();
  private readonly overrides = new Map<string, string>();
  private readonly breakpointsByFile = new Map<string, BreakpointSpec[]>();
  private readonly pendingConsole: DebugConsoleEntry[] = [];
  private readonly exceptionFilters: ExceptionBreakpointFilter[] = [
    {
      filter: 'uncaught',
      label: 'Uncaught Exceptions',
      description: 'Break when an unhandled exception is thrown',
      defaultEnabled: true,
      enabled: true,
      supportsCondition: false,
      condition: null,
    },
    {
      filter: 'all',
      label: 'All Exceptions',
      description: 'Break on all thrown exceptions, including caught ones',
      defaultEnabled: false,
      enabled: false,
      supportsCondition: false,
      condition: null,
    },
  ];

  constructor() {
    const userVar: TraceVarEntry = {
      name: 'user',
      value: '{ id: 42, name: "Ada", role: "admin" }',
      varType: 'User',
      variablesReference: 201,
      evaluateName: 'user',
      line: 6,
    };
    const itemsVar: TraceVarEntry = {
      name: 'items',
      value: '[10, 20, 30]',
      varType: 'Array(3)',
      variablesReference: 202,
      evaluateName: 'items',
      line: 6,
    };
    const num = (name: string, value: string, line: number): TraceVarEntry => ({
      name,
      value,
      varType: 'number',
      variablesReference: 0,
      evaluateName: name,
      line,
    });

    this.steps = [
      {
        line: 7,
        depth: 0,
        functionName: 'calculateTotal',
        callerLine: null,
        locals: [num('subtotal', '0', 7), userVar, itemsVar],
      },
      {
        line: 8,
        depth: 0,
        functionName: 'calculateTotal',
        callerLine: null,
        locals: [num('subtotal', '60', 8), userVar, itemsVar],
      },
      {
        line: 9,
        depth: 0,
        functionName: 'calculateTotal',
        callerLine: null,
        locals: [num('subtotal', '60', 8), userVar, itemsVar],
      },
      {
        line: 2,
        depth: 1,
        functionName: 'applyDiscount',
        callerLine: 9,
        locals: [num('amount', '60', 1), num('rate', '0.1', 1), num('saved', '6', 2)],
      },
      {
        line: 3,
        depth: 1,
        functionName: 'applyDiscount',
        callerLine: 9,
        locals: [num('amount', '60', 1), num('rate', '0.1', 1), num('saved', '6', 2)],
      },
      {
        line: 10,
        depth: 0,
        functionName: 'calculateTotal',
        callerLine: null,
        locals: [num('subtotal', '60', 8), num('discounted', '54', 9), userVar, itemsVar],
      },
      {
        line: 11,
        depth: 0,
        functionName: 'calculateTotal',
        callerLine: null,
        locals: [
          num('subtotal', '60', 8),
          num('discounted', '54', 9),
          num('tax', '10.8', 10),
          userVar,
          itemsVar,
        ],
      },
      {
        line: 12,
        depth: 0,
        functionName: 'calculateTotal',
        callerLine: null,
        locals: [
          num('subtotal', '60', 8),
          num('discounted', '54', 9),
          num('tax', '10.8', 10),
          num('total', '64.8', 11),
          userVar,
          itemsVar,
        ],
      },
    ];

    this.childVars.set(201, [
      {
        name: 'id',
        value: '42',
        varType: 'number',
        variablesReference: 0,
        evaluateName: 'user.id',
        line: 6,
      },
      {
        name: 'name',
        value: '"Ada"',
        varType: 'string',
        variablesReference: 0,
        evaluateName: 'user.name',
        line: 6,
      },
      {
        name: 'role',
        value: '"admin"',
        varType: 'string',
        variablesReference: 0,
        evaluateName: 'user.role',
        line: 6,
      },
    ]);

    this.childVars.set(202, [
      {
        name: '0',
        value: '10',
        varType: 'number',
        variablesReference: 0,
        evaluateName: 'items[0]',
        line: 6,
      },
      {
        name: '1',
        value: '20',
        varType: 'number',
        variablesReference: 0,
        evaluateName: 'items[1]',
        line: 6,
      },
      {
        name: '2',
        value: '30',
        varType: 'number',
        variablesReference: 0,
        evaluateName: 'items[2]',
        line: 6,
      },
      {
        name: 'length',
        value: '3',
        varType: 'number',
        variablesReference: 0,
        evaluateName: 'items.length',
        line: 6,
      },
    ]);

    this.closureVars = [
      {
        name: 'currency',
        value: '"EUR"',
        varType: 'string',
        variablesReference: 0,
        evaluateName: 'currency',
        line: 1,
      },
      {
        name: 'taxRate',
        value: '0.2',
        varType: 'number',
        variablesReference: 0,
        evaluateName: 'taxRate',
        line: 1,
      },
    ];

    this.globalVars = [
      {
        name: 'NODE_ENV',
        value: '"development"',
        varType: 'string',
        variablesReference: 0,
        evaluateName: 'NODE_ENV',
        line: 1,
      },
      {
        name: 'DEBUG_PROTOCOL',
        value: '"DAP 1.60"',
        varType: 'string',
        variablesReference: 0,
        evaluateName: 'DEBUG_PROTOCOL',
        line: 1,
      },
    ];
  }

  async detectAdapters(): Promise<readonly DetectedDebugAdapter[]> {
    return [
      {
        kind: 'node',
        name: 'Node.js / TypeScript (js-debug)',
        command: 'node',
        args: ['--inspect-brk=0'],
        source: 'workspaceNodeModules',
        available: true,
        description: 'JavaScript, TypeScript, and Vitest debugger with source maps',
      },
      {
        kind: 'browser',
        name: 'Chrome / Edge (pwa-chrome)',
        command: 'js-debug-adapter',
        args: ['--browser'],
        source: 'vsCodeExtension',
        available: true,
        description: 'Frontend Angular / WebView debugging over CDP',
      },
      {
        kind: 'codeLldb',
        name: 'CodeLLDB (Rust / Native)',
        command: 'codelldb',
        args: ['--port', '0'],
        source: 'vsCodeExtension',
        available: true,
        description: 'Rust Cargo binary and #[test] native debugger',
      },
      {
        kind: 'mock',
        name: 'Mock DAP Adapter (Simulated)',
        command: 'builtin:mock-dap',
        args: [],
        source: 'builtin',
        available: true,
        description: 'Deterministic in-memory DAP session for previews and tests',
      },
    ];
  }

  async loadLaunchConfigs(workspaceRoot = '/workspace'): Promise<WorkspaceLaunchConfigs> {
    const entries: LoadedLaunchConfig[] = [
      {
        config: {
          name: 'Debug Checkout Service (Node/TS)',
          type: 'pwa-node',
          request: 'launch',
          program: DEFAULT_DEBUG_PROGRAM,
          cwd: workspaceRoot,
          sourceMaps: true,
          stopOnEntry: false,
          console: 'internalConsole',
        },
        source: 'devCommander',
        sourcePath: `${workspaceRoot}/.dev-commander/launch.json`,
      },
      {
        config: {
          name: 'VS Code: Debug Current TS File',
          type: 'node',
          request: 'launch',
          program: DEFAULT_DEBUG_PROGRAM,
          cwd: workspaceRoot,
          sourceMaps: true,
          stopOnEntry: true,
        },
        source: 'vsCode',
        sourcePath: `${workspaceRoot}/.vscode/launch.json`,
      },
      {
        config: {
          name: 'VS Code: Attach to Node (:9229)',
          type: 'pwa-node',
          request: 'attach',
          host: '127.0.0.1',
          port: 9229,
          program: DEFAULT_DEBUG_PROGRAM,
        },
        source: 'vsCode',
        sourcePath: `${workspaceRoot}/.vscode/launch.json`,
      },
      {
        config: {
          name: 'Debug IDE Frontend (Chrome)',
          type: 'pwa-chrome',
          request: 'launch',
          port: 1460,
          program: `${workspaceRoot}/apps/ide/src/main.ts`,
        },
        source: 'preset',
        sourcePath: null,
      },
      {
        config: {
          name: 'Debug Cargo Tests (CodeLLDB)',
          type: 'codelldb',
          request: 'launch',
          program: `${workspaceRoot}/crates/dc-debug/src/client.rs`,
          cargo: {
            args: ['test', '--no-run', '-p', 'dc-debug'],
            package: 'dc-debug',
          },
        },
        source: 'preset',
        sourcePath: null,
      },
    ];

    return {
      entries,
      compounds: [
        {
          name: 'Fullstack: IDE + Rust Backend',
          configurations: ['Debug IDE Frontend (Chrome)', 'Debug Cargo Tests (CodeLLDB)'],
          stopAll: true,
        },
      ],
      devCommanderPath: `${workspaceRoot}/.dev-commander/launch.json`,
      vscodePath: `${workspaceRoot}/.vscode/launch.json`,
    };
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
      // Caller frame (`calculateTotal`) locals while stopped inside `applyDiscount`.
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

    // Comparison expressions: e.g. `user.id === 42`, `subtotal > 50`
    const cmpMatch = /^(.+?)\s*(===|!==|==|!=|>=|<=|>|<)\s*(.+)$/.exec(expr);
    if (cmpMatch) {
      const leftExpr = cmpMatch[1]?.trim() ?? '';
      const op = cmpMatch[2] ?? '===';
      const rightExpr = cmpMatch[3]?.trim() ?? '';
      const leftVal = this.resolveScalarValue(leftExpr);
      const rightVal = this.resolveScalarValue(rightExpr);
      if (leftVal !== null && rightVal !== null) {
        let passed = false;
        switch (op) {
          case '===':
          case '==':
            passed = leftVal === rightVal;
            break;
          case '!==':
          case '!=':
            passed = leftVal !== rightVal;
            break;
          case '>':
            passed = Number(leftVal) > Number(rightVal);
            break;
          case '>=':
            passed = Number(leftVal) >= Number(rightVal);
            break;
          case '<':
            passed = Number(leftVal) < Number(rightVal);
            break;
          case '<=':
            passed = Number(leftVal) <= Number(rightVal);
            break;
        }
        return {
          expression: expr,
          result: String(passed),
          varType: 'boolean',
          variablesReference: 0,
          isError: false,
          errorMessage: null,
        };
      }
    }

    // Binary arithmetic expressions: e.g. `discounted + tax`, `subtotal * 0.1`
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
        return 'node';
      case 'chrome':
      case 'pwa-chrome':
      case 'browser':
        return 'browser';
      case 'lldb':
      case 'codelldb':
        return 'codeLldb';
      case 'lldb-dap':
        return 'lldbDap';
      case 'gdb':
        return 'gdb';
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

const DEFAULT_BREAKPOINT_GROUPS: readonly BreakpointGroup[] = [
  {
    name: 'Checkout Flow',
    enabled: true,
    description: 'Core pricing, discount, and total calculations',
  },
  {
    name: 'Diagnostics & Logpoints',
    enabled: true,
    description: 'Non-stopping logpoints for tracing runtime inputs',
  },
];

const DEFAULT_BREAKPOINTS: readonly BreakpointSpec[] = [
  {
    id: 'bp-1',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 9,
    column: 3,
    condition: 'user.id === 42',
    hitCondition: null,
    logMessage: null,
    enabled: true,
    group: 'Checkout Flow',
    verified: true,
    message: null,
    adapterId: 1,
    hitCount: 0,
  },
  {
    id: 'bp-2',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 2,
    column: 3,
    condition: null,
    hitCondition: '>= 1',
    logMessage: null,
    enabled: true,
    group: 'Checkout Flow',
    verified: true,
    message: null,
    adapterId: 2,
    hitCount: 0,
  },
  {
    id: 'bp-3',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 10,
    column: 3,
    condition: null,
    hitCondition: null,
    logMessage: 'Discounted subtotal={discounted} for {user.name}',
    enabled: true,
    group: 'Diagnostics & Logpoints',
    verified: true,
    message: null,
    adapterId: 3,
    hitCount: 0,
  },
  {
    id: 'bp-4',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 12,
    column: 3,
    condition: null,
    hitCondition: null,
    logMessage: null,
    enabled: true,
    group: null,
    verified: true,
    message: null,
    adapterId: 4,
    hitCount: 0,
  },
];

@Injectable({ providedIn: 'root' })
export class DebugService {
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
  readonly launchConfigs = signal<readonly LoadedLaunchConfig[]>([]);
  readonly selectedConfigName = signal<string>('');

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
  readonly exceptionFilters = signal<readonly ExceptionBreakpointFilter[]>([
    {
      filter: 'uncaught',
      label: 'Uncaught Exceptions',
      description: 'Break when an unhandled exception is thrown',
      defaultEnabled: true,
      enabled: true,
      supportsCondition: false,
      condition: null,
    },
    {
      filter: 'all',
      label: 'All Exceptions',
      description: 'Break on all thrown exceptions, including caught ones',
      defaultEnabled: false,
      enabled: false,
      supportsCondition: false,
      condition: null,
    },
  ]);

  readonly watches = signal<readonly DebugWatchItem[]>(
    this.api.isBrowserFake === true
      ? [
          { id: 'watch-1', expression: 'subtotal', evaluation: null },
          { id: 'watch-2', expression: 'user.name', evaluation: null },
          { id: 'watch-3', expression: 'discounted + tax', evaluation: null },
        ]
      : [],
  );

  readonly consoleEntries = signal<readonly DebugConsoleEntry[]>([
    {
      id: 'console-boot-1',
      timestamp: '00:00:00',
      kind: 'system',
      text: 'Debugger ready. Select a launch configuration and press Start (F5).',
      source: null,
      line: null,
    },
  ]);

  readonly restartOnSave = signal<boolean>(false);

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
    if (!this.hideLibraryFrames()) {
      return frames;
    }
    return frames.filter((frame) => !frame.isLibrary);
  });

  readonly filteredScopeViews = computed<readonly DebugScopeView[]>(() => {
    const query = this.variableSearchQuery().trim().toLowerCase();
    const varsMap = this.variablesByRef();
    const pinned = this.pinnedVarKeys();

    return this.scopes().map((scope) => {
      const rawVars = varsMap.get(scope.variablesReference) ?? [];
      const decorated = rawVars.map((v) => ({
        ...v,
        pinned: pinned.has(this.varPinKey(scope.variablesReference, v.name)),
      }));
      const filtered = query
        ? decorated.filter((v) => this.matchesVariableQuery(v, query, varsMap))
        : decorated;
      const sorted = [...filtered].sort((a, b) => Number(b.pinned) - Number(a.pinned));
      return { scope, variables: sorted };
    });
  });

  readonly breakpointGroupSummaries = computed<readonly BreakpointGroupSummary[]>(() => {
    const bps = this.breakpoints();
    const muted = this.breakpointsMuted();
    return this.breakpointGroups().map((group) => {
      const members = bps.filter((bp) => bp.group === group.name);
      const activeCount = muted || !group.enabled ? 0 : members.filter((bp) => bp.enabled).length;
      return {
        ...group,
        totalCount: members.length,
        activeCount,
      };
    });
  });

  readonly breakpointsByGroup = computed<readonly BreakpointGroupView[]>(() => {
    const bps = this.breakpoints();
    const muted = this.breakpointsMuted();
    const groups = this.breakpointGroups();
    const views: BreakpointGroupView[] = groups.map((group) => {
      const members = bps.filter((bp) => bp.group === group.name);
      const activeCount = muted || !group.enabled ? 0 : members.filter((bp) => bp.enabled).length;
      return {
        name: group.name,
        isUngrouped: false,
        enabled: group.enabled,
        description: group.description ?? null,
        activeCount,
        breakpoints: members,
      };
    });

    const knownNames = new Set(groups.map((g) => g.name));
    const ungrouped = bps.filter((bp) => !bp.group || !knownNames.has(bp.group));
    if (ungrouped.length > 0 || views.length === 0) {
      views.push({
        name: 'Ungrouped',
        isUngrouped: true,
        enabled: true,
        description: null,
        activeCount: muted ? 0 : ungrouped.filter((bp) => bp.enabled).length,
        breakpoints: ungrouped,
      });
    }
    return views;
  });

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

  resetWorkspace(): void {
    this.initialized = false;
    this.lastWorkspaceRoot = undefined;
    this.errorMessage.set(null);
    this.launchConfigs.set([]);
    this.selectedConfigName.set('');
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

  async initialize(workspaceRoot?: string): Promise<void> {
    const normalizedRoot = workspaceRoot?.trim() || undefined;
    if (this.initialized && normalizedRoot === this.lastWorkspaceRoot) {
      return;
    }
    const workspaceChanged = normalizedRoot !== this.lastWorkspaceRoot;
    if (workspaceChanged) {
      this.selectedConfigName.set('');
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
    this.lastWorkspaceRoot = normalizedRoot;
    if (!normalizedRoot && !this.usingBrowserFake()) {
      this.adapters.set([]);
      this.launchConfigs.set([]);
      this.initialized = false;
      return;
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const [detected, launchWorkspace] = await Promise.all([
        this.api.detectAdapters(normalizedRoot),
        this.api.loadLaunchConfigs(normalizedRoot),
      ]);
      if (this.lastWorkspaceRoot !== normalizedRoot) {
        return;
      }
      const isDesktop = this.isDesktopRuntime();
      const filteredAdapters = isDesktop
        ? detected.filter((adapter) => adapter.kind !== 'mock')
        : detected;
      const filteredEntries = isDesktop
        ? launchWorkspace.entries.filter(
            (entry) => entry.config.type.trim().toLowerCase() !== 'mock',
          )
        : launchWorkspace.entries;
      this.adapters.set(filteredAdapters);
      this.launchConfigs.set(filteredEntries);
      if (
        filteredEntries.length > 0 &&
        !filteredEntries.some((entry) => entry.config.name === this.selectedConfigName())
      ) {
        this.selectedConfigName.set(filteredEntries[0]?.config.name ?? '');
      }
      this.initialized = true;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to initialize debugger.');
    } finally {
      this.loading.set(false);
    }
  }

  selectLaunchConfig(name: string): void {
    this.selectedConfigName.set(name);
  }

  async start(configOverride?: LaunchConfiguration): Promise<void> {
    if (!this.initialized) {
      await this.initialize(this.lastWorkspaceRoot);
    }
    const config = configOverride ?? this.selectedLaunchConfig();
    if (!config) {
      this.errorMessage.set('No launch configuration available.');
      return;
    }

    this.loading.set(true);
    this.errorMessage.set(null);
    this.sessionState.set('initializing');
    try {
      const effectiveBps = this.computeEffectiveBreakpoints();
      const snapshot = await this.api.startSession(
        config,
        effectiveBps,
        this.lastWorkspaceRoot,
        (event) => this.handleStreamedDebugEvent(event),
      );
      await this.applySnapshot(snapshot);
    } catch (err: unknown) {
      this.sessionState.set('error');
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to start debug session.');
    } finally {
      this.loading.set(false);
    }
  }

  private handleStreamedDebugEvent(event: DebugEvent): void {
    if (event.type === 'output') {
      const text = event.output.replace(/\r?\n$/, '');
      if (text.length === 0) {
        return;
      }
      this.consoleCounter += 1;
      const entry: DebugConsoleEntry = {
        id: `dap-stream-${this.consoleCounter}`,
        timestamp: new Date().toTimeString().slice(0, 8),
        kind: event.category,
        text,
        source: event.source ?? null,
        line: event.line ?? null,
      };
      this.consoleEntries.update((prev) => [...prev.slice(-499), entry]);
    } else if (event.type === 'stopped') {
      this.sessionState.set('paused');
      this.stopReason.set(event.reason);
      if (event.threadId !== null && event.threadId !== undefined) {
        this.activeThreadId.set(event.threadId);
      }
    } else if (event.type === 'continued') {
      this.sessionState.set('running');
      this.stopReason.set(null);
    } else if (event.type === 'terminated') {
      this.sessionState.set('terminated');
    } else if (event.type === 'stateChanged') {
      this.sessionState.set(event.state);
    }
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
    await this.runControl('terminate');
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
    await this.loadScopeVariables(sid, scopes);
    if (frame.filePath && frame.line > 0) {
      const inline = await this.api.getInlineValues(sid, frame.filePath, frame.line);
      this.inlineValues.set(inline);
    }
    await this.refreshWatches();
  }

  selectThread(threadId: number): void {
    this.activeThreadId.set(threadId);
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
    const key = this.varPinKey(variablesReference, varName);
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
      await this.loadScopeVariables(sid, this.scopes());
      const file = this.activeFile();
      const line = this.activeLine();
      if (file && line !== null) {
        const inline = await this.api.getInlineValues(sid, file, line);
        this.inlineValues.set(inline);
      }
      await this.refreshWatches();
      await this.pullBackendConsoleEntries(sid);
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
    await this.syncFileBreakpoints(created.filePath);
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
      await this.syncFileBreakpoints(affectedFile);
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
    await this.syncFileBreakpoints(target.filePath);
  }

  async clearAllBreakpoints(): Promise<void> {
    const files = new Set(this.breakpoints().map((bp) => bp.filePath));
    this.breakpoints.set([]);
    for (const filePath of files) {
      await this.syncFileBreakpoints(filePath);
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
      await this.syncFileBreakpoints(filePath);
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
      await this.syncFileBreakpoints(filePath);
    }
  }

  toggleExceptionFilter(filterId: string): void {
    this.exceptionFilters.update((prev) =>
      prev.map((item) => (item.filter === filterId ? { ...item, enabled: !item.enabled } : item)),
    );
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
      await this.applySnapshot(snapshot);
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Debug action failed.');
    } finally {
      this.loading.set(false);
    }
  }

  private async applySnapshot(snapshot: DebugSessionSnapshot): Promise<void> {
    this.sessionId.set(snapshot.sessionId);
    this.sessionState.set(snapshot.state);
    this.stopReason.set(snapshot.stopReason ?? null);
    this.activeThreadId.set(snapshot.activeThreadId ?? null);
    this.activeFrameId.set(snapshot.activeFrameId ?? null);
    this.activeFile.set(snapshot.activeFile ?? null);
    this.activeLine.set(snapshot.activeLine ?? null);
    this.threads.set(snapshot.threads);
    this.stackFrames.set(snapshot.stackFrames);
    this.scopes.set(snapshot.scopes);
    this.inlineValues.set(snapshot.inlineValues);

    if (snapshot.state === 'paused' && snapshot.scopes.length > 0) {
      await this.loadScopeVariables(snapshot.sessionId, snapshot.scopes);
      await this.refreshWatches();
    } else {
      this.variablesByRef.set(new Map());
      this.expandedVarRefs.set(new Set());
      this.inlineValues.set([]);
      await this.refreshWatches();
    }

    await this.pullBackendConsoleEntries(snapshot.sessionId);
  }

  private async loadScopeVariables(
    sessionId: string,
    scopes: readonly DebugScope[],
  ): Promise<void> {
    const nextMap = new Map<number, readonly DebugVariable[]>();
    for (const scope of scopes) {
      const vars = await this.api.getVariables(sessionId, scope.variablesReference);
      nextMap.set(scope.variablesReference, vars);
    }
    for (const expandedRef of this.expandedVarRefs()) {
      if (!nextMap.has(expandedRef)) {
        const children = await this.api.getVariables(sessionId, expandedRef);
        nextMap.set(expandedRef, children);
      }
    }
    this.variablesByRef.set(nextMap);
  }

  private async pullBackendConsoleEntries(sessionId: string): Promise<void> {
    if (!this.api.drainConsoleEntries) {
      return;
    }
    const entries = await this.api.drainConsoleEntries(sessionId);
    if (entries.length > 0) {
      this.consoleEntries.update((prev) => [...prev, ...entries]);
    }
  }

  private computeEffectiveBreakpoints(): readonly BreakpointSpec[] {
    const muted = this.breakpointsMuted();
    const disabledGroups = new Set(
      this.breakpointGroups()
        .filter((g) => !g.enabled)
        .map((g) => g.name),
    );
    return this.breakpoints().map((bp) => ({
      ...bp,
      enabled: !muted && bp.enabled && (!bp.group || !disabledGroups.has(bp.group)),
    }));
  }

  private async syncFileBreakpoints(filePath: string): Promise<void> {
    const effective = this.computeEffectiveBreakpoints().filter((bp) => bp.filePath === filePath);
    const verified = await this.api.syncBreakpoints(this.sessionId(), filePath, effective);
    const verifiedById = new Map(verified.map((bp) => [bp.id, bp]));
    this.breakpoints.update((prev) =>
      prev.map((bp) => {
        const synced = verifiedById.get(bp.id);
        return synced
          ? {
              ...bp,
              verified: synced.verified,
              adapterId: synced.adapterId ?? bp.adapterId,
            }
          : bp;
      }),
    );
  }

  private matchesVariableQuery(
    variable: DebugVariable,
    query: string,
    varsMap: ReadonlyMap<number, readonly DebugVariable[]>,
  ): boolean {
    if (
      variable.name.toLowerCase().includes(query) ||
      variable.value.toLowerCase().includes(query) ||
      (variable.varType?.toLowerCase().includes(query) ?? false)
    ) {
      return true;
    }
    if (variable.variablesReference > 0) {
      const children = varsMap.get(variable.variablesReference) ?? [];
      return children.some((child) => this.matchesVariableQuery(child, query, varsMap));
    }
    return false;
  }

  private varPinKey(ref: number, name: string): string {
    return `${ref}:${name}`;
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
