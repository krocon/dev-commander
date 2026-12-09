import { InjectionToken } from '@angular/core';
export type DebugAdapterKind =
  'node' | 'browser' | 'python' | 'codeLldb' | 'lldbDap' | 'gdb' | 'go' | 'java' | 'mock';

export type AdapterTransportKind = 'stdio' | 'tcpServer' | 'tcpAttach';

export type AdapterDiscoverySource =
  | 'ideManaged'
  | 'workspaceNodeModules'
  | 'systemPath'
  | 'xcodeToolchain'
  | 'vsCodeExtension'
  | 'builtin';

export interface DapCapabilities {
  readonly supportsConfigurationDoneRequest: boolean;
  readonly supportsFunctionBreakpoints: boolean;
  readonly supportsConditionalBreakpoints: boolean;
  readonly supportsHitConditionalBreakpoints: boolean;
  readonly supportsEvaluateForHovers: boolean;
  readonly supportsSetVariable: boolean;
  readonly supportsLogPoints: boolean;
  readonly supportsTerminateRequest: boolean;
  readonly supportsRestartRequest: boolean;
  readonly supportsExceptionOptions: boolean;
  readonly supportsExceptionFilterOptions: boolean;
  readonly supportsSteppingGranularity: boolean;
  readonly supportsInstructionBreakpoints: boolean;
  readonly supportsDisassembleRequest: boolean;
  readonly supportsReadMemoryRequest: boolean;
  readonly supportsWriteMemoryRequest: boolean;
  readonly supportsDataBreakpoints: boolean;
  readonly supportsStepInTargetsRequest: boolean;
  readonly supportsGotoTargetsRequest: boolean;
  readonly supportsLoadedSourcesRequest: boolean;
  readonly exceptionBreakpointFilters: readonly ExceptionBreakpointFilter[];
}

export const EMPTY_DAP_CAPABILITIES: DapCapabilities = {
  supportsConfigurationDoneRequest: false,
  supportsFunctionBreakpoints: false,
  supportsConditionalBreakpoints: false,
  supportsHitConditionalBreakpoints: false,
  supportsEvaluateForHovers: false,
  supportsSetVariable: false,
  supportsLogPoints: false,
  supportsTerminateRequest: false,
  supportsRestartRequest: false,
  supportsExceptionOptions: false,
  supportsExceptionFilterOptions: false,
  supportsSteppingGranularity: false,
  supportsInstructionBreakpoints: false,
  supportsDisassembleRequest: false,
  supportsReadMemoryRequest: false,
  supportsWriteMemoryRequest: false,
  supportsDataBreakpoints: false,
  supportsStepInTargetsRequest: false,
  supportsGotoTargetsRequest: false,
  supportsLoadedSourcesRequest: false,
  exceptionBreakpointFilters: [],
};

export interface DetectedDebugAdapter {
  readonly kind: DebugAdapterKind;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly source: AdapterDiscoverySource;
  readonly transport?: AdapterTransportKind;
  readonly env?: Readonly<Record<string, string>>;
  readonly available: boolean;
  readonly adapterId?: string | null;
  readonly version?: string | null;
  readonly description?: string | null;
}

export type DebugAdapterArchiveKind = 'tarGz' | 'zip' | 'vsix' | 'wheel';

export type DebugAdapterInstallStage =
  'downloading' | 'verifying' | 'extracting' | 'completed' | 'failed';

export interface DebugAdapterRegistryStatus {
  readonly id: string;
  readonly displayName: string;
  readonly adapterKinds: readonly DebugAdapterKind[];
  readonly languages: readonly string[];
  readonly version: string;
  readonly installedVersion?: string | null;
  readonly license: string;
  readonly homepage: string;
  readonly description: string;
  readonly transport: AdapterTransportKind;
  readonly installed: boolean;
  readonly managedByIde: boolean;
  readonly supportsAutoInstall: boolean;
  readonly downloadUrl?: string | null;
  readonly downloadSha256?: string | null;
  readonly requiresRuntime?: string | null;
  readonly runtimeAvailable: boolean;
  readonly source?: AdapterDiscoverySource | null;
  readonly resolvedCommand?: string | null;
  readonly installHint: string;
}

export interface DebugAdapterInstallProgress {
  readonly adapterId: string;
  readonly stage: DebugAdapterInstallStage;
  readonly bytesDownloaded: number;
  readonly totalBytes?: number | null;
  readonly message: string;
}

export interface DebugAdapterInstallResult {
  readonly adapterId: string;
  readonly version: string;
  readonly sha256: string;
  readonly installDir: string;
  readonly entrypoint: string;
  readonly status: DebugAdapterRegistryStatus;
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

export type ZeroConfigLaunchRequest =
  | {
      readonly kind: 'file';
      readonly workspaceRoot: string;
      readonly filePath: string;
    }
  | {
      readonly kind: 'npmScript';
      readonly workspaceRoot: string;
      readonly scriptName: string;
      readonly packageManager?: string | null;
    }
  | {
      readonly kind: 'test';
      readonly workspaceRoot: string;
      readonly filePath: string;
      readonly testName?: string | null;
      readonly runnerHint?: string | null;
    }
  | {
      readonly kind: 'cargo';
      readonly workspaceRoot: string;
      readonly mode: 'run' | 'test' | string;
      readonly packageName?: string | null;
      readonly testName?: string | null;
    };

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
  readonly instructionPointerReference?: string | null;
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
  readonly memoryReference?: string | null;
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
  readonly parentSessionId?: string | null;
  readonly childSessionIds?: readonly string[];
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
  readonly capabilities?: DapCapabilities;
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

export type DebugPanelTabId = 'variables' | 'callStack' | 'breakpoints' | 'console' | 'adapters';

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
    }
  | {
      readonly type: 'sessionStarted';
      readonly session: DebugSessionSnapshot;
    }
  | {
      readonly type: 'sessionRemoved';
      readonly sessionId: string;
      readonly parentSessionId?: string | null;
    }
  | {
      readonly type: 'capabilitiesChanged';
      readonly sessionId: string;
      readonly capabilities: DapCapabilities;
    }
  | {
      readonly type: 'runInTerminal';
      readonly sessionId: string;
      readonly terminalSessionId: string;
      readonly title?: string | null;
      readonly command: string;
      readonly cwd?: string | null;
      readonly pid?: number | null;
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
