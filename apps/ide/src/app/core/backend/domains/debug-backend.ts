import type {
  BreakpointSpec as RustBreakpointSpec,
  LaunchConfiguration as RustLaunchConfiguration,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  BreakpointSpec,
  BrowserDebugBackendFake,
  DebugAdapterInstallProgress,
  DebugAdapterInstallResult,
  DebugAdapterRegistryStatus,
  DebugBackendApi,
  DebugConsoleEntry,
  DebugControlAction,
  DebugEvaluateContext,
  DebugEvent,
  DebugScope,
  DebugSessionSnapshot,
  DebugVariable,
  DetectedDebugAdapter,
  StartDebugSessionOptions,
  InlineDebugValue,
  LaunchConfiguration,
  WatchEvaluationResult,
  WorkspaceLaunchConfigs,
  ZeroConfigLaunchRequest,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

const KNOWN_LAUNCH_CONFIG_KEYS = new Set<string>([
  'name',
  'type',
  'request',
  'program',
  'args',
  'cwd',
  'env',
  'runtimeExecutable',
  'runtimeArgs',
  'port',
  'host',
  'sourceMaps',
  'stopOnEntry',
  'preLaunchTask',
  'console',
  'cargo',
  'extra',
]);

/**
 * Direct Tauri IPC implementation of `DebugBackendApi` backed by Rust `crates/dc-debug`
 * (real DAP 1.60 client over stdio/TCP + `Channel<DebugEvent>` streaming).
 * Never extends `BrowserDebugBackendFake` and never simulates fake stepping or variables.
 */
export class TauriDebugBackend implements DebugBackendApi {
  readonly isBrowserFake = false;
  async detectAdapters(workspaceRoot?: string): Promise<readonly DetectedDebugAdapter[]> {
    return invokeCommand<DetectedDebugAdapter[]>('debug_detect_adapters', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async listAdapterRegistry(
    workspaceRoot?: string,
  ): Promise<readonly DebugAdapterRegistryStatus[]> {
    return invokeCommand<DebugAdapterRegistryStatus[]>('debug_list_adapter_registry', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async installAdapter(
    adapterId: string,
    confirmed: boolean,
    workspaceRoot?: string,
    onProgress?: (progress: DebugAdapterInstallProgress) => void,
  ): Promise<DebugAdapterInstallResult> {
    const onProgressChannel = createIpcChannel<DebugAdapterInstallProgress>((progress) => {
      onProgress?.(progress);
    });
    return invokeCommand<DebugAdapterInstallResult>('debug_install_adapter', {
      adapterId,
      confirmed,
      workspaceRoot: workspaceRoot ?? null,
      onProgress: onProgressChannel,
    });
  }

  async uninstallAdapter(adapterId: string, workspaceRoot?: string): Promise<boolean> {
    return invokeCommand<boolean>('debug_uninstall_adapter', {
      adapterId,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async loadLaunchConfigs(workspaceRoot?: string): Promise<WorkspaceLaunchConfigs> {
    if (!workspaceRoot?.trim()) {
      return { entries: [], compounds: [], devCommanderPath: null, vscodePath: null };
    }
    return invokeCommand<WorkspaceLaunchConfigs>('debug_load_launch_configs', {
      workspaceRoot,
    });
  }

  async startSession(
    config: LaunchConfiguration,
    breakpoints: readonly BreakpointSpec[],
    workspaceRoot?: string,
    onEvent?: (event: DebugEvent) => void,
    options?: StartDebugSessionOptions,
  ): Promise<DebugSessionSnapshot> {
    const onEventChannel = createIpcChannel<DebugEvent>((ev) => {
      onEvent?.(ev);
    });
    const topLevelExtras: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(config as unknown as Record<string, unknown>)) {
      if (!KNOWN_LAUNCH_CONFIG_KEYS.has(key) && value !== undefined) {
        topLevelExtras[key] = value;
      }
    }
    const wireConfig: RustLaunchConfiguration & Record<string, unknown> = {
      ...topLevelExtras,
      ...(config.extra ?? {}),
      name: config.name,
      type: config.type,
      request: config.request,
      program: config.program ?? null,
      args: config.args ? [...config.args] : [],
      cwd: config.cwd ?? null,
      env: config.env ? { ...config.env } : {},
      runtimeExecutable: config.runtimeExecutable ?? null,
      runtimeArgs: config.runtimeArgs ? [...config.runtimeArgs] : [],
      port: config.port ?? null,
      host: config.host ?? null,
      sourceMaps: config.sourceMaps ?? null,
      stopOnEntry: config.stopOnEntry ?? null,
      preLaunchTask: config.preLaunchTask ?? null,
      console: config.console ?? null,
      cargo: config.cargo
        ? {
            args: config.cargo.args ? [...config.cargo.args] : [],
            package: config.cargo.package ?? null,
            bin: config.cargo.bin ?? null,
            test: config.cargo.test ?? null,
          }
        : null,
    };
    const wireBreakpoints: RustBreakpointSpec[] = breakpoints.map((bp) => ({ ...bp }));
    return invokeCommand<DebugSessionSnapshot>('debug_start_session', {
      config: wireConfig,
      breakpoints: wireBreakpoints,
      workspaceRoot: workspaceRoot ?? null,
      activeFile: options?.activeFile ?? null,
      exceptionFilters: options?.exceptionFilters ? [...options.exceptionFilters] : null,
      onEvent: onEventChannel,
    });
  }

  async listSessions(): Promise<readonly DebugSessionSnapshot[]> {
    return invokeCommand<DebugSessionSnapshot[]>('debug_list_sessions');
  }

  async getSessionSnapshot(sessionId: string, threadId?: number): Promise<DebugSessionSnapshot> {
    return invokeCommand<DebugSessionSnapshot>('debug_get_session_snapshot', {
      sessionId,
      threadId: threadId ?? null,
    });
  }

  async buildZeroConfigLaunch(request: ZeroConfigLaunchRequest): Promise<LaunchConfiguration> {
    return invokeCommand<LaunchConfiguration>('debug_build_zero_config_launch', { request });
  }

  async setExceptionBreakpoints(sessionId: string, filters: readonly string[]): Promise<void> {
    await invokeCommand<void>('debug_set_exception_breakpoints', {
      sessionId,
      filters: [...filters],
    });
  }

  async controlSession(
    sessionId: string,
    action: DebugControlAction,
    threadId?: number,
  ): Promise<DebugSessionSnapshot> {
    return invokeCommand<DebugSessionSnapshot>('debug_control_session', {
      sessionId,
      action,
      threadId: threadId ?? null,
    });
  }

  async syncBreakpoints(
    sessionId: string | null,
    filePath: string,
    breakpoints: readonly BreakpointSpec[],
  ): Promise<readonly BreakpointSpec[]> {
    return invokeCommand<BreakpointSpec[]>('debug_sync_breakpoints', {
      sessionId: sessionId ?? null,
      filePath,
      breakpoints: [...breakpoints],
    });
  }

  async getScopes(sessionId: string, frameId: number): Promise<readonly DebugScope[]> {
    return invokeCommand<DebugScope[]>('debug_get_scopes', { sessionId, frameId });
  }

  async getVariables(
    sessionId: string,
    variablesReference: number,
  ): Promise<readonly DebugVariable[]> {
    return invokeCommand<DebugVariable[]>('debug_get_variables', {
      sessionId,
      variablesReference,
    });
  }

  async setVariable(
    sessionId: string,
    variablesReference: number,
    name: string,
    value: string,
  ): Promise<DebugVariable> {
    return invokeCommand<DebugVariable>('debug_set_variable', {
      sessionId,
      variablesReference,
      name,
      value,
    });
  }

  async evaluate(
    sessionId: string,
    expression: string,
    frameId?: number,
    context?: DebugEvaluateContext,
  ): Promise<WatchEvaluationResult> {
    return invokeCommand<WatchEvaluationResult>('debug_evaluate', {
      sessionId,
      expression,
      frameId: frameId ?? null,
      context: context ?? 'repl',
    });
  }

  async getInlineValues(
    sessionId: string,
    filePath: string,
    activeLine: number,
  ): Promise<readonly InlineDebugValue[]> {
    return invokeCommand<InlineDebugValue[]>('debug_get_inline_values', {
      sessionId,
      filePath,
      activeLine,
    });
  }

  async drainConsoleEntries(sessionId: string): Promise<readonly DebugConsoleEntry[]> {
    return invokeCommand<DebugConsoleEntry[]>('debug_drain_console', { sessionId });
  }

  async disassemble(
    sessionId: string,
    memoryReference: string,
    instructionCount?: number,
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_disassemble', {
      sessionId,
      memoryReference,
      offset: 0,
      instructionOffset: 0,
      instructionCount: instructionCount ?? 32,
    });
  }

  async readMemory(
    sessionId: string,
    memoryReference: string,
    count?: number,
  ): Promise<Record<string, unknown>> {
    return invokeCommand<Record<string, unknown>>('debug_read_memory', {
      sessionId,
      memoryReference,
      offset: 0,
      count: count ?? 256,
    });
  }

  async writeMemory(
    sessionId: string,
    memoryReference: string,
    bytes: readonly number[],
  ): Promise<number> {
    return invokeCommand<number>('debug_write_memory', {
      sessionId,
      memoryReference,
      offset: 0,
      bytes: [...bytes],
    });
  }

  async loadedSources(sessionId: string): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_loaded_sources', { sessionId });
  }

  async saveLaunchConfigs(
    workspaceRoot: string,
    configFile: {
      readonly version: string;
      readonly configurations: readonly LaunchConfiguration[];
    },
  ): Promise<string> {
    return invokeCommand<string>('debug_save_launch_configs', {
      workspaceRoot,
      configFile,
    });
  }

  async setFunctionBreakpoints(
    sessionId: string,
    breakpoints: readonly {
      readonly name: string;
      readonly condition?: string | null;
      readonly hitCondition?: string | null;
    }[],
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_set_function_breakpoints', {
      sessionId,
      breakpoints: [...breakpoints],
    });
  }

  async dataBreakpointInfo(
    sessionId: string,
    name: string,
    variablesReference?: number,
    frameId?: number,
  ): Promise<Record<string, unknown>> {
    return invokeCommand<Record<string, unknown>>('debug_data_breakpoint_info', {
      sessionId,
      variablesReference: variablesReference ?? null,
      name,
      frameId: frameId ?? null,
    });
  }

  async setDataBreakpoints(
    sessionId: string,
    breakpoints: readonly { readonly dataId: string; readonly accessType?: string }[],
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_set_data_breakpoints', {
      sessionId,
      breakpoints: [...breakpoints],
    });
  }

  async stepInTargets(
    sessionId: string,
    frameId: number,
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_step_in_targets', {
      sessionId,
      frameId,
    });
  }

  async gotoTargets(
    sessionId: string,
    sourcePath: string,
    line: number,
    column?: number,
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_goto_targets', {
      sessionId,
      sourcePath,
      line,
      column: column ?? null,
    });
  }

  async gotoTarget(sessionId: string, threadId: number, targetId: number): Promise<void> {
    await invokeCommand<void>('debug_goto', { sessionId, threadId, targetId });
  }
}

export function createDebugBackend(): DebugBackendApi {
  return isDesktopRuntime() ? new TauriDebugBackend() : new BrowserDebugBackendFake();
}
