import { InjectionToken } from '@angular/core';

export type AiProviderKind = 'anthropic' | 'openAi' | 'gemini' | 'localOpenAi';

export type CliAgentKind = 'claudeCode' | 'geminiCli' | 'codexCli';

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

export interface ChatMessage {
  readonly id: string;
  readonly role: ChatRole;
  readonly content: string;
  readonly timestamp: string;
}

export interface AiStreamChunk {
  readonly deltaText: string;
  readonly done: boolean;
  readonly finishReason: string | null;
  readonly usageTokens: number | null;
}

export type QuickAiActionKind =
  | 'explainCode'
  | 'fixDiagnostic'
  | 'generateUnitTests'
  | 'generateCommitMessage'
  | 'generateInlineCode';

export interface McpServerConfig {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly enabled: boolean;
  readonly exposeIdeContextOptIn: boolean;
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
}

export interface InlineCodeRequest {
  readonly providerId: string;
  readonly model: string;
  readonly filePath: string;
  readonly language: string;
  readonly originalCode: string;
  readonly prompt: string;
  readonly previousProposal?: string;
}

export interface InlineCodeProposal {
  readonly originalCode: string;
  readonly proposedCode: string;
  readonly summary: string;
  readonly providerLabel: string;
  readonly model: string;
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
  detectCliAgents(): Promise<readonly CliAgentProfile[]>;
  collectProjectRules(workspaceRoot: string): Promise<ContextBundle>;
  streamChat(
    request: AiSendChatRequest,
    onChunk: (chunk: AiStreamChunk) => void,
    signal?: AbortSignal,
  ): Promise<void>;
  generateInlineCode(request: InlineCodeRequest): Promise<InlineCodeProposal>;
  loadMcpServers(): Promise<readonly McpServerConfig[]>;
  saveMcpServers(servers: readonly McpServerConfig[]): Promise<readonly McpServerConfig[]>;
  listExposedIdeTools(optIn: boolean): Promise<readonly McpIdeToolDescriptor[]>;
}

export const AI_BACKEND_API = new InjectionToken<AiBackendApi>('DC_AI_BACKEND_API');
