import { Signal, WritableSignal } from '@angular/core';
import {
  AiBackendApi,
  ExternalMcpImportCandidate,
  IdeMcpApprovalRequest,
  IdeMcpCallLogEntry,
  IdeMcpClientConfigSnippet,
  IdeMcpServerConfig,
  IdeMcpServerEvent,
  IdeMcpServerStatus,
  McpAuthKind,
  McpClientEvent,
  McpClientSnippetKind,
  McpElicitationRequest,
  McpElicitationResponse,
  McpIdeToolDescriptor,
  McpOAuthStartResult,
  McpPromptGetResult,
  McpPromptInfo,
  McpResourceContent,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolInfo,
  McpTransportKind,
  ProjectMcpServerEntry,
} from './ai.models';
import { formatAiError } from './ai-formatters';

export interface AiMcpOpenFileEvent {
  readonly path: string;
  readonly line?: number | null;
  readonly column?: number | null;
  readonly seq: number;
}

export interface AiMcpShowDiffEvent {
  readonly title: string;
  readonly leftLabel: string;
  readonly rightLabel: string;
  readonly leftContent: string;
  readonly rightContent: string;
  readonly filePath?: string | null;
  readonly seq: number;
}

export interface AiMcpPort {
  getBackend(): AiBackendApi;
  readonly workspaceRootSignal: WritableSignal<string>;
  readonly errorMessageSignal: WritableSignal<string | null>;
  readonly statusMessageSignal: WritableSignal<string | null>;
  readonly mcpServersSignal: WritableSignal<readonly McpServerConfig[]>;
  readonly mcpStatusesSignal: WritableSignal<readonly McpServerStatus[]>;
  readonly mcpToolsByServerSignal: WritableSignal<Readonly<Record<string, readonly McpToolInfo[]>>>;
  readonly mcpPromptsByServerSignal: WritableSignal<
    Readonly<Record<string, readonly McpPromptInfo[]>>
  >;
  readonly mcpResourcesByServerSignal: WritableSignal<
    Readonly<Record<string, readonly McpResourceInfo[]>>
  >;
  readonly exposedIdeToolsSignal: WritableSignal<readonly McpIdeToolDescriptor[]>;
  readonly ideMcpStatusSignal: WritableSignal<IdeMcpServerStatus>;
  readonly ideMcpCallLogSignal: WritableSignal<readonly IdeMcpCallLogEntry[]>;
  readonly pendingIdeMcpApprovalSignal: WritableSignal<IdeMcpApprovalRequest | null>;
  readonly pendingMcpElicitationSignal: WritableSignal<McpElicitationRequest | null>;
  readonly ideMcpSnippetSignal: WritableSignal<IdeMcpClientConfigSnippet | null>;
  readonly projectMcpServersSignal: WritableSignal<readonly ProjectMcpServerEntry[]>;
  readonly externalMcpImportsSignal: WritableSignal<readonly ExternalMcpImportCandidate[]>;
  readonly lastOAuthStartSignal: WritableSignal<McpOAuthStartResult | null>;
  readonly ideMcpOpenFileEventSignal: WritableSignal<AiMcpOpenFileEvent | null>;
  readonly ideMcpShowDiffEventSignal: WritableSignal<AiMcpShowDiffEvent | null>;
  readonly mcpOptInActive: Signal<boolean>;

  nextId(prefix: string): string;
  bumpMcpServersEpoch(): void;
  isIdeMcpEventsSubscribed(): boolean;
  setIdeMcpEventsSubscribed(v: boolean): void;
  isMcpClientEventsSubscribed(): boolean;
  setMcpClientEventsSubscribed(v: boolean): void;
  nextIdeMcpUiEventSeq(): number;
}

