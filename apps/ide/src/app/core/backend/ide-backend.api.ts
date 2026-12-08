import { Injectable } from '@angular/core';
import {
  TerminalAiSuggestion,
  synthesizeTerminalCommand,
} from '@dev-commander/shell-console/ai-agent';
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

export type IgnoreFileKindDto =
  'gitIgnore' | 'gitInfoExclude' | 'prettierIgnore' | 'dockerIgnore' | 'eslintIgnore';

export interface IgnoreFileStatusDto {
  readonly kind: IgnoreFileKindDto;
  readonly relativeFileName: string;
  readonly ignoreFilePath: string;
  readonly fileExists: boolean;
  readonly relativeTarget: string;
  readonly state?: 'notIgnored' | 'directEntry' | 'patternMatched' | 'explicitlyUnignored';
  readonly isIgnored: boolean;
  readonly matchedPattern?: string;
}

export interface BackendCopyReferenceOption {
  readonly format:
    | 'absolutePath'
    | 'fileName'
    | 'fromContentRoot'
    | 'fromRepoRoot'
    | 'withLineColumn'
    | 'remotePermalink';
  readonly shortcutKey: number;
  readonly label: string;
  readonly value: string;
  readonly available: boolean;
}

export interface ExternalTerminalProfileDto {
  readonly id: string;
  readonly name: string;
  readonly executable: string;
  readonly args: readonly string[];
  readonly available: boolean;
  readonly isCustom: boolean;
}

export interface ExternalTerminalCommandSpecDto {
  readonly program: string;
  readonly args: readonly string[];
  readonly workingDir: string;
  readonly profileId: string;
}

export interface FileTypeOverridesDto {
  readonly overrides: Readonly<Record<string, string>>;
}

export interface HistorySnapshotDto {
  readonly id: string;
  readonly filePath: string;
  readonly label?: string;
}

export interface SafeDeleteUsageDto {
  readonly filePath: string;
  readonly lineNumber: number;
  readonly preview: string;
}

export interface SafeDeleteReportDto {
  readonly targetPath: string;
  readonly canSafelyDelete: boolean;
  readonly usages: readonly SafeDeleteUsageDto[];
}

export interface CreateGistApiRequest {
  readonly provider: 'gitHubGist' | 'gitLabSnippet';
  readonly fileName: string;
  readonly content: string;
  readonly description: string;
  readonly visibility: 'secret' | 'public';
  readonly openInBrowser: boolean;
  readonly copyUrl: boolean;
}

export interface CreateGistApiResult {
  readonly id: string;
  readonly url: string;
  readonly provider: 'gitHubGist' | 'gitLabSnippet';
  readonly visibility: 'secret' | 'public';
  readonly fileName: string;
  readonly isMock: boolean;
}

