import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import {
  INITIAL_WEB_STUDIO_API_ENDPOINTS,
  INITIAL_WEB_STUDIO_CONSOLE_ROWS,
  INITIAL_WEB_STUDIO_DOM_NODES,
  INITIAL_WEB_STUDIO_NETWORK_ROWS,
  INITIAL_WEB_STUDIO_STORIES,
  INITIAL_WEB_STUDIO_TARGETS,
  WEB_STUDIO_DEVICE_PRESETS,
  WEB_STUDIO_PREVIEW_THEMES,
  formatWebStudioConsoleTime,
} from './web-studio.fixtures';
import {
  ApiExplorerEndpoint,
  ApiExplorerProtocol,
  BackendDevToolsSnapshot,
  CdpTargetDescriptor,
  ComponentStoryItem,
  DevToolsBoxModelKey,
  DevToolsConsoleLevel,
  DevToolsConsoleRow,
  DevToolsDomNode,
  DevToolsNetworkRow,
  DevicePreset,
  PreviewServerHandle,
  PreviewTarget,
  WEB_STUDIO_BACKEND_API,
  WebStudioHttpRequestEvent,
} from './web-studio.models';

export { WEB_STUDIO_DEVICE_PRESETS, WEB_STUDIO_PREVIEW_THEMES };

