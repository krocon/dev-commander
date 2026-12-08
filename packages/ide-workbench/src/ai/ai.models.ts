import { InjectionToken } from '@angular/core';

export type AiProviderKind = 'claudeCodeCli' | 'anthropic' | 'openAi' | 'gemini' | 'localOpenAi';

export interface AiProviderCapabilities {
  readonly supportsHttpChat: boolean;
  readonly supportsTools: boolean;
  readonly supportsAgentLoop: boolean;
  readonly isCli: boolean;
}

export type ThinkingEffort = 'off' | 'minimal' | 'low' | 'medium' | 'high' | 'xhigh' | 'max';

export interface ThinkingConfig {
  readonly enabled: boolean;
  readonly effort: ThinkingEffort;
  readonly budgetTokens?: number | null;
}

export type ModelApiMode =
  | 'anthropicMessages'
  | 'openAiResponses'
  | 'openAiChatCompletions'
  | 'geminiGenerateContent'
  | 'cli';

export type ModelThinkingMode =
  | 'none'
  | 'adaptiveConfigurable'
  | 'adaptiveRequired'
  | 'openAiReasoningRequired'
  | 'openAiReasoningOptional'
  | 'geminiThinkingLevel'
  | 'geminiThinkingBudget';

export interface ModelPricing {
  readonly inputPerMillionUsd: number;
  readonly outputPerMillionUsd: number;
  readonly cacheWritePerMillionUsd?: number | null;
  readonly cacheReadPerMillionUsd?: number | null;
  readonly cachedIncludedInInput: boolean;
  readonly thinkingSeparateFromOutput: boolean;
}

export interface ModelCatalogEntry {
  readonly id: string;
  readonly providerKind: AiProviderKind;
  readonly displayName: string;
  readonly family: string;
  readonly contextWindow: number;
  readonly maxOutputTokens: number;
  readonly defaultMaxTokens: number;
  readonly apiMode: ModelApiMode;
  readonly supportsTemperature: boolean;
  readonly supportsTools: boolean;
  readonly supportsStreamingTools: boolean;
  readonly supportsPromptCaching: boolean;
  readonly thinkingMode: ModelThinkingMode;
  readonly allowedThinkingEfforts: readonly ThinkingEffort[];
  readonly pricing?: ModelPricing | null;
  readonly discovered?: boolean;
}

export interface DiscoveredModelsResult {
  readonly providerId: string;
  readonly providerKind: AiProviderKind;
  readonly defaultModel: string;
  readonly models: readonly ModelCatalogEntry[];
  readonly fromDiscovery: boolean;
  readonly fromCache: boolean;
  readonly fetchedAtMs: number;
  readonly warning?: string | null;
}

export type ClaudeLoginMode = 'claudeAi' | 'console';

export type CliAgentKind = 'claudeCode' | 'geminiCli' | 'codexCli';

export interface CliAuthStatus {
  readonly agent: CliAgentKind;
  readonly installed: boolean;
  readonly loggedIn: boolean;
  readonly authMethod?: string | null;
  readonly accountLabel?: string | null;
  readonly subscription?: string | null;
  readonly detail?: string | null;
}

export type CliAgentMode = 'interactive' | 'headlessJson';

export interface CliAgentProfile {
  readonly id: string;
  readonly kind: CliAgentKind;
  readonly label: string;
  readonly binary: string;
  readonly defaultArgs: readonly string[];
  readonly available: boolean;
}

export interface CliAgentLaunchRequest {
  readonly profile: CliAgentProfile;
  readonly mode: CliAgentMode;
  readonly program: string;
  readonly args: readonly string[];
  readonly cwd: string | null;
}

/**
 * Direct API provider configuration.
 * Never holds raw API keys; references only an environment variable / OS keyring entry.
 */
export interface ApiProviderConfig {
  readonly id: string;
  readonly kind: AiProviderKind;
  readonly label: string;
  readonly model: string;
  readonly baseUrl: string;
  readonly apiKeyEnvVar: string | null;
  readonly enabled: boolean;
  readonly hasCredentials?: boolean;
  readonly ready?: boolean;
  readonly credentialSource?: string;
  readonly capabilities?: AiProviderCapabilities;
}

export type ContextItemKind =
  'selection' | 'openFile' | 'diagnostics' | 'gitDiff' | 'terminalError' | 'projectRules';

export interface ContextItem {
  readonly id: string;
  readonly kind: ContextItemKind;
  readonly label: string;
  readonly path: string | null;
  readonly content: string;
  readonly byteLen: number;
  readonly included: boolean;
}

export interface ContextBundle {
  readonly items: readonly ContextItem[];
  readonly totalBytes: number;
}

export type ChatRole = 'system' | 'user' | 'assistant';

