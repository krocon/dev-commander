import { AgentSessionHubEvent } from './agent-sessions.models';
import {
  AcpDiffItem,
  AcpEvent,
  AgentRunStatus,
  AgentToolRisk,
  AgentToolTraceItem,
  BackendAgentEvent,
  BackendAiChangeSet,
  PersistedAgentSession,
} from './ai-agent.models';
import {
  buildAcpDiffEntry,
  mapBackendChangeSetToUi,
  mapBackendStepStatus,
  mapToolRisk,
  nowTimestamp,
} from './ai-agent-fixtures';
import { AiAgentStatePort } from './ai-agent-state.port';

export function ingestBackendChangeSetState(
  port: AiAgentStatePort,
  cs: BackendAiChangeSet,
  workspaceRoot: string,
): void {
  port.setLastBackendChangeSet(cs);
  port.changeSetFiles.set(mapBackendChangeSetToUi(cs, workspaceRoot));
}

export function hydratePersistedSessionState(
  port: AiAgentStatePort,
  session: PersistedAgentSession,
  workspaceRoot: string,
): void {
  port.activePersistedSessionId.set(session.id);
  port.activeGoal.set(session.title);
  port.agentMode.set(session.mode);
  port.planState.set(session.planState);
  port.budgetConfig.set(session.budgetConfig);
  port.budgetStatus.set(session.budgetStatus);
  port.transcript.set(session.transcript);
  port.planSteps.set(
    session.plan.map((s, idx) => ({
      id: s.id,
      index: idx + 1,
      title: s.title,
      detail: s.detail ?? '',
      status: mapBackendStepStatus(s.status),
      toolName: s.tool ?? undefined,
    })),
  );
  port.toolTrace.set(
    session.toolCalls.map((call) => ({
      id: call.id,
      toolName: call.tool,
      summary: call.blockedReason ?? `Executed ${call.tool}`,
      argumentsPreview: JSON.stringify(call.arguments),
      approvalPreview: call.approvalPreview ?? null,
      risk: mapToolRisk(call.tool),
      status: call.blockedReason ? 'blocked' : call.approved ? 'completed' : 'rejected',
      timestamp: new Date(session.updatedAtMs).toTimeString().slice(0, 8),
      outputPreview: call.outputPreview ?? undefined,
      requiresApproval: false,
    })),
  );
  port.checkpoints.set(
    [...session.checkpoints].reverse().map((cp) => ({
      id: cp.id,
      label: cp.label,
      createdAt: new Date(cp.createdAtMs).toTimeString().slice(0, 8),
      filesAffected: cp.files.length,
      goalSummary: session.title,
      restored: false,
      sessionId: cp.sessionId ?? session.id,
      messageId: cp.messageId ?? null,
    })),
  );
  if (session.changeSet) {
    ingestBackendChangeSetState(port, session.changeSet, workspaceRoot);
  } else {
    port.setLastBackendChangeSet(null);
    port.changeSetFiles.set([]);
  }
  port.tokenBudget.update((b) => ({
    ...b,
    usedTokens: session.budgetStatus.usedTokens,
    maxTokens: session.budgetStatus.maxTokens,
  }));
  port.runStatus.set(session.status === 'cancelled' ? 'cancelled' : 'idle');
}

