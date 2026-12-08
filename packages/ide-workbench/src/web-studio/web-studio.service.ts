import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  ApiExplorerEndpoint,
  ApiExplorerProtocol,
  ComponentStoryItem,
  DevToolsBoxModelKey,
  DevToolsConsoleLevel,
  DevToolsConsoleRow,
  DevToolsDomNode,
  DevToolsNetworkRow,
  DevicePreset,
  PreviewTarget,
  WebStudioHttpRequestEvent,
} from './web-studio.models';

export interface PreviewServerHandle {
  readonly id: string;
  readonly url: string;
  readonly port: number;
  readonly rootDir: string;
  readonly liveReload: boolean;
}

export interface CdpTargetDescriptor {
  readonly id: string;
  readonly title: string;
  readonly targetType: string;
  readonly url: string;
  readonly webSocketDebuggerUrl: string;
}

export interface BackendDevToolsSnapshot {
  readonly consoleRows: readonly DevToolsConsoleRow[];
  readonly networkRows: readonly DevToolsNetworkRow[];
  readonly domNodes: readonly DevToolsDomNode[];
}

export interface BackendCdpEvalResult {
  readonly valuePreview: string;
  readonly valueType: string;
  readonly isException: boolean;
  readonly exceptionText?: string | null;
}

export interface WebStudioBackendApi {
  startPreviewServer(
    rootDir: string,
    port?: number,
    injectLiveReload?: boolean,
  ): Promise<PreviewServerHandle>;
  stopPreviewServer(serverId: string): Promise<boolean>;
  listPreviewServers(): Promise<readonly PreviewServerHandle[]>;
  discoverCdpTargets(port: number): Promise<readonly CdpTargetDescriptor[]>;
  connectCdp(
    wsUrl: string,
    onUpdate: (snapshot: BackendDevToolsSnapshot) => void,
  ): Promise<BackendDevToolsSnapshot>;
  disconnectCdp(): Promise<boolean>;
  evaluateCdp(expression: string): Promise<BackendCdpEvalResult>;
  getDom(depth?: number): Promise<BackendDevToolsSnapshot>;
  inspectNode(nodeId: number): Promise<BackendDevToolsSnapshot>;
  reloadCdp(ignoreCache?: boolean): Promise<void>;
  parseApiSpec(spec: string, isGraphql: boolean): Promise<readonly ApiExplorerEndpoint[]>;
}