export type ChatContentBlock =
  | {
      readonly type: 'text';
      readonly text: string;
    }
  | {
      readonly type: 'thinking';
      readonly thinking: string;
      readonly signature?: string | null;
    }
  | {
      readonly type: 'redactedThinking';
      readonly data: string;
    }
  | {
      readonly type: 'toolUse';
      readonly id: string;
      readonly name: string;
      readonly input: Record<string, unknown>;
      readonly thoughtSignature?: string | null;
    }
  | {
      readonly type: 'toolResult';
      readonly toolUseId: string;
      readonly toolName?: string | null;
      readonly content: string;
      readonly isError?: boolean;
    };

export interface AiToolCallStreamDelta {
  readonly index: number;
  readonly id?: string | null;
  readonly name?: string | null;
  readonly argumentsDelta?: string | null;
  readonly completedArguments?: unknown;
}

export type ChatToolEventStatus = 'running' | 'completed' | 'error';

export interface ChatToolEvent {
  readonly callId: string;
  readonly toolName: string;
  readonly status: ChatToolEventStatus;
  readonly summary: string;
}

export interface ChatMessage {
  readonly id: string;
  readonly role: ChatRole;
  readonly content: string;
  readonly timestamp: string;
  readonly blocks?: readonly ChatContentBlock[];
  readonly thinkingText?: string;
  readonly redactedThinkingCount?: number;
  readonly toolEvents?: readonly ChatToolEvent[];
}

export interface AiStreamChunk {
  readonly deltaText: string;
  readonly deltaThinking?: string | null;
  readonly thinkingSignature?: string | null;
  readonly redactedThinking?: string | null;
  readonly toolCallDelta?: AiToolCallStreamDelta | null;
  readonly toolExecutionEvent?: ChatToolEvent | null;
  readonly done: boolean;
  readonly finishReason: string | null;
  readonly usageTokens: number | null;
  readonly inputTokens?: number | null;
  readonly outputTokens?: number | null;
  readonly cacheCreationInputTokens?: number | null;
  readonly cacheReadInputTokens?: number | null;
  readonly thinkingTokens?: number | null;
  readonly estimatedCostUsd?: number | null;
  readonly costKnown?: boolean | null;
}

export type QuickAiActionKind =
  | 'explainCode'
  | 'fixDiagnostic'
  | 'generateUnitTests'
  | 'generateCommitMessage'
  | 'generateInlineCode';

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

export interface AiChatSession {
  readonly id: string;
  readonly title: string;
  readonly providerId: string;
  readonly model: string;
  readonly createdAt: string;
  readonly messages: readonly ChatMessage[];
}

export interface AiSendChatRequest {
  readonly providerId: string;
  readonly model: string;
  readonly messages: readonly ChatMessage[];
  readonly context: ContextBundle;
  readonly workspaceRoot?: string | null;
  readonly systemPrompt?: string | null;
  readonly thinking?: ThinkingConfig | null;
  readonly enableReadTools?: boolean;
}

export interface InlineCodeRequest {
  readonly providerId: string;
  readonly model: string;
  readonly filePath: string;
  readonly language: string;
  readonly originalCode: string;
  readonly prompt: string;
  readonly previousProposal?: string;
  readonly workspaceRoot?: string | null;
}

export interface InlineCodeProposal {
  readonly originalCode: string;
  readonly proposedCode: string;
  readonly summary: string;
  readonly providerLabel: string;
  readonly model: string;
}

export type InlineCompletionMode = 'disabled' | 'localFim' | 'cloudFim';

export interface InlineCompletionOpenTabContext {
  readonly path: string;
  readonly language: string;
  readonly header: string;
}

export interface InlineCompletionRequest {
  readonly requestId: string;
  readonly bufferId?: string;
  readonly filePath: string;
  readonly language: string;
  readonly prefix: string;
  readonly suffix: string;
  readonly mode?: InlineCompletionMode;
  readonly multiline?: boolean;
  readonly maxCandidates?: number;
  readonly model?: string | null;
  readonly providerId?: string | null;
  readonly baseUrl?: string | null;
  readonly workspaceRoot?: string | null;
  readonly openTabs?: readonly InlineCompletionOpenTabContext[];
}

export interface InlineCompletionCandidate {
  readonly text: string;
  readonly displayText: string;
  readonly providerLabel: string;
  readonly model: string;
  readonly fromCache: boolean;
}

export interface InlineCompletionResponse {
  readonly requestId: string;
  readonly candidates: readonly InlineCompletionCandidate[];
  readonly cancelled: boolean;
  readonly fromCache: boolean;
  readonly excludedByIgnore: boolean;
  readonly redactedSecrets: number;
  readonly latencyMs: number;
}

export interface LocalFimModelInfo {
  readonly name: string;
  readonly family: string;
  readonly sizeBytes: number;
  readonly supportsNativeFim: boolean;
  readonly recommended: boolean;
}

export interface InlineAiAcceptEvent {
  readonly filePath: string;
  readonly originalCode: string;
  readonly acceptedCode: string;
  readonly prompt: string;
  readonly atomicUndoLabel: string;
}

export interface AiCodeApplyRequest {
  readonly language: string;
  readonly code: string;
  readonly sourceMessageId: string;
}

