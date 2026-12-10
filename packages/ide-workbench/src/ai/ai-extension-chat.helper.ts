import type { ExtensionChatSlashCommandDto } from '../extensions/extension-host.models';
import type { ExtensionHostService } from '../extensions/extension-host.service';
import type { McpPromptInfo } from './ai.models';

export function parseMcpSlashPromptArgs(
  rawDraft: string,
  prompt: McpPromptInfo,
): Record<string, unknown> {
  const trimmed = rawDraft.trim();
  if (!trimmed.startsWith('/')) {
    return {};
  }
  const firstSpace = trimmed.search(/\s/);
  if (firstSpace < 0) {
    return {};
  }
  const rest = trimmed.slice(firstSpace).trim();
  if (!rest) {
    return {};
  }
  const args: Record<string, unknown> = {};
  const positional: string[] = [];
  const tokens = rest.match(/"[^"]*"|'[^']*'|\S+/g) ?? [];
  for (const rawTok of tokens) {
    const eqIdx = rawTok.indexOf('=');
    if (eqIdx > 0) {
      const key = rawTok.slice(0, eqIdx).trim();
      let val = rawTok.slice(eqIdx + 1).trim();
      if (
        (val.startsWith('"') && val.endsWith('"')) ||
        (val.startsWith("'") && val.endsWith("'"))
      ) {
        val = val.slice(1, -1);
      }
      if (key) {
        args[key] = val;
      }
    } else {
      let val = rawTok;
      if (
        (val.startsWith('"') && val.endsWith('"')) ||
        (val.startsWith("'") && val.endsWith("'"))
      ) {
        val = val.slice(1, -1);
      }
      positional.push(val);
    }
  }
  const declared = prompt.arguments ?? [];
  for (let i = 0; i < positional.length && i < declared.length; i += 1) {
    const argName = declared[i].name;
    if (!(argName in args)) {
      args[argName] = positional[i];
    }
  }
  return args;
}

export function extensionSlashCommandToMcpPromptInfo(
  cmd: ExtensionChatSlashCommandDto,
): McpPromptInfo {
  return {
    serverId: `ext:${cmd.extensionId}`,
    name: cmd.name,
    description: cmd.description,
    arguments: cmd.argumentHint
      ? [{ name: 'prompt', description: cmd.argumentHint, required: false }]
      : [],
  };
}

export async function tryExecuteExtensionChatSlash(
  extHost: ExtensionHostService | null,
  rawPrompt: string,
): Promise<string | null> {
  if (!extHost || !rawPrompt.startsWith('/')) {
    return null;
  }
  const firstSpace = rawPrompt.search(/\s/);
  const token = (firstSpace < 0 ? rawPrompt : rawPrompt.slice(0, firstSpace)).slice(1);
  const rest = firstSpace < 0 ? '' : rawPrompt.slice(firstSpace).trim();
  const matched = extHost
    .chatSlashCommands()
    .find((c) => c.name === token || `ext:${c.extensionId}:${c.name}` === token);
  if (!matched) {
    return null;
  }
  const resp = await extHost.handleChatSlashCommand(matched.name, rest);
  return resp.markdown || null;
}

export async function enrichPromptWithExtensionContexts(
  extHost: ExtensionHostService | null,
  prompt: string,
): Promise<string> {
  if (!extHost || extHost.chatContextProviders().length === 0) {
    return prompt;
  }
  const snippets: string[] = [];
  for (const provider of extHost.chatContextProviders()) {
    const mention = `@${provider.id}`;
    if (prompt.includes(mention)) {
      try {
        const ctx = await extHost.resolveChatContext(provider.id, prompt);
        if (ctx.trim().length > 0) {
          snippets.push(`[Extension Context: ${provider.label}]\n${ctx.trim()}`);
        }
      } catch {
        // Ignore failing extension context provider to keep chat resilient.
      }
    }
  }
  return snippets.length > 0 ? `${snippets.join('\n\n')}\n\n${prompt}` : prompt;
}
