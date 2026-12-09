import type {
  ApiExplorerTree as RustApiExplorerTree,
  CdpStreamMessage as RustCdpStreamMessage,
  DevToolsSnapshot as RustDevToolsSnapshot,
  DomNodeSnapshot as RustDomNode,
  HeapSnapshotDeltaRow as RustHeapSnapshotDeltaRow,
  OsProcessInfo as RustOsProcessInfo,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  ApiExplorerEndpoint,
  AttachProcessItem,
  BackendCdpEvalResult,
  BackendCpuProfileReport,
  BackendDevToolsSnapshot,
  BackendDiffFlameNode,
  BackendHeapSnapshotReport,
  BackendIdeSelfProfileReport,
  BackendNativeProfilerTool,
  CdpTargetDescriptor,
  DevToolsConsoleLevel,
  DevToolsConsoleRow,
  DevToolsDomNode,
  DevToolsNetworkRow,
  HeapDeltaEntry,
  PreviewServerHandle,
  ProfilerBackendApi,
  WebStudioBackendApi,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

function mapConsoleLevel(raw: string): DevToolsConsoleLevel {
  const lower = raw.toLowerCase();
  if (lower === 'error') return 'error';
  if (lower === 'warn' || lower === 'warning') return 'warn';
  if (lower === 'info') return 'info';
  return 'log';
}

function mapNetworkMethod(raw: string): DevToolsNetworkRow['method'] {
  const upper = raw.toUpperCase();
  if (
    upper === 'POST' ||
    upper === 'PUT' ||
    upper === 'PATCH' ||
    upper === 'DELETE' ||
    upper === 'WS'
  ) {
    return upper;
  }
  return 'GET';
}

function mapNetworkResourceType(raw: string): DevToolsNetworkRow['resourceType'] {
  const lower = raw.toLowerCase();
  if (lower.includes('xhr')) return 'xhr';
  if (lower.includes('doc')) return 'document';
  if (lower.includes('script')) return 'script';
  if (lower.includes('style')) return 'stylesheet';
  if (lower.includes('ws') || lower.includes('websocket')) return 'ws';
  return 'fetch';
}

function mapRustDevToolsSnapshot(snap: RustDevToolsSnapshot): BackendDevToolsSnapshot {
  const consoleRows: DevToolsConsoleRow[] = (snap.consoleLogs ?? []).map((log) => ({
    id: log.id,
    level: mapConsoleLevel(log.level),
    timestamp: new Date(log.timestampMs || Date.now()).toLocaleTimeString(),
    message: log.text,
    sourceOrigin: log.sourceUrl ? `${log.sourceUrl}:${log.lineNumber ?? 1}` : 'cdp:console',
    stackFrames: (log.stackTrace ?? []).map((f) => ({
      functionName: f.functionName || '(anonymous)',
      filePath: f.sourceFile ?? f.url,
      relPath: f.sourceFile ?? f.url,
      line: f.sourceLine ?? f.lineNumber ?? 1,
      column: f.sourceColumn ?? f.columnNumber ?? 1,
    })),
  }));

  const firstTs = snap.networkRequests?.[0]?.startTimestampMs ?? 0;
  const networkRows: DevToolsNetworkRow[] = (snap.networkRequests ?? []).map((r) => {
    let path = r.url;
    try {
      const parsed = new URL(r.url);
      path = `${parsed.pathname}${parsed.search}`;
    } catch {
      // Keep raw path when relative.
    }
    return {
      id: r.requestId,
      method: mapNetworkMethod(r.method),
      url: r.url,
      path,
      status: r.status || 0,
      statusText: r.statusText || '',
      resourceType: mapNetworkResourceType(r.resourceType),
      sizeBytes: r.sizeBytes,
      durationMs: Math.round(r.durationMs),
      startOffsetMs: Math.max(0, Math.round(r.startTimestampMs - firstTs)),
      requestHeaders: Object.entries(r.requestHeaders ?? {}).map(([name, value]) => ({
        name,
        value,
      })),
      responseHeaders: Object.entries(r.responseHeaders ?? {}).map(([name, value]) => ({
        name,
        value,
      })),
      requestBody: r.requestBody ?? undefined,
      responsePreview: r.responseBody ?? '',
    };
  });

  const domNodes: DevToolsDomNode[] = [];
  const cssMap = snap.cssInspections ?? {};
  const flattenDom = (node: RustDomNode, depth: number): void => {
    const css = cssMap[node.nodeId];
    const classAttr = node.attributes?.['class'] ?? '';
    const attributes = Object.entries(node.attributes ?? {}).map(([name, value]) => ({
      name,
      value,
    }));
    domNodes.push({
      id: `dom-${node.nodeId}`,
      tag: node.localName || node.nodeName.toLowerCase(),
      idAttr: node.attributes?.['id'],
      classes: classAttr.split(/\s+/).filter(Boolean),
      attributes,
      depth,
      sourceFile: '',
      relPath: '',
      sourceLine: 1,
      boxModel: css
        ? {
            marginTop: Math.round(css.boxModel.margin.top),
            marginRight: Math.round(css.boxModel.margin.right),
            marginBottom: Math.round(css.boxModel.margin.bottom),
            marginLeft: Math.round(css.boxModel.margin.left),
            borderTop: Math.round(css.boxModel.border.top),
            borderRight: Math.round(css.boxModel.border.top),
            borderBottom: Math.round(css.boxModel.border.top),
            borderLeft: Math.round(css.boxModel.border.top),
            paddingTop: Math.round(css.boxModel.padding.top),
            paddingRight: Math.round(css.boxModel.padding.left),
            paddingBottom: Math.round(css.boxModel.padding.top),
            paddingLeft: Math.round(css.boxModel.padding.left),
            contentWidth: Math.round(css.boxModel.contentWidth),
            contentHeight: Math.round(css.boxModel.contentHeight),
          }
        : {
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
      matchedRules: (css?.matchedRules ?? []).map((rule, idx) => ({
        id: `rule-${node.nodeId}-${idx}`,
        selector: rule.selector,
        specificity: `(${rule.specificity.join(',')})`,
        sourceFile: rule.sourceUrl ?? '',
        relPath: rule.sourceUrl ?? '',
        sourceLine: rule.lineNumber ?? 1,
        declarations: rule.properties.map((p) => ({
          property: p.name,
          value: p.value,
          resolvedValue: p.variableRef ?? undefined,
          enabled: true,
          overridden: p.overridden,
        })),
      })),
    });
    for (const child of node.children ?? []) {
      if (domNodes.length < 250) {
        flattenDom(child, depth + 1);
      }
    }
  };
  if (snap.domDocument) {
    flattenDom(snap.domDocument, 0);
  }

  return { consoleRows, networkRows, domNodes };
}

export class TauriWebStudioBackend implements WebStudioBackendApi {
  async startPreviewServer(
    rootDir: string,
    port = 0,
    injectLiveReload = true,
  ): Promise<PreviewServerHandle> {
    return invokeCommand<PreviewServerHandle>('devtools_start_preview_server', {
      rootDir,
      port,
      injectLiveReload,
    });
  }

  async stopPreviewServer(serverId: string): Promise<boolean> {
    return invokeCommand<boolean>('devtools_stop_preview_server', { serverId });
  }

  async listPreviewServers(): Promise<readonly PreviewServerHandle[]> {
    return invokeCommand<PreviewServerHandle[]>('devtools_list_preview_servers');
  }

  async discoverCdpTargets(port: number): Promise<readonly CdpTargetDescriptor[]> {
    return invokeCommand<CdpTargetDescriptor[]>('devtools_discover_cdp_targets', { port });
  }

  async connectCdp(
    wsUrl: string,
    onUpdate: (snapshot: BackendDevToolsSnapshot) => void,
  ): Promise<BackendDevToolsSnapshot> {
    const onEvent = createIpcChannel<RustCdpStreamMessage>((msg) => {
      onUpdate(mapRustDevToolsSnapshot(msg.snapshot));
    });
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_connect', {
      wsUrl,
      onEvent,
    });
    return mapRustDevToolsSnapshot(raw);
  }

  async disconnectCdp(): Promise<boolean> {
    return invokeCommand<boolean>('devtools_cdp_disconnect');
  }

  async evaluateCdp(expression: string): Promise<BackendCdpEvalResult> {
    return invokeCommand<BackendCdpEvalResult>('devtools_cdp_evaluate', { expression });
  }

  async getDom(depth = 4): Promise<BackendDevToolsSnapshot> {
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_get_dom', { depth });
    return mapRustDevToolsSnapshot(raw);
  }

  async inspectNode(nodeId: number): Promise<BackendDevToolsSnapshot> {
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_inspect_node', { nodeId });
    return mapRustDevToolsSnapshot(raw);
  }

  async reloadCdp(ignoreCache = false): Promise<void> {
    await invokeCommand<void>('devtools_cdp_reload', { ignoreCache });
  }

  async parseApiSpec(spec: string, isGraphql: boolean): Promise<readonly ApiExplorerEndpoint[]> {
    const tree = await invokeCommand<RustApiExplorerTree>('http_parse_api_spec', {
      spec,
      isGraphql,
    });
    return (tree.endpoints ?? []).map((ep) => {
      const upper = ep.method.toUpperCase();
      const method: ApiExplorerEndpoint['method'] =
        upper === 'POST' ||
        upper === 'PUT' ||
        upper === 'PATCH' ||
        upper === 'DELETE' ||
        upper === 'QUERY' ||
        upper === 'MUTATION'
          ? upper
          : isGraphql
            ? 'QUERY'
            : 'GET';
      return {
        id: ep.id,
        protocol: isGraphql ? 'graphql' : 'openapi3',
        group: ep.tags?.[0] ?? tree.title ?? 'API',
        method,
        path: ep.path,
        summary: ep.summary ?? `${ep.method} ${ep.path}`,
        authRequired: (ep.securitySchemes?.length ?? 0) > 0,
        requestSchema: '{}',
        responseSchema: '{}',
        sampleBody: ep.requestBodyExample ?? undefined,
        sourceFile: '',
        relPath: isGraphql ? 'schema.graphql' : 'openapi.json',
        sourceLine: 1,
      };
    });
  }

  async getCdpSnapshot(): Promise<BackendDevToolsSnapshot> {
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_snapshot');
    return mapRustDevToolsSnapshot(raw);
  }
}

