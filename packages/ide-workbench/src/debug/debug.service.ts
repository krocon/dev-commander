import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  BreakpointGroup,
  BreakpointGroupSummary,
  BreakpointSpec,
  BreakpointUpdate,
  CompoundLaunchConfiguration,
  DapCapabilities,
  DebugAdapterInstallProgress,
  DebugAdapterInstallResult,
  DebugAdapterKind,
  DebugAdapterRegistryStatus,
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
  EMPTY_DAP_CAPABILITIES,
  ExceptionBreakpointFilter,
  InlineDebugValue,
  LaunchConfiguration,
  LoadedLaunchConfig,
  WatchEvaluationResult,
  WorkspaceLaunchConfigs,
  ZeroConfigLaunchRequest,
  resolveBreakpointKind,
} from './debug.models';

export interface StartDebugSessionOptions {
  readonly activeFile?: string | null;
  readonly exceptionFilters?: readonly string[];
}

export interface DebugSessionTreeNode {
  readonly snapshot: DebugSessionSnapshot;
  readonly depth: number;
}

export interface DebugBackendApi {
  readonly isBrowserFake?: boolean;
  detectAdapters(workspaceRoot?: string): Promise<readonly DetectedDebugAdapter[]>;
  listAdapterRegistry?(workspaceRoot?: string): Promise<readonly DebugAdapterRegistryStatus[]>;
  installAdapter?(
    adapterId: string,
    confirmed: boolean,
    workspaceRoot?: string,
    onProgress?: (progress: DebugAdapterInstallProgress) => void,
  ): Promise<DebugAdapterInstallResult>;
  uninstallAdapter?(adapterId: string, workspaceRoot?: string): Promise<boolean>;
  loadLaunchConfigs(workspaceRoot?: string): Promise<WorkspaceLaunchConfigs>;
  startSession(
    config: LaunchConfiguration,
    breakpoints: readonly BreakpointSpec[],
    workspaceRoot?: string,
    onEvent?: (event: DebugEvent) => void,
    options?: StartDebugSessionOptions,
  ): Promise<DebugSessionSnapshot>;
  listSessions?(): Promise<readonly DebugSessionSnapshot[]>;
  getSessionSnapshot?(sessionId: string, threadId?: number): Promise<DebugSessionSnapshot>;
  setExceptionBreakpoints?(sessionId: string, filters: readonly string[]): Promise<void>;
  buildZeroConfigLaunch?(request: ZeroConfigLaunchRequest): Promise<LaunchConfiguration>;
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
    case 'python':
      return 'Python (debugpy)';
    case 'codeLldb':
      return 'CodeLLDB (Rust)';
    case 'lldbDap':
      return 'LLDB-DAP (Rust)';
    case 'gdb':
      return 'GDB DAP';
    case 'go':
      return 'Go (Delve)';
    case 'java':
      return 'Java (jdtls)';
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

  async listAdapterRegistry(): Promise<readonly DebugAdapterRegistryStatus[]> {
    return [
      {
        id: 'vscode-js-debug',
        displayName: 'JavaScript / TypeScript Debugger (vscode-js-debug)',
        adapterKinds: ['node', 'browser'],
        languages: ['javascript', 'typescript'],
        version: '1.140.1',
        installedVersion: '1.140.1',
        license: 'MIT',
        homepage: 'https://github.com/microsoft/vscode-js-debug',
        description: 'Browser preview stub for vscode-js-debug.',
        transport: 'tcpServer',
        installed: true,
        managedByIde: false,
        supportsAutoInstall: true,
        downloadUrl: null,
        downloadSha256: null,
        requiresRuntime: 'node',
        runtimeAvailable: true,
        source: 'builtin',
        resolvedCommand: 'mock-dap',
        installHint: 'Run desktop IDE to install real adapters.',
      },
    ];
  }

  async listSessions(): Promise<readonly DebugSessionSnapshot[]> {
    return this.activeSessionId ? [this.buildSnapshot()] : [];
  }