export function applyBackendAgentEvent(
  port: AiAgentStatePort,
  ev: BackendAgentEvent,
  workspaceRoot: string,
): void {
  switch (ev.kind) {
    case 'planUpdated':
      port.runStatus.set('running');
      port.planSteps.set(
        ev.steps.map((s, idx) => ({
          id: s.id,
          index: idx + 1,
          title: s.title,
          detail: s.detail ?? '',
          status: mapBackendStepStatus(s.status),
          toolName: s.tool ?? undefined,
        })),
      );
      break;
    case 'planApprovalRequested':
      port.runStatus.set('awaitingPlanApproval');
      port.planState.set('awaitingApproval');
      port.pendingPlanApproval.set({ summary: ev.summary, steps: ev.steps });
      port.planSteps.set(
        ev.steps.map((s, idx) => ({
          id: s.id,
          index: idx + 1,
          title: s.title,
          detail: s.detail ?? '',
          status: mapBackendStepStatus(s.status),
          toolName: s.tool ?? undefined,
        })),
      );
      port.statusMessage.set('Plan ready for review. Approve to unlock execution tools.');
      break;
    case 'planApproved':
      port.pendingPlanApproval.set(null);
      port.planState.set('approved');
      port.agentMode.set('execute');
      port.runStatus.set('running');
      port.planSteps.set(
        ev.steps.map((s, idx) => ({
          id: s.id,
          index: idx + 1,
          title: s.title,
          detail: s.detail ?? '',
          status: mapBackendStepStatus(s.status),
          toolName: s.tool ?? undefined,
        })),
      );
      break;
    case 'stepStatusChanged':
      port.planSteps.update((steps) =>
        steps.map((s) =>
          s.id === ev.stepId
            ? {
                ...s,
                status: mapBackendStepStatus(ev.status),
                detail: ev.detail ?? s.detail,
              }
            : s,
        ),
      );
      break;
    case 'toolCallArgumentsDelta':
      port.streamingToolArgsByCallId.update((prev) => {
        const existing = prev[ev.callId];
        return {
          ...prev,
          [ev.callId]: {
            toolName: ev.toolName || existing?.toolName || 'tool',
            args: (existing?.args ?? '') + ev.argumentsDelta,
          },
        };
      });
      break;
    case 'toolCallStarted':
      port.streamingToolArgsByCallId.update((prev) => {
        const next = { ...prev };
        delete next[ev.call.id];
        return next;
      });
      port.toolTrace.update((list) => {
        if (list.some((t) => t.id === ev.call.id)) {
          return list;
        }
        return [
          ...list,
          {
            id: ev.call.id,
            toolName: ev.call.tool,
            summary: `Running ${ev.call.tool}...`,
            argumentsPreview: JSON.stringify(ev.call.arguments),
            approvalPreview: ev.call.approvalPreview ?? null,
            risk: mapToolRisk(ev.call.tool),
            status: 'approved',
            timestamp: nowTimestamp(),
            requiresApproval: false,
          },
        ];
      });
      break;
    case 'toolCallRequested':
      port.streamingToolArgsByCallId.update((prev) => {
        const next = { ...prev };
        delete next[ev.call.id];
        return next;
      });
      port.runStatus.set('awaitingApproval');
      port.toolTrace.update((list) => [
        ...list,
        {
          id: ev.call.id,
          toolName: ev.call.tool,
          summary: `Approval requested for ${ev.call.tool}`,
          argumentsPreview: JSON.stringify(ev.call.arguments),
          approvalPreview: ev.call.approvalPreview ?? null,
          risk: mapToolRisk(ev.call.tool),
          status: 'pending',
          timestamp: nowTimestamp(),
          requiresApproval: true,
        },
      ]);
      port.statusMessage.set(`Waiting for user approval on tool "${ev.call.tool}".`);
      break;
    case 'toolCallCompleted':
      port.streamingToolArgsByCallId.update((prev) => {
        const next = { ...prev };
        delete next[ev.call.id];
        return next;
      });
      port.toolTrace.update((list) => {
        const exists = list.some((t) => t.id === ev.call.id);
        const item: AgentToolTraceItem = {
          id: ev.call.id,
          toolName: ev.call.tool,
          summary: `Executed ${ev.call.tool}`,
          argumentsPreview: JSON.stringify(ev.call.arguments),
          approvalPreview: ev.call.approvalPreview ?? null,
          risk: mapToolRisk(ev.call.tool),
          status: 'completed',
          timestamp: nowTimestamp(),
          outputPreview: ev.call.outputPreview ?? undefined,
          requiresApproval: false,
        };
        return exists ? list.map((t) => (t.id === ev.call.id ? item : t)) : [...list, item];
      });
      break;
    case 'toolCallBlocked':
      port.streamingToolArgsByCallId.update((prev) => {
        const next = { ...prev };
        delete next[ev.callId];
        return next;
      });
      port.toolTrace.update((list) => [
        ...list,
        {
          id: ev.callId,
          toolName: ev.tool,
          summary: ev.reason,
          argumentsPreview: '{}',
          risk: mapToolRisk(ev.tool),
          status: 'blocked',
          timestamp: nowTimestamp(),
          outputPreview: ev.reason,
          requiresApproval: false,
        },
      ]);
      break;
    case 'changeSetProposed':
      ingestBackendChangeSetState(port, ev.changeSet, workspaceRoot);
      break;
    case 'memoryProposed':
      port.pendingMemoryProposals.update((list) => [
        ev.proposal,
        ...list.filter((item) => item.id !== ev.proposal.id),
      ]);
      port.aiAssistant?.proposeProjectMemory(ev.proposal);
      break;
    case 'checkpointCreated':
      port.checkpoints.update((list) => [
        {
          id: ev.checkpoint.id,
          label: ev.checkpoint.label,
          createdAt: nowTimestamp(),
          filesAffected: ev.checkpoint.files.length,
          goalSummary: port.activeGoal(),
          restored: false,
          sessionId: ev.checkpoint.sessionId ?? port.activePersistedSessionId(),
          messageId: ev.checkpoint.messageId ?? null,
        },
        ...list.filter((cp) => cp.id !== ev.checkpoint.id),
      ]);
      break;
    case 'thinkingDelta':
      port.streamingThinkingText.update((prev) => prev + ev.text);
      break;
    case 'messageDelta':
      port.streamingAssistantText.update((prev) => prev + ev.text);
      if (port.statusMessage() !== 'Streaming response...') {
        port.statusMessage.set('Streaming response...');
      }
      break;
    case 'budgetUpdated':
      port.budgetStatus.set(ev.status);
      port.tokenBudget.update((b) => ({
        ...b,
        usedTokens: ev.status.usedTokens,
        maxTokens: ev.status.maxTokens,
      }));
      break;
    case 'budgetExceeded':
      port.budgetStatus.set(ev.status);
      port.pendingBudgetExceeded.set({ reason: ev.reason, status: ev.status });
      port.runStatus.set('budgetPaused');
      port.statusMessage.set(`Budget limit reached: ${ev.reason}`);
      break;
    case 'contextCompacted':
      port.statusMessage.set(
        `Context compacted: summarized ${ev.compactedBlocks} older tool output(s) (~${ev.savedTokens} tokens freed).`,
      );
      break;
    case 'subagentStarted':
      port.statusMessage.set(`Subagent started: ${ev.prompt.slice(0, 80)}`);
      break;
    case 'subagentCompleted':
      port.statusMessage.set(`Subagent completed: ${ev.summary.slice(0, 80)}`);
      break;
    case 'sessionPersisted':
      port.activePersistedSessionId.set(ev.sessionId);
      void port.refreshSessions();
      break;
    case 'completed':
      port.runStatus.set('completed');
      port.statusMessage.set(ev.summary);
      break;
    case 'cancelled':
      port.runStatus.set('cancelled');
      port.statusMessage.set(ev.reason);
      break;
    case 'error':
      port.errorMessage.set(ev.message);
      port.statusMessage.set(ev.message);
      break;
  }
}

