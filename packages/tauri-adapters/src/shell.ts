import {
  CustomProfileSpec,
  InMemoryShellBackend,
  ShellBackendApi,
  ShellOutputChunk,
  ShellProfile,
  ShellSessionInfo,
  ShellSignal,
  SpawnShellRequest,
} from '@dev-commander/shell-console/backend';
import type { SpawnShellRequest as RustSpawnShellRequest } from './generated/ipc-types';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from './ipc';

export class TauriShellBackend implements ShellBackendApi {
  readonly isDesktopLive = true;

  async detectProfiles(
    customProfiles?: readonly CustomProfileSpec[],
    workspaceRoot?: string,
  ): Promise<ShellProfile[]> {
    return invokeCommand<ShellProfile[]>('detect_shell_profiles', {
      customProfiles: customProfiles && customProfiles.length > 0 ? customProfiles : null,
      workspaceRoot: workspaceRoot?.trim() ? workspaceRoot : null,
    });
  }

  async spawnSession(
    request: SpawnShellRequest,
    onChunk: (chunk: ShellOutputChunk) => void,
  ): Promise<ShellSessionInfo> {
    const channel = createIpcChannel<ShellOutputChunk>(onChunk);
    const wireRequest: RustSpawnShellRequest = {
      profileId: request.profileId ?? null,
      command: request.command ?? null,
      args: request.args ? [...request.args] : [],
      cwd: request.cwd ?? null,
      cols: request.cols ?? 120,
      rows: request.rows ?? 32,
      env: request.env ? { ...request.env } : {},
    };
    return invokeCommand<ShellSessionInfo>('shell_spawn_session', {
      request: wireRequest,
      onChunk: channel,
    });
  }

  async writeInput(sessionId: string, data: string): Promise<void> {
    await invokeCommand<void>('shell_write_input', { sessionId, data });
  }

  async resizeSession(sessionId: string, cols: number, rows: number): Promise<void> {
    await invokeCommand<void>('shell_resize', { sessionId, cols, rows });
  }

  async sendSignal(sessionId: string, signal: ShellSignal): Promise<void> {
    await invokeCommand<void>('shell_signal', { sessionId, signal });
  }

  async closeSession(sessionId: string): Promise<number | null> {
    return invokeCommand<number | null>('shell_close_session', { sessionId });
  }
}

export function createShellBackend(): ShellBackendApi {
  return isDesktopRuntime() ? new TauriShellBackend() : new InMemoryShellBackend();
}
