import { AcpAgentDescriptor, AcpRegistrySettings } from './ai-agent.models';
import { applyAcpEvent } from './ai-agent-events.helper';
import { AiAgentStatePort } from './ai-agent-state.port';

export async function refreshAcpAgentsOp(
  port: AiAgentStatePort,
): Promise<readonly AcpAgentDescriptor[]> {
  if (!port.backend?.listAcpAgents) {
    return port.acpAgents();
  }
  try {
    const ws = port.workspaceRoot().trim() || null;
    const list = await port.backend.listAcpAgents(ws);
    if (Array.isArray(list)) {
      port.acpAgents.set(list);
    }
    return port.acpAgents();
  } catch {
    return port.acpAgents();
  }
}

export async function loadAcpRegistrySettingsOp(
  port: AiAgentStatePort,
): Promise<AcpRegistrySettings> {
  if (!port.backend?.loadAcpRegistrySettings) {
    return port.acpRegistrySettings();
  }
  try {
    const settings = await port.backend.loadAcpRegistrySettings();
    if (settings && typeof settings === 'object' && 'registryUrl' in settings) {
      port.acpRegistrySettings.set(settings);
    }
    return port.acpRegistrySettings();
  } catch {
    return port.acpRegistrySettings();
  }
}

export async function saveAcpRegistrySettingsOp(
  port: AiAgentStatePort,
  settings: AcpRegistrySettings,
): Promise<boolean> {
  if (!port.backend?.saveAcpRegistrySettings) {
    port.acpRegistrySettings.set(settings);
    return true;
  }
  try {
    port.errorMessage.set(null);
    const saved = await port.backend.saveAcpRegistrySettings(settings);
    port.acpRegistrySettings.set(saved);
    await refreshAcpAgentsOp(port);
    port.statusMessage.set('Saved ACP registry settings.');
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    port.statusMessage.set(msg);
    return false;
  }
}

export async function addCustomAcpAgentOp(
  port: AiAgentStatePort,
  name: string,
  command: string,
  args: readonly string[],
  description?: string,
): Promise<boolean> {
  const cleanName = name.trim();
  const cleanCmd = command.trim();
  if (!cleanName || !cleanCmd) {
    return false;
  }
  const prev = port.acpRegistrySettings();
  const next: AcpRegistrySettings = {
    ...prev,
    agentServers: {
      ...prev.agentServers,
      [cleanName]: {
        command: cleanCmd,
        args,
        env: {},
        description: description?.trim() || null,
      },
    },
  };
  return saveAcpRegistrySettingsOp(port, next);
}

export async function removeCustomAcpAgentOp(
  port: AiAgentStatePort,
  name: string,
): Promise<boolean> {
  const prev = port.acpRegistrySettings();
  const updatedServers: Record<string, (typeof prev.agentServers)[string]> = {};
  for (const [k, v] of Object.entries(prev.agentServers)) {
    if (k !== name) {
      updatedServers[k] = v;
    }
  }
  return saveAcpRegistrySettingsOp(port, {
    ...prev,
    agentServers: updatedServers,
  });
}

export async function adoptRemoteAcpAgentOp(
  port: AiAgentStatePort,
  desc: AcpAgentDescriptor,
): Promise<boolean> {
  const ok = await addCustomAcpAgentOp(port, desc.name, desc.command, desc.args, desc.description);
  if (ok) {
    port.statusMessage.set(`Added "${desc.name}" from ACP Registry to your user acp.json.`);
  }
  return ok;
}

export async function fetchAcpPublicRegistryOp(
  port: AiAgentStatePort,
  customUrl?: string | null,
): Promise<readonly AcpAgentDescriptor[]> {
  if (!port.backend?.fetchAcpPublicRegistry) {
    return [];
  }
  try {
    port.errorMessage.set(null);
    const ws = port.workspaceRoot().trim() || null;
    const list = await port.backend.fetchAcpPublicRegistry(customUrl ?? null, ws);
    const safeList = Array.isArray(list) ? list : [];
    port.acpRemoteAgents.set(safeList);
    port.statusMessage.set(`Loaded ${safeList.length} agent(s) from ACP registry.`);
    return safeList;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    port.statusMessage.set(msg);
    return [];
  }
}

