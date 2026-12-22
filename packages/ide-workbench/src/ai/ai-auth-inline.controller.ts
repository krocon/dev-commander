import { Signal, WritableSignal } from '@angular/core';
import {
  AiBackendApi,
  ApiProviderConfig,
  ClaudeLoginMode,
  CliAuthStatus,
  DiscoveredModelsResult,
  InlineCodeProposal,
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineEditStreamEvent,
  LocalFimModelInfo,
  NextEditMode,
  NextEditRequest,
  NextEditResponse,
  StreamInlineEditRequest,
  TerminalErrorFixResult,
} from './ai.models';
import { formatAiError } from './ai-formatters';

export interface AiAuthInlinePort {
  getBackend(): AiBackendApi;
  readonly providersSignal: WritableSignal<readonly ApiProviderConfig[]>;
  readonly activeProviderIdSignal: WritableSignal<string>;
  readonly activeModelSignal: WritableSignal<string>;
  readonly activeProvider: Signal<ApiProviderConfig | null>;
  readonly resolvedActiveProviderId: Signal<string | null>;
  readonly resolvedActiveModel: Signal<string | null>;
  readonly discoveredModelsByProviderSignal: WritableSignal<
    Readonly<Record<string, DiscoveredModelsResult>>
  >;
  readonly modelsLoadingSignal: WritableSignal<boolean>;
  readonly claudeAuthStatusSignal: WritableSignal<CliAuthStatus | null>;
  readonly claudeAuthBusySignal: WritableSignal<boolean>;
  readonly keychainBusySignal: WritableSignal<boolean>;
  readonly errorMessageSignal: WritableSignal<string | null>;
  readonly statusMessageSignal: WritableSignal<string | null>;
  readonly workspaceRootSignal: WritableSignal<string>;
  readonly inlineCompletionModeSignal: WritableSignal<InlineCompletionMode>;
  readonly localFimModelSignal: WritableSignal<string>;
  readonly localFimBaseUrlSignal: WritableSignal<string>;
  readonly localFimModelsSignal: WritableSignal<readonly LocalFimModelInfo[]>;
  readonly inlineCompletionStatusSignal: WritableSignal<InlineCompletionStatusDto | null>;
  readonly nextEditModeSignal: WritableSignal<NextEditMode>;
  readonly nextEditModelSignal: WritableSignal<string>;
  readonly nextEditBaseUrlSignal: WritableSignal<string>;

  bumpCredentialEpoch(): void;
  selectProvider(providerId: string): void;
}

export async function refreshClaudeAuthStatusOp(
  port: AiAuthInlinePort,
): Promise<CliAuthStatus | null> {
  const backend = port.getBackend();
  if (!backend.getClaudeAuthStatus) {
    return null;
  }
  port.bumpCredentialEpoch();
  try {
    const status = await backend.getClaudeAuthStatus();
    port.claudeAuthStatusSignal.set(status);
    const updated = await backend.listProviders();
    if (updated.length > 0) {
      port.providersSignal.set(updated);
    }
    return status;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  }
}

export async function signInWithClaudeBrowserOp(
  port: AiAuthInlinePort,
  mode: ClaudeLoginMode = 'claudeAi',
): Promise<CliAuthStatus | null> {
  const backend = port.getBackend();
  if (!backend.loginClaudeAuth || port.claudeAuthBusySignal()) {
    return null;
  }
  port.bumpCredentialEpoch();
  port.errorMessageSignal.set(null);
  port.claudeAuthBusySignal.set(true);
  port.statusMessageSignal.set(
    'Browser opened for Claude sign-in. Complete authentication in your browser...',
  );
  try {
    const status = await backend.loginClaudeAuth(mode);
    port.claudeAuthStatusSignal.set(status);
    const updated = await backend.listProviders();
    if (updated.length > 0) {
      port.providersSignal.set(updated);
    }
    if (status.loggedIn) {
      const cliProvider = port.providersSignal().find((p) => p.kind === 'claudeCodeCli');
      if (cliProvider) {
        port.selectProvider(cliProvider.id);
      }
      const acct = status.accountLabel ?? status.subscription ?? 'Claude Code';
      port.statusMessageSignal.set(`Connected to Claude Code (${acct}).`);
    } else {
      port.statusMessageSignal.set(
        status.detail ?? 'Claude login finished, but no active session was detected.',
      );
    }
    return status;
  } catch (err) {
    port.statusMessageSignal.set(null);
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  } finally {
    port.claudeAuthBusySignal.set(false);
  }
}