export function extractCrossPlatformBasename(filePath: string): string {
  const parts = filePath.split(/[\\/]/).filter((p) => p.length > 0);
  return parts[parts.length - 1] ?? filePath;
}

function mapProcessRuntime(raw: string): AttachProcessItem['runtime'] {
  const lower = raw.toLowerCase();
  if (lower.includes('node') || lower.includes('bun')) return 'Node';
  if (lower.includes('deno')) return 'Deno';
  if (lower.includes('chrome') || lower.includes('chromium') || lower.includes('edge')) {
    return 'Chromium';
  }
  if (lower.includes('python')) return 'Python';
  return 'Rust';
}

export class TauriProfilerBackend implements ProfilerBackendApi {
  async loadCpuProfileFile(filePath: string): Promise<BackendCpuProfileReport> {
    return invokeCommand<BackendCpuProfileReport>('profile_load_cpu_file', { filePath });
  }

  async compareCpuProfileFiles(
    beforePath: string,
    afterPath: string,
    normalized: boolean,
  ): Promise<readonly BackendDiffFlameNode[]> {
    return invokeCommand<BackendDiffFlameNode[]>('profile_compare_cpu_files', {
      beforePath,
      afterPath,
      normalized,
    });
  }

  async loadHeapSnapshotFile(filePath: string): Promise<BackendHeapSnapshotReport> {
    return invokeCommand<BackendHeapSnapshotReport>('profile_load_heap_file', { filePath });
  }

