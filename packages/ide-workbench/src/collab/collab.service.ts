import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import type { EditorRemotePresence } from '@dev-commander/super-editor';
import {
  CollabChatEntry,
  CollabCodeReference,
  CollabColorToken,
  CollabFollowChangedEvent,
  CollabParticipant,
  CollabPendingRequest,
  CollabRole,
  CollabSharedAccess,
  CollabSharedResource,
} from './collab.models';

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

const COLLAB_COLOR_PALETTE: readonly CollabColorToken[] = [
  '--dc-collab-1',
  '--dc-collab-2',
  '--dc-collab-3',
  '--dc-collab-4',
  '--dc-collab-5',
  '--dc-collab-6',
  '--dc-collab-7',
  '--dc-collab-8',
];

export const DEFAULT_COLLAB_IGNORE_PATTERNS: readonly string[] = [
  '.env*',
  '*.pem',
  '*.key',
  '.git/config',
];

const INITIAL_PARTICIPANTS: readonly CollabParticipant[] = [
  {
    id: 'local-host',
    name: 'You (Host)',
    email: 'host@dev-commander.local',
    role: 'host',
    isLocal: true,
    colorToken: '--dc-collab-1',
    activeFile: 'apps/ide/src/app/app.ts',
    line: 42,
    column: 12,
    canRunTerminal: true,
    canControlDebugger: true,
    online: true,
    fingerprint: 'SHA256:9f4a...c82e',
  },
  {
    id: 'peer-lena',
    name: 'Lena (Loopback Peer)',
    email: 'lena@dev-commander.local',
    role: 'readWrite',
    isLocal: false,
    colorToken: '--dc-collab-2',
    activeFile: 'packages/super-editor/src/super-editor.component.ts',
    line: 18,
    column: 9,
    selectionEndCol: 26,
    canRunTerminal: false,
    canControlDebugger: false,
    online: true,
    fingerprint: 'SHA256:4b1e...7d04',
  },
];

const INITIAL_PENDING_REQUESTS: readonly CollabPendingRequest[] = [
  {
    id: 'req-kai',
    name: 'Kai Weber',
    email: 'kai@team.dev',
    fingerprint: 'SHA256:7c2d...e491',
    requestedAt: 'Just now',
    requestedRole: 'readOnly',
  },
];

const INITIAL_SHARED_RESOURCES: readonly CollabSharedResource[] = [
  {
    id: 'res-term-1',
    kind: 'terminal',
    label: 'Terminal: zsh (dev-commander)',
    detail: 'Shared PTY stream',
    access: 'readOnly',
    shared: true,
  },
  {
    id: 'res-port-1460',
    kind: 'port',
    label: 'Port :1460 (Angular IDE Dev)',
    detail: 'Forwarded via session tunnel',
    access: 'readOnly',
    shared: true,
  },
  {
    id: 'res-debug-1',
    kind: 'debug',
    label: 'Debug Session (DAP Rust/Node)',
    detail: 'Breakpoints, call stack & inline values',
    access: 'off',
    shared: false,
  },
];

const INITIAL_CHAT: readonly CollabChatEntry[] = [
  {
    id: 'chat-1',
    senderId: 'peer-lena',
    senderName: 'Lena (Loopback Peer)',
    colorToken: '--dc-collab-2',
    timestamp: '10:14',
    text: 'Checking the remote caret selection anchor in Super-Editor.',
    codeRef: {
      filePath: 'packages/super-editor/src/super-editor.component.ts',
      lineNumber: 18,
    },
  },
  {
    id: 'chat-2',
    senderId: 'local-host',
    senderName: 'You (Host)',
    colorToken: '--dc-collab-1',
    timestamp: '10:15',
    text: 'Verified .dccollabignore blocks .env* and *.key before sync.',
    codeRef: {
      filePath: 'crates/dc-collab/src/lib.rs',
      lineNumber: 1,
    },
  },
];

const FILE_LINE_RE = /([A-Za-z0-9_.\-/]+\.[A-Za-z0-9]+):(\d+)/;

