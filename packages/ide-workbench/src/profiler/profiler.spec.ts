import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { ProfilerPanelComponent } from './profiler-panel.component';
import { ProfilerService } from './profiler.service';
import {
  BackendCpuProfileReport,
  PROFILER_BACKEND_API,
  ProfilerBackendApi,
} from './profiler.models';
import { DEBUG_BACKEND_API, DebugBackendApi, EMPTY_DAP_CAPABILITIES } from '../debug/debug.models';
import { DebugService } from '../debug/debug.service';

function createSampleCpuReport(): BackendCpuProfileReport {
  return {
    sourceKind: 'v8CpuProfile',
    title: 'e2e-trace.cpuprofile',
    totalUs: 100_000,
    totalSamples: 100,
    maxDepth: 2,
    frameCount: 3,
    root: {
      id: 0,
      name: '(root)',
      category: 'runtime',
      selfUs: 0,
      totalUs: 100_000,
      sampleCount: 100,
      depth: 0,
      startRatio: 0,
      widthRatio: 1,
      children: [
        {
          id: 1,
          name: 'renderViewport',
          filePath: 'packages/super-editor/src/super-editor.component.ts',
          line: 412,
          category: 'app',
          selfUs: 20_000,
          totalUs: 70_000,
          sampleCount: 70,
          depth: 1,
          startRatio: 0,
          widthRatio: 0.7,
          children: [
            {
              id: 2,
              name: 'ropeSliceTokens',
              filePath: 'crates/dc-editor-core/src/viewport.rs',
              line: 88,
              category: 'rust',
              selfUs: 50_000,
              totalUs: 50_000,
              sampleCount: 50,
              depth: 2,
              startRatio: 0,
              widthRatio: 0.5,
              children: [],
            },
          ],
        },
      ],
    },
  };
}

function createFakeProfilerBackend(): ProfilerBackendApi {
  const cpuReport = createSampleCpuReport();
  return {
    loadCpuProfileFile: async () => cpuReport,
    compareCpuProfileFiles: async () => [
      {
        name: 'ropeSliceTokens',
        filePath: 'crates/dc-editor-core/src/viewport.rs',
        beforeUs: 60_000,
        afterUs: 50_000,
        deltaUs: -10_000,
        deltaPct: -16.7,
        beforePct: 60,
        afterPct: 50,
      },
    ],
    loadHeapSnapshotFile: async () => ({
      title: 'heap.heapsnapshot',
      totalNodes: 1_200,
      totalShallowBytes: 5_000_000,
      totalRetainedBytes: 8_000_000,
      constructors: [
        {
          constructorName: 'ViewportFrame',
          shallowBytes: 1_200_000,
          retainedBytes: 2_400_000,
          objectCount: 400,
        },
      ],
    }),
    compareHeapSnapshotFiles: async () => [
      {
        id: 'hd-1',
        constructorName: 'ViewportFrame',
        category: 'object',
        snapshotACount: 280,
        snapshotBCount: 400,
        countDelta: 120,
        shallowSizeKb: 512,
        retainedSizeKb: 2_344,
        retainedDeltaKb: 512,
        leakSuspect: true,
        filePath: '/tmp/ws/packages/super-editor/src/super-editor.component.ts',
        relPath: 'packages/super-editor/src/super-editor.component.ts',
        line: 412,
      },
      {
        id: 'hd-2',
        constructorName: 'String',
        category: 'string',
        snapshotACount: 200,
        snapshotBCount: 196,
        countDelta: -4,
        shallowSizeKb: 64,
        retainedSizeKb: 100,
        retainedDeltaKb: -1,
        leakSuspect: false,
        filePath: '/tmp/ws/src/app.ts',
        relPath: 'src/app.ts',
        line: 10,
      },
    ],
    captureV8CpuProfile: async () => cpuReport,
    captureV8HeapSnapshot: async () => ({
      title: 'live.heapsnapshot',
      totalNodes: 800,
      totalShallowBytes: 2_000_000,
      totalRetainedBytes: 3_000_000,
      constructors: [],
    }),
    detectNativeProfilers: async () => [
      {
        id: 'sample',
        name: 'macOS sample',
        command: 'sample',
        available: true,
        resolvedPath: '/usr/bin/sample',
        description: 'Native macOS sampling profiler',
      },
    ],
    listAttachableProcesses: async () => [
      {
        pid: 9012,
        name: 'node',
        commandLine: 'node --inspect src/server.mjs',
        runtime: 'Node',
        debugPort: 9229,
        cpuPct: 4.2,
        memoryMb: 92,
        requiresElevatedPermission: false,
      },
    ],
    getIdeSelfProfile: async () => ({
      totalColdStartMs: 410,
      startupPhases: [
        {
          phase: 'Tauri Boot',
          startMs: 0,
          durationMs: 140,
          budgetMs: 250,
          withinBudget: true,
        },
      ],
      overallIpcP50Ms: 1.2,
      overallIpcP95Ms: 4.5,
      overallIpcP99Ms: 9.8,
      editorFrameBudget: { avgFrameMs: 4.1, p95FrameMs: 8.2, budgetMs: 16.6 },
    }),
    recordEditorFrame: async () => undefined,
    resetIdeSelfProfile: async () => ({
      totalColdStartMs: 410,
      startupPhases: [],
      overallIpcP50Ms: 0,
      overallIpcP95Ms: 0,
      overallIpcP99Ms: 0,
      editorFrameBudget: { avgFrameMs: 0, p95FrameMs: 0, budgetMs: 16.6 },
    }),
  };
}