export const WEB_STUDIO_BACKEND_API = new InjectionToken<WebStudioBackendApi | null>(
  'DC_WEB_STUDIO_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);

export const WEB_STUDIO_DEVICE_PRESETS: readonly DevicePreset[] = [
  { id: 'iphone', name: 'iPhone 390x844', width: 390, height: 844, category: 'mobile', dpr: 3 },
  { id: 'pixel', name: 'Pixel 412x915', width: 412, height: 915, category: 'mobile', dpr: 2.6 },
  { id: 'ipad', name: 'iPad 768x1024', width: 768, height: 1024, category: 'tablet', dpr: 2 },
  {
    id: 'desktop-1280',
    name: 'Desktop 1280x800',
    width: 1280,
    height: 800,
    category: 'desktop',
    dpr: 1,
  },
  {
    id: 'desktop-1440',
    name: '1440x900',
    width: 1440,
    height: 900,
    category: 'desktop',
    dpr: 2,
  },
];

export const WEB_STUDIO_PREVIEW_THEMES: readonly { readonly id: string; readonly label: string }[] =
  [
    { id: 'islands-light', label: 'Islands Light' },
    { id: 'islands-dark', label: 'Islands Dark' },
    { id: 'darcula', label: 'Darcula' },
    { id: 'catppuccin-mocha', label: 'Catppuccin Mocha' },
    { id: 'solarized-light', label: 'Solarized Light' },
    { id: 'high-contrast-dark', label: 'High Contrast Dark' },
  ];

const INITIAL_TARGETS: readonly PreviewTarget[] = [
  {
    id: 'target-ide',
    label: 'Dev Commander IDE (:1460)',
    url: 'http://localhost:1460',
    port: 1460,
    source: 'devServer',
    running: true,
  },
  {
    id: 'target-api',
    label: 'Workspace API Docs (:3000)',
    url: 'http://localhost:3000/docs',
    port: 3000,
    source: 'devServer',
    running: true,
  },
  {
    id: 'target-angular',
    label: 'Angular Portal (:4200)',
    url: 'http://localhost:4200',
    port: 4200,
    source: 'devServer',
    running: true,
  },
  {
    id: 'target-vite',
    label: 'Svelte / Vite Preview (:5173)',
    url: 'http://localhost:5173',
    port: 5173,
    source: 'devServer',
    running: true,
  },
  {
    id: 'target-static',
    label: 'Static Live-Reload Server (:8088)',
    url: 'http://127.0.0.1:8088/index.html',
    port: 8088,
    source: 'staticServer',
    running: false,
  },
];

const INITIAL_STORIES: readonly ComponentStoryItem[] = [
  {
    id: 'story-action-btn',
    componentName: 'DcToolbarAction',
    framework: 'Angular',
    filePath: '/workspace/packages/ui-kit/src/components/dropdown.component.ts',
    relPath: 'packages/ui-kit/src/components/dropdown.component.ts',
    line: 24,
    description: 'Accessible Islands toolbar button with semantic icon tone and badge support.',
    wcagContrastRatio: 7.4,
    props: [
      { name: 'label', kind: 'string', value: 'Deploy Preview' },
      { name: 'variant', kind: 'enum', value: 'accent', options: ['default', 'accent', 'danger'] },
      { name: 'disabled', kind: 'boolean', value: false },
      { name: 'badgeCount', kind: 'number', value: 3 },
    ],
  },
  {
    id: 'story-status-banner',
    componentName: 'DcStatusCallout',
    framework: 'Angular',
    filePath: '/workspace/packages/ui-kit/src/components/toast-host.component.ts',
    relPath: 'packages/ui-kit/src/components/toast-host.component.ts',
    line: 18,
    description: 'Live-region callout surface verified across Light, Dark, and High Contrast.',
    wcagContrastRatio: 8.9,
    props: [
      { name: 'heading', kind: 'string', value: 'Hot Reload Connected' },
      { name: 'severity', kind: 'enum', value: 'info', options: ['info', 'success', 'warning'] },
      { name: 'dismissible', kind: 'boolean', value: true },
      { name: 'elevation', kind: 'number', value: 1 },
    ],
  },
  {
    id: 'story-svelte-card',
    componentName: 'TokenSwatchCard.svelte',
    framework: 'Svelte',
    filePath: '/workspace/apps/web-demo/src/lib/TokenSwatchCard.svelte',
    relPath: 'apps/web-demo/src/lib/TokenSwatchCard.svelte',
    line: 12,
    description: 'Isolated Svelte component preview bound to CSS custom properties (--dc-*).',
    wcagContrastRatio: 6.8,
    props: [
      { name: 'tokenName', kind: 'string', value: '--dc-accent' },
      { name: 'compact', kind: 'boolean', value: false },
      { name: 'radiusPx', kind: 'number', value: 8 },
      { name: 'surface', kind: 'enum', value: 'surface', options: ['surface', 'header', 'editor'] },
    ],
  },
];

const INITIAL_CONSOLE_ROWS: readonly DevToolsConsoleRow[] = [
  {
    id: 'con-1',
    level: 'info',
    timestamp: '10:21:03.112',
    message: '[CDP] Attached to http://localhost:1460 (Source maps loaded: 42 modules)',
    sourceOrigin: 'cdp-bridge.ts:19',
    stackFrames: [
      {
        functionName: 'attachPreviewBridge',
        filePath: '/workspace/apps/ide/src/app/app.ts',
        relPath: 'apps/ide/src/app/app.ts',
        line: 54,
        column: 12,
      },
    ],
  },
  {
    id: 'con-2',
    level: 'log',
    timestamp: '10:21:04.408',
    message: 'ThemeService hydrated theme="islands-dark" editorScheme="one-dark"',
    sourceOrigin: 'theme.service.ts:126',
    objectPreview: '{ ideThemeId: "islands-dark", uiZoom: 100, compactMode: false }',
    stackFrames: [
      {
        functionName: 'ThemeService.applyTheme',
        filePath: '/workspace/packages/ui-kit/src/theme.service.ts',
        relPath: 'packages/ui-kit/src/theme.service.ts',
        line: 126,
        column: 7,
      },
    ],
  },
  {
    id: 'con-3',
    level: 'warn',
    timestamp: '10:21:06.890',
    message: 'CSS custom property --dc-legacy-accent is deprecated; use --dc-accent instead.',
    sourceOrigin: 'themes.css:36',
    stackFrames: [
      {
        functionName: 'resolveCssTokens',
        filePath: '/workspace/packages/ui-kit/styles/themes.css',
        relPath: 'packages/ui-kit/styles/themes.css',
        line: 36,
        column: 3,
      },
    ],
  },
  {
    id: 'con-4',
    level: 'error',
    timestamp: '10:21:08.015',
    message: 'TypeError: Cannot read properties of undefined (reading "viewportRows")',
    sourceOrigin: 'super-editor.component.ts:218',
    stackFrames: [
      {
        functionName: 'SuperEditorComponent.syncViewport',
        filePath: '/workspace/packages/super-editor/src/super-editor.component.ts',
        relPath: 'packages/super-editor/src/super-editor.component.ts',
        line: 218,
        column: 24,
      },
      {
        functionName: 'IdeShellComponent.onResize',
        filePath: '/workspace/apps/ide/src/app/app.ts',
        relPath: 'apps/ide/src/app/app.ts',
        line: 312,
        column: 9,
      },
    ],
  },
];

const INITIAL_NETWORK_ROWS: readonly DevToolsNetworkRow[] = [
  {
    id: 'net-1',
    method: 'GET',
    url: 'http://localhost:3000/api/v1/workspaces',
    path: '/api/v1/workspaces',
    status: 200,
    statusText: 'OK',
    resourceType: 'fetch',
    sizeBytes: 4_820,
    durationMs: 28,
    startOffsetMs: 12,
    requestHeaders: [
      { name: 'Accept', value: 'application/json' },
      { name: 'X-Workspace-Id', value: 'dev-commander' },
    ],
    responseHeaders: [
      { name: 'Content-Type', value: 'application/json; charset=utf-8' },
      { name: 'Cache-Control', value: 'no-store' },
    ],
    responsePreview: '{"items":[{"id":"ws-1","name":"dev-commander","crates":18,"packages":6}]}',
  },
  {
    id: 'net-2',
    method: 'POST',
    url: 'http://localhost:3000/graphql',
    path: '/graphql',
    status: 200,
    statusText: 'OK',
    resourceType: 'fetch',
    sizeBytes: 2_310,
    durationMs: 41,
    startOffsetMs: 44,
    requestHeaders: [
      { name: 'Content-Type', value: 'application/json' },
      { name: 'Accept', value: 'application/json' },
    ],
    requestBody: '{"query":"query WorkspaceOverview { workspace { name branch openTabs } }"}',
    responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
    responsePreview: '{"data":{"workspace":{"name":"dev-commander","branch":"main","openTabs":4}}}',
  },
  {
    id: 'net-3',
    method: 'GET',
    url: 'http://localhost:1460/styles/themes.css',
    path: '/styles/themes.css',
    status: 200,
    statusText: 'OK',
    resourceType: 'stylesheet',
    sizeBytes: 24_193,
    durationMs: 11,
    startOffsetMs: 2,
    requestHeaders: [{ name: 'Accept', value: 'text/css' }],
    responseHeaders: [{ name: 'Content-Type', value: 'text/css' }],
    responsePreview: ':root { --dc-bg-surface: #ffffff; --dc-accent: #2563eb; /* 24 themes */ }',
  },
  {
    id: 'net-4',
    method: 'POST',
    url: 'http://localhost:3000/api/v1/workspaces/ws-1/tasks',
    path: '/api/v1/workspaces/ws-1/tasks',
    status: 201,
    statusText: 'Created',
    resourceType: 'xhr',
    sizeBytes: 642,
    durationMs: 64,
    startOffsetMs: 92,
    requestHeaders: [
      { name: 'Content-Type', value: 'application/json' },
      { name: 'Authorization', value: 'Bearer {{token}}' },
    ],
    requestBody: '{"label":"pnpm check","group":"test"}',
    responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
    responsePreview: '{"id":"task-409","status":"queued","createdAt":"2026-12-04T22:21:08Z"}',
  },
  {
    id: 'net-5',
    method: 'GET',
    url: 'http://localhost:3000/api/v1/diagnostics/stale',
    path: '/api/v1/diagnostics/stale',
    status: 404,
    statusText: 'Not Found',
    resourceType: 'fetch',
    sizeBytes: 184,
    durationMs: 19,
    startOffsetMs: 162,
    requestHeaders: [{ name: 'Accept', value: 'application/json' }],
    responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
    responsePreview: '{"error":"Diagnostic snapshot expired"}',
  },
];

const INITIAL_DOM_NODES: readonly DevToolsDomNode[] = [
  {
    id: 'dom-root',
    tag: 'main',
    idAttr: 'ide-workbench',
    classes: ['dc-shell', 'dc-islands-layout'],
    attributes: [{ name: 'data-dc-theme', value: 'islands-dark' }],
    depth: 0,
    sourceFile: '/workspace/apps/ide/src/app/app.html',
    relPath: 'apps/ide/src/app/app.html',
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
      paddingTop: 8,
      paddingRight: 8,
      paddingBottom: 8,
      paddingLeft: 8,
      contentWidth: 1264,
      contentHeight: 784,
    },
    matchedRules: [
      {
        id: 'rule-root-1',
        selector: '.dc-shell.dc-islands-layout',
        sourceFile: '/workspace/apps/ide/src/styles.css',
        relPath: 'apps/ide/src/styles.css',
        sourceLine: 14,
        specificity: '(0,2,0)',
        declarations: [
          {
            property: 'background',
            value: 'var(--dc-bg-canvas)',
            resolvedValue: 'Islands Canvas Surface',
            overridden: false,
            enabled: true,
          },
          {
            property: 'gap',
            value: 'var(--dc-gap-island)',
            resolvedValue: '8px',
            overridden: false,
            enabled: true,
          },
        ],
      },
    ],
  },
  {
    id: 'dom-toolbar',
    tag: 'header',
    idAttr: 'main-toolbar',
    classes: ['dc-toolbar', 'dc-elevated'],
    textPreview: 'dev-commander (main) | Run | Debug',
    attributes: [{ name: 'role', value: 'banner' }],
    depth: 1,
    sourceFile: '/workspace/apps/ide/src/app/app.html',
    relPath: 'apps/ide/src/app/app.html',
    sourceLine: 18,
    boxModel: {
      marginTop: 0,
      marginRight: 0,
      marginBottom: 8,
      marginLeft: 0,
      borderTop: 1,
      borderRight: 1,
      borderBottom: 1,
      borderLeft: 1,
      paddingTop: 4,
      paddingRight: 12,
      paddingBottom: 4,
      paddingLeft: 12,
      contentWidth: 1240,
      contentHeight: 32,
    },
    matchedRules: [
      {
        id: 'rule-tb-1',
        selector: '.dc-toolbar',
        sourceFile: '/workspace/apps/ide/src/styles.css',
        relPath: 'apps/ide/src/styles.css',
        sourceLine: 42,
        specificity: '(0,1,0)',
        declarations: [
          {
            property: 'height',
            value: 'var(--dc-toolbar-h)',
            resolvedValue: '40px',
            overridden: false,
            enabled: true,
          },
          {
            property: 'background',
            value: 'var(--dc-bg-header)',
            resolvedValue: 'Header Surface',
            overridden: false,
            enabled: true,
          },
          {
            property: 'border-radius',
            value: 'var(--dc-radius-sm)',
            resolvedValue: '6px',
            overridden: true,
            enabled: true,
          },
        ],
      },
      {
        id: 'rule-tb-2',
        selector: '#main-toolbar.dc-elevated',
        sourceFile: '/workspace/apps/ide/src/styles.css',
        relPath: 'apps/ide/src/styles.css',
        sourceLine: 58,
        specificity: '(1,1,0)',
        declarations: [
          {
            property: 'border-radius',
            value: 'var(--dc-radius-md)',
            resolvedValue: '10px',
            overridden: false,
            enabled: true,
          },
          {
            property: 'border-color',
            value: 'var(--dc-border)',
            resolvedValue: 'Theme Border',
            overridden: false,
            enabled: true,
          },
        ],
      },
    ],
  },
  {
    id: 'dom-editor',
    tag: 'dc-super-editor',
    classes: ['dc-island-card', 'dc-editor-pane'],
    textPreview: 'crates/dc-ai/src/agent.rs',
    attributes: [{ name: 'data-mode', value: 'source' }],
    depth: 2,
    sourceFile: '/workspace/packages/super-editor/src/super-editor.component.ts',
    relPath: 'packages/super-editor/src/super-editor.component.ts',
    sourceLine: 32,
    boxModel: {
      marginTop: 0,
      marginRight: 8,
      marginBottom: 0,
      marginLeft: 0,
      borderTop: 1,
      borderRight: 1,
      borderBottom: 1,
      borderLeft: 1,
      paddingTop: 0,
      paddingRight: 0,
      paddingBottom: 0,
      paddingLeft: 0,
      contentWidth: 840,
      contentHeight: 610,
    },
    matchedRules: [
      {
        id: 'rule-ed-1',
        selector: '.dc-editor-pane',
        sourceFile: '/workspace/packages/super-editor/src/super-editor.component.ts',
        relPath: 'packages/super-editor/src/super-editor.component.ts',
        sourceLine: 88,
        specificity: '(0,1,0)',
        declarations: [
          {
            property: 'background',
            value: 'var(--ed-bg)',
            resolvedValue: 'Editor Surface',
            overridden: false,
            enabled: true,
          },
          {
            property: 'color',
            value: 'var(--ed-text)',
            resolvedValue: 'Editor Foreground',
            overridden: false,
            enabled: true,
          },
        ],
      },
    ],
  },
];