export function selectAgentBackendOp(port: AiAgentStatePort, agentId: string): void {
  const trimmed = agentId.trim() || 'builtin';
  if (trimmed === port.selectedAgentBackend()) {
    return;
  }
  const activeAcp = port.getActiveAcpSessionId();
  if (activeAcp && port.backend?.stopAcpSession) {
    port.setActiveAcpSessionId(null);
    void port.backend.stopAcpSession(activeAcp);
  }
  port.acpSessionInfo.set(null);
  port.pendingAcpPermission.set(null);
  port.selectedAgentBackend.set(trimmed);
  port.errorMessage.set(null);
  if (trimmed === 'builtin') {
    port.statusMessage.set('Switched to Built-in Agent Loop.');
  } else {
    const desc = port.allAcpAgents().find((a) => a.id === trimmed);
    port.statusMessage.set(
      desc
        ? desc.available
          ? `Selected external ACP agent: ${desc.name}. Send a prompt to connect.`
          : `${desc.name} is not installed. ${desc.installHint}`
        : `Selected external ACP agent: ${trimmed}.`,
    );
  }
}

export async function respondAcpPermissionOp(
  port: AiAgentStatePort,
  optionId: string | null,
  cancelled = false,
): Promise<boolean> {
  const pending = port.pendingAcpPermission();
  if (!pending || !port.backend?.respondAcpPermission) {
    return false;
  }
  const sid = pending.sessionId;
  const reqId = pending.requestId;
  port.pendingAcpPermission.set(null);
  port.runStatus.set(cancelled ? 'cancelled' : 'running');
  port.statusMessage.set(
    cancelled
      ? `Cancelled ACP permission request for "${pending.title}".`
      : `Sent ACP permission choice "${optionId ?? ''}" to agent...`,
  );
  try {
    return await port.backend.respondAcpPermission(sid, reqId, optionId, cancelled);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    return false;
  }
}

export async function setAcpModeOp(port: AiAgentStatePort, modeId: string): Promise<boolean> {
  const sid = port.getActiveAcpSessionId();
  if (!port.backend?.setAcpMode || !sid) {
    return false;
  }
  try {
    const info = await port.backend.setAcpMode(sid, modeId);
    port.acpSessionInfo.set(info);
    port.statusMessage.set(`Switched ACP mode to "${modeId}".`);
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    return false;
  }
}

export async function setAcpConfigOptionOp(
  port: AiAgentStatePort,
  configId: string,
  value: string,
  isBoolean = false,
): Promise<boolean> {
  const sid = port.getActiveAcpSessionId();
  if (!port.backend?.setAcpConfigOption || !sid) {
    return false;
  }
  try {
    const options = await port.backend.setAcpConfigOption(sid, configId, value, isBoolean);
    port.acpSessionInfo.update((prev) => (prev ? { ...prev, configOptions: options } : prev));
    port.statusMessage.set(`Updated ACP option "${configId}" to "${value}".`);
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    return false;
  }
}

export async function stopAcpSessionOp(port: AiAgentStatePort): Promise<void> {
  const sid = port.getActiveAcpSessionId();
  if (!sid || !port.backend?.stopAcpSession) {
    return;
  }
  port.setActiveAcpSessionId(null);
  port.pendingAcpPermission.set(null);
  await port.backend.stopAcpSession(sid);
  port.acpSessionInfo.set(null);
  port.runStatus.set('idle');
  port.statusMessage.set('Stopped ACP agent session.');
}

