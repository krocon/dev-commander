import { InjectionToken } from '@angular/core';
export type CollabRole = 'host' | 'readWrite' | 'readOnly' | 'terminal' | 'debugger';

export type CollabColorToken =
  | '--dc-collab-1'
  | '--dc-collab-2'
  | '--dc-collab-3'
  | '--dc-collab-4'
  | '--dc-collab-5'
  | '--dc-collab-6'
  | '--dc-collab-7'
  | '--dc-collab-8';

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

export interface CollabFollowChangedEvent {
  readonly participantId: string | null;
  readonly participantName: string | null;
  readonly filePath: string | null;
  readonly lineNumber: number | null;
}

export interface CollabBackendSnapshot {
  readonly sessionId: string;
  readonly inviteToken: string;
  readonly active: boolean;
  readonly participants: readonly CollabParticipant[];
  readonly pendingRequests: readonly CollabPendingRequest[];
  readonly chat: readonly CollabChatEntry[];
}

export interface CollabBackendEvent {
  readonly event: 'snapshot' | 'ops' | 'presence' | 'chat' | 'spotlight' | 'error' | 'ended';
  readonly snapshot?: CollabBackendSnapshot;
  readonly message?: CollabChatEntry;
  readonly errorText?: string;
  readonly reason?: string;
}

export interface CollabBackendApi {
  startHost(
    hostName: string,
    ignorePatterns: readonly string[],
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<{ readonly wsUrl: string; readonly snapshot: CollabBackendSnapshot }>;
  stopHost(): Promise<void>;
  getSnapshot(): Promise<CollabBackendSnapshot | null>;
  shareFile(relPath: string, content: string): Promise<void>;
  approveGuest(requestId: string, role: Exclude<CollabRole, 'host'>): Promise<CollabParticipant>;
  rejectGuest(requestId: string, reason?: string): Promise<void>;
  setParticipantRole(
    participantId: string,
    role: Exclude<CollabRole, 'host'>,
  ): Promise<CollabParticipant>;
  kickParticipant(participantId: string): Promise<void>;
  sendChat(text: string, codeRef?: string | null): Promise<CollabChatEntry>;
  updatePresence(
    filePath: string,
    line: number,
    column: number,
    selectionEndCol?: number,
  ): Promise<void>;
  spotlightAll(filePath: string, line: number, column: number): Promise<void>;
  updateIgnorePattern(pattern: string, remove: boolean): Promise<void>;
  checkFileAllowed(relPath: string, extraPatterns: readonly string[]): Promise<boolean>;
  joinAsGuest(
    wsUrl: string,
    inviteToken: string,
    guestName: string,
    role: Exclude<CollabRole, 'host'>,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<string>;
  leaveGuest(): Promise<void>;
}

export const COLLAB_BACKEND_API = new InjectionToken<CollabBackendApi | null>(
  'DC_COLLAB_BACKEND_API',
);
