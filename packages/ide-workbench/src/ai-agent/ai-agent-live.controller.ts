import { ApiProviderConfig, DiscoveredModelsResult } from '../ai/ai.models';
import { findCatalogModel, resolveProviderCapabilities } from '../ai/ai-model-catalog';
import {
  AgentSessionSummary,
  AiCheckpointItem,
  AiReviewScope,
  BackendAiChangeSet,
  CodebaseQaEntry,
  SandboxStatusDto,
} from './ai-agent.models';
import {
  applyBackendAgentEvent,
  hydratePersistedSessionState,
  ingestBackendChangeSetState,
} from './ai-agent-events.helper';
import {
  nowTimestamp,
  resolveWorkspaceFilePath,
  UNAVAILABLE_SANDBOX_STATUS,
} from './ai-agent-fixtures';
import { AiAgentStatePort } from './ai-agent-state.port';

export async function refreshSandboxStatusOp(port: AiAgentStatePort): Promise<SandboxStatusDto> {
  if (!port.backend?.getSandboxStatus) {
    port.sandboxStatus.set(UNAVAILABLE_SANDBOX_STATUS);
    return UNAVAILABLE_SANDBOX_STATUS;
  }
  try {
    const status = await port.backend.getSandboxStatus();
    if (status && typeof status.available === 'boolean') {
      port.sandboxStatus.set(status);
      return status;
    }
  } catch {
    // Fail closed to unavailable -> automatic downgrade to 'ask'.
  }
  port.sandboxStatus.set(UNAVAILABLE_SANDBOX_STATUS);
  return UNAVAILABLE_SANDBOX_STATUS;
}

export async function refreshSessionsOp(
  port: AiAgentStatePort,
): Promise<readonly AgentSessionSummary[]> {
  const ws = port.workspaceRoot().trim();
  if (!port.backend?.listSessions || !ws) {
    return port.sessions();
  }
  try {
    const list = await port.backend.listSessions(ws);
    port.sessions.set(list);
    return list;
  } catch {
    return port.sessions();
  }
}

export async function loadSessionOp(port: AiAgentStatePort, sessionId: string): Promise<boolean> {
  const ws = port.workspaceRoot().trim();
  if (!port.backend?.loadSession || !ws || !sessionId.trim()) {
    return false;
  }
  try {
    const session = await port.backend.loadSession(ws, sessionId);
    hydratePersistedSessionState(port, session, ws);
    port.statusMessage.set(`Loaded persisted session "${session.title}".`);
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    return false;
  }
}

export async function deleteSessionOp(port: AiAgentStatePort, sessionId: string): Promise<boolean> {
  const ws = port.workspaceRoot().trim();
  if (!port.backend?.deleteSession || !ws || !sessionId.trim()) {
    return false;
  }
  try {
    const deleted = await port.backend.deleteSession(ws, sessionId);
    if (port.activePersistedSessionId() === sessionId) {
      port.startNewSession();
    }
    await port.refreshSessions();
    return deleted;
  } catch {
    return false;
  }
}

export async function discoverModelsForProviderOp(
  port: AiAgentStatePort,
  providerId: string,
  forceRefresh = false,
): Promise<DiscoveredModelsResult | null> {
  if (!port.backend?.discoverModels || !providerId.trim()) {
    return null;
  }
  try {
    const result = await port.backend.discoverModels(providerId, forceRefresh);
    if (result && Array.isArray(result.models) && result.models.length > 0) {
      port.discoveredModelsByProvider.update((prev) => ({
        ...prev,
        [providerId]: result,
      }));
      return result;
    }
    return null;
  } catch {
    return null;
  }
}

