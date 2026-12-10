import { InjectionToken } from '@angular/core';

export type CollabRole = 'host' | 'readWrite' | 'readOnly' | 'terminal' | 'debugger';

export type CollabConnectionMode = 'localhost' | 'lan' | 'relay';

export type CollabColorToken =
  | '--dc-collab-1'
  | '--dc-collab-2'
  | '--dc-collab-3'
  | '--dc-collab-4'
  | '--dc-collab-5'
  | '--dc-collab-6'
  | '--dc-collab-7'
  | '--dc-collab-8';

export interface CollabNetworkInterface {
  readonly name: string;
  readonly ip: string;
  readonly isLoopback: boolean;
  readonly isIpv6: boolean;
}

export interface CollabParticipant {
  readonly id: string;
  readonly name: string;
  readonly email: string;
  readonly role: CollabRole;
  readonly isLocal: boolean;
  readonly colorToken: CollabColorToken;
  readonly activeFile: string;
  readonly line: number;
  readonly column: number;
  readonly selectionEndLine?: number;
  readonly selectionEndCol?: number;
  readonly canRunTerminal: boolean;
  readonly canControlDebugger: boolean;
  readonly online: boolean;
  readonly fingerprint: string;
}

export interface CollabPendingRequest {
  readonly id: string;
  readonly name: string;
  readonly email: string;
  readonly fingerprint: string;
  readonly requestedAt: string;
  readonly requestedRole: Exclude<CollabRole, 'host'>;
}

export type CollabSharedResourceKind = 'terminal' | 'port' | 'debug';

export type CollabSharedAccess = 'off' | 'readOnly' | 'readWrite';

export interface CollabSharedResource {
  readonly id: string;
  readonly kind: CollabSharedResourceKind;
  readonly label: string;
  readonly detail: string;
  readonly access: CollabSharedAccess;
  readonly shared: boolean;
}

export interface CollabSharedFile {
  readonly relPath: string;
  readonly dirty: boolean;
  readonly openOnHost: boolean;
}

export interface CollabSearchHit {
  readonly filePath: string;
  readonly lineNumber: number;
  readonly column: number;
  readonly lineText: string;
}

export interface CollabSharedTerminal {
  readonly terminalId: string;
  readonly title: string;
  readonly shared: boolean;
  readonly readOnlyByDefault: boolean;
  readonly writableParticipantIds?: readonly string[];
}

export interface CollabAvailableTerminal {
  readonly id: string;
  readonly title: string;
}

export interface CollabAvailableAgentSession {
  readonly id: string;
  readonly title: string;
  readonly engine: string;
  readonly status: string;
}

export function isLoopbackHostname(hostname: string): boolean {
  const normalized = hostname.trim().toLowerCase().replace(/^\[/, '').replace(/\]$/, '');
  if (normalized === 'localhost' || normalized === '::1' || normalized === '0:0:0:0:0:0:0:1') {
    return true;
  }
  return /^127\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)\.(?:25[0-5]|2[0-4]\d|1?\d?\d)$/.test(
    normalized,
  );
}

/**
 * Validates a self-hosted collaboration relay URL.
 * Non-loopback endpoints MUST use `wss://` so relay auth tokens and headers are never sent in
 * plaintext over the network; `ws://` is permitted strictly for loopback development/tests.
 */
export function validateCollabRelayUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }
  if (!trimmed.startsWith('wss://') && !trimmed.startsWith('ws://')) {
    return 'Relay URL must start with wss:// (or ws:// for localhost/loopback development only).';
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return 'Enter a valid WebSocket URL such as wss://relay.example.org:8787.';
  }
  if (!parsed.hostname) {
    return 'Relay URL must include a valid host name.';
  }
  if (parsed.protocol === 'ws:' && !isLoopbackHostname(parsed.hostname)) {
    return 'Unencrypted ws:// relays are only allowed for loopback hosts (localhost / 127.0.0.1 / [::1]). Use wss:// for remote relays.';
  }
  return null;
}

export interface CollabSharedAgentDiffFile {
  readonly path: string;
  readonly status: string;
  readonly unifiedDiff: string;
}

export interface CollabSharedAgentTranscriptItem {
  readonly id: string;
  readonly kind: string;
  readonly text: string;
  readonly timestampMs: number;
}

export interface CollabSharedAgentSession {
  readonly sessionId: string;
  readonly title: string;
  readonly engine: string;
  readonly status: string;
  readonly pendingApprovalsCount: number;
  readonly hostApprovalOnly: boolean;
  readonly transcript: readonly CollabSharedAgentTranscriptItem[];
  readonly diffs: readonly CollabSharedAgentDiffFile[];
  readonly updatedAtMs: number;
}

export interface CollabCodeReference {
  readonly filePath: string;
  readonly lineNumber: number;
}

export interface CollabChatEntry {
  readonly id: string;
  readonly senderId: string;
  readonly senderName: string;
  readonly colorToken: CollabColorToken;
  readonly timestamp: string;
  readonly text: string;
  readonly codeRef: CollabCodeReference | null;
}

export interface CollabOpenLocationEvent {
  readonly filePath: string;
  readonly lineNumber: number;
}

export interface CollabOpenSharedBufferEvent {
  readonly bufferId: string;
  readonly filePath: string;
  readonly lineNumber?: number;
}

export interface CollabFollowChangedEvent {
  readonly participantId: string | null;
  readonly participantName: string | null;
  readonly filePath: string | null;
  readonly lineNumber: number | null;
}

export interface CollabPresenceUpdate {
  readonly participantId: string;
  readonly name: string;
  readonly colorToken: CollabColorToken;
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
  readonly selectionEndLine?: number;
  readonly selectionEndCol?: number;
}

