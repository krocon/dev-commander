import { InjectionToken } from '@angular/core';
export type WebStudioTab = 'preview' | 'components' | 'devtools' | 'apiExplorer';

export type DevToolsSubTab = 'console' | 'network' | 'domCss';

export interface DevicePreset {
  readonly id: string;
  readonly name: string;
  readonly width: number;
  readonly height: number;
  readonly category: 'mobile' | 'tablet' | 'desktop';
  readonly dpr: number;
}

export interface PreviewTarget {
  readonly id: string;
  readonly label: string;
  readonly url: string;
  readonly port: number;
  readonly source: 'devServer' | 'staticServer';
  readonly running: boolean;
}

export type ComponentPropKind = 'string' | 'boolean' | 'number' | 'enum';

export interface ComponentStoryProp {
  readonly name: string;
  readonly kind: ComponentPropKind;
  readonly value: string | number | boolean;
  readonly options?: readonly string[];
}

export interface ComponentStoryItem {
  readonly id: string;
  readonly componentName: string;
  readonly framework: 'Angular' | 'React' | 'Vue' | 'Svelte';
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly description: string;
  readonly wcagContrastRatio: number;
  readonly props: readonly ComponentStoryProp[];
}

export type DevToolsConsoleLevel = 'log' | 'info' | 'warn' | 'error';

export interface DevToolsStackFrame {
  readonly functionName: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
}

export interface DevToolsConsoleRow {
  readonly id: string;
  readonly level: DevToolsConsoleLevel;
  readonly timestamp: string;
  readonly message: string;
  readonly sourceOrigin: string;
  readonly objectPreview?: string;
  readonly stackFrames: readonly DevToolsStackFrame[];
}

export interface DevToolsHeaderPair {
  readonly name: string;
  readonly value: string;
}

export type DevToolsNetworkMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE' | 'WS';

export type DevToolsResourceType = 'fetch' | 'xhr' | 'document' | 'script' | 'stylesheet' | 'ws';

export interface DevToolsNetworkRow {
  readonly id: string;
  readonly method: DevToolsNetworkMethod;
  readonly url: string;
  readonly path: string;
  readonly status: number;
  readonly statusText: string;
  readonly resourceType: DevToolsResourceType;
  readonly sizeBytes: number;
  readonly durationMs: number;
  readonly startOffsetMs: number;
  readonly requestHeaders: readonly DevToolsHeaderPair[];
  readonly responseHeaders: readonly DevToolsHeaderPair[];
  readonly requestBody?: string;
  readonly responsePreview: string;
}

export interface DevToolsBoxModel {
  readonly marginTop: number;
  readonly marginRight: number;
  readonly marginBottom: number;
  readonly marginLeft: number;
  readonly borderTop: number;
  readonly borderRight: number;
  readonly borderBottom: number;
  readonly borderLeft: number;
  readonly paddingTop: number;
  readonly paddingRight: number;
  readonly paddingBottom: number;
  readonly paddingLeft: number;
  readonly contentWidth: number;
  readonly contentHeight: number;
}

export type DevToolsBoxModelKey = keyof DevToolsBoxModel;

export interface DevToolsCssDeclaration {
  readonly property: string;
  readonly value: string;
  readonly resolvedValue?: string;
  readonly overridden: boolean;
  readonly enabled: boolean;
}

export interface DevToolsCssRule {
  readonly id: string;
  readonly selector: string;
  readonly sourceFile: string;
  readonly relPath: string;
  readonly sourceLine: number;
  readonly specificity: string;
  readonly declarations: readonly DevToolsCssDeclaration[];
}

export interface DevToolsDomNode {
  readonly id: string;
  readonly tag: string;
  readonly idAttr?: string;
  readonly classes: readonly string[];
  readonly textPreview?: string;
  readonly attributes: readonly DevToolsHeaderPair[];
  readonly depth: number;
  readonly sourceFile: string;
  readonly relPath: string;
  readonly sourceLine: number;
  readonly boxModel: DevToolsBoxModel;
  readonly matchedRules: readonly DevToolsCssRule[];
}

export type ApiExplorerProtocol = 'openapi3' | 'graphql';

export type ApiExplorerMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE' | 'QUERY' | 'MUTATION';

export interface ApiExplorerEndpoint {
  readonly id: string;
  readonly protocol: ApiExplorerProtocol;
  readonly group: string;
  readonly method: ApiExplorerMethod;
  readonly path: string;
  readonly summary: string;
  readonly authRequired: boolean;
  readonly requestSchema: string;
  readonly responseSchema: string;
  readonly sampleBody?: string;
  readonly sourceFile: string;
  readonly relPath: string;
  readonly sourceLine: number;
}

export interface WebStudioLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
  readonly label?: string;
}

export interface WebStudioHttpRequestEvent {
  readonly method: string;
  readonly url: string;
  readonly headers: readonly DevToolsHeaderPair[];
  readonly body?: string;
  readonly httpFileText: string;
  readonly sourceLabel: string;
}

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
