import { findCatalogModel, resolveProviderCapabilities } from '../ai/ai-model-catalog';
import {
  AgentApprovalPolicyInput,
  AiChangeSetStatus,
  AiReviewFindingItem,
  AiReviewScope,
  BackendAgentPlanStep,
  CodebaseQaEntry,
} from './ai-agent.models';
import {
  buildAnswerForQuestion,
  buildOfflineGoalRun,
  buildOfflineReviewFinding,
  buildSuggestedFixFile,
  formatPolicyLabel,
  normalizeApprovalPolicy,
  nowTimestamp,
  retrieveCitationsForQuestion,
  SECRET_PATTERN,
} from './ai-agent-fixtures';
import { discoverModelsForProviderOp } from './ai-agent-live.controller';
import { AiAgentStatePort } from './ai-agent-state.port';

export function consumeTokensOp(port: AiAgentStatePort, delta: number, addedRedactions = 0): void {
  port.tokenBudget.update((budget) => ({
    ...budget,
    usedTokens: Math.min(budget.maxTokens, budget.usedTokens + delta),
    redactedSecretsCount: budget.redactedSecretsCount + addedRedactions,
  }));
}

export function setWorkspaceRootOp(port: AiAgentStatePort, root: string): void {
  const normalized = root.trim();
  if (normalized === port.workspaceRoot()) {
    return;
  }
  port.workspaceRoot.set(normalized);
  // Preserve an open managed session belonging to this workspace when the Agent Panel mounts lazily.
  if (
    port.activeManagedSessionId() &&
    normalized &&
    port.activeManagedSessionWorkspace() === normalized
  ) {
    void port.refreshSessions();
    void port.refreshAcpAgents();
    return;
  }
  port.exitManagedSession();
  port.setActiveSessionId(null);
  const prevAcp = port.getActiveAcpSessionId();
  if (prevAcp) {
    port.setActiveAcpSessionId(null);
    port.acpSessionInfo.set(null);
    port.pendingAcpPermission.set(null);
    if (port.backend?.stopAcpSession) {
      void port.backend.stopAcpSession(prevAcp);
    }
  }
  port.activePersistedSessionId.set(null);
  port.setLastBackendChangeSet(null);
  port.activeGoal.set('');
  port.runStatus.set('idle');
  port.planState.set('none');
  port.pendingPlanApproval.set(null);
  port.pendingBudgetExceeded.set(null);
  port.budgetStatus.set(null);
  port.transcript.set([]);
  port.streamingAssistantText.set('');
  port.streamingThinkingText.set('');
  port.streamingToolArgsByCallId.set({});
  port.planSteps.set([]);
  port.toolTrace.set([]);
  port.changeSetFiles.set([]);
  port.checkpoints.set([]);
  port.reviewFindings.set([]);
  port.qaHistory.set([]);
  port.errorMessage.set(null);
  port.statusMessage.set(
    normalized ? `Workspace ready (${normalized}).` : 'Open a project folder to run AI Agent.',
  );
  if (normalized) {
    void port.refreshSessions();
    void port.refreshAcpAgents();
  } else {
    port.sessions.set([]);
  }
}

export function startNewSessionOp(port: AiAgentStatePort): void {
  port.exitManagedSession();
  port.activePersistedSessionId.set(null);
  port.setLastBackendChangeSet(null);
  port.planState.set('none');
  port.pendingPlanApproval.set(null);
  port.pendingBudgetExceeded.set(null);
  port.budgetStatus.set(null);
  port.transcript.set([]);
  port.streamingAssistantText.set('');
  port.streamingThinkingText.set('');
  port.streamingToolArgsByCallId.set({});
  port.planSteps.set([]);
  port.toolTrace.set([]);
  port.changeSetFiles.set([]);
  port.checkpoints.set([]);
  port.activeGoal.set('');
  port.runStatus.set('idle');
  port.errorMessage.set(null);
  port.statusMessage.set('Started a new AI Agent session.');
}