export function ingestAcpDiffState(
  port: AiAgentStatePort,
  diff: AcpDiffItem,
  workspaceRoot: string,
): void {
  const { absPath, relPath, preAppliedOnDisk, entry, backendPatch } = buildAcpDiffEntry(
    diff,
    workspaceRoot,
  );

  port.changeSetFiles.update((prev) => {
    const idx = prev.findIndex((f) => f.relPath === relPath);
    if (idx >= 0) {
      return prev.map((f, i) => (i === idx ? entry : f));
    }
    return [entry, ...prev];
  });

  if (preAppliedOnDisk) {
    port.diskFilesModified.set([
      {
        filePath: absPath,
        relPath,
        content: diff.newText,
      },
    ]);
  }

  // Keep `lastBackendChangeSet` synchronized with real granular hunks + pre-write metadata
  // so Accept, Reject, Revert All, Partial Hunk Apply, and Checkpoint Restore all work honestly.
  const prevCs = port.getLastBackendChangeSet();
  const existingFiles = prevCs ? prevCs.files.filter((f) => f.filePath !== relPath) : [];
  port.setLastBackendChangeSet({
    id: prevCs?.id ?? `acp-cs-${Date.now()}`,
    title: `ACP Changes (${port.acpSessionInfo()?.agentName ?? 'External Agent'})`,
    description: 'Changes reported by external ACP agent',
    createdAtMs: Date.now(),
    files: [backendPatch, ...existingFiles],
  });
}

