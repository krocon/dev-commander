export type DebugAdapterKind = 'node' | 'browser' | 'codeLldb' | 'lldbDap' | 'gdb' | 'mock';

export type AdapterDiscoverySource =
  'workspaceNodeModules' | 'systemPath' | 'vsCodeExtension' | 'builtin';

export interface DetectedDebugAdapter {
  readonly kind: DebugAdapterKind;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly source: AdapterDiscoverySource;
  readonly available: boolean;
  readonly description?: string | null;
}

export type LaunchRequestKind = 'launch' | 'attach';

export interface CargoLaunchSpec {
  readonly args?: readonly string[];
  readonly package?: string | null;
  readonly bin?: string | null;
  readonly test?: string | null;
}

export interface LaunchConfiguration {
  readonly name: string;
  readonly type: string;
  readonly request: LaunchRequestKind;
  readonly program?: string | null;
  readonly args?: readonly string[];
  readonly cwd?: string | null;
  readonly env?: Readonly<Record<string, string>>;
  readonly runtimeExecutable?: string | null;
  readonly runtimeArgs?: readonly string[];
  readonly port?: number | null;
  readonly host?: string | null;
  readonly sourceMaps?: boolean | null;
  readonly stopOnEntry?: boolean | null;
  readonly preLaunchTask?: string | null;
  readonly console?: string | null;
  readonly cargo?: CargoLaunchSpec | null;
  readonly extra?: Readonly<Record<string, unknown>>;
}

export interface CompoundLaunchConfiguration {
  readonly name: string;
  readonly configurations: readonly string[];
  readonly stopAll: boolean;
}

export interface LaunchConfigFile {
  readonly version: string;
  readonly configurations: readonly LaunchConfiguration[];
  readonly compounds?: readonly CompoundLaunchConfiguration[];
}

export type LaunchConfigSource = 'devCommander' | 'vsCode' | 'preset';

export interface LoadedLaunchConfig {
  readonly config: LaunchConfiguration;
  readonly source: LaunchConfigSource;
  readonly sourcePath?: string | null;
}

export interface WorkspaceLaunchConfigs {
  readonly entries: readonly LoadedLaunchConfig[];
  readonly compounds: readonly CompoundLaunchConfiguration[];
  readonly devCommanderPath?: string | null;
  readonly vscodePath?: string | null;
}

export type BreakpointKind = 'line' | 'conditional' | 'hitCount' | 'logpoint';

export interface BreakpointSpec {
  readonly id: string;
  readonly filePath: string;
  /** 1-based line number. */
  readonly line: number;
  readonly column?: number | null;
  readonly condition?: string | null;
  readonly hitCondition?: string | null;
  readonly logMessage?: string | null;
  readonly enabled: boolean;
  readonly group?: string | null;
  readonly verified: boolean;
  readonly message?: string | null;
  readonly adapterId?: number | null;
  readonly hitCount: number;
}

export interface BreakpointGroup {
  readonly name: string;
  readonly enabled: boolean;
  readonly description?: string | null;
}

export interface BreakpointGroupSummary extends BreakpointGroup {
  readonly totalCount: number;
  readonly activeCount: number;
}

export interface BreakpointUpdate {
  readonly line?: number;
  readonly column?: number | null;
  readonly condition?: string | null;
  readonly hitCondition?: string | null;
  readonly logMessage?: string | null;
  readonly enabled?: boolean;
  readonly group?: string | null;
}

export interface ExceptionBreakpointFilter {
  readonly filter: string;
  readonly label: string;
  readonly description?: string | null;
  readonly defaultEnabled: boolean;
  readonly enabled: boolean;
  readonly supportsCondition: boolean;
  readonly condition?: string | null;
}

export type ThreadState = 'running' | 'stopped' | 'exited';

export interface DebugThread {
  readonly id: number;
  readonly name: string;
  readonly state: ThreadState;
}

export interface DebugStackFrame {
  readonly id: number;
  readonly name: string;
  readonly filePath?: string | null;
  readonly sourceName?: string | null;
  /** 1-based line number. */
  readonly line: number;
  /** 1-based column number. */
  readonly column: number;
  readonly endLine?: number | null;
  readonly endColumn?: number | null;
  readonly isLibrary: boolean;
  readonly isAsyncBoundary: boolean;
  readonly presentationHint?: string | null;
}

export interface DebugScope {
  readonly name: string;
  readonly variablesReference: number;
  readonly expensive: boolean;
  readonly namedVariables?: number | null;
  readonly indexedVariables?: number | null;
  readonly presentationHint?: string | null;
}

