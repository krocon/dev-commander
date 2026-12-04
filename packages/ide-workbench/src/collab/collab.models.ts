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