export async function persistMcpServersOp(
  port: AiMcpPort,
  servers: readonly McpServerConfig[],
): Promise<void> {
  port.bumpMcpServersEpoch();
  port.errorMessageSignal.set(null);
  try {
    const saved = await port.getBackend().saveMcpServers(servers);
    port.mcpServersSignal.set(saved);
    await refreshExposedIdeToolsOp(port);
    port.statusMessageSignal.set('MCP server configuration saved.');
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function refreshExposedIdeToolsOp(port: AiMcpPort): Promise<void> {
  const tools = await port.getBackend().listExposedIdeTools(port.mcpOptInActive());
  port.exposedIdeToolsSignal.set(tools);
}

export async function refreshMcpStatusesOp(port: AiMcpPort): Promise<void> {
  const backend = port.getBackend();
  if (!backend.listMcpStatuses) {
    return;
  }
  try {
    const statuses = await backend.listMcpStatuses();
    port.mcpStatusesSignal.set(statuses);
  } catch {
    // Ignore transient status refresh failures.
  }
}

export async function addMcpServerFullOp(
  port: AiMcpPort,
  spec: {
    readonly name: string;
    readonly transport: McpTransportKind;
    readonly command?: string;
    readonly args?: readonly string[];
    readonly url?: string;
    readonly headers?: Readonly<Record<string, string>>;
    readonly authKind?: McpAuthKind;
    readonly bearerTokenEnvVar?: string | null;
  },
): Promise<void> {
  const trimmedName = spec.name.trim();
  if (!trimmedName) {
    return;
  }
  const isHttp = spec.transport === 'streamableHttp' || spec.transport === 'sse';
  const trimmedCmd = (spec.command ?? '').trim();
  const trimmedUrl = (spec.url ?? '').trim();
  if (!isHttp && !trimmedCmd) {
    return;
  }
  if (isHttp && !trimmedUrl) {
    return;
  }
  const server: McpServerConfig = {
    id: port.nextId('mcp'),
    name: trimmedName,
    command: isHttp ? '' : trimmedCmd,
    args: isHttp ? [] : (spec.args ?? []).map((a) => a.trim()).filter((a) => a.length > 0),
    enabled: true,
    exposeIdeContextOptIn: false,
    transport: spec.transport,
    url: isHttp ? trimmedUrl : null,
    headers: spec.headers && Object.keys(spec.headers).length > 0 ? spec.headers : undefined,
    authKind: spec.authKind ?? 'none',
    bearerTokenEnvVar: spec.bearerTokenEnvVar?.trim() || null,
    source: 'user',
  };
  await persistMcpServersOp(port, [...port.mcpServersSignal(), server]);
}

export async function removeMcpServerOp(port: AiMcpPort, serverId: string): Promise<void> {
  const backend = port.getBackend();
  if (backend.stopMcpServer) {
    await backend.stopMcpServer(serverId).catch(() => undefined);
  }
  const next = port.mcpServersSignal().filter((srv) => srv.id !== serverId);
  await persistMcpServersOp(port, next);
  await refreshMcpStatusesOp(port);
}

export async function startMcpServerOp(port: AiMcpPort, serverId: string): Promise<void> {
  const backend = port.getBackend();
  if (!backend.startMcpServer) {
    port.statusMessageSignal.set('MCP process spawning requires Dev Commander desktop runtime.');
    return;
  }
  port.errorMessageSignal.set(null);
  try {
    const status = await backend.startMcpServer(serverId, port.workspaceRootSignal() || '.');
    await refreshMcpStatusesOp(port);
    if (backend.listMcpTools) {
      const tools = await backend.listMcpTools(serverId).catch(() => []);
      port.mcpToolsByServerSignal.update((map) => ({ ...map, [serverId]: tools }));
    }
    if (backend.listMcpPrompts) {
      const prompts = await backend.listMcpPrompts(serverId).catch(() => []);
      port.mcpPromptsByServerSignal.update((map) => ({ ...map, [serverId]: prompts }));
    }
    if (backend.listMcpResources) {
      const resources = await backend.listMcpResources(serverId).catch(() => []);
      port.mcpResourcesByServerSignal.update((map) => ({ ...map, [serverId]: resources }));
    }
    port.statusMessageSignal.set(
      `MCP server "${status.serverName ?? serverId}" running (${status.toolCount} tools, ${status.promptCount ?? 0} prompts).`,
    );
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    await refreshMcpStatusesOp(port);
  }
}

export async function stopMcpServerOp(port: AiMcpPort, serverId: string): Promise<void> {
  const backend = port.getBackend();
  if (!backend.stopMcpServer) {
    return;
  }
  port.errorMessageSignal.set(null);
  try {
    await backend.stopMcpServer(serverId);
    port.mcpToolsByServerSignal.update((map) => {
      const copy = { ...map };
      delete copy[serverId];
      return copy;
    });
    port.mcpPromptsByServerSignal.update((map) => {
      const copy = { ...map };
      delete copy[serverId];
      return copy;
    });
    port.mcpResourcesByServerSignal.update((map) => {
      const copy = { ...map };
      delete copy[serverId];
      return copy;
    });
    await refreshMcpStatusesOp(port);
    port.statusMessageSignal.set(`MCP server "${serverId}" stopped.`);
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

async function refreshIdeMcpStatusOnly(port: AiMcpPort): Promise<void> {
  const backend = port.getBackend();
  if (!backend.getIdeMcpServerStatus) {
    return;
  }
  try {
    const status = await backend.getIdeMcpServerStatus();
    port.ideMcpStatusSignal.set(status);
  } catch {
    // ignore transient refresh failure
  }
}

function handleIdeMcpServerEvent(port: AiMcpPort, event: IdeMcpServerEvent): void {
  switch (event.kind) {
    case 'statusChanged':
      port.ideMcpStatusSignal.set(event.status);
      break;
    case 'callLogged':
      port.ideMcpCallLogSignal.update((existing) => [event.entry, ...existing].slice(0, 200));
      void refreshIdeMcpStatusOnly(port);
      break;
    case 'approvalRequested':
      port.pendingIdeMcpApprovalSignal.set(event.request);
      break;
    case 'openFileRequested':
      port.ideMcpOpenFileEventSignal.set({
        path: event.path,
        line: event.line ?? null,
        column: event.column ?? null,
        seq: port.nextIdeMcpUiEventSeq(),
      });
      break;
    case 'showDiffRequested':
      port.ideMcpShowDiffEventSignal.set({
        title: event.title,
        leftLabel: event.leftLabel,
        rightLabel: event.rightLabel,
        leftContent: event.leftContent,
        rightContent: event.rightContent,
        filePath: event.filePath ?? null,
        seq: port.nextIdeMcpUiEventSeq(),
      });
      break;
  }
}

function handleMcpClientEvent(port: AiMcpPort, event: McpClientEvent): void {
  switch (event.kind) {
    case 'toolsListChanged':
      port.mcpToolsByServerSignal.update((map) => ({ ...map, [event.serverId]: event.tools }));
      break;
    case 'promptsListChanged':
      port.mcpPromptsByServerSignal.update((map) => ({
        ...map,
        [event.serverId]: event.prompts,
      }));
      break;
    case 'resourcesListChanged':
      port.mcpResourcesByServerSignal.update((map) => ({
        ...map,
        [event.serverId]: event.resources,
      }));
      break;
    case 'elicitationRequested':
      port.pendingMcpElicitationSignal.set(event.request);
      break;
    case 'serverStatusChanged':
      port.mcpStatusesSignal.update((existing) => {
        const rest = existing.filter((s) => s.serverId !== event.status.serverId);
        return [...rest, event.status].sort((a, b) => a.serverId.localeCompare(b.serverId));
      });
      break;
  }
}

export async function ensureMcpEventSubscriptionsOp(port: AiMcpPort): Promise<void> {
  const backend = port.getBackend();
  if (!port.isIdeMcpEventsSubscribed() && backend.subscribeIdeMcpServerEvents) {
    port.setIdeMcpEventsSubscribed(true);
    try {
      const initial = await backend.subscribeIdeMcpServerEvents((event) => {
        handleIdeMcpServerEvent(port, event);
      });
      if (initial) {
        port.ideMcpStatusSignal.set(initial);
      }
    } catch {
      port.setIdeMcpEventsSubscribed(false);
    }
  }
  if (!port.isMcpClientEventsSubscribed() && backend.subscribeMcpClientEvents) {
    port.setMcpClientEventsSubscribed(true);
    try {
      await backend.subscribeMcpClientEvents((event) => {
        handleMcpClientEvent(port, event);
      });
    } catch {
      port.setMcpClientEventsSubscribed(false);
    }
  }
}

export async function refreshIdeMcpStateOp(port: AiMcpPort): Promise<void> {
  await refreshIdeMcpStatusOnly(port);
  const backend = port.getBackend();
  if (backend.getIdeMcpServerCallLog) {
    try {
      const log = await backend.getIdeMcpServerCallLog();
      port.ideMcpCallLogSignal.set(log);
    } catch {
      // ignore transient refresh failure
    }
  }
}

export async function startIdeMcpServerOp(
  port: AiMcpPort,
  config?: IdeMcpServerConfig,
): Promise<void> {
  const backend = port.getBackend();
  if (!backend.startIdeMcpServer) {
    return;
  }
  port.errorMessageSignal.set(null);
  try {
    const status = await backend.startIdeMcpServer(config);
    port.ideMcpStatusSignal.set(status);
    port.statusMessageSignal.set(
      status.port
        ? `IDE MCP Server listening on 127.0.0.1:${status.port}.`
        : 'IDE MCP Server started.',
    );
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function stopIdeMcpServerOp(port: AiMcpPort): Promise<void> {
  const backend = port.getBackend();
  if (!backend.stopIdeMcpServer) {
    return;
  }
  port.errorMessageSignal.set(null);
  try {
    const status = await backend.stopIdeMcpServer();
    port.ideMcpStatusSignal.set(status);
    port.statusMessageSignal.set('IDE MCP Server stopped.');
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function setIdeMcpWriteToolsOp(port: AiMcpPort, enabled: boolean): Promise<void> {
  const backend = port.getBackend();
  if (!backend.setIdeMcpServerWriteTools) {
    return;
  }
  port.errorMessageSignal.set(null);
  try {
    const status = await backend.setIdeMcpServerWriteTools(enabled);
    port.ideMcpStatusSignal.set(status);
    port.statusMessageSignal.set(
      enabled
        ? 'IDE MCP write/execute tools enabled (approval required per call).'
        : 'IDE MCP server switched to read-only mode.',
    );
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function respondIdeMcpApprovalOp(port: AiMcpPort, approved: boolean): Promise<void> {
  const req = port.pendingIdeMcpApprovalSignal();
  port.pendingIdeMcpApprovalSignal.set(null);
  const backend = port.getBackend();
  if (!req || !backend.respondIdeMcpApproval) {
    return;
  }
  try {
    await backend.respondIdeMcpApproval(req.requestId, approved);
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function loadIdeMcpClientSnippetOp(
  port: AiMcpPort,
  clientKind: McpClientSnippetKind,
): Promise<IdeMcpClientConfigSnippet | null> {
  const backend = port.getBackend();
  if (!backend.getIdeMcpClientConfigSnippet) {
    return null;
  }
  try {
    const snippet = await backend.getIdeMcpClientConfigSnippet(clientKind);
    port.ideMcpSnippetSignal.set(snippet);
    return snippet;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  }
}

export async function respondMcpElicitationOp(
  port: AiMcpPort,
  response: McpElicitationResponse,
): Promise<void> {
  const req = port.pendingMcpElicitationSignal();
  port.pendingMcpElicitationSignal.set(null);
  const backend = port.getBackend();
  if (!req || !backend.respondMcpElicitation) {
    return;
  }
  try {
    await backend.respondMcpElicitation(req.requestId, response);
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function startMcpOAuthOp(
  port: AiMcpPort,
  serverId: string,
): Promise<McpOAuthStartResult | null> {
  const backend = port.getBackend();
  if (!backend.startMcpOAuth) {
    return null;
  }
  port.errorMessageSignal.set(null);
  try {
    const res = await backend.startMcpOAuth(serverId, port.workspaceRootSignal() || '.');
    port.lastOAuthStartSignal.set(res);
    port.statusMessageSignal.set(res.message ?? 'OAuth 2.1 browser authorization started.');
    return res;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  }
}

export async function logoutMcpOAuthOp(port: AiMcpPort, serverId: string): Promise<void> {
  const backend = port.getBackend();
  if (!backend.logoutMcpOAuth) {
    return;
  }
  try {
    await backend.logoutMcpOAuth(serverId);
    await refreshMcpStatusesOp(port);
    port.statusMessageSignal.set('Cleared OAuth tokens from OS Keychain.');
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function refreshProjectMcpServersOp(port: AiMcpPort): Promise<void> {
  const root = port.workspaceRootSignal().trim();
  const backend = port.getBackend();
  if (!root || !backend.discoverProjectMcpServers) {
    return;
  }
  try {
    const entries = await backend.discoverProjectMcpServers(root);
    port.projectMcpServersSignal.set(entries);
  } catch {
    // ignore if workspace not yet ready
  }
}

export async function approveProjectMcpServerOp(
  port: AiMcpPort,
  entry: ProjectMcpServerEntry,
): Promise<void> {
  const root = port.workspaceRootSignal().trim();
  const backend = port.getBackend();
  if (!root || !backend.approveProjectMcpServer) {
    return;
  }
  port.errorMessageSignal.set(null);
  try {
    await backend.approveProjectMcpServer(root, entry.config.id, entry.signatureSha256);
    await refreshProjectMcpServersOp(port);
    port.statusMessageSignal.set(`Approved project MCP server "${entry.config.name}".`);
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function scanExternalMcpImportsOp(
  port: AiMcpPort,
): Promise<readonly ExternalMcpImportCandidate[]> {
  const backend = port.getBackend();
  if (!backend.scanExternalMcpImports) {
    return [];
  }
  try {
    const candidates = await backend.scanExternalMcpImports();
    port.externalMcpImportsSignal.set(candidates);
    return candidates;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return [];
  }
}

export async function importExternalMcpServersOp(
  port: AiMcpPort,
  candidates: readonly McpServerConfig[],
): Promise<void> {
  const backend = port.getBackend();
  if (!backend.importExternalMcpServers || candidates.length === 0) {
    return;
  }
  port.bumpMcpServersEpoch();
  port.errorMessageSignal.set(null);
  try {
    const updated = await backend.importExternalMcpServers(candidates);
    port.mcpServersSignal.set(updated);
    port.externalMcpImportsSignal.set([]);
    port.statusMessageSignal.set(`Imported ${candidates.length} external MCP server(s).`);
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  }
}

export async function executeMcpPromptOp(
  port: AiMcpPort,
  serverId: string,
  promptName: string,
  args: Record<string, unknown> = {},
): Promise<McpPromptGetResult | null> {
  const backend = port.getBackend();
  if (!backend.getMcpPrompt) {
    return null;
  }
  port.errorMessageSignal.set(null);
  try {
    return await backend.getMcpPrompt(
      serverId,
      promptName,
      args,
      port.workspaceRootSignal() || '.',
    );
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  }
}

export async function readMcpResourceContentOp(
  port: AiMcpPort,
  serverId: string,
  uri: string,
): Promise<McpResourceContent | null> {
  const backend = port.getBackend();
  if (!backend.readMcpResource) {
    return null;
  }
  port.errorMessageSignal.set(null);
  try {
    return await backend.readMcpResource(serverId, uri, port.workspaceRootSignal() || '.');
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  }
}