export async function cancelClaudeBrowserLoginOp(port: AiAuthInlinePort): Promise<void> {
  const backend = port.getBackend();
  if (!backend.cancelClaudeAuthLogin) {
    return;
  }
  try {
    await backend.cancelClaudeAuthLogin();
    port.statusMessageSignal.set('Claude browser login cancelled.');
  } finally {
    port.claudeAuthBusySignal.set(false);
  }
}

export async function signOutClaudeOp(port: AiAuthInlinePort): Promise<void> {
  const backend = port.getBackend();
  if (!backend.logoutClaudeAuth || port.claudeAuthBusySignal()) {
    return;
  }
  port.bumpCredentialEpoch();
  port.errorMessageSignal.set(null);
  port.claudeAuthBusySignal.set(true);
  try {
    const status = await backend.logoutClaudeAuth();
    port.claudeAuthStatusSignal.set(status);
    const updated = await backend.listProviders();
    if (updated.length > 0) {
      port.providersSignal.set(updated);
    }
    port.statusMessageSignal.set('Signed out of Claude Code.');
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
  } finally {
    port.claudeAuthBusySignal.set(false);
  }
}

export async function saveProviderApiKeyOp(
  port: AiAuthInlinePort,
  providerId: string,
  apiKey: string,
): Promise<boolean> {
  const trimmed = apiKey.trim();
  if (!trimmed) {
    port.errorMessageSignal.set('Please enter a non-empty API key.');
    return false;
  }
  const backend = port.getBackend();
  if (!backend.setProviderApiKey) {
    port.errorMessageSignal.set('OS Keychain storage requires Dev Commander desktop runtime.');
    return false;
  }
  port.bumpCredentialEpoch();
  port.errorMessageSignal.set(null);
  port.keychainBusySignal.set(true);
  try {
    const updated = await backend.setProviderApiKey(providerId, trimmed);
    if (updated.length > 0) {
      port.providersSignal.set(updated);
    }
    const target = port.providersSignal().find((p) => p.id === providerId);
    if (target) {
      port.selectProvider(target.id);
    }
    void discoverModelsForProviderOp(port, providerId, true);
    port.statusMessageSignal.set(
      `Saved API key for ${target?.label ?? providerId} securely in OS Keychain.`,
    );
    return true;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return false;
  } finally {
    port.keychainBusySignal.set(false);
  }
}

export async function removeProviderApiKeyOp(
  port: AiAuthInlinePort,
  providerId: string,
): Promise<boolean> {
  const backend = port.getBackend();
  if (!backend.deleteProviderApiKey) {
    return false;
  }
  port.bumpCredentialEpoch();
  port.errorMessageSignal.set(null);
  port.keychainBusySignal.set(true);
  try {
    const updated = await backend.deleteProviderApiKey(providerId);
    if (updated.length > 0) {
      port.providersSignal.set(updated);
    }
    const target = port.providersSignal().find((p) => p.id === providerId);
    port.statusMessageSignal.set(
      `Removed stored OS Keychain key for ${target?.label ?? providerId}.`,
    );
    return true;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return false;
  } finally {
    port.keychainBusySignal.set(false);
  }
}

