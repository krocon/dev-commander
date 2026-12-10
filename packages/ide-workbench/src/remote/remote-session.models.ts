export type RemoteTargetKindItem = 'local' | 'ssh' | 'devContainer' | 'wsl' | 'directStdio';

export type RemoteConnectionPhaseItem =
  'local' | 'connecting' | 'connected' | 'reconnecting' | 'disconnected';

export type RemoteTargetSpecItem =
  | {
      readonly kind: 'ssh';
      readonly hostAlias: string;
      readonly hostName?: string | null;
      readonly user?: string | null;
      readonly port?: number | null;
      readonly identityFile?: string | null;
      readonly proxyJump?: string | null;
      readonly forwardAgent?: boolean;
      readonly sshConfigFile?: string | null;
      readonly remoteServerPath?: string | null;
    }
  | {
      readonly kind: 'devContainer';
      readonly name: string;
      readonly containerId?: string | null;
      readonly configPath?: string | null;
      readonly localWorkspaceRoot?: string | null;
      readonly image?: string | null;
      readonly remoteUser?: string | null;
      readonly remoteServerPath?: string | null;
    }
  | {
      readonly kind: 'wsl';
      readonly distro: string;
      readonly user?: string | null;
      readonly remoteServerPath?: string | null;
    }
  | {
      readonly kind: 'directStdio';
      readonly label?: string | null;
      readonly serverBinary?: string | null;
      readonly extraArgs?: readonly string[];
    };

export interface RemoteConnectWorkspaceRequest {
  readonly target: RemoteTargetSpecItem;
  readonly remotePath: string;
  readonly autoBootstrap?: boolean;
  readonly allowVersionUpgrade?: boolean;
  readonly autoForwardPorts?: boolean;
}

export interface RemoteConnectionStatus {
  readonly kind: RemoteTargetKindItem;
  readonly phase: RemoteConnectionPhaseItem;
  readonly label: string;
  readonly authority: string | null;
  readonly remoteWorkspaceRoot: string | null;
  readonly trustUri: string | null;
  readonly target: RemoteTargetSpecItem | null;
  readonly serverVersion: string | null;
  readonly clientVersion: string;
  readonly targetPlatform: string | null;
  readonly serverPid: number | null;
  readonly lastError: string | null;
  readonly protectedDirtyBuffers: number;
  readonly forwardedPortsCount: number;
  readonly workspaceTrusted: boolean;
}

export interface RemoteDirItem {
  readonly name: string;
  readonly path: string;
  readonly isDir: boolean;
  readonly sizeBytes: number;
}

export interface RemoteRecentProjectItem {
  readonly id: string;
  readonly name: string;
  readonly label: string;
  readonly trustUri: string;
  readonly remotePath: string;
  readonly target: RemoteTargetSpecItem;
  readonly lastOpenedMs: number;
}

export interface RemoteForwardedPortItem {
  readonly remotePort: number;
  readonly localPort: number;
  readonly protocol: string;
  readonly processName: string;
  readonly localUrl: string;
  readonly autoForwarded: boolean;
  readonly active: boolean;
}

export interface RemoteBootstrapReportItem {
  readonly targetPlatform: string;
  readonly remoteBinaryPath: string;
  readonly clientVersion: string;
  readonly serverVersion: string;
  readonly sha256: string;
  readonly uploaded: boolean;
  readonly upgradedFromVersion: string | null;
}

export interface RemoteReconnectResultItem {
  readonly status: RemoteConnectionStatus;
  readonly restoredBuffers: number;
  readonly restoredBufferPaths: readonly string[];
  readonly restoredPorts: number;
  readonly upgradedFromVersion: string | null;
}

export interface WslDistroItem {
  readonly name: string;
  readonly state: string;
  readonly wslVersion: number;
  readonly isDefault: boolean;
}

export type RemoteWorkspaceLifecycleEvent =
  | { readonly kind: 'stateChanged'; readonly status: RemoteConnectionStatus }
  | { readonly kind: 'bootstrapProgress'; readonly stage: string; readonly message: string }
  | {
      readonly kind: 'disconnected';
      readonly reason: string;
      readonly protectedDirtyBuffers: number;
      readonly dirtyPaths: readonly string[];
    }
  | {
      readonly kind: 'reconnected';
      readonly status: RemoteConnectionStatus;
      readonly restoredBuffers: number;
      readonly restoredPorts: number;
    }
  | { readonly kind: 'portsUpdated'; readonly ports: readonly RemoteForwardedPortItem[] };

export const LOCAL_REMOTE_CONNECTION_STATUS: RemoteConnectionStatus = {
  kind: 'local',
  phase: 'local',
  label: 'Local',
  authority: null,
  remoteWorkspaceRoot: null,
  trustUri: null,
  target: null,
  serverVersion: null,
  clientVersion: '1.0.0',
  targetPlatform: null,
  serverPid: null,
  lastError: null,
  protectedDirtyBuffers: 0,
  forwardedPortsCount: 0,
  workspaceTrusted: false,
};

function sanitizeAuthority(raw: string, fallback: string): string {
  const cleaned = raw
    .trim()
    .replace(/[^A-Za-z0-9._:@-]+/g, '-')
    .replace(/^-+/, '')
    .trim();
  if (!cleaned || cleaned === '.' || cleaned === '..') {
    return fallback;
  }
  return cleaned;
}

/**
 * Computes the canonical `remote://<scheme>/<authority>/<path>` Workspace Trust URI
 * matching `crates/dc-core/src/remote_trust.rs` and `RemoteTargetSpec::trust_uri`.
 */
export function buildRemoteTrustUriPreview(
  target: RemoteTargetSpecItem,
  remotePath: string,
): string {
  const normalizedPath = remotePath.trim().replace(/\\/g, '/').replace(/^\/+/, '');
  let scheme: string;
  let authority: string;
  switch (target.kind) {
    case 'ssh':
      scheme = 'ssh';
      authority = target.hostAlias.trim() || 'host';
      break;
    case 'devContainer':
      scheme = 'devcontainer';
      authority = sanitizeAuthority(
        target.name?.trim() || target.containerId?.trim() || 'devcontainer',
        'devcontainer',
      );
      break;
    case 'wsl':
      scheme = 'wsl';
      authority = sanitizeAuthority(target.distro, 'wsl');
      break;
    case 'directStdio':
      scheme = 'direct';
      authority = sanitizeAuthority(target.label ?? 'local-server', 'local-server');
      break;
  }
  return normalizedPath
    ? `remote://${scheme}/${authority}/${normalizedPath}`
    : `remote://${scheme}/${authority}`;
}
