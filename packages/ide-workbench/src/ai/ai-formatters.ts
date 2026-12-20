import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import {
  AiBackendApi,
  AiChatSession,
  AiMarkdownSegment,
  AiProviderKind,
  AiStreamChunk,
  ApiProviderConfig,
  ChatContentBlock,
  ChatToolEvent,
  CliAgentLaunchRequest,
  CliAgentMode,
  CliAgentProfile,
  ContextItemKind,
  McpIdeToolDescriptor,
  ModelCatalogEntry,
  QuickAiActionKind,
  ResolveMentionRequest,
} from './ai.models';
import { getCatalogModelsForProviderKind, resolveProviderCapabilities } from './ai-model-catalog';
import { DcDragContextPayload } from './context-drag.models';

/**
 * Offline model IDs per provider kind, derived directly from the shared versioned JSON catalog
 * (`crates/dc-ai/data/model-catalog.json`).
 */
export const MODELS_BY_PROVIDER_KIND: Readonly<Record<AiProviderKind, readonly string[]>> = {
  claudeCodeCli: getCatalogModelsForProviderKind('claudeCodeCli').map((m) => m.id),
  anthropic: getCatalogModelsForProviderKind('anthropic').map((m) => m.id),
  openAi: getCatalogModelsForProviderKind('openAi').map((m) => m.id),
  gemini: getCatalogModelsForProviderKind('gemini').map((m) => m.id),
  localOpenAi: getCatalogModelsForProviderKind('localOpenAi').map((m) => m.id),
};

export function getProviderConsoleUrl(kind: AiProviderKind): string | null {
  switch (kind) {
    case 'claudeCodeCli':
      return 'https://claude.ai';
    case 'anthropic':
      return 'https://console.anthropic.com/settings/keys';
    case 'openAi':
      return 'https://platform.openai.com/api-keys';
    case 'gemini':
      return 'https://aistudio.google.com/apikey';
    case 'localOpenAi':
      return null;
  }
}

export const DEFAULT_IDE_MCP_TOOLS: readonly McpIdeToolDescriptor[] = [
  {
    name: 'ide_get_open_files',
    title: 'Read Open Editor Files',
    description:
      'Lists currently open editor tabs and returns bounded previews of active workspace buffers.',
    readOnly: true,
    requiresOptIn: true,
  },
  {
    name: 'ide_get_diagnostics',
    title: 'Read LSP Diagnostics',
    description:
      'Returns current compiler, TypeScript, and Rust Clippy diagnostics for open workspace files.',
    readOnly: true,
    requiresOptIn: true,
  },
  {
    name: 'ide_get_selection',
    title: 'Read Active Selection',
    description:
      'Returns the active editor selection and surrounding line numbers for targeted assistance.',
    readOnly: true,
    requiresOptIn: true,
  },
  {
    name: 'ide_get_git_diff',
    title: 'Read Working Tree Diff',
    description: 'Returns staged or unstaged git diff hunks for the active workspace repository.',
    readOnly: true,
    requiresOptIn: true,
  },
];

export function getProviderKindLabel(kind: AiProviderKind): string {
  switch (kind) {
    case 'claudeCodeCli':
      return 'Claude Code (CLI / Login)';
    case 'anthropic':
      return 'Anthropic Claude';
    case 'openAi':
      return 'OpenAI ChatGPT / Codex';
    case 'gemini':
      return 'Google Gemini';
    case 'localOpenAi':
      return 'Local Ollama / OpenAI';
  }
}

export function getContextKindTag(kind: ContextItemKind): string {
  switch (kind) {
    case 'selection':
      return '@selection';
    case 'openFile':
      return '@file';
    case 'folder':
      return '@folder';
    case 'symbol':
      return '@symbol';
    case 'openTabs':
      return '@open-tabs';
    case 'diagnostics':
      return '@problems';
    case 'gitDiff':
      return '@git-diff';
    case 'commit':
      return '@commit';
    case 'terminalError':
      return '@terminal';
    case 'testFailures':
      return '@test-failures';
    case 'url':
      return '@url';
    case 'image':
      return '@image';
    case 'mcpResource':
      return '@mcp';
    case 'projectRules':
      return '@rules';
    case 'projectMemory':
      return '@memory';
  }
}

export function estimateContextTokens(text: string): number {
  const len = text.length;
  return len === 0 ? 0 : Math.ceil(len / 4);
}

export function formatContextTokens(tokens: number): string {
  if (tokens < 1000) {
    return `${tokens} tok`;
  }
  return `${(tokens / 1000).toFixed(1)}k tok`;
}

export function formatContextBytes(byteLen: number): string {
  if (byteLen < 1024) {
    return `${byteLen} B`;
  }
  return `${(byteLen / 1024).toFixed(1)} KiB`;
}

/**
 * Splits assistant Markdown into plain-text blocks and fenced code blocks without using `innerHTML`.
 */
