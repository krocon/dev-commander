import type {
  CollabChatMessage as RustCollabChatMessage,
  CollabLiveEvent as RustCollabLiveEvent,
  CollabParticipant as RustCollabParticipant,
  CollabSessionSnapshot as RustCollabSnapshot,
  RemotePresence as RustCollabPresence,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  CollabBackendApi,
  CollabBackendEvent,
  CollabBackendSnapshot,
  CollabChatEntry,
  CollabColorToken,
  CollabParticipant,
  CollabPendingRequest,
  CollabRole,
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
): CollabParticipant {
  const pres = presences.find((item) => item.participantId === p.id);
  return {
    id: p.id === 'host' ? 'local-host' : p.id,
    name: p.name,
    email: `${p.id}@live.local`,
    role: mapRustCollabRole(p.role),
    isLocal: p.id === 'host',
    colorToken: toColorToken(p.colorToken),
    activeFile: pres?.filePath ?? '',
    line: pres?.line ?? 1,
    column: pres?.column ?? 1,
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
    senderId: msg.senderId === 'host' ? 'local-host' : msg.senderId,
    senderName: msg.senderName,
    colorToken: msg.senderId === 'host' ? '--dc-collab-1' : '--dc-collab-2',
    timestamp: `${String(ts.getHours()).padStart(2, '0')}:${String(ts.getMinutes()).padStart(2, '0')}`,
    text: msg.text,
    codeRef: parsedRef,
  };
}

function mapRustCollabSnapshot(snap: RustCollabSnapshot): CollabBackendSnapshot {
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
    participants: snap.participants.map((p) => mapRustCollabParticipant(p, snap.presences)),
    pendingRequests: pending,
    chat: snap.chat.map(mapRustCollabChat),
  };
}

function mapRustCollabEvent(raw: RustCollabLiveEvent): CollabBackendEvent {
  if (raw.event === 'snapshot' && raw.snapshot) {
    return { event: 'snapshot', snapshot: mapRustCollabSnapshot(raw.snapshot) };
  }
  if (raw.event === 'chat' && raw.message && typeof raw.message === 'object') {
    return { event: 'chat', message: mapRustCollabChat(raw.message) };
  }
  if (raw.event === 'error') {
    return {
      event: 'error',
      errorText: typeof raw.message === 'string' ? raw.message : 'Live Share error',
    };
  }
  if (raw.event === 'ended') {
    return { event: 'ended', reason: raw.reason ?? 'Session ended' };
  }
  return { event: raw.event };
}

export class TauriCollabBackend implements CollabBackendApi {
  async startHost(
    hostName: string,
    ignorePatterns: readonly string[],
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<{ readonly wsUrl: string; readonly snapshot: CollabBackendSnapshot }> {
    const channel = createIpcChannel<RustCollabLiveEvent>((evt) =>
      onEvent(mapRustCollabEvent(evt)),
    );
    const res = await invokeCommand<{
      readonly wsUrl: string;
      readonly snapshot: RustCollabSnapshot;
    }>('collab_host_start', {
      hostName,
      bindAddr: null,
      ignorePatterns: [...ignorePatterns],
      onEvent: channel,
    });
    return {
      wsUrl: res.wsUrl,
      snapshot: mapRustCollabSnapshot(res.snapshot),
    };
  }

  async stopHost(): Promise<void> {
    await invokeCommand<void>('collab_host_stop');
  }

  async getSnapshot(): Promise<CollabBackendSnapshot | null> {
    const snap = await invokeCommand<RustCollabSnapshot | null>('collab_get_snapshot');
    return snap ? mapRustCollabSnapshot(snap) : null;
  }

  async shareFile(relPath: string, content: string): Promise<void> {
    await invokeCommand<void>('collab_share_file', { relPath, content });
  }

  async approveGuest(
    requestId: string,
    role: Exclude<CollabRole, 'host'>,
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_approve_guest', {
      requestId,
      role: mapUiCollabRoleToRust(role),
    });
    return mapRustCollabParticipant(p, []);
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
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_set_participant_role', {
      participantId,
      role: mapUiCollabRoleToRust(role),
    });
    return mapRustCollabParticipant(p, []);
  }

  async kickParticipant(participantId: string): Promise<void> {
    await invokeCommand<RustCollabParticipant>('collab_kick_participant', { participantId });
  }

  async sendChat(text: string, codeRef?: string | null): Promise<CollabChatEntry> {
    const msg = await invokeCommand<RustCollabChatMessage>('collab_send_chat', {
      text,
      codeRef: codeRef ?? null,
    });
    return mapRustCollabChat(msg);
  }

  async updatePresence(
    filePath: string,
    line: number,
    column: number,
    selectionEndCol?: number,
  ): Promise<void> {
    await invokeCommand<void>('collab_update_presence', {
      filePath,
      line,
      column,
      selectionEndLine: null,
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
    wsUrl: string,
    inviteToken: string,
    guestName: string,
    role: Exclude<CollabRole, 'host'>,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<string> {
    const channel = createIpcChannel<RustCollabLiveEvent>((evt) =>
      onEvent(mapRustCollabEvent(evt)),
    );
    return invokeCommand<string>('collab_guest_join', {
      wsUrl,
      inviteToken,
      guestName,
      fingerprint: null,
      requestedRole: mapUiCollabRoleToRust(role),
      onEvent: channel,
    });
  }

  async leaveGuest(): Promise<void> {
    await invokeCommand<void>('collab_guest_leave');
  }

  async sendOps(filePath: string, ops: readonly unknown[]): Promise<void> {
    await invokeCommand<void>('collab_send_ops', { filePath, ops: [...ops] });
  }
}

export function createCollabBackend(): CollabBackendApi | null {
  return isDesktopRuntime() ? new TauriCollabBackend() : null;
}