export async function refreshProviderReadinessOp(port: AiAgentStatePort): Promise<void> {
  if (!port.backend) {
    port.needsProviderSetup.set(false);
    port.cliProviderNotice.set(null);
    return;
  }
  try {
    const providers = await port.backend.listProviders();
    port.providers.set(providers);

    const compatible = providers.filter(
      (p) => p.enabled && resolveProviderCapabilities(p).supportsAgentLoop,
    );
    const isProviderReady = (p: ApiProviderConfig): boolean =>
      p.kind === 'localOpenAi' ? p.ready !== false : p.hasCredentials === true && p.ready !== false;

    const existing = compatible.find((p) => p.id === port.activeProviderId() && isProviderReady(p));
    const cloudReady = compatible.find((p) => p.kind !== 'localOpenAi' && isProviderReady(p));
    const localReady = compatible.find((p) => p.kind === 'localOpenAi' && isProviderReady(p));
    const active = existing ?? cloudReady ?? localReady ?? null;

    const connectedCli = providers.find(
      (p) =>
        p.enabled &&
        resolveProviderCapabilities(p).isCli &&
        (p.ready === true || p.hasCredentials === true),
    );
    const anyCli = providers.find((p) => p.enabled && resolveProviderCapabilities(p).isCli);

    if (!active && (connectedCli || anyCli)) {
      const cliLabel = (connectedCli ?? anyCli)?.label ?? 'Claude Code (CLI / Login)';
      port.cliProviderNotice.set(
        `${cliLabel} uses a CLI transport. Select an external ACP agent (Claude Code, Gemini CLI, Codex, etc.) in the Agent selector above, or configure an HTTP API provider / Local Ollama for the built-in loop.`,
      );
    } else if (connectedCli && !cloudReady) {
      port.cliProviderNotice.set(
        `${connectedCli.label} runs via ACP — choose it in the Agent selector above, or use ${active?.label ?? 'an HTTP provider'} for the built-in loop.`,
      );
    } else {
      port.cliProviderNotice.set(null);
    }

    port.needsProviderSetup.set(active === null);
    if (active) {
      port.activeProviderId.set(active.id);
      port.activeModel.set(active.model);
      const entry = findCatalogModel(active.kind, active.model);
      port.tokenBudget.update((b) => ({
        ...b,
        modelName: active.model,
        maxTokens: entry?.contextWindow ?? b.maxTokens,
      }));
      void discoverModelsForProviderOp(port, active.id, false);
    } else {
      port.activeProviderId.set(null);
      port.activeModel.set(null);
      port.tokenBudget.update((b) => ({ ...b, modelName: 'Setup required' }));
    }
  } catch {
    port.needsProviderSetup.set(true);
  }
}

export async function runGoalLiveOp(port: AiAgentStatePort, goal: string): Promise<void> {
  if (!port.backend) {
    return;
  }
  const selectedProvider = port.providers().find((p) => p.id === port.activeProviderId());
  if (selectedProvider && !resolveProviderCapabilities(selectedProvider).supportsAgentLoop) {
    const msg = `Provider '${selectedProvider.label}' does not support the built-in Agent Loop. Select an HTTP API provider or pick an external ACP agent in the Agent selector above.`;
    port.errorMessage.set(msg);
    port.cliProviderNotice.set(msg);
    port.statusMessage.set(msg);
    port.runStatus.set('idle');
    return;
  }
  if (port.providers().length > 0 && port.compatibleAgentProviders().length === 0) {
    const msg =
      'No provider compatible with the built-in Agent Loop is enabled. Configure an HTTP API provider (Anthropic, OpenAI, Gemini, or Local Ollama) or pick an external ACP agent in the Agent selector above.';
    port.errorMessage.set(msg);
    port.cliProviderNotice.set(msg);
    port.statusMessage.set(msg);
    port.needsProviderSetup.set(true);
    port.runStatus.set('idle');
    return;
  }

  const ws = port.workspaceRoot().trim() || '.';
  const existingSid = port.activePersistedSessionId();
  const sessionId = existingSid ?? port.nextId('agent-session');
  port.setActiveSessionId(sessionId);
  port.errorMessage.set(null);
  port.activeGoal.set(goal);
  port.pendingPlanApproval.set(null);
  port.pendingBudgetExceeded.set(null);
  port.streamingAssistantText.set('');
  port.streamingThinkingText.set('');
  port.streamingToolArgsByCallId.set({});
  port.runStatus.set(port.agentMode() === 'plan' ? 'planning' : 'running');
  if (port.agentMode() === 'plan') {
    port.planState.set('planning');
  }
  if (!existingSid) {
    port.planSteps.set([]);
    port.toolTrace.set([]);
  }
  port.statusMessage.set(
    port.agentMode() === 'plan'
      ? 'Starting live AI Agent in Plan Mode (read-only)...'
      : 'Starting live AI Agent session...',
  );

  try {
    const result = await port.backend.runAgent(
      {
        sessionId,
        workspaceRoot: ws,
        goal,
        providerId: port.activeProviderId(),
        model: port.activeModel(),
        approvalPolicy: port.effectiveApprovalPolicy(),
        commandAllowlist: port.commandAllowlist(),
        maxTokens: port.budgetConfig().maxTokens,
        mode: port.agentMode(),
        resumeSessionId: existingSid,
        budget: port.budgetConfig(),
        extraContext: port.agentContextBundle(),
      },
      (ev) => applyBackendAgentEvent(port, ev, ws),
    );

    port.needsProviderSetup.set(false);
    if (result.sessionId) {
      port.activePersistedSessionId.set(result.sessionId);
    }
    if (result.planState) {
      port.planState.set(result.planState);
    }
    if (result.budgetStatus) {
      port.budgetStatus.set(result.budgetStatus);
    }
    if (result.transcript && result.transcript.length > 0) {
      port.transcript.set(result.transcript);
    }
    if (result.checkpoints && result.checkpoints.length > 0) {
      const fromResult: AiCheckpointItem[] = [...result.checkpoints].reverse().map((cp) => ({
        id: cp.id,
        label: cp.label,
        createdAt: new Date(cp.createdAtMs).toTimeString().slice(0, 8),
        filesAffected: cp.files.length,
        goalSummary: goal,
        restored: false,
        sessionId: cp.sessionId ?? result.sessionId ?? null,
        messageId: cp.messageId ?? null,
      }));
      // Merge instead of blindly replacing so checkpoints recorded concurrently (e.g. an
      // applyChangeSet triggered right after the `completed` stream event) are never dropped.
      port.checkpoints.update((existing) => {
        const resultIds = new Set(fromResult.map((c) => c.id));
        const preservedExtra = existing.filter((c) => !resultIds.has(c.id));
        const restoredMap = new Map(existing.map((c) => [c.id, c.restored]));
        const mergedResult = fromResult.map((c) => ({
          ...c,
          restored: restoredMap.get(c.id) ?? c.restored,
        }));
        return [...preservedExtra, ...mergedResult];
      });
    }
    port.streamingAssistantText.set('');
    port.streamingThinkingText.set('');
    port.streamingToolArgsByCallId.set({});
    port.pendingPlanApproval.set(null);
    port.pendingBudgetExceeded.set(null);
    port.tokenBudget.update((b) => ({
      ...b,
      usedTokens:
        result.budgetStatus?.usedTokens ?? result.usage.totalTokens ?? result.budget.usedTokens,
      maxTokens: result.budgetStatus?.maxTokens ?? result.budget.maxTokens,
      redactedSecretsCount: b.redactedSecretsCount + result.budget.redactedSecrets,
    }));
    if (result.changeSet) {
      ingestBackendChangeSetState(port, result.changeSet, ws);
    }
    if (result.cancelled) {
      port.runStatus.set('cancelled');
    } else {
      port.runStatus.set('completed');
    }
    port.statusMessage.set(result.assistantSummary);
    void port.refreshSessions();
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    if (
      msg.toLowerCase().includes('no api key') ||
      msg.toLowerCase().includes('no ai provider') ||
      msg.toLowerCase().includes('permissiondenied')
    ) {
      port.needsProviderSetup.set(true);
    }
    port.pendingPlanApproval.set(null);
    port.pendingBudgetExceeded.set(null);
    port.runStatus.set('idle');
    port.statusMessage.set(msg);
  } finally {
    if (port.getActiveSessionId() === sessionId) {
      port.setActiveSessionId(null);
    }
  }
}