export async function discoverModelsForProviderOp(
  port: AiAuthInlinePort,
  providerId: string,
  forceRefresh = false,
): Promise<DiscoveredModelsResult | null> {
  const backend = port.getBackend();
  if (!backend.discoverModels || !providerId.trim()) {
    return null;
  }
  port.modelsLoadingSignal.set(true);
  try {
    const result = await backend.discoverModels(providerId, forceRefresh);
    if (result && Array.isArray(result.models) && result.models.length > 0) {
      port.discoveredModelsByProviderSignal.update((prev) => ({
        ...prev,
        [providerId]: result,
      }));
      return result;
    }
    return null;
  } catch {
    return null;
  } finally {
    port.modelsLoadingSignal.set(false);
  }
}

export async function refreshModelsForActiveProviderOp(port: AiAuthInlinePort): Promise<void> {
  const provider = port.activeProvider();
  if (!provider) {
    return;
  }
  const result = await discoverModelsForProviderOp(port, provider.id, true);
  if (result) {
    const source = result.fromDiscovery
      ? `live (${result.models.length} models)`
      : `offline catalog (${result.models.length} models)`;
    port.statusMessageSignal.set(
      result.warning
        ? `Refreshed ${provider.label} models via ${source}: ${result.warning}`
        : `Refreshed ${provider.label} models via ${source}.`,
    );
  }
}

export async function refreshInlineCompletionStatusOp(
  port: AiAuthInlinePort,
  configuredMode: InlineCompletionMode,
  cloudOptInAccepted: boolean,
  localBaseUrl?: string | null,
  configuredLocalModel?: string | null,
): Promise<InlineCompletionStatusDto | null> {
  const backend = port.getBackend();
  if (!backend.getInlineCompletionStatus) {
    return null;
  }
  try {
    const status = await backend.getInlineCompletionStatus(
      configuredMode,
      cloudOptInAccepted,
      localBaseUrl ?? port.localFimBaseUrlSignal(),
      configuredLocalModel ?? (port.localFimModelSignal() || null),
    );
    port.inlineCompletionStatusSignal.set(status);
    return status;
  } catch {
    return null;
  }
}

export async function predictNextEditOp(
  port: AiAuthInlinePort,
  request: NextEditRequest,
  signal?: AbortSignal,
): Promise<NextEditResponse> {
  const effectiveMode = request.mode ?? port.nextEditModeSignal();
  const backend = port.getBackend();
  if (effectiveMode === 'disabled' || signal?.aborted || !backend.predictNextEdit) {
    return {
      requestId: request.requestId,
      proposal: null,
      cancelled: Boolean(signal?.aborted),
      stale: false,
      excludedByIgnore: false,
      redactedSecrets: 0,
      latencyMs: 0,
    };
  }
  const enriched: NextEditRequest = {
    ...request,
    mode: effectiveMode,
    model:
      request.model ??
      (port.nextEditModelSignal() ||
        (effectiveMode === 'localEditModel'
          ? port.localFimModelSignal()
          : port.activeModelSignal())),
    providerId:
      request.providerId ??
      (effectiveMode === 'cloudFastModel' ? port.activeProviderIdSignal() : null),
    baseUrl:
      request.baseUrl ?? (effectiveMode === 'localEditModel' ? port.nextEditBaseUrlSignal() : null),
    workspaceRoot: request.workspaceRoot ?? (port.workspaceRootSignal() || null),
  };
  try {
    return await backend.predictNextEdit(enriched, signal);
  } catch {
    return {
      requestId: request.requestId,
      proposal: null,
      cancelled: Boolean(signal?.aborted),
      stale: false,
      excludedByIgnore: false,
      redactedSecrets: 0,
      latencyMs: 0,
    };
  }
}

