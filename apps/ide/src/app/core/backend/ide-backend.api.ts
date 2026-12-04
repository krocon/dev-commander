import { Injectable } from '@angular/core';
import { invokeCommand, isDesktopRuntime } from './ipc';

export interface AppInfo {
  name: string;
  version: string;
  os: string;
  arch: string;
  tauriVersion: string;
}

export interface ShellProfile {
  id: string;
  label: string;
  command: string;
  args: string[];
  kind: 'shell' | 'aiAgent';
  available: boolean;
}

const BROWSER_FALLBACK_INFO: AppInfo = {
  name: 'Dev Commander',
  version: '0.1.0',
  os: 'browser',
  arch: 'web',
  tauriVersion: 'web-preview',
};

const BROWSER_FALLBACK_SHELLS: ShellProfile[] = [
  {
    id: 'zsh',
    label: 'Zsh (Local)',
    command: '/bin/zsh',
    args: ['-l'],
    kind: 'shell',
    available: true,
  },
  { id: 'bash', label: 'Bash', command: '/bin/bash', args: ['-l'], kind: 'shell', available: true },
  {
    id: 'claude-code',
    label: 'Claude Code',
    command: 'claude',
    args: [],
    kind: 'aiAgent',
    available: true,
  },
  {
    id: 'gemini-cli',
    label: 'Gemini CLI',
    command: 'gemini',
    args: [],
    kind: 'aiAgent',
    available: true,
  },
  {
    id: 'codex-cli',
    label: 'ChatGPT / Codex CLI',
    command: 'codex',
    args: [],
    kind: 'aiAgent',
    available: true,
  },
];

@Injectable({ providedIn: 'root' })
export class IdeBackendApi {
  readonly isDesktop = isDesktopRuntime();

  async getAppInfo(): Promise<AppInfo> {
    if (!this.isDesktop) {
      return BROWSER_FALLBACK_INFO;
    }
    return invokeCommand<AppInfo>('get_app_info');
  }

  async detectShellProfiles(): Promise<ShellProfile[]> {
    if (!this.isDesktop) {
      return BROWSER_FALLBACK_SHELLS;
    }
    return invokeCommand<ShellProfile[]>('detect_shell_profiles');
  }
}