@Injectable({ providedIn: 'root' })
export class WebStudioService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('webStudio', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly backend = inject(WEB_STUDIO_BACKEND_API, { optional: true });
  private readonly runtime = inject(DesktopRuntimeService);
  private seq = 300;
  private activePreviewServerId: string | null = null;

  readonly isDesktopBacked = this.backend !== null;
  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private readonly useDemoData = !this.runtime.isDesktopRuntime() && this.backend === null;

  readonly workspaceRoot = signal<string>('');
  readonly discoveredCdpTargets = signal<readonly CdpTargetDescriptor[]>([]);
  readonly startedPreviewPorts = computed<ReadonlySet<number>>(
    () =>
      new Set(
        this.previewTargets()
          .filter((t) => t.source === 'staticServer' && t.running && t.port > 0)
          .map((t) => t.port),
      ),
  );

  // --- Live Preview ---
  readonly devicePresets = WEB_STUDIO_DEVICE_PRESETS;
  readonly previewThemes = WEB_STUDIO_PREVIEW_THEMES;

  readonly previewTargets = signal<readonly PreviewTarget[]>(
    this.useDemoData ? INITIAL_WEB_STUDIO_TARGETS : [],
  );
  readonly activePreviewUrl = signal<string>(
    this.useDemoData ? INITIAL_WEB_STUDIO_TARGETS[0].url : '',
  );
  readonly selectedPresetId = signal<string>(WEB_STUDIO_DEVICE_PRESETS[3].id);
  readonly rotated = signal<boolean>(false);
  readonly previewZoom = signal<number>(100);
  readonly previewReloadCount = signal<number>(1);
  readonly staticServerRunning = signal<boolean>(false);

  readonly selectedDevicePreset = computed<DevicePreset>(
    () =>
      this.devicePresets.find((preset) => preset.id === this.selectedPresetId()) ??
      this.devicePresets[0],
  );

  readonly effectiveViewport = computed<{ readonly width: number; readonly height: number }>(() => {
    const preset = this.selectedDevicePreset();
    return this.rotated()
      ? { width: preset.height, height: preset.width }
      : { width: preset.width, height: preset.height };
  });

  // --- Component Preview ---
  readonly stories = signal<readonly ComponentStoryItem[]>(
    this.useDemoData ? INITIAL_WEB_STUDIO_STORIES : [],
  );
  readonly selectedStoryId = signal<string>(
    this.useDemoData ? INITIAL_WEB_STUDIO_STORIES[0].id : '',
  );
  readonly previewThemeId = signal<string>('islands-dark');

  readonly selectedStory = computed<ComponentStoryItem>(
    () =>
      this.stories().find((story) => story.id === this.selectedStoryId()) ??
      this.stories()[0] ?? {
        id: '',
        componentName: 'No component story loaded',
        framework: 'Angular',
        filePath: '',
        relPath: '',
        line: 1,
        description: 'Open a workspace component or attach a live preview server.',
        wcagContrastRatio: 7.0,
        props: [],
      },
  );

  // --- Integrated DevTools (Live CDP on Desktop) ---
  readonly cdpConnected = signal<boolean>(this.useDemoData);
  readonly cdpEndpoint = signal<string>(
    this.useDemoData ? 'ws://127.0.0.1:9222/devtools/page/dc-1460' : '',
  );

  readonly consoleRows = signal<readonly DevToolsConsoleRow[]>(
    this.useDemoData ? INITIAL_WEB_STUDIO_CONSOLE_ROWS : [],
  );
  readonly consoleLevelFilter = signal<'all' | DevToolsConsoleLevel>('all');
  readonly consoleSearchQuery = signal<string>('');

  readonly filteredConsoleRows = computed<readonly DevToolsConsoleRow[]>(() => {
    const level = this.consoleLevelFilter();
    const query = this.consoleSearchQuery().trim().toLowerCase();
    return this.consoleRows().filter((row) => {
      if (level !== 'all' && row.level !== level) {
        return false;
      }
      if (!query) {
        return true;
      }
      return (
        row.message.toLowerCase().includes(query) || row.sourceOrigin.toLowerCase().includes(query)
      );
    });
  });

  readonly networkRows = signal<readonly DevToolsNetworkRow[]>(
    this.useDemoData ? INITIAL_WEB_STUDIO_NETWORK_ROWS : [],
  );
  readonly networkFilterQuery = signal<string>('');
  readonly selectedNetworkId = signal<string | null>(
    this.useDemoData ? INITIAL_WEB_STUDIO_NETWORK_ROWS[0].id : null,
  );

  readonly filteredNetworkRows = computed<readonly DevToolsNetworkRow[]>(() => {
    const query = this.networkFilterQuery().trim().toLowerCase();
    if (!query) {
      return this.networkRows();
    }
    return this.networkRows().filter(
      (row) =>
        row.path.toLowerCase().includes(query) ||
        row.method.toLowerCase().includes(query) ||
        row.resourceType.toLowerCase().includes(query) ||
        String(row.status).includes(query),
    );
  });

  readonly selectedNetworkRow = computed<DevToolsNetworkRow | null>(() => {
    const id = this.selectedNetworkId();
    const list = this.filteredNetworkRows();
    return list.find((row) => row.id === id) ?? list[0] ?? null;
  });

  readonly domNodes = signal<readonly DevToolsDomNode[]>(
    this.useDemoData ? INITIAL_WEB_STUDIO_DOM_NODES : [],
  );
  readonly domSearchQuery = signal<string>('');
  readonly selectedDomNodeId = signal<string>(
    this.useDemoData ? INITIAL_WEB_STUDIO_DOM_NODES[1].id : '',
  );

  readonly filteredDomNodes = computed<readonly DevToolsDomNode[]>(() => {
    const query = this.domSearchQuery().trim().toLowerCase();
    if (!query) {
      return this.domNodes();
    }
    return this.domNodes().filter(
      (node) =>
        node.tag.toLowerCase().includes(query) ||
        (node.idAttr?.toLowerCase().includes(query) ?? false) ||
        node.classes.some((cls) => cls.toLowerCase().includes(query)),
    );
  });

  readonly selectedDomNode = computed<DevToolsDomNode>(
    () =>
      this.domNodes().find((node) => node.id === this.selectedDomNodeId()) ??
      this.domNodes()[0] ?? {
        id: '',
        tag: 'document',
        classes: [],
        attributes: [],
        depth: 0,
        sourceFile: '',
        relPath: '',
        sourceLine: 1,
        boxModel: {
          marginTop: 0,
          marginRight: 0,
          marginBottom: 0,
          marginLeft: 0,
          borderTop: 0,
          borderRight: 0,
          borderBottom: 0,
          borderLeft: 0,
          paddingTop: 0,
          paddingRight: 0,
          paddingBottom: 0,
          paddingLeft: 0,
          contentWidth: 0,
          contentHeight: 0,
        },
        matchedRules: [],
      },
  );

  // --- API Explorer ---
  readonly apiEndpoints = signal<readonly ApiExplorerEndpoint[]>(
    this.useDemoData ? INITIAL_WEB_STUDIO_API_ENDPOINTS : [],
  );
  readonly apiProtocolFilter = signal<'all' | ApiExplorerProtocol>('all');
  readonly apiSearchQuery = signal<string>('');
  readonly selectedEndpointId = signal<string>(
    this.useDemoData ? INITIAL_WEB_STUDIO_API_ENDPOINTS[0].id : '',
  );
  readonly lastGeneratedHttpText = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);

  resetWorkspace(): void {
    this.workspaceRoot.set('');
    this.consoleRows.set([]);
    this.networkRows.set([]);
    this.selectedNetworkId.set(null);
    this.domNodes.set([]);
    this.selectedDomNodeId.set('');
    this.apiEndpoints.set([]);
    this.selectedEndpointId.set('');
    this.lastGeneratedHttpText.set(null);
    this.statusMessage.set(null);
    if (this.backend) {
      this.previewTargets.set([]);
      this.activePreviewServerId = null;
      this.staticServerRunning.set(false);
      this.activePreviewUrl.set('');
    }
  }

  /** Hydrates active loopback preview servers for `workspaceRoot` on desktop. */
  async hydrateWorkspace(workspaceRoot: string): Promise<void> {
    const clean = workspaceRoot.trim();
    const prev = this.workspaceRoot().trim();
    if (clean && prev && clean !== prev) {
      this.resetWorkspace();
    }
    if (clean) {
      this.workspaceRoot.set(clean);
    }
    if (!this.backend) {
      return;
    }
    try {
      const running = await this.backend.listPreviewServers();
      const mapped: PreviewTarget[] = running.map((s) => ({
        id: s.id,
        label: `Static Live-Reload (:${s.port})`,
        url: `${s.url}/`,
        port: s.port,
        source: 'staticServer',
        running: true,
      }));
      this.previewTargets.set(mapped);
      if (mapped.length > 0 && !this.activePreviewUrl()) {
        this.activePreviewServerId = mapped[0].id;
        this.staticServerRunning.set(true);
        this.activePreviewUrl.set(mapped[0].url);
      }
    } catch {
      // Leave clean empty targets list if no server is running.
    }
  }

  async startStaticPreviewServer(
    rootDir = this.workspaceRoot(),
  ): Promise<PreviewServerHandle | null> {
    if (!this.backend || !rootDir) {
      return null;
    }
    try {
      const handle = await this.backend.startPreviewServer(rootDir, 0, true);
      this.activePreviewServerId = handle.id;
      this.staticServerRunning.set(true);
      const url = `${handle.url}/`;
      this.activePreviewUrl.set(url);
      const target: PreviewTarget = {
        id: handle.id,
        label: `Static Live-Reload (:${handle.port})`,
        url,
        port: handle.port,
        source: 'staticServer',
        running: true,
      };
      this.previewTargets.update((prev) => [
        target,
        ...prev.filter((item) => item.id !== handle.id),
      ]);
      this.statusMessage.set(
        `Started live-reload preview server on ${url} (SSE /___dc_live_reload active).`,
      );
      return handle;
    } catch (err) {
      this.statusMessage.set(
        `Failed to start preview server: ${err instanceof Error ? err.message : String(err)}`,
      );
      return null;
    }
  }

  async stopStaticPreviewServer(): Promise<boolean> {
    if (!this.backend || !this.activePreviewServerId) {
      this.staticServerRunning.set(false);
      return false;
    }
    const id = this.activePreviewServerId;
    const stopped = await this.backend.stopPreviewServer(id).catch(() => false);
    this.activePreviewServerId = null;
    this.staticServerRunning.set(false);
    this.previewTargets.update((prev) => prev.filter((t) => t.id !== id));
    this.statusMessage.set('Stopped static live-reload preview server.');
    return stopped;
  }

  async discoverCdp(port = 9222): Promise<readonly CdpTargetDescriptor[]> {
    if (!this.backend) {
      return [];
    }
    try {
      const targets = await this.backend.discoverCdpTargets(port);
      this.discoveredCdpTargets.set(targets);
      this.statusMessage.set(
        targets.length > 0
          ? `Discovered ${targets.length} CDP target(s) on 127.0.0.1:${port}.`
          : `No inspectable CDP targets on 127.0.0.1:${port}. Start Chrome with --remote-debugging-port=${port}.`,
      );
      return targets;
    } catch (err) {
      this.discoveredCdpTargets.set([]);
      this.statusMessage.set(
        `CDP discovery failed on :${port}: ${err instanceof Error ? err.message : String(err)}`,
      );
      return [];
    }
  }

  async connectCdp(wsUrl: string): Promise<boolean> {
    if (!this.backend) {
      return false;
    }
    try {
      const snap = await this.backend.connectCdp(wsUrl, (update) => {
        this.applyDevToolsSnapshot(update);
      });
      this.cdpConnected.set(true);
      this.cdpEndpoint.set(wsUrl);
      this.applyDevToolsSnapshot(snap);
      this.statusMessage.set(`Connected live CDP session to ${wsUrl}.`);
      return true;
    } catch (err) {
      this.cdpConnected.set(false);
      this.statusMessage.set(
        `CDP connect failed: ${err instanceof Error ? err.message : String(err)}`,
      );
      return false;
    }
  }

  async disconnectCdp(): Promise<void> {
    if (this.backend) {
      await this.backend.disconnectCdp().catch(() => false);
    }
    this.cdpConnected.set(false);
    this.cdpEndpoint.set('');
    this.statusMessage.set('Disconnected CDP DevTools session.');
  }

  async parseApiSpecification(
    spec: string,
    isGraphql: boolean,
  ): Promise<readonly ApiExplorerEndpoint[]> {
    if (!this.backend) {
      return this.apiEndpoints();
    }
    const endpoints = await this.backend.parseApiSpec(spec, isGraphql);
    this.apiEndpoints.set(endpoints);
    this.selectedEndpointId.set(endpoints[0]?.id ?? '');
    this.statusMessage.set(
      `Parsed ${endpoints.length} endpoint(s) from ${isGraphql ? 'GraphQL' : 'OpenAPI'} spec.`,
    );
    return endpoints;
  }

  private applyDevToolsSnapshot(snap: BackendDevToolsSnapshot): void {
    this.consoleRows.set(snap.consoleRows);
    this.networkRows.set(snap.networkRows);
    if (snap.domNodes.length > 0) {
      this.domNodes.set(snap.domNodes);
      if (!this.selectedDomNodeId()) {
        this.selectedDomNodeId.set(snap.domNodes[0].id);
      }
    }
    if (snap.networkRows.length > 0 && !this.selectedNetworkId()) {
      this.selectedNetworkId.set(snap.networkRows[0].id);
    }
  }

  readonly filteredEndpoints = computed<readonly ApiExplorerEndpoint[]>(() => {
    const protocol = this.apiProtocolFilter();
    const query = this.apiSearchQuery().trim().toLowerCase();
    return this.apiEndpoints().filter((ep) => {
      if (protocol !== 'all' && ep.protocol !== protocol) {
        return false;
      }
      if (!query) {
        return true;
      }
      return (
        ep.path.toLowerCase().includes(query) ||
        ep.summary.toLowerCase().includes(query) ||
        ep.group.toLowerCase().includes(query) ||
        ep.method.toLowerCase().includes(query)
      );
    });
  });

  readonly selectedEndpoint = computed<ApiExplorerEndpoint | null>(() => {
    const id = this.selectedEndpointId();
    const list = this.filteredEndpoints();
    return list.find((ep) => ep.id === id) ?? list[0] ?? null;
  });

  // --- Live Preview Actions ---
  selectPreviewTarget(targetId: string): void {
    const target = this.previewTargets().find((t) => t.id === targetId);
    if (!target) {
      return;
    }
    this.activePreviewUrl.set(target.url);
    this.reloadPreview();
  }

  setPreviewUrl(url: string): void {
    const clean = url.trim();
    if (clean) {
      this.activePreviewUrl.set(clean);
    }
  }

  reloadPreview(): void {
    this.previewReloadCount.update((count) => count + 1);
    if (this.backend && this.cdpConnected()) {
      void this.backend.reloadCdp(false);
    }
    this.statusMessage.set(`Reloaded live preview at ${this.activePreviewUrl() || '(no target)'}.`);
  }

  toggleStaticServer(): boolean {
    if (this.backend) {
      if (this.staticServerRunning()) {
        void this.stopStaticPreviewServer();
        return false;
      }
      void this.startStaticPreviewServer();
      return true;
    }

    let running = false;
    this.staticServerRunning.update((prev) => {
      running = !prev;
      return running;
    });
    this.previewTargets.update((list) =>
      list.map((target) => (target.source === 'staticServer' ? { ...target, running } : target)),
    );
    if (running) {
      this.activePreviewUrl.set('http://127.0.0.1:8088/index.html');
      this.statusMessage.set('Started built-in static Live-Reload server on 127.0.0.1:8088.');
    } else {
      this.statusMessage.set('Stopped static Live-Reload server.');
    }
    return running;
  }

  selectDevicePreset(presetId: string): void {
    if (this.devicePresets.some((p) => p.id === presetId)) {
      this.selectedPresetId.set(presetId);
    }
  }

  toggleRotate(): void {
    this.rotated.update((prev) => !prev);
  }

  adjustZoom(delta: number): void {
    this.previewZoom.update((z) => Math.min(150, Math.max(50, z + delta)));
  }

  // --- Component Preview Actions ---
  selectStory(storyId: string): void {
    this.selectedStoryId.set(storyId);
  }

  setPreviewTheme(themeId: string): void {
    this.previewThemeId.set(themeId);
  }

  updateStoryProp(storyId: string, propName: string, value: string | number | boolean): void {
    this.stories.update((list) =>
      list.map((story) =>
        story.id !== storyId
          ? story
          : {
              ...story,
              props: story.props.map((prop) =>
                prop.name === propName ? { ...prop, value } : prop,
              ),
            },
      ),
    );
  }

  // --- DevTools Actions ---
  setConsoleLevelFilter(level: 'all' | DevToolsConsoleLevel): void {
    this.consoleLevelFilter.set(level);
  }

  setConsoleSearchQuery(query: string): void {
    this.consoleSearchQuery.set(query);
  }

  evalConsoleExpression(expression: string): DevToolsConsoleRow | null {
    const clean = expression.trim();
    if (!clean) {
      return null;
    }

    if (this.backend) {
      if (!this.cdpConnected()) {
        const disconnectedRow: DevToolsConsoleRow = {
          id: this.nextId('con'),
          level: 'warn',
          timestamp: formatWebStudioConsoleTime(),
          message: `> ${clean}  =>  Not connected to a CDP target (attach to Chrome/Node first).`,
          sourceOrigin: 'cdp:offline',
          stackFrames: [],
        };
        this.consoleRows.update((rows) => [...rows, disconnectedRow]);
        return disconnectedRow;
      }
      const pendingId = this.nextId('con');
      const pendingRow: DevToolsConsoleRow = {
        id: pendingId,
        level: 'log',
        timestamp: formatWebStudioConsoleTime(),
        message: `> ${clean}`,
        sourceOrigin: 'cdp:eval',
        stackFrames: [],
      };
      this.consoleRows.update((rows) => [...rows, pendingRow]);
      void this.backend
        .evaluateCdp(clean)
        .then((res) => {
          this.consoleRows.update((rows) =>
            rows.map((r) =>
              r.id === pendingId
                ? {
                    ...r,
                    level: res.isException ? 'error' : 'log',
                    message: `> ${clean}  =>  ${res.valuePreview}`,
                  }
                : r,
            ),
          );
        })
        .catch((err) => {
          this.consoleRows.update((rows) =>
            rows.map((r) =>
              r.id === pendingId
                ? {
                    ...r,
                    level: 'error',
                    message: `> ${clean}  =>  Error: ${err instanceof Error ? err.message : String(err)}`,
                  }
                : r,
            ),
          );
        });
      return pendingRow;
    }

    let evaluated = `Evaluated(${clean})`;
    if (clean === 'location.href') {
      evaluated = JSON.stringify(this.activePreviewUrl());
    } else if (clean === 'window.innerWidth') {
      evaluated = String(this.effectiveViewport().width);
    } else if (clean === 'document.title') {
      evaluated = '"Dev Commander Live Preview"';
    } else if (clean.startsWith('getComputedStyle')) {
      evaluated = '"var(--dc-accent) -> resolved theme token"';
    }

    const row: DevToolsConsoleRow = {
      id: this.nextId('con'),
      level: 'log',
      timestamp: formatWebStudioConsoleTime(),
      message: `> ${clean}  =>  ${evaluated}`,
      sourceOrigin: 'repl:1',
      stackFrames: [
        {
          functionName: 'REPL.evaluate',
          filePath: '/workspace/apps/ide/src/app/app.ts',
          relPath: 'apps/ide/src/app/app.ts',
          line: 1,
          column: 1,
        },
      ],
    };

    this.consoleRows.update((rows) => [...rows, row]);
    return row;
  }

  clearConsole(): void {
    this.consoleRows.set([]);
  }

  setNetworkFilterQuery(query: string): void {
    this.networkFilterQuery.set(query);
  }

  selectNetworkRow(id: string): void {
    this.selectedNetworkId.set(id);
  }

  simulateNetworkRequest(): DevToolsNetworkRow | null {
    if (this.isDesktopRuntime()) {
      this.statusMessage.set(
        'Synthetic network capture is disabled in the desktop runtime. Attach a CDP target to capture live requests.',
      );
      return null;
    }
    const id = this.nextId('net');
    const row: DevToolsNetworkRow = {
      id,
      method: 'GET',
      url: `${this.activePreviewUrl().replace(/\/$/, '')}/api/v1/health`,
      path: '/api/v1/health',
      status: 200,
      statusText: 'OK',
      resourceType: 'fetch',
      sizeBytes: 312,
      durationMs: 16,
      startOffsetMs: 185,
      requestHeaders: [{ name: 'Accept', value: 'application/json' }],
      responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
      responsePreview: '{"status":"healthy","cdp":"connected"}',
    };
    this.networkRows.update((rows) => [row, ...rows]);
    this.selectedNetworkId.set(id);
    return row;
  }

  clearNetwork(): void {
    this.networkRows.set([]);
    this.selectedNetworkId.set(null);
  }

  buildCurlCommand(row: DevToolsNetworkRow): string {
    const parts: string[] = [`curl -X ${row.method} '${row.url}'`];
    for (const h of row.requestHeaders) {
      parts.push(`-H '${h.name}: ${h.value}'`);
    }
    if (row.requestBody) {
      parts.push(`-d '${row.requestBody}'`);
    }
    return parts.join(' \\\n  ');
  }

  buildHttpRequestFromNetwork(row: DevToolsNetworkRow): WebStudioHttpRequestEvent {
    const headerLines = row.requestHeaders.map((h) => `${h.name}: ${h.value}`);
    const sections = [
      `### Captured from DevTools Network (${row.status})`,
      `${row.method} ${row.url}`,
      ...headerLines,
    ];
    if (row.requestBody) {
      sections.push('', row.requestBody);
    }
    const httpFileText = sections.join('\n');
    this.lastGeneratedHttpText.set(httpFileText);
    return {
      method: row.method === 'WS' ? 'GET' : row.method,
      url: row.url,
      headers: row.requestHeaders,
      body: row.requestBody,
      httpFileText,
      sourceLabel: `DevTools Network: ${row.method} ${row.path}`,
    };
  }

  setDomSearchQuery(query: string): void {
    this.domSearchQuery.set(query);
  }

  selectDomNode(nodeId: string): void {
    this.selectedDomNodeId.set(nodeId);
  }

  updateBoxModelField(nodeId: string, field: DevToolsBoxModelKey, value: number): void {
    const clamped = Math.max(0, Math.min(2000, Math.round(value)));
    this.domNodes.update((nodes) =>
      nodes.map((node) =>
        node.id === nodeId
          ? {
              ...node,
              boxModel: {
                ...node.boxModel,
                [field]: clamped,
              },
            }
          : node,
      ),
    );
  }

  toggleCssDeclaration(nodeId: string, ruleId: string, property: string): void {
    this.domNodes.update((nodes) =>
      nodes.map((node) =>
        node.id !== nodeId
          ? node
          : {
              ...node,
              matchedRules: node.matchedRules.map((rule) =>
                rule.id !== ruleId
                  ? rule
                  : {
                      ...rule,
                      declarations: rule.declarations.map((decl) =>
                        decl.property === property ? { ...decl, enabled: !decl.enabled } : decl,
                      ),
                    },
              ),
            },
      ),
    );
  }

  // --- API Explorer Actions ---
  setApiProtocolFilter(protocol: 'all' | ApiExplorerProtocol): void {
    this.apiProtocolFilter.set(protocol);
  }

  setApiSearchQuery(query: string): void {
    this.apiSearchQuery.set(query);
  }

  selectEndpoint(endpointId: string): void {
    this.selectedEndpointId.set(endpointId);
  }

  generateHttpRequest(endpoint: ApiExplorerEndpoint): WebStudioHttpRequestEvent {
    const isGraphql = endpoint.protocol === 'graphql';
    const method = isGraphql ? 'GRAPHQL' : endpoint.method;
    const url = isGraphql
      ? 'http://localhost:3000/graphql'
      : `http://localhost:3000${endpoint.path.replace(/\{([^}]+)\}/g, '{{$1}}')}`;

    const headers: { readonly name: string; readonly value: string }[] = [
      { name: 'Accept', value: 'application/json' },
      ...(isGraphql || endpoint.sampleBody
        ? [{ name: 'Content-Type', value: 'application/json' }]
        : []),
      ...(endpoint.authRequired ? [{ name: 'Authorization', value: 'Bearer {{authToken}}' }] : []),
    ];

    const lines = [
      `@baseUrl = http://localhost:3000`,
      `### ${endpoint.summary}`,
      `${method} ${url.replace('http://localhost:3000', '{{baseUrl}}')}`,
      ...headers.map((h) => `${h.name}: ${h.value}`),
    ];
    if (endpoint.sampleBody) {
      lines.push('', endpoint.sampleBody);
    }

    const httpFileText = lines.join('\n');
    this.lastGeneratedHttpText.set(httpFileText);
    this.statusMessage.set(`Generated .http request for ${endpoint.method} ${endpoint.path}.`);

    return {
      method,
      url,
      headers,
      body: endpoint.sampleBody,
      httpFileText,
      sourceLabel: `API Explorer: ${endpoint.method} ${endpoint.path}`,
    };
  }

  private nextId(prefix: string): string {
    this.seq += 1;
    return `${prefix}-${this.seq}`;
  }
}