export function applyAcpEvent(port: AiAgentStatePort, ev: AcpEvent, workspaceRoot: string): void {
  switch (ev.kind) {
    case 'sessionStateChanged':
      port.acpSessionInfo.update((prev) => (prev ? { ...prev, status: ev.status } : prev));
      if (ev.status === 'crashed') {
        port.runStatus.set('paused');
        port.errorMessage.set(ev.detail ?? 'ACP agent crashed unexpectedly.');
        port.statusMessage.set(ev.detail ?? 'ACP agent crashed. Click Restart to reconnect.');
      } else if (ev.status === 'awaitingPermission') {
        port.runStatus.set('awaitingApproval');
      }
      break;
    case 'messageDelta':
      port.streamingAssistantText.update((prev) => prev + ev.text);
      break;
    case 'thoughtDelta':
      port.streamingThinkingText.update((prev) => prev + ev.text);
      break;
    case 'planUpdated':
      port.planSteps.set(
        ev.steps.map((s, idx) => ({
          id: s.id,
          index: idx + 1,
          title: s.content,
          detail: `Priority: ${s.priority}`,
          status:
            s.status === 'completed'
              ? 'completed'
              : s.status === 'in_progress'
                ? 'running'
                : 'pending',
        })),
      );
      break;
    case 'toolCall':
    case 'toolCallUpdate': {
      const tc = ev.call;
      const risk: AgentToolRisk =
        tc.kind === 'execute'
          ? 'command'
          : tc.kind === 'delete'
            ? 'destructive'
            : tc.kind === 'edit' || tc.kind === 'move'
              ? 'modifiesFiles'
              : 'readOnly';
      const status: AgentToolTraceItem['status'] =
        tc.status === 'completed'
          ? 'completed'
          : tc.status === 'failed'
            ? 'rejected'
            : tc.status === 'in_progress'
              ? 'approved'
              : 'pending';
      const locSummary =
        tc.locations.length > 0
          ? tc.locations.map((l) => (l.line ? `${l.relPath}:${l.line}` : l.relPath)).join(', ')
          : '';
      const item: AgentToolTraceItem = {
        id: tc.toolCallId,
        toolName: tc.name ?? tc.kind,
        summary: locSummary ? `${tc.title} (${locSummary})` : tc.title,
        argumentsPreview: tc.rawInputPreview ?? (locSummary || tc.title),
        risk,
        status,
        timestamp: nowTimestamp(),
        outputPreview: tc.textPreview ?? tc.rawOutputPreview ?? undefined,
        requiresApproval: status === 'pending',
      };
      port.toolTrace.update((list) => {
        const idx = list.findIndex((existing) => existing.id === item.id);
        if (idx >= 0) {
          const existing = list[idx];
          const mergedOutput = item.outputPreview ?? existing.outputPreview;
          return list.map((x, i) => (i === idx ? { ...item, outputPreview: mergedOutput } : x));
        }
        return [...list, item];
      });
      break;
    }
    case 'terminalOutput':
      if (ev.output.trim().length > 0 || ev.exited) {
        port.toolTrace.update((list) => {
          const termTraceId = `term-${ev.terminalId}`;
          const idx = list.findIndex((t) => t.id === termTraceId);
          const suffix = ev.exited ? `\n[exit ${ev.exitCode ?? 0}]` : '';
          if (idx >= 0) {
            const prev = list[idx];
            const nextOut = `${prev.outputPreview ?? ''}${ev.output}${suffix}`.slice(-4000);
            return list.map((t, i) =>
              i === idx
                ? {
                    ...t,
                    status: ev.exited ? 'completed' : 'approved',
                    outputPreview: nextOut,
                  }
                : t,
            );
          }
          return [
            ...list,
            {
              id: termTraceId,
              toolName: 'terminal',
              summary: `ACP Terminal (${ev.terminalId})`,
              argumentsPreview: ev.terminalId,
              risk: 'command',
              status: ev.exited ? 'completed' : 'approved',
              timestamp: nowTimestamp(),
              outputPreview: `${ev.output}${suffix}`.slice(-4000),
              requiresApproval: false,
            },
          ];
        });
      }
      break;
    case 'diffReported':
      ingestAcpDiffState(port, ev.diff, workspaceRoot);
      break;
    case 'fileLocationTouched':
      if (port.followAgent()) {
        port.followLocationEvent.set({
          filePath: ev.path,
          line: ev.line ?? 1,
          column: 1,
          label: ev.relPath,
        });
      }
      break;
    case 'permissionRequested':
      port.pendingAcpPermission.set(ev.request);
      port.runStatus.set('awaitingApproval');
      port.statusMessage.set(`ACP Permission required: ${ev.request.title}`);
      break;
    case 'modesUpdated':
      port.acpSessionInfo.update((prev) =>
        prev
          ? { ...prev, modes: ev.modes, currentModeId: ev.currentModeId ?? prev.currentModeId }
          : prev,
      );
      break;
    case 'configOptionsUpdated':
      port.acpSessionInfo.update((prev) =>
        prev ? { ...prev, configOptions: ev.configOptions } : prev,
      );
      break;
    case 'availableCommandsUpdated':
      port.acpSessionInfo.update((prev) =>
        prev ? { ...prev, availableCommands: ev.commands } : prev,
      );
      break;
    case 'usageUpdated': {
      const u = ev.usage;
      port.tokenBudget.update((b) => ({
        ...b,
        usedTokens: u.usedTokens,
        maxTokens: u.contextWindow > 0 ? u.contextWindow : b.maxTokens,
      }));
      const costKnown = typeof u.costAmount === 'number';
      port.budgetStatus.set({
        usedTokens: u.usedTokens,
        maxTokens: u.contextWindow > 0 ? u.contextWindow : 200_000,
        usedCostUsd: u.costAmount ?? 0,
        maxCostUsd: null,
        costKnown,
        elapsedSecs: 0,
        maxDurationSecs: null,
        turns: Math.max(1, port.getAcpTurnCounter()),
        contextTokensEstimate: u.usedTokens,
        contextWindow: u.contextWindow > 0 ? u.contextWindow : 200_000,
        compactionsCount: 0,
        cacheReadTokens: u.cachedReadTokens ?? 0,
        cacheCreationTokens: 0,
        thinkingTokens: u.thoughtTokens ?? 0,
      });
      break;
    }
    case 'error':
      port.errorMessage.set(ev.message);
      port.statusMessage.set(ev.message);
      break;
    case 'turnCompleted':
    case 'stderrLine':
      break;
  }
}