export async function applyAcceptedChangesOp(port: AiAgentStatePort): Promise<boolean> {
  if (!port.backend) {
    port.keepAll();
    return true;
  }
  const ws = port.workspaceRoot().trim();
  const lastCs = port.getLastBackendChangeSet();
  if (!ws || !lastCs) {
    port.statusMessage.set('No staged multi-file change set to apply.');
    return false;
  }
  const uiFiles = port.changeSetFiles();
  const updatedChangeSet: BackendAiChangeSet = {
    ...lastCs,
    files: lastCs.files.map((orig) => {
      const match = uiFiles.find((f) => f.relPath === orig.filePath);
      if (!match) {
        return orig;
      }
      return {
        ...orig,
        status: match.status,
        hunks: orig.hunks.map((h) => {
          const mh = match.hunks.find((uh) => uh.id === h.id);
          return mh ? { ...h, status: mh.status } : h;
        }),
      };
    }),
  };

  try {
    port.errorMessage.set(null);
    const currentSid = port.activePersistedSessionId();
    const latestEntryId =
      port.transcript().length > 0 ? port.transcript()[port.transcript().length - 1]?.id : null;
    const cp = await port.backend.applyChangeSet(
      ws,
      updatedChangeSet,
      null,
      currentSid,
      latestEntryId ?? null,
    );
    const uiCp: AiCheckpointItem = {
      id: cp.id,
      label: cp.label,
      createdAt: nowTimestamp(),
      filesAffected: cp.files.length,
      goalSummary: updatedChangeSet.title,
      restored: false,
      sessionId: cp.sessionId ?? currentSid,
      messageId: cp.messageId ?? latestEntryId ?? null,
    };
    port.checkpoints.update((list) => [uiCp, ...list.filter((c) => c.id !== uiCp.id)]);
    if (latestEntryId) {
      port.transcript.update((entries) =>
        entries.map((e) => (e.id === latestEntryId ? { ...e, checkpointId: cp.id } : e)),
      );
    }
    port.statusMessage.set(
      `Applied accepted edits atomically to ${cp.files.length} file(s) (checkpoint ${cp.id}).`,
    );
    if (cp.files.length > 0) {
      port.diskFilesModified.set(
        cp.files.map((f) => ({
          filePath: resolveWorkspaceFilePath(ws, f.relativePath),
          relPath: f.relativePath,
        })),
      );
    }
    void port.refreshSessions();
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    port.statusMessage.set(`Apply failed: ${msg}`);
    return false;
  }
}