export interface CollabSpotlightEvent {
  readonly triggeredBy: string;
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
}

export interface CollabBackendSnapshot {
  readonly sessionId: string;
  readonly inviteToken: string;
  readonly active: boolean;
  readonly localParticipantId?: string;
  readonly mode?: CollabConnectionMode | null;
  readonly endpointUrl?: string | null;
  readonly inviteLink?: string | null;
  readonly tlsFingerprint?: string | null;
  readonly participants: readonly CollabParticipant[];
  readonly pendingRequests: readonly CollabPendingRequest[];
  readonly chat: readonly CollabChatEntry[];
  readonly sharedFiles?: readonly CollabSharedFile[];
  readonly sharedTerminals?: readonly CollabSharedTerminal[];
  readonly sharedAgents?: readonly CollabSharedAgentSession[];
}

export interface CollabBackendEvent {
  readonly event:
    | 'snapshot'
    | 'presence'
    | 'chat'
    | 'spotlight'
    | 'fileOpened'
    | 'fileClosed'
    | 'fileSaved'
    | 'fileRenamed'
    | 'terminalOutput'
    | 'agentSessionsUpdated'
    | 'error'
    | 'ended';
  readonly snapshot?: CollabBackendSnapshot;
  readonly presence?: CollabPresenceUpdate;
  readonly message?: CollabChatEntry;
  readonly spotlight?: CollabSpotlightEvent;
  readonly filePath?: string;
  readonly oldPath?: string;
  readonly newPath?: string;
  readonly dirty?: boolean;
  readonly savedBy?: string;
  readonly terminalId?: string;
  readonly chunk?: string;
  readonly sessions?: readonly CollabSharedAgentSession[];
  readonly errorText?: string;
  readonly reason?: string;
}

export interface CollabHostStartOptions {
  readonly hostName: string;
  readonly mode: CollabConnectionMode;
  readonly bindInterface?: string | null;
  readonly relayUrl?: string | null;
  readonly relayAuthToken?: string | null;
  readonly enableEphemeralLanTls?: boolean;
  readonly ignorePatterns: readonly string[];
  readonly workspaceRoot?: string | null;
}

export interface CollabHostStartResponse {
  readonly mode: CollabConnectionMode;
  readonly endpointUrl: string;
  readonly roomId: string;
  readonly inviteLink: string;
  readonly tlsFingerprint: string | null;
  readonly snapshot: CollabBackendSnapshot;
  readonly sharedFiles: readonly CollabSharedFile[];
}

export interface CollabGuestJoinOptions {
  readonly inviteLink: string;
  readonly guestName: string;
  readonly fingerprint?: string;
  readonly requestedRole: Exclude<CollabRole, 'host'>;
  readonly relayAuthToken?: string | null;
  readonly workspaceRoot?: string | null;
}

export interface CollabGuestJoinResponse {
  readonly requestId: string;
  readonly roomId: string;
  readonly mode: CollabConnectionMode;
}

export interface CollabOpenedBufferSummary {
  readonly id: string;
  readonly title: string;
  readonly path: string | null;
  readonly readOnly: boolean;
}

export interface CollabBackendApi {
  listNetworkInterfaces(): Promise<readonly CollabNetworkInterface[]>;
  startHost(
    options: CollabHostStartOptions,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<CollabHostStartResponse>;
  stopHost(): Promise<void>;
  getSnapshot(): Promise<CollabBackendSnapshot | null>;
  shareFile(filePath: string, initialText?: string | null): Promise<string>;
  approveGuest(requestId: string, role: Exclude<CollabRole, 'host'>): Promise<CollabParticipant>;
  rejectGuest(requestId: string, reason?: string): Promise<void>;
  setParticipantRole(
    participantId: string,
    role: Exclude<CollabRole, 'host'>,
    canRunTerminal?: boolean,
  ): Promise<CollabParticipant>;
  kickParticipant(participantId: string): Promise<void>;
  sendChat(text: string, codeRef?: string | null): Promise<void>;
  updatePresence(
    filePath: string,
    line: number,
    column: number,
    selectionEndLine?: number,
    selectionEndCol?: number,
  ): Promise<void>;
  spotlightAll(filePath: string, line: number, column: number): Promise<void>;
  updateIgnorePattern(pattern: string, remove: boolean): Promise<void>;
  checkFileAllowed(relPath: string, extraPatterns: readonly string[]): Promise<boolean>;
  joinAsGuest(
    options: CollabGuestJoinOptions,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<CollabGuestJoinResponse>;
  leaveGuest(): Promise<void>;
  openSharedFile(filePath: string): Promise<CollabOpenedBufferSummary>;
  listSharedWorkspaceFiles(): Promise<readonly string[]>;
  searchSharedWorkspace(
    query: string,
    caseSensitive?: boolean,
    regex?: boolean,
    maxResults?: number,
  ): Promise<readonly CollabSearchHit[]>;
  renameSharedFile(oldPath: string, newPath: string): Promise<void>;
  shareTerminal(terminalId: string, title: string, shared: boolean): Promise<void>;
  setTerminalWrite(
    participantId: string,
    canWrite: boolean,
    terminalId?: string | null,
  ): Promise<CollabParticipant>;
  writeSharedTerminal(terminalId: string, data: string): Promise<void>;
  shareAgentSession(
    sessionId: string,
    shared: boolean,
    workspaceRoot?: string | null,
  ): Promise<readonly CollabSharedAgentSession[]>;
  listSharedAgentSessions(): Promise<readonly CollabSharedAgentSession[]>;
}

export const COLLAB_BACKEND_API = new InjectionToken<CollabBackendApi | null>(
  'DC_COLLAB_BACKEND_API',
);