const INITIAL_API_ENDPOINTS: readonly ApiExplorerEndpoint[] = [
  {
    id: 'api-oa-1',
    protocol: 'openapi3',
    group: 'Workspaces (OpenAPI 3.1)',
    method: 'GET',
    path: '/api/v1/workspaces',
    summary: 'List indexed workspaces, crates, and pnpm packages',
    authRequired: true,
    requestSchema: 'query: { includeArchived?: boolean, limit?: number }',
    responseSchema: '{ items: WorkspaceSummary[], total: number }',
    sourceFile: '/workspace/openapi.yaml',
    relPath: 'openapi.yaml',
    sourceLine: 28,
  },
  {
    id: 'api-oa-2',
    protocol: 'openapi3',
    group: 'Workspaces (OpenAPI 3.1)',
    method: 'POST',
    path: '/api/v1/workspaces/{id}/tasks',
    summary: 'Trigger a workspace build or test task asynchronously',
    authRequired: true,
    requestSchema: '{ label: string, command: string, args: string[] }',
    responseSchema: '{ id: string, status: "queued" | "running" }',
    sampleBody:
      '{\n  "label": "Full Verification Gate",\n  "command": "pnpm",\n  "args": ["check"]\n}',
    sourceFile: '/workspace/openapi.yaml',
    relPath: 'openapi.yaml',
    sourceLine: 74,
  },
  {
    id: 'api-oa-3',
    protocol: 'openapi3',
    group: 'Sessions (OpenAPI 3.1)',
    method: 'DELETE',
    path: '/api/v1/sessions/{sessionId}',
    summary: 'Terminate an active remote preview or debug session',
    authRequired: true,
    requestSchema: 'path: { sessionId: string }',
    responseSchema: '204 No Content',
    sourceFile: '/workspace/openapi.yaml',
    relPath: 'openapi.yaml',
    sourceLine: 118,
  },
  {
    id: 'api-gql-1',
    protocol: 'graphql',
    group: 'GraphQL Queries',
    method: 'QUERY',
    path: 'workspaceOverview',
    summary: 'Fetch active git branch, diagnostics summary, and open editor tabs',
    authRequired: false,
    requestSchema: 'query WorkspaceOverview($root: String!)',
    responseSchema: '{ workspace { name branch diagnostics { errors warnings } } }',
    sampleBody:
      'query WorkspaceOverview($root: String!) {\n  workspace(root: $root) {\n    name\n    branch\n    diagnostics {\n      errors\n      warnings\n    }\n  }\n}',
    sourceFile: '/workspace/schema.graphql',
    relPath: 'schema.graphql',
    sourceLine: 12,
  },
  {
    id: 'api-gql-2',
    protocol: 'graphql',
    group: 'GraphQL Mutations',
    method: 'MUTATION',
    path: 'triggerIndexRebuild',
    summary: 'Rebuild FTS5 full-text and Tree-sitter symbol index for current repo',
    authRequired: true,
    requestSchema: 'mutation TriggerIndexRebuild($force: Boolean!)',
    responseSchema: '{ triggerIndexRebuild { indexedFiles durationMs } }',
    sampleBody:
      'mutation TriggerIndexRebuild($force: Boolean!) {\n  triggerIndexRebuild(force: $force) {\n    indexedFiles\n    durationMs\n  }\n}',
    sourceFile: '/workspace/schema.graphql',
    relPath: 'schema.graphql',
    sourceLine: 44,
  },
];