export function parseMarkdownSegments(markdown: string): readonly AiMarkdownSegment[] {
  const segments: AiMarkdownSegment[] = [];
  const fenceRegex = /```([a-zA-Z0-9_+-]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match = fenceRegex.exec(markdown);

  while (match !== null) {
    if (match.index > lastIndex) {
      const text = markdown.slice(lastIndex, match.index).trim();
      if (text.length > 0) {
        segments.push({ kind: 'text', text });
      }
    }
    const language = (match[1] ?? '').trim() || 'text';
    const code = (match[2] ?? '').replace(/\n$/, '');
    segments.push({ kind: 'code', language, code });
    lastIndex = match.index + match[0].length;
    match = fenceRegex.exec(markdown);
  }

  if (lastIndex < markdown.length) {
    const trailing = markdown.slice(lastIndex).trim();
    if (trailing.length > 0) {
      segments.push({ kind: 'text', text: trailing });
    }
  }

  return segments.length > 0 ? segments : [{ kind: 'text', text: markdown }];
}

export function utf8ByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function formatAiError(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function createAiFallbackBackendProxy(): AiBackendApi {
  return createLazyBackendProxy<AiBackendApi>(
    () => import('./ai.in-memory').then((m) => new m.BrowserAiBackendFake()),
    {
      saveProviders: undefined,
      startMcpServer: undefined,
      stopMcpServer: undefined,
      listMcpStatuses: undefined,
      listMcpTools: undefined,
      callMcpTool: undefined,
      listMcpResources: undefined,
      readMcpResource: undefined,
      listMcpPrompts: undefined,
      getMcpPrompt: undefined,
      subscribeMcpClientEvents: undefined,
      respondMcpElicitation: undefined,
      startMcpOAuth: undefined,
      logoutMcpOAuth: undefined,
      discoverProjectMcpServers: undefined,
      approveProjectMcpServer: undefined,
      scanExternalMcpImports: undefined,
      importExternalMcpServers: undefined,
      startIdeMcpServer: undefined,
      stopIdeMcpServer: undefined,
      setIdeMcpServerWriteTools: undefined,
      subscribeIdeMcpServerEvents: undefined,
      getIdeMcpServerCallLog: undefined,
      respondIdeMcpApproval: undefined,
    },
  );
}

export function buildCustomAiModelEntry(provider: ApiProviderConfig): ModelCatalogEntry {
  return {
    id: provider.model,
    providerKind: provider.kind,
    displayName: provider.model,
    family: 'custom',
    contextWindow: 128_000,
    maxOutputTokens: 16_384,
    defaultMaxTokens: 8_192,
    apiMode:
      provider.kind === 'anthropic'
        ? 'anthropicMessages'
        : provider.kind === 'openAi'
          ? 'openAiResponses'
          : provider.kind === 'gemini'
            ? 'geminiGenerateContent'
            : provider.kind === 'claudeCodeCli'
              ? 'cli'
              : 'openAiChatCompletions',
    supportsTemperature: provider.kind !== 'openAi',
    supportsTools: !resolveProviderCapabilities(provider).isCli,
    supportsStreamingTools: !resolveProviderCapabilities(provider).isCli,
    supportsPromptCaching: provider.kind !== 'localOpenAi',
    thinkingMode: 'none',
    allowedThinkingEfforts: [],
    pricing: null,
    discovered: false,
  };
}

export function resolveProviderIdForSetting(
  setting: 'claude-code' | 'gemini-cli' | 'codex' | null,
  providers: readonly ApiProviderConfig[],
): string | null {
  if (!setting || providers.length === 0) {
    return null;
  }
  const kindMatch: Record<
    'claude-code' | 'gemini-cli' | 'codex',
    readonly ApiProviderConfig['kind'][]
  > = {
    'claude-code': ['claudeCodeCli', 'anthropic'],
    'gemini-cli': ['gemini'],
    codex: ['openAi'],
  };
  const desiredKinds = kindMatch[setting];
  const readyMatch = providers.find((p) => desiredKinds.includes(p.kind) && p.ready === true);
  if (readyMatch) {
    return readyMatch.id;
  }
  const match = providers.find((p) => desiredKinds.includes(p.kind));
  return match?.id ?? null;
}

export function dragPayloadToMentionRequest(payload: DcDragContextPayload): ResolveMentionRequest {
  switch (payload.kind) {
    case 'file':
      return {
        kind: 'file',
        target: payload.path,
        label: payload.label ?? null,
      };
    case 'folder':
      return {
        kind: 'folder',
        target: payload.path,
        label: payload.label ?? null,
      };
    case 'problems': {
      const detailLines: string[] = [];
      if (payload.path) {
        detailLines.push(
          payload.line !== undefined ? `${payload.path}:${payload.line}` : payload.path,
        );
      }
      if (payload.message) {
        detailLines.push(payload.message);
      }
      return {
        kind: 'problems',
        target: payload.path ?? null,
        label: payload.label ?? null,
        inlinePayload: detailLines.length > 0 ? detailLines.join(' - ') : null,
      };
    }
    case 'commit':
      return {
        kind: 'commit',
        target: payload.hash,
        label: payload.label ?? `@commit:${payload.hash.slice(0, 7)}`,
      };
  }
}

export function buildCliLaunchRequestHelper(
  profile: CliAgentProfile,
  mode: CliAgentMode = 'interactive',
  workspaceRoot: string | null = null,
  prompt?: string,
): CliAgentLaunchRequest {
  const args = [...profile.defaultArgs];
  const trimmedPrompt = prompt?.trim() ?? '';
  if (mode === 'interactive') {
    if (trimmedPrompt) {
      args.push(trimmedPrompt);
    }
  } else if (trimmedPrompt) {
    if (profile.kind === 'claudeCode') {
      args.push('-p', trimmedPrompt, '--output-format', 'stream-json', '--verbose');
    } else if (profile.kind === 'geminiCli') {
      args.push('-p', trimmedPrompt, '--output-format', 'stream-json');
    } else {
      args.push('exec', '--json', trimmedPrompt);
    }
  }
  return {
    profile,
    mode,
    program: profile.binary,
    args,
    cwd: workspaceRoot,
  };
}

export function applyStreamChunkToSessions(
  sessions: readonly AiChatSession[],
  sessionId: string,
  messageId: string,
  chunk: AiStreamChunk,
): readonly AiChatSession[] {
  const hasText = chunk.deltaText.length > 0;
  const hasThinking = Boolean(chunk.deltaThinking && chunk.deltaThinking.length > 0);
  const hasSignature = Boolean(chunk.thinkingSignature && chunk.thinkingSignature.length > 0);
  const hasRedacted = Boolean(chunk.redactedThinking && chunk.redactedThinking.length > 0);
  const hasToolEvent = Boolean(chunk.toolExecutionEvent);
  if (!hasText && !hasThinking && !hasSignature && !hasRedacted && !hasToolEvent) {
    return sessions;
  }

  return sessions.map((session) => {
    if (session.id !== sessionId) {
      return session;
    }
    return {
      ...session,
      messages: session.messages.map((msg) => {
        if (msg.id !== messageId) {
          return msg;
        }
        const blocks: ChatContentBlock[] = msg.blocks ? [...msg.blocks] : [];
        let thinkingText = msg.thinkingText ?? '';
        let redactedThinkingCount = msg.redactedThinkingCount ?? 0;
        let content = msg.content;
        let toolEvents: ChatToolEvent[] = msg.toolEvents ? [...msg.toolEvents] : [];

        if (hasThinking && chunk.deltaThinking) {
          thinkingText += chunk.deltaThinking;
          const last = blocks[blocks.length - 1];
          if (last && last.type === 'thinking' && !last.signature) {
            blocks[blocks.length - 1] = {
              ...last,
              thinking: last.thinking + chunk.deltaThinking,
            };
          } else {
            blocks.push({
              type: 'thinking',
              thinking: chunk.deltaThinking,
              signature: null,
            });
          }
        }

        if (hasSignature && chunk.thinkingSignature) {
          const last = blocks[blocks.length - 1];
          if (last && last.type === 'thinking') {
            blocks[blocks.length - 1] = {
              ...last,
              signature: (last.signature ?? '') + chunk.thinkingSignature,
            };
          } else {
            blocks.push({
              type: 'thinking',
              thinking: '',
              signature: chunk.thinkingSignature,
            });
          }
        }

        if (hasRedacted && chunk.redactedThinking) {
          redactedThinkingCount += 1;
          blocks.push({
            type: 'redactedThinking',
            data: chunk.redactedThinking,
          });
        }

        if (hasText) {
          content += chunk.deltaText;
          const last = blocks[blocks.length - 1];
          if (last && last.type === 'text') {
            blocks[blocks.length - 1] = {
              type: 'text',
              text: last.text + chunk.deltaText,
            };
          } else {
            blocks.push({
              type: 'text',
              text: chunk.deltaText,
            });
          }
        }

        if (hasToolEvent && chunk.toolExecutionEvent) {
          const ev = chunk.toolExecutionEvent;
          const existingIdx = toolEvents.findIndex((item) => item.callId === ev.callId);
          if (existingIdx >= 0) {
            toolEvents = toolEvents.map((item, idx) => (idx === existingIdx ? ev : item));
          } else {
            toolEvents = [...toolEvents, ev];
          }
        }

        return {
          ...msg,
          content,
          blocks,
          ...(thinkingText.length > 0 ? { thinkingText } : {}),
          ...(redactedThinkingCount > 0 ? { redactedThinkingCount } : {}),
          ...(toolEvents.length > 0 ? { toolEvents } : {}),
        };
      }),
    };
  });
}

export function buildQuickPrompt(
  action: QuickAiActionKind,
  snippet: string,
  extraContext?: string,
): string {
  const code = snippet.trim() || '// active editor selection';
  const extra = extraContext?.trim() ? `\n\nContext: ${extraContext.trim()}` : '';
  switch (action) {
    case 'explainCode':
      return `Explain this code clearly, covering control flow and edge cases:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
    case 'fixDiagnostic':
      return `Fix the reported diagnostic error in this code:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
    case 'generateUnitTests':
      return `Generate unit tests for this code:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
    case 'generateCommitMessage':
      return `Generate a Conventional Commit message for the current git diff:${extra}\n\n\`\`\`diff\n${code}\n\`\`\``;
    case 'generateInlineCode':
      return `Generate inline code update:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
  }
}
