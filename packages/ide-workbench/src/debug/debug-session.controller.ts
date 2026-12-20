import { Signal, WritableSignal } from '@angular/core';
import {
  BreakpointGroup,
  BreakpointSpec,
  CompoundLaunchConfiguration,
  DebugAdapterInstallProgress,
  DebugAdapterInstallResult,
  DebugAdapterRegistryStatus,
  DebugBackendApi,
  DebugConsoleEntry,
  DebugEvent,
  DebugScope,
  DebugSessionSnapshot,
  DebugSessionState,
  DebugStackFrame,
  DebugThread,
  DebugVariable,
  DetectedDebugAdapter,
  ExceptionBreakpointFilter,
  InlineDebugValue,
  LaunchConfiguration,
  LoadedLaunchConfig,
} from './debug.models';
import {
  buildZeroConfigCargoLaunch,
  buildZeroConfigFileLaunch,
  buildZeroConfigNpmScriptLaunch,
  buildZeroConfigTestLaunch,
  formatDebugFileName,
} from './debug-formatters';

export interface DebugSessionPort {
  readonly api: DebugBackendApi;
  readonly isDesktopRuntime: Signal<boolean>;
  readonly usingBrowserFake: Signal<boolean>;
  readonly isPaused: Signal<boolean>;
  readonly loading: WritableSignal<boolean>;
  readonly errorMessage: WritableSignal<string | null>;
  readonly adapters: WritableSignal<readonly DetectedDebugAdapter[]>;
  readonly adapterRegistry: WritableSignal<readonly DebugAdapterRegistryStatus[]>;
  readonly installingAdapterId: WritableSignal<string | null>;
  readonly installProgress: WritableSignal<DebugAdapterInstallProgress | null>;
  readonly launchConfigs: WritableSignal<readonly LoadedLaunchConfig[]>;
  readonly launchCompounds: WritableSignal<readonly CompoundLaunchConfiguration[]>;
  readonly selectedConfigName: WritableSignal<string>;
  readonly sessions: WritableSignal<ReadonlyMap<string, DebugSessionSnapshot>>;
  readonly sessionId: WritableSignal<string | null>;
  readonly sessionState: WritableSignal<DebugSessionState>;
  readonly stopReason: WritableSignal<string | null>;
  readonly activeFile: WritableSignal<string | null>;
  readonly activeLine: WritableSignal<number | null>;
  readonly threads: WritableSignal<readonly DebugThread[]>;
  readonly activeThreadId: WritableSignal<number | null>;
  readonly stackFrames: WritableSignal<readonly DebugStackFrame[]>;
  readonly activeFrameId: WritableSignal<number | null>;
  readonly scopes: WritableSignal<readonly DebugScope[]>;
  readonly variablesByRef: WritableSignal<ReadonlyMap<number, readonly DebugVariable[]>>;
  readonly expandedVarRefs: WritableSignal<ReadonlySet<number>>;
  readonly inlineValues: WritableSignal<readonly InlineDebugValue[]>;
  readonly breakpoints: WritableSignal<readonly BreakpointSpec[]>;
  readonly breakpointGroups: WritableSignal<readonly BreakpointGroup[]>;
  readonly breakpointsMuted: WritableSignal<boolean>;
  readonly exceptionFilters: WritableSignal<readonly ExceptionBreakpointFilter[]>;
  readonly consoleEntries: WritableSignal<readonly DebugConsoleEntry[]>;
  readonly compoundStopAllGroups: Set<string>[];

  getInitialized(): boolean;
  setInitialized(v: boolean): void;
  getLastWorkspaceRoot(): string | undefined;
  setLastWorkspaceRoot(root: string | undefined): void;
  nextConsoleId(prefix: string): string;
  appendConsoleEntry(
    kind: DebugConsoleEntry['kind'],
    text: string,
    source?: string | null,
    line?: number | null,
    varType?: string | null,
    variablesReference?: number,
  ): void;
  refreshWatches(): Promise<void>;
  start(configOverride?: LaunchConfiguration, activeFile?: string | null): Promise<void>;
}