const BROWSER_FALLBACK_INFO: AppInfo = {
  name: 'Dev Commander',
  version: '1.0.0',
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

  async getCliLaunchContext(): Promise<{
    readonly action: {
      readonly kind: string;
      readonly path?: string;
      readonly line?: number;
      readonly column?: number;
      readonly left?: string;
      readonly right?: string;
      readonly base?: string;
      readonly output?: string | null;
    };
    readonly files: readonly {
      readonly path: string;
      readonly line?: number | null;
      readonly column?: number | null;
    }[];
    readonly wait: boolean;
    readonly newWindow: boolean;
  } | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand('get_ide_cli_launch_context');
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

  async openInAssociatedApp(path: string): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('open_in_associated_app', { path });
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

  async suggestTerminalCommand(
    goal: string,
    shell: string,
    cwd: string,
  ): Promise<TerminalAiSuggestion> {
    if (!this.isDesktop) {
      return synthesizeTerminalCommand(goal, shell, cwd);
    }
    const platform =
      typeof navigator !== 'undefined'
        ? (navigator.platform || navigator.userAgent).toLowerCase()
        : '';
    const os = platform.includes('win') ? 'windows' : platform.includes('mac') ? 'macos' : 'linux';
    return invokeCommand<TerminalAiSuggestion>('ai_suggest_terminal_command', {
      goal,
      shell,
      os,
      cwd: cwd || null,
    });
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

  /**
   * `undecided` means nobody chose between trusting the folder and staying in Restricted
   * Mode yet. Returns `null` outside the desktop runtime.
   */
  async workspaceTrustPromptState(
    folderPath: string,
  ): Promise<'trusted' | 'restricted' | 'undecided' | null> {
    if (!this.isDesktop || !folderPath.trim()) {
      return null;
    }
    return invokeCommand<'trusted' | 'restricted' | 'undecided'>('security_trust_prompt_state', {
      folderPath,
    });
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

  async findLinkedFiles(filePath: string): Promise<string[]> {
    if (!this.isDesktop || !filePath.trim()) {
      return [];
    }
    return invokeCommand<string[]>('workspace_find_linked_files', { filePath });
  }

  async putLocalHistoryLabel(
    filePath: string,
    content: string,
    label: string,
  ): Promise<HistorySnapshotDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<HistorySnapshotDto>('local_history_put_label', {
      filePath,
      content,
      label,
      configDir: null,
    });
  }

  async inspectIgnoreStatus(
    projectRoot: string,
    targetPath: string,
  ): Promise<IgnoreFileStatusDto[]> {
    if (!this.isDesktop) {
      return [];
    }
    return invokeCommand<IgnoreFileStatusDto[]>('ignore_inspect_status', {
      projectRoot,
      targetPath,
    });
  }

  async addIgnoreEntry(
    projectRoot: string,
    targetPath: string,
    kind: IgnoreFileKindDto,
  ): Promise<IgnoreFileStatusDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<IgnoreFileStatusDto>('ignore_add_entry', {
      projectRoot,
      targetPath,
      kind,
      configDir: null,
    });
  }

  async removeIgnoreEntry(
    projectRoot: string,
    targetPath: string,
    kind: IgnoreFileKindDto,
  ): Promise<IgnoreFileStatusDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<IgnoreFileStatusDto>('ignore_remove_or_unignore', {
      projectRoot,
      targetPath,
      kind,
      configDir: null,
    });
  }

  async buildCopyPathReferences(args: {
    readonly filePath: string;
    readonly contentRoot?: string | null;
    readonly repoRoot?: string | null;
    readonly line?: number | null;
    readonly column?: number | null;
    readonly remoteUrl?: string | null;
    readonly gitRef?: string | null;
  }): Promise<BackendCopyReferenceOption[] | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<BackendCopyReferenceOption[]>('copy_path_build_references', {
      filePath: args.filePath,
      contentRoot: args.contentRoot ?? null,
      repoRoot: args.repoRoot ?? null,
      line: args.line ?? null,
      column: args.column ?? null,
      remoteUrl: args.remoteUrl ?? null,
      gitRef: args.gitRef ?? null,
    });
  }

  async loadEditorTabsSettings(): Promise<Record<string, unknown> | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<Record<string, unknown>>('editor_tabs_load_settings', {
      configDir: null,
    });
  }

  async saveEditorTabsSettings(
    settings: Record<string, unknown>,
  ): Promise<Record<string, unknown> | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<Record<string, unknown>>('editor_tabs_save_settings', {
      settings,
      configDir: null,
    });
  }

  async loadFileTypeOverrides(): Promise<FileTypeOverridesDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<FileTypeOverridesDto>('editor_file_type_overrides_load', {
      configDir: null,
    });
  }

  async setFileTypeOverride(
    filePath: string,
    languageId: string,
  ): Promise<FileTypeOverridesDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<FileTypeOverridesDto>('editor_file_type_override_set', {
      filePath,
      languageId,
      configDir: null,
    });
  }

  async detectExternalTerminals(): Promise<ExternalTerminalProfileDto[]> {
    if (!this.isDesktop) {
      return [];
    }
    return invokeCommand<ExternalTerminalProfileDto[]>('external_terminal_detect');
  }

  async openExternalTerminal(
    directory: string,
    profileId?: string | null,
  ): Promise<ExternalTerminalCommandSpecDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<ExternalTerminalCommandSpecDto>('external_terminal_open', {
      directory,
      profileId: profileId ?? null,
      configDir: null,
    });
  }

  async openFileInNewWindow(filePath: string, title?: string): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string>('open_file_in_new_window', {
      filePath,
      title: title ?? null,
    });
  }

  async checkSafeDelete(
    workspaceRoot: string,
    targetPath: string,
  ): Promise<SafeDeleteReportDto | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<SafeDeleteReportDto>('core_check_safe_delete', {
      workspaceRoot,
      targetPath,
    });
  }

  async createGist(request: CreateGistApiRequest): Promise<CreateGistApiResult> {
    if (!this.isDesktop) {
      throw new Error(
        'Creating a real GitHub Gist or GitLab Snippet requires the Dev Commander desktop app with "gh" or "glab" CLI installed.',
      );
    }
    return invokeCommand<CreateGistApiResult>('git_create_gist', { request });
  }

  async listThemes(): Promise<readonly { readonly id: string; readonly name: string }[]> {
    if (!this.isDesktop) {
      return [];
    }
    return invokeCommand('list_themes');
  }

  async detectKeymapConflicts(config: KeymapConfig): Promise<readonly unknown[]> {
    if (!this.isDesktop) {
      return [];
    }
    return invokeCommand('detect_keymap_conflicts', { config });
  }

  async readTextFileSafe(path: string): Promise<{
    readonly path: string;
    readonly content: string;
    readonly truncated: boolean;
    readonly readOnly: boolean;
    readonly isBinary: boolean;
    readonly byteLen: number;
    readonly warning?: string;
  }> {
    if (!this.isDesktop) {
      throw new Error('Direct filesystem read requires desktop runtime');
    }
    return invokeCommand('read_text_file_safe', { path });
  }
}