export function mapManagedStatusToRunStatus(status: string): AgentRunStatus {
  switch (status) {
    case 'running':
      return 'running';
    case 'awaitingApproval':
      return 'awaitingApproval';
    case 'completed':
      return 'completed';
    case 'cancelled':
    case 'interrupted':
      return 'cancelled';
    default:
      return 'idle';
  }
}

export function applyManagedHubEvent(
  port: AiAgentStatePort,
  targetSessionId: string,
  ev: AgentSessionHubEvent,
): void {
  if (port.activeManagedSessionId() !== targetSessionId) {
    return;
  }
  switch (ev.kind) {
    case 'sessionUpdated':
      if (ev.session.id === targetSessionId) {
        port.runStatus.set(mapManagedStatusToRunStatus(ev.session.status));
        if (ev.session.pendingApproval) {
          port.managedFallbackApproval.set(ev.session.pendingApproval);
        } else if (ev.session.status !== 'awaitingApproval') {
          port.managedFallbackApproval.set(null);
        }
      }
      break;
    case 'transcriptAppended':
      if (ev.sessionId === targetSessionId) {
        port.transcript.update((prev) =>
          prev.some((e) => e.id === ev.entry.id) ? prev : [...prev, ev.entry],
        );
        if (ev.entry.kind === 'assistant') {
          port.streamingAssistantText.set('');
        }
      }
      break;
    case 'streamDelta':
      if (ev.sessionId === targetSessionId) {
        if (ev.channel === 'thinking') {
          port.streamingThinkingText.update((t) => t + ev.text);
        } else {
          port.streamingAssistantText.update((t) => t + ev.text);
        }
      }
      break;
    case 'approvalRequested':
      if (ev.sessionId === targetSessionId) {
        port.runStatus.set('awaitingApproval');
        port.managedFallbackApproval.set(ev.approval);
      }
      break;
    case 'sessionDeleted':
      if (ev.sessionId === targetSessionId) {
        port.exitManagedSession();
      }
      break;
    default:
      break;
  }
}
