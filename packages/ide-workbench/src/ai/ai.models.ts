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

export type McpTransportKind = 'stdio' | 'sse';

export interface McpServerConfig {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly enabled: boolean;
  readonly exposeIdeContextOptIn: boolean;
  readonly transport?: McpTransportKind;
  readonly url?: string | null;
}

export type McpServerHealth = 'stopped' | 'starting' | 'running' | 'error';

export interface McpServerStatus {
  readonly serverId: string;
  readonly transport: McpTransportKind;
  readonly health: McpServerHealth;
  readonly serverName?: string | null;
  readonly serverVersion?: string | null;
  readonly protocolVersion?: string | null;
  readonly toolCount: number;
  readonly resourceCount: number;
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

export interface McpIdeToolDescriptor {
  readonly name: string;
  readonly title: string;
  readonly description: string;
  readonly readOnly: boolean;
  readonly requiresOptIn: boolean;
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
}

export const AI_BACKEND_API = new InjectionToken<AiBackendApi>('DC_AI_BACKEND_API');
