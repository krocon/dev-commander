import { Injectable } from '@angular/core';
import {
  AppearancePreferences,
  DEFAULT_APPEARANCE_PREFERENCES,
  DEFAULT_WORKSPACE_LAYOUT,
  KeymapConfig,
  WorkspaceLayout,
} from '@dev-commander/ui-kit';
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

export interface StaticServerInfo {
  readonly port: number;
  readonly url: string;
  readonly rootDir: string;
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

  async loadAppearanceSettings(): Promise<AppearancePreferences> {
    if (!this.isDesktop) {
      return { ...DEFAULT_APPEARANCE_PREFERENCES };
    }
    return invokeCommand<AppearancePreferences>('load_appearance_settings');
  }

  async saveAppearanceSettings(settings: AppearancePreferences): Promise<AppearancePreferences> {
    if (!this.isDesktop) {
      return settings;
    }
    return invokeCommand<AppearancePreferences>('save_appearance_settings', { settings });
  }

  async loadWorkspaceLayout(): Promise<WorkspaceLayout> {
    if (!this.isDesktop) {
      return DEFAULT_WORKSPACE_LAYOUT;
    }
    return invokeCommand<WorkspaceLayout>('load_workspace_layout');
  }

  async saveWorkspaceLayout(layout: WorkspaceLayout): Promise<WorkspaceLayout> {
    if (!this.isDesktop) {
      return layout;
    }
    return invokeCommand<WorkspaceLayout>('save_workspace_layout', { layout });
  }

  async loadKeymapConfig(): Promise<KeymapConfig | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<KeymapConfig>('load_keymap_config');
  }

  async saveKeymapConfig(config: KeymapConfig): Promise<KeymapConfig> {
    if (!this.isDesktop) {
      return config;
    }
    return invokeCommand<KeymapConfig>('save_keymap_config', { config });
  }

  async pickFolderDialog(title?: string, defaultPath?: string): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('pick_folder_dialog', {
      title: title ?? 'Open Project Folder',
      defaultPath: defaultPath ?? null,
    });
  }

  async pickFileDialog(title?: string, defaultPath?: string): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('pick_file_dialog', {
      title: title ?? 'Open File',
      defaultPath: defaultPath ?? null,
    });
  }

  async readTextFile(path: string): Promise<string> {
    if (!this.isDesktop) {
      throw new Error('Direct filesystem read requires desktop runtime');
    }
    return invokeCommand<string>('read_text_file', { path });
  }

  async writeTextFile(path: string, content: string): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('write_text_file', { path, content });
  }

  async revealInOsFileManager(path: string): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('reveal_in_os_file_manager', { path });
  }

  async openExternalUrl(url: string): Promise<void> {
    const trimmed = url.trim();
    if (!/^https?:\/\//i.test(trimmed)) {
      throw new Error('Only http:// and https:// URLs can be opened in the browser');
    }
    if (!this.isDesktop) {
      globalThis.window?.open(trimmed, '_blank', 'noopener,noreferrer');
      return;
    }
    await invokeCommand<void>('open_external_url', { url: trimmed });
  }

  async watchWorkspaceFiles(rootPath: string): Promise<void> {
    if (!this.isDesktop || !rootPath.trim()) {
      return;
    }
    await invokeCommand<void>('watch_workspace_files', { rootPath });
  }

  async startStaticWebServer(rootDir: string, entryFile: string): Promise<StaticServerInfo> {
    const cleanEntry = entryFile.trim().replace(/^\/+/, '');
    if (!this.isDesktop) {
      return {
        port: 1460,
        url: cleanEntry ? `http://localhost:1460/${cleanEntry}` : 'http://localhost:1460/',
        rootDir,
      };
    }
    return invokeCommand<StaticServerInfo>('start_static_web_server', {
      rootDir,
      entryFile: cleanEntry,
    });
  }

  async loadIdeSettingsDoc(): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('load_ide_settings_doc');
  }

  async saveIdeSettingsDoc(settingsJson: string): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('save_ide_settings_doc', { settingsJson });
  }

  async setUnsavedChangesState(hasUnsaved: boolean): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('set_unsaved_changes_state', { hasUnsaved });
  }

  async confirmCloseWindow(): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('confirm_close_window');
  }

  async checkWorkspaceTrusted(folderPath: string): Promise<boolean | null> {
    if (!this.isDesktop || !folderPath.trim()) {
      return null;
    }
    return invokeCommand<boolean>('security_check_path_trusted', { folderPath });
  }

  async trustWorkspaceFolder(folderPath: string): Promise<void> {
    if (!this.isDesktop || !folderPath.trim()) {
      return;
    }
    await invokeCommand<unknown>('security_trust_folder', { folderPath });
  }

  async revokeWorkspaceTrust(folderPath: string): Promise<void> {
    if (!this.isDesktop || !folderPath.trim()) {
      return;
    }
    await invokeCommand<unknown>('security_revoke_trust', { folderPath });
  }
}