function formatConsoleTime(): string {
  const now = new Date();
  const hh = String(now.getHours()).padStart(2, '0');
  const mm = String(now.getMinutes()).padStart(2, '0');
  const ss = String(now.getSeconds()).padStart(2, '0');
  const ms = String(now.getMilliseconds()).padStart(3, '0');
  return `${hh}:${mm}:${ss}.${ms}`;
}

@Injectable({ providedIn: 'root' })
export class WebStudioService {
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
    this.useDemoData ? INITIAL_TARGETS : [],
  );
  readonly activePreviewUrl = signal<string>(this.useDemoData ? INITIAL_TARGETS[0].url : '');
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
  readonly stories = signal<readonly ComponentStoryItem[]>(this.useDemoData ? INITIAL_STORIES : []);
  readonly selectedStoryId = signal<string>(this.useDemoData ? INITIAL_STORIES[0].id : '');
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
    this.useDemoData ? INITIAL_CONSOLE_ROWS : [],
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
    this.useDemoData ? INITIAL_NETWORK_ROWS : [],
  );
  readonly networkFilterQuery = signal<string>('');
  readonly selectedNetworkId = signal<string | null>(
    this.useDemoData ? INITIAL_NETWORK_ROWS[0].id : null,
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

  readonly domNodes = signal<readonly DevToolsDomNode[]>(this.useDemoData ? INITIAL_DOM_NODES : []);
  readonly domSearchQuery = signal<string>('');
  readonly selectedDomNodeId = signal<string>(this.useDemoData ? INITIAL_DOM_NODES[1].id : '');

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
    this.useDemoData ? INITIAL_API_ENDPOINTS : [],
  );
  readonly apiProtocolFilter = signal<'all' | ApiExplorerProtocol>('all');
  readonly apiSearchQuery = signal<string>('');
  readonly selectedEndpointId = signal<string>(this.useDemoData ? INITIAL_API_ENDPOINTS[0].id : '');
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
          timestamp: formatConsoleTime(),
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
        timestamp: formatConsoleTime(),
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
      timestamp: formatConsoleTime(),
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
