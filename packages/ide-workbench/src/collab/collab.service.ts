import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import type { EditorRemotePresence } from '@dev-commander/super-editor';
import { SettingsStoreService } from '../settings/settings-store.service';
import {
  COLLAB_BACKEND_API,
  CollabBackendEvent,
  CollabBackendSnapshot,
  CollabChatEntry,
  CollabCodeReference,
  CollabColorToken,
  CollabConnectionMode,
  CollabFollowChangedEvent,
  CollabNetworkInterface,
  CollabOpenedBufferSummary,
  CollabParticipant,
  CollabPendingRequest,
  CollabRole,
  CollabSearchHit,
  CollabSharedAccess,
  CollabSharedAgentSession,
  CollabSharedFile,
  CollabSharedResource,
  CollabSharedTerminal,
} from './collab.models';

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
    detail: 'Shared PTY stream (Read-Only by default)',
    access: 'readOnly',
    shared: true,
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
];

const FILE_LINE_RE = /([A-Za-z0-9_.\-/]+\.[A-Za-z0-9]+):(\d+)/;

function normalizePathSlashes(path: string): string {
  return path.replace(/\\/g, '/').replace(/^\/+/, '').trim();
}

function pathsReferToSameFile(activePath: string, peerRelPath: string): boolean {
  const peer = normalizePathSlashes(peerRelPath);
  if (!peer) {
    return false;
  }
  const active = normalizePathSlashes(activePath);
  if (!active) {
    return true;
  }
  return active === peer || active.endsWith(`/${peer}`) || peer.endsWith(`/${active}`);
}