export function approvePlanOp(
  port: AiAgentStatePort,
  modifiedSteps?: readonly BackendAgentPlanStep[],
): boolean {
  const pending = port.pendingPlanApproval();
  if (!pending) {
    return false;
  }
  port.pendingPlanApproval.set(null);
  port.planState.set('approved');
  port.agentMode.set('execute');
  port.runStatus.set('running');
  port.statusMessage.set('Plan approved; switching to Execute mode...');
  const sid = port.getActiveSessionId();
  if (port.backend?.respondPlan && sid) {
    void port.backend.respondPlan(sid, 'approve', null, modifiedSteps ?? null);
  }
  return true;
}

export function revisePlanOp(port: AiAgentStatePort, feedback: string): boolean {
  const pending = port.pendingPlanApproval();
  const trimmed = feedback.trim();
  if (!pending || !trimmed) {
    return false;
  }
  port.pendingPlanApproval.set(null);
  port.planState.set('planning');
  port.runStatus.set('planning');
  port.statusMessage.set('Sent revision feedback to agent in Plan Mode...');
  const sid = port.getActiveSessionId();
  if (port.backend?.respondPlan && sid) {
    void port.backend.respondPlan(sid, 'revise', trimmed, null);
  }
  return true;
}

export function rejectPlanOp(port: AiAgentStatePort): boolean {
  const pending = port.pendingPlanApproval();
  if (!pending) {
    return false;
  }
  port.pendingPlanApproval.set(null);
  port.planState.set('rejected');
  port.runStatus.set('cancelled');
  port.statusMessage.set('Plan rejected by user.');
  const sid = port.getActiveSessionId();
  if (port.backend?.respondPlan && sid) {
    void port.backend.respondPlan(sid, 'reject', null, null);
  }
  return true;
}

export function extendBudgetOp(
  port: AiAgentStatePort,
  addTokens = 100_000,
  addCostUsd = 2.0,
  addDurationSecs = 300,
): boolean {
  const pending = port.pendingBudgetExceeded();
  if (!pending) {
    return false;
  }
  port.pendingBudgetExceeded.set(null);
  port.runStatus.set('running');
  port.statusMessage.set(
    `Budget extended (+${addTokens.toLocaleString()} tokens); resuming agent...`,
  );
  const sid = port.getActiveSessionId();
  if (port.backend?.respondBudget && sid) {
    void port.backend.respondBudget(sid, true, addTokens, addCostUsd, addDurationSecs);
  }
  return true;
}

export function abortBudgetOp(port: AiAgentStatePort): boolean {
  const pending = port.pendingBudgetExceeded();
  if (!pending) {
    return false;
  }
  port.pendingBudgetExceeded.set(null);
  port.runStatus.set('cancelled');
  port.statusMessage.set('Agent stopped after reaching budget limit.');
  const sid = port.getActiveSessionId();
  if (port.backend?.respondBudget && sid) {
    void port.backend.respondBudget(sid, false);
  }
  return true;
}

export function selectProviderOp(port: AiAgentStatePort, providerId: string): boolean {
  const target = port.providers().find((p) => p.id === providerId);
  if (!target) {
    return false;
  }
  if (!resolveProviderCapabilities(target).supportsAgentLoop) {
    const msg = `Provider '${target.label}' is a CLI provider and does not support the built-in Agent Loop. Choose an HTTP API provider (Anthropic, OpenAI, Gemini, or Local Ollama), or pick an external ACP agent in the Agent selector above.`;
    port.cliProviderNotice.set(msg);
    port.errorMessage.set(msg);
    port.statusMessage.set(msg);
    return false;
  }
  port.errorMessage.set(null);
  port.activeProviderId.set(target.id);
  port.activeModel.set(target.model);
  const entry = findCatalogModel(target.kind, target.model);
  port.tokenBudget.update((b) => ({
    ...b,
    modelName: target.model,
    maxTokens: entry?.contextWindow ?? b.maxTokens,
  }));
  if (!port.discoveredModelsByProvider()[target.id]) {
    void discoverModelsForProviderOp(port, target.id, false);
  }
  return true;
}