export async function streamInlineEditOp(
  port: AiAuthInlinePort,
  request: StreamInlineEditRequest,
  onEvent: (event: InlineEditStreamEvent) => void,
  signal?: AbortSignal,
): Promise<InlineCodeProposal> {
  port.errorMessageSignal.set(null);
  const resolvedProviderId = port.resolvedActiveProviderId();
  const resolvedModel = port.resolvedActiveModel();
  const enriched: StreamInlineEditRequest = {
    ...request,
    providerId: request.providerId ?? resolvedProviderId,
    model: request.model ?? resolvedModel,
    workspaceRoot: request.workspaceRoot ?? (port.workspaceRootSignal() || null),
  };
  const backend = port.getBackend();
  if (backend.streamInlineEdit) {
    return backend.streamInlineEdit(enriched, onEvent, signal);
  }
  const fallback = await backend.generateInlineCode({
    providerId: enriched.providerId ?? port.activeProviderIdSignal(),
    model: enriched.model ?? port.activeModelSignal(),
    filePath: enriched.filePath,
    language: enriched.language,
    originalCode: enriched.originalCode,
    prompt: enriched.prompt,
  });
  onEvent({
    streamId: enriched.streamId ?? 'fallback',
    deltaText: fallback.proposedCode,
    fullText: fallback.proposedCode,
    done: true,
    providerLabel: fallback.providerLabel,
    model: fallback.model,
    activeRulesCount: 0,
  });
  return fallback;
}

export async function explainAndFixTerminalOutputOp(
  port: AiAuthInlinePort,
  request: {
    readonly selectedOutput: string;
    readonly lastCommand?: string | null;
    readonly exitCode?: number | null;
    readonly shell: string;
    readonly os: string;
    readonly cwd?: string | null;
  },
): Promise<TerminalErrorFixResult> {
  const backend = port.getBackend();
  if (!backend.explainAndFixTerminalOutput) {
    throw new Error('Terminal AI explain/fix backend is not available.');
  }
  return backend.explainAndFixTerminalOutput({
    ...request,
    providerId: port.resolvedActiveProviderId(),
    model: port.resolvedActiveModel(),
  });
}

export async function detectLocalFimModelsOp(
  port: AiAuthInlinePort,
  baseUrl?: string | null,
): Promise<readonly LocalFimModelInfo[]> {
  const backend = port.getBackend();
  if (!backend.detectLocalFimModels) {
    return [];
  }
  try {
    const models = await backend.detectLocalFimModels(baseUrl ?? port.localFimBaseUrlSignal());
    port.localFimModelsSignal.set(models);
    const preferred = models.find((m) => m.recommended) ?? models.find((m) => m.supportsNativeFim);
    if (preferred) {
      port.localFimModelSignal.set(preferred.name);
    }
    return models;
  } catch {
    return [];
  }
}

export async function requestInlineCompletionOp(
  port: AiAuthInlinePort,
  request: InlineCompletionRequest,
  signal?: AbortSignal,
): Promise<InlineCompletionResponse> {
  const effectiveMode = request.mode ?? port.inlineCompletionModeSignal();
  const backend = port.getBackend();
  if (effectiveMode === 'disabled' || signal?.aborted || !backend.requestInlineCompletion) {
    return {
      requestId: request.requestId,
      candidates: [],
      cancelled: Boolean(signal?.aborted),
      fromCache: false,
      excludedByIgnore: false,
      redactedSecrets: 0,
      latencyMs: 0,
    };
  }

  const enriched: InlineCompletionRequest = {
    ...request,
    mode: effectiveMode,
    model:
      request.model ??
      (effectiveMode === 'localFim' ? port.localFimModelSignal() : port.activeModelSignal()),
    providerId:
      request.providerId ?? (effectiveMode === 'cloudFim' ? port.activeProviderIdSignal() : null),
    baseUrl:
      request.baseUrl ?? (effectiveMode === 'localFim' ? port.localFimBaseUrlSignal() : null),
    workspaceRoot: request.workspaceRoot ?? (port.workspaceRootSignal() || null),
  };

  try {
    return await backend.requestInlineCompletion(enriched, signal);
  } catch {
    return {
      requestId: request.requestId,
      candidates: [],
      cancelled: Boolean(signal?.aborted),
      fromCache: false,
      excludedByIgnore: false,
      redactedSecrets: 0,
      latencyMs: 0,
    };
  }
}