function matchesGlobPattern(filePath: string, pattern: string): boolean {
  const normPath = normalizePathSlashes(filePath);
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

export interface CollabFollowNavigationRequest {
  readonly seq: number;
  readonly filePath: string;
  readonly lineNumber: number;
  readonly column: number;
  readonly reason: 'follow' | 'spotlight';
}

@Injectable({ providedIn: 'root' })
export class CollabService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('collab', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly backend = inject(COLLAB_BACKEND_API, { optional: true });
  private readonly runtime = inject(DesktopRuntimeService);
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });

  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private readonly useDemoData = !this.runtime.isDesktopRuntime() && this.backend === null;

  readonly sessionActive = signal<boolean>(this.useDemoData);
  readonly localParticipantId = signal<string>('host');
  readonly connectionMode = signal<CollabConnectionMode>('localhost');
  readonly selectedInterfaceIp = signal<string>('');
  readonly availableInterfaces = signal<readonly CollabNetworkInterface[]>([]);
  readonly inviteToken = signal<string | null>(this.useDemoData ? 'dc-live-8k4m-9q2x' : null);
  readonly inviteLink = signal<string | null>(null);
  readonly wsUrl = signal<string | null>(null);
  readonly tlsFingerprint = signal<string | null>(null);
  readonly transportLabel = signal<string>(
    this.useDemoData ? 'E2EE Loopback CRDT (Web Preview)' : 'E2EE CRDT (Disconnected)',
  );
  readonly participants = signal<readonly CollabParticipant[]>(
    this.useDemoData ? INITIAL_PARTICIPANTS : [],
  );
  readonly pendingRequests = signal<readonly CollabPendingRequest[]>(
    this.useDemoData ? INITIAL_PENDING_REQUESTS : [],
  );
  readonly sharedFiles = signal<readonly CollabSharedFile[]>([]);
  readonly sharedTerminals = signal<readonly CollabSharedTerminal[]>([]);
  readonly terminalOutputs = signal<Readonly<Record<string, string>>>({});
  readonly sharedAgents = signal<readonly CollabSharedAgentSession[]>([]);
  readonly followingParticipantId = signal<string | null>(null);
  readonly followPaused = signal<boolean>(false);
  readonly pendingFollowNavigation = signal<CollabFollowNavigationRequest | null>(null);
  readonly ignorePatterns = signal<readonly string[]>(DEFAULT_COLLAB_IGNORE_PATTERNS);
  readonly sharedResources = signal<readonly CollabSharedResource[]>(
    this.useDemoData ? INITIAL_SHARED_RESOURCES : [],
  );
  readonly chatMessages = signal<readonly CollabChatEntry[]>(this.useDemoData ? INITIAL_CHAT : []);
  readonly spotlightNotice = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);
  readonly activeEditorFilePath = signal<string>('');
  readonly activeEditorLine = signal<number>(1);

  private tokenSeq = 1;
  private chatSeq = INITIAL_CHAT.length + 1;
  private reqSeq = 2;
  private navSeq = 0;

  readonly isHost = computed<boolean>(
    () => this.sessionActive() && this.localParticipantId() === 'host',
  );

  readonly isGuest = computed<boolean>(
    () => this.sessionActive() && this.localParticipantId() !== 'host',
  );

  readonly localParticipant = computed<CollabParticipant | null>(
    () => this.participants().find((p) => p.isLocal) ?? null,
  );

  readonly configuredRelayUrl = computed<string>(() =>
    (this.settingsStore?.committed().languagesAndTools.collabRelayUrl ?? '').trim(),
  );

  readonly inviteUrl = computed<string | null>(() => {
    const link = this.inviteLink();
    if (link) {
      return link;
    }
    const token = this.inviteToken();
    const ws = this.wsUrl();
    if (!token) {
      return null;
    }
    return ws ? `${ws}#t=${token}` : `dc-collab://join?mode=direct&room=preview#t=${token}`;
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
    const activePath = this.activeEditorFilePath();
    return this.participants()
      .filter((p) => !p.isLocal && p.online && pathsReferToSameFile(activePath, p.activeFile))
      .map((p) => ({
        participantId: p.id,
        name: p.name,
        colorToken: `var(${p.colorToken})`,
        line: p.line,
        column: p.column,
        selectionEndLine: p.selectionEndLine,
        selectionEndCol: p.selectionEndCol,
      }));
  });

  readonly activeSharedCount = computed<number>(
    () =>
      this.sharedResources().filter((r) => r.shared).length +
      this.sharedTerminals().filter((t) => t.shared).length +
      this.sharedAgents().length,
  );

  async loadNetworkInterfaces(): Promise<readonly CollabNetworkInterface[]> {
    if (!this.backend) {
      return [];
    }
    try {
      const list = await this.backend.listNetworkInterfaces();
      this.availableInterfaces.set(list);
      if (!this.selectedInterfaceIp() && list.length > 0) {
        const preferred = list.find((i) => !i.isLoopback && !i.isIpv6) ?? list[0];
        this.selectedInterfaceIp.set(preferred.ip);
      }
      return list;
    } catch {
      return [];
    }
  }

  startSession(
    hostName = 'You (Host)',
    options?: {
      readonly mode?: CollabConnectionMode;
      readonly bindInterface?: string | null;
      readonly relayUrl?: string | null;
      readonly relayAuthToken?: string | null;
      readonly workspaceRoot?: string | null;
    },
  ): string {
    const mode = options?.mode ?? this.connectionMode();
    if (this.backend) {
      const resolvedRelayUrl =
        mode === 'relay' ? (options?.relayUrl ?? this.configuredRelayUrl()) : null;
      if (mode === 'relay' && !resolvedRelayUrl) {
        this.statusMessage.set(
          'No Relay URL configured. Dev Commander has no public default relay — configure your self-hosted dc-collab-relay URL in Settings > Tools.',
        );
        return '';
      }
      const resolvedInterface =
        mode === 'lan' ? (options?.bindInterface ?? this.selectedInterfaceIp()) : null;
      this.statusMessage.set(`Starting encrypted Live Share host (${mode})...`);
      void this.backend
        .startHost(
          {
            hostName,
            mode,
            bindInterface: resolvedInterface,
            relayUrl: resolvedRelayUrl,
            relayAuthToken: options?.relayAuthToken ?? null,
            enableEphemeralLanTls: mode === 'lan',
            ignorePatterns: this.ignorePatterns(),
            workspaceRoot: options?.workspaceRoot ?? null,
          },
          (evt) => this.handleLiveEvent(evt),
        )
        .then((res) => {
          this.connectionMode.set(res.mode);
          this.wsUrl.set(res.endpointUrl);
          this.inviteLink.set(res.inviteLink);
          this.tlsFingerprint.set(res.tlsFingerprint);
          this.localParticipantId.set('host');
          const modeTag =
            res.mode === 'relay'
              ? 'E2EE Self-Hosted Relay'
              : res.mode === 'lan'
                ? 'E2EE LAN TLS'
                : 'E2EE Localhost';
          this.transportLabel.set(`${modeTag} (${res.endpointUrl})`);
          this.applyBackendSnapshot(res.snapshot);
          this.sharedFiles.set(res.sharedFiles);
          this.statusMessage.set(
            `Started encrypted Live Share host (${modeTag}). Copy the invite link to invite peers.`,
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
    this.localParticipantId.set('local-host');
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

  async joinWithInviteLink(
    inviteLink: string,
    guestName: string,
    requestedRole: Exclude<CollabRole, 'host'> = 'readWrite',
    relayAuthToken?: string | null,
    workspaceRoot?: string | null,
  ): Promise<string | null> {
    if (!this.backend) {
      return null;
    }
    const trimmedLink = inviteLink.trim();
    if (!trimmedLink) {
      this.statusMessage.set('Paste a dc-collab:// invite link from the host first.');
      return null;
    }
    try {
      const res = await this.backend.joinAsGuest(
        {
          inviteLink: trimmedLink,
          guestName: guestName.trim() || 'Guest',
          requestedRole,
          relayAuthToken: relayAuthToken?.trim() || null,
          workspaceRoot: workspaceRoot ?? null,
        },
        (evt) => this.handleLiveEvent(evt),
      );
      this.connectionMode.set(res.mode);
      this.inviteLink.set(null);
      this.transportLabel.set(`E2EE Guest (${res.mode})`);
      this.statusMessage.set(`Join request (${res.requestId}) sent. Waiting for host approval...`);
      return res.requestId;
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
      this.inviteLink.set(null);
      this.tlsFingerprint.set(null);
      this.transportLabel.set('E2EE CRDT (Disconnected)');
    }
    this.sessionActive.set(false);
    this.inviteToken.set(null);
    this.followingParticipantId.set(null);
    this.followPaused.set(false);
    this.pendingFollowNavigation.set(null);
    this.pendingRequests.set([]);
    this.sharedFiles.set([]);
    this.sharedTerminals.set([]);
    this.terminalOutputs.set({});
    this.sharedAgents.set([]);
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
      case 'presence':
        if (evt.presence) {
          const p = evt.presence;
          this.participants.update((list) =>
            list.map((item) =>
              item.id === p.participantId
                ? {
                    ...item,
                    activeFile: p.filePath,
                    line: p.line,
                    column: p.column,
                    selectionEndLine: p.selectionEndLine,
                    selectionEndCol: p.selectionEndCol,
                  }
                : item,
            ),
          );
          if (
            this.followingParticipantId() === p.participantId &&
            !this.followPaused() &&
            p.filePath
          ) {
            this.navSeq += 1;
            this.pendingFollowNavigation.set({
              seq: this.navSeq,
              filePath: p.filePath,
              lineNumber: p.line,
              column: p.column,
              reason: 'follow',
            });
          }
        }
        break;
      case 'spotlight':
        if (evt.spotlight) {
          const sp = evt.spotlight;
          this.spotlightNotice.set(`Spotlight: ${sp.filePath}:${sp.line}`);
          this.navSeq += 1;
          this.pendingFollowNavigation.set({
            seq: this.navSeq,
            filePath: sp.filePath,
            lineNumber: sp.line,
            column: sp.column,
            reason: 'spotlight',
          });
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
      case 'fileOpened':
        if (evt.filePath) {
          const fp = evt.filePath;
          const dirty = Boolean(evt.dirty);
          this.sharedFiles.update((prev) =>
            prev.some((f) => f.relPath === fp)
              ? prev.map((f) => (f.relPath === fp ? { ...f, dirty, openOnHost: true } : f))
              : [...prev, { relPath: fp, dirty, openOnHost: true }],
          );
        }
        break;
      case 'fileSaved':
        if (evt.filePath) {
          const fp = evt.filePath;
          this.sharedFiles.update((prev) =>
            prev.map((f) => (f.relPath === fp ? { ...f, dirty: false } : f)),
          );
          this.statusMessage.set(`Saved ${fp} (${evt.savedBy ?? 'host'}).`);
        }
        break;
      case 'fileClosed':
        if (evt.filePath) {
          const fp = evt.filePath;
          this.sharedFiles.update((prev) =>
            prev.map((f) => (f.relPath === fp ? { ...f, openOnHost: false } : f)),
          );
        }
        break;
      case 'fileRenamed':
        if (evt.oldPath && evt.newPath) {
          const oldP = evt.oldPath;
          const newP = evt.newPath;
          this.sharedFiles.update((prev) =>
            prev.map((f) => (f.relPath === oldP ? { ...f, relPath: newP } : f)),
          );
        }
        break;
      case 'terminalOutput':
        if (evt.terminalId && evt.chunk) {
          const tid = evt.terminalId;
          const chunk = evt.chunk;
          this.terminalOutputs.update((prev) => {
            const combined = `${prev[tid] ?? ''}${chunk}`;
            return { ...prev, [tid]: combined.slice(-16_000) };
          });
        }
        break;
      case 'agentSessionsUpdated':
        if (evt.sessions) {
          this.sharedAgents.set(evt.sessions);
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
        this.inviteLink.set(null);
        this.statusMessage.set(evt.reason ?? 'Live Share session ended.');
        break;
    }
  }

  private applyBackendSnapshot(snapshot: CollabBackendSnapshot): void {
    this.sessionActive.set(snapshot.active);
    if (snapshot.localParticipantId) {
      this.localParticipantId.set(snapshot.localParticipantId);
    }
    this.inviteToken.set(snapshot.inviteToken || null);
    if (snapshot.inviteLink !== undefined) {
      this.inviteLink.set(snapshot.inviteLink);
    }
    if (snapshot.endpointUrl !== undefined) {
      this.wsUrl.set(snapshot.endpointUrl);
    }
    if (snapshot.tlsFingerprint !== undefined) {
      this.tlsFingerprint.set(snapshot.tlsFingerprint);
    }
    if (snapshot.sharedFiles) {
      this.sharedFiles.set(snapshot.sharedFiles);
    }
    if (snapshot.sharedTerminals) {
      this.sharedTerminals.set(snapshot.sharedTerminals);
    }
    if (snapshot.sharedAgents) {
      this.sharedAgents.set(snapshot.sharedAgents);
    }
    this.participants.set(snapshot.participants);
    this.pendingRequests.set(snapshot.pendingRequests);
    this.chatMessages.set(snapshot.chat);
  }

  async openSharedFile(filePath: string): Promise<CollabOpenedBufferSummary | null> {
    if (!this.backend) {
      return null;
    }
    try {
      return await this.backend.openSharedFile(filePath);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Failed to open shared file '${filePath}': ${msg}`);
      return null;
    }
  }

  async listSharedWorkspaceFiles(): Promise<readonly string[]> {
    if (!this.backend) {
      return this.sharedFiles().map((f) => f.relPath);
    }
    try {
      return await this.backend.listSharedWorkspaceFiles();
    } catch {
      return [];
    }
  }

  async searchSharedWorkspace(query: string): Promise<readonly CollabSearchHit[]> {
    if (!this.backend || !query.trim()) {
      return [];
    }
    try {
      return await this.backend.searchSharedWorkspace(query);
    } catch {
      return [];
    }
  }

  async shareTerminal(terminalId: string, title: string, shared: boolean): Promise<void> {
    if (!this.backend) {
      return;
    }
    try {
      await this.backend.shareTerminal(terminalId, title, shared);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Failed to update shared terminal: ${msg}`);
    }
  }

  async setTerminalWrite(participantId: string, canWrite: boolean): Promise<void> {
    this.participants.update((list) =>
      list.map((p) => (p.id === participantId ? { ...p, canRunTerminal: canWrite } : p)),
    );
    if (!this.backend) {
      return;
    }
    try {
      await this.backend.setTerminalWrite(participantId, canWrite);
      this.statusMessage.set(
        canWrite ? 'Granted terminal write permission.' : 'Revoked terminal write permission.',
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Failed to update terminal permission: ${msg}`);
    }
  }

  async writeSharedTerminal(terminalId: string, data: string): Promise<boolean> {
    if (!this.backend || !data) {
      return false;
    }
    try {
      await this.backend.writeSharedTerminal(terminalId, data);
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Terminal write blocked: ${msg}`);
      return false;
    }
  }

  async shareAgentSession(
    sessionId: string,
    shared: boolean,
    workspaceRoot?: string | null,
  ): Promise<void> {
    if (!this.backend) {
      return;
    }
    try {
      const sessions = await this.backend.shareAgentSession(sessionId, shared, workspaceRoot);
      this.sharedAgents.set(sessions);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Failed to share agent session: ${msg}`);
    }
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
      canRunTerminal: false,
      canControlDebugger: false,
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
    const allowTerm = role === 'terminal' || role === 'debugger';
    this.participants.update((list) =>
      list.map((p) => {
        if (p.id !== participantId || p.isLocal) {
          return p;
        }
        return {
          ...p,
          role,
          canRunTerminal: allowTerm ? true : p.canRunTerminal,
          canControlDebugger: role === 'debugger',
        };
      }),
    );
    const updated = this.participants().find((p) => p.id === participantId);
    if (updated) {
      this.statusMessage.set(`Updated ${updated.name} role to ${role}.`);
    }
    if (this.backend) {
      void this.backend
        .setParticipantRole(participantId, role, allowTerm ? true : undefined)
        .catch(() => {});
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
        return { ...r, access: resolvedAccess, shared: resolvedAccess !== 'off' };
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
    const parsedRef = explicitRef ?? this.extractCodeRef(clean);
    const local = this.participants().find((p) => p.isLocal) ?? INITIAL_PARTICIPANTS[0];
    const now = new Date();
    const timestamp = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
    const entry: CollabChatEntry = {
      id: `chat-${this.chatSeq++}`,
      senderId: local.id,
      senderName: local.name,
      colorToken: local.colorToken,
      timestamp,
      text: clean,
      codeRef: parsedRef,
    };
    if (this.backend) {
      const codeRefStr = parsedRef ? `${parsedRef.filePath}:${parsedRef.lineNumber}` : null;
      void this.backend.sendChat(clean, codeRefStr).catch((err) => {
        const msg = err instanceof Error ? err.message : String(err);
        this.statusMessage.set(`Failed to send chat message: ${msg}`);
      });
      return entry;
    }
    this.chatMessages.update((prev) => [...prev, entry]);
    return entry;
  }

  extractCodeRef(text: string): CollabCodeReference | null {
    const match = FILE_LINE_RE.exec(text);
    if (!match) {
      return null;
    }
    const lineNumber = Number.parseInt(match[2], 10);
    if (!Number.isFinite(lineNumber) || lineNumber < 1) {
      return null;
    }
    return { filePath: match[1], lineNumber };
  }
}