describe('Performance Profiler, Flamegraph, Heap Delta & Advanced Debug (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('starts empty on Desktop, loads real CPU/Heap profiles via backend, and supports zoom, search, diff, and leak filters', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PROFILER_BACKEND_API, useValue: createFakeProfilerBackend() },
      ],
    });

    const service = TestBed.inject(ProfilerService);
    expect(service.frames()).toEqual([]);
    expect(service.attachProcesses()).toEqual([]);

    await service.openCpuProfileFile('/tmp/e2e-trace.cpuprofile');
    expect(service.frames().length).toBe(3);

    const editorFrame = service.frames().find((f) => f.name === 'renderViewport');
    expect(editorFrame).toBeDefined();
    if (editorFrame) {
      service.zoomToFrame(editorFrame.id);
      expect(service.zoomedFrameId()).toBe(editorFrame.id);
      expect(service.visibleFrames().every((f) => f.depth >= 1)).toBe(true);
    }

    service.setSearchQuery('rope');
    expect(service.matchedFrameIds().size).toBe(1);
    expect(service.matchedTotalPct()).toBeGreaterThan(0);

    service.resetZoom();
    expect(service.zoomedFrameId()).toBeNull();

    await service.compareCpuProfileFiles('/tmp/a.cpuprofile', '/tmp/b.cpuprofile');
    expect(service.diffMode()).toBe(true);
    expect(service.diffEntries().length).toBe(1);

    await service.compareHeapSnapshotFiles('/tmp/a.heapsnapshot', '/tmp/b.heapsnapshot');
    service.toggleLeakOnlyFilter();
    expect(service.filteredHeapDeltas().map((d) => d.constructorName)).toEqual(['ViewportFrame']);
  });

  it('hydrates live OS attach processes and IDE self-profile metrics and hides fake stepping on Desktop', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PROFILER_BACKEND_API, useValue: createFakeProfilerBackend() },
      ],
    });

    const service = TestBed.inject(ProfilerService);
    await service.hydrateDesktop();

    expect(service.attachProcesses().map((p) => p.pid)).toEqual([9012]);
    const attached = service.attachToPid(9012);
    expect(attached?.name).toBe('node');
    expect(attached?.pid).toBe(9012);
    // Desktop runtime does not fabricate local attach or fake disassembly stepping
    expect(service.attachedPid()).toBeNull();
    expect(service.totalStartupMs()).toBe(140);
    expect(service.stepInstruction()).toBeNull();
  });

  it('renders <dc-profiler-panel> safely in jsdom and emits attachProcessRequested for live processes', async () => {
    TestBed.configureTestingModule({
      imports: [ProfilerPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PROFILER_BACKEND_API, useValue: createFakeProfilerBackend() },
      ],
    });

    const service = TestBed.inject(ProfilerService);
    await service.hydrateDesktop();

    const fixture = TestBed.createComponent(ProfilerPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Profiler');
    expect(text).toContain('Flamegraph');
    expect(text).toContain('Hotspots & Heap');
    expect(text).toContain('Advanced Debug');
    expect(text).toContain('IDE Self-Profiler');

    const attachedPids: number[] = [];
    fixture.componentInstance.attachProcessRequested.subscribe((proc) => {
      attachedPids.push(proc.pid);
    });
    const proc = fixture.componentInstance.selectedProcess();
    expect(proc?.pid).toBe(9012);
    if (proc) {
      fixture.componentInstance.attachSelectedProcess(proc);
    }
    expect(attachedPids).toEqual([9012]);
  });

  it('hides Disassembly and Hex Memory subtabs unless the active DAP adapter advertises those capabilities', async () => {
    const fakeDebugBackend: DebugBackendApi = {
      isBrowserFake: false,
      detectAdapters: async () => [],
      loadLaunchConfigs: async () => ({
        entries: [],
        compounds: [],
        devCommanderPath: null,
        vscodePath: null,
      }),
      startSession: async (cfg) => ({
        sessionId: 'dbg-cap-1',
        parentSessionId: null,
        childSessionIds: [],
        name: cfg.name,
        adapterKind: cfg.type === 'lldb' ? 'codeLldb' : 'node',
        state: 'paused',
        activeThreadId: 1,
        activeFrameId: 1,
        stopReason: 'breakpoint',
        activeFile: '/ws/main.rs',
        activeLine: 10,
        threads: [{ id: 1, name: 'main', state: 'stopped' }],
        stackFrames: [],
        scopes: [],
        breakpoints: [],
        breakpointsMuted: false,
        exceptionFilters: [],
        inlineValues: [],
        capabilities:
          cfg.type === 'lldb'
            ? {
                ...EMPTY_DAP_CAPABILITIES,
                supportsDisassembleRequest: true,
                supportsReadMemoryRequest: true,
              }
            : EMPTY_DAP_CAPABILITIES,
      }),
      controlSession: async () => {
        throw new Error('not called');
      },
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
      imports: [ProfilerPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PROFILER_BACKEND_API, useValue: createFakeProfilerBackend() },
        { provide: DEBUG_BACKEND_API, useValue: fakeDebugBackend },
      ],
    });

    const debugService = TestBed.inject(DebugService);
    const fixture = TestBed.createComponent(ProfilerPanelComponent);
    fixture.componentInstance.activeTab.set('advancedDebug');
    fixture.detectChanges();

    // No active debug session -> only Attach Process tab visible
    expect(fixture.componentInstance.visibleAdvancedDebugTabs().map((t) => t.id)).toEqual([
      'attach',
    ]);

    // Active JS/TS session without disassemble/readMemory -> still only Attach Process
    await debugService.start({ name: 'Node', type: 'pwa-node', request: 'launch' });
    fixture.detectChanges();
    expect(fixture.componentInstance.visibleAdvancedDebugTabs().map((t) => t.id)).toEqual([
      'attach',
    ]);

    // Active native session advertising supportsDisassembleRequest + supportsReadMemoryRequest
    await debugService.start({ name: 'Rust', type: 'lldb', request: 'launch' });
    fixture.detectChanges();
    expect(fixture.componentInstance.visibleAdvancedDebugTabs().map((t) => t.id)).toEqual([
      'attach',
      'disassembly',
      'memory',
    ]);
  });

  it('maps real Rust DisassemblyInstruction (opcodes, sourceFile) and MemoryRow (hexBytes, changedIndices) DTOs', async () => {
    const nativePausedBackend: DebugBackendApi = {
      isBrowserFake: false,
      detectAdapters: async () => [],
      loadLaunchConfigs: async () => ({ entries: [], compounds: [] }),
      startSession: async () => ({
        sessionId: 'native-1',
        parentSessionId: null,
        childSessionIds: [],
        name: 'Rust Native',
        adapterKind: 'lldbDap',
        state: 'paused',
        activeThreadId: 1,
        activeFrameId: 10,
        stopReason: 'breakpoint',
        activeFile: '/repo/src/main.rs',
        activeLine: 12,
        threads: [{ id: 1, name: 'main', state: 'stopped' }],
        stackFrames: [
          {
            id: 10,
            name: 'compute',
            filePath: '/repo/src/main.rs',
            sourceName: 'main.rs',
            line: 12,
            column: 5,
            isLibrary: false,
            isAsyncBoundary: false,
            instructionPointerReference: '0x00001000',
          },
        ],
        scopes: [],
        breakpoints: [],
        breakpointsMuted: false,
        exceptionFilters: [],
        inlineValues: [],
        capabilities: {
          ...EMPTY_DAP_CAPABILITIES,
          supportsDisassembleRequest: true,
          supportsReadMemoryRequest: true,
        },
      }),
      controlSession: async () => {
        throw new Error('not called');
      },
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
      // Exact JSON wire shapes produced by `crates/dc-debug/src/advanced.rs` (`#[serde(rename_all = "camelCase")]`).
      disassemble: async () => [
        {
          address: '0x00001000',
          opcodes: '48 89 e5',
          instruction: 'mov rbp, rsp',
          symbol: 'compute',
          sourceFile: '/repo/src/main.rs',
          line: 12,
        },
      ],
      readMemory: async () => ({
        memoryReference: '0x00002000',
        baseAddress: 0x2000,
        bytesPerRow: 16,
        totalBytes: 4,
        rows: [
          {
            address: '0x00002000',
            hexBytes: ['48', '89', 'e5', 'c3'],
            ascii: 'H...',
            changedIndices: [1, 3],
          },
        ],
      }),
    };

    TestBed.configureTestingModule({
      imports: [ProfilerPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PROFILER_BACKEND_API, useValue: createFakeProfilerBackend() },
        { provide: DEBUG_BACKEND_API, useValue: nativePausedBackend },
      ],
    });

    const debugService = TestBed.inject(DebugService);
    await debugService.start({ name: 'Rust Native', type: 'lldb', request: 'launch' });

    const fixture = TestBed.createComponent(ProfilerPanelComponent);
    const comp = fixture.componentInstance;
    comp.activeTab.set('advancedDebug');
    comp.activeDebugTab.set('disassembly');
    await comp.loadLiveDisassembly();
    fixture.detectChanges();

    expect(comp.liveDisassemblyRows()).toEqual([
      {
        address: '0x00001000',
        opcode: '48 89 e5',
        instruction: 'mov rbp, rsp',
        operands: '',
        sourceFile: '/repo/src/main.rs',
        relPath: 'main.rs',
        sourceLine: 12,
        symbol: 'compute',
        hasBreakpoint: false,
        isCurrentIp: true,
      },
    ]);

    comp.activeDebugTab.set('memory');
    comp.memoryRefInput.set('0x00002000');
    await comp.loadLiveMemory();
    fixture.detectChanges();

    expect(comp.liveMemoryRows()).toEqual([
      {
        address: '0x00002000',
        bytes: ['48', '89', 'e5', 'c3'],
        ascii: 'H...',
        changedOffsets: [1, 3],
      },
    ]);
  });
});