  async compareHeapSnapshotFiles(
    beforePath: string,
    afterPath: string,
  ): Promise<readonly HeapDeltaEntry[]> {
    const rows = await invokeCommand<RustHeapSnapshotDeltaRow[]>('profile_compare_heap_files', {
      beforePath,
      afterPath,
    });
    return rows.map((r, idx) => ({
      id: `heap-delta-${idx + 1}`,
      constructorName: r.constructorName,
      category: r.isSuspectedLeak ? 'Leak Suspect' : 'Heap Delta',
      snapshotACount: 0,
      snapshotBCount: Math.max(0, r.deltaObjects),
      countDelta: r.deltaObjects,
      shallowSizeKb: Math.round(r.deltaShallowBytes / 1024),
      retainedSizeKb: Math.round(r.deltaRetainedBytes / 1024),
      retainedDeltaKb: Math.round(r.deltaRetainedBytes / 1024),
      leakSuspect: r.isSuspectedLeak,
      filePath: afterPath,
      relPath: extractCrossPlatformBasename(afterPath),
      line: 1,
    }));
  }

  async captureV8CpuProfile(wsUrl: string, durationMs = 3_000): Promise<BackendCpuProfileReport> {
    return invokeCommand<BackendCpuProfileReport>('profile_capture_v8_cpu', {
      wsUrl,
      durationMs,
    });
  }

