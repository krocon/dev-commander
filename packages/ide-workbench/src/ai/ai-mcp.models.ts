export type McpTransportKind = 'stdio' | 'sse' | 'streamableHttp';

export type McpAuthKind = 'none' | 'bearer' | 'oAuth2';

export interface McpOAuthConfig {
  readonly clientId?: string | null;
  readonly scopes?: readonly string[];
  readonly authorizationServer?: string | null;
}

export type McpServerSource =
  'user' | 'projectMcpJson' | 'projectVscodeMcpJson' | 'importedClaudeDesktop' | 'importedCursor';

export interface McpServerConfig {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly enabled: boolean;
  readonly exposeIdeContextOptIn: boolean;
  readonly transport?: McpTransportKind;
  readonly url?: string | null;
  readonly env?: Readonly<Record<string, string>>;
  readonly headers?: Readonly<Record<string, string>>;
  readonly authKind?: McpAuthKind;
  readonly bearerTokenEnvVar?: string | null;
  readonly oauth?: McpOAuthConfig | null;
  readonly source?: McpServerSource;
}

export type McpServerHealth = 'stopped' | 'starting' | 'running' | 'authRequired' | 'error';

export interface McpServerStatus {
  readonly serverId: string;
  readonly transport: McpTransportKind;
  readonly health: McpServerHealth;
  readonly serverName?: string | null;
  readonly serverVersion?: string | null;
  readonly protocolVersion?: string | null;
  readonly toolCount: number;
  readonly resourceCount: number;
  readonly promptCount?: number;
  readonly oauthAuthenticated?: boolean;
  readonly lastError?: string | null;
  readonly recentStderr: readonly string[];
}

export interface McpToolInfo {
  readonly serverId: string;
  readonly name: string;
  readonly description: string;
  readonly inputSchema: Record<string, unknown>;
}

export interface McpToolCallResult {
  readonly serverId: string;
  readonly toolName: string;
  readonly isError: boolean;
  readonly contentText: string;
}

export interface McpResourceInfo {
  readonly serverId: string;
  readonly uri: string;
  readonly name: string;
  readonly description?: string | null;
  readonly mimeType?: string | null;
}

export interface McpResourceContent {
  readonly serverId: string;
  readonly uri: string;
  readonly mimeType?: string | null;
  readonly text: string;
}

export interface McpPromptArgument {
  readonly name: string;
  readonly description?: string | null;
  readonly required: boolean;
}

export interface McpPromptInfo {
  readonly serverId: string;
  readonly name: string;
  readonly title?: string | null;
  readonly description?: string | null;
  readonly arguments: readonly McpPromptArgument[];
}

export interface McpPromptMessage {
  readonly role: string;
  readonly text: string;
}

export interface McpPromptGetResult {
  readonly serverId: string;
  readonly name: string;
  readonly description?: string | null;
  readonly messages: readonly McpPromptMessage[];
}

export type McpElicitationMode = 'form' | 'url';
export type McpElicitationAction = 'accept' | 'decline' | 'cancel';

export interface McpElicitationRequest {
  readonly requestId: string;
  readonly serverId: string;
  readonly serverName: string;
  readonly mode: McpElicitationMode;
  readonly message: string;
  readonly requestedSchema?: Record<string, unknown> | null;
  readonly url?: string | null;
  readonly targetHost?: string | null;
}

export interface McpElicitationResponse {
  readonly action: McpElicitationAction;
  readonly content?: Record<string, unknown> | null;
}

export interface McpOAuthStartResult {
  readonly serverId: string;
  readonly authorizationUrl: string;
  readonly callbackPort: number;
  readonly completed: boolean;
  readonly message?: string | null;
}

export type McpClientEvent =
  | {
      readonly kind: 'toolsListChanged';
      readonly serverId: string;
      readonly tools: readonly McpToolInfo[];
    }
  | {
      readonly kind: 'promptsListChanged';
      readonly serverId: string;
      readonly prompts: readonly McpPromptInfo[];
    }
  | {
      readonly kind: 'resourcesListChanged';
      readonly serverId: string;
      readonly resources: readonly McpResourceInfo[];
    }
  | { readonly kind: 'elicitationRequested'; readonly request: McpElicitationRequest }
  | { readonly kind: 'serverStatusChanged'; readonly status: McpServerStatus };

export interface McpIdeToolDescriptor {
  readonly name: string;
  readonly title: string;
  readonly description: string;
  readonly category?: string;
  readonly readOnly: boolean;
  readonly requiresOptIn: boolean;
}

export interface IdeMcpServerConfig {
  readonly allowWriteTools: boolean;
}

export interface IdeMcpClientInfo {
  readonly sessionId: string;
  readonly clientName: string;
  readonly clientVersion?: string | null;
  readonly protocolVersion: string;
  readonly connectedAtMs: number;
  readonly lastSeenMs: number;
  readonly callCount: number;
}

export type IdeMcpCallStatus = 'ok' | 'denied' | 'error';

export interface IdeMcpCallLogEntry {
  readonly id: string;
  readonly timestampMs: number;
  readonly sessionId: string;
  readonly clientName: string;
  readonly toolName: string;
  readonly readOnly: boolean;
  readonly durationMs: number;
  readonly status: IdeMcpCallStatus;
  readonly errorMessage?: string | null;
}

export interface IdeMcpApprovalRequest {
  readonly requestId: string;
  readonly sessionId: string;
  readonly clientName: string;
  readonly toolName: string;
  readonly toolTitle: string;
  readonly summary: string;
  readonly argumentsPreview: string;
}

export interface IdeMcpServerStatus {
  readonly running: boolean;
  readonly port?: number | null;
  readonly url?: string | null;
  readonly protocolVersion: string;
  readonly allowWriteTools: boolean;
  readonly lockfilePath?: string | null;
  readonly exposedToolCount: number;
  readonly connectedClients: readonly IdeMcpClientInfo[];
  readonly totalCalls: number;
}

export type IdeMcpServerEvent =
  | { readonly kind: 'statusChanged'; readonly status: IdeMcpServerStatus }
  | { readonly kind: 'callLogged'; readonly entry: IdeMcpCallLogEntry }
  | { readonly kind: 'approvalRequested'; readonly request: IdeMcpApprovalRequest }
  | {
      readonly kind: 'openFileRequested';
      readonly path: string;
      readonly line?: number | null;
      readonly column?: number | null;
    }
  | {
      readonly kind: 'showDiffRequested';
      readonly title: string;
      readonly leftLabel: string;
      readonly rightLabel: string;
      readonly leftContent: string;
      readonly rightContent: string;
      readonly filePath?: string | null;
    };

export type McpClientSnippetKind = 'claudeCode' | 'codex' | 'cursor' | 'vsCode' | 'genericMcpJson';

export interface IdeMcpClientConfigSnippet {
  readonly clientKind: McpClientSnippetKind;
  readonly title: string;
  readonly targetPathHint: string;
  readonly format: string;
  readonly content: string;
  readonly notes: string;
}

export interface ProjectMcpServerEntry {
  readonly config: McpServerConfig;
  readonly sourceFile: string;
  readonly signatureSha256: string;
  readonly approved: boolean;
  readonly workspaceTrusted: boolean;
}

export interface ExternalMcpImportCandidate {
  readonly source: McpServerSource;
  readonly sourcePath: string;
  readonly config: McpServerConfig;
  readonly alreadyConfigured: boolean;
}