export function setApprovalPolicyOp(
  port: AiAgentStatePort,
  policy: AgentApprovalPolicyInput,
): void {
  const normalized = normalizeApprovalPolicy(policy);
  port.approvalPolicy.set(normalized);
  if (!port.sandboxStatus().available && normalized === 'auto') {
    port.statusMessage.set(
      `OS sandbox unavailable (${port.sandboxStatus().label}): "${formatPolicyLabel(normalized)}" is automatically downgraded to "Ask Before Every Edit & Command".`,
    );
    return;
  }
  if (!port.sandboxStatus().available && normalized === 'allowlist') {
    port.statusMessage.set(
      `OS sandbox unavailable (${port.sandboxStatus().label}): shell commands will still prompt for explicit approval ("ask").`,
    );
    return;
  }
  port.statusMessage.set(`Approval policy updated to "${formatPolicyLabel(normalized)}".`);
}

export function setWorkspaceTrustedOp(port: AiAgentStatePort, trusted: boolean): void {
  port.workspaceTrusted.set(trusted);
  if (!trusted) {
    port.toolTrace.update((list) =>
      list.map((item) =>
        item.status === 'pending' && (item.risk === 'command' || item.risk === 'destructive')
          ? {
              ...item,
              status: 'blocked',
              outputPreview: 'Blocked by Restricted Mode (Workspace Trust disabled).',
            }
          : item,
      ),
    );
    if (port.runStatus() === 'awaitingApproval' || port.runStatus() === 'running') {
      port.runStatus.set('blocked');
    }
    port.statusMessage.set(
      'Restricted Mode active: shell commands and MCP execution are disabled.',
    );
  } else {
    port.statusMessage.set('Workspace trusted: supervised agent commands enabled.');
    if (port.workspaceRoot().trim()) {
      void port.refreshSessions();
    }
  }
}

export function runGoalOfflineOp(port: AiAgentStatePort, trimmed: string): void {
  const checkpoint = port.createCheckpoint(
    `Before Agent Run: ${trimmed.slice(0, 44)}`,
    port.changeSetFiles().length + 1,
    trimmed,
  );
  port.activeGoal.set(trimmed);
  const { steps, traces, addedFile, commandBlocked } = buildOfflineGoalRun({
    trimmed,
    checkpointId: checkpoint.id,
    policy: port.effectiveApprovalPolicy(),
    sandboxAvailable: port.sandboxStatus().available,
    trusted: port.workspaceTrusted(),
    nextId: (prefix) => port.nextId(prefix),
  });

  port.planSteps.set(steps);
  port.toolTrace.set(traces);
  port.changeSetFiles.update((prev) => [addedFile, ...prev]);
  consumeTokensOp(port, 3_250);

  if (commandBlocked) {
    port.runStatus.set('blocked');
    port.statusMessage.set(
      `Checkpoint ${checkpoint.id} saved. Command execution blocked in Restricted Mode.`,
    );
  } else if (traces.some((item) => item.status === 'pending')) {
    port.runStatus.set('awaitingApproval');
    port.statusMessage.set(`Checkpoint ${checkpoint.id} saved. Awaiting tool approval.`);
  } else {
    port.runStatus.set('completed');
    port.statusMessage.set(`Agent run completed cleanly (checkpoint ${checkpoint.id}).`);
  }
}

export function approvePendingToolOp(port: AiAgentStatePort): boolean {
  const pending = port.pendingApproval();
  if (!pending) {
    return false;
  }

  const sid = port.getActiveSessionId();
  if (port.backend && sid) {
    if (
      !port.workspaceTrusted() &&
      (pending.risk === 'command' || pending.risk === 'destructive')
    ) {
      port.runStatus.set('blocked');
      port.statusMessage.set('Cannot approve command tool while Workspace Trust is disabled.');
      return false;
    }
    port.toolTrace.update((list) =>
      list.map((item) => (item.id === pending.id ? { ...item, status: 'approved' } : item)),
    );
    port.runStatus.set('running');
    port.statusMessage.set(`Approved ${pending.toolName}; resuming live agent...`);
    void port.backend.respondApproval(sid, pending.id, true);
    return true;
  }

  if (!port.workspaceTrusted() && (pending.risk === 'command' || pending.risk === 'destructive')) {
    port.toolTrace.update((list) =>
      list.map((item) =>
        item.id === pending.id
          ? {
              ...item,
              status: 'blocked',
              outputPreview: 'Blocked: trust workspace before executing commands.',
            }
          : item,
      ),
    );
    port.runStatus.set('blocked');
    port.statusMessage.set('Cannot approve command tool while Workspace Trust is disabled.');
    return false;
  }

  port.toolTrace.update((list) =>
    list.map((item) =>
      item.id === pending.id
        ? {
            ...item,
            status: 'completed',
            outputPreview:
              item.risk === 'command'
                ? 'Command completed with exit code 0 (412 ms).'
                : 'Edit proposal approved and staged in AI Diff Review.',
          }
        : item,
    ),
  );

  const hasMorePending = port.pendingApproval() !== null;
  port.planSteps.update((steps) =>
    steps.map((step) => {
      if (step.toolName === pending.toolName && step.status !== 'completed') {
        return { ...step, status: 'completed', durationMs: step.durationMs ?? 290 };
      }
      if (hasMorePending && step.status === 'pending') {
        return { ...step, status: 'running' };
      }
      return step;
    }),
  );

  if (hasMorePending) {
    port.runStatus.set('awaitingApproval');
    port.statusMessage.set(`Approved ${pending.toolName}. Next tool awaiting approval.`);
  } else {
    port.runStatus.set('completed');
    port.statusMessage.set(`Approved ${pending.toolName}. Agent run completed.`);
  }
  return true;
}