  async captureV8HeapSnapshot(wsUrl: string): Promise<BackendHeapSnapshotReport> {
    return invokeCommand<BackendHeapSnapshotReport>('profile_capture_v8_heap', { wsUrl });
  }

  async detectNativeProfilers(): Promise<readonly BackendNativeProfilerTool[]> {
    return invokeCommand<BackendNativeProfilerTool[]>('profile_detect_native_profilers');
  }

  async listAttachableProcesses(): Promise<readonly AttachProcessItem[]> {
    const rows = await invokeCommand<RustOsProcessInfo[]>('debug_list_attachable_processes');
    return rows.map((p) => {
      const runtime = mapProcessRuntime(p.runtime);
      return {
        pid: p.pid,
        name: p.name,
        runtime,
        commandLine: p.commandLine,
        debugPort: p.debugPort ?? null,
        cpuPct: 0,
        memoryMb: 0,
        requiresElevatedPermission: runtime === 'Rust',
      };
    });
  }

  async getIdeSelfProfile(): Promise<BackendIdeSelfProfileReport> {
    return invokeCommand<BackendIdeSelfProfileReport>('profile_ide_self');
  }

  async recordEditorFrame(frameMs: number): Promise<void> {
    await invokeCommand<void>('profile_record_editor_frame', { frameMs });
  }

  async recordIpcMetric(command: string, durationMs: number): Promise<void> {
    await invokeCommand<void>('profile_record_ipc_metric', { command, durationMs });
  }

  async resetIdeSelfProfile(): Promise<BackendIdeSelfProfileReport> {
    return invokeCommand<BackendIdeSelfProfileReport>('profile_reset_ide_self');
  }

  async pickFile(title: string, extensions: readonly string[]): Promise<string | null> {
    return invokeCommand<string | null>('pick_file_dialog', {
      title,
      extensions: [...extensions],
    });
  }
}

export function createWebStudioBackend(): WebStudioBackendApi | null {
  return isDesktopRuntime() ? new TauriWebStudioBackend() : null;
}

export function createProfilerBackend(): ProfilerBackendApi | null {
  return isDesktopRuntime() ? new TauriProfilerBackend() : null;
}

// ---------------------------------------------------------------------------
// Prompt 058: Real Open VSX Marketplace, WASM Sandbox, Remote SSH/K8s & Live Share
// ---------------------------------------------------------------------------