export async function restartAcpSessionOp(port: AiAgentStatePort): Promise<boolean> {
  const sid = port.getActiveAcpSessionId();
  if (!sid || !port.backend?.restartAcpSession) {
    return false;
  }
  const ws = port.workspaceRoot().trim();
  try {
    port.errorMessage.set(null);
    port.pendingAcpPermission.set(null);
    port.statusMessage.set('Restarting ACP agent session...');
    const info = await port.backend.restartAcpSession(sid, (ev) => {
      applyAcpEvent(port, ev, ws);
    });
    port.acpSessionInfo.set(info);
    port.runStatus.set('idle');
    port.statusMessage.set(`Restarted ACP agent: ${info.agentName}.`);
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    port.statusMessage.set(msg);
    return false;
  }
}

export async function runAcpGoalOp(port: AiAgentStatePort, goal: string): Promise<void> {
  if (!port.backend?.startAcpSession || !port.backend.sendAcpPrompt) {
    port.errorMessage.set('ACP backend is unavailable in this runtime.');
    return;
  }
  const ws = port.workspaceRoot().trim();
  if (!ws) {
    port.errorMessage.set('Open a project folder before running an ACP agent.');
    port.statusMessage.set('Open a project folder first.');
    return;
  }

  const agentId = port.selectedAgentBackend();
  port.errorMessage.set(null);
  port.activeGoal.set(goal);
  port.streamingAssistantText.set('');
  port.streamingThinkingText.set('');
  port.runStatus.set('running');

  // Append user prompt entry to the unified session transcript
  port.transcript.update((entries) => [
    ...entries,
    {
      id: port.nextId('acp-user'),
      kind: 'user',
      timestampMs: Date.now(),
      text: goal,
    },
  ]);

  try {
    // Ensure ACP session is connected & running
    const currentInfo = port.acpSessionInfo();
    const needsStart =
      !port.getActiveAcpSessionId() ||
      !currentInfo ||
      currentInfo.agentId !== agentId ||
      currentInfo.status === 'crashed' ||
      currentInfo.status === 'exited';

    if (needsStart) {
      const sid = `acp-${Date.now()}-${port.nextSeq()}`;
      port.statusMessage.set(`Connecting to ACP agent (${agentId})...`);
      const info = await port.backend.startAcpSession(
        sid,
        {
          agentId,
          workspaceRoot: ws,
          resumeAcpSessionId: null,
          extraEnv: {},
        },
        (ev) => applyAcpEvent(port, ev, ws),
      );
      port.setActiveAcpSessionId(info.sessionId);
      port.acpSessionInfo.set(info);
      port.tokenBudget.update((b) => ({ ...b, modelName: info.agentName }));
    }

    const sid = port.getActiveAcpSessionId();
    if (!sid) {
      return;
    }
    const attachments = port.acpAttachments();
    port.statusMessage.set('ACP agent is processing prompt...');
    const result = await port.backend.sendAcpPrompt(sid, goal, attachments);
    port.acpAttachments.set([]);
    port.incrementAcpTurnCounter();

    // Flush any remaining streamed thinking/assistant text into transcript
    const thinking = port.streamingThinkingText();
    const assistant = port.streamingAssistantText();
    if (thinking || assistant) {
      port.transcript.update((entries) => {
        const next = [...entries];
        if (thinking) {
          next.push({
            id: port.nextId('acp-think'),
            kind: 'thinking',
            timestampMs: Date.now(),
            text: thinking,
          });
        }
        if (assistant) {
          next.push({
            id: port.nextId('acp-asst'),
            kind: 'assistant',
            timestampMs: Date.now(),
            text: assistant,
          });
        }
        return next;
      });
      port.streamingThinkingText.set('');
      port.streamingAssistantText.set('');
    }

    if (result.stopReason === 'cancelled') {
      port.runStatus.set('cancelled');
      port.statusMessage.set('ACP prompt cancelled.');
    } else {
      port.runStatus.set('completed');
      port.statusMessage.set(`ACP turn completed (${result.stopReason}).`);
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    port.errorMessage.set(msg);
    port.runStatus.set(msg.toLowerCase().includes('restricted') ? 'blocked' : 'paused');
    port.statusMessage.set(msg);
  }
}
