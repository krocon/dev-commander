import { InjectionToken } from '@angular/core';
import type {
  InlineCodeProposal,
  InlineCodeRequest,
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineEditStreamEvent,
  InlineEditTurn,
  LocalFimModelInfo,
  NextEditRequest,
  NextEditResponse,
  StreamInlineEditScopeMode,
  TerminalErrorFixResult,
} from './ai-inline.models';
import type {
  ExternalMcpImportCandidate,
  IdeMcpCallLogEntry,
  IdeMcpClientConfigSnippet,
  IdeMcpServerConfig,
  IdeMcpServerEvent,
  IdeMcpServerStatus,
  McpClientEvent,
  McpClientSnippetKind,
  McpElicitationResponse,
  McpIdeToolDescriptor,
  McpOAuthStartResult,
  McpPromptGetResult,
  McpPromptInfo,
  McpResourceContent,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolCallResult,
  McpToolInfo,
  ProjectMcpServerEntry,
} from './ai-mcp.models';

export * from './ai-inline.models';
export * from './ai-mcp.models';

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
  | 'selection'
  | 'openFile'
  | 'folder'
  | 'symbol'
  | 'openTabs'
  | 'diagnostics'
  | 'gitDiff'
  | 'commit'
  | 'terminalError'
  | 'testFailures'
  | 'url'
  | 'image'
  | 'mcpResource'
  | 'projectRules'
  | 'projectMemory';

export interface ContextItem {
  readonly id: string;
  readonly kind: ContextItemKind;
  readonly label: string;
  readonly path: string | null;
  readonly content: string;
  readonly byteLen: number;
  readonly tokenEstimate?: number;
  readonly truncated?: boolean;
  readonly originalBytes?: number | null;
  readonly truncationNotice?: string | null;
  readonly redactedSecrets?: number;
  readonly mimeType?: string | null;
  readonly imageBase64?: string | null;
  readonly included: boolean;
}

export type MentionKind =
  | 'file'
  | 'folder'
  | 'symbol'
  | 'selection'
  | 'openTabs'
  | 'gitDiff'
  | 'commit'
  | 'problems'
  | 'terminal'
  | 'testFailures'
  | 'url'
  | 'image'
  | 'mcpResource';

export interface ResolveMentionRequest {
  readonly kind: MentionKind;
  readonly target?: string | null;
  readonly label?: string | null;
  readonly inlinePayload?: string | null;
  readonly mimeType?: string | null;
  readonly maxBytes?: number | null;
}

export interface MentionCandidate {
  readonly kind: MentionKind;
  readonly target: string;
  readonly label: string;
  readonly detail: string;
}

export type RuleSourceKind =
  | 'userGlobal'
  | 'agentsMd'
  | 'claudeMd'
  | 'geminiMd'
  | 'cursorRules'
  | 'cursorRuleFile'
  | 'copilotInstructions'
  | 'gitHubInstructions';

export interface UserRuleEntry {
  readonly id: string;
  readonly title: string;
  readonly content: string;
  readonly globs: readonly string[];
  readonly enabled: boolean;
}

export interface ActiveRuleEntry {
  readonly id: string;
  readonly sourceKind: RuleSourceKind;
  readonly title: string;
  readonly path: string;
  readonly scope: string;
  readonly matchReason: string;
  readonly matchedGlob?: string | null;
  readonly precedence: number;
  readonly byteLen: number;
  readonly tokenEstimate: number;
  readonly truncated: boolean;
  readonly truncationNotice?: string | null;
  readonly content: string;
}

export interface ResolvedRulesReport {
  readonly rules: readonly ActiveRuleEntry[];
  readonly totalBytes: number;
  readonly totalTokens: number;
}

export interface AiUsageMetrics {
  readonly inputTokens?: number | null;
  readonly outputTokens?: number | null;
  readonly totalTokens?: number | null;
  readonly cacheCreationInputTokens?: number | null;
  readonly cacheReadInputTokens?: number | null;
  readonly thinkingTokens?: number | null;
  readonly estimatedCostUsd?: number | null;
  readonly costKnown?: boolean | null;
}

export interface PersistedChatMessage {
  readonly id: string;
  readonly role: ChatRole;
  readonly content: string;
  readonly timestamp: string;
  readonly blocks?: readonly ChatContentBlock[];
  readonly usage?: AiUsageMetrics | null;
}

export interface PersistedChatSessionSummary {
  readonly id: string;
  readonly title: string;
  readonly workspaceRoot: string;
  readonly providerId: string;
  readonly model: string;
  readonly createdAtMs: number;
  readonly updatedAtMs: number;
  readonly messageCount: number;
  readonly preview: string;
}