export function rejectPendingToolOp(port: AiAgentStatePort, reason = 'Rejected by user'): boolean {
  const pending = port.pendingApproval();
  if (!pending) {
    return false;
  }

  const sid = port.getActiveSessionId();
  if (port.backend && sid) {
    port.toolTrace.update((list) =>
      list.map((item) =>
        item.id === pending.id ? { ...item, status: 'rejected', outputPreview: reason } : item,
      ),
    );
    port.runStatus.set('running');
    port.statusMessage.set(`Rejected tool "${pending.toolName}".`);
    void port.backend.respondApproval(sid, pending.id, false);
    return true;
  }

  port.toolTrace.update((list) =>
    list.map((item) =>
      item.id === pending.id ? { ...item, status: 'rejected', outputPreview: reason } : item,
    ),
  );
  port.planSteps.update((steps) =>
    steps.map((step) =>
      step.toolName === pending.toolName || step.status === 'running'
        ? { ...step, status: 'skipped' }
        : step,
    ),
  );
  port.runStatus.set('paused');
  port.statusMessage.set(`Rejected tool "${pending.toolName}". Agent paused.`);
  return true;
}

export function cancelRunOp(port: AiAgentStatePort): void {
  const activeAcp = port.getActiveAcpSessionId();
  const activeSid = port.getActiveSessionId();
  if (port.isAcpAgentSelected() && activeAcp && port.backend?.cancelAcpPrompt) {
    port.pendingAcpPermission.set(null);
    void port.backend.cancelAcpPrompt(activeAcp);
  } else if (port.backend && activeSid) {
    void port.backend.cancelAgent(activeSid);
  }
  port.toolTrace.update((list) =>
    list.map((item) =>
      item.status === 'pending'
        ? { ...item, status: 'rejected', outputPreview: 'Cancelled by user.' }
        : item,
    ),
  );
  port.planSteps.update((steps) =>
    steps.map((step) =>
      step.status === 'running' || step.status === 'pending'
        ? { ...step, status: 'skipped' }
        : step,
    ),
  );
  port.runStatus.set('cancelled');
  port.statusMessage.set('Agent execution cancelled.');
}

export function updateFileStatusOp(
  port: AiAgentStatePort,
  fileId: string,
  status: AiChangeSetStatus,
): void {
  port.changeSetFiles.update((files) =>
    files.map((file) =>
      file.id === fileId
        ? {
            ...file,
            status,
            hunks: file.hunks.map((hunk) => ({
              ...hunk,
              status: status === 'accepted' ? 'accepted' : 'rejected',
            })),
          }
        : file,
    ),
  );
}

export function updateHunkStatusOp(
  port: AiAgentStatePort,
  fileId: string,
  hunkId: string,
  status: 'accepted' | 'rejected',
): void {
  port.changeSetFiles.update((files) =>
    files.map((file) => {
      if (file.id !== fileId) {
        return file;
      }
      const nextHunks = file.hunks.map((hunk) => (hunk.id === hunkId ? { ...hunk, status } : hunk));
      const allAccepted = nextHunks.every((hunk) => hunk.status === 'accepted');
      const allRejected = nextHunks.every((hunk) => hunk.status === 'rejected');
      const nextStatus: AiChangeSetStatus = allAccepted
        ? 'accepted'
        : allRejected
          ? 'rejected'
          : 'edited';
      return { ...file, status: nextStatus, hunks: nextHunks };
    }),
  );
}

