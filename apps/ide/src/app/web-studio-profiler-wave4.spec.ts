import { TestBed } from '@angular/core/testing';
import {
  PROFILER_BACKEND_API,
  ProfilerService,
  WEB_STUDIO_BACKEND_API,
  WebStudioPanelComponent,
  WebStudioService,
} from '@dev-commander/ide-workbench';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TauriProfilerBackend, TauriWebStudioBackend } from './core/backend/tauri-domain-backends';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
  unregisterCallback: (id: number) => void;
}

describe('Prompt 057: Real Web Studio (Live Reload & CDP) & Live Performance Profiler IPC', () => {
  const globalRecord = globalThis as unknown as {
    __TAURI_INTERNALS__?: MockTauriInternals;
  };
  let prevInternals: MockTauriInternals | undefined;
  let invoked: { readonly cmd: string; readonly args?: Record<string, unknown> }[];
  let callbacks: Map<number, (payload: unknown) => void>;
  let nextCbId: number;

  beforeEach(() => {
    prevInternals = globalRecord.__TAURI_INTERNALS__;
    invoked = [];
    callbacks = new Map();
    nextCbId = 1;

    globalRecord.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = nextCbId++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback: (id) => {
        callbacks.delete(id);
      },
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        invoked.push({ cmd, args });
        switch (cmd) {
          case 'devtools_list_preview_servers':
            return [];
          case 'devtools_start_preview_server':
            return {
              id: 'preview-1',
              url: 'http://127.0.0.1:41234',
              port: 41234,
              rootDir: String(args?.['rootDir'] ?? '/real/web'),
              liveReload: true,
            };
          case 'devtools_stop_preview_server':
            return true;
          case 'devtools_discover_cdp_targets':
            return [
              {
                id: 'page-1',
                title: 'Dev App',
                targetType: 'page',
                url: 'http://127.0.0.1:41234/',
                webSocketDebuggerUrl: 'ws://127.0.0.1:9222/devtools/page/page-1',
              },
            ];
          case 'devtools_cdp_connect': {
            const ch = args?.['onEvent'] as { id?: number } | undefined;
            const cb = ch?.id ? callbacks.get(ch.id) : undefined;
            const liveSnap = {
              consoleLogs: [
                {
                  id: 'c-1',
                  level: 'warn',
                  text: 'Live CDP console warning',
                  timestampMs: 1_765_000_000_000,
                  sourceUrl: 'http://127.0.0.1:41234/app.js',
                  lineNumber: 12,
                  stackTrace: [],
                },
              ],
              networkRequests: [
                {
                  requestId: 'req-1',
                  method: 'GET',
                  url: 'http://127.0.0.1:41234/api/users',
                  status: 200,
                  statusText: 'OK',
                  resourceType: 'fetch',
                  sizeBytes: 512,
                  durationMs: 14,
                  startTimestampMs: 100,
                  requestHeaders: { Accept: 'application/json' },
                  responseHeaders: { 'Content-Type': 'application/json' },
                },
              ],
              domDocument: {
                nodeId: 1,
                nodeType: 9,
                nodeName: '#document',
                localName: 'document',
                children: [
                  {
                    nodeId: 2,
                    nodeType: 1,
                    nodeName: 'MAIN',
                    localName: 'main',
                    attributes: { id: 'app-root', class: 'shell' },
                    children: [],
                  },
                ],
              },
              cssInspections: {},
            };
            if (cb) {
              cb({
                index: 0,
                message: { kind: 'event', method: 'Runtime.consoleAPICalled', snapshot: liveSnap },
              });
            }
            return liveSnap;
          }
          case 'devtools_cdp_evaluate':
            return {
              valuePreview: '42',
              valueType: 'number',
              rawValue: 42,
              isException: false,
            };
          case 'devtools_cdp_disconnect':
            return true;
          case 'http_parse_api_spec':
            return {
              kind: 'openApi3',
              title: 'Users API',
              endpoints: [
                {
                  id: 'ep-users',
                  method: 'GET',
                  path: '/api/users',
                  summary: 'List users',
                  tags: ['Users'],
                  securitySchemes: [],
                },
              ],
            };
          case 'profile_ide_self':
            return {
              totalColdStartMs: 48.2,
              startupPhases: [
                {
                  phase: 'Tauri Boot & Native Menu',
                  startMs: 0,
                  durationMs: 48.2,
                  budgetMs: 150,
                  withinBudget: true,
                },
              ],
              overallIpcP50Ms: 1.1,
              overallIpcP95Ms: 3.4,
              overallIpcP99Ms: 6.2,
              editorFrameBudget: { avgFrameMs: 4.5, p95FrameMs: 8.2, budgetMs: 16 },
            };
          case 'debug_list_attachable_processes':
            return [
              {
                pid: 7777,
                name: 'node',
                commandLine: 'node --inspect=9229 server.js',
                debugPort: 9229,
                runtime: 'node',
              },
            ];
          case 'profile_detect_native_profilers':
            return [
              {
                id: 'samply',
                name: 'samply',
                command: 'samply',
                available: false,
                description: 'Sampling CPU profiler',
              },
            ];
          case 'profile_load_cpu_file':
          case 'profile_capture_v8_cpu':
            return {
              sourceKind: 'v8CpuProfile',
              title: 'live.cpuprofile',
              totalUs: 20_000,
              totalSamples: 20,
              maxDepth: 2,
              frameCount: 2,
              root: {
                id: 1,
                name: '(root)',
                category: 'runtime',
                selfUs: 0,
                totalUs: 20_000,
                sampleCount: 0,
                depth: 0,
                startRatio: 0,
                widthRatio: 1,
                children: [
                  {
                    id: 2,
                    name: 'tokenizeBuffer',
                    filePath: 'src/lexer.ts',
                    line: 33,
                    category: 'app',
                    selfUs: 20_000,
                    totalUs: 20_000,
                    sampleCount: 20,
                    depth: 1,
                    startRatio: 0,
                    widthRatio: 1,
                    children: [],
                  },
                ],
              },
            };
          case 'profile_compare_cpu_files':
            return [
              {
                name: 'tokenizeBuffer',
                filePath: 'src/lexer.ts',
                beforeUs: 10_000,
                afterUs: 20_000,
                deltaUs: 0,
                deltaPct: 0.0,
                beforePct: 50.0,
                afterPct: 50.0,
              },
            ];
          case 'profile_compare_heap_files':
            return [
              {
                constructorName: 'DetachedDOMTree',
                deltaObjects: 24,
                deltaShallowBytes: 4096,
                deltaRetainedBytes: 65536,
                isSuspectedLeak: true,
              },
            ];
          default:
            throw new Error(`Unexpected Tauri command in Prompt 057 spec: ${cmd}`);
        }
      },
    };
  });

  afterEach(() => {
    globalRecord.__TAURI_INTERNALS__ = prevInternals;
    TestBed.resetTestingModule();
  });

  it('starts WebStudioService clean on desktop, mounts real loopback iframe, and streams live CDP', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: WEB_STUDIO_BACKEND_API, useFactory: () => new TauriWebStudioBackend() },
      ],
    });
    const studio = TestBed.inject(WebStudioService);
    expect(studio.isDesktopBacked).toBe(true);
    expect(studio.previewTargets()).toEqual([]);
    expect(studio.cdpConnected()).toBe(false);
    expect(studio.consoleRows()).toEqual([]);
    expect(studio.networkRows()).toEqual([]);

    await studio.hydrateWorkspace('/real/web');
    const started = await studio.startStaticPreviewServer('/real/web');
    expect(started?.port).toBe(41234);
    expect(studio.activePreviewUrl()).toBe('http://127.0.0.1:41234/');

    // Verify WebStudioPanelComponent renders a real embedded loopback <iframe>.
    const fixture = TestBed.createComponent(WebStudioPanelComponent);
    fixture.detectChanges();
    const iframe = fixture.nativeElement.querySelector(
      'iframe.dc-ws-live-iframe',
    ) as HTMLIFrameElement | null;
    expect(iframe).not.toBeNull();

    const targets = await studio.discoverCdp(9222);
    expect(targets.length).toBe(1);
    const connected = await studio.connectCdp(targets[0].webSocketDebuggerUrl);
    expect(connected).toBe(true);
    expect(studio.consoleRows()[0]?.message).toContain('Live CDP console warning');
    expect(studio.networkRows()[0]?.path).toBe('/api/users');

    studio.evalConsoleExpression('21 * 2');
    await new Promise((r) => setTimeout(r, 10));
    expect(studio.consoleRows().some((r) => r.message.includes('=>  42'))).toBe(true);

    const endpoints = await studio.parseApiSpecification('{}', false);
    expect(endpoints.map((e) => e.path)).toEqual(['/api/users']);
    expect(invoked.some((c) => c.cmd === 'devtools_cdp_evaluate')).toBe(true);
  });

  it('starts ProfilerService clean on desktop and executes real CPU/Heap file & V8 IPC commands', async () => {
    TestBed.configureTestingModule({
      providers: [{ provide: PROFILER_BACKEND_API, useFactory: () => new TauriProfilerBackend() }],
    });
    const profiler = TestBed.inject(ProfilerService);

    expect(profiler.isDesktopBacked).toBe(true);
    expect(profiler.frames()).toEqual([]);
    expect(profiler.heapDeltas()).toEqual([]);
    expect(profiler.attachProcesses()).toEqual([]);
    expect(profiler.startupPhases()).toEqual([]);

    await profiler.hydrateDesktop();
    expect(profiler.startupPhases().length).toBe(1);
    expect(profiler.ipcLatencyP95Ms()).toBe(3.4);
    expect(profiler.attachProcesses()[0]?.pid).toBe(7777);

    const loaded = await profiler.openCpuProfileFile('/tmp/sample.cpuprofile');
    expect(loaded).toBe(true);
    expect(profiler.frames().some((f) => f.name === 'tokenizeBuffer')).toBe(true);

    const diffed = await profiler.compareCpuProfileFiles('/tmp/a.folded', '/tmp/b.folded');
    expect(diffed).toBe(true);
    expect(profiler.diffEntries()[0]?.deltaPct).toBe(0);

    const heapDiffed = await profiler.compareHeapSnapshotFiles(
      '/tmp/a.heapsnapshot',
      '/tmp/b.heapsnapshot',
    );
    expect(heapDiffed).toBe(true);
    expect(profiler.heapDeltas()[0]?.constructorName).toBe('DetachedDOMTree');
    expect(profiler.heapDeltas()[0]?.leakSuspect).toBe(true);

    const captured = await profiler.captureLiveV8Cpu('ws://127.0.0.1:9229/inst', 200);
    expect(captured).toBe(true);
    expect(invoked.some((c) => c.cmd === 'profile_capture_v8_cpu')).toBe(true);
  });
});
