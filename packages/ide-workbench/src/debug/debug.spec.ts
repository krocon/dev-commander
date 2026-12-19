import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { DebugPanelComponent } from './debug-panel.component';
import {
  DebugAdapterRegistryStatus,
  DebugEvent,
  DebugLocationEvent,
  DebugSessionSnapshot,
  EMPTY_DAP_CAPABILITIES,
  LaunchConfiguration,
  resolveBreakpointKind,
} from './debug.models';
import {
  BrowserDebugBackendFake,
  DEFAULT_DEBUG_PROGRAM,
  DebugService,
  interpolateLogpointMessage,
  matchesHitConditionExpression,
} from './debug.service';
import { DEBUG_BACKEND_API, DebugBackendApi } from './debug.models';

describe('Integrated Debugger DAP Frontend (Prompt 025)', () => {
  it('evaluates hit-count conditions, logpoint interpolation, and breakpoint kinds', () => {
    expect(matchesHitConditionExpression(3, '>= 3')).toBe(true);
    expect(matchesHitConditionExpression(2, '>= 3')).toBe(false);
    expect(matchesHitConditionExpression(4, '% 2')).toBe(true);
    expect(matchesHitConditionExpression(3, '% 2')).toBe(false);

    const rendered = interpolateLogpointMessage('User={user.name} total={total}', (key) => {
      if (key === 'user.name') {
        return '"Ada"';
      }
      if (key === 'total') {
        return '64.8';
      }
      return null;
    });
    expect(rendered).toBe('User="Ada" total=64.8');

    expect(
      resolveBreakpointKind({
        id: 'bp-x',
        filePath: DEFAULT_DEBUG_PROGRAM,
        line: 5,
        enabled: true,
        verified: true,
        hitCount: 0,
        logMessage: 'Hello {x}',
      }),
    ).toBe('logpoint');
  });

  it('runs a full simulated DAP lifecycle with stepping, breakpoint groups, inline values, variable edits, watches, and REPL', async () => {
    const fake = new BrowserDebugBackendFake();
    TestBed.configureTestingModule({
      providers: [{ provide: DEBUG_BACKEND_API, useValue: fake }],
    });
    const service = TestBed.inject(DebugService);

    await service.initialize('/workspace');
    expect(service.launchConfigs().some((e) => e.source === 'vsCode')).toBe(true);
    expect(service.selectedLaunchConfig()).not.toBeNull();

    // Start pauses at line 9 (conditional bp `user.id === 42` in Checkout Flow group).
    await service.start();
    expect(service.sessionState()).toBe('paused');
    expect(service.activeFile()).toBe(DEFAULT_DEBUG_PROGRAM);
    expect(service.activeLine()).toBe(9);
    expect(service.inlineValuesForFile(DEFAULT_DEBUG_PROGRAM).length).toBeGreaterThan(0);

    // Step into `applyDiscount` (line 2).
    await service.stepInto();
    expect(service.activeLine()).toBe(2);
    expect(service.stackFrames()[0]?.name).toBe('applyDiscount');

    // Just My Code filters out the library frame.
    const allFrameCount = service.visibleStackFrames().length;
    service.toggleHideLibraryFrames();
    expect(service.visibleStackFrames().length).toBeLessThan(allFrameCount);
    service.toggleHideLibraryFrames();

    // Step out back to `calculateTotal` (line 10), firing logpoint.
    await service.stepOut();
    expect(service.activeLine()).toBe(10);
    expect(service.consoleEntries().some((e) => e.kind === 'logpoint')).toBe(true);

    // Search locals and edit a variable value inline.
    service.setVariableSearchQuery('discounted');
    const localsScope = service.filteredScopeViews()[0];
    expect(localsScope?.variables.some((v) => v.name === 'discounted')).toBe(true);
    service.setVariableSearchQuery('');

    await service.editVariableValue(101, 'discounted', '100');
    const watchEval = await service.evaluateRepl('discounted + 5');
    expect(watchEval?.isError).toBe(false);
    expect(watchEval?.result).toBe('105');

    // Expand `user` child variables.
    await service.toggleVariableExpanded(201);
    expect(
      service
        .variablesByRef()
        .get(201)
        ?.some((v) => v.name === 'name'),
    ).toBe(true);

    // Visual Studio Breakpoint Groups & Mute All.
    const initialActive = service.activeBreakpointCount();
    await service.toggleGroup('Checkout Flow', false);
    expect(service.activeBreakpointCount()).toBeLessThan(initialActive);
    await service.muteAll(true);
    expect(service.activeBreakpointCount()).toBe(0);
    await service.muteAll(false);
    await service.toggleGroup('Checkout Flow', true);
    expect(service.activeBreakpointCount()).toBe(initialActive);

    // Stop session cleanly.
    await service.stop();
    expect(service.sessionState()).toBe('terminated');
    expect(service.activeExecutionLocation()).toBeNull();
  });

  it('renders DebugPanelComponent and emits openLocation when clicking a stack frame', async () => {
    const fake = new BrowserDebugBackendFake();
    TestBed.configureTestingModule({
      imports: [DebugPanelComponent],
      providers: [{ provide: DEBUG_BACKEND_API, useValue: fake }],
    });

    const fixture = TestBed.createComponent(DebugPanelComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    await comp.debug.start();
    fixture.detectChanges();

    const locations: DebugLocationEvent[] = [];
    comp.openLocation.subscribe((loc) => locations.push(loc));

    const topFrame = comp.debug.stackFrames()[0];
    expect(topFrame).toBeDefined();
    if (topFrame) {
      await comp.onSelectFrame(topFrame);
    }

    expect(locations.length).toBe(1);
    expect(locations[0]?.filePath).toBe(DEFAULT_DEBUG_PROGRAM);
    expect(locations[0]?.line).toBe(9);
  });

  it('tracks parent/child session tree, focuses stopped child session, syncs exception filters, and enforces adapter install confirmation', async () => {
    let emitEvent: ((ev: DebugEvent) => void) | undefined;
    const syncedExceptionFilters: string[][] = [];
    const startedConfigs: LaunchConfiguration[] = [];
    const installCalls: { id: string; confirmed: boolean }[] = [];

    const registryEntry: DebugAdapterRegistryStatus = {
      id: 'vscode-js-debug',
      displayName: 'JavaScript / TypeScript Debugger (vscode-js-debug)',
      adapterKinds: ['node', 'browser'],
      languages: ['javascript', 'typescript'],
      version: '1.140.1',
      installedVersion: null,
      license: 'MIT',
      homepage: 'https://github.com/microsoft/vscode-js-debug',
      description: 'Microsoft official DAP server',
      transport: 'tcpServer',
      installed: false,
      managedByIde: false,
      supportsAutoInstall: true,
      downloadUrl: 'https://example.invalid/js-debug.tar.gz',
      downloadSha256: 'a'.repeat(64),
      requiresRuntime: 'node',
      runtimeAvailable: true,
      source: null,
      resolvedCommand: null,
      installHint: 'Install via registry.',
    };

    const parentSnap: DebugSessionSnapshot = {
      sessionId: 'dap-root-1',
      parentSessionId: null,
      childSessionIds: [],
      name: 'Launch TS',
      adapterKind: 'node',
      state: 'running',
      activeThreadId: null,
      activeFrameId: null,
      stopReason: null,
      activeFile: null,
      activeLine: null,
      threads: [],
      stackFrames: [],
      scopes: [],
      breakpoints: [],
      breakpointsMuted: false,
      exceptionFilters: [],
      inlineValues: [],
      capabilities: EMPTY_DAP_CAPABILITIES,
    };

    const childPausedSnap: DebugSessionSnapshot = {
      sessionId: 'dap-child-2',
      parentSessionId: 'dap-root-1',
      childSessionIds: [],
      name: 'Node Target [pid 4242]',
      adapterKind: 'node',
      state: 'paused',
      activeThreadId: 1,
      activeFrameId: 10,
      stopReason: 'breakpoint',
      activeFile: '/ws/src/app.ts',
      activeLine: 7,
      threads: [{ id: 1, name: 'Main', state: 'stopped' }],
      stackFrames: [
        {
          id: 10,
          name: 'compute',
          filePath: '/ws/src/app.ts',
          sourceName: 'app.ts',
          line: 7,
          column: 3,
          isLibrary: false,
          isAsyncBoundary: false,
        },
      ],
      scopes: [{ name: 'Local', variablesReference: 50, expensive: false }],
      breakpoints: [],
      breakpointsMuted: false,
      exceptionFilters: [],
      inlineValues: [],
      capabilities: {
        ...EMPTY_DAP_CAPABILITIES,
        supportsSetVariable: true,
      },
    };

    const desktopApi: DebugBackendApi = {
      isBrowserFake: false,
      detectAdapters: async () => [],
      listAdapterRegistry: async () => [registryEntry],
      installAdapter: async (id, confirmed) => {
        installCalls.push({ id, confirmed });
        return {
          adapterId: id,
          version: '1.140.1',
          sha256: 'a'.repeat(64),
          installDir: '/cfg/debug-adapters/vscode-js-debug/1.140.1',
          entrypoint: '/cfg/debug-adapters/vscode-js-debug/1.140.1/js-debug/src/dapDebugServer.js',
          status: { ...registryEntry, installed: true, managedByIde: true },
        };
      },
      uninstallAdapter: async () => true,
      loadLaunchConfigs: async () => ({
        entries: [
          {
            config: { name: 'Launch TS', type: 'pwa-node', request: 'launch', program: '/ws/a.ts' },
            source: 'vsCode',
            sourcePath: '/ws/.vscode/launch.json',
          },
        ],
        compounds: [{ name: 'Full Stack', configurations: ['Launch TS'], stopAll: true }],
        devCommanderPath: null,
        vscodePath: '/ws/.vscode/launch.json',
      }),
      startSession: async (cfg, _bps, _root, onEvent) => {
        startedConfigs.push(cfg);
        emitEvent = onEvent;
        return parentSnap;
      },
      listSessions: async () => [parentSnap],
      getSessionSnapshot: async (sid) => (sid === 'dap-child-2' ? childPausedSnap : parentSnap),
      setExceptionBreakpoints: async (_sid, filters) => {
        syncedExceptionFilters.push([...filters]);
      },
      controlSession: async () => ({ ...parentSnap, state: 'terminated' }),
      syncBreakpoints: async (_sid, _f, bps) => bps,
      getScopes: async () => childPausedSnap.scopes,
      getVariables: async () => [
        {
          name: 'total',
          value: '42',
          varType: 'number',
          variablesReference: 0,
          changed: false,
          pinned: false,
        },
      ],
      setVariable: async (_sid, _ref, name, value) => ({
        name,
        value,
        varType: 'number',
        variablesReference: 0,
        changed: true,
        pinned: false,
      }),
      evaluate: async (_sid, expr) => ({
        expression: expr,
        result: '42',
        varType: 'number',
        variablesReference: 0,
        isError: false,
      }),
      getInlineValues: async (_sid, filePath, activeLine) => [
        {
          filePath,
          line: activeLine,
          name: 'total',
          value: '42',
          varType: 'number',
          changed: false,
        },
      ],
    };

    TestBed.configureTestingModule({
      imports: [DebugPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: DEBUG_BACKEND_API, useValue: desktopApi },
      ],
    });

    const fixture = TestBed.createComponent(DebugPanelComponent);
    fixture.componentRef.setInput('workspaceRoot', '/ws');
    fixture.detectChanges();
    await fixture.whenStable();

    const comp = fixture.componentInstance;
    const svc = comp.debug;
    await svc.initialize('/ws');
    expect(svc.adapterRegistry().length).toBe(1);
    expect(svc.launchCompounds().length).toBe(1);

    // Start parent session (running), then simulate vscode-js-debug spawning a child session that stops.
    await svc.start();
    expect(svc.sessionTreeNodes().length).toBe(1);

    emitEvent?.({
      type: 'sessionStarted',
      session: { ...childPausedSnap, state: 'running' },
    });
    expect(svc.sessionTreeNodes().map((n) => [n.snapshot.sessionId, n.depth])).toEqual([
      ['dap-root-1', 0],
      ['dap-child-2', 1],
    ]);

    emitEvent?.({
      type: 'stopped',
      sessionId: 'dap-child-2',
      reason: 'breakpoint',
      threadId: 1,
      allThreadsStopped: true,
    });
    await new Promise((r) => setTimeout(r, 10));

    expect(svc.sessionId()).toBe('dap-child-2');
    expect(svc.sessionState()).toBe('paused');
    expect(svc.activeFile()).toBe('/ws/src/app.ts');
    expect(svc.activeLine()).toBe(7);
    expect(svc.inlineValues().length).toBe(1);

    // Toggling exception filter propagates to DAP backend.
    svc.toggleExceptionFilter('all');
    expect(syncedExceptionFilters.at(-1)).toContain('all');

    // Adapter install requires confirmation dialog.
    comp.requestAdapterInstall(registryEntry);
    expect(comp.pendingInstallAdapter()?.id).toBe('vscode-js-debug');
    await comp.confirmAdapterInstall();
    expect(installCalls).toEqual([{ id: 'vscode-js-debug', confirmed: true }]);

    // Zero-config launchers construct valid configs with extra attributes.
    await svc.debugNpmScript('test', '/ws', 'pnpm');
    expect(startedConfigs.at(-1)?.runtimeExecutable).toBe('pnpm');
    expect(startedConfigs.at(-1)?.runtimeArgs).toEqual(['run', 'test']);
    expect(startedConfigs.at(-1)?.extra?.['autoAttachChildProcesses']).toBe(true);
  });

  it('enforces compound stopAll, loads stack trace on selectThread, and delegates zero-config to Rust backend', async () => {
    const terminatedIds: string[] = [];
    const zeroConfigCalls: unknown[] = [];
    const snapshotCalls: Array<{ sid: string; threadId?: number }> = [];
    let sessionSeq = 0;

    const makeSnap = (
      sessionId: string,
      name: string,
      threadId = 1,
      frameName = 'main',
    ): DebugSessionSnapshot => ({
      sessionId,
      parentSessionId: null,
      childSessionIds: [],
      name,
      adapterKind: 'node',
      state: 'paused',
      activeThreadId: threadId,
      activeFrameId: threadId * 10,
      stopReason: 'breakpoint',
      activeFile: '/ws/src/app.ts',
      activeLine: threadId === 2 ? 42 : 7,
      threads: [
        { id: 1, name: 'Main Thread', state: 'stopped' },
        { id: 2, name: 'Worker Thread', state: 'stopped' },
      ],
      stackFrames: [
        {
          id: threadId * 10,
          name: frameName,
          filePath: '/ws/src/app.ts',
          sourceName: 'app.ts',
          line: threadId === 2 ? 42 : 7,
          column: 1,
          isLibrary: false,
          isAsyncBoundary: false,
        },
      ],
      scopes: [
        { name: `Local-T${threadId}`, variablesReference: threadId * 100, expensive: false },
      ],
      breakpoints: [],
      breakpointsMuted: false,
      exceptionFilters: [],
      inlineValues: [],
      capabilities: EMPTY_DAP_CAPABILITIES,
    });

    const api: DebugBackendApi = {
      isBrowserFake: false,
      detectAdapters: async () => [],
      loadLaunchConfigs: async () => ({
        entries: [
          {
            config: {
              name: 'API Server',
              type: 'pwa-node',
              request: 'launch',
              program: '/ws/api.js',
            },
            source: 'vsCode',
            sourcePath: '/ws/.vscode/launch.json',
          },
          {
            config: {
              name: 'Worker',
              type: 'pwa-node',
              request: 'launch',
              program: '/ws/worker.js',
            },
            source: 'vsCode',
            sourcePath: '/ws/.vscode/launch.json',
          },
        ],
        compounds: [
          { name: 'All (stopAll)', configurations: ['API Server', 'Worker'], stopAll: true },
          { name: 'All (independent)', configurations: ['API Server', 'Worker'], stopAll: false },
        ],
      }),
      startSession: async (cfg) => {
        sessionSeq += 1;
        return makeSnap(`sess-${sessionSeq}`, cfg.name, 1, `${cfg.name}:main`);
      },
      getSessionSnapshot: async (sid, threadId) => {
        snapshotCalls.push({ sid, threadId });
        return makeSnap(sid, sid, threadId ?? 1, threadId === 2 ? 'workerLoop' : 'main');
      },
      controlSession: async (sid, action) => {
        if (action === 'terminate') {
          terminatedIds.push(sid);
        }
        return { ...makeSnap(sid, sid), state: 'terminated' };
      },
      syncBreakpoints: async (_sid, _f, bps) => bps,
      getScopes: async (_sid, frameId) => [
        { name: `Scope-${frameId}`, variablesReference: frameId * 10, expensive: false },
      ],
      getVariables: async () => [],
      setVariable: async () => {
        throw new Error('not called');
      },
      evaluate: async () => ({
        expression: '',
        result: '',
        variablesReference: 0,
        isError: false,
      }),
      getInlineValues: async () => [],
      buildZeroConfigLaunch: async (request) => {
        zeroConfigCalls.push(request);
        return {
          name: `Rust ZeroConfig (${request.kind})`,
          type: 'pwa-node',
          request: 'launch',
          program: '/ws/src/app.ts',
          runtimeExecutable: '/ws/node_modules/.bin/tsx',
        };
      },
    };

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: DEBUG_BACKEND_API, useValue: api },
      ],
    });
    const svc = TestBed.inject(DebugService);
    await svc.initialize('/ws');

    // 1. Compound with stopAll: true stops both sibling sessions when one stops
    await svc.startCompound('All (stopAll)');
    expect(svc.sessions().size).toBe(2);

    // 2. Selecting thread 2 fetches thread 2's stack frames & scopes via getSessionSnapshot(sid, 2)
    await svc.selectThread(2);
    expect(snapshotCalls.at(-1)).toEqual({ sid: 'sess-2', threadId: 2 });
    expect(svc.activeThreadId()).toBe(2);
    expect(svc.activeLine()).toBe(42);
    expect(svc.stackFrames()[0]?.name).toBe('workerLoop');

    await svc.stopSession('sess-2');
    expect(terminatedIds).toEqual(['sess-2', 'sess-1']);
    expect(svc.sessions().size).toBe(0);

    // 3. Compound with stopAll: false only stops the single targeted session
    terminatedIds.length = 0;
    await svc.startCompound('All (independent)');
    expect(svc.sessions().size).toBe(2);
    await svc.stopSession('sess-4');
    expect(terminatedIds).toEqual(['sess-4']);
    expect(svc.sessions().size).toBe(1);
    await svc.stopSession('sess-3');

    // 4. Zero-config entry points delegate to Rust `buildZeroConfigLaunch` as Single Source of Truth
    await svc.debugCurrentFile('/ws/src/app.ts', '/ws');
    await svc.debugNpmScript('dev', '/ws');
    await svc.debugTest('/ws/src/math.spec.ts', 'adds', 'vitest', '/ws');
    await svc.debugCargo('test', 'dc-debug', 'my_test', '/ws');
    expect(zeroConfigCalls).toEqual([
      { kind: 'file', workspaceRoot: '/ws', filePath: '/ws/src/app.ts' },
      { kind: 'npmScript', workspaceRoot: '/ws', scriptName: 'dev', packageManager: null },
      {
        kind: 'test',
        workspaceRoot: '/ws',
        filePath: '/ws/src/math.spec.ts',
        testName: 'adds',
        runnerHint: 'vitest',
      },
      {
        kind: 'cargo',
        workspaceRoot: '/ws',
        mode: 'test',
        packageName: 'dc-debug',
        testName: 'my_test',
      },
    ]);
  });

  it('keeps focus on a child session that pauses before root startSession RPC resolves', async () => {
    const rootRunningSnap: DebugSessionSnapshot = {
      sessionId: 'root-1',
      parentSessionId: null,
      childSessionIds: ['child-2'],
      name: 'VSCode TS SourceMap Launch',
      adapterKind: 'node',
      state: 'running',
      activeThreadId: null,
      activeFrameId: null,
      stopReason: null,
      activeFile: null,
      activeLine: null,
      threads: [],
      stackFrames: [],
      scopes: [],
      breakpoints: [],
      breakpointsMuted: false,
      exceptionFilters: [],
      inlineValues: [],
      capabilities: EMPTY_DAP_CAPABILITIES,
    };
    const childPausedSnap: DebugSessionSnapshot = {
      ...rootRunningSnap,
      sessionId: 'child-2',
      parentSessionId: 'root-1',
      childSessionIds: [],
      name: 'debug-ts-target.js [1234]',
      state: 'paused',
      activeThreadId: 0,
      activeFrameId: 1,
      stopReason: 'breakpoint',
      activeFile: '/ws/src/debug-ts-target.ts',
      activeLine: 3,
      threads: [{ id: 0, name: 'Main', state: 'stopped' }],
      stackFrames: [
        {
          id: 1,
          name: 'calculateDoubleSum',
          filePath: '/ws/src/debug-ts-target.ts',
          sourceName: 'debug-ts-target.ts',
          line: 3,
          column: 3,
          isLibrary: false,
          isAsyncBoundary: false,
        },
      ],
      scopes: [{ name: 'Local', variablesReference: 10, expensive: false }],
    };

    const api: DebugBackendApi = {
      isBrowserFake: false,
      detectAdapters: async () => [],
      loadLaunchConfigs: async () => ({ entries: [], compounds: [] }),
      startSession: async (_cfg, _bps, _root, onEvent) => {
        // Simulate vscode-js-debug spawning and pausing the child BEFORE the root RPC returns.
        onEvent?.({ type: 'sessionStarted', session: { ...childPausedSnap, state: 'running' } });
        onEvent?.({
          type: 'stopped',
          sessionId: 'child-2',
          reason: 'breakpoint',
          threadId: 0,
          allThreadsStopped: false,
        });
        await new Promise((r) => setTimeout(r, 15));
        return rootRunningSnap;
      },
      listSessions: async () => [rootRunningSnap, childPausedSnap],
      getSessionSnapshot: async (sid) => (sid === 'child-2' ? childPausedSnap : rootRunningSnap),
      controlSession: async () => ({ ...rootRunningSnap, state: 'terminated' }),
      syncBreakpoints: async (_sid, _f, bps) => bps,
      getScopes: async () => [],
      getVariables: async () => [],
      setVariable: async () => {
        throw new Error('not called');
      },
      evaluate: async () => ({
        expression: '',
        result: '',
        variablesReference: 0,
        isError: false,
      }),
      getInlineValues: async () => [],
    };

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: DEBUG_BACKEND_API, useValue: api },
      ],
    });
    const svc = TestBed.inject(DebugService);
    await svc.start({ name: 'VSCode TS SourceMap Launch', type: 'node', request: 'launch' });

    expect(svc.sessionId()).toBe('child-2');
    expect(svc.isPaused()).toBe(true);
    expect(svc.loading()).toBe(false);
    expect(svc.activeLine()).toBe(3);
  });

  it('removes a session from sessions() when continue() returns a terminated snapshot', async () => {
    const pausedSnap: DebugSessionSnapshot = {
      sessionId: 'sess-term-1',
      parentSessionId: null,
      childSessionIds: [],
      name: 'Node Terminate Check',
      adapterKind: 'node',
      state: 'paused',
      activeThreadId: 1,
      activeFrameId: 1,
      stopReason: 'breakpoint',
      activeFile: '/ws/src/app.ts',
      activeLine: 10,
      threads: [{ id: 1, name: 'Main', state: 'stopped' }],
      stackFrames: [
        {
          id: 1,
          name: 'main',
          filePath: '/ws/src/app.ts',
          sourceName: 'app.ts',
          line: 10,
          column: 1,
          isLibrary: false,
          isAsyncBoundary: false,
        },
      ],
      scopes: [],
      breakpoints: [],
      breakpointsMuted: false,
      exceptionFilters: [],
      inlineValues: [],
      capabilities: EMPTY_DAP_CAPABILITIES,
    };

    const api: DebugBackendApi = {
      isBrowserFake: false,
      detectAdapters: async () => [],
      loadLaunchConfigs: async () => ({ entries: [], compounds: [] }),
      startSession: async () => pausedSnap,
      listSessions: async () => [pausedSnap],
      getSessionSnapshot: async () => pausedSnap,
      controlSession: async (_sid, action) =>
        action === 'continue'
          ? {
              ...pausedSnap,
              state: 'terminated',
              stopReason: null,
              activeThreadId: null,
              activeFrameId: null,
              activeFile: null,
              activeLine: null,
              threads: [],
              stackFrames: [],
              scopes: [],
            }
          : pausedSnap,
      syncBreakpoints: async (_sid, _f, bps) => bps,
      getScopes: async () => [],
      getVariables: async () => [],
      setVariable: async () => {
        throw new Error('not called');
      },
      evaluate: async () => ({
        expression: '',
        result: '',
        variablesReference: 0,
        isError: false,
      }),
      getInlineValues: async () => [],
    };

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: DEBUG_BACKEND_API, useValue: api },
      ],
    });
    const svc = TestBed.inject(DebugService);
    await svc.start({ name: 'Node Terminate Check', type: 'node', request: 'launch' });

    expect(svc.sessions().has('sess-term-1')).toBe(true);
    expect(svc.isPaused()).toBe(true);

    await svc.continue();

    expect(svc.sessionState()).toBe('terminated');
    expect(svc.sessions().has('sess-term-1')).toBe(false);
    expect(svc.sessions().size).toBe(0);
  });
});