export interface PersistedChatSession {
  readonly id: string;
  readonly title: string;
  readonly workspaceRoot: string;
  readonly providerId: string;
  readonly model: string;
  readonly createdAtMs: number;
  readonly updatedAtMs: number;
  readonly messages: readonly PersistedChatMessage[];
}

export interface ChatSearchHit {
  readonly sessionId: string;
  readonly sessionTitle: string;
  readonly messageId: string;
  readonly role: ChatRole;
  readonly snippet: string;
  readonly updatedAtMs: number;
  readonly score: number;
}

export interface ProjectMemoryNote {
  readonly id: string;
  readonly slug: string;
  readonly title: string;
  readonly relPath: string;
  readonly content: string;
  readonly tags: readonly string[];
  readonly source: string;
  readonly updatedAtMs: number;
  readonly byteLen: number;
  readonly tokenEstimate: number;
}

export interface SaveProjectMemoryRequest {
  readonly slug?: string | null;
  readonly title: string;
  readonly content: string;
  readonly tags?: readonly string[];
  readonly source?: string;
}

export interface MemoryProposal {
  readonly id: string;
  readonly suggestedSlug: string;
  readonly title: string;
  readonly content: string;
  readonly tags: readonly string[];
  readonly rationale: string;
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

export interface StreamInlineEditRequest {
  readonly streamId?: string;
  readonly providerId?: string | null;
  readonly model?: string | null;
  readonly filePath: string;
  readonly language: string;
  readonly originalCode: string;
  readonly prompt: string;
  readonly scopeMode?: StreamInlineEditScopeMode;
  readonly enclosingNodeKind?: string | null;
  readonly surroundingPrefix?: string | null;
  readonly surroundingSuffix?: string | null;
  readonly conversationHistory?: readonly InlineEditTurn[];
  readonly extraContext?: ContextBundle | null;
  readonly workspaceRoot?: string | null;
}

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
  getInlineCompletionStatus?(
    configuredMode: InlineCompletionMode,
    cloudOptInAccepted: boolean,
    localBaseUrl?: string | null,
    configuredLocalModel?: string | null,
  ): Promise<InlineCompletionStatusDto>;
  predictNextEdit?(request: NextEditRequest, signal?: AbortSignal): Promise<NextEditResponse>;
  streamInlineEdit?(
    request: StreamInlineEditRequest,
    onEvent: (event: InlineEditStreamEvent) => void,
    signal?: AbortSignal,
  ): Promise<InlineCodeProposal>;
  explainAndFixTerminalOutput?(request: {
    readonly selectedOutput: string;
    readonly lastCommand?: string | null;
    readonly exitCode?: number | null;
    readonly shell: string;
    readonly os: string;
    readonly cwd?: string | null;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<TerminalErrorFixResult>;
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
  resolveMention?(
    workspaceRoot: string | null,
    request: ResolveMentionRequest,
  ): Promise<ContextItem>;
  listMentionCandidates?(
    workspaceRoot: string | null,
    kind: MentionKind,
    query: string,
    limit?: number,
  ): Promise<readonly MentionCandidate[]>;
  resolveEffectiveRules?(
    workspaceRoot: string | null,
    referencedPaths: readonly string[],
  ): Promise<ResolvedRulesReport>;
  loadUserRules?(): Promise<readonly UserRuleEntry[]>;
  saveUserRules?(rules: readonly UserRuleEntry[]): Promise<readonly UserRuleEntry[]>;
  listChatSessions?(
    workspaceRoot: string | null,
    limit?: number,
  ): Promise<readonly PersistedChatSessionSummary[]>;
  loadChatSession?(
    workspaceRoot: string | null,
    sessionId: string,
  ): Promise<PersistedChatSession | null>;
  saveChatSession?(
    workspaceRoot: string | null,
    session: PersistedChatSession,
  ): Promise<PersistedChatSessionSummary>;
  deleteChatSession?(workspaceRoot: string | null, sessionId: string): Promise<boolean>;
  searchChatSessions?(
    workspaceRoot: string | null,
    query: string,
    limit?: number,
  ): Promise<readonly ChatSearchHit[]>;
  listProjectMemories?(workspaceRoot: string): Promise<readonly ProjectMemoryNote[]>;
  saveProjectMemory?(
    workspaceRoot: string,
    request: SaveProjectMemoryRequest,
  ): Promise<ProjectMemoryNote>;
  deleteProjectMemory?(workspaceRoot: string, slug: string): Promise<boolean>;
}

export const AI_BACKEND_API = new InjectionToken<AiBackendApi>('DC_AI_BACKEND_API');