  async getSessionSnapshot(_sessionId: string): Promise<DebugSessionSnapshot> {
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

  readonly sessionTreeNodes = computed<readonly DebugSessionTreeNode[]>(() => {
    const map = this.sessions();
    const all = [...map.values()];
    if (all.length === 0) {
      return [];
    }
    const childrenByParent = new Map<string, DebugSessionSnapshot[]>();
    const roots: DebugSessionSnapshot[] = [];
    for (const snap of all) {
      const pid = snap.parentSessionId ?? null;
      if (pid && map.has(pid)) {
        const list = childrenByParent.get(pid) ?? [];
        list.push(snap);
        childrenByParent.set(pid, list);
      } else {
        roots.push(snap);
      }
    }
    roots.sort((a, b) => a.sessionId.localeCompare(b.sessionId));
    const ordered: DebugSessionTreeNode[] = [];
    const visited = new Set<string>();
    const visit = (snap: DebugSessionSnapshot, depth: number): void => {
      if (visited.has(snap.sessionId)) {
        return;
      }
      visited.add(snap.sessionId);
      ordered.push({ snapshot: snap, depth });
      const kids = (childrenByParent.get(snap.sessionId) ?? []).sort((a, b) =>
        a.sessionId.localeCompare(b.sessionId),
      );
      for (const kid of kids) {
        visit(kid, depth + 1);
      }
    };
    for (const root of roots) {
      visit(root, 0);
    }
    return ordered;
  });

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

  async initialize(workspaceRoot?: string): Promise<void> {
    const normalizedRoot = workspaceRoot?.trim() || undefined;
    if (this.initialized && normalizedRoot === this.lastWorkspaceRoot) {
      return;
    }
    const workspaceChanged = normalizedRoot !== this.lastWorkspaceRoot;
    if (workspaceChanged) {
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
    this.lastWorkspaceRoot = normalizedRoot;
    if (!normalizedRoot && !this.usingBrowserFake()) {
      this.adapters.set([]);
      this.launchConfigs.set([]);
      this.launchCompounds.set([]);
      this.initialized = false;
      return;
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const [detected, launchWorkspace, registry] = await Promise.all([
        this.api.detectAdapters(normalizedRoot),
        this.api.loadLaunchConfigs(normalizedRoot),
        this.api.listAdapterRegistry
          ? this.api.listAdapterRegistry(normalizedRoot).catch(() => [])
          : Promise.resolve([]),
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
      this.adapterRegistry.set(registry);
      this.launchConfigs.set(filteredEntries);
      this.launchCompounds.set(launchWorkspace.compounds ?? []);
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

  async loadAdapterRegistry(workspaceRoot?: string): Promise<void> {
    if (!this.api.listAdapterRegistry) {
      return;
    }
    const root = workspaceRoot?.trim() || this.lastWorkspaceRoot;
    try {
      const [registry, detected] = await Promise.all([
        this.api.listAdapterRegistry(root),
        this.api.detectAdapters(root),
      ]);
      this.adapterRegistry.set(registry);
      const isDesktop = this.isDesktopRuntime();
      this.adapters.set(isDesktop ? detected.filter((a) => a.kind !== 'mock') : detected);
    } catch (err: unknown) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to refresh debug adapter registry.',
      );
    }
  }

  async installAdapter(
    adapterId: string,
    confirmed: boolean,
  ): Promise<DebugAdapterInstallResult | null> {
    if (!this.api.installAdapter) {
      this.errorMessage.set('Adapter installation is only supported in the desktop IDE.');
      return null;
    }
    if (!confirmed) {
      this.errorMessage.set('Debug adapter installation requires explicit confirmation.');
      return null;
    }
    this.installingAdapterId.set(adapterId);
    this.errorMessage.set(null);
    this.installProgress.set({
      adapterId,
      stage: 'downloading',
      bytesDownloaded: 0,
      totalBytes: null,
      message: `Starting verified download for ${adapterId}...`,
    });
    try {
      const result = await this.api.installAdapter(
        adapterId,
        true,
        this.lastWorkspaceRoot,
        (progress) => {
          this.installProgress.set(progress);
        },
      );
      this.appendConsoleEntry(
        'system',
        `Installed debug adapter ${result.adapterId} v${result.version} (SHA-256 verified).`,
      );
      await this.loadAdapterRegistry(this.lastWorkspaceRoot);
      return result;
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : `Failed to install adapter '${adapterId}'.`;
      this.errorMessage.set(msg);
      return null;
    } finally {
      this.installingAdapterId.set(null);
    }
  }

  async uninstallAdapter(adapterId: string): Promise<boolean> {
    if (!this.api.uninstallAdapter) {
      return false;
    }
    this.errorMessage.set(null);
    try {
      const removed = await this.api.uninstallAdapter(adapterId, this.lastWorkspaceRoot);
      if (removed) {
        this.appendConsoleEntry('system', `Removed IDE-managed debug adapter '${adapterId}'.`);
      }
      await this.loadAdapterRegistry(this.lastWorkspaceRoot);
      return removed;
    } catch (err: unknown) {
      this.errorMessage.set(
        err instanceof Error ? err.message : `Failed to uninstall adapter '${adapterId}'.`,
      );
      return false;
    }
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
    await this.startSingleSession(config, activeFile);
  }

  private async startSingleSession(
    config: LaunchConfiguration,
    activeFile?: string | null,
  ): Promise<string | null> {
    this.loading.set(true);
    this.errorMessage.set(null);
    this.sessionState.set('initializing');
    try {
      const effectiveBps = this.computeEffectiveBreakpoints();
      const enabledExceptionFilters = this.exceptionFilters()
        .filter((f) => f.enabled)
        .map((f) => f.filter);
      const snapshot = await this.api.startSession(
        config,
        effectiveBps,
        this.lastWorkspaceRoot,
        (event) => this.handleStreamedDebugEvent(event),
        {
          activeFile: activeFile ?? null,
          exceptionFilters: enabledExceptionFilters,
        },
      );
      this.upsertSession(snapshot);
      if (this.api.listSessions) {
        const activeList = await this.api.listSessions().catch(() => []);
        for (const item of activeList) {
          this.upsertSession(item);
        }
      }
      // Never clobber a child session that already paused while the root `startSession` RPC
      // was completing (common with `vscode-js-debug` `startDebugging` child sessions).
      const currentSid = this.sessionId();
      const currentSession = currentSid ? this.sessions().get(currentSid) : null;
      const childAlreadyPaused =
        currentSid !== null &&
        currentSid !== snapshot.sessionId &&
        (this.sessionState() === 'paused' || currentSession?.state === 'paused');
      if (!childAlreadyPaused) {
        const pausedChild = [...this.sessions().values()].find(
          (s) => s.parentSessionId === snapshot.sessionId && s.state === 'paused',
        );
        await this.applySnapshot(pausedChild ?? snapshot);
      }
      return snapshot.sessionId;
    } catch (err: unknown) {
      this.sessionState.set('error');
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to start debug session.');
      return null;
    } finally {
      this.loading.set(false);
    }
  }

  async startCompound(compoundName: string, activeFile?: string | null): Promise<void> {
    const compound = this.launchCompounds().find((c) => c.name === compoundName);
    if (!compound) {
      this.errorMessage.set(`Compound launch configuration '${compoundName}' not found.`);
      return;
    }
    const entries = this.launchConfigs();
    const startedRootIds: string[] = [];
    for (const cfgName of compound.configurations) {
      const match = entries.find((e) => e.config.name === cfgName);
      if (match) {
        const startedId = await this.startSingleSession(match.config, activeFile);
        if (startedId) {
          startedRootIds.push(startedId);
        }
      }
    }
    if (compound.stopAll && startedRootIds.length > 1) {
      this.compoundStopAllGroups.push(new Set(startedRootIds));
    }
  }

  private resolveRootSessionId(sessionId: string): string {
    const map = this.sessions();
    let current = sessionId;
    const seen = new Set<string>();
    while (!seen.has(current)) {
      seen.add(current);
      const parent = map.get(current)?.parentSessionId;
      if (!parent || !map.has(parent)) {
        break;
      }
      current = parent;
    }
    return current;
  }

  private takeCompoundStopAllSiblings(sessionId: string): string[] {
    const rootId = this.resolveRootSessionId(sessionId);
    const siblings = new Set<string>();
    for (let i = this.compoundStopAllGroups.length - 1; i >= 0; i--) {
      const group = this.compoundStopAllGroups[i];
      if (group && (group.has(sessionId) || group.has(rootId))) {
        this.compoundStopAllGroups.splice(i, 1);
        for (const memberId of group) {
          if (memberId !== sessionId && memberId !== rootId) {
            siblings.add(memberId);
          }
        }
      }
    }
    return [...siblings];
  }

  async selectSession(sessionId: string): Promise<void> {
    const existing = this.sessions().get(sessionId);
    if (!existing) {
      return;
    }
    this.sessionId.set(sessionId);
    if (this.api.getSessionSnapshot) {
      try {
        const fresh = await this.api.getSessionSnapshot(sessionId);
        this.upsertSession(fresh);
        await this.applySnapshot(fresh);
        return;
      } catch {
        // Fall back to cached snapshot if session just terminated.
      }
    }
    await this.applySnapshot(existing);
  }

  async stopSession(targetSessionId?: string): Promise<void> {
    const sid = targetSessionId ?? this.sessionId();
    if (!sid) {
      return;
    }
    const siblingRootIds = this.takeCompoundStopAllSiblings(sid);
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      let lastSnapshot = await this.api.controlSession(sid, 'terminate');
      this.removeSessionFromTree(sid);
      for (const siblingId of siblingRootIds) {
        if (!this.sessions().has(siblingId)) {
          continue;
        }
        try {
          lastSnapshot = await this.api.controlSession(siblingId, 'terminate');
        } catch {
          // Sibling may have already terminated on its own.
        }
        this.removeSessionFromTree(siblingId);
      }
      const remaining = [...this.sessions().values()];
      if (
        remaining.length > 0 &&
        (this.sessionId() === sid || !this.sessions().has(this.sessionId() ?? ''))
      ) {
        const nextSession = remaining[0];
        if (nextSession) {
          await this.selectSession(nextSession.sessionId);
        }
      } else if (remaining.length === 0) {
        await this.applySnapshot(lastSnapshot);
      }
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to stop debug session.');
    } finally {
      this.loading.set(false);
    }
  }

  async debugCurrentFile(filePath: string, workspaceRoot?: string): Promise<void> {
    const root = workspaceRoot?.trim() || this.lastWorkspaceRoot || '';
    const trimmed = filePath.trim();
    if (!trimmed) {
      this.errorMessage.set('Open a source file before starting "Debug Current File".');
      return;
    }
    await this.initialize(root || undefined);

    if (this.api.buildZeroConfigLaunch) {
      try {
        const rustConfig = await this.api.buildZeroConfigLaunch({
          kind: 'file',
          workspaceRoot: root,
          filePath: trimmed,
        });
        await this.start(rustConfig, trimmed);
        return;
      } catch (err: unknown) {
        this.errorMessage.set(
          err instanceof Error
            ? err.message
            : `Zero-config debugging is not supported for '${formatDebugFileName(trimmed)}'.`,
        );
        return;
      }
    }

    const lower = trimmed.toLowerCase();
    const baseName = formatDebugFileName(trimmed);
    let config: LaunchConfiguration;
    if (
      lower.endsWith('.js') ||
      lower.endsWith('.mjs') ||
      lower.endsWith('.cjs') ||
      lower.endsWith('.ts') ||
      lower.endsWith('.tsx') ||
      lower.endsWith('.mts') ||
      lower.endsWith('.cts')
    ) {
      const isTs =
        lower.endsWith('.ts') ||
        lower.endsWith('.tsx') ||
        lower.endsWith('.mts') ||
        lower.endsWith('.cts');
      config = {
        name: `Debug ${baseName}`,
        type: 'pwa-node',
        request: 'launch',
        program: trimmed,
        cwd: root || undefined,
        runtimeArgs: isTs ? ['--enable-source-maps'] : [],
        sourceMaps: true,
        console: 'integratedTerminal',
        extra: {
          autoAttachChildProcesses: true,
          skipFiles: ['<node_internals>/**', '**/node_modules/**'],
          ...(isTs && root ? { outFiles: [`${root}/**/*.js`, '!**/node_modules/**'] } : {}),
        },
      };
    } else if (lower.endsWith('.py')) {
      config = {
        name: `Debug ${baseName}`,
        type: 'debugpy',
        request: 'launch',
        program: trimmed,
        cwd: root || undefined,
        console: 'integratedTerminal',
        extra: { justMyCode: true },
      };
    } else if (lower.endsWith('.rs')) {
      config = {
        name: `Debug Cargo (${baseName})`,
        type: 'lldb',
        request: 'launch',
        cwd: root || undefined,
        cargo: { args: ['build'] },
      };
    } else if (lower.endsWith('.go')) {
      const dir = trimmed.includes('/') ? trimmed.slice(0, trimmed.lastIndexOf('/')) : root || '.';
      config = {
        name: `Debug ${baseName}`,
        type: 'go',
        request: 'launch',
        program: dir,
        cwd: root || undefined,
        extra: { mode: 'debug' },
      };
    } else if (lower.endsWith('.java')) {
      const stem = baseName.replace(/\.java$/i, '');
      config = {
        name: `Debug ${baseName}`,
        type: 'java',
        request: 'launch',
        cwd: root || undefined,
        extra: { mainClass: stem },
      };
    } else {
      this.errorMessage.set(`Zero-config debugging is not supported for '${baseName}'.`);
      return;
    }
    await this.start(config, trimmed);
  }

  async debugNpmScript(scriptName: string, cwd: string, packageManager?: string): Promise<void> {
    const root = this.lastWorkspaceRoot || cwd;
    await this.initialize(root || undefined);
    if (this.api.buildZeroConfigLaunch) {
      try {
        const rustConfig = await this.api.buildZeroConfigLaunch({
          kind: 'npmScript',
          workspaceRoot: cwd || root,
          scriptName,
          packageManager: packageManager ?? null,
        });
        await this.start(rustConfig);
        return;
      } catch (err: unknown) {
        this.errorMessage.set(
          err instanceof Error ? err.message : `Failed to build debug config for '${scriptName}'.`,
        );
        return;
      }
    }
    const config: LaunchConfiguration = {
      name: `Debug script: ${scriptName}`,
      type: 'pwa-node',
      request: 'launch',
      runtimeExecutable: packageManager ?? 'npm',
      runtimeArgs: ['run', scriptName],
      cwd: cwd || root || undefined,
      sourceMaps: true,
      console: 'integratedTerminal',
      extra: {
        autoAttachChildProcesses: true,
        skipFiles: ['<node_internals>/**', '**/node_modules/**'],
      },
    };
    await this.start(config);
  }

  async debugTest(
    filePath: string,
    testName?: string,
    runnerHint?: string,
    workspaceRoot?: string,
  ): Promise<void> {
    const root = workspaceRoot?.trim() || this.lastWorkspaceRoot || '';
    await this.initialize(root || undefined);
    if (this.api.buildZeroConfigLaunch) {
      try {
        const rustConfig = await this.api.buildZeroConfigLaunch({
          kind: 'test',
          workspaceRoot: root,
          filePath,
          testName: testName ?? null,
          runnerHint: runnerHint ?? null,
        });
        await this.start(rustConfig, filePath);
        return;
      } catch (err: unknown) {
        this.errorMessage.set(
          err instanceof Error ? err.message : `Failed to build debug config for test.`,
        );
        return;
      }
    }
    const lower = filePath.toLowerCase();
    const runner = (runnerHint ?? '').toLowerCase();
    const label = testName?.trim() || formatDebugFileName(filePath) || 'test';

    let config: LaunchConfiguration;
    if (runner === 'cargo' || lower.endsWith('.rs')) {
      const testArgs = testName?.trim() ? [testName.trim(), '--exact', '--nocapture'] : [];
      config = {
        name: `Debug Cargo Test: ${label}`,
        type: 'lldb',
        request: 'launch',
        args: testArgs,
        cwd: root || undefined,
        cargo: { args: ['test', '--no-run'], test: label },
      };
    } else if (runner === 'pytest' || lower.endsWith('.py')) {
      const args = [filePath, ...(testName?.trim() ? ['-k', testName.trim()] : [])];
      config = {
        name: `Debug Pytest: ${label}`,
        type: 'debugpy',
        request: 'launch',
        args,
        cwd: root || undefined,
        console: 'integratedTerminal',
        extra: { module: 'pytest', justMyCode: true },
      };
    } else if (runner === 'go' || lower.endsWith('.go')) {
      const dir = filePath.includes('/')
        ? filePath.slice(0, filePath.lastIndexOf('/'))
        : root || '.';
      config = {
        name: `Debug Go Test: ${label}`,
        type: 'go',
        request: 'launch',
        program: dir,
        args: testName?.trim() ? ['-test.run', `^${testName.trim()}$`] : [],
        cwd: root || undefined,
        extra: { mode: 'test' },
      };
    } else {
      const rel =
        root && filePath.startsWith(root)
          ? filePath.slice(root.length).replace(/^[/\\]+/, '')
          : filePath;
      const runtimeArgs =
        runner === 'jest'
          ? [
              'exec',
              'jest',
              '--runInBand',
              rel,
              ...(testName?.trim() ? ['-t', testName.trim()] : []),
            ]
          : ['exec', 'vitest', 'run', rel, ...(testName?.trim() ? ['-t', testName.trim()] : [])];
      config = {
        name: `Debug Test: ${label}`,
        type: 'pwa-node',
        request: 'launch',
        runtimeExecutable: 'pnpm',
        runtimeArgs,
        cwd: root || undefined,
        sourceMaps: true,
        console: 'integratedTerminal',
        extra: {
          autoAttachChildProcesses: true,
          skipFiles: ['<node_internals>/**', '**/node_modules/**'],
        },
      };
    }
    await this.start(config, filePath);
  }

  async debugCargo(
    mode: 'run' | 'test',
    packageName?: string,
    testName?: string,
    workspaceRoot?: string,
  ): Promise<void> {
    const root = workspaceRoot?.trim() || this.lastWorkspaceRoot || '';
    await this.initialize(root || undefined);
    if (this.api.buildZeroConfigLaunch) {
      try {
        const rustConfig = await this.api.buildZeroConfigLaunch({
          kind: 'cargo',
          workspaceRoot: root,
          mode,
          packageName: packageName ?? null,
          testName: testName ?? null,
        });
        await this.start(rustConfig);
        return;
      } catch (err: unknown) {
        this.errorMessage.set(
          err instanceof Error ? err.message : `Failed to build Cargo debug config.`,
        );
        return;
      }
    }
    const cargoArgs = mode === 'test' ? ['test', '--no-run'] : ['build'];
    if (packageName?.trim()) {
      cargoArgs.push('--package', packageName.trim());
    }
    const config: LaunchConfiguration = {
      name:
        mode === 'test'
          ? `Debug cargo test${packageName ? ` (${packageName})` : ''}`
          : `Debug cargo run${packageName ? ` (${packageName})` : ''}`,
      type: 'lldb',
      request: 'launch',
      args: testName?.trim() ? [testName.trim(), '--exact', '--nocapture'] : [],
      cwd: root || undefined,
      cargo: {
        args: cargoArgs,
        package: packageName?.trim() || null,
        bin: mode === 'run' ? packageName?.trim() || null : null,
        test: mode === 'test' ? testName?.trim() || 'unit' : null,
      },
    };
    await this.start(config);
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

  private upsertSession(snapshot: DebugSessionSnapshot): void {
    this.sessions.update((prev) => {
      const next = new Map(prev);
      next.set(snapshot.sessionId, snapshot);
      const pid = snapshot.parentSessionId ?? null;
      if (pid) {
        const parent = next.get(pid);
        if (parent && !(parent.childSessionIds ?? []).includes(snapshot.sessionId)) {
          next.set(pid, {
            ...parent,
            childSessionIds: [...(parent.childSessionIds ?? []), snapshot.sessionId],
          });
        }
      }
      return next;
    });
  }

  private removeSessionFromTree(sessionId: string): void {
    this.sessions.update((prev) => {
      const next = new Map(prev);
      const removed = next.get(sessionId);
      next.delete(sessionId);
      // Remove any children attached to this session.
      for (const [id, snap] of next.entries()) {
        if (snap.parentSessionId === sessionId) {
          next.delete(id);
        }
      }
      const pid = removed?.parentSessionId ?? null;
      if (pid) {
        const parent = next.get(pid);
        if (parent) {
          next.set(pid, {
            ...parent,
            childSessionIds: (parent.childSessionIds ?? []).filter((c) => c !== sessionId),
          });
        }
      }
      return next;
    });
  }

  private handleStreamedDebugEvent(event: DebugEvent): void {
    if (event.type === 'sessionStarted') {
      this.upsertSession(event.session);
      if (event.session.parentSessionId) {
        this.appendConsoleEntry(
          'system',
          `Attached child session '${event.session.name}' (${event.session.sessionId}).`,
        );
      }
      return;
    }

    if (event.type === 'sessionRemoved') {
      this.removeSessionFromTree(event.sessionId);
      if (this.sessionId() === event.sessionId) {
        const remaining = [...this.sessions().values()];
        if (remaining.length > 0 && remaining[0]) {
          void this.selectSession(remaining[0].sessionId);
        } else {
          this.sessionState.set('terminated');
        }
      }
      return;
    }

    if (event.type === 'capabilitiesChanged') {
      this.sessions.update((prev) => {
        const existing = prev.get(event.sessionId);
        if (!existing) {
          return prev;
        }
        const next = new Map(prev);
        next.set(event.sessionId, { ...existing, capabilities: event.capabilities });
        return next;
      });
      if (event.capabilities.exceptionBreakpointFilters.length > 0) {
        this.hydrateExceptionFilters(event.capabilities.exceptionBreakpointFilters);
      }
      return;
    }

    if (event.type === 'runInTerminal') {
      this.appendConsoleEntry(
        'system',
        `[Terminal] Started '${event.title ?? event.command}' (${event.terminalSessionId}).`,
      );
      return;
    }

    if (event.type === 'breakpoint') {
      this.breakpoints.update((prev) =>
        prev.map((bp) => {
          if (
            (event.breakpoint.adapterId != null && bp.adapterId === event.breakpoint.adapterId) ||
            (bp.filePath === event.breakpoint.filePath && bp.line === event.breakpoint.line)
          ) {
            return {
              ...bp,
              verified: event.breakpoint.verified,
              line: event.breakpoint.line > 0 ? event.breakpoint.line : bp.line,
              message: event.breakpoint.message ?? bp.message,
              adapterId: event.breakpoint.adapterId ?? bp.adapterId,
            };
          }
          return bp;
        }),
      );
      return;
    }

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
      this.sessions.update((prev) => {
        const existing = prev.get(event.sessionId);
        if (!existing) {
          return prev;
        }
        const next = new Map(prev);
        next.set(event.sessionId, {
          ...existing,
          state: 'paused',
          stopReason: event.reason,
          activeThreadId: event.threadId ?? existing.activeThreadId,
        });
        return next;
      });
      // Focus the stopped session (crucial for vscode-js-debug child sessions hitting breakpoints!)
      if (this.sessionId() !== event.sessionId && !this.isPaused()) {
        this.sessionId.set(event.sessionId);
      }
      if (this.sessionId() === event.sessionId) {
        this.sessionState.set('paused');
        this.stopReason.set(event.reason);
        if (event.threadId !== null && event.threadId !== undefined) {
          this.activeThreadId.set(event.threadId);
        }
        if (this.api.getSessionSnapshot) {
          void this.api
            .getSessionSnapshot(event.sessionId)
            .then((fresh) => {
              this.upsertSession(fresh);
              if (this.sessionId() === fresh.sessionId) {
                return this.applySnapshot(fresh);
              }
              return undefined;
            })
            .catch(() => undefined);
        }
      }
    } else if (event.type === 'continued') {
      this.sessions.update((prev) => {
        const existing = prev.get(event.sessionId);
        if (!existing) {
          return prev;
        }
        const next = new Map(prev);
        next.set(event.sessionId, { ...existing, state: 'running', stopReason: null });
        return next;
      });
      if (this.sessionId() === event.sessionId) {
        this.sessionState.set('running');
        this.stopReason.set(null);
      }
    } else if (event.type === 'terminated') {
      this.sessions.update((prev) => {
        const existing = prev.get(event.sessionId);
        if (!existing) {
          return prev;
        }
        const next = new Map(prev);
        next.set(event.sessionId, { ...existing, state: 'terminated' });
        return next;
      });
      if (this.sessionId() === event.sessionId) {
        this.sessionState.set('terminated');
      }
    } else if (event.type === 'stateChanged') {
      this.sessions.update((prev) => {
        const existing = prev.get(event.sessionId);
        if (!existing) {
          return prev;
        }
        const next = new Map(prev);
        next.set(event.sessionId, { ...existing, state: event.state });
        return next;
      });
      if (this.sessionId() === event.sessionId) {
        this.sessionState.set(event.state);
      }
    }
  }

  private hydrateExceptionFilters(incoming: readonly ExceptionBreakpointFilter[]): void {
    const currentById = new Map(this.exceptionFilters().map((f) => [f.filter, f]));
    const merged = incoming.map((item) => {
      const existing = currentById.get(item.filter);
      return existing ? { ...item, enabled: existing.enabled } : item;
    });
    this.exceptionFilters.set(merged);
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
    await this.loadScopeVariables(sid, scopes);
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
      this.upsertSession(fresh);
      await this.applySnapshot(fresh);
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
      await this.applySnapshot(snapshot);
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Debug action failed.');
    } finally {
      this.loading.set(false);
    }
  }

  private async applySnapshot(snapshot: DebugSessionSnapshot): Promise<void> {
    this.upsertSession(snapshot);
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
    if (snapshot.exceptionFilters.length > 0) {
      this.hydrateExceptionFilters(snapshot.exceptionFilters);
    }

    if (snapshot.state === 'paused' && snapshot.scopes.length > 0) {
      await this.loadScopeVariables(snapshot.sessionId, snapshot.scopes);
      if (snapshot.inlineValues.length === 0 && snapshot.activeFile && snapshot.activeLine) {
        try {
          const inline = await this.api.getInlineValues(
            snapshot.sessionId,
            snapshot.activeFile,
            snapshot.activeLine,
          );
          this.inlineValues.set(inline);
        } catch {
          // Non-fatal if source file cannot be read for inline extraction.
        }
      }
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