export function upsertSessionOp(port: DebugSessionPort, snapshot: DebugSessionSnapshot): void {
  port.sessions.update((prev) => {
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

export function removeSessionFromTreeOp(port: DebugSessionPort, sessionId: string): void {
  port.sessions.update((prev) => {
    const next = new Map(prev);
    const removed = next.get(sessionId);
    next.delete(sessionId);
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

function resolveRootSessionId(port: DebugSessionPort, sessionId: string): string {
  const map = port.sessions();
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

function takeCompoundStopAllSiblings(port: DebugSessionPort, sessionId: string): string[] {
  const rootId = resolveRootSessionId(port, sessionId);
  const siblings = new Set<string>();
  for (let i = port.compoundStopAllGroups.length - 1; i >= 0; i--) {
    const group = port.compoundStopAllGroups[i];
    if (group && (group.has(sessionId) || group.has(rootId))) {
      port.compoundStopAllGroups.splice(i, 1);
      for (const memberId of group) {
        if (memberId !== sessionId && memberId !== rootId) {
          siblings.add(memberId);
        }
      }
    }
  }
  return [...siblings];
}

export async function initializeDebugOp(
  port: DebugSessionPort,
  workspaceRoot?: string,
): Promise<void> {
  const normalizedRoot = workspaceRoot?.trim() || undefined;
  if (port.getInitialized() && normalizedRoot === port.getLastWorkspaceRoot()) {
    return;
  }
  const workspaceChanged = normalizedRoot !== port.getLastWorkspaceRoot();
  if (workspaceChanged) {
    port.selectedConfigName.set('');
    port.sessions.set(new Map());
    port.sessionId.set(null);
    port.sessionState.set('idle');
    port.stopReason.set(null);
    port.activeFile.set(null);
    port.activeLine.set(null);
    port.threads.set([]);
    port.activeThreadId.set(null);
    port.stackFrames.set([]);
    port.activeFrameId.set(null);
    port.scopes.set([]);
    port.variablesByRef.set(new Map());
    port.inlineValues.set([]);
  }
  port.setLastWorkspaceRoot(normalizedRoot);
  if (!normalizedRoot && !port.usingBrowserFake()) {
    port.adapters.set([]);
    port.launchConfigs.set([]);
    port.launchCompounds.set([]);
    port.setInitialized(false);
    return;
  }
  port.loading.set(true);
  port.errorMessage.set(null);
  try {
    const [detected, launchWorkspace, registry] = await Promise.all([
      port.api.detectAdapters(normalizedRoot),
      port.api.loadLaunchConfigs(normalizedRoot),
      port.api.listAdapterRegistry
        ? port.api.listAdapterRegistry(normalizedRoot).catch(() => [])
        : Promise.resolve([]),
    ]);
    if (port.getLastWorkspaceRoot() !== normalizedRoot) {
      return;
    }
    const isDesktop = port.isDesktopRuntime();
    const filteredAdapters = isDesktop
      ? detected.filter((adapter) => adapter.kind !== 'mock')
      : detected;
    const filteredEntries = isDesktop
      ? launchWorkspace.entries.filter((entry) => entry.config.type.trim().toLowerCase() !== 'mock')
      : launchWorkspace.entries;
    port.adapters.set(filteredAdapters);
    port.adapterRegistry.set(registry);
    port.launchConfigs.set(filteredEntries);
    port.launchCompounds.set(launchWorkspace.compounds ?? []);
    if (
      filteredEntries.length > 0 &&
      !filteredEntries.some((entry) => entry.config.name === port.selectedConfigName())
    ) {
      port.selectedConfigName.set(filteredEntries[0]?.config.name ?? '');
    }
    port.setInitialized(true);
  } catch (err: unknown) {
    port.errorMessage.set(err instanceof Error ? err.message : 'Failed to initialize debugger.');
  } finally {
    port.loading.set(false);
  }
}

export async function loadAdapterRegistryOp(
  port: DebugSessionPort,
  workspaceRoot?: string,
): Promise<void> {
  if (!port.api.listAdapterRegistry) {
    return;
  }
  const root = workspaceRoot?.trim() || port.getLastWorkspaceRoot();
  try {
    const [registry, detected] = await Promise.all([
      port.api.listAdapterRegistry(root),
      port.api.detectAdapters(root),
    ]);
    port.adapterRegistry.set(registry);
    const isDesktop = port.isDesktopRuntime();
    port.adapters.set(isDesktop ? detected.filter((a) => a.kind !== 'mock') : detected);
  } catch (err: unknown) {
    port.errorMessage.set(
      err instanceof Error ? err.message : 'Failed to refresh debug adapter registry.',
    );
  }
}

export async function installAdapterOp(
  port: DebugSessionPort,
  adapterId: string,
  confirmed: boolean,
): Promise<DebugAdapterInstallResult | null> {
  if (!port.api.installAdapter) {
    port.errorMessage.set('Adapter installation is only supported in the desktop IDE.');
    return null;
  }
  if (!confirmed) {
    port.errorMessage.set('Debug adapter installation requires explicit confirmation.');
    return null;
  }
  port.installingAdapterId.set(adapterId);
  port.errorMessage.set(null);
  port.installProgress.set({
    adapterId,
    stage: 'downloading',
    bytesDownloaded: 0,
    totalBytes: null,
    message: `Starting verified download for ${adapterId}...`,
  });
  try {
    const result = await port.api.installAdapter(
      adapterId,
      true,
      port.getLastWorkspaceRoot(),
      (progress) => {
        port.installProgress.set(progress);
      },
    );
    port.appendConsoleEntry(
      'system',
      `Installed debug adapter ${result.adapterId} v${result.version} (SHA-256 verified).`,
    );
    await loadAdapterRegistryOp(port, port.getLastWorkspaceRoot());
    return result;
  } catch (err: unknown) {
    const msg = err instanceof Error ? err.message : `Failed to install adapter '${adapterId}'.`;
    port.errorMessage.set(msg);
    return null;
  } finally {
    port.installingAdapterId.set(null);
  }
}

export async function uninstallAdapterOp(
  port: DebugSessionPort,
  adapterId: string,
): Promise<boolean> {
  if (!port.api.uninstallAdapter) {
    return false;
  }
  port.errorMessage.set(null);
  try {
    const removed = await port.api.uninstallAdapter(adapterId, port.getLastWorkspaceRoot());
    if (removed) {
      port.appendConsoleEntry('system', `Removed IDE-managed debug adapter '${adapterId}'.`);
    }
    await loadAdapterRegistryOp(port, port.getLastWorkspaceRoot());
    return removed;
  } catch (err: unknown) {
    port.errorMessage.set(
      err instanceof Error ? err.message : `Failed to uninstall adapter '${adapterId}'.`,
    );
    return false;
  }
}

export async function startSingleSessionOp(
  port: DebugSessionPort,
  config: LaunchConfiguration,
  activeFile?: string | null,
): Promise<string | null> {
  port.loading.set(true);
  port.errorMessage.set(null);
  port.sessionState.set('initializing');
  try {
    const effectiveBps = computeEffectiveBreakpointsOp(port);
    const enabledExceptionFilters = port
      .exceptionFilters()
      .filter((f) => f.enabled)
      .map((f) => f.filter);
    const snapshot = await port.api.startSession(
      config,
      effectiveBps,
      port.getLastWorkspaceRoot(),
      (event) => handleStreamedDebugEventOp(port, event),
      {
        activeFile: activeFile ?? null,
        exceptionFilters: enabledExceptionFilters,
      },
    );
    upsertSessionOp(port, snapshot);
    if (port.api.listSessions) {
      const activeList = await port.api.listSessions().catch(() => []);
      for (const item of activeList) {
        upsertSessionOp(port, item);
      }
    }
    const currentSid = port.sessionId();
    const currentSession = currentSid ? port.sessions().get(currentSid) : null;
    const childAlreadyPaused =
      currentSession?.parentSessionId === snapshot.sessionId &&
      (port.sessionState() === 'paused' || currentSession.state === 'paused');
    if (!childAlreadyPaused) {
      const pausedChild = [...port.sessions().values()].find(
        (s) => s.parentSessionId === snapshot.sessionId && s.state === 'paused',
      );
      await applySnapshotOp(port, pausedChild ?? snapshot);
    }
    return snapshot.sessionId;
  } catch (err: unknown) {
    port.sessionState.set('error');
    port.errorMessage.set(err instanceof Error ? err.message : 'Failed to start debug session.');
    return null;
  } finally {
    port.loading.set(false);
  }
}

export async function startCompoundOp(
  port: DebugSessionPort,
  compoundName: string,
  activeFile?: string | null,
): Promise<void> {
  const compound = port.launchCompounds().find((c) => c.name === compoundName);
  if (!compound) {
    port.errorMessage.set(`Compound launch configuration '${compoundName}' not found.`);
    return;
  }
  const entries = port.launchConfigs();
  const startedRootIds: string[] = [];
  for (const cfgName of compound.configurations) {
    const match = entries.find((e) => e.config.name === cfgName);
    if (match) {
      const startedId = await startSingleSessionOp(port, match.config, activeFile);
      if (startedId) {
        startedRootIds.push(startedId);
      }
    }
  }
  if (compound.stopAll && startedRootIds.length > 1) {
    port.compoundStopAllGroups.push(new Set(startedRootIds));
  }
}

export async function selectSessionOp(port: DebugSessionPort, sessionId: string): Promise<void> {
  const existing = port.sessions().get(sessionId);
  if (!existing) {
    return;
  }
  port.sessionId.set(sessionId);
  if (port.api.getSessionSnapshot) {
    try {
      const fresh = await port.api.getSessionSnapshot(sessionId);
      upsertSessionOp(port, fresh);
      await applySnapshotOp(port, fresh);
      return;
    } catch {
      // Fall back to cached snapshot if session just terminated.
    }
  }
  await applySnapshotOp(port, existing);
}

export async function stopSessionOp(
  port: DebugSessionPort,
  targetSessionId?: string,
): Promise<void> {
  const sid = targetSessionId ?? port.sessionId();
  if (!sid) {
    return;
  }
  const siblingRootIds = takeCompoundStopAllSiblings(port, sid);
  port.loading.set(true);
  port.errorMessage.set(null);
  try {
    let lastSnapshot = await port.api.controlSession(sid, 'terminate');
    removeSessionFromTreeOp(port, sid);
    for (const siblingId of siblingRootIds) {
      if (!port.sessions().has(siblingId)) {
        continue;
      }
      try {
        lastSnapshot = await port.api.controlSession(siblingId, 'terminate');
      } catch {
        // Sibling may have already terminated on its own.
      }
      removeSessionFromTreeOp(port, siblingId);
    }
    const remaining = [...port.sessions().values()];
    if (
      remaining.length > 0 &&
      (port.sessionId() === sid || !port.sessions().has(port.sessionId() ?? ''))
    ) {
      const nextSession = remaining[0];
      if (nextSession) {
        await selectSessionOp(port, nextSession.sessionId);
      }
    } else if (remaining.length === 0) {
      await applySnapshotOp(port, lastSnapshot);
    }
  } catch (err: unknown) {
    port.errorMessage.set(err instanceof Error ? err.message : 'Failed to stop debug session.');
  } finally {
    port.loading.set(false);
  }
}

export async function debugCurrentFileOp(
  port: DebugSessionPort,
  filePath: string,
  workspaceRoot?: string,
): Promise<void> {
  const root = workspaceRoot?.trim() || port.getLastWorkspaceRoot() || '';
  const trimmed = filePath.trim();
  if (!trimmed) {
    port.errorMessage.set('Open a source file before starting "Debug Current File".');
    return;
  }
  await initializeDebugOp(port, root || undefined);

  if (port.api.buildZeroConfigLaunch) {
    try {
      const rustConfig = await port.api.buildZeroConfigLaunch({
        kind: 'file',
        workspaceRoot: root,
        filePath: trimmed,
      });
      await port.start(rustConfig, trimmed);
      return;
    } catch (err: unknown) {
      port.errorMessage.set(
        err instanceof Error
          ? err.message
          : `Zero-config debugging is not supported for '${formatDebugFileName(trimmed)}'.`,
      );
      return;
    }
  }

  const config = buildZeroConfigFileLaunch(trimmed, root);
  if (!config) {
    port.errorMessage.set(
      `Zero-config debugging is not supported for '${formatDebugFileName(trimmed)}'.`,
    );
    return;
  }
  await port.start(config, trimmed);
}

export async function debugNpmScriptOp(
  port: DebugSessionPort,
  scriptName: string,
  cwd: string,
  packageManager?: string,
): Promise<void> {
  const root = port.getLastWorkspaceRoot() || cwd;
  await initializeDebugOp(port, root || undefined);
  if (port.api.buildZeroConfigLaunch) {
    try {
      const rustConfig = await port.api.buildZeroConfigLaunch({
        kind: 'npmScript',
        workspaceRoot: cwd || root,
        scriptName,
        packageManager: packageManager ?? null,
      });
      await port.start(rustConfig);
      return;
    } catch (err: unknown) {
      port.errorMessage.set(
        err instanceof Error ? err.message : `Failed to build debug config for '${scriptName}'.`,
      );
      return;
    }
  }
  await port.start(buildZeroConfigNpmScriptLaunch(scriptName, cwd, root, packageManager));
}

export async function debugTestOp(
  port: DebugSessionPort,
  filePath: string,
  testName?: string,
  runnerHint?: string,
  workspaceRoot?: string,
): Promise<void> {
  const root = workspaceRoot?.trim() || port.getLastWorkspaceRoot() || '';
  await initializeDebugOp(port, root || undefined);
  if (port.api.buildZeroConfigLaunch) {
    try {
      const rustConfig = await port.api.buildZeroConfigLaunch({
        kind: 'test',
        workspaceRoot: root,
        filePath,
        testName: testName ?? null,
        runnerHint: runnerHint ?? null,
      });
      await port.start(rustConfig, filePath);
      return;
    } catch (err: unknown) {
      port.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to build debug config for test.',
      );
      return;
    }
  }
  await port.start(buildZeroConfigTestLaunch(filePath, root, testName, runnerHint), filePath);
}

export async function debugCargoOp(
  port: DebugSessionPort,
  mode: 'run' | 'test',
  packageName?: string,
  testName?: string,
  workspaceRoot?: string,
): Promise<void> {
  const root = workspaceRoot?.trim() || port.getLastWorkspaceRoot() || '';
  await initializeDebugOp(port, root || undefined);
  if (port.api.buildZeroConfigLaunch) {
    try {
      const rustConfig = await port.api.buildZeroConfigLaunch({
        kind: 'cargo',
        workspaceRoot: root,
        mode,
        packageName: packageName ?? null,
        testName: testName ?? null,
      });
      await port.start(rustConfig);
      return;
    } catch (err: unknown) {
      port.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to build Cargo debug config.',
      );
      return;
    }
  }
  await port.start(buildZeroConfigCargoLaunch(mode, root, packageName, testName));
}

export function handleStreamedDebugEventOp(port: DebugSessionPort, event: DebugEvent): void {
  if (event.type === 'sessionStarted') {
    upsertSessionOp(port, event.session);
    if (event.session.parentSessionId) {
      port.appendConsoleEntry(
        'system',
        `Attached child session '${event.session.name}' (${event.session.sessionId}).`,
      );
    }
    return;
  }

  if (event.type === 'sessionRemoved') {
    removeSessionFromTreeOp(port, event.sessionId);
    if (port.sessionId() === event.sessionId) {
      const remaining = [...port.sessions().values()];
      if (remaining.length > 0 && remaining[0]) {
        void selectSessionOp(port, remaining[0].sessionId);
      } else {
        port.sessionState.set('terminated');
      }
    }
    return;
  }

  if (event.type === 'capabilitiesChanged') {
    port.sessions.update((prev) => {
      const existing = prev.get(event.sessionId);
      if (!existing) {
        return prev;
      }
      const next = new Map(prev);
      next.set(event.sessionId, { ...existing, capabilities: event.capabilities });
      return next;
    });
    if (event.capabilities.exceptionBreakpointFilters.length > 0) {
      hydrateExceptionFiltersOp(port, event.capabilities.exceptionBreakpointFilters);
    }
    return;
  }

  if (event.type === 'runInTerminal') {
    port.appendConsoleEntry(
      'system',
      `[Terminal] Started '${event.title ?? event.command}' (${event.terminalSessionId}).`,
    );
    return;
  }

  if (event.type === 'breakpoint') {
    port.breakpoints.update((prev) =>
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
    const entry: DebugConsoleEntry = {
      id: port.nextConsoleId('dap-stream'),
      timestamp: new Date().toTimeString().slice(0, 8),
      kind: event.category,
      text,
      source: event.source ?? null,
      line: event.line ?? null,
    };
    port.consoleEntries.update((prev) => [...prev.slice(-499), entry]);
  } else if (event.type === 'stopped') {
    port.sessions.update((prev) => {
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
    if (port.sessionId() !== event.sessionId && !port.isPaused()) {
      port.sessionId.set(event.sessionId);
    }
    if (port.sessionId() === event.sessionId) {
      port.sessionState.set('paused');
      port.stopReason.set(event.reason);
      if (event.threadId !== null && event.threadId !== undefined) {
        port.activeThreadId.set(event.threadId);
      }
      if (port.api.getSessionSnapshot) {
        void port.api
          .getSessionSnapshot(event.sessionId)
          .then((fresh) => {
            upsertSessionOp(port, fresh);
            if (port.sessionId() === fresh.sessionId) {
              return applySnapshotOp(port, fresh);
            }
            return undefined;
          })
          .catch(() => undefined);
      }
    }
  } else if (event.type === 'continued') {
    port.sessions.update((prev) => {
      const existing = prev.get(event.sessionId);
      if (!existing) {
        return prev;
      }
      const next = new Map(prev);
      next.set(event.sessionId, { ...existing, state: 'running', stopReason: null });
      return next;
    });
    if (port.sessionId() === event.sessionId) {
      port.sessionState.set('running');
      port.stopReason.set(null);
    }
  } else if (event.type === 'terminated') {
    port.sessions.update((prev) => {
      const existing = prev.get(event.sessionId);
      if (!existing) {
        return prev;
      }
      const next = new Map(prev);
      next.set(event.sessionId, { ...existing, state: 'terminated' });
      return next;
    });
    if (port.sessionId() === event.sessionId) {
      port.sessionState.set('terminated');
    }
  } else if (event.type === 'stateChanged') {
    port.sessions.update((prev) => {
      const existing = prev.get(event.sessionId);
      if (!existing) {
        return prev;
      }
      const next = new Map(prev);
      next.set(event.sessionId, { ...existing, state: event.state });
      return next;
    });
    if (port.sessionId() === event.sessionId) {
      port.sessionState.set(event.state);
    }
  }
}

export function hydrateExceptionFiltersOp(
  port: DebugSessionPort,
  incoming: readonly ExceptionBreakpointFilter[],
): void {
  const currentById = new Map(port.exceptionFilters().map((f) => [f.filter, f]));
  const merged = incoming.map((item) => {
    const existing = currentById.get(item.filter);
    return existing ? { ...item, enabled: existing.enabled } : item;
  });
  port.exceptionFilters.set(merged);
}

export async function loadScopeVariablesOp(
  port: DebugSessionPort,
  sessionId: string,
  scopes: readonly DebugScope[],
): Promise<void> {
  const nextMap = new Map<number, readonly DebugVariable[]>();
  for (const scope of scopes) {
    const vars = await port.api.getVariables(sessionId, scope.variablesReference);
    nextMap.set(scope.variablesReference, vars);
  }
  for (const expandedRef of port.expandedVarRefs()) {
    if (!nextMap.has(expandedRef)) {
      const children = await port.api.getVariables(sessionId, expandedRef);
      nextMap.set(expandedRef, children);
    }
  }
  port.variablesByRef.set(nextMap);
}

export async function pullBackendConsoleEntriesOp(
  port: DebugSessionPort,
  sessionId: string,
): Promise<void> {
  if (!port.api.drainConsoleEntries) {
    return;
  }
  const entries = await port.api.drainConsoleEntries(sessionId);
  if (entries.length > 0) {
    port.consoleEntries.update((prev) => [...prev, ...entries]);
  }
}

export async function applySnapshotOp(
  port: DebugSessionPort,
  snapshot: DebugSessionSnapshot,
): Promise<void> {
  if (snapshot.state !== 'terminated') {
    upsertSessionOp(port, snapshot);
  } else {
    removeSessionFromTreeOp(port, snapshot.sessionId);
  }
  port.sessionId.set(snapshot.sessionId);
  port.sessionState.set(snapshot.state);
  port.stopReason.set(snapshot.stopReason ?? null);
  port.activeThreadId.set(snapshot.activeThreadId ?? null);
  port.activeFrameId.set(snapshot.activeFrameId ?? null);
  port.activeFile.set(snapshot.activeFile ?? null);
  port.activeLine.set(snapshot.activeLine ?? null);
  port.threads.set(snapshot.threads);
  port.stackFrames.set(snapshot.stackFrames);
  port.scopes.set(snapshot.scopes);
  port.inlineValues.set(snapshot.inlineValues);
  if (snapshot.exceptionFilters.length > 0) {
    hydrateExceptionFiltersOp(port, snapshot.exceptionFilters);
  }
  if (snapshot.state === 'paused' && snapshot.scopes.length > 0) {
    await loadScopeVariablesOp(port, snapshot.sessionId, snapshot.scopes);
    if (snapshot.inlineValues.length === 0 && snapshot.activeFile && snapshot.activeLine) {
      try {
        const inline = await port.api.getInlineValues(
          snapshot.sessionId,
          snapshot.activeFile,
          snapshot.activeLine,
        );
        port.inlineValues.set(inline);
      } catch {
        // Non-fatal if source file cannot be read for inline extraction.
      }
    }
    await port.refreshWatches();
  } else {
    port.variablesByRef.set(new Map());
    port.expandedVarRefs.set(new Set());
    port.inlineValues.set([]);
    await port.refreshWatches();
  }
  await pullBackendConsoleEntriesOp(port, snapshot.sessionId);
}

export function computeEffectiveBreakpointsOp(port: DebugSessionPort): readonly BreakpointSpec[] {
  const muted = port.breakpointsMuted();
  const disabledGroups = new Set(
    port
      .breakpointGroups()
      .filter((g) => !g.enabled)
      .map((g) => g.name),
  );
  return port.breakpoints().map((bp) => ({
    ...bp,
    enabled: !muted && bp.enabled && (!bp.group || !disabledGroups.has(bp.group)),
  }));
}

export async function syncFileBreakpointsOp(
  port: DebugSessionPort,
  filePath: string,
): Promise<void> {
  const effective = computeEffectiveBreakpointsOp(port).filter((bp) => bp.filePath === filePath);
  const verified = await port.api.syncBreakpoints(port.sessionId(), filePath, effective);
  const verifiedById = new Map(verified.map((bp) => [bp.id, bp]));
  port.breakpoints.update((prev) =>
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
