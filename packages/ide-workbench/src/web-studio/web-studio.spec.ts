import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { WebStudioPanelComponent } from './web-studio-panel.component';
import { WebStudioService } from './web-studio.service';
import { WEB_STUDIO_BACKEND_API, WebStudioBackendApi } from './web-studio.models';

function createFakeWebStudioBackend(): {
  backend: WebStudioBackendApi;
  startedRoots: string[];
  evaluatedExpressions: string[];
} {
  const startedRoots: string[] = [];
  const evaluatedExpressions: string[] = [];

  const backend: WebStudioBackendApi = {
    startPreviewServer: async (rootDir) => {
      startedRoots.push(rootDir);
      return {
        id: 'srv-live-1',
        url: 'http://127.0.0.1:45123',
        port: 45123,
        rootDir,
        liveReload: true,
      };
    },
    stopPreviewServer: async () => true,
    listPreviewServers: async () => [],
    discoverCdpTargets: async () => [
      {
        id: 'cdp-1',
        title: 'Fixture App',
        targetType: 'page',
        url: 'http://127.0.0.1:45123/',
        webSocketDebuggerUrl: 'ws://127.0.0.1:9222/devtools/page/cdp-1',
      },
    ],
    connectCdp: async () => ({
      consoleRows: [
        {
          id: 'con-live-1',
          level: 'info',
          timestamp: '12:00:00',
          sourceOrigin: 'app.ts:4',
          message: 'Booted live page',
          stackFrames: [],
        },
      ],
      networkRows: [
        {
          id: 'net-live-1',
          method: 'GET',
          url: 'http://127.0.0.1:45123/api/health',
          path: '/api/health',
          status: 200,
          statusText: 'OK',
          resourceType: 'fetch',
          durationMs: 14,
          startOffsetMs: 0,
          sizeBytes: 42,
          requestHeaders: [{ name: 'Accept', value: 'application/json' }],
          responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
          responsePreview: '{"ok":true}',
        },
      ],
      domNodes: [
        {
          id: 'dom-live-1',
          tag: 'main',
          idAttr: 'app',
          classes: ['workbench'],
          depth: 0,
          attributes: [{ name: 'id', value: 'app' }],
          sourceFile: '/tmp/ws-web/index.html',
          relPath: 'index.html',
          sourceLine: 12,
          matchedRules: [],
          boxModel: {
            contentWidth: 800,
            contentHeight: 600,
            marginTop: 0,
            marginRight: 0,
            marginBottom: 0,
            marginLeft: 0,
            borderTop: 1,
            borderRight: 1,
            borderBottom: 1,
            borderLeft: 1,
            paddingTop: 12,
            paddingRight: 12,
            paddingBottom: 12,
            paddingLeft: 12,
          },
        },
      ],
    }),
    disconnectCdp: async () => true,
    evaluateCdp: async (expression) => {
      evaluatedExpressions.push(expression);
      return {
        valuePreview: '"http://127.0.0.1:45123/"',
        valueType: 'string',
        isException: false,
      };
    },
    getDom: async () => ({ consoleRows: [], networkRows: [], domNodes: [] }),
    inspectNode: async () => ({ consoleRows: [], networkRows: [], domNodes: [] }),
    reloadCdp: async () => undefined,
    parseApiSpec: async () => [
      {
        id: 'ep-gql-1',
        protocol: 'graphql',
        method: 'QUERY',
        path: 'http://127.0.0.1:45123/graphql',
        summary: 'WorkspaceOverview query',
        group: 'GraphQL',
        authRequired: false,
        requestSchema: '{ status }',
        responseSchema: '{ status: String }',
        sampleBody: 'query WorkspaceOverview { status }',
        sourceFile: '/tmp/ws-web/schema.graphql',
        relPath: 'schema.graphql',
        sourceLine: 1,
      },
    ],
  };

  return { backend, startedRoots, evaluatedExpressions };
}

describe('Frontend Web Studio, Live Preview, DevTools & API Explorer (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('computes device viewport/rotation and delegates preview server lifecycle to backend', async () => {
    const { backend, startedRoots } = createFakeWebStudioBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WEB_STUDIO_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(WebStudioService);
    expect(service.networkRows()).toEqual([]);
    expect(service.apiEndpoints()).toEqual([]);

    service.selectDevicePreset('iphone');
    expect(service.effectiveViewport()).toEqual({ width: 390, height: 844 });

    service.toggleRotate();
    expect(service.effectiveViewport()).toEqual({ width: 844, height: 390 });

    const started = await service.startStaticPreviewServer('/tmp/ws-web');
    expect(started?.id).toBe('srv-live-1');
    expect(started?.port).toBe(45123);
    expect(startedRoots).toEqual(['/tmp/ws-web']);
    expect(service.activePreviewUrl()).toBe('http://127.0.0.1:45123/');
  });

  it('hydrates CDP DevTools, evaluates live expressions, builds cURL, and generates .http from parsed API specs', async () => {
    const { backend, evaluatedExpressions } = createFakeWebStudioBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WEB_STUDIO_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(WebStudioService);
    expect(await service.connectCdp('ws://127.0.0.1:9222/devtools/page/cdp-1')).toBe(true);
    expect(service.networkRows().length).toBe(1);

    service.evalConsoleExpression('location.href');
    await Promise.resolve();
    expect(evaluatedExpressions).toEqual(['location.href']);

    const netRow = service.networkRows()[0];
    expect(service.buildCurlCommand(netRow)).toContain('curl -X GET');
    expect(service.buildCurlCommand(netRow)).toContain('127.0.0.1:45123/api/health');

    const node = service.selectedDomNode();
    expect(node?.id).toBe('dom-live-1');
    if (node) {
      service.updateBoxModelField(node.id, 'paddingLeft', 24);
      expect(service.selectedDomNode()?.boxModel.paddingLeft).toBe(24);
    }

    const endpoints = await service.parseApiSpecification('type Query { status: String }', true);
    expect(endpoints.length).toBe(1);
    const generated = service.generateHttpRequest(endpoints[0]);
    expect(generated.method).toBe('GRAPHQL');
    expect(generated.httpFileText).toContain('query WorkspaceOverview');
  });

  it('renders <dc-web-studio-panel> and emits generatedHttpRequest for backend-parsed API endpoints', async () => {
    const { backend } = createFakeWebStudioBackend();
    TestBed.configureTestingModule({
      imports: [WebStudioPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WEB_STUDIO_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(WebStudioService);
    await service.startStaticPreviewServer('/tmp/ws-web');
    await service.parseApiSpecification('type Query { status: String }', true);

    const fixture = TestBed.createComponent(WebStudioPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Web Studio');
    expect(text).toContain('Live Preview');
    expect(text).toContain('Components');
    expect(text).toContain('DevTools');
    expect(text).toContain('API Explorer');

    const emittedUrls: string[] = [];
    fixture.componentInstance.generatedHttpRequest.subscribe((evt) => {
      emittedUrls.push(evt.url);
    });
    const ep = fixture.componentInstance.studio.selectedEndpoint();
    expect(ep?.id).toBe('ep-gql-1');
    if (ep) {
      fixture.componentInstance.generateAndEmitHttp(ep);
    }
    expect(emittedUrls.length).toBe(1);
    expect(emittedUrls[0]).toContain('/graphql');
  });
});