export interface DebugVariable {
  readonly name: string;
  readonly value: string;
  readonly varType?: string | null;
  /** Non-zero when this variable has expandable child properties. */
  readonly variablesReference: number;
  readonly evaluateName?: string | null;
  readonly namedVariables?: number | null;
  readonly indexedVariables?: number | null;
  readonly changed: boolean;
  readonly pinned: boolean;
}

export interface InlineDebugValue {
  readonly filePath: string;
  /** 1-based line number. */
  readonly line: number;
  readonly name: string;
  readonly value: string;
  readonly varType?: string | null;
  readonly changed: boolean;
}

export type DebugEvaluateContext = 'watch' | 'repl' | 'hover' | 'variables' | 'clipboard';

export interface WatchEvaluationResult {
  readonly expression: string;
  readonly result: string;
  readonly varType?: string | null;
  readonly variablesReference: number;
  readonly isError: boolean;
  readonly errorMessage?: string | null;
}

export type DebugSessionState =
  'idle' | 'initializing' | 'running' | 'paused' | 'terminated' | 'error';

export interface DebugSessionSnapshot {
  readonly sessionId: string;
  readonly name: string;
  readonly adapterKind: DebugAdapterKind;
  readonly state: DebugSessionState;
  readonly activeThreadId?: number | null;
  readonly activeFrameId?: number | null;
  readonly stopReason?: string | null;
  readonly activeFile?: string | null;
  readonly activeLine?: number | null;
  readonly threads: readonly DebugThread[];
  readonly stackFrames: readonly DebugStackFrame[];
  readonly scopes: readonly DebugScope[];
  readonly breakpoints: readonly BreakpointSpec[];
  readonly breakpointsMuted: boolean;
  readonly exceptionFilters: readonly ExceptionBreakpointFilter[];
  readonly inlineValues: readonly InlineDebugValue[];
}

export type OutputCategory = 'console' | 'stdout' | 'stderr' | 'telemetry' | 'logpoint';

export type DebugConsoleEntryKind = OutputCategory | 'input' | 'result' | 'error' | 'system';

export interface DebugConsoleEntry {
  readonly id: string;
  readonly timestamp: string;
  readonly kind: DebugConsoleEntryKind;
  readonly text: string;
  readonly source?: string | null;
  readonly line?: number | null;
  readonly varType?: string | null;
  readonly variablesReference?: number;
}

export type DebugControlAction =
  'continue' | 'next' | 'stepIn' | 'stepOut' | 'pause' | 'terminate' | 'disconnect';

export type DebugPanelTabId = 'variables' | 'callStack' | 'breakpoints' | 'console';

export interface DebugWatchItem {
  readonly id: string;
  readonly expression: string;
  readonly evaluation: WatchEvaluationResult | null;
}

export interface DebugLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
  readonly label?: string;
}

export type DebugEvent =
  | { readonly type: 'initialized'; readonly sessionId: string }
  | {
      readonly type: 'stopped';
      readonly sessionId: string;
      readonly reason: string;
      readonly description?: string | null;
      readonly threadId?: number | null;
      readonly allThreadsStopped: boolean;
      readonly hitBreakpointIds?: readonly number[];
    }
  | {
      readonly type: 'continued';
      readonly sessionId: string;
      readonly threadId: number;
      readonly allThreadsContinued: boolean;
    }
  | {
      readonly type: 'output';
      readonly sessionId: string;
      readonly category: OutputCategory;
      readonly output: string;
      readonly source?: string | null;
      readonly line?: number | null;
    }
  | {
      readonly type: 'breakpoint';
      readonly sessionId: string;
      readonly reason: string;
      readonly breakpoint: BreakpointSpec;
    }
  | {
      readonly type: 'thread';
      readonly sessionId: string;
      readonly reason: string;
      readonly threadId: number;
    }
  | {
      readonly type: 'exited';
      readonly sessionId: string;
      readonly exitCode: number;
    }
  | {
      readonly type: 'terminated';
      readonly sessionId: string;
      readonly restart: boolean;
    }
  | {
      readonly type: 'stateChanged';
      readonly sessionId: string;
      readonly state: DebugSessionState;
      readonly message?: string | null;
    };

export function resolveBreakpointKind(bp: BreakpointSpec): BreakpointKind {
  if (bp.logMessage && bp.logMessage.trim().length > 0) {
    return 'logpoint';
  }
  if (bp.condition && bp.condition.trim().length > 0) {
    return 'conditional';
  }
  if (bp.hitCondition && bp.hitCondition.trim().length > 0) {
    return 'hitCount';
  }
  return 'line';
}