export async function rollbackToCheckpointOp(
  port: AiAgentStatePort,
  checkpointId: string,
): Promise<boolean> {
  if (!port.backend) {
    return port.restoreCheckpoint(checkpointId);
  }
  const ws = port.workspaceRoot().trim();
  if (!ws) {
    return false;
  }
  if (port.backend.rollbackToCheckpoint) {
    try {
      port.errorMessage.set(null);
      const res = await port.backend.rollbackToCheckpoint(
        ws,
        checkpointId,
        port.activePersistedSessionId(),
      );
      if (res.session) {
        hydratePersistedSessionState(port, res.session, ws);
      }
      port.checkpoints.update((list) =>
        list.map((cp) => (cp.id === checkpointId ? { ...cp, restored: true } : cp)),
      );
      port.statusMessage.set(
        `Rolled back to checkpoint ${checkpointId} (${res.restoredFiles} file(s) restored on disk).`,
      );
      const restoredFiles = port.changeSetFiles().map((f) => ({
        filePath: f.filePath,
        relPath: f.relPath,
      }));
      if (restoredFiles.length > 0) {
        port.diskFilesModified.set(restoredFiles);
      }
      void port.refreshSessions();
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      port.errorMessage.set(msg);
      return false;
    }
  }
  return port.restoreCheckpoint(checkpointId);
}

export async function runReviewLiveOp(port: AiAgentStatePort, scope: AiReviewScope): Promise<void> {
  if (!port.backend) {
    return;
  }
  port.errorMessage.set(null);
  port.statusMessage.set(`Running live AI Code Review on scope "${scope}"...`);
  try {
    const findings = await port.backend.runCodeReview({
      workspaceRoot: port.workspaceRoot().trim() || '.',
      scope,
      providerId: port.activeProviderId(),
      model: port.activeModel(),
    });
    port.needsProviderSetup.set(false);
    port.reviewFindings.set(findings);
    port.statusMessage.set(
      findings.length === 0
        ? `AI Code Review finished on "${scope}" with 0 findings (or no uncommitted diff).`
        : `AI Code Review found ${findings.length} finding(s) on "${scope}".`,
    );
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    if (msg.toLowerCase().includes('no api key') || msg.toLowerCase().includes('no ai provider')) {
      port.needsProviderSetup.set(true);
    }
    port.statusMessage.set(msg);
  }
}

export async function askCodebaseLiveOp(port: AiAgentStatePort, question: string): Promise<void> {
  if (!port.backend) {
    return;
  }
  port.errorMessage.set(null);
  port.statusMessage.set('Searching dc-index FTS5 & symbols and querying LLM...');
  const ws = port.workspaceRoot().trim() || '.';
  try {
    const res = await port.backend.askCodebase({
      workspaceRoot: ws,
      question,
      maxTokens: port.tokenBudget().maxTokens,
      providerId: port.activeProviderId(),
      model: port.activeModel(),
    });
    port.needsProviderSetup.set(false);
    const entry: CodebaseQaEntry = {
      id: port.nextId('qa'),
      question: res.question,
      answer: res.answer,
      askedAt: nowTimestamp(),
      retrievalSources: ['dc-index FTS5', 'Symbol Index'],
      citations: res.citations.map((c, idx) => ({
        id: port.nextId(`cit-${idx}`),
        filePath: resolveWorkspaceFilePath(ws, c.filePath),
        relPath: c.filePath,
        line: c.line,
        excerpt: c.snippet,
      })),
      secretRedactionsCount: res.budget.redactedSecrets,
    };
    port.qaHistory.update((list) => [entry, ...list]);
    port.tokenBudget.update((b) => ({
      ...b,
      usedTokens: res.budget.usedTokens,
      redactedSecretsCount: b.redactedSecretsCount + res.budget.redactedSecrets,
    }));
    port.statusMessage.set(
      `Codebase Q&A answered with ${entry.citations.length} verified citation(s).`,
    );
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    if (msg.toLowerCase().includes('no api key') || msg.toLowerCase().includes('no ai provider')) {
      port.needsProviderSetup.set(true);
    }
    port.statusMessage.set(msg);
  }
}
