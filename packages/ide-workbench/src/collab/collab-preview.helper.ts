import {
  CollabChatEntry,
  CollabColorToken,
  CollabParticipant,
  CollabPendingRequest,
  CollabSharedResource,
} from './collab.models';

export const COLLAB_COLOR_PALETTE: readonly CollabColorToken[] = [
  '--dc-collab-1',
  '--dc-collab-2',
  '--dc-collab-3',
  '--dc-collab-4',
  '--dc-collab-5',
  '--dc-collab-6',
  '--dc-collab-7',
  '--dc-collab-8',
];

export const INITIAL_COLLAB_PARTICIPANTS: readonly CollabParticipant[] = [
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

export const INITIAL_COLLAB_PENDING_REQUESTS: readonly CollabPendingRequest[] = [
  {
    id: 'req-kai',
    name: 'Kai Weber',
    email: 'kai@team.dev',
    fingerprint: 'SHA256:7c2d...e491',
    requestedAt: 'Just now',
    requestedRole: 'readOnly',
  },
];

export const INITIAL_COLLAB_SHARED_RESOURCES: readonly CollabSharedResource[] = [
  {
    id: 'res-term-1',
    kind: 'terminal',
    label: 'Terminal: zsh (dev-commander)',
    detail: 'Shared PTY stream (Read-Only by default)',
    access: 'readOnly',
    shared: true,
  },
];

export const INITIAL_COLLAB_CHAT: readonly CollabChatEntry[] = [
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

export const COLLAB_FILE_LINE_RE = /([A-Za-z0-9_.\-/]+\.[A-Za-z0-9]+):(\d+)/;

export function normalizeCollabPathSlashes(path: string): string {
  return path.replace(/\\/g, '/').replace(/^\/+/, '').trim();
}

export function collabPathsReferToSameFile(activePath: string, peerRelPath: string): boolean {
  const peer = normalizeCollabPathSlashes(peerRelPath);
  if (!peer) {
    return false;
  }
  const active = normalizeCollabPathSlashes(activePath);
  if (!active) {
    return true;
  }
  return active === peer || active.endsWith(`/${peer}`) || peer.endsWith(`/${active}`);
}

export function matchesCollabGlobPattern(filePath: string, pattern: string): boolean {
  const normPath = normalizeCollabPathSlashes(filePath);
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
