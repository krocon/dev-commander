import { Injectable, computed, signal } from '@angular/core';

export type BackendConnectionKind = 'local' | 'ssh' | 'devcontainer' | 'wsl' | 'direct';

export type BackendConnectionPhase =
  'local' | 'connecting' | 'connected' | 'reconnecting' | 'disconnected';

export interface BackendConnectionSnapshot {
  readonly kind: BackendConnectionKind;
  readonly phase: BackendConnectionPhase;
  readonly label: string;
  readonly authority: string | null;
  readonly remoteWorkspaceRoot: string | null;
  readonly trustUri: string | null;
  readonly serverVersion: string | null;
  readonly clientVersion: string | null;
  readonly targetPlatform: string | null;
  readonly lastError: string | null;
  readonly protectedDirtyBuffers: number;
  readonly forwardedPortsCount: number;
}

const LOCAL_SNAPSHOT: BackendConnectionSnapshot = {
  kind: 'local',
  phase: 'local',
  label: 'Local',
  authority: null,
  remoteWorkspaceRoot: null,
  trustUri: null,
  serverVersion: null,
  clientVersion: null,
  targetPlatform: null,
  lastError: null,
  protectedDirtyBuffers: 0,
  forwardedPortsCount: 0,
};

/**
 * Single frontend source of truth for the active IDE backend connection
 * (`local` vs. active headless `dc-server` remote workspace).
 */
@Injectable({ providedIn: 'root' })
export class BackendConnectionService {
  private readonly state = signal<BackendConnectionSnapshot>(LOCAL_SNAPSHOT);

  readonly snapshot = this.state.asReadonly();
  readonly isRemote = computed<boolean>(() => this.state().kind !== 'local');
  readonly isConnected = computed<boolean>(() => this.state().phase === 'connected');
  readonly isDisconnected = computed<boolean>(
    () => this.state().kind !== 'local' && this.state().phase === 'disconnected',
  );
  readonly isReconnecting = computed<boolean>(() => this.state().phase === 'reconnecting');
  readonly statusLabel = computed<string>(() => {
    const s = this.state();
    if (s.kind === 'local') {
      return 'Local';
    }
    if (s.phase === 'connecting') {
      return `${s.label} (Connecting...)`;
    }
    if (s.phase === 'reconnecting') {
      return `${s.label} (Reconnecting...)`;
    }
    if (s.phase === 'disconnected') {
      return `${s.label} (Disconnected)`;
    }
    return s.label;
  });

  update(next: BackendConnectionSnapshot): void {
    this.state.set(next);
  }

  patch(partial: Partial<BackendConnectionSnapshot>): void {
    this.state.update((cur) => ({ ...cur, ...partial }));
  }

  resetToLocal(): void {
    this.state.set(LOCAL_SNAPSHOT);
  }
}
