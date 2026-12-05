import { TestBed } from '@angular/core/testing';
import {
  BrowserDebugBackendFake,
  BrowserHttpClientFake,
  BrowserTestBackendFake,
  DEBUG_BACKEND_API,
  DebugPanelComponent,
  createEmptyAuthConfig,
} from '@dev-commander/ide-workbench';
import { vi } from 'vitest';
import {
  TauriDebugBackend,
  TauriHttpClientBackend,
  TauriTestBackend,
} from './core/backend/tauri-domain-backends';

describe('Prompt 053: Real DAP Debugger, Test Runner, Live Testing & Native HTTP Client', () => {
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* jsdom stub */
        }
        unobserve(): void {
          /* jsdom stub */
        }
        disconnect(): void {
          /* jsdom stub */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });

  function installTauriMock(handler: (cmd: string, args: Record<string, unknown>) => unknown): {
    readonly invoked: { cmd: string; args: Record<string, unknown> }[];
    readonly callbacks: ((payload: unknown) => void)[];
  } {
    const invoked: { cmd: string; args: Record<string, unknown> }[] = [];
    const callbacks: ((payload: unknown) => void)[] = [];
    (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = {
      transformCallback: vi.fn((cb: (payload: unknown) => void) => {
        callbacks.push(cb);
        return callbacks.length;
      }),
      invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
        invoked.push({ cmd, args });
        return handler(cmd, args);
      }),
    };
    return { invoked, callbacks };
  }

  it('implements TauriDebugBackend directly without BrowserDebugBackendFake inheritance and wires full DAP IPC', async () => {
    const { invoked } = installTauriMock((cmd) => {
      if (cmd === 'debug_detect_adapters') {
        return [
          {
            kind: 'node',
            name: 'Node.js / JS Debug (DAP)',
            command: 'js-debug-dap',
            args: [],
            available: false,
            version: null,
          },
        ];
      }
      if (cmd === 'debug_start_session') {
        return {
          sessionId: 'dap-session-1',
          name: 'Launch App',
          adapterKind: 'node',
          state: 'paused',
          activeThreadId: 1,
          activeFrameId: 10,
          threads: [{ id: 1, name: 'main', state: 'stopped' }],
          stackFrames: [],
          scopes: [],
          breakpoints: [],
          capabilities: {},
          stopReason: 'breakpoint',
        };
      }
      if (cmd === 'debug_evaluate') {
        return {
          expression: '1 + 1',
          result: '2',
          varType: 'number',
          variablesReference: 0,
          isError: false,
        };
      }
      if (cmd === 'debug_disassemble') {
        return [{ address: '0x1000', instruction: 'nop' }];
      }
      if (cmd === 'debug_read_memory') {
        return { baseAddress: '0x1000', rows: [] };
      }
      if (cmd === 'debug_write_memory') {
        return 4;
      }
      return [];
    });

    const backend = new TauriDebugBackend();
    expect(backend).not.toBeInstanceOf(BrowserDebugBackendFake);

    const adapters = await backend.detectAdapters('/repo');
    expect(adapters[0]?.available).toBe(false);

    const snap = await backend.startSession(
      { name: 'Launch App', type: 'node', request: 'launch', program: '/repo/index.js' },
      [],
      '/repo',
    );
    expect(snap.sessionId).toBe('dap-session-1');

    const evalRes = await backend.evaluate('dap-session-1', '1 + 1', 10, 'repl');
    expect(evalRes.result).toBe('2');

    const asm = await backend.disassemble('dap-session-1', '0x1000', 16);
    expect(asm.length).toBe(1);

    const written = await backend.writeMemory('dap-session-1', '0x1000', [1, 2, 3, 4]);
    expect(written).toBe(4);

    const cmds = invoked.map((i) => i.cmd);
    expect(cmds).toContain('debug_detect_adapters');
    expect(cmds).toContain('debug_start_session');
    expect(cmds).toContain('debug_evaluate');
    expect(cmds).toContain('debug_disassemble');
    expect(cmds).toContain('debug_write_memory');
  });

  it('implements TauriTestBackend directly with streaming IPC, real 0-test discovery, coverage, and live watcher', async () => {
    const { invoked } = installTauriMock((cmd) => {
      if (cmd === 'test_discover_workspace') {
        return {
          workspaceRoot: '/empty-repo',
          frameworks: [],
          roots: [],
          totalFiles: 0,
          totalSuites: 0,
          totalTests: 0,
        };
      }
      if (cmd === 'test_run_suite') {
        return {
          summary: {
            runId: 'run-1',
            framework: 'cargo',
            total: 2,
            passed: 2,
            failed: 0,
            skipped: 0,
            errors: 0,
            durationMs: 42,
            cancelled: false,
          },
          results: [],
          coverage: null,
          outputLines: ['test result: ok. 2 passed'],
        };
      }
      if (cmd === 'test_load_workspace_coverage') {
        return null;
      }
      if (cmd === 'test_start_live_watch') {
        return true;
      }
      if (cmd === 'test_cancel_run') {
        return true;
      }
      return null;
    });

    const backend = new TauriTestBackend();
    expect(backend).not.toBeInstanceOf(BrowserTestBackendFake);

    const discovered = await backend.discoverTests('/empty-repo');
    expect(discovered.totalTests).toBe(0);
    expect(discovered.roots).toEqual([]);

    const runResult = await backend.runTests({
      runId: 'run-1',
      workspaceRoot: '/empty-repo',
      framework: 'cargo',
      scope: 'all',
      collectCoverage: true,
      watch: false,
    });
    expect(runResult.summary.passed).toBe(2);

    const cov = await backend.loadCoverage('/empty-repo');
    expect(cov.totalLines).toBe(0);

    const watching = await backend.startLiveWatch('/empty-repo', () => undefined, 150);
    expect(watching).toBe(true);
    await backend.stopLiveWatch();
    expect(await backend.cancelRun('run-1')).toBe(true);

    const cmds = invoked.map((i) => i.cmd);
    expect(cmds).toEqual([
      'test_discover_workspace',
      'test_run_suite',
      'test_load_workspace_coverage',
      'test_start_live_watch',
      'test_stop_live_watch',
      'test_cancel_run',
    ]);
  });

  it('implements TauriHttpClientBackend with exact Rust field names, real cURL/snippets/envs, and honest transport errors', async () => {
    const { invoked } = installTauriMock((cmd) => {
      if (cmd === 'http_list_environments') {
        return {
          environments: { dev: { baseUrl: 'http://127.0.0.1:8080' } },
          shared: { apiVersion: 'v2' },
          secretKeys: ['token'],
        };
      }
      if (cmd === 'http_import_curl') {
        return {
          index: 0,
          method: 'POST',
          url: 'https://api.example.com/v2/orders',
          queryParams: [],
          headers: [{ name: 'Content-Type', value: 'application/json', enabled: true }],
          body: '{"qty":3}',
          bodyFileInterpolate: false,
          outputOverwrite: false,
          noRedirect: false,
          assertions: [],
          startLine: 1,
          endLine: 1,
        };
      }
      if (cmd === 'http_generate_snippet') {
        return 'reqwest::Client::new()';
      }
      if (cmd === 'http_execute_request') {
        throw new Error('connection refused');
      }
      return [];
    });

    const backend = new TauriHttpClientBackend();
    expect(backend).not.toBeInstanceOf(BrowserHttpClientFake);

    const envs = await backend.listEnvironments('/repo');
    expect(envs.length).toBe(1);
    expect(envs[0]?.variables['baseUrl']).toBe('http://127.0.0.1:8080');
    expect(envs[0]?.variables['apiVersion']).toBe('v2');

    const imported = await backend.importCurl('curl -X POST https://api.example.com/v2/orders');
    expect(imported.method).toBe('POST');
    expect(imported.bodyMode).toBe('json');

    const snippet = await backend.generateSnippet(imported, 'rustReqwest');
    expect(snippet).toContain('reqwest');

    // Transport failure MUST return status 0 (never fabricated 200 OK).
    const failedResp = await backend.executeRequest({
      ...imported,
      auth: {
        ...createEmptyAuthConfig(),
        kind: 'bearer',
        bearerToken: 'secret-123',
      },
    });
    expect(failedResp.status).toBe(0);
    expect(failedResp.body).toContain('connection refused');

    // Verify exact Rust field names on the serialized HttpRequestBlock payload.
    const execCall = invoked.find((c) => c.cmd === 'http_execute_request');
    const sentReq = execCall?.args['request'] as Record<string, unknown>;
    expect('bodyFile' in sentReq).toBe(true);
    expect('bodyFileInterpolate' in sentReq).toBe(true);
    expect('outputFile' in sentReq).toBe(true);
    expect('outputOverwrite' in sentReq).toBe(true);
    expect('bodyFilePath' in sentReq).toBe(false);
    expect('outputFilePath' in sentReq).toBe(false);

    const headers = sentReq['headers'] as { name: string; value: string }[];
    expect(headers.some((h) => h.name === 'Authorization' && h.value === 'Bearer secret-123')).toBe(
      true,
    );

    await backend.clearHistory();
    expect(invoked.some((c) => c.cmd === 'http_clear_history')).toBe(true);
  });

  it('renders GuiExpert <dc-data-grid> for Variables, Watch, Call Stack, and Breakpoints with zero plain <ul> data lists', async () => {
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

    const el = fixture.nativeElement as HTMLElement;
    // Variables & Watch tab uses <dc-data-grid>, no ul.dc-var-list.
    expect(el.querySelectorAll('dc-data-grid').length).toBeGreaterThanOrEqual(2);
    expect(el.querySelector('ul.dc-var-list')).toBeNull();

    // Call Stack tab uses <dc-data-grid>, no ul.dc-frame-list.
    comp.activeTab.set('callStack');
    fixture.detectChanges();
    expect(el.querySelectorAll('dc-data-grid').length).toBe(1);
    expect(el.querySelector('ul.dc-frame-list')).toBeNull();

    // Breakpoints tab uses <dc-data-grid>, no ul.dc-bp-list.
    comp.activeTab.set('breakpoints');
    fixture.detectChanges();
    expect(el.querySelectorAll('dc-data-grid').length).toBe(1);
    expect(el.querySelector('ul.dc-bp-list')).toBeNull();

    // Console tab uses modular <dc-debug-console>.
    comp.activeTab.set('console');
    fixture.detectChanges();
    expect(el.querySelector('dc-debug-console')).not.toBeNull();
  });
});