export function restoreCheckpointOp(port: AiAgentStatePort, checkpointId: string): boolean {
  const exists = port.checkpoints().some((cp) => cp.id === checkpointId);
  if (!exists) {
    return false;
  }
  if (port.backend) {
    const ws = port.workspaceRoot().trim();
    if (!ws) {
      return false;
    }
    void port.backend
      .restoreCheckpoint(ws, checkpointId)
      .then((count) => {
        port.checkpoints.update((list) =>
          list.map((cp) => (cp.id === checkpointId ? { ...cp, restored: true } : cp)),
        );
        port.statusMessage.set(
          `Restored Local History checkpoint ${checkpointId} (${count} file(s) restored on disk).`,
        );
      })
      .catch((err: unknown) => {
        const msg = err instanceof Error ? err.message : String(err);
        port.errorMessage.set(msg);
      });
    return true;
  }
  port.checkpoints.update((list) =>
    list.map((cp) => (cp.id === checkpointId ? { ...cp, restored: true } : cp)),
  );
  port.changeSetFiles.update((files) =>
    files.map((file) => ({
      ...file,
      status: 'pending',
      hunks: file.hunks.map((hunk) => ({ ...hunk, status: 'pending' })),
    })),
  );
  port.statusMessage.set(
    `Restored Local History checkpoint ${checkpointId}. All file changes reset.`,
  );
  return true;
}

export function runReviewOfflineOp(
  port: AiAgentStatePort,
  activeScope: AiReviewScope,
): readonly AiReviewFindingItem[] {
  const scopedFinding = buildOfflineReviewFinding(activeScope, (p) => port.nextId(p));
  port.reviewFindings.update((prev) => [
    scopedFinding,
    ...prev.filter((item) => item.status !== 'dismissed'),
  ]);
  consumeTokensOp(port, 2_100);
  port.statusMessage.set(`AI Code Review completed on scope "${activeScope}".`);
  return port.reviewFindings();
}

export function applySuggestedFixOp(port: AiAgentStatePort, findingId: string): boolean {
  const finding = port.reviewFindings().find((item) => item.id === findingId);
  if (!finding || finding.status === 'applied') {
    return false;
  }
  port.reviewFindings.update((list) =>
    list.map((item) => (item.id === findingId ? { ...item, status: 'applied' } : item)),
  );
  const fixFile = buildSuggestedFixFile(finding, (p) => port.nextId(p));
  port.changeSetFiles.update((files) => [fixFile, ...files]);
  port.statusMessage.set(`Queued suggested fix for "${finding.title}" in Diff Review.`);
  return true;
}

export function askCodebaseOfflineOp(port: AiAgentStatePort, trimmed: string): CodebaseQaEntry {
  const matches = trimmed.match(SECRET_PATTERN);
  const redactions = matches ? matches.length : 0;
  const sanitizedQuestion = trimmed.replace(SECRET_PATTERN, '[REDACTED_SECRET]');
  const lower = sanitizedQuestion.toLowerCase();

  const citations = retrieveCitationsForQuestion(lower, (p) => port.nextId(p));
  const answer = buildAnswerForQuestion(lower, citations, redactions);

  const entry: CodebaseQaEntry = {
    id: port.nextId('qa'),
    question: sanitizedQuestion,
    answer,
    askedAt: nowTimestamp(),
    retrievalSources: ['FTS5', 'Tree-sitter Symbols', 'Import Graph'],
    citations,
    secretRedactionsCount: redactions,
  };

  port.qaHistory.update((list) => [entry, ...list]);
  consumeTokensOp(port, 1_850, redactions);
  port.statusMessage.set(
    redactions > 0
      ? `Redacted ${redactions} secret pattern(s) before Codebase Q&A retrieval.`
      : `Codebase Q&A returned ${citations.length} verified citation(s).`,
  );
  return entry;
}
