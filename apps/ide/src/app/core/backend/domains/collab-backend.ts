import type {
  BufferSummaryDto,
  CollabChatMessage as RustCollabChatMessage,
  CollabGuestJoinResult as RustCollabGuestJoinResult,
  CollabHostStartResult as RustCollabHostStartResult,
  CollabParticipant as RustCollabParticipant,
  CollabSearchHitDto as RustCollabSearchHitDto,
  CollabSessionEvent as RustCollabSessionEvent,
  CollabSessionSnapshot as RustCollabSnapshot,
  CollabSessionStateDto as RustCollabSessionStateDto,
  CollabSharedAgentSession as RustCollabSharedAgentSession,
  NetworkInterfaceInfo as RustNetworkInterfaceInfo,
  RemotePresence as RustCollabPresence,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  CollabBackendApi,
  CollabBackendEvent,
  CollabBackendSnapshot,
  CollabChatEntry,
  CollabColorToken,
  CollabGuestJoinOptions,
  CollabGuestJoinResponse,
  CollabHostStartOptions,
  CollabHostStartResponse,
  CollabNetworkInterface,
  CollabOpenedBufferSummary,
  CollabParticipant,
  CollabPendingRequest,
  CollabRole,
  CollabSearchHit,
  CollabSharedAgentSession,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

function mapRustCollabRole(role: 'host' | 'readWrite' | 'readOnly'): CollabRole {
  return role;
}

function mapUiCollabRoleToRust(role: Exclude<CollabRole, 'host'>): 'readWrite' | 'readOnly' {
  return role === 'readOnly' ? 'readOnly' : 'readWrite';
}

function toColorToken(raw: string): CollabColorToken {
  const valid: readonly CollabColorToken[] = [
    '--dc-collab-1',
    '--dc-collab-2',
    '--dc-collab-3',
    '--dc-collab-4',
    '--dc-collab-5',
    '--dc-collab-6',
    '--dc-collab-7',
    '--dc-collab-8',
  ];
  return valid.find((t) => t === raw) ?? '--dc-collab-1';
}

function mapRustCollabParticipant(
  p: RustCollabParticipant,
  presences: readonly RustCollabPresence[],
  localParticipantId: string,
): CollabParticipant {
  const pres = presences.find((item) => item.participantId === p.id);
  return {
    id: p.id,
    name: p.name,
    email: `${p.id}@live.local`,
    role: mapRustCollabRole(p.role),
    isLocal: p.id === localParticipantId,
    colorToken: toColorToken(p.colorToken),
    activeFile: pres?.filePath ?? '',
    line: pres?.line ?? 1,
    column: pres?.column ?? 1,
    selectionEndLine: pres?.selectionEndLine ?? undefined,
    selectionEndCol: pres?.selectionEndCol ?? undefined,
    canRunTerminal: p.permissions.canRunTerminal,
    canControlDebugger: p.permissions.canControlDebugger,
    online: true,
    fingerprint: p.fingerprint,
  };
}

export function parseCollabCodeRef(
  raw: string | null | undefined,
): { readonly filePath: string; readonly lineNumber: number } | null {
  const trimmed = raw?.trim();
  if (!trimmed) {
    return null;
  }
  const lastColon = trimmed.lastIndexOf(':');
  if (lastColon <= 0 || lastColon === trimmed.length - 1) {
    return null;
  }
  const filePath = trimmed.slice(0, lastColon);
  const lineStr = trimmed.slice(lastColon + 1);
  if (!/^\d+$/.test(lineStr)) {
    return null;
  }
  const lineNumber = Number.parseInt(lineStr, 10);
  if (!filePath || !Number.isFinite(lineNumber) || lineNumber < 1) {
    return null;
  }
  return { filePath, lineNumber };
}

function mapRustCollabChat(msg: RustCollabChatMessage): CollabChatEntry {
  const parsedRef = parseCollabCodeRef(msg.codeRef);
  const ts = msg.timestampMs > 0 ? new Date(msg.timestampMs) : new Date();
  return {
    id: msg.id,
    senderId: msg.senderId,
    senderName: msg.senderName,
    colorToken: msg.senderId === 'host' ? '--dc-collab-1' : '--dc-collab-2',
    timestamp: `${String(ts.getHours()).padStart(2, '0')}:${String(ts.getMinutes()).padStart(2, '0')}`,
    text: msg.text,
    codeRef: parsedRef,
  };
}

function mapRustCollabSnapshot(
  snap: RustCollabSnapshot,
  localParticipantId: string,
  extra?: Partial<CollabBackendSnapshot>,
): CollabBackendSnapshot {
  const pending: CollabPendingRequest[] = snap.pendingRequests.map((r) => ({
    id: r.requestId,
    name: r.guestName,
    email: `${r.guestName.toLowerCase().replace(/\s+/g, '.')}@live.local`,
    fingerprint: r.fingerprint,
    requestedAt: 'Just now',
    requestedRole: r.requestedRole === 'readOnly' ? 'readOnly' : 'readWrite',
  }));
  return {
    sessionId: snap.sessionId,
    inviteToken: snap.inviteToken,
    active: snap.active,
    localParticipantId,
    participants: snap.participants.map((p) =>
      mapRustCollabParticipant(p, snap.presences, localParticipantId),
    ),
    pendingRequests: pending,
    chat: snap.chat.map(mapRustCollabChat),
    ...extra,
  };
}

function mapRustCollabSessionEvent(raw: RustCollabSessionEvent): CollabBackendEvent {
  switch (raw.event) {
    case 'snapshot':
      return {
        event: 'snapshot',
        snapshot: mapRustCollabSnapshot(raw.snapshot, raw.localParticipantId, {
          sharedFiles: raw.sharedFiles,
          sharedTerminals: raw.sharedTerminals,
          sharedAgents: raw.sharedAgents,
        }),
      };
    case 'presence':
      return {
        event: 'presence',
        presence: {
          participantId: raw.presence.participantId,
          name: raw.presence.name,
          colorToken: toColorToken(raw.presence.colorToken),
          filePath: raw.presence.filePath,
          line: raw.presence.line,
          column: raw.presence.column,
          selectionEndLine: raw.presence.selectionEndLine ?? undefined,
          selectionEndCol: raw.presence.selectionEndCol ?? undefined,
        },
      };
    case 'chat':
      return { event: 'chat', message: mapRustCollabChat(raw.message) };
    case 'spotlight':
      return {
        event: 'spotlight',
        spotlight: {
          triggeredBy: raw.target.initiatorId,
          filePath: raw.target.filePath,
          line: raw.target.line,
          column: raw.target.column,
        },
      };
    case 'fileOpened':
      return { event: 'fileOpened', filePath: raw.filePath, dirty: raw.dirty };
    case 'fileClosed':
      return { event: 'fileClosed', filePath: raw.filePath };
    case 'fileSaved':
      return { event: 'fileSaved', filePath: raw.filePath, savedBy: raw.savedBy };
    case 'fileRenamed':
      return { event: 'fileRenamed', oldPath: raw.oldPath, newPath: raw.newPath };
    case 'terminalOutput':
      return { event: 'terminalOutput', terminalId: raw.terminalId, chunk: raw.chunk };
    case 'agentSessionsUpdated':
      return { event: 'agentSessionsUpdated', sessions: raw.sessions };
    case 'error':
      return { event: 'error', errorText: raw.message };
    case 'ended':
      return { event: 'ended', reason: raw.reason };
  }
}

export class TauriCollabBackend implements CollabBackendApi {
  async listNetworkInterfaces(): Promise<readonly CollabNetworkInterface[]> {
    return invokeCommand<RustNetworkInterfaceInfo[]>('collab_list_network_interfaces');
  }

  async startHost(
    options: CollabHostStartOptions,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<CollabHostStartResponse> {
    const channel = createIpcChannel<RustCollabSessionEvent>((evt) =>
      onEvent(mapRustCollabSessionEvent(evt)),
    );
    const res = await invokeCommand<RustCollabHostStartResult>('collab_host_start', {
      request: {
        hostName: options.hostName,
        mode: options.mode,
        bindInterface: options.bindInterface ?? null,
        relayUrl: options.relayUrl ?? null,
        relayAuthToken: options.relayAuthToken ?? null,
        tlsCertPath: null,
        tlsKeyPath: null,
        tlsCaCertPath: null,
        pinnedRelayCertSha256: null,
        enableEphemeralLanTls: options.enableEphemeralLanTls ?? true,
        ignorePatterns: [...options.ignorePatterns],
        workspaceRoot: options.workspaceRoot ?? null,
      },
      onEvent: channel,
    });
    return {
      mode: res.mode,
      endpointUrl: res.endpointUrl,
      roomId: res.roomId,
      inviteLink: res.inviteLink,
      tlsFingerprint: res.tlsFingerprint ?? null,
      snapshot: mapRustCollabSnapshot(res.snapshot, 'host', {
        mode: res.mode,
        endpointUrl: res.endpointUrl,
        inviteLink: res.inviteLink,
        tlsFingerprint: res.tlsFingerprint ?? null,
        sharedFiles: res.sharedFiles,
      }),
      sharedFiles: res.sharedFiles,
    };
  }

  async stopHost(): Promise<void> {
    await invokeCommand<void>('collab_host_stop');
  }

  async getSnapshot(): Promise<CollabBackendSnapshot | null> {
    const state = await invokeCommand<RustCollabSessionStateDto | null>('collab_get_snapshot');
    if (!state) {
      return null;
    }
    return mapRustCollabSnapshot(state.snapshot, state.localParticipantId, {
      mode: state.mode ?? null,
      endpointUrl: state.endpointUrl ?? null,
      inviteLink: state.inviteLink ?? null,
      tlsFingerprint: state.tlsFingerprint ?? null,
      sharedFiles: state.sharedFiles,
      sharedTerminals: state.sharedTerminals,
      sharedAgents: state.sharedAgents,
    });
  }

  async shareFile(filePath: string, initialText?: string | null): Promise<string> {
    return invokeCommand<string>('collab_share_file', {
      filePath,
      initialText: initialText ?? null,
    });
  }

  async approveGuest(
    requestId: string,
    role: Exclude<CollabRole, 'host'>,
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_approve_guest', {
      requestId,
      role: mapUiCollabRoleToRust(role),
    });
    return mapRustCollabParticipant(p, [], 'host');
  }

  async rejectGuest(requestId: string, reason?: string): Promise<void> {
    await invokeCommand<void>('collab_reject_guest', {
      requestId,
      reason: reason ?? null,
    });
  }

  async setParticipantRole(
    participantId: string,
    role: Exclude<CollabRole, 'host'>,
    canRunTerminal?: boolean,
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_set_participant_role', {
      participantId,
      role: mapUiCollabRoleToRust(role),
      canRunTerminal: canRunTerminal ?? null,
    });
    return mapRustCollabParticipant(p, [], 'host');
  }

  async kickParticipant(participantId: string): Promise<void> {
    await invokeCommand<RustCollabParticipant>('collab_kick_participant', { participantId });
  }

  async sendChat(text: string, codeRef?: string | null): Promise<void> {
    await invokeCommand<void>('collab_send_chat', {
      text,
      codeRef: codeRef ?? null,
    });
  }

  async updatePresence(
    filePath: string,
    line: number,
    column: number,
    selectionEndLine?: number,
    selectionEndCol?: number,
  ): Promise<void> {
    await invokeCommand<void>('collab_update_presence', {
      filePath,
      line,
      column,
      selectionEndLine: selectionEndLine ?? null,
      selectionEndCol: selectionEndCol ?? null,
    });
  }

  async spotlightAll(filePath: string, line: number, column: number): Promise<void> {
    await invokeCommand<unknown>('collab_spotlight_all', { filePath, line, column });
  }

  async updateIgnorePattern(pattern: string, remove: boolean): Promise<void> {
    await invokeCommand<void>('collab_update_ignore_pattern', { pattern, remove });
  }

  async checkFileAllowed(relPath: string, extraPatterns: readonly string[]): Promise<boolean> {
    return invokeCommand<boolean>('collab_check_file_allowed', {
      relPath,
      extraPatterns: [...extraPatterns],
    });
  }

  async joinAsGuest(
    options: CollabGuestJoinOptions,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<CollabGuestJoinResponse> {
    const channel = createIpcChannel<RustCollabSessionEvent>((evt) =>
      onEvent(mapRustCollabSessionEvent(evt)),
    );
    const res = await invokeCommand<RustCollabGuestJoinResult>('collab_guest_join', {
      request: {
        inviteLink: options.inviteLink,
        guestName: options.guestName,
        fingerprint:
          options.fingerprint ?? `fp-${options.guestName.trim().toLowerCase() || 'guest'}`,
        requestedRole: mapUiCollabRoleToRust(options.requestedRole),
        relayAuthToken: options.relayAuthToken ?? null,
        tlsCaCertPath: null,
        workspaceRoot: options.workspaceRoot ?? null,
      },
      onEvent: channel,
    });
    return {
      requestId: res.requestId,
      roomId: res.roomId,
      mode: res.mode,
    };
  }

  async leaveGuest(): Promise<void> {
    await invokeCommand<void>('collab_guest_leave');
  }

  async openSharedFile(filePath: string): Promise<CollabOpenedBufferSummary> {
    const dto = await invokeCommand<BufferSummaryDto>('collab_open_shared_file', { filePath });
    return {
      id: dto.id,
      title: dto.title,
      path: dto.path ?? null,
      readOnly: Boolean(dto.readOnly),
    };
  }

  async listSharedWorkspaceFiles(): Promise<readonly string[]> {
    return invokeCommand<string[]>('collab_list_shared_workspace_files');
  }

  async searchSharedWorkspace(
    query: string,
    caseSensitive = false,
    regex = false,
    maxResults = 100,
  ): Promise<readonly CollabSearchHit[]> {
    return invokeCommand<RustCollabSearchHitDto[]>('collab_search_shared_workspace', {
      query,
      caseSensitive,
      regex,
      maxResults,
    });
  }

  async renameSharedFile(oldPath: string, newPath: string): Promise<void> {
    await invokeCommand<void>('collab_rename_shared_file', { oldPath, newPath });
  }

  async shareTerminal(terminalId: string, title: string, shared: boolean): Promise<void> {
    await invokeCommand<void>('collab_share_terminal', { terminalId, title, shared });
  }

  async setTerminalWrite(
    participantId: string,
    canWrite: boolean,
    terminalId?: string | null,
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_set_terminal_write', {
      participantId,
      canWrite,
      terminalId: terminalId ?? null,
    });
    return mapRustCollabParticipant(p, [], 'host');
  }

  async writeSharedTerminal(terminalId: string, data: string): Promise<void> {
    await invokeCommand<void>('collab_terminal_write', { terminalId, data });
  }

  async shareAgentSession(
    sessionId: string,
    shared: boolean,
    workspaceRoot?: string | null,
  ): Promise<readonly CollabSharedAgentSession[]> {
    return invokeCommand<RustCollabSharedAgentSession[]>('collab_share_agent_session', {
      sessionId,
      shared,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async listSharedAgentSessions(): Promise<readonly CollabSharedAgentSession[]> {
    return invokeCommand<RustCollabSharedAgentSession[]>('collab_list_shared_agent_sessions');
  }
}

export function createCollabBackend(): CollabBackendApi | null {
  return isDesktopRuntime() ? new TauriCollabBackend() : null;
}