export type AiMarkdownSegment =
  | {
      readonly kind: 'text';
      readonly text: string;
    }
  | {
      readonly kind: 'code';
      readonly language: string;
      readonly code: string;
    };

export interface AiBackendApi {
  listProviders(): Promise<readonly ApiProviderConfig[]>;
  discoverModels?(
    providerId: string,
    forceRefresh?: boolean,
  ): Promise<DiscoveredModelsResult | null>;
  saveProviders?(providers: readonly ApiProviderConfig[]): Promise<readonly ApiProviderConfig[]>;
  setProviderApiKey?(providerId: string, apiKey: string): Promise<readonly ApiProviderConfig[]>;
  deleteProviderApiKey?(providerId: string): Promise<readonly ApiProviderConfig[]>;
  getClaudeAuthStatus?(): Promise<CliAuthStatus>;
  loginClaudeAuth?(mode?: ClaudeLoginMode): Promise<CliAuthStatus>;
  cancelClaudeAuthLogin?(): Promise<boolean>;
  logoutClaudeAuth?(): Promise<CliAuthStatus>;
  detectCliAgents(): Promise<readonly CliAgentProfile[]>;
  collectProjectRules(workspaceRoot: string): Promise<ContextBundle>;
  streamChat(
    request: AiSendChatRequest,
    onChunk: (chunk: AiStreamChunk) => void,
    signal?: AbortSignal,
  ): Promise<void>;
  generateInlineCode(request: InlineCodeRequest): Promise<InlineCodeProposal>;
  requestInlineCompletion?(
    request: InlineCompletionRequest,
    signal?: AbortSignal,
  ): Promise<InlineCompletionResponse>;
  cancelInlineCompletion?(requestId: string): Promise<void>;
  detectLocalFimModels?(baseUrl?: string | null): Promise<readonly LocalFimModelInfo[]>;
  loadMcpServers(): Promise<readonly McpServerConfig[]>;
  saveMcpServers(servers: readonly McpServerConfig[]): Promise<readonly McpServerConfig[]>;
  listExposedIdeTools(optIn: boolean): Promise<readonly McpIdeToolDescriptor[]>;
  startMcpServer?(serverId: string, workspaceRoot: string): Promise<McpServerStatus>;
  stopMcpServer?(serverId: string): Promise<void>;
  listMcpStatuses?(): Promise<readonly McpServerStatus[]>;
  listMcpTools?(serverId: string): Promise<readonly McpToolInfo[]>;
  callMcpTool?(
    serverId: string,
    toolName: string,
    args: Record<string, unknown>,
    workspaceRoot: string,
  ): Promise<McpToolCallResult>;
  listMcpResources?(serverId: string): Promise<readonly McpResourceInfo[]>;
  readMcpResource?(
    serverId: string,
    uri: string,
    workspaceRoot: string,
  ): Promise<McpResourceContent>;
  listMcpPrompts?(serverId: string): Promise<readonly McpPromptInfo[]>;
  getMcpPrompt?(
    serverId: string,
    name: string,
    args: Record<string, unknown>,
    workspaceRoot: string,
  ): Promise<McpPromptGetResult>;
  subscribeMcpClientEvents?(onEvent: (event: McpClientEvent) => void): Promise<void>;
  respondMcpElicitation?(requestId: string, response: McpElicitationResponse): Promise<boolean>;
  startMcpOAuth?(serverId: string, workspaceRoot: string): Promise<McpOAuthStartResult>;
  logoutMcpOAuth?(serverId: string): Promise<boolean>;
  discoverProjectMcpServers?(workspaceRoot: string): Promise<readonly ProjectMcpServerEntry[]>;
  approveProjectMcpServer?(
    workspaceRoot: string,
    serverId: string,
    signatureSha256: string,
  ): Promise<boolean>;
  scanExternalMcpImports?(): Promise<readonly ExternalMcpImportCandidate[]>;
  importExternalMcpServers?(
    candidates: readonly McpServerConfig[],
  ): Promise<readonly McpServerConfig[]>;
  getIdeMcpServerStatus?(): Promise<IdeMcpServerStatus>;
  startIdeMcpServer?(config?: IdeMcpServerConfig): Promise<IdeMcpServerStatus>;
  stopIdeMcpServer?(): Promise<IdeMcpServerStatus>;
  setIdeMcpServerWriteTools?(enabled: boolean): Promise<IdeMcpServerStatus>;
  subscribeIdeMcpServerEvents?(
    onEvent: (event: IdeMcpServerEvent) => void,
  ): Promise<IdeMcpServerStatus>;
  getIdeMcpServerCallLog?(): Promise<readonly IdeMcpCallLogEntry[]>;
  respondIdeMcpApproval?(requestId: string, approved: boolean): Promise<boolean>;
  getIdeMcpClientConfigSnippet?(
    clientKind: McpClientSnippetKind,
  ): Promise<IdeMcpClientConfigSnippet>;
}

export const AI_BACKEND_API = new InjectionToken<AiBackendApi>('DC_AI_BACKEND_API');