function matchesGlobPattern(filePath: string, pattern: string): boolean {
  const normPath = filePath.replace(/\\/g, '/').replace(/^\/+/, '');
  const baseName = normPath.slice(normPath.lastIndexOf('/') + 1);
  const trimmed = pattern.trim();
  if (!trimmed) {
    return false;
  }
  const escaped = trimmed
    .replace(/[.+^${}()|[\]\\]/g, '\\$&')
    .replace(/\*\*/g, '.*')
    .replace(/\*/g, '[^/]*');
  const re = new RegExp(`^${escaped}$`, 'i');
  return re.test(normPath) || re.test(baseName);
}

@Injectable({ providedIn: 'root' })
export class CollabService {
  private readonly backend = inject(COLLAB_BACKEND_API, { optional: true });
  private readonly runtime = inject(DesktopRuntimeService);

  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private readonly useDemoData = !this.runtime.isDesktopRuntime() && this.backend === null;

  readonly sessionActive = signal<boolean>(this.useDemoData);
  readonly inviteToken = signal<string | null>(this.useDemoData ? 'dc-live-8k4m-9q2x' : null);
  readonly wsUrl = signal<string | null>(null);
  readonly transportLabel = signal<string>(
    this.useDemoData ? 'TLS/WSS Loopback CRDT' : 'WebSocket CRDT (Disconnected)',
  );
  readonly participants = signal<readonly CollabParticipant[]>(
    this.useDemoData ? INITIAL_PARTICIPANTS : [],
  );
  readonly pendingRequests = signal<readonly CollabPendingRequest[]>(
    this.useDemoData ? INITIAL_PENDING_REQUESTS : [],
  );
  readonly followingParticipantId = signal<string | null>(null);
  readonly followPaused = signal<boolean>(false);
  readonly ignorePatterns = signal<readonly string[]>(DEFAULT_COLLAB_IGNORE_PATTERNS);
  readonly sharedResources = signal<readonly CollabSharedResource[]>(
    this.useDemoData ? INITIAL_SHARED_RESOURCES : [],
  );
  readonly chatMessages = signal<readonly CollabChatEntry[]>(this.useDemoData ? INITIAL_CHAT : []);
  readonly spotlightNotice = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);

  private tokenSeq = 1;
  private chatSeq = INITIAL_CHAT.length + 1;
  private reqSeq = 2;

  readonly inviteUrl = computed<string | null>(() => {
    const token = this.inviteToken();
    const ws = this.wsUrl();
    if (!token) {
      return null;
    }
    return ws ? `${ws}?token=${token}` : `https://live.dev-commander.local/join/${token}`;
  });

  readonly followingParticipant = computed<CollabParticipant | null>(() => {
    const id = this.followingParticipantId();
    if (!id) {
      return null;
    }
    return this.participants().find((p) => p.id === id) ?? null;
  });

  readonly editorRemotePresences = computed<readonly EditorRemotePresence[]>(() => {
    if (!this.sessionActive()) {
      return [];
    }
    return this.participants()
      .filter((p) => !p.isLocal && p.online)
      .map((p) => ({
        participantId: p.id,
        name: p.name,
        colorToken: p.colorToken,
        line: p.line,
        column: p.column,
        selectionEndCol: p.selectionEndCol,
      }));
  });

  readonly activeSharedCount = computed<number>(
    () => this.sharedResources().filter((r) => r.shared).length,
  );

  startSession(hostName = 'You (Host)'): string {
    if (this.backend) {
      this.statusMessage.set('Starting Live Share WebSocket server...');
      void this.backend
        .startHost(hostName, this.ignorePatterns(), (evt) => this.handleLiveEvent(evt))
        .then(({ wsUrl, snapshot }) => {
          this.wsUrl.set(wsUrl);
          this.transportLabel.set(`Live WebSocket CRDT (${wsUrl})`);
          this.applyBackendSnapshot(snapshot);
          this.statusMessage.set(
            `Started Live Share WebSocket host at ${wsUrl} (token: ${snapshot.inviteToken}).`,
          );
        })
        .catch((err) => {
          const msg = err instanceof Error ? err.message : String(err);
          this.statusMessage.set(`Failed to start Live Share host: ${msg}`);
        });
      return this.inviteToken() ?? 'starting...';
    }

    const token = `dc-live-${String(this.tokenSeq++).padStart(2, '0')}k4-9q2x`;
    this.sessionActive.set(true);
    this.inviteToken.set(token);
    if (this.participants().length === 0) {
      this.participants.set(INITIAL_PARTICIPANTS);
    }
    if (this.pendingRequests().length === 0) {
      this.pendingRequests.set(INITIAL_PENDING_REQUESTS);
    }
    this.statusMessage.set(
      `Started encrypted Live Share session (${token}). Guests require explicit host approval.`,
    );
    return token;
  }

  async joinRemoteSession(
    wsUrl: string,
    inviteToken: string,
    guestName: string,
    role: Exclude<CollabRole, 'host'> = 'readWrite',
  ): Promise<string | null> {
    if (!this.backend) {
      return null;
    }
    try {
      const reqId = await this.backend.joinAsGuest(wsUrl, inviteToken, guestName, role, (evt) =>
        this.handleLiveEvent(evt),
      );
      this.wsUrl.set(wsUrl);
      this.inviteToken.set(inviteToken);
      this.transportLabel.set(`Guest WebSocket CRDT (${wsUrl})`);
      this.statusMessage.set(`Join request (${reqId}) sent to host. Waiting for approval...`);
      return reqId;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Failed to join Live Share session: ${msg}`);
      return null;
    }
  }

  endSession(): void {
    if (this.backend) {
      void this.backend.stopHost().catch(() => {});
      void this.backend.leaveGuest().catch(() => {});
      this.wsUrl.set(null);
      this.transportLabel.set('WebSocket CRDT (Disconnected)');
    }
    this.sessionActive.set(false);
    this.inviteToken.set(null);
    this.followingParticipantId.set(null);
    this.followPaused.set(false);
    this.pendingRequests.set([]);
    this.participants.update((list) => list.filter((p) => p.isLocal));
    this.sharedResources.update((list) =>
      list.map((r) => ({ ...r, shared: false, access: 'off' })),
    );
    this.spotlightNotice.set(null);
    this.statusMessage.set('Collaboration session ended. All guest tokens and shares revoked.');
  }

  private handleLiveEvent(evt: CollabBackendEvent): void {
    switch (evt.event) {
      case 'snapshot':
        if (evt.snapshot) {
          this.applyBackendSnapshot(evt.snapshot);
        }
        break;
      case 'chat':
        if (evt.message) {
          const msg = evt.message;
          this.chatMessages.update((prev) =>
            prev.some((c) => c.id === msg.id) ? prev : [...prev, msg],
          );
        }
        break;
      case 'error':
        if (evt.errorText) {
          this.statusMessage.set(`Live Share error: ${evt.errorText}`);
        }
        break;
      case 'ended':
        this.sessionActive.set(false);
        this.inviteToken.set(null);
        this.statusMessage.set(evt.reason ?? 'Live Share session ended.');
        break;
      default:
        break;
    }
  }

  private applyBackendSnapshot(snapshot: CollabBackendSnapshot): void {
    this.sessionActive.set(snapshot.active);
    this.inviteToken.set(snapshot.inviteToken || null);
    this.participants.set(snapshot.participants);
    this.pendingRequests.set(snapshot.pendingRequests);
    this.chatMessages.set(snapshot.chat);
  }

  simulateIncomingGuest(name = 'Sam Rivera'): CollabPendingRequest | null {
    if (this.isDesktopRuntime()) {
      this.statusMessage.set('Guest simulation is disabled in the desktop runtime.');
      return null;
    }
    const id = `req-guest-${this.reqSeq++}`;
    const req: CollabPendingRequest = {
      id,
      name,
      email: `${name.toLowerCase().replace(/\s+/g, '.')}@team.dev`,
      fingerprint: `SHA256:6e9f...a${this.reqSeq}1b`,
      requestedAt: 'Just now',
      requestedRole: 'readWrite',
    };
    this.pendingRequests.update((prev) => [...prev, req]);
    return req;
  }

  readonly activeEditorFilePath = signal<string>('');
  readonly activeEditorLine = signal<number>(1);

  setActiveEditorLocation(filePath: string, lineNumber = 1): void {
    this.activeEditorFilePath.set(filePath.trim());
    this.activeEditorLine.set(Math.max(1, lineNumber));
  }

  approveGuest(requestId: string, role?: Exclude<CollabRole, 'host'>): CollabParticipant | null {
    const req = this.pendingRequests().find((r) => r.id === requestId);
    if (!req) {
      return null;
    }
    const assignedRole = role ?? req.requestedRole;
    const usedTokens = new Set(this.participants().map((p) => p.colorToken));
    const nextToken =
      COLLAB_COLOR_PALETTE.find((tok) => !usedTokens.has(tok)) ??
      COLLAB_COLOR_PALETTE[this.participants().length % COLLAB_COLOR_PALETTE.length];
    const hostActiveFile =
      this.activeEditorFilePath() || this.participants().find((p) => p.isLocal)?.activeFile || '';

    const joined: CollabParticipant = {
      id: `guest-${req.id}`,
      name: req.name,
      email: req.email,
      role: assignedRole,
      isLocal: false,
      colorToken: nextToken,
      activeFile: hostActiveFile,
      line: this.activeEditorLine(),
      column: 1,
      selectionEndCol: 1,
      canRunTerminal: assignedRole === 'terminal',
      canControlDebugger: assignedRole === 'debugger',
      online: true,
      fingerprint: req.fingerprint,
    };

    this.pendingRequests.update((list) => list.filter((r) => r.id !== requestId));
    this.participants.update((list) => [...list, joined]);
    this.statusMessage.set(`Approved ${joined.name} (${assignedRole}) into the session.`);
    if (this.backend) {
      void this.backend.approveGuest(requestId, assignedRole).catch((err) => {
        const msg = err instanceof Error ? err.message : String(err);
        this.statusMessage.set(`Failed to approve guest: ${msg}`);
      });
    }
    return joined;
  }

  rejectGuest(requestId: string): boolean {
    const req = this.pendingRequests().find((r) => r.id === requestId);
    if (!req) {
      return false;
    }
    this.pendingRequests.update((list) => list.filter((r) => r.id !== requestId));
    this.statusMessage.set(`Rejected join request from ${req.name}.`);
    if (this.backend) {
      void this.backend.rejectGuest(requestId).catch(() => {});
    }
    return true;
  }

  setParticipantRole(participantId: string, role: Exclude<CollabRole, 'host'>): void {
    this.participants.update((list) =>
      list.map((p) => {
        if (p.id !== participantId || p.isLocal) {
          return p;
        }
        return {
          ...p,
          role,
          canRunTerminal: role === 'terminal' || role === 'debugger',
          canControlDebugger: role === 'debugger',
        };
      }),
    );
    const updated = this.participants().find((p) => p.id === participantId);
    if (updated) {
      this.statusMessage.set(`Updated ${updated.name} role to ${role}.`);
    }
    if (this.backend) {
      void this.backend.setParticipantRole(participantId, role).catch(() => {});
    }
  }

  kickParticipant(participantId: string): boolean {
    const target = this.participants().find((p) => p.id === participantId && !p.isLocal);
    if (!target) {
      return false;
    }
    this.participants.update((list) => list.filter((p) => p.id !== participantId));
    if (this.followingParticipantId() === participantId) {
      this.followingParticipantId.set(null);
      this.followPaused.set(false);
    }
    this.statusMessage.set(`Removed ${target.name} from the collaboration session.`);
    if (this.backend) {
      void this.backend.kickParticipant(participantId).catch(() => {});
    }
    return true;
  }

  toggleFollow(participantId: string): CollabFollowChangedEvent {
    const current = this.followingParticipantId();
    if (current === participantId) {
      this.followingParticipantId.set(null);
      this.followPaused.set(false);
      this.statusMessage.set('Stopped following participant.');
      return { participantId: null, participantName: null, filePath: null, lineNumber: null };
    }
    const target = this.participants().find((p) => p.id === participantId && !p.isLocal);
    if (!target) {
      return { participantId: null, participantName: null, filePath: null, lineNumber: null };
    }
    this.followingParticipantId.set(target.id);
    this.followPaused.set(false);
    this.statusMessage.set(`Following ${target.name} at ${target.activeFile}:${target.line}.`);
    return {
      participantId: target.id,
      participantName: target.name,
      filePath: target.activeFile,
      lineNumber: target.line,
    };
  }

  pauseFollow(): void {
    if (this.followingParticipantId()) {
      this.followPaused.set(true);
    }
  }

  resumeFollow(): void {
    if (this.followingParticipantId()) {
      this.followPaused.set(false);
    }
  }

  spotlightAll(filePath?: string, lineNumber?: number): void {
    const resolvedFile =
      filePath?.trim() ||
      this.activeEditorFilePath() ||
      this.participants().find((p) => p.isLocal)?.activeFile ||
      '';
    const resolvedLine = lineNumber ?? this.activeEditorLine();
    if (!resolvedFile) {
      this.statusMessage.set('Open a file in the editor before spotlighting participants.');
      return;
    }
    const notice = `Spotlight sent: invited all participants to ${resolvedFile}:${resolvedLine}.`;
    this.spotlightNotice.set(notice);
    this.statusMessage.set(notice);
    if (this.backend) {
      void this.backend.spotlightAll(resolvedFile, resolvedLine, 1).catch(() => {});
    }
    this.sendChatMessage(`Focus all participants here -> ${resolvedFile}:${resolvedLine}`, {
      filePath: resolvedFile,
      lineNumber: resolvedLine,
    });
  }

  toggleSharedResource(resourceId: string, nextAccess?: CollabSharedAccess): void {
    this.sharedResources.update((list) =>
      list.map((r) => {
        if (r.id !== resourceId) {
          return r;
        }
        const resolvedAccess: CollabSharedAccess =
          nextAccess ??
          (r.access === 'off' ? 'readOnly' : r.access === 'readOnly' ? 'readWrite' : 'off');
        return {
          ...r,
          access: resolvedAccess,
          shared: resolvedAccess !== 'off',
        };
      }),
    );
  }

  addIgnorePattern(pattern: string): boolean {
    const clean = pattern.trim();
    if (!clean || this.ignorePatterns().includes(clean)) {
      return false;
    }
    this.ignorePatterns.update((prev) => [...prev, clean]);
    if (this.backend) {
      void this.backend.updateIgnorePattern(clean, false).catch(() => {});
    }
    return true;
  }

  removeIgnorePattern(pattern: string): void {
    this.ignorePatterns.update((prev) => prev.filter((p) => p !== pattern));
    if (this.backend) {
      void this.backend.updateIgnorePattern(pattern, true).catch(() => {});
    }
  }

  isFileExcluded(filePath: string): boolean {
    return this.ignorePatterns().some((pattern) => matchesGlobPattern(filePath, pattern));
  }

  sendChatMessage(text: string, explicitRef?: CollabCodeReference | null): CollabChatEntry | null {
    const clean = text.trim();
    if (!clean) {
      return null;
    }

    let codeRef: CollabCodeReference | null = explicitRef ?? null;
    if (!codeRef) {
      const match = FILE_LINE_RE.exec(clean);
      if (match?.[1] && match[2]) {
        const lineNum = Number.parseInt(match[2], 10);
        if (Number.isFinite(lineNum) && lineNum > 0) {
          codeRef = { filePath: match[1], lineNumber: lineNum };
        }
      }
    }

    const now = new Date();
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    const entry: CollabChatEntry = {
      id: `chat-${this.chatSeq++}`,
      senderId: 'local-host',
      senderName: 'You (Host)',
      colorToken: '--dc-collab-1',
      timestamp: `${hh}:${mm}`,
      text: clean,
      codeRef,
    };
    this.chatMessages.update((prev) => [...prev, entry]);
    if (this.backend) {
      const refStr = codeRef ? `${codeRef.filePath}:${codeRef.lineNumber}` : null;
      void this.backend.sendChat(clean, refStr).catch(() => {});
    }
    return entry;
  }

  updateRemoteCursor(
    participantId: string,
    filePath: string,
    line: number,
    column: number,
    selectionEndCol?: number,
  ): void {
    this.participants.update((list) =>
      list.map((p) =>
        p.id === participantId ? { ...p, activeFile: filePath, line, column, selectionEndCol } : p,
      ),
    );
    if (this.backend && participantId === 'local-host') {
      void this.backend.updatePresence(filePath, line, column, selectionEndCol).catch(() => {});
    }
  }
}
